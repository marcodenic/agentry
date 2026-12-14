package main

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

func TestWatchStreams(t *testing.T) {
	b, err := load(":memory:")
	if err != nil {
		t.Fatal(err)
	}
	defer b.db.Close()
	j := &Job{ID: "j", Status: "Working"}
	b.jobs = []*Job{j}
	b.save(j)
	rev := b.revision
	var a assistantReply
	// Hold the next update until watch is sleeping with the board unlocked.
	done := make(chan []byte, 1)
	go func() { done <- b.reply(Request{Action: "watch", Revision: rev, WaitMS: 2000}) }()
	deadline := time.Now().Add(time.Second)
	for {
		b.Lock()
		waiting := b.changed != nil
		b.Unlock()
		if waiting {
			break
		}
		if time.Now().After(deadline) {
			t.Fatal("watch did not release the board")
		}
		time.Sleep(time.Millisecond)
	}
	a.delta(b, j, "id", "Hello")
	var update Result
	select {
	case data := <-done:
		if err = json.Unmarshal(data, &update); err != nil {
			t.Fatal(err)
		}
	case <-time.After(time.Second):
		t.Fatal("watch not woken by text")
	}
	if update.Revision == rev || len(update.Jobs) != 0 || len(update.Streams) != 1 || update.Streams[0] != (StreamUpdate{"j", "id", "Hello"}) {
		t.Fatal(update)
	}
	a.delta(b, j, "id", " ")
	a.delta(b, j, "id", "世界")
	v := call(t, b, Request{Action: "watch", Revision: update.Revision})
	if len(v.Streams) != 1 || v.Streams[0].Stream != "Hello 世界" {
		t.Fatal(v)
	}
	if !call(t, b, Request{Action: "watch", Revision: v.Revision, WaitMS: 1}).Unchanged {
		t.Fatal("expected watch timeout")
	}
	if got := call(t, b, Request{Action: "list", Revision: rev}); len(got.Jobs) != 1 || got.Jobs[0].Stream != "Hello 世界" {
		t.Fatal(got)
	}

	// Even an unrelated save during the stream must omit partial drafts.
	b.save(j)
	var data []byte
	if err = b.db.QueryRow("SELECT data FROM jobs WHERE id='j'").Scan(&data); err != nil {
		t.Fatal(err)
	}
	if strings.Contains(string(data), "Hello") || strings.Contains(string(data), "StreamID") {
		t.Fatal("partial saved to disk")
	}
	a.delta(b, j, "id", "!")
	if got := call(t, b, Request{Action: "watch", Revision: v.Revision}); len(got.Jobs) != 1 || got.Jobs[0].Stream != "Hello 世界!" {
		t.Fatal("missed durable write", got)
	}
	last := b.revision
	full := strings.Repeat("🌙", 35000)
	a.complete(b, j, "id", full, "final_answer")
	got := call(t, b, Request{Action: "watch", Revision: last})
	if len(got.Jobs) != 1 || len(got.Jobs[0].Events) != 1 || got.Jobs[0].Events[0].Text != full || got.Jobs[0].StreamID != "" {
		t.Fatal("final response lost or truncated")
	}
}

func TestCodexStream(t *testing.T) {
	for _, outcome := range []string{"Review", "Failed", "Stopped"} {
		t.Run(outcome, func(t *testing.T) {
			dir := t.TempDir()
			t.Setenv("AGENTRY_CODEX", filepath.Join(dir, "codex"))
			t.Setenv("AGENTRY_BIGAGENT", "0")
			if err := os.WriteFile(os.Getenv("AGENTRY_CODEX"), []byte(streamLead), 0700); err != nil {
				t.Fatal(err)
			}
			b, err := load(filepath.Join(dir, "jobs.sqlite"))
			if err != nil {
				t.Fatal(err)
			}
			defer b.db.Close()
			call(t, b, Request{Action: "project", Project: dir})
			id := call(t, b, Request{Action: "new", Project: dir, Text: outcome}).Selected
			if id == "" {
				t.Fatal("no job")
			}
			// The fixture blocks on steer, so neither partial can be a replay
			// of its completed message.
			wait := func(text, status string) *Job {
				t.Helper()
				deadline := time.Now().Add(5 * time.Second)
				for {
					j := call(t, b, Request{Action: "list"}).Jobs[0]
					if j.Stream == text && (status == "" || j.Status == status) {
						return j
					}
					if time.Now().After(deadline) {
						call(t, b, Request{Action: "stop", ID: id})
						t.Fatalf("waiting for %q (%s), got %+v", text, status, j)
					}
					time.Sleep(5 * time.Millisecond)
				}
			}
			if first := wait("Checking…", ""); first.StreamID != "note" || len(first.Events) != 1 {
				t.Fatal(first)
			}
			call(t, b, Request{Action: "send", ID: id, Text: "go"})
			second := wait("Hi 👋", "")
			if second.StreamID != "answer" || second.Events[len(second.Events)-1].Text != "Checked." {
				t.Fatal(second)
			}
			if outcome == "Stopped" {
				call(t, b, Request{Action: "stop", ID: id})
			} else {
				call(t, b, Request{Action: "send", ID: id, Text: "go"})
			}
			j := wait("", outcome)
			if j.StreamID != "" {
				t.Fatal("stale stream ID")
			}
			var messages []string
			for _, e := range j.Events {
				if e.Who == "Agent 0" {
					messages = append(messages, e.StreamID+":"+e.Text)
				}
			}
			want := "note:Checked."
			if outcome == "Review" {
				want += "|answer:Hi 👋!"
			}
			if strings.Join(messages, "|") != want {
				t.Fatal(messages)
			}
		})
	}
}

const streamLead = `#!/usr/bin/env python3
import json,sys
def read():return json.loads(input())
def send(**m):print(json.dumps(m),flush=True)
def delta(item,text,turn='t',thread='job'):
 send(method='item/agentMessage/delta',params=dict(threadId=thread,turnId=turn,itemId=item,delta=text))
def complete(item,text,phase):
 send(method='item/completed',params=dict(threadId='job',turnId='t',item=dict(type='agentMessage',id=item,phase=phase,text=text)))
assert read()['method']=='initialize'
send(id=1,result={})
assert read()['method']=='initialized'
start=read()
assert start['method']=='thread/start' and start['params']['ephemeral']
send(id=2,result={"approvalPolicy":"on-request","approvalsReviewer":"user","sandbox":{"type":"workspaceWrite"},'thread':{'id':'job','ephemeral':True}})
turn=read()
outcome=turn['params']['input'][0]['text']
send(id=turn['id'],result={'turn':{'id':'t'}})
delta('note','Checking')
delta('note','…')
delta('note','wrong turn',turn='old')
delta('note','wrong thread',thread='other')
assert read()['method']=='turn/steer'
complete('note','Checked.','commentary')
delta('answer','Hi ')
delta('answer','👋')
complete('note','Checked.','commentary')
delta('note','stale')
assert read()['method']=='turn/steer'
if outcome=='Review':
 complete('answer','Hi 👋!','final_answer')
 complete('answer','Hi 👋!','final_answer')
 send(method='turn/completed',params=dict(turn=dict(id='t',status='completed')))
else:
 send(method='turn/completed',params=dict(turn=dict(id='t',status='failed',error={'message':'No result'})))
sys.stdin.read()
`
