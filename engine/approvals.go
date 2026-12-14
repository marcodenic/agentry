package main

// The panel sends a mode name only when starting a fresh Codex session.
// Keep older panels on manual review until they expose the choice.
type approvalPolicy struct {
	approval, reviewer, sandbox, reportedSandbox string
}

var policies = map[string]approvalPolicy{
	"":     {"on-request", "user", "workspace-write", "workspaceWrite"},
	"ask":  {"on-request", "user", "workspace-write", "workspaceWrite"},
	"auto": {"on-request", "auto_review", "workspace-write", "workspaceWrite"},
	"full": {"never", "user", "danger-full-access", "dangerFullAccess"},
}

func (p approvalPolicy) confirmed(result obj) bool {
	return str(result, "approvalPolicy") == p.approval &&
		str(result, "approvalsReviewer") == p.reviewer &&
		str(object(result, "sandbox"), "type") == p.reportedSandbox
}
