package main

import (
	"database/sql"
	"encoding/json"
	"net"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"syscall"
	"testing"
	"time"
)

// The test executable also runs as the service and its supervisors.
func TestMain(m *testing.M) {
	if len(os.Args) >= 3 && os.Args[1] == "--supervise" {
		main()
		return
	}
	if len(os.Args) == 3 && os.Args[1] == "--test-service" {
		os.Args = []string{os.Args[0], os.Args[2]}
		main()
		return
	}
	os.Setenv("GORACE", os.Getenv("GORACE")+" atexit_sleep_ms=0")
	os.Exit(m.Run())
}

// Unlike the lead, a worker reads its entire brief up front. Losing stdin
// when the service dies cannot by itself prevent later writes.
const waitingWorker = `#!/usr/bin/env python3
import os,sys,time
sys.stdin.read()
with open("worker.pid","w") as f: f.write(str(os.getpid()))
for i in range(1000):
 if os.path.exists("resume"):
  open("unexpected-write","w").close()
  break
 time.sleep(.01)
`

func TestServiceStopsDelegatedWriter(t *testing.T) {
	for _, mode := range []string{"stop", "crash", "storage"} {
		t.Run(mode, func(t *testing.T) {
			// Keep well under the macOS sockaddr_un path length limit.
			dir, err := os.MkdirTemp("", "ag-")
			if err != nil {
				t.Fatal(err)
			}
			defer os.RemoveAll(dir)
			file := func(name string) string { return filepath.Join(dir, name) }
			for name, script := range map[string]string{"codex": fakeLead, "claude": waitingWorker} {
				if err := os.WriteFile(file(name), []byte(script), 0700); err != nil {
					t.Fatal(err)
				}
			}
			t.Setenv("AGENTRY_CODEX", file("codex"))
			t.Setenv("AGENTRY_CLAUDE", file("claude"))
			t.Setenv("AGENTRY_BIGAGENT", "0")
			self, err := os.Executable()
			if err != nil {
				t.Fatal(err)
			}
			var service *exec.Cmd
			defer func() {
				if service != nil && service.Process != nil && service.ProcessState == nil {
					service.Process.Kill()
					service.Wait()
				}
			}()
			start := func() {
				t.Helper()
				service = exec.Command(self, "--test-service", dir)
				service.Stderr = os.Stderr
				if err := service.Start(); err != nil {
					t.Fatal(err)
				}
			}
			rpc := func(r Request) Result {
				t.Helper()
				deadline := time.Now().Add(5 * time.Second)
				for {
					conn, err := net.Dial("unix", file("service.sock"))
					if err != nil {
						if time.Now().After(deadline) {
							t.Fatal(err)
						}
						time.Sleep(10 * time.Millisecond)
						continue
					}
					defer conn.Close()
					conn.SetDeadline(deadline)
					if err = json.NewEncoder(conn).Encode(r); err != nil {
						t.Fatal(err)
					}
					var res Result
					if err = json.NewDecoder(conn).Decode(&res); err != nil {
						t.Fatal(err)
					}
					if res.Error != "" {
						t.Fatal(res.Error)
					}
					return res
				}
			}
			start()
			rpc(Request{Action: "project", Project: dir})
			id := rpc(Request{Action: "new", Project: dir, Text: "Fix the bug"}).Selected
			deadline := time.Now().Add(5 * time.Second)
			var pid int
			for pid == 0 {
				buf, _ := os.ReadFile(file("worker.pid"))
				pid, _ = strconv.Atoi(string(buf))
				if time.Now().After(deadline) {
					t.Fatal("worker did not start", rpc(Request{Action: "list"}).Jobs[0])
				}
				time.Sleep(time.Millisecond * 10)
			}
			queued := rpc(Request{Action: "send", ID: id, Text: "queued during delegation"})
			index := len(queued.Jobs[0].Events) - 1
			switch mode {
			case "stop":
				rpc(Request{Action: "stop", ID: id})
			case "crash":
				if err := service.Process.Kill(); err != nil {
					t.Fatal(err)
				}
				service.Wait()
				start()
			case "storage":
				db, err := sql.Open("sqlite", file("jobs.sqlite"))
				if err != nil {
					t.Fatal(err)
				}
				defer db.Close()
				if _, err = db.Exec("CREATE TRIGGER fail BEFORE UPDATE ON jobs BEGIN SELECT RAISE(FAIL, 'test storage failure'); END"); err != nil {
					t.Fatal(err)
				}
				conn, err := net.Dial("unix", file("service.sock"))
				if err != nil {
					t.Fatal(err)
				}
				conn.SetDeadline(time.Now().Add(3 * time.Second))
				if err = json.NewEncoder(conn).Encode(Request{Action: "send", ID: id, Text: "fail save"}); err != nil {
					t.Fatal(err)
				}
				if err = json.NewDecoder(conn).Decode(&Result{}); err == nil {
					t.Fatal("storage failure acknowledged")
				}
				conn.Close()
				if err = service.Wait(); err == nil {
					t.Fatal("expected storage failure")
				}
				if _, err = db.Exec("DROP TRIGGER fail"); err != nil {
					t.Fatal(err)
				}
				start()
			}
			deadline = time.Now().Add(5 * time.Second)
			for {
				j := rpc(Request{Action: "list"}).Jobs[0]
				if j.Status == "Stopped" {
					if j.Events[index].Delivery != "unsent" {
						t.Fatal(j.Events)
					}
					break
				}
				if time.Now().After(deadline) {
					t.Fatal(j)
				}
				time.Sleep(time.Millisecond * 10)
			}
			if err := syscall.Kill(pid, 0); err != syscall.ESRCH {
				t.Fatalf("worker %d still running at Stopped: %v", pid, err)
			}
			if err := os.WriteFile(file("resume"), nil, 0600); err != nil {
				t.Fatal(err)
			}
			time.Sleep(time.Millisecond * 50)
			if _, err := os.Stat(file("unexpected-write")); !os.IsNotExist(err) {
				t.Fatal("orphan wrote after stop")
			}
		})
	}
}
