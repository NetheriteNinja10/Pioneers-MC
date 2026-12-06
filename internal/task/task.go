// Package task tracks long-running work (installs, launches) so the UI and
// CLI can show progress and a live log.
package task

import (
	"context"
	"fmt"
	"strings"
	"sync"
	"time"
)

// Reporter is what slow operations report progress to.
type Reporter interface {
	Stage(name string)
	Frac(f float64)
	Logf(format string, args ...any)
}

type nop struct{}

func (nop) Stage(string)        {}
func (nop) Frac(float64)        {}
func (nop) Logf(string, ...any) {}

// Nop discards everything.
var Nop Reporter = nop{}

type State string

const (
	Preparing State = "preparing"
	Running   State = "running"
	Done      State = "done"
	Failed    State = "failed"
)

const maxLines = 20000

type Task struct {
	ID       string
	Instance string
	Started  time.Time
	Ctx      context.Context
	Cancel   context.CancelFunc

	mu    sync.Mutex
	state State
	stage string
	frac  float64
	lines []string
	base  int // absolute index of lines[0]
	err   string
	exit  int
	kill  func()
}

type Snapshot struct {
	ID       string   `json:"id"`
	Instance string   `json:"instance"`
	State    State    `json:"state"`
	Stage    string   `json:"stage"`
	Frac     float64  `json:"frac"`
	Lines    []string `json:"lines"`
	Next     int      `json:"next"`
	Error    string   `json:"error,omitempty"`
	ExitCode int      `json:"exitCode"`
}

func (t *Task) Stage(s string) {
	t.mu.Lock()
	t.stage, t.frac = s, 0
	t.mu.Unlock()
	t.Logf("== %s", s)
}

func (t *Task) Frac(f float64) {
	t.mu.Lock()
	t.frac = f
	t.mu.Unlock()
}

func (t *Task) Logf(format string, args ...any) {
	msg := fmt.Sprintf(format, args...)
	t.mu.Lock()
	defer t.mu.Unlock()
	for _, l := range strings.Split(strings.TrimRight(msg, "\r\n"), "\n") {
		t.lines = append(t.lines, strings.TrimRight(l, "\r"))
	}
	if over := len(t.lines) - maxLines; over > 0 {
		t.lines = t.lines[over:]
		t.base += over
	}
}

func (t *Task) SetState(s State) { t.mu.Lock(); t.state = s; t.mu.Unlock() }
func (t *Task) SetKill(f func()) { t.mu.Lock(); t.kill = f; t.mu.Unlock() }

func (t *Task) Finish(err error, exit int) {
	t.mu.Lock()
	t.exit = exit
	if err != nil {
		t.state, t.err = Failed, err.Error()
	} else {
		t.state = Done
	}
	t.mu.Unlock()
}

// Kill stops the game process or cancels preparation.
func (t *Task) Kill() {
	t.mu.Lock()
	k := t.kill
	t.mu.Unlock()
	if k != nil {
		k()
	}
	if t.Cancel != nil {
		t.Cancel()
	}
}

func (t *Task) Active() bool {
	t.mu.Lock()
	defer t.mu.Unlock()
	return t.state == Preparing || t.state == Running
}

func (t *Task) State() State { t.mu.Lock(); defer t.mu.Unlock(); return t.state }

func (t *Task) Snapshot(since int) Snapshot {
	t.mu.Lock()
	defer t.mu.Unlock()
	if since < t.base {
		since = t.base
	}
	lines := []string{} // never nil: the UI reads .length
	if i := since - t.base; i < len(t.lines) {
		lines = append(lines, t.lines[i:]...)
	}
	return Snapshot{t.ID, t.Instance, t.state, t.stage, t.frac, lines, t.base + len(t.lines), t.err, t.exit}
}

// Manager owns the set of tasks, at most one active per instance.
type Manager struct {
	mu     sync.Mutex
	tasks  map[string]*Task
	byInst map[string]*Task
	n      int
}

func NewManager() *Manager {
	return &Manager{tasks: map[string]*Task{}, byInst: map[string]*Task{}}
}

// Start registers a new task for an instance. It returns the existing active
// task (and false) if the instance is already busy.
func (m *Manager) Start(instance string) (*Task, bool) {
	m.mu.Lock()
	defer m.mu.Unlock()
	if t := m.byInst[instance]; t != nil && t.Active() {
		return t, false
	}
	m.n++
	ctx, cancel := context.WithCancel(context.Background())
	t := &Task{ID: fmt.Sprintf("t%d", m.n), Instance: instance, Started: time.Now(), Ctx: ctx, Cancel: cancel, state: Preparing}
	m.tasks[t.ID] = t
	m.byInst[instance] = t
	// keep memory bounded: forget old finished tasks
	if len(m.tasks) > 64 {
		for id, old := range m.tasks {
			if !old.Active() && old != t && m.byInst[old.Instance] != old {
				delete(m.tasks, id)
			}
		}
	}
	return t, true
}

func (m *Manager) Get(id string) *Task { m.mu.Lock(); defer m.mu.Unlock(); return m.tasks[id] }

// ForInstance returns the latest task of an instance (active or not).
func (m *Manager) ForInstance(id string) *Task {
	m.mu.Lock()
	defer m.mu.Unlock()
	return m.byInst[id]
}
