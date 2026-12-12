package main

import (
	"encoding/json"
	"os"
	"path/filepath"
	"testing"
	"time"
)

func call(t *testing.T, b *board, r Request) Result {
	t.Helper()
	var v Result
	if e := json.Unmarshal(b.reply(r), &v); e != nil {
		t.Fatal(e)
	}
	return v
}
func waitFor(t *testing.T, b *board, status string) *Job {
	t.Helper()
	var j *Job
	for range 500 {
		j = call(t, b, Request{Action: "list"}).Jobs[0]
		if j.Status == status {
			return j
		}
		if j.Status == "Failed" {
			t.Fatal(j.Update)
		}
		time.Sleep(time.Millisecond * 10)
	}
	t.Fatalf("expected %s, got %+v", status, j)
	return nil
}
func TestTeam(t *testing.T) {
	dir := t.TempDir()
	db := filepath.Join(dir, "jobs.sqlite")
	t.Setenv("AGENTRY_BIGAGENT", "0")
	t.Setenv("AGENTRY_CODEX", filepath.Join(dir, "codex"))
	t.Setenv("AGENTRY_CLAUDE", filepath.Join(dir, "claude"))
	for name, data := range map[string]string{"codex": fakeLead, "claude": fakeWorker} {
		if e := os.WriteFile(filepath.Join(dir, name), []byte(data), 0700); e != nil {
			t.Fatal(e)
		}
	}
	b, e := load(db)
	if e != nil {
		t.Fatal(e)
	}
	root, _ := filepath.EvalSymlinks(dir)
	if got := call(t, b, Request{Action: "project", Project: root}); len(got.Projects) != 1 {
		t.Fatal(got)
	}
	r := Request{Action: "new", Project: root, Text: "Fix the bug"}
	id := call(t, b, r).Selected
	if id == "" {
		t.Fatal("missing job")
	}
	j := waitFor(t, b, "Approval")
	if call(t, b, r).Error == "" {
		t.Error("overlapping writer admitted")
	}
	if call(t, b, Request{Action: "allow", ID: id, PromptID: "stale"}).Error == "" {
		t.Error("stale approval")
	}
	call(t, b, Request{Action: "allow", ID: id, PromptID: j.PromptID})
	j = waitFor(t, b, "Needs you")
	call(t, b, Request{Action: "answer", ID: id, PromptID: j.PromptID, Text: "yes"})
	j = waitFor(t, b, "Review")
	if len(j.Workers) != 2 || j.Update != "Verified patch" || j.Thread != "tid" {
		t.Fatal(j)
	}
	call(t, b, Request{Action: "done", ID: id})
	call(t, b, Request{Action: "archive", ID: id})
	b.db.Close()
	b, e = load(db)
	if e != nil {
		t.Fatal(e)
	}
	defer b.db.Close()
	if !b.jobs[0].Archived || b.jobs[0].Status != "Done" || b.jobs[0].ID != id {
		t.Fatal("lost history")
	}
	call(t, b, Request{Action: "send", ID: id, Text: "check again"})
	waitFor(t, b, "Working")
	call(t, b, Request{Action: "send", ID: id, Text: "also check tests"})
	waitFor(t, b, "Approval")
	call(t, b, Request{Action: "stop", ID: id})
	waitFor(t, b, "Stopped")
}

const fakeLead = `#!/usr/bin/env python3
import sys,json
def read():return json.loads(input())
def send(**data):print(json.dumps(data),flush=True)
def event(method,**params):send(method=method,params=params,id=203)
assert read()["method"]=="initialize"
send(id=1,result={})
assert read()["method"]=="initialized"
req=read()
resume=req["method"]=="thread/resume"
if resume:assert req["params"]["threadId"]=="tid"
else:assert req["params"]["dynamicTools"][0]["name"]=="agentry_delegate"
send(id=2,result=dict(model="local test",thread={"id":"tid"}))
assert read()["method"]=="turn/start"
send(id=3,result={"turn":{"id":"turn"}})
if resume:
 steer=read()
 assert steer["method"]=="turn/steer" and steer["params"]["expectedTurnId"]=="turn"
else:
 event("item/tool/call",tool="agentry_delegate",arguments=dict(task="Fix the bug"))
 result=read()["result"]
 assert result["success"] and result["contentItems"][0]["text"]=="Patch ready"
 event("item/tool/call",tool="agentry_research",arguments=dict(tasks=["Fix the bug A","Fix the bug B"]))
 team=read()["result"]
 assert team["success"] and team["contentItems"][0]["text"].count("Patch ready")==2
event("item/commandExecution/requestApproval",command="test the fix")
assert read()["result"]["decision"]=="accept"
event("item/tool/call",tool="agentry_ask",arguments=dict(question="Check again?"))
assert read()["result"]["contentItems"][0]["text"]=="yes"
send(method="item/completed",params=dict(item=dict(type="agentMessage",phase="final_answer",text="Verified patch")))
send(method="turn/completed",params=dict(turn=dict(id="turn",status="completed")))
sys.stdin.read()
`
const fakeWorker = `#!/usr/bin/env python3
import sys,json
task=sys.stdin.read()
assert "Fix the bug" in task
if task.endswith((" A"," B")):
 import time,os
 assert "Write" not in sys.argv[sys.argv.index("--tools")+1]
 open(task[-1],"w").close()
 for i in range(100):
  if os.path.exists("A") and os.path.exists("B"):break
  time.sleep(.01)
 else:raise Exception("workers did not overlap")
assert "--tools" in sys.argv
print(json.dumps({"type":"assistant","message":{"content":[{"type":"tool_use","name":"Edit","input":{"file_path":"example.go"}}]}}))
print(json.dumps({"type":"result","result":"Patch ready"}))
`
