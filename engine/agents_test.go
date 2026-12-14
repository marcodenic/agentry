package main

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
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
	t.Setenv("AGENTRY_WORKER_MODEL", "")
	t.Setenv("AGENTRY_LEAD_MODEL", "")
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
	r := Request{Action: "new", Project: root, Text: "Fix the bug", ApprovalMode: "auto"}
	id := call(t, b, r).Selected
	if id == "" {
		t.Fatal("missing job")
	}
	j := waitFor(t, b, "Approval")
	if j.ApprovalMode != "auto" {
		t.Fatal("wrong mode", j.ApprovalMode)
	}
	if call(t, b, r).Error == "" {
		t.Error("overlapping writer admitted")
	}
	if call(t, b, Request{Action: "allow", ID: id, PromptID: "stale"}).Error == "" {
		t.Error("stale approval")
	}
	if !j.SessionAllowed {
		t.Fatal("missing session decision")
	}
	call(t, b, Request{Action: "allow-session", ID: id, PromptID: j.PromptID})
	j = waitFor(t, b, "Needs you")
	call(t, b, Request{Action: "answer", ID: id, PromptID: j.PromptID, Text: "yes"})
	j = waitFor(t, b, "Review")
	if len(j.Workers) != 2 || j.Update != "Verified patch" {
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
	call(t, b, Request{Action: "send", ID: id, Text: "check again", Instructions: "Review the patch first."})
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
assert req["method"]=="thread/start" and req["params"]["ephemeral"] is True
tools=req["params"]["dynamicTools"]
assert tools[0]["name"]=="agentry_delegate"
for tool in tools[:2]:
 assert tool["inputSchema"]["properties"]["model"]["enum"]==["opus","fable"]
brief=req["params"]["developerInstructions"]
assert req["params"]["sandbox"]=="workspace-write" and req["params"]["approvalPolicy"]=="on-request"
reviewer=req["params"]["approvalsReviewer"]
assert reviewer in ("user","auto_review")
send(id=2,result=dict(approvalPolicy="on-request",approvalsReviewer=reviewer,sandbox={"type":"workspaceWrite"},model="local test",thread={"id":"tid","ephemeral":True}))
req=read()
resume=req["method"]=="thread/inject_items"
if resume:
 assert brief.startswith("Review the patch first.")
 assert req["params"]["threadId"]=="tid"
 items=req["params"]["items"]
 history=[(i["role"],i["content"][0]["text"]) for i in items]
 assert history[0]==("user","Fix the bug") and history[-1]==("assistant","Verified patch")
 assert "Patch ready" not in str(history) and "check again" not in str(history)
 send(id=req["id"],result={})
 req=read()
assert req["method"]=="turn/start"
assert req["params"]["input"][0]["text"]==("check again" if resume else "Fix the bug")
send(id=req["id"],result={"turn":{"id":"turn"}})
if resume:
 steer=read()
 assert steer["method"]=="turn/steer" and steer["params"]["expectedTurnId"]=="turn"
else:
 assert brief.startswith("You are Agent 0 in Agentry.")
 event("item/tool/call",tool="agentry_delegate",arguments=dict(task="Fix the bug"))
 result=read()["result"]
 assert result["success"] and result["contentItems"][0]["text"]=="Patch ready"
 event("item/tool/call",tool="agentry_research",arguments=dict(tasks=["Fix the bug A","Fix the bug B"]))
 team=read()["result"]
 assert team["success"] and team["contentItems"][0]["text"].count("Patch ready")==2
event("item/commandExecution/requestApproval",command="test the fix",availableDecisions=["accept","acceptForSession","decline"])
assert read()["result"]["decision"]=="acceptForSession"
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
assert "--tools" in sys.argv and "--no-session-persistence" in sys.argv
print(json.dumps({"type":"assistant","message":{"content":[{"type":"tool_use","name":"Edit","input":{"file_path":"example.go"}}]}}))
print(json.dumps({"type":"result","result":"Patch ready"}))
`

func TestRejectedModelRetry(t *testing.T) {
	dir := t.TempDir()
	t.Setenv("AGENTRY_CODEX", filepath.Join(dir, "codex"))
	if err := os.WriteFile(os.Getenv("AGENTRY_CODEX"), []byte(retryLead), 0700); err != nil {
		t.Fatal(err)
	}
	db := filepath.Join(dir, "jobs.sqlite")
	b, err := load(db)
	if err != nil {
		t.Fatal(err)
	}
	img := filepath.Join(dir, "photo.png")
	if err = os.WriteFile(img, []byte("fixture"), 0600); err != nil {
		t.Fatal(err)
	}
	j := &Job{ID: "job", Status: "Failed", Project: dir, Lead: "old"}
	j.note("You", "same input")
	j.note("Image", img)
	j.note("Error", `{"type":"error","status":400,"error":{"message":"Unsupported model","code":"model_not_found","subreason":"model_not_in_accessible_catalog"}}`)
	b.save(j)
	b.db.Close()
	b, err = load(db)
	if err != nil {
		t.Fatal(err)
	}
	defer b.db.Close()
	if !b.jobs[0].RetryModel || !strings.HasPrefix(b.jobs[0].Update, "Unsupported model") {
		t.Fatal(b.jobs[0])
	}
	r := Request{ID: j.ID, Action: "retry", Lead: "new", Text: "unrelated draft"}
	if v := call(t, b, r); v.Error != "" {
		t.Fatal(v.Error)
	}
	waitFor(t, b, "Review")
	if v := call(t, b, r); v.Error == "" {
		t.Fatal("replayed a completed job")
	}
}

const retryLead = `#!/usr/bin/env python3
import json
def read():return json.loads(input())
def send(**m):print(json.dumps(m),flush=True)
assert read()["method"]=="initialize"
send(id=1,result={})
assert read()["method"]=="initialized"
r=read()
assert r["method"]=="thread/start" and r["params"]["ephemeral"] and r["params"]["model"]=="new"
send(id=2,result={"approvalPolicy":"on-request","approvalsReviewer":"user","sandbox":{"type":"workspaceWrite"},"thread":{"id":"fresh","ephemeral":True},"model":"new"})
r=read()
assert r["method"]=="turn/start"
items=r["params"]["input"]
assert items[0]["text"]=="same input" and items[1]["path"].endswith("/photo.png")
send(id=r["id"],result={"turn":{"id":"turn"}})
send(method="item/completed",params=dict(item=dict(type="agentMessage",phase="final_answer",text="OK")))
send(method="turn/completed",params=dict(turn=dict(id="turn",status="completed")))
input()
`

func TestOnlyTemporaryThreadsReceiveMessages(t *testing.T) {
	dir := t.TempDir()
	t.Setenv("AGENTRY_CODEX", filepath.Join(dir, "codex"))
	t.Setenv("AGENTRY_BIGAGENT", "0")
	const refusesTemporary = `#!/usr/bin/env python3
import json,sys
assert json.loads(input())["method"]=="initialize"
print('{"id":1,"result":{}}',flush=True)
assert json.loads(input())["method"]=="initialized"
request=json.loads(input())
assert request["method"]=="thread/start" and request["params"]["ephemeral"]
print('{"id":2,"result":{"thread":{"id":"persistent","ephemeral":false}}}',flush=True)
if sys.stdin.readline():
 open("received","w").close()
`
	if err := os.WriteFile(os.Getenv("AGENTRY_CODEX"), []byte(refusesTemporary), 0700); err != nil {
		t.Fatal(err)
	}
	b, err := load(":memory:")
	if err != nil {
		t.Fatal(err)
	}
	defer b.db.Close()
	call(t, b, Request{Action: "project", Project: dir})
	call(t, b, Request{Action: "new", Project: dir, Text: "Do not send"})
	j := waitFor(t, b, "Failed")
	if !strings.Contains(j.Update, "temporary session") {
		t.Fatal(j.Update)
	}
	if _, err = os.Stat(filepath.Join(dir, "received")); !os.IsNotExist(err) {
		t.Fatal("submitted to a persistent thread")
	}
}
