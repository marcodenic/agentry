// Agentry owns jobs and their child processes independently of the panel.
package main

import (
	"context"
	"crypto/rand"
	"database/sql"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"log"
	_ "modernc.org/sqlite"
	"net"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"syscall"
	"time"
)

type Event struct {
	StreamID, Delivery string `json:",omitempty"`
	Who, Text          string
	At                 int64
}
type Worker struct{ Name, Brief, Status string }
type Job struct {
	SessionAllowed                                         bool   `json:",omitempty"`
	ApprovalMode                                           string `json:",omitempty"`
	StreamID, Stream                                       string `json:",omitempty"`
	Workers                                                []Worker
	Lead, WorkerModel                                      string
	Relay                                                  bool
	ID, Project, Title, Status, Update, Question, PromptID string
	Events                                                 []Event
	Started, Updated                                       int64
	Archived, RetryModel                                   bool
}
type Request struct {
	ApprovalMode                                                  string
	Instructions                                                  string
	WaitMS                                                        int
	Revision                                                      string
	Action, Project, ID, Text, Image, PromptID, Lead, WorkerModel string
	Relay                                                         bool
}
type Result struct {
	ApprovalModes   bool           `json:",omitempty"`
	Streams         []StreamUpdate `json:",omitempty"`
	Revision        string
	Unchanged       bool
	Jobs            []*Job
	Projects        []string
	Error, Selected string
}
type steer struct {
	input Request
	event int
}
type run struct {
	ctx     context.Context
	stop    context.CancelFunc
	input   chan steer
	answers chan Request
}
type board struct {
	changed  chan struct{}
	revision string
	sync.Mutex
	db          *sql.DB
	serviceLock *os.File
	jobs        []*Job
	projects    []string
	live        map[string]*run
}

func uid() string {
	var b [12]byte
	if _, err := rand.Read(b[:]); err != nil {
		panic(err)
	}
	return hex.EncodeToString(b[:])
}
func shorten(s string, n int) string {
	r := []rune(strings.TrimSpace(s))
	if len(r) > n {
		return string(r[:n]) + "…"
	}
	return string(r)
}
func (j *Job) note(who, what string) {
	if who != "You" && who != "Agent 0" {
		what = shorten(what, 32000)
	}
	j.Events = append(j.Events, Event{Who: who, Text: what, At: time.Now().Unix()})
}

// Only offer replay for an input rejected before any action ran. Job history
// can contain an optional image and may predate structured error handling.
func (j *Job) rejectedInput() (text, image string) {
	i := len(j.Events) - 2
	if i >= 0 && j.Events[i].Who == "Image" {
		image = j.Events[i].Text
		i--
	}
	if i < 0 || j.Events[i].Who != "You" || j.Events[i].Delivery != "" || (len([]rune(j.Events[i].Text)) == 32001 && strings.HasSuffix(j.Events[i].Text, "…")) {
		return "", ""
	}
	return j.Events[i].Text, image
}
func (j *Job) describeFailure() {
	if j.Status != "Failed" || len(j.Events) == 0 {
		return
	}
	last := &j.Events[len(j.Events)-1]
	if last.Who != "Error" {
		return
	}
	var payload struct {
		Error struct{ Code, Message, Subreason string }
	}
	if json.Unmarshal([]byte(last.Text), &payload) != nil {
		return
	}
	e := payload.Error
	if e.Code != "model_not_found" && e.Subreason != "model_not_in_accessible_catalog" {
		return
	}
	text, _ := j.rejectedInput()
	j.RetryModel = text != ""
	last.Text = fallback(e.Message, "Codex could not access the selected model.") + " Check your Codex model and account access, then retry."
	j.Update = shorten(last.Text, 480)
}
func (b *board) save(j *Job) {
	b.notify(uid())
	j.Updated = time.Now().Unix()
	// A steer or other command can be saved while the assistant is writing.
	persisted := *j
	persisted.StreamID, persisted.Stream = "", ""
	data, err := json.Marshal(persisted)
	if err == nil {
		_, err = b.db.Exec("INSERT INTO jobs(id,data) VALUES (?,?) ON CONFLICT(id) DO UPDATE SET data=excluded.data", j.ID, data)
	}
	if err != nil {
		log.Fatalf("Store job: %v", err)
	}
}
func load(path string) (*board, error) {
	db, err := sql.Open("sqlite", path)
	if err != nil {
		return nil, err
	}
	db.SetMaxOpenConns(1)
	b := &board{revision: uid(), db: db, live: map[string]*run{}}
	_, err = db.Exec("CREATE TABLE IF NOT EXISTS jobs(id TEXT PRIMARY KEY, data BLOB); CREATE TABLE IF NOT EXISTS projects(path TEXT PRIMARY KEY)")
	if err != nil {
		return nil, err
	}
	rows, err := db.Query("SELECT path FROM projects ORDER BY rowid DESC")
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	for rows.Next() {
		var p string
		if err = rows.Scan(&p); err != nil {
			return nil, err
		}
		b.projects = append(b.projects, p)
	}
	if err = rows.Err(); err != nil {
		return nil, err
	}
	rows, err = db.Query("SELECT data FROM jobs ORDER BY rowid DESC")
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	for rows.Next() {
		var data []byte
		var j Job
		if err = rows.Scan(&data); err != nil {
			return nil, err
		}
		if err = json.Unmarshal(data, &j); err != nil {
			return nil, err
		}
		j.describeFailure()
		b.jobs = append(b.jobs, &j)
	}
	if err = rows.Err(); err != nil {
		return nil, err
	}
	for _, j := range b.jobs {
		switch j.Status {
		case "Review", "Done", "Failed", "Stopped":
		default:
			j.finishSteers(0)
			j.Status = "Stopped"
			j.Question = ""
			j.PromptID = ""
			j.SessionAllowed = false
			j.Update = "Service restarted. Send a message to resume."
			b.save(j)
		}
	}
	return b, nil
}
func (b *board) change(j *Job, status, detail, who string) {
	b.Lock()
	defer b.Unlock()
	j.Status = status
	j.Update = shorten(detail, 240)
	if who != "" {
		j.note(who, detail)
	}
	b.save(j)
	publish(j)
}
func (b *board) launch(j *Job, r Request) {
	ctx, cancel := context.WithCancel(context.Background())
	live := &run{ctx, cancel, make(chan steer, 8), make(chan Request, 1)}
	b.live[j.ID] = live
	j.ApprovalMode = r.ApprovalMode
	j.RetryModel = false
	j.Workers = nil
	j.Started = time.Now().Unix()
	j.Status = "Starting"
	j.Update = "Starting Agent 0"
	j.Archived = false
	// Freeze the history boundary before appending this turn or any steers.
	prior := j.Events
	j.note("You", r.Text)
	if r.Image != "" {
		j.note("Image", r.Image)
	}
	b.save(j)
	go func() {
		final, err := b.lead(j, live, r, prior)
		b.Lock()
		defer b.Unlock()
		delete(b.live, j.ID)
		missed := j.finishSteers(len(prior))
		j.StreamID, j.Stream = "", ""
		j.Question = ""
		j.PromptID = ""
		j.SessionAllowed = false
		switch {
		case ctx.Err() != nil:
			j.Status = "Stopped"
			j.Update = "Stopped by you. Local edits were kept."
		case err != nil:
			j.Status = "Failed"
			j.Update = shorten(err.Error(), 480)
			j.note("Error", err.Error())
			j.describeFailure()
		default:
			j.Status = "Review"
			j.Update = shorten(final, 240)
			if missed {
				j.Update = "Check undelivered or unconfirmed messages before accepting this result."
			}
		}
		cancel()
		b.save(j)
		publish(j)
	}()
}
func project(path string) (string, error) {
	if !filepath.IsAbs(path) {
		return "", errors.New("Select a project folder")
	}
	p, e := filepath.EvalSymlinks(path)
	if e != nil {
		return "", e
	}
	if f, e := os.Stat(p); e != nil || !f.IsDir() || p == "/" {
		return "", errors.New("Select a valid project folder")
	}
	return p, nil
}
func checkout(dir string) string {
	for p := dir; p != filepath.Dir(p); p = filepath.Dir(p) {
		if _, e := os.Stat(filepath.Join(p, ".git")); e == nil {
			return p
		}
	}
	return dir
}
func overlaps(a, b string) bool {
	return strings.HasPrefix(a+"/", b+"/") || strings.HasPrefix(b+"/", a+"/")
}
func (b *board) apply(r Request) (string, error) {
	if r.Action == "list" {
		return "", nil
	}
	if r.Action == "project" {
		p, e := project(r.Project)
		if e != nil {
			return "", e
		}
		if _, e = b.db.Exec("INSERT OR IGNORE INTO projects(path) VALUES(?)", p); e != nil {
			return "", e
		}
		for _, q := range b.projects {
			if p == q {
				return "", nil
			}
		}
		b.notify(uid())
		b.projects = append([]string{p}, b.projects...)
		return "", nil
	}
	var j *Job
	for _, x := range b.jobs {
		if x.ID == r.ID {
			j = x
			break
		}
	}
	if j == nil && r.Action != "new" {
		return "", errors.New("Unknown job")
	}
	live := b.live[r.ID]
	switch r.Action {
	case "stop":
		if live != nil {
			live.stop()
		}
		return "", nil
	case "archive":
		if live != nil {
			return "", errors.New("Stop this job first")
		}
		j.Archived = !j.Archived
		b.save(j)
		return "", nil
	case "done":
		if j.Status != "Review" {
			return "", errors.New("No result to accept")
		}
		j.Status = "Done"
		b.save(j)
		return "", nil
	case "allow", "allow-session", "deny", "answer":
		if live == nil || j.PromptID == "" || j.PromptID != r.PromptID {
			return "", errors.New("That request has expired")
		}
		if (j.Status == "Approval") != (r.Action != "answer") {
			return "", errors.New("Unexpected answer")
		}
		if r.Action == "allow-session" && !j.SessionAllowed {
			return "", errors.New("Session approval is unavailable for this request")
		}
		if r.Action != "answer" {
			// Older panels included the entire editor in every request.
			r = Request{Action: r.Action, ID: j.ID, PromptID: j.PromptID}
		}
		select {
		case live.answers <- r:
			j.SessionAllowed = false
			j.PromptID = ""
			j.Question = ""
			j.Status = "Working"
			j.Update = "Response sent"
			if r.Action == "answer" {
				j.note("You", r.Text)
			} else {
				j.note("Decision", r.Action)
			}
			b.save(j)
			return j.ID, nil
		default:
			return "", errors.New("Agent is busy")
		}
	case "retry":
		if live != nil || j.Status != "Failed" || !j.RetryModel {
			return "", errors.New("This message is no longer available for retry")
		}
		r.Text, r.Image = j.rejectedInput()
		fallthrough
	case "new", "send":
		r.Text = strings.TrimSpace(r.Text)
		if r.Text == "" {
			return "", errors.New("Enter a message")
		}
		if r.Action == "new" {
			p, e := project(r.Project)
			if e != nil {
				return "", e
			}
			found := false
			for _, q := range b.projects {
				if p == q {
					found = true
				}
			}
			if !found {
				return "", errors.New("Add this project first")
			}
			j = &Job{ID: uid(), Project: p, Lead: r.Lead, WorkerModel: r.WorkerModel, Relay: r.Relay, Title: shorten(strings.Split(r.Text, "\n")[0], 86)}
			live = nil
		}
		if r.Image != "" {
			f, e := os.Stat(r.Image)
			if e != nil || !f.Mode().IsRegular() || f.Size() > 20<<20 {
				return "", errors.New("Select an image smaller than 20 MB")
			}
		}
		if live != nil {
			if j.PromptID != "" {
				return "", errors.New("Answer the outstanding question first")
			}
			select {
			case live.input <- steer{input: r, event: len(j.Events)}:
				j.note("You", r.Text)
				j.Events[len(j.Events)-1].Delivery = "queued"
				if r.Image != "" {
					j.note("Image", r.Image)
				}
				b.save(j)
				return j.ID, nil
			default:
				return "", errors.New("Agent is busy")
			}
		}
		if _, ok := policies[r.ApprovalMode]; !ok {
			return "", errors.New("Unknown approval mode")
		}
		if len(b.live) >= 4 {
			return "", errors.New("Four jobs are active. Finish one first.")
		}
		for _, x := range b.jobs {
			if b.live[x.ID] != nil && overlaps(checkout(x.Project), checkout(j.Project)) {
				return "", fmt.Errorf("Already working here. Open “%s” to steer it.", x.Title)
			}
		}
		if r.Action == "new" {
			b.jobs = append([]*Job{j}, b.jobs...)
		} else if j.RetryModel {
			j.Lead = r.Lead
		}
		b.launch(j, r)
		return j.ID, nil
	}
	return "", errors.New("Unknown request")
}
func (b *board) reply(r Request) []byte {
	b.Lock()
	defer b.Unlock()
	if r.Action == "watch" {
		b.wait(r)
		if updates := b.streamUpdates(r.Revision); len(updates) > 0 {
			data, _ := json.Marshal(Result{Revision: b.revision, Streams: updates})
			return data
		}
		r.Action = "list"
	}
	if r.Action == "list" && r.Revision != "" && r.Revision == b.revision {
		data, _ := json.Marshal(Result{Revision: b.revision, Unchanged: true})
		return data
	}
	id, err := b.apply(r)
	result := Result{ApprovalModes: true, Revision: b.revision, Jobs: b.jobs, Projects: b.projects, Selected: id}
	if err != nil {
		result.Error = err.Error()
	}
	data, _ := json.Marshal(result)
	return data
}
func main() {
	if len(os.Args) >= 3 && os.Args[1] == "--supervise" {
		supervise(os.Args[2:])
		return
	}
	if len(os.Args) != 2 {
		log.Fatal("usage: agentry-service DATA_DIRECTORY")
	}
	dir := os.Args[1]
	syscall.Umask(0077)
	if err := os.MkdirAll(dir, 0700); err != nil {
		log.Fatal(err)
	}
	lock, err := os.OpenFile(filepath.Join(dir, "service.lock"), os.O_CREATE|os.O_RDWR, 0600)
	if err != nil {
		log.Fatal(err)
	}
	defer lock.Close()
	// During crash recovery provider supervisors hold the same lock until
	// their children have exited. Allow a short window for that cleanup.
	deadline := time.Now().Add(2 * time.Second)
	for {
		err = syscall.Flock(int(lock.Fd()), syscall.LOCK_EX|syscall.LOCK_NB)
		if err == nil {
			break
		}
		if !errors.Is(err, syscall.EWOULDBLOCK) {
			log.Fatal(err)
		}
		if time.Now().After(deadline) {
			return
		}
		time.Sleep(20 * time.Millisecond)
	}
	b, err := load(filepath.Join(dir, "jobs.sqlite"))
	if err != nil {
		log.Fatal(err)
	}
	b.serviceLock = lock
	path := filepath.Join(dir, "service.sock")
	if f, e := os.Lstat(path); e == nil && f.Mode()&os.ModeSocket != 0 {
		if err = os.Remove(path); err != nil {
			log.Fatal(err)
		}
	}
	listener, err := net.Listen("unix", path)
	if err != nil {
		log.Fatal(err)
	}
	defer listener.Close()
	last := time.Now()
	for {
		listener.(*net.UnixListener).SetDeadline(time.Now().Add(15 * time.Second))
		conn, err := listener.Accept()
		if err != nil {
			b.Lock()
			busy := len(b.live) > 0
			b.Unlock()
			if busy {
				last = time.Now()
			}
			if !busy && time.Since(last) > time.Minute {
				return
			}
			continue
		}
		last = time.Now()
		go func() {
			defer conn.Close()
			conn.SetDeadline(time.Now().Add(10 * time.Second))
			var r Request
			if json.NewDecoder(io.LimitReader(conn, 4<<20)).Decode(&r) == nil {
				conn.Write(b.reply(r))
			}
		}()
	}
}
