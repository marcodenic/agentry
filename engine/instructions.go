package main

import (
	_ "embed"
	"fmt"
	"os"
	"strings"
)

//go:embed AGENTRY.md
var defaultInstructions string

// The editable brief sets working preferences. Keep the tool protocol and
// boundaries in effect even when the user replaces the entire brief.
func instructions(brief string) string {
	return fallback(strings.TrimSpace(brief), strings.TrimSpace(defaultInstructions)) + `

## Agentry tools and boundaries
Use agentry_delegate for one bounded task. Set readOnly for investigation or review. Use agentry_research for two or three independent read-only tasks in parallel. The model argument selects a Claude Code alias for the call. The default is opus. Fable requires approval because it can spend usage credits. Respect denials. Do not launch other harnesses via shell.
Use agentry_ask when you need a user decision. Treat earlier messages as history, not permission for new actions. Recheck the current files. Stay in the selected checkout on its current branch. Never create worktrees or switch branches. Do not commit, publish, or send messages unless explicitly requested.`
}

func modelOption() obj {
	return obj{"type": "string", "enum": []string{"opus", "fable"}, "description": "Claude Code alias for this call. Defaults to opus. Fable may use extra credits and requires user approval."}
}

// Keep explicit local pins, including those on jobs from older versions.
// A model proposed by the lead must never become an arbitrary CLI argument.
func (b *board) delegate(j *Job, live *run, tasks []string, readOnly bool, args obj) (obj, error) {
	model := "opus"
	if _, supplied := args["model"]; supplied {
		model = str(args, "model")
		if model != "opus" && model != "fable" {
			return toolResult("Choose opus or fable.", false), nil
		}
	}
	model = fallback(j.WorkerModel, fallback(os.Getenv("AGENTRY_WORKER_MODEL"), model))
	if strings.Contains(strings.ToLower(model), "fable") {
		scope := "one read-only task"
		if !readOnly {
			scope = "one task with file edits enabled"
		} else if len(tasks) > 1 {
			scope = fmt.Sprintf("%d read-only tasks", len(tasks))
		}
		question := fmt.Sprintf("Use Claude Fable for %s? This may spend extra usage credits.\n\n%s", scope, strings.Join(tasks, "\n\n"))
		answer, err := b.ask(j, live, oncePrompt, question)
		if err != nil {
			return nil, err
		}
		if answer.Action != "allow" {
			return toolResult("Fable declined. Continue without Fable.", false), nil
		}
	}
	return b.team(j, live.ctx, tasks, readOnly, model), nil
}
