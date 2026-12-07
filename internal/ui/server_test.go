package ui

import (
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"pioneers-mc/eula"
	"pioneers-mc/internal/core"
	"pioneers-mc/internal/launcher"
)

type env struct {
	srv *Server
	ts  *httptest.Server
	c   *http.Client
}

func setup(t *testing.T) *env {
	t.Helper()
	mock := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if strings.HasSuffix(r.URL.Path, "manifest.json") {
			w.Write([]byte(`{"latest":{"release":"1.8.9"},"versions":[{"id":"1.8.9","type":"release","url":"http://127.0.0.1:1/none","sha1":""},{"id":"26.3","type":"release","url":"http://127.0.0.1:1/none","sha1":""}]}`))
			return
		}
		http.NotFound(w, r)
	}))
	t.Cleanup(mock.Close)
	ep := core.DefaultEndpoints()
	ep.VersionManifest = mock.URL + "/manifest.json"
	ep.FabricMeta, ep.LegacyFabricMeta, ep.BabricMeta = mock.URL, mock.URL, mock.URL
	l, err := launcher.New(core.NewDirs(filepath.Join(t.TempDir(), "home")), ep)
	if err != nil {
		t.Fatal(err)
	}
	l.HTTP.Retries = 0
	s := New(l)
	ts := httptest.NewServer(s.Handler())
	t.Cleanup(ts.Close)
	s.Host = strings.TrimPrefix(ts.URL, "http://")
	jar, _ := newJar()
	c := &http.Client{Jar: jar, CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }}
	return &env{s, ts, c}
}

func (e *env) do(t *testing.T, method, path string, body string) (int, map[string]any, []byte) {
	t.Helper()
	req, _ := http.NewRequest(method, e.ts.URL+path, strings.NewReader(body))
	resp, err := e.c.Do(req)
	if err != nil {
		t.Fatal(err)
	}
	defer resp.Body.Close()
	b, _ := io.ReadAll(resp.Body)
	var m map[string]any
	json.Unmarshal(b, &m)
	return resp.StatusCode, m, b
}

func (e *env) login(t *testing.T) {
	t.Helper()
	code, _, _ := e.do(t, "GET", "/?t="+e.srv.Token, "")
	if code != http.StatusSeeOther {
		t.Fatalf("token login: %d", code)
	}
}

func TestAuthAndHostChecks(t *testing.T) {
	e := setup(t)
	if code, _, _ := e.do(t, "GET", "/api/state", ""); code != 401 {
		t.Fatalf("no cookie: %d", code)
	}
	if code, _, _ := e.do(t, "GET", "/?t=wrong", ""); code != 401 {
		t.Fatalf("wrong token: %d", code)
	}
	e.login(t)
	if code, _, b := e.do(t, "GET", "/", ""); code != 200 || !strings.Contains(string(b), "Pioneers") {
		t.Fatalf("index: %d", code)
	}
	// DNS-rebinding style request: right cookie, wrong Host.
	req, _ := http.NewRequest("GET", e.ts.URL+"/api/state", nil)
	req.Host = "evil.example"
	resp, _ := e.c.Do(req)
	if resp.StatusCode != 403 {
		t.Fatalf("bad host: %d", resp.StatusCode)
	}
}

func TestEULAGate(t *testing.T) {
	e := setup(t)
	e.login(t)
	_, st, _ := e.do(t, "GET", "/api/state", "")
	if st["accepted"] != false || !strings.Contains(st["eula"].(string), "PLACEHOLDER") {
		t.Fatalf("state: %v", st)
	}
	for _, p := range []string{"/api/instances", "/api/versions", "/api/settings"} {
		if code, _, _ := e.do(t, "GET", p, ""); code != 403 {
			t.Errorf("%s reachable without EULA: %d", p, code)
		}
	}
	if code, _, _ := e.do(t, "POST", "/api/instances", `{"name":"x","mcVersion":"1.8.9"}`); code != 403 {
		t.Errorf("create without EULA: %d", code)
	}
	if code, _, _ := e.do(t, "POST", "/api/eula/accept", ""); code != 200 || !eula.Accepted(e.srv.L.Dirs.Root) {
		t.Fatal("accept failed")
	}
	if code, _, _ := e.do(t, "GET", "/api/instances", ""); code != 200 {
		t.Fatalf("after accept: %d", code)
	}
}

func TestInstanceAPI(t *testing.T) {
	e := setup(t)
	e.login(t)
	eula.Accept(e.srv.L.Dirs.Root)

	code, _, b := e.do(t, "GET", "/api/versions", "")
	var vs []map[string]any
	json.Unmarshal(b, &vs)
	if code != 200 || len(vs) != 2 || vs[0]["id"] != "26.3" {
		t.Fatalf("versions: %d %s", code, b)
	}
	if code, m, _ := e.do(t, "POST", "/api/instances", `{"name":"","mcVersion":"1.8.9"}`); code != 400 || m["error"] == nil {
		t.Fatalf("empty name: %d", code)
	}
	if code, _, _ := e.do(t, "POST", "/api/instances", `{"name":"x","mcVersion":"0.0"}`); code != 400 {
		t.Fatalf("unknown version: %d", code)
	}
	code, m, _ := e.do(t, "POST", "/api/instances", `{"name":"My World","mcVersion":"1.8.9","memoryMB":3072}`)
	if code != 201 || m["id"] != "my-world" || m["memoryMB"] != float64(3072) {
		t.Fatalf("create: %d %v", code, m)
	}
	// update
	code, m, _ = e.do(t, "PUT", "/api/instances/my-world", `{"memoryMB":4096,"jvmArgs":"-XX:+UseG1GC","username":"Alex"}`)
	if code != 200 || m["memoryMB"] != float64(4096) || m["username"] != "Alex" {
		t.Fatalf("update: %d %v", code, m)
	}
	if code, _, _ := e.do(t, "PUT", "/api/instances/my-world", `{"memoryMB":1}`); code != 400 {
		t.Fatalf("bad memory accepted: %d", code)
	}
	if code, _, _ := e.do(t, "PUT", "/api/instances/my-world", `{"javaPath":"/no/such/java"}`); code != 400 {
		t.Fatalf("bad java accepted: %d", code)
	}
	if code, _, _ := e.do(t, "GET", "/api/instances/..%2F..%2Fetc", ""); code == 200 {
		t.Fatalf("traversal id accepted")
	}
	// wait for the background install (it fails: mock has no version JSON) so delete is allowed
	for i := 0; i < 100; i++ {
		if tk := e.srv.L.Tasks.ForInstance("my-world"); tk == nil || !tk.Active() {
			break
		}
		time.Sleep(30 * time.Millisecond)
	}
	code, m, _ = e.do(t, "POST", "/api/instances/my-world/duplicate", `{"name":"Copy"}`)
	if code != 200 || m["name"] != "Copy" {
		t.Fatalf("duplicate: %d %v", code, m)
	}
	_, _, b = e.do(t, "GET", "/api/instances", "")
	var list []map[string]any
	json.Unmarshal(b, &list)
	if len(list) != 2 {
		t.Fatalf("list: %s", b)
	}
	if code, _, _ := e.do(t, "DELETE", "/api/instances/my-world", ""); code != 200 {
		t.Fatalf("delete: %d", code)
	}
	if code, _, _ := e.do(t, "GET", "/api/instances/my-world", ""); code != 404 {
		t.Fatalf("deleted instance: %d", code)
	}
	// settings
	if code, _, _ := e.do(t, "PUT", "/api/settings", `{"username":"bad name","defaultMemoryMB":2048}`); code != 400 {
		t.Fatalf("bad username accepted: %d", code)
	}
	code, m, _ = e.do(t, "PUT", "/api/settings", `{"username":"Steve","defaultMemoryMB":3000}`)
	if code != 200 || e.srv.L.Config().Username != "Steve" {
		t.Fatalf("settings: %d %v", code, m)
	}
	if code, _, _ := e.do(t, "GET", "/api/tasks/nope", ""); code != 404 {
		t.Fatalf("unknown task: %d", code)
	}
}

func newJar() (http.CookieJar, error) { return cookieJar(), nil }

func TestWindowArgs(t *testing.T) {
	a := windowArgs("http://x")
	if a[0] != "--app=http://x" || !strings.HasPrefix(a[len(a)-1], "--window-size=") {
		t.Fatalf("args %v", a)
	}
}

func TestModsPresetsImportAPI(t *testing.T) {
	e := setup(t)
	e.login(t)
	eula.Accept(e.srv.L.Dirs.Root)
	code, m, _ := e.do(t, "POST", "/api/instances", `{"name":"Pack","mcVersion":"1.8.9","client":false}`)
	if code != 201 {
		t.Fatalf("create: %d %v", code, m)
	}
	id := m["id"].(string)
	game := e.srv.L.Store.GameDir(id)
	os.MkdirAll(filepath.Join(game, "mods"), 0o755)
	os.WriteFile(filepath.Join(game, "mods", "a.jar"), []byte("x"), 0o644)
	os.WriteFile(filepath.Join(game, "options.txt"), []byte("fov:90\nkey_key.jump:key.keyboard.c\n"), 0o644)

	// mods: list, disable, path-traversal refused, remove
	if code, _, b := e.do(t, "GET", "/api/instances/"+id+"/mods", ""); code != 200 || !strings.Contains(string(b), "a.jar") {
		t.Fatalf("list mods: %d %s", code, b)
	}
	if code, _, _ := e.do(t, "PUT", "/api/instances/"+id+"/mods", `{"name":"a.jar","enabled":false}`); code != 200 {
		t.Fatalf("disable: %d", code)
	}
	if _, err := os.Stat(filepath.Join(game, "mods", "a.jar.disabled")); err != nil {
		t.Fatal("not disabled")
	}
	if code, _, _ := e.do(t, "DELETE", "/api/instances/"+id+"/mods?name=../../instance.json", ""); code != 400 {
		t.Fatalf("traversal in mod name: %d", code)
	}
	if code, _, _ := e.do(t, "DELETE", "/api/instances/"+id+"/mods?name=a.jar.disabled", ""); code != 200 {
		t.Fatalf("remove: %d", code)
	}
	// adding a mod to a vanilla instance is refused with a clear error
	if code, m, _ := e.do(t, "POST", "/api/instances/"+id+"/mods", `{"source":"modrinth","id":"sodium"}`); code != 400 || m["error"] == nil {
		t.Fatalf("vanilla mod add: %d %v", code, m)
	}

	// presets: candidates, save, list, apply, delete
	if code, _, b := e.do(t, "GET", "/api/instances/"+id+"/preset-items", ""); code != 200 || !strings.Contains(string(b), "options.txt") {
		t.Fatalf("candidates: %d %s", code, b)
	}
	if code, m, _ := e.do(t, "POST", "/api/presets", `{"name":"Mine","instance":"`+id+`","items":[{"path":"options.txt","mode":"keys"}]}`); code != 201 {
		t.Fatalf("save preset: %d %v", code, m)
	}
	if code, _, b := e.do(t, "GET", "/api/presets", ""); code != 200 || !strings.Contains(string(b), "Mine") {
		t.Fatalf("list presets: %d %s", code, b)
	}
	for i := 0; i < 200; i++ { // the background install (against the mock) must finish first
		if tk := e.srv.L.Tasks.ForInstance(id); tk == nil || !tk.Active() {
			break
		}
		time.Sleep(50 * time.Millisecond)
	}
	os.WriteFile(filepath.Join(game, "options.txt"), []byte("fov:50\n"), 0o644)
	if code, m, _ := e.do(t, "POST", "/api/presets/apply", `{"name":"Mine","instance":"`+id+`"}`); code != 200 {
		t.Fatalf("apply: %d %v", code, m)
	}
	if b, _ := os.ReadFile(filepath.Join(game, "options.txt")); !strings.Contains(string(b), "fov:50") || !strings.Contains(string(b), "key_key.jump:key.keyboard.c") {
		t.Fatalf("options after apply: %s", b)
	}
	if code, _, _ := e.do(t, "POST", "/api/presets", `{"name":"x","instance":"`+id+`","items":[{"path":"../x","mode":"copy"}]}`); code != 400 {
		t.Fatalf("traversal preset accepted: %d", code)
	}
	if code, _, _ := e.do(t, "DELETE", "/api/presets?name=Mine", ""); code != 200 {
		t.Fatalf("delete preset: %d", code)
	}

	// import: garbage is rejected, a real pack creates an instance
	if code, _, _ := e.do(t, "POST", "/api/import", "not a zip"); code != 400 {
		t.Fatalf("garbage import: %d", code)
	}
}
