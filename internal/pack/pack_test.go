package pack

import (
	"archive/zip"
	"context"
	"crypto/sha1"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"pioneers-mc/internal/dl"
)

type rep struct{ lines []string }

func (r *rep) Stage(string)            {}
func (r *rep) Frac(float64)            {}
func (r *rep) Logf(f string, a ...any) { r.lines = append(r.lines, fmt.Sprintf(f, a...)) }

func sum(b []byte) string { s := sha1.Sum(b); return hex.EncodeToString(s[:]) }

func mkzip(t *testing.T, files map[string]string) string {
	p := filepath.Join(t.TempDir(), "p.zip")
	f, _ := os.Create(p)
	zw := zip.NewWriter(f)
	for n, c := range files {
		w, _ := zw.Create(n)
		w.Write([]byte(c))
	}
	zw.Close()
	f.Close()
	return p
}

func TestSafeRel(t *testing.T) {
	for _, bad := range []string{"", "/etc/passwd", "../x", "a/../../x", "C:/x", `a\..\..\x`, ".."} {
		if _, err := SafeRel(bad); err == nil {
			t.Errorf("%q accepted", bad)
		}
	}
	if p, err := SafeRel("mods/a.jar"); err != nil || p != filepath.FromSlash("mods/a.jar") {
		t.Errorf("good path: %v %v", p, err)
	}
}

func TestModrinthPackInstall(t *testing.T) {
	jar := []byte("jar-bytes")
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) { w.Write(jar) }))
	defer srv.Close()
	idx, _ := json.Marshal(map[string]any{
		"name": "Test Pack", "dependencies": map[string]string{"minecraft": "1.20.1", "fabric-loader": "0.15.7"},
		"files": []any{
			map[string]any{"path": "mods/a.jar", "hashes": map[string]string{"sha1": sum(jar)}, "downloads": []string{srv.URL + "/a"}, "fileSize": len(jar)},
			map[string]any{"path": "mods/server-only.jar", "env": map[string]string{"client": "unsupported"}, "downloads": []string{srv.URL + "/b"}},
		}})
	z := mkzip(t, map[string]string{"modrinth.index.json": string(idx), "overrides/config/x.toml": "a=1", "client-overrides/options.txt": "fov:1"})
	p, err := Open(z)
	if err != nil {
		t.Fatal(err)
	}
	defer p.Close()
	if p.Name != "Test Pack" || p.MC != "1.20.1" || p.Loader != "fabric" || p.LoaderVersion != "0.15.7" || len(p.Files) != 1 {
		t.Fatalf("parsed %+v", p)
	}
	game := t.TempDir()
	c := &Client{H: dl.New(), AllowedHosts: []string{"127.0.0.1"}}
	if err := p.Install(context.Background(), c, game, &rep{}); err != nil {
		t.Fatal(err)
	}
	for _, f := range []string{"mods/a.jar", "config/x.toml", "options.txt"} {
		if _, err := os.Stat(filepath.Join(game, filepath.FromSlash(f))); err != nil {
			t.Errorf("%s missing", f)
		}
	}
	// default allow-list refuses the local mock host
	if err := p.Install(context.Background(), &Client{H: dl.New()}, t.TempDir(), &rep{}); err == nil {
		t.Fatal("download from a non-allowed host accepted")
	}
}

func TestPackRejectsTraversal(t *testing.T) {
	idx := `{"name":"x","dependencies":{"minecraft":"1.20.1"},"files":[{"path":"../../evil.jar","downloads":["https://cdn.modrinth.com/x"]}]}`
	if _, err := Open(mkzip(t, map[string]string{"modrinth.index.json": idx})); err == nil {
		t.Fatal("traversal path accepted")
	}
	idx = `{"name":"x","dependencies":{"minecraft":"1.20.1"},"files":[]}`
	p, err := Open(mkzip(t, map[string]string{"modrinth.index.json": idx, "overrides/../../evil.txt": "x"}))
	if err != nil {
		t.Fatal(err)
	}
	defer p.Close()
	if err := p.Install(context.Background(), &Client{H: dl.New()}, t.TempDir(), &rep{}); err == nil {
		t.Fatal("traversal override accepted")
	}
}

func TestCursePack(t *testing.T) {
	jar := []byte("cfjar")
	var srv *httptest.Server
	srv = httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch {
		case r.URL.Path == "/v1/mods/files":
			if r.Header.Get("x-api-key") != "k" {
				w.WriteHeader(403)
				return
			}
			json.NewEncoder(w).Encode(map[string]any{"data": []any{
				map[string]any{"id": 2, "modId": 1, "fileName": "m.jar", "downloadUrl": srv.URL + "/dl", "fileLength": len(jar), "hashes": []any{map[string]any{"value": sum(jar), "algo": 1}}},
				map[string]any{"id": 3, "modId": 9, "fileName": "blocked.jar", "downloadUrl": nil},
			}})
		default:
			w.Write(jar)
		}
	}))
	defer srv.Close()
	m := `{"name":"CF","overrides":"overrides","minecraft":{"version":"1.20.1","modLoaders":[{"id":"forge-47.1.0","primary":true}]},"files":[{"projectID":1,"fileID":2},{"projectID":9,"fileID":3}]}`
	p, err := Open(mkzip(t, map[string]string{"manifest.json": m, "overrides/options.txt": "x"}))
	if err != nil {
		t.Fatal(err)
	}
	defer p.Close()
	if p.Loader != "forge" || p.LoaderVersion != "47.1.0" || len(p.CF) != 2 {
		t.Fatalf("parsed %+v", p)
	}
	game := t.TempDir()
	r := &rep{}
	if err := p.Install(context.Background(), &Client{H: dl.New(), CurseAPI: srv.URL, CurseKey: "k"}, game, r); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(filepath.Join(game, "mods", "m.jar")); err != nil {
		t.Fatal("mod missing")
	}
	if !strings.Contains(strings.Join(r.lines, "\n"), "SKIPPED blocked.jar") {
		t.Fatalf("blocked file not reported: %v", r.lines)
	}
	if err := p.Install(context.Background(), &Client{H: dl.New(), CurseAPI: srv.URL}, t.TempDir(), &rep{}); err != ErrNoCurseKey {
		t.Fatalf("want ErrNoCurseKey, got %v", err)
	}
}

func TestInstallModrinthWithDependency(t *testing.T) {
	jar := []byte("m")
	var srv *httptest.Server
	srv = httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		ver := func(id, proj, file string, deps ...any) map[string]any {
			return map[string]any{"id": id, "project_id": proj, "version_type": "release", "dependencies": deps,
				"files": []any{map[string]any{"url": srv.URL + "/f/" + file, "filename": file, "primary": true, "size": len(jar), "hashes": map[string]string{"sha1": sum(jar)}}}}
		}
		switch r.URL.Path {
		case "/v2/project/main/version":
			json.NewEncoder(w).Encode([]any{ver("v1", "main", "main.jar", map[string]any{"project_id": "lib", "dependency_type": "required"}, map[string]any{"project_id": "opt", "dependency_type": "optional"})})
		case "/v2/project/lib/version":
			json.NewEncoder(w).Encode([]any{ver("v2", "lib", "lib.jar")})
		default:
			w.Write(jar)
		}
	}))
	defer srv.Close()
	dir := t.TempDir()
	got, err := (&Client{H: dl.New(), ModrinthAPI: srv.URL}).InstallModrinth(context.Background(), "main", "1.21.1", "fabric", dir, &rep{})
	if err != nil || len(got) != 2 {
		t.Fatalf("%v %v", got, err)
	}
	if _, err := os.Stat(filepath.Join(dir, "lib.jar")); err != nil {
		t.Fatal("dependency not installed")
	}
	if _, err := (&Client{H: dl.New(), ModrinthAPI: srv.URL}).InstallModrinth(context.Background(), "main", "1.21.1", "", dir, &rep{}); err == nil {
		t.Fatal("vanilla instance accepted")
	}
}
