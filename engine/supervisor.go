package main

import (
	"context"
	"io"
	"log"
	"os"
	"os/exec"
	"syscall"
)

// The service owns the only write end. Closing it on cancellation and
// losing it on a crash take exactly the same path in the supervisor.
func (b *board) process(ctx context.Context, dir, exe string, args ...string) (*exec.Cmd, func(), error) {
	self, err := os.Executable()
	if err != nil {
		return nil, nil, err
	}
	reader, writer, err := os.Pipe()
	if err != nil {
		return nil, nil, err
	}
	cmd := exec.CommandContext(ctx, self, append([]string{"--supervise", exe}, args...)...)
	cmd.Dir = dir
	cmd.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}
	cmd.ExtraFiles = []*os.File{reader}
	if b.serviceLock != nil {
		// A replacement service must not accept jobs before every old
		// provider has been stopped and reaped, even after SIGKILL.
		cmd.ExtraFiles = append(cmd.ExtraFiles, b.serviceLock)
	}
	cmd.Cancel = writer.Close
	return cmd, func() { reader.Close(); writer.Close() }, nil
}

// This process has a separate lifetime from the service and the provider.
// Never pass the control pipe or service lock down to a CLI or its tools.
func supervise(args []string) {
	control := os.NewFile(3, "service-lifetime")
	syscall.CloseOnExec(3)
	syscall.CloseOnExec(4)
	cmd := exec.Command(args[0], args[1:]...)
	cmd.Stdin, cmd.Stdout, cmd.Stderr = os.Stdin, os.Stdout, os.Stderr
	cmd.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}
	if err := cmd.Start(); err != nil {
		log.Fatal(err)
	}
	gone := make(chan struct{})
	go func() {
		io.Copy(io.Discard, control)
		close(gone)
	}()
	done := make(chan error, 1)
	go func() { done <- cmd.Wait() }()
	select {
	case <-gone:
		if err := syscall.Kill(-cmd.Process.Pid, syscall.SIGKILL); err != nil && err != syscall.ESRCH {
			log.Print("Stop provider: ", err)
		}
		<-done
	case err := <-done:
		// The provider can exit first on stdin EOF. Clean up any tools
		// left in its process group before relinquishing the lock.
		syscall.Kill(-cmd.Process.Pid, syscall.SIGKILL)
		if err != nil {
			log.Fatal(err)
		}
	}
}
