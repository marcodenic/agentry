package main

import (
	"os"
	"path/filepath"
	"testing"
)

func TestApprovalPolicy(t *testing.T) {
	for _, tc := range []struct{ mode, reviewer, approval, sandbox, reported string }{
		{"auto", "auto_review", "on-request", "workspace-write", "workspaceWrite"},
		{"ask", "user", "on-request", "workspace-write", "workspaceWrite"},
		{"full", "user", "never", "danger-full-access", "dangerFullAccess"},
	} {
		p := policies[tc.mode]
		result := obj{"approvalPolicy": tc.approval, "approvalsReviewer": tc.reviewer, "sandbox": obj{"type": tc.reported}}
		if p.sandbox != tc.sandbox || !p.confirmed(result) {
			t.Fatal(tc.mode)
		}
		for k := range result {
			old := result[k]
			delete(result, k)
			if p.confirmed(result) {
				t.Fatal("missing field accepted", k)
			}
			result[k] = old
		}
	}
	if policies[""] != policies["ask"] {
		t.Fatal("legacy panel escalated")
	}
}

func TestSessionDecisionScope(t *testing.T) {
	b, err := load(":memory:")
	if err != nil {
		t.Fatal(err)
	}
	defer b.db.Close()
	j := &Job{ID: "job", Status: "Approval", PromptID: "current"}
	b.jobs = []*Job{j}
	answers := make(chan Request, 1)
	b.live[j.ID] = &run{answers: answers}
	r := Request{Action: "allow-session", ID: j.ID, PromptID: "current", Text: "draft", Image: "private"}
	if call(t, b, r).Error == "" {
		t.Fatal("session decision accepted on one-time prompt")
	}
	j.SessionAllowed = true
	stale := r
	stale.PromptID = "old"
	if call(t, b, stale).Error == "" {
		t.Fatal("stale session approval")
	}
	if call(t, b, r).Error != "" || j.SessionAllowed {
		t.Fatal("approval not consumed")
	}
	if got := <-answers; got.Text != "" || got.Image != "" || got.Action != "allow-session" {
		t.Fatal(got)
	}
	if call(t, b, r).Error == "" {
		t.Fatal("replayed decision")
	}
}

func TestFullAccessRequiresExplicitModeAndConfirmation(t *testing.T) {
	dir := t.TempDir()
	t.Setenv("AGENTRY_BIGAGENT", "0")
	exe := filepath.Join(dir, "codex")
	t.Setenv("AGENTRY_CODEX", exe)
	if err := os.WriteFile(exe, []byte(`#!/usr/bin/env python3
import json,sys
input()
print('{"id":1,"result":{}}',flush=True)
input()
p=json.loads(input())["params"]
assert p["approvalPolicy"]=="never" and p["sandbox"]=="danger-full-access" and p["approvalsReviewer"]=="user"
print('{"id":2,"result":{"thread":{"id":"tid","ephemeral":true},"approvalPolicy":"on-request","sandbox":{"type":"workspaceWrite"},"approvalsReviewer":"user"}}', flush=True)
for msg in sys.stdin:
 open("unexpected-turn","w").close()
`), 0700); err != nil {
		t.Fatal(err)
	}
	b, err := load(":memory:")
	if err != nil {
		t.Fatal(err)
	}
	defer b.db.Close()
	root, _ := filepath.EvalSymlinks(dir)
	call(t, b, Request{Action: "project", Project: root})
	r := Request{Action: "new", Project: root, Text: "test", ApprovalMode: "unknown"}
	if result := call(t, b, r); result.Error == "" || len(result.Jobs) != 0 {
		t.Fatal(result)
	}
	r.ApprovalMode = "full"
	if result := call(t, b, r); result.Error != "" {
		t.Fatal(result.Error)
	}
	j := waitFor(t, b, "Failed")
	if j.ApprovalMode != "full" || j.Update != "Codex did not confirm the requested approval mode. Check Settings and your Codex version or account policy before retrying." {
		t.Fatal(j.Update)
	}
	if _, err := os.Stat(filepath.Join(dir, "unexpected-turn")); !os.IsNotExist(err) {
		t.Fatal("turn started")
	}
}
