package main

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestApprovalIgnoresLegacyDraft(t *testing.T) {
	b, err := load(":memory:")
	if err != nil {
		t.Fatal(err)
	}
	defer b.db.Close()
	for _, action := range []string{"allow", "deny"} {
		j := &Job{ID: "job", Status: "Approval", PromptID: "once"}
		b.jobs = []*Job{j}
		answers := make(chan Request, 1)
		b.live[j.ID] = &run{answers: answers}
		want := Request{ID: j.ID, Action: action, PromptID: j.PromptID}
		r := want
		r.Text, r.Image = "private draft", "secret.png"
		if result := call(t, b, r); result.Error != "" {
			t.Fatal(result.Error)
		}
		if got := <-answers; got != want {
			t.Fatal("draft forwarded to provider", got)
		}
		if len(j.Events) != 1 || j.Events[0].Who != "Decision" || j.Events[0].Text != action || len(conversation(j.Events)) != 0 {
			t.Fatal(j.Events)
		}
	}
}

const steeringLead = `#!/usr/bin/env python3
import json,sys
def read():return json.loads(input())
def send(**m):print(json.dumps(m),flush=True)
read()
send(id=1,result={})
read()
read()
send(id=2,result={"approvalPolicy":"on-request","approvalsReviewer":"user","sandbox":{"type":"workspaceWrite"},"thread":{"id":"thread","ephemeral":True}})
req=read()
outcome=req['params']['input'][0]['text']
send(id=4,result={"turn":{"id":"turn"}})
first=read()
assert first['method']=='turn/steer'
if outcome=='disconnect': sys.exit(0)
second=read()
third=read()
fourth=read()
assert second['params']['input'][0]['text']=='accepted text'
send(id=second['id'],result={'turnId':'turn'})
send(id=first['id'],error={'message':'too late'})
send(id=third['id'],result={'turnId':'other'})
# Completion before response to fourth
send(method='item/completed',params=dict(item=dict(type='agentMessage',phase='final_answer',text='Finished')))
send(method='turn/completed',params=dict(turn=dict(id='turn',status='completed')))
sys.stdin.read()
`

func TestSteeringDelivery(t *testing.T) {
	for _, outcome := range []string{"review", "disconnect"} {
		t.Run(outcome, func(t *testing.T) {
			dir := t.TempDir()
			t.Setenv("AGENTRY_BIGAGENT", "0")
			t.Setenv("AGENTRY_CODEX", filepath.Join(dir, "codex"))
			if err := os.WriteFile(os.Getenv("AGENTRY_CODEX"), []byte(steeringLead), 0700); err != nil {
				t.Fatal(err)
			}
			db := filepath.Join(dir, "jobs.sqlite")
			b, err := load(db)
			if err != nil {
				t.Fatal(err)
			}
			call(t, b, Request{Action: "project", Project: dir})
			id := call(t, b, Request{Action: "new", Project: dir, Text: outcome}).Selected
			if id == "" {
				t.Fatal("no job")
			}
			image := filepath.Join(dir, "refused.png")
			if err = os.WriteFile(image, []byte("test"), 0600); err != nil {
				t.Fatal(err)
			}
			send := func(text, img string) {
				t.Helper()
				if v := call(t, b, Request{ID: id, Action: "send", Text: text, Image: img}); v.Error != "" {
					t.Fatal(v.Error)
				}
			}
			send("refused text", image)
			if outcome == "disconnect" {
				j := waitFor(t, b, "Failed")
				b.db.Close()
				if j.Events[1].Delivery != "unconfirmed" || len(conversation(j.Events)) != 1 {
					t.Fatal(j.Events)
				}
				return
			}
			send("accepted text", "")
			send("wrong turn", "")
			send("missing ack", "")
			waitFor(t, b, "Review")
			b.db.Close()
			b, err = load(db)
			if err != nil {
				t.Fatal(err)
			}
			defer b.db.Close()
			j := b.jobs[0]
			for i, want := range map[int]string{1: "rejected", 3: "accepted", 4: "unconfirmed", 5: "unconfirmed"} {
				if j.Events[i].Delivery != want {
					t.Fatal(j.Events)
				}
			}
			history := conversation(j.Events)
			data, _ := json.Marshal(history)
			if len(history) != 3 || !strings.Contains(string(data), "accepted text") || strings.Contains(string(data), "refused") {
				t.Fatal(string(data))
			}
		})
	}
}

func TestRecoveryDoesNotReplayPendingSteers(t *testing.T) {
	db := filepath.Join(t.TempDir(), "jobs.sqlite")
	b, err := load(db)
	if err != nil {
		t.Fatal(err)
	}
	b.save(&Job{ID: "one", Status: "Working", Events: []Event{
		{Who: "You", Text: "original"},
		{Who: "You", Text: "queued", Delivery: "queued"},
		{Who: "You", Text: "in flight", Delivery: "sending"},
	}})
	b.db.Close()
	b, err = load(db)
	if err != nil {
		t.Fatal(err)
	}
	defer b.db.Close()
	j := b.jobs[0]
	if j.Status != "Stopped" || j.Events[1].Delivery != "unsent" || j.Events[2].Delivery != "unconfirmed" || len(conversation(j.Events)) != 1 {
		t.Fatal(j)
	}
}
