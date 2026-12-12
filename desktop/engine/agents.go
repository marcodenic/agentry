package main

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"sync"
	"syscall"
	"time"
)

type obj = map[string]any

func str(m obj, k string) string { v, _ := m[k].(string); return v }
func object(m obj, k string) obj { v, _ := m[k].(obj); return v }
func list(m obj, k string) []any { v, _ := m[k].([]any); return v }
func fallback(a, b string) string {
	if a != "" {
		return a
	}
	return b
}
func executable(key, name string) string { return fallback(os.Getenv(key), name) }
func process(ctx context.Context, dir, exe string, args ...string) *exec.Cmd {
	cmd := exec.CommandContext(ctx, exe, args...)
	cmd.Dir = dir
	cmd.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}
	cmd.Cancel = func() error { return syscall.Kill(-cmd.Process.Pid, syscall.SIGKILL) }
	cmd.WaitDelay = 2 * time.Second
	return cmd
}

const instructions = `You are Agent 0, the user's lead in Agentry. Work in the selected checkout on its current branch. Never create worktrees or switch branches. Own the outcome. Prefer the agentry_delegate tool for bounded implementation and independent reviews. Use agentry_research to fan out two or three independent read-only investigations in parallel. Use a single writer. You may delegate multiple times. Never launch another harness via shell. Give each worker a specific scope and acceptance criteria. Inspect its changes yourself, run relevant checks and send work back if necessary. For questions requiring the user, call agentry_ask. Keep progress updates short. Finish with the result, changes, checks actually run, and any outstanding risks. Do not commit, publish, or send messages unless explicitly requested.`

func tool(name, desc, field string, review bool) obj {
	props := obj{field: obj{"type": "string"}}
	if review {
		props["readOnly"] = obj{"type": "boolean", "description": "Use true for investigation or review, false for implementation."}
	}
	return obj{"type": "function", "name": name, "description": desc, "inputSchema": obj{"type": "object", "properties": props, "required": []string{field}, "additionalProperties": false}}
}
func inputs(r Request) []obj {
	in := []obj{{"type": "text", "text": r.Text, "text_elements": []any{}}}
	if r.Image != "" {
		in = append(in, obj{"type": "localImage", "path": r.Image})
	}
	return in
}
func toolResult(text string, ok bool) obj {
	return obj{"success": ok, "contentItems": []obj{{"type": "inputText", "text": text}}}
}
func (b *board) ask(j *Job, live *run, approval bool, q string) (Request, error) {
	b.Lock()
	j.Question = q
	j.PromptID = uid()
	j.Status = "Needs you"
	if approval {
		j.Status = "Approval"
	}
	j.Update = shorten(q, 200)
	j.note("Agent 0", q)
	b.save(j)
	publish(j)
	b.Unlock()
	for {
		select {
		case <-live.ctx.Done():
			return Request{}, live.ctx.Err()
		case r := <-live.answers:
			if r.Action == "send" {
				return r, errors.New("A message crossed a pending decision. Please retry.")
			}
			return r, nil
		}
	}
}

func (b *board) handleRequest(j *Job, live *run, method string, p obj) (obj, error) {
	switch method {
	case "item/commandExecution/requestApproval", "item/fileChange/requestApproval":
		detail := fallback(str(p, "command"), "Allow edits in "+fallback(str(p, "grantRoot"), j.Project)+"?")
		r, e := b.ask(j, live, true, strings.TrimSpace(detail+"\n"+str(p, "reason")))
		if e != nil {
			return nil, e
		}
		if r.Action == "allow" {
			return obj{"decision": "accept"}, nil
		}
		return obj{"decision": "decline"}, nil
	case "item/permissions/requestApproval":
		return obj{"permissions": obj{}, "scope": "turn"}, nil
	case "item/tool/requestUserInput":
		answers := obj{}
		for _, v := range list(p, "questions") {
			q, _ := v.(obj)
			msg := str(q, "question")
			if q["isSecret"] == true {
				return nil, errors.New("Secret entry is unsupported. Configure credentials in the harness.")
			}
			for _, o := range list(q, "options") {
				option, _ := o.(obj)
				msg += "\n• " + str(option, "label") + " — " + str(option, "description")
			}
			r, e := b.ask(j, live, false, msg)
			if e != nil {
				return nil, e
			}
			answers[str(q, "id")] = obj{"answers": []string{r.Text}}
		}
		return obj{"answers": answers}, nil
	case "item/tool/call":
		args := object(p, "arguments")
		switch str(p, "tool") {
		case "agentry_ask":
			r, e := b.ask(j, live, false, str(args, "question"))
			return toolResult(r.Text, e == nil), e
		case "agentry_research":
			var briefs []string
			for _, v := range list(args, "tasks") {
				if task, ok := v.(string); ok && strings.TrimSpace(task) != "" {
					briefs = append(briefs, task)
				}
			}
			if len(briefs) < 2 || len(briefs) > 3 {
				return toolResult("Supply 2–3 independent tasks", false), nil
			}
			return b.team(j, live.ctx, briefs, true), nil
		case "agentry_delegate":
			task := str(args, "task")
			if strings.TrimSpace(task) == "" {
				return toolResult("Missing task", false), nil
			}
			return b.team(j, live.ctx, []string{task}, args["readOnly"] == true), nil
		}
		return toolResult("Unknown tool", false), nil
	}
	return nil, nil
}

func (b *board) lead(j *Job, live *run, r Request) (string, error) {
	ctx, cancel := context.WithCancel(live.ctx)
	defer cancel()
	cmd := process(ctx, j.Project, executable("AGENTRY_CODEX", "codex"), "app-server", "--stdio")
	stdin, e := cmd.StdinPipe()
	if e != nil {
		return "", e
	}
	pipe, e := cmd.StdoutPipe()
	if e != nil {
		return "", e
	}
	var stderr bytes.Buffer
	cmd.Stderr = &stderr
	if e = cmd.Start(); e != nil {
		return "", fmt.Errorf("Start Codex: %w", e)
	}
	defer func() { stdin.Close(); cancel(); cmd.Wait() }()
	enc := json.NewEncoder(stdin)
	inbox := make(chan obj, 64)
	ended := make(chan error, 1)
	go func() {
		dec := json.NewDecoder(pipe)
		dec.UseNumber()
		for {
			var m obj
			if err := dec.Decode(&m); err != nil {
				ended <- err
				close(inbox)
				return
			}
			select {
			case inbox <- m:
			case <-ctx.Done():
				return
			}
		}
	}()
	send := func(id int, method string, p obj) error {
		return enc.Encode(obj{"id": id, "method": method, "params": p})
	}
	if e = send(1, "initialize", obj{"clientInfo": obj{"name": "agentry", "title": "Agentry", "version": "0.1.0"}, "capabilities": obj{"experimentalApi": true}}); e != nil {
		return "", e
	}
	var turn, final string
	var incoming <-chan Request
	timer := time.NewTimer(60 * time.Second)
	defer timer.Stop()
	seq := 3
	for {
		select {
		case <-ctx.Done():
			return "", ctx.Err()
		case <-timer.C:
			return "", errors.New("Codex took more than a minute to start. Check sign-in and model access.")
		case steer := <-incoming:
			seq++
			if e = send(seq, "turn/steer", obj{"threadId": j.Thread, "expectedTurnId": turn, "input": inputs(steer)}); e != nil {
				return "", e
			}
		case m, ok := <-inbox:
			if !ok {
				err := <-ended
				cancel()
				cmd.Wait()
				return "", fmt.Errorf("Codex disconnected: %v %s", err, shorten(stderr.String(), 360))
			}
			meth := str(m, "method")
			p := object(m, "params")
			id := m["id"]
			if failure := object(m, "error"); failure != nil {
				msg := fallback(str(failure, "message"), "Unknown Codex request error")
				if fmt.Sprint(id) == "1" || fmt.Sprint(id) == "2" || fmt.Sprint(id) == "3" {
					return "", errors.New(msg)
				}
				b.change(j, "Working", "Could not steer: "+msg, "Agentry")
				continue
			}
			if meth != "" && id != nil {
				result, err := b.handleRequest(j, live, meth, p)
				if err != nil {
					return "", err
				}
				reply := obj{"id": id, "result": result}
				if result == nil {
					reply = obj{"id": id, "error": obj{"code": -32601, "message": "Unsupported request"}}
				}
				if e = enc.Encode(reply); e != nil {
					return "", e
				}
				continue
			}
			result := object(m, "result")
			switch fmt.Sprint(id) {
			case "1":
				if e = enc.Encode(obj{"method": "initialized"}); e != nil {
					return "", e
				}
				params := obj{"cwd": j.Project, "developerInstructions": instructions, "approvalPolicy": "on-request", "sandbox": "workspace-write"}
				if model := fallback(j.Lead, os.Getenv("AGENTRY_LEAD_MODEL")); model != "" {
					params["model"] = model
				}
				method := "thread/start"
				if j.Thread != "" {
					method = "thread/resume"
					params["threadId"] = j.Thread
				} else {
					params["dynamicTools"] = []obj{tool("agentry_delegate", "Run a bounded Claude Code worker in this project and return its result.", "task", true), researchTool(), tool("agentry_ask", "Ask the user a question and wait for an answer.", "question", false)}
				}
				if e = send(2, method, params); e != nil {
					return "", e
				}
			case "2":
				thread := str(object(result, "thread"), "id")
				if thread == "" {
					return "", errors.New("Codex returned no thread ID")
				}
				b.Lock()
				j.Thread = thread
				b.save(j)
				b.Unlock()
				b.change(j, "Working", "Agent 0 · "+fallback(str(result, "model"), "Codex"), "")
				if e = send(3, "turn/start", obj{"threadId": thread, "input": inputs(r)}); e != nil {
					return "", e
				}
			case "3":
				timer.Stop()
				turn = str(object(result, "turn"), "id")
				incoming = live.input
			}
			if t := str(p, "threadId"); t != "" && t != j.Thread {
				continue
			}
			item := object(p, "item")
			switch meth {
			case "item/started":
				switch str(item, "type") {
				case "commandExecution":
					status := "Running"
					c := str(item, "command")
					if strings.Contains(c, "test") {
						status = "Testing"
					}
					b.change(j, status, c, "Command")
				case "fileChange":
					b.change(j, "Editing", "Editing project files", "")
				case "webSearch":
					b.change(j, "Searching", str(item, "query"), "")
				}
			case "item/completed":
				switch str(item, "type") {
				case "agentMessage":
					final = str(item, "text")
					if str(item, "phase") != "final_answer" {
						b.change(j, "Working", final, "Agent 0")
					}
				case "commandExecution":
					b.change(j, "Checking", fmt.Sprintf("Exit %v · %s", item["exitCode"], shorten(str(item, "aggregatedOutput"), 1200)), "Result")
				case "fileChange":
					for _, f := range list(item, "changes") {
						file, _ := f.(obj)
						b.change(j, "Editing", str(file, "path"), "File")
					}
				}
			case "turn/completed":
				t := object(p, "turn")
				if turn != "" && str(t, "id") != turn {
					continue
				}
				if str(t, "status") != "completed" {
					return "", errors.New(fallback(str(object(t, "error"), "message"), "Turn "+str(t, "status")))
				}
				if final == "" {
					return "", errors.New("Turn ended without a result. Inspect the project before resuming.")
				}
				return final, nil
			}
		}
	}
}

func researchTool() obj {
	return obj{"name": "agentry_research", "type": "function", "description": "Run two or three independent read-only Claude investigations concurrently. Returns findings to the lead.", "inputSchema": obj{"type": "object", "properties": obj{"tasks": obj{"type": "array", "items": obj{"type": "string"}, "minItems": 2, "maxItems": 3}}, "required": []string{"tasks"}, "additionalProperties": false}}
}
func (b *board) team(j *Job, ctx context.Context, briefs []string, readonly bool) obj {
	b.Lock()
	j.Workers = make([]Worker, len(briefs))
	for i, brief := range briefs {
		j.Workers[i] = Worker{fmt.Sprintf("Claude %d", i+1), brief, "Starting"}
		j.note("Brief · "+j.Workers[i].Name, brief)
	}
	j.Status = "Delegating"
	j.Update = fmt.Sprintf("Running %d worker(s)", len(briefs))
	b.save(j)
	publish(j)
	b.Unlock()
	var wg sync.WaitGroup
	answers := make([]string, len(briefs))
	failed := false
	for i, brief := range briefs {
		wg.Go(func() {
			res, err := b.worker(j, ctx, brief, readonly, i)
			b.Lock()
			defer b.Unlock()
			w := &j.Workers[i]
			w.Status = "Finished"
			if err != nil {
				failed = true
				res = "Worker failed: " + err.Error()
				w.Status = "Failed"
			}
			j.note(w.Name, res)
			b.save(j)
			answers[i] = res
			if len(briefs) > 1 {
				answers[i] = w.Name + " · " + brief + "\n" + res
			}
		})
	}
	wg.Wait()
	b.change(j, "Checking", "Agent 0 is reviewing the handoff", "")
	return toolResult(strings.Join(answers, "\n\n"), !failed)
}
func (b *board) worker(j *Job, parent context.Context, brief string, readonly bool, index int) (string, error) {
	ctx, cancel := context.WithTimeout(parent, 30*time.Minute)
	defer cancel()
	tools := "Read,Glob,Grep"
	mode := "dontAsk"
	if !readonly {
		tools += ",Edit,Write"
		mode = "acceptEdits"
	}
	cmd := process(ctx, j.Project, executable("AGENTRY_CLAUDE", "claude"), "-p", "--model", fallback(j.WorkerModel, fallback(os.Getenv("AGENTRY_WORKER_MODEL"), "opus")), "--output-format", "stream-json", "--verbose", "--permission-mode", mode, "--tools", tools, "--strict-mcp-config", "--mcp-config", "{\"mcpServers\":{}}")
	cmd.Stdin = strings.NewReader("Work only inside " + j.Project + ". Do not delegate. Report files changed, findings, limitations and suggested checks. Agent 0 handles shell commands and verification.\n" + brief)
	out, e := cmd.StdoutPipe()
	if e != nil {
		return "", e
	}
	var stderr bytes.Buffer
	cmd.Stderr = &stderr
	if e = cmd.Start(); e != nil {
		return "", e
	}
	scan := bufio.NewScanner(out)
	scan.Buffer(make([]byte, 65536), 16<<20)
	var result string
	failed := false
	for scan.Scan() {
		var m obj
		if json.Unmarshal(scan.Bytes(), &m) != nil {
			continue
		}
		switch str(m, "type") {
		case "assistant":
			for _, v := range list(object(m, "message"), "content") {
				part, _ := v.(obj)
				if str(part, "type") == "tool_use" {
					path := str(object(part, "input"), "file_path")
					b.Lock()
					w := &j.Workers[index]
					w.Status = str(part, "name")
					if path != "" {
						w.Status += " " + filepath.Base(path)
					}
					j.Update = w.Name + " · " + w.Status
					j.note("Worker", j.Update)
					b.save(j)
					publish(j)
					b.Unlock()
				}
			}
		case "result":
			result = str(m, "result")
			failed = m["is_error"] == true
		}
	}
	if scan.Err() != nil {
		cancel()
	}
	e = cmd.Wait()
	if ctx.Err() != nil {
		return "", ctx.Err()
	}
	if failed || e != nil || result == "" {
		return "", fmt.Errorf("%s (%v)", shorten(fallback(result, stderr.String()), 500), e)
	}
	return shorten(result, 24000), nil
}

var broadcasts = make(chan []byte, 128)

func init() {
	go func() {
		client := http.Client{Timeout: time.Second, Transport: &http.Transport{}, CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }}
		for payload := range broadcasts {
			resp, err := client.Post("http://127.0.0.1:19777/event", "application/json", bytes.NewReader(payload))
			if err == nil {
				io.Copy(io.Discard, resp.Body)
				resp.Body.Close()
			}
		}
	}()
}
func publish(j *Job) {
	if !j.Relay && os.Getenv("AGENTRY_BIGAGENT") != "1" {
		return
	}
	status := map[string]string{"Review": "complete", "Failed": "error", "Stopped": "stopped", "Needs you": "waiting", "Approval": "approval", "Testing": "testing", "Editing": "editing"}[j.Status]
	data, _ := json.Marshal(obj{"id": uid(), "status": fallback(status, "working"), "label": j.Status, "detail": j.Update, "meta": obj{"sessionId": "agentry-" + j.ID, "workstreamId": j.ID, "workstreamName": j.Title, "agentName": "Agent 0"}})
	select {
	case broadcasts <- data:
	default:
	}
}
