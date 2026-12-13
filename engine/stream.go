package main

import (
	"strings"
	"time"
)

// A stream update always contains the entire in-progress item. A slow window
// can skip revisions without losing text or replaying old deltas.
type StreamUpdate struct {
	ID, StreamID, Stream string
}

// Board changes and watch registration share the board lock. Release it while
// waiting so a pending watch can never block a send or progress notification.
func (b *board) wait(r Request) {
	if r.Revision != b.revision {
		return
	}
	if b.changed == nil {
		b.changed = make(chan struct{})
	}
	changed := b.changed
	ms := r.WaitMS
	if ms <= 0 {
		ms = 800
	}
	b.Unlock()
	select {
	case <-changed:
	case <-time.After(time.Duration(min(ms, 2000)) * time.Millisecond):
	}
	b.Lock()
}
func (b *board) notify(revision string) {
	b.revision = revision
	if b.changed != nil {
		close(b.changed)
		b.changed = nil
	}
}

// The revision prefix changes on any durable write. Only send the lightweight
// stream payload if the client already has the same history and job states.
func (b *board) streamUpdates(revision string) []StreamUpdate {
	base, _, streaming := strings.Cut(b.revision, ":")
	previous, _, _ := strings.Cut(revision, ":")
	if !streaming || previous != base || revision == b.revision {
		return nil
	}
	var updates []StreamUpdate
	for _, j := range b.jobs {
		if j.StreamID != "" {
			updates = append(updates, StreamUpdate{ID: j.ID, StreamID: j.StreamID, Stream: j.Stream})
		}
	}
	return updates
}

// One reply per turn. Only the Codex reader writes the builder. Windows read
// immutable string snapshots under the board lock, never the builder itself.
type assistantReply struct {
	text      strings.Builder
	id, final string
	completed map[string]bool
}

func (a *assistantReply) delta(b *board, j *Job, id, text string) {
	if text == "" || a.completed[id] {
		return
	}
	if a.id == "" || id != "" && id != a.id {
		a.text.Reset()
		a.id = id
		if a.id == "" {
			a.id = uid()
		}
	}
	a.text.WriteString(text)
	b.Lock()
	j.StreamID, j.Stream = a.id, a.text.String()
	base, _, _ := strings.Cut(b.revision, ":")
	b.notify(base + ":" + uid())
	b.Unlock()
}

// Replace partial text atomically with a single durable event. The completed
// item is authoritative, including when this Codex version emits no deltas.
func (a *assistantReply) complete(b *board, j *Job, id, text, phase string) {
	if a.completed[id] {
		return
	}
	if id != "" {
		if a.completed == nil {
			a.completed = map[string]bool{}
		}
		a.completed[id] = true
	}
	id = fallback(a.id, id)
	text = fallback(text, a.text.String())
	a.text.Reset()
	a.id = ""
	if text == "" {
		return
	}
	if phase != "commentary" {
		a.final = text
	}
	b.Lock()
	defer b.Unlock()
	j.StreamID, j.Stream = "", ""
	j.Events = append(j.Events, Event{Who: "Agent 0", Text: text, At: time.Now().Unix(), StreamID: id})
	j.Status = "Working"
	j.Update = shorten(text, 240)
	b.save(j)
	if phase == "commentary" {
		publish(j)
	}
}
