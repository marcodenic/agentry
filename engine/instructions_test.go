package main

import (
	"context"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestPromptDefaultsAndReplacement(t *testing.T) {
	if !strings.HasPrefix(instructions(" \n"), strings.TrimSpace(defaultInstructions)) || !strings.Contains(defaultInstructions, "Agent 0") {
		t.Fatal("Missing built-in prompt")
	}
	custom := "Prefer small patches.\nCheck the result."
	prompt := instructions(custom)
	if !strings.HasPrefix(prompt, custom) || strings.Contains(prompt, strings.TrimSpace(defaultInstructions)) || !strings.Contains(prompt, "agentry_delegate") {
		t.Fatal(prompt)
	}
}

func TestWorkerModelChoice(t *testing.T) {
	for _, tc := range []struct{ model, decision, want string }{
		{"", "", "opus"}, {"opus", "", "opus"}, {"fable", "allow", "fable"}, {"fable", "deny", ""}, {"unknown", "", ""},
	} {
		t.Run(tc.model+tc.decision, func(t *testing.T) {
			project := t.TempDir()
			path := filepath.Join(project, "claude")
			err := os.WriteFile(path, []byte(`#!/usr/bin/env python3
import json,sys
sys.stdin.read()
with open('chosen','w') as f: f.write(sys.argv[sys.argv.index('--model')+1])
print(json.dumps(dict(type='result',result='Done')))
`), 0700)
			if err != nil {
				t.Fatal(err)
			}
			t.Setenv("AGENTRY_WORKER_MODEL", "")
			t.Setenv("AGENTRY_CLAUDE", path)
			b, err := load(":memory:")
			if err != nil {
				t.Fatal(err)
			}
			defer b.db.Close()
			j := &Job{ID: "job", Status: "Working", Project: project}
			b.jobs = []*Job{j}
			live := &run{ctx: context.Background(), answers: make(chan Request, 1)}
			b.live[j.ID] = live
			args := obj{"task": "Inspect this project", "readOnly": true}
			if tc.model != "" {
				args["model"] = tc.model
			}
			done := make(chan obj, 1)
			go func() {
				result, _ := b.handleRequest(j, live, "item/tool/call", obj{"tool": "agentry_delegate", "arguments": args})
				done <- result
			}()
			if tc.decision != "" {
				pending := waitFor(t, b, "Approval")
				if pending.SessionAllowed || !strings.Contains(pending.Question, "Fable") || !strings.Contains(pending.Question, "credits") {
					t.Fatal(pending.Question)
				}
				if r := call(t, b, Request{Action: tc.decision, ID: j.ID, PromptID: pending.PromptID}); r.Error != "" {
					t.Fatal(r.Error)
				}
			}
			result := <-done
			model, err := os.ReadFile(filepath.Join(project, "chosen"))
			if result["success"] != (tc.want != "") || string(model) != tc.want || (tc.want == "" && !os.IsNotExist(err)) {
				t.Fatal(result, string(model), err)
			}
		})
	}
}
