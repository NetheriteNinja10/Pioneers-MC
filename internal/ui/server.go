// Package ui serves the launcher's web interface on localhost.
package ui

import (
	"context"
	"crypto/rand"
	"crypto/subtle"
	_ "embed"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strconv"
	"strings"
	"sync/atomic"
	"time"

	"pioneers-mc/eula"
	"pioneers-mc/internal/core"
	"pioneers-mc/internal/instance"
	"pioneers-mc/internal/launcher"
	"pioneers-mc/internal/mc"
	"pioneers-mc/internal/proc"
)

//go:embed web/index.html
var indexHTML []byte

type Server struct {
	L     *launcher.Launcher
	Token string
	Host  string // host:port the server answers on
	ping  atomic.Int64
}

func newToken() string {
	b := make([]byte, 16)
	_, _ = rand.Read(b)
	return hex.EncodeToString(b)
}

func New(l *launcher.Launcher) *Server {
	s := &Server{L: l, Token: newToken()}
	s.ping.Store(time.Now().UnixNano())
	return s
}

type errBody struct {
	Error string `json:"error"`
}

func writeJSON(w http.ResponseWriter, code int, v any) {
	w.Header().Set("Content-Type", "application/json")
	w.Header().Set("Cache-Control", "no-store")
	w.WriteHeader(code)
	_ = json.NewEncoder(w).Encode(v)
}

func fail(w http.ResponseWriter, code int, err error) { writeJSON(w, code, errBody{err.Error()}) }

func decode(r *http.Request, v any) error {
	return json.NewDecoder(http.MaxBytesReader(nil, r.Body, 1<<20)).Decode(v)
}

// Handler builds the HTTP routes.
func (s *Server) Handler() http.Handler {
	mux := http.NewServeMux()
	api := func(pattern string, needEULA bool, h http.HandlerFunc) {
		mux.HandleFunc(pattern, func(w http.ResponseWriter, r *http.Request) {
			if needEULA && !eula.Accepted(s.L.Dirs.Root) {
				fail(w, http.StatusForbidden, errors.New("you must accept the EULA first"))
				return
			}
			h(w, r)
		})
	}

	mux.HandleFunc("GET /{$}", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "text/html; charset=utf-8")
		w.Header().Set("Cache-Control", "no-store")
		w.Header().Set("Content-Security-Policy", "default-src 'self'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; frame-ancestors 'none'")
		w.Write(indexHTML)
	})

	api("GET /api/ping", false, func(w http.ResponseWriter, r *http.Request) {
		s.ping.Store(time.Now().UnixNano())
		writeJSON(w, 200, map[string]bool{"ok": true})
	})
	api("GET /api/state", false, s.state)
	api("POST /api/eula/accept", false, func(w http.ResponseWriter, r *http.Request) {
		if err := eula.Accept(s.L.Dirs.Root); err != nil {
			fail(w, 500, err)
			return
		}
		writeJSON(w, 200, map[string]bool{"accepted": true})
	})
	api("GET /api/versions", true, func(w http.ResponseWriter, r *http.Request) {
		vs, err := s.L.Versions(r.Context(), r.URL.Query().Get("all") == "1")
		if err != nil {
			fail(w, 502, err)
			return
		}
		writeJSON(w, 200, vs)
	})
	api("GET /api/loaders", true, func(w http.ResponseWriter, r *http.Request) {
		v := r.URL.Query().Get("mc")
		if v == "" {
			fail(w, 400, errors.New("mc is required"))
			return
		}
		writeJSON(w, 200, s.L.LoaderOptions(r.Context(), v))
	})
	api("GET /api/instances", true, func(w http.ResponseWriter, r *http.Request) {
		out := []any{}
		for _, in := range s.L.Store.List() {
			out = append(out, s.view(in))
		}
		writeJSON(w, 200, out)
	})
	api("POST /api/instances", true, s.create)
	api("GET /api/instances/{id}", true, func(w http.ResponseWriter, r *http.Request) {
		in, err := s.L.Store.Get(r.PathValue("id"))
		if err != nil {
			fail(w, 404, err)
			return
		}
		writeJSON(w, 200, s.view(in))
	})
	api("PUT /api/instances/{id}", true, s.update)
	api("DELETE /api/instances/{id}", true, func(w http.ResponseWriter, r *http.Request) {
		id := r.PathValue("id")
		if t := s.L.Tasks.ForInstance(id); t != nil && t.Active() {
			fail(w, 409, errors.New("instance is busy; stop it first"))
			return
		}
		if err := s.L.Store.Delete(id); err != nil {
			fail(w, 404, err)
			return
		}
		writeJSON(w, 200, map[string]bool{"ok": true})
	})
	api("POST /api/instances/{id}/launch", true, func(w http.ResponseWriter, r *http.Request) { s.start(w, r, true) })
	api("POST /api/instances/{id}/prepare", true, func(w http.ResponseWriter, r *http.Request) { s.start(w, r, false) })
	api("POST /api/instances/{id}/kill", true, func(w http.ResponseWriter, r *http.Request) {
		t := s.L.Tasks.ForInstance(r.PathValue("id"))
		if t == nil || !t.Active() {
			fail(w, 409, errors.New("nothing is running"))
			return
		}
		t.Kill()
		writeJSON(w, 200, map[string]bool{"ok": true})
	})
	api("POST /api/instances/{id}/duplicate", true, func(w http.ResponseWriter, r *http.Request) {
		var req struct{ Name string }
		_ = decode(r, &req)
		in, err := s.L.Store.Duplicate(r.PathValue("id"), req.Name)
		if err != nil {
			fail(w, 400, err)
			return
		}
		writeJSON(w, 200, s.view(in))
	})
	api("GET /api/instances/{id}/icon", true, func(w http.ResponseWriter, r *http.Request) {
		id := r.PathValue("id")
		if _, err := s.L.Store.Get(id); err != nil {
			fail(w, 404, err)
			return
		}
		b, err := os.ReadFile(s.L.Store.IconPath(id))
		if err != nil {
			fail(w, 404, errors.New("no icon"))
			return
		}
		w.Header().Set("Content-Type", "image/png")
		w.Header().Set("Cache-Control", "max-age=31536000, immutable")
		_, _ = w.Write(b)
	})
	api("PUT /api/instances/{id}/icon", true, func(w http.ResponseWriter, r *http.Request) {
		b, err := io.ReadAll(http.MaxBytesReader(w, r.Body, instance.MaxIconBytes+1))
		if err != nil || len(b) == 0 {
			fail(w, 400, errors.New("icon must be a PNG of at most 512 KB"))
			return
		}
		if err := s.L.Store.SetIcon(r.PathValue("id"), b); err != nil {
			fail(w, 400, err)
			return
		}
		in, _ := s.L.Store.Get(r.PathValue("id"))
		writeJSON(w, 200, s.view(in))
	})
	api("DELETE /api/instances/{id}/icon", true, func(w http.ResponseWriter, r *http.Request) {
		if err := s.L.Store.SetIcon(r.PathValue("id"), nil); err != nil {
			fail(w, 404, err)
			return
		}
		in, _ := s.L.Store.Get(r.PathValue("id"))
		writeJSON(w, 200, s.view(in))
	})
	api("POST /api/instances/{id}/open", true, s.open)
	api("GET /api/tasks/{id}", true, func(w http.ResponseWriter, r *http.Request) {
		t := s.L.Tasks.Get(r.PathValue("id"))
		if t == nil {
			fail(w, 404, errors.New("no such task"))
			return
		}
		since, _ := strconv.Atoi(r.URL.Query().Get("since"))
		writeJSON(w, 200, t.Snapshot(since))
	})
	api("GET /api/settings", true, func(w http.ResponseWriter, r *http.Request) { writeJSON(w, 200, s.L.Config()) })
	api("PUT /api/settings", true, func(w http.ResponseWriter, r *http.Request) {
		c := s.L.Config()
		if err := decode(r, &c); err != nil {
			fail(w, 400, err)
			return
		}
		if c.JavaPath != "" {
			if st, err := os.Stat(c.JavaPath); err != nil || st.IsDir() {
				fail(w, 400, errors.New("Java path does not point to a file"))
				return
			}
		}
		if err := s.L.SetConfig(c); err != nil {
			fail(w, 400, err)
			return
		}
		writeJSON(w, 200, c)
	})
	s.extras(api)
	return s.guard(mux)
}

// guard enforces the per-run token and a Host check (blocks DNS rebinding).
func (s *Server) guard(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if s.Host != "" {
			h := r.Host
			if h != s.Host && h != "localhost:"+strings.TrimPrefix(s.Host, "127.0.0.1:") {
				http.Error(w, "bad host", http.StatusForbidden)
				return
			}
		}
		if t := r.URL.Query().Get("t"); t != "" {
			if subtle.ConstantTimeCompare([]byte(t), []byte(s.Token)) == 1 {
				http.SetCookie(w, &http.Cookie{Name: "pmc", Value: s.Token, Path: "/", HttpOnly: true, SameSite: http.SameSiteStrictMode})
				http.Redirect(w, r, "/", http.StatusSeeOther)
				return
			}
		}
		c, err := r.Cookie("pmc")
		if err != nil || subtle.ConstantTimeCompare([]byte(c.Value), []byte(s.Token)) != 1 {
			http.Error(w, "Open Pioneers MC with the link it printed (it contains a one-time token).", http.StatusUnauthorized)
			return
		}
		next.ServeHTTP(w, r)
	})
}

func (s *Server) state(w http.ResponseWriter, r *http.Request) {
	acc := eula.Accepted(s.L.Dirs.Root)
	out := map[string]any{
		"version":   core.Version,
		"accepted":  acc,
		"os":        runtime.GOOS,
		"arch":      runtime.GOARCH,
		"root":      s.L.Dirs.Root,
		"supported": mc.Supported,
	}
	if !acc {
		out["eula"] = eula.Text
	} else {
		out["config"] = s.L.Config()
		out["java"] = s.L.Java.Installed()
	}
	writeJSON(w, 200, out)
}

type instanceView struct {
	*instance.Instance
	Status string  `json:"status"` // idle | preparing | running | failed
	TaskID string  `json:"taskId,omitempty"`
	Error  string  `json:"error,omitempty"`
	Stage  string  `json:"stage,omitempty"`
	Frac   float64 `json:"frac,omitempty"`
}

func (s *Server) view(in *instance.Instance) instanceView {
	v := instanceView{Instance: in, Status: "idle"}
	if t := s.L.Tasks.ForInstance(in.ID); t != nil {
		sn := t.Snapshot(1 << 30)
		v.TaskID = t.ID
		switch sn.State {
		case "preparing", "running":
			v.Status, v.Stage, v.Frac = string(sn.State), sn.Stage, sn.Frac
		case "failed":
			v.Status, v.Error = "failed", sn.Error
		}
	}
	return v
}

func (s *Server) create(w http.ResponseWriter, r *http.Request) {
	var in instance.Instance
	if err := decode(r, &in); err != nil {
		fail(w, 400, err)
		return
	}
	in.ID, in.VersionID = "", ""
	if err := s.L.NewInstance(r.Context(), &in); err != nil {
		fail(w, 400, err)
		return
	}
	// Start installing right away so Play is instant later.
	_, _, _ = s.L.Start(in.ID, false)
	writeJSON(w, 201, s.view(&in))
}

func (s *Server) update(w http.ResponseWriter, r *http.Request) {
	in, err := s.L.Store.Get(r.PathValue("id"))
	if err != nil {
		fail(w, 404, err)
		return
	}
	var req struct {
		Name     *string `json:"name"`
		MemoryMB *int    `json:"memoryMB"`
		JVMArgs  *string `json:"jvmArgs"`
		JavaPath *string `json:"javaPath"`
		Username *string `json:"username"`
		Width    *int    `json:"width"`
		Height   *int    `json:"height"`
		Client   *bool   `json:"client"`
	}
	if err := decode(r, &req); err != nil {
		fail(w, 400, err)
		return
	}
	if req.Name != nil {
		in.Name = *req.Name
	}
	if req.MemoryMB != nil {
		in.MemoryMB = *req.MemoryMB
	}
	if req.JVMArgs != nil {
		in.JVMArgs = *req.JVMArgs
	}
	if req.Client != nil {
		in.Client = req.Client
	}
	if req.JavaPath != nil {
		if p := strings.TrimSpace(*req.JavaPath); p != "" {
			if st, err := os.Stat(p); err != nil || st.IsDir() {
				fail(w, 400, errors.New("Java path does not point to a file"))
				return
			}
		}
		in.JavaPath = strings.TrimSpace(*req.JavaPath)
	}
	if req.Username != nil {
		in.Username = strings.TrimSpace(*req.Username)
	}
	if req.Width != nil {
		in.Width = max(0, *req.Width)
	}
	if req.Height != nil {
		in.Height = max(0, *req.Height)
	}
	if err := in.Validate(); err != nil {
		fail(w, 400, err)
		return
	}
	if err := s.L.Store.Save(in); err != nil {
		fail(w, 500, err)
		return
	}
	writeJSON(w, 200, s.view(in))
}

func (s *Server) start(w http.ResponseWriter, r *http.Request, play bool) {
	t, started, err := s.L.Start(r.PathValue("id"), play)
	if err != nil {
		fail(w, 404, err)
		return
	}
	code := 202
	if !started {
		code = 200
	}
	writeJSON(w, code, map[string]any{"taskId": t.ID, "started": started})
}

func (s *Server) open(w http.ResponseWriter, r *http.Request) {
	id := r.PathValue("id")
	if _, err := s.L.Store.Get(id); err != nil {
		fail(w, 404, err)
		return
	}
	var req struct{ What string }
	_ = decode(r, &req)
	game := s.L.Store.GameDir(id)
	dir := map[string]string{
		"":          game,
		"minecraft": game,
		"mods":      filepath.Join(game, "mods"),
		"jarmods":   filepath.Join(game, "jarmods"),
		"saves":     filepath.Join(game, "saves"),
		"config":    filepath.Join(game, "config"),
		"logs":      filepath.Join(game, "logs"),
	}[req.What]
	if dir == "" {
		fail(w, 400, errors.New("unknown folder"))
		return
	}
	_ = os.MkdirAll(dir, 0o755)
	if err := OpenPath(dir); err != nil {
		fail(w, 500, err)
		return
	}
	writeJSON(w, 200, map[string]string{"opened": dir})
}

// OpenPath opens a folder or URL with the OS default handler.
func OpenPath(p string) error {
	var cmd *exec.Cmd
	switch runtime.GOOS {
	case "windows":
		cmd = exec.Command("rundll32", "url.dll,FileProtocolHandler", p)
	case "darwin":
		cmd = exec.Command("open", p)
	default:
		cmd = exec.Command("xdg-open", p)
	}
	proc.HideWindow(cmd)
	if err := cmd.Start(); err != nil {
		return err
	}
	go cmd.Wait()
	return nil
}

// Options for Run.
type Options struct {
	Port      int
	NoBrowser bool
	Idle      time.Duration // exit when the page is closed for this long and nothing is running; 0 = never
	Ready     func(url string)
}

// Run serves the UI until ctx is cancelled (or the page has gone away).
func Run(ctx context.Context, l *launcher.Launcher, o Options) error {
	ln, err := net.Listen("tcp", fmt.Sprintf("127.0.0.1:%d", o.Port))
	if err != nil {
		return err
	}
	s := New(l)
	s.Host = ln.Addr().String()
	srv := &http.Server{Handler: s.Handler(), ReadHeaderTimeout: 10 * time.Second}
	url := fmt.Sprintf("http://%s/?t=%s", s.Host, s.Token)
	if o.Ready != nil {
		o.Ready(url)
	}
	if !o.NoBrowser {
		go OpenApp(url)
	}
	ctx, cancel := context.WithCancel(ctx)
	defer cancel()
	if o.Idle > 0 {
		go func() {
			t := time.NewTicker(5 * time.Second)
			defer t.Stop()
			for {
				select {
				case <-ctx.Done():
					return
				case <-t.C:
					if time.Since(time.Unix(0, s.ping.Load())) > o.Idle && !busy(l) {
						cancel()
						return
					}
				}
			}
		}()
	}
	go func() {
		<-ctx.Done()
		sc, c := context.WithTimeout(context.Background(), 3*time.Second)
		defer c()
		_ = srv.Shutdown(sc)
	}()
	if err := srv.Serve(ln); err != nil && !errors.Is(err, http.ErrServerClosed) {
		return err
	}
	return nil
}

func busy(l *launcher.Launcher) bool {
	for _, in := range l.Store.List() {
		if t := l.Tasks.ForInstance(in.ID); t != nil && t.Active() {
			return true
		}
	}
	return false
}
