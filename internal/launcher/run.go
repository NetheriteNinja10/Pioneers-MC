package launcher

import (
	"bufio"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"sync"
	"sync/atomic"
	"time"

	"pioneers-mc/internal/proc"
	"pioneers-mc/internal/task"
)

func readJSON(path string, v any) error {
	b, err := os.ReadFile(path)
	if err != nil {
		return err
	}
	return json.Unmarshal(b, v)
}

// Start prepares an instance in the background and, when play is true,
// launches the game afterwards. It returns the task to follow; if the
// instance is already busy the existing task is returned and started is false.
func (l *Launcher) Start(ref string, play bool) (t *task.Task, started bool, err error) {
	return l.startWith(ref, play, nil)
}

// startWith is Start plus an optional step that runs first (used to unpack a
// modpack into a freshly created instance).
func (l *Launcher) startWith(ref string, play bool, pre func(context.Context, task.Reporter) error) (t *task.Task, started bool, err error) {
	in, err := l.Store.Find(ref)
	if err != nil {
		return nil, false, err
	}
	t, ok := l.Tasks.Start(in.ID)
	if !ok {
		return t, false, nil
	}
	go l.run(t, in.ID, play, pre)
	return t, true, nil
}

func (l *Launcher) run(t *task.Task, id string, play bool, pre func(context.Context, task.Reporter) error) {
	ctx := t.Ctx
	in, err := l.Store.Get(id)
	if err != nil {
		t.Finish(err, 0)
		return
	}
	if pre != nil {
		if err := pre(ctx, t); err != nil {
			if ctx.Err() != nil {
				t.Logf("Cancelled.")
				t.Finish(nil, 0)
				return
			}
			t.Logf("ERROR: %v", err)
			t.Finish(err, 0)
			return
		}
	}
	plan, err := l.Prepare(ctx, in, t)
	if err != nil {
		if ctx.Err() != nil { // the user cancelled: not a failure
			t.Logf("Cancelled.")
			t.Finish(nil, 0)
			return
		}
		t.Logf("ERROR: %v", err)
		t.Finish(err, 0)
		return
	}
	if !play {
		t.Stage("Ready")
		t.Frac(1)
		t.Finish(nil, 0)
		return
	}

	t.Stage("Running Minecraft")
	t.Logf("$ %s %s", plan.Java, joinArgs(plan.Args))
	in.LastPlayed = time.Now().UTC()
	_ = l.Store.Save(in)

	cmd := exec.Command(plan.Java, plan.Args...)
	cmd.Dir = plan.Dir
	cmd.Env = os.Environ()
	cmd.WaitDelay = 3 * time.Second // a killed game must not hang on pipes held by stray children
	proc.HideWindow(cmd)
	pr, pw := io.Pipe()
	cmd.Stdout, cmd.Stderr = pw, pw

	logDir := filepath.Join(l.Store.Dir, id, "logs")
	_ = os.MkdirAll(logDir, 0o755)
	var logf *os.File
	if f, err := os.Create(filepath.Join(logDir, "launcher-latest.log")); err == nil {
		logf = f
		defer f.Close()
	}

	if err := cmd.Start(); err != nil {
		pw.Close()
		t.Logf("ERROR: cannot start Java: %v", err)
		t.Finish(fmt.Errorf("cannot start Java: %w", err), 0)
		return
	}
	t.SetState(task.Running)
	var once sync.Once
	var stopped atomic.Bool
	stop := func() { once.Do(func() { stopped.Store(true); _ = cmd.Process.Kill() }) }
	t.SetKill(stop)

	var wg sync.WaitGroup
	wg.Add(1)
	go func() {
		defer wg.Done()
		sc := bufio.NewScanner(pr)
		sc.Buffer(make([]byte, 64<<10), 4<<20)
		var lf LogFormatter
		for sc.Scan() {
			if logf != nil {
				fmt.Fprintln(logf, sc.Text())
			}
			for _, line := range lf.Feed(sc.Text()) {
				t.Logf("%s", line)
			}
		}
	}()
	// Cancelling the task while the game runs kills it.
	go func() {
		select {
		case <-ctx.Done():
			stop()
		case <-waitCh(&wg):
		}
	}()
	werr := cmd.Wait()
	pw.Close()
	wg.Wait()

	code := 0
	var ee *exec.ExitError
	if errors.As(werr, &ee) {
		code = ee.ExitCode()
	}
	if stopped.Load() {
		t.Logf("Minecraft was stopped.")
		t.Finish(nil, code)
		return
	}
	t.Logf("Minecraft exited with code %d", code)
	if werr != nil {
		t.Finish(fmt.Errorf("Minecraft exited with code %d", code), code)
		return
	}
	t.Finish(nil, 0)
}

func waitCh(wg *sync.WaitGroup) <-chan struct{} {
	c := make(chan struct{})
	go func() { wg.Wait(); close(c) }()
	return c
}

func joinArgs(a []string) string {
	s := ""
	for i, x := range a {
		if i > 0 {
			s += " "
		}
		if x == "" || containsSpace(x) {
			s += fmt.Sprintf("%q", x)
		} else {
			s += x
		}
	}
	return s
}

func containsSpace(s string) bool {
	for _, r := range s {
		if r == ' ' || r == '\t' {
			return true
		}
	}
	return false
}
