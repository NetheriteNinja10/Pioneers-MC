package client

import (
	"context"
	"crypto/sha1"
	"encoding/hex"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"testing"

	"pioneers-mc/internal/dl"
)

type rep struct{ lines []string }

func (r *rep) Logf(f string, a ...any) { r.lines = append(r.lines, f) }

func setup(t *testing.T) (game string, restore func()) {
	body := []byte("jar")
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) { w.Write(body) }))
	sum := sha1.Sum(body)
	h := hex.EncodeToString(sum[:])
	old := Targets
	Targets = []Target{{MC: "9.9", Loader: "fabric", Components: []Component{
		{ID: "a", File: "a.jar", URL: srv.URL + "/a", SHA1: h},
		{ID: "b", File: "b.jar", URL: srv.URL + "/b", SHA1: h},
	}}}
	return filepath.Join(t.TempDir(), "game"), func() { Targets = old; srv.Close() }
}

func TestInstallAndRemoveKeepsUserMods(t *testing.T) {
	game, done := setup(t)
	defer done()
	mods := filepath.Join(game, "mods")
	os.MkdirAll(mods, 0o755)
	os.WriteFile(filepath.Join(mods, "mine.jar"), []byte("x"), 0o644)
	if err := Install(context.Background(), dl.New(), game, "9.9", "fabric", &rep{}); err != nil {
		t.Fatal(err)
	}
	for _, f := range []string{"a.jar", "b.jar", "mine.jar"} {
		if _, err := os.Stat(filepath.Join(mods, f)); err != nil {
			t.Fatalf("%s missing", f)
		}
	}
	if err := Remove(game); err != nil {
		t.Fatal(err)
	}
	for _, f := range []string{"a.jar", "b.jar"} {
		if _, err := os.Stat(filepath.Join(mods, f)); err == nil {
			t.Fatalf("%s should be removed", f)
		}
	}
	if _, err := os.Stat(filepath.Join(mods, "mine.jar")); err != nil {
		t.Fatal("user's own mod must stay")
	}
}

func TestStaleClientModsRemovedOnUpdate(t *testing.T) {
	game, done := setup(t)
	defer done()
	if err := Install(context.Background(), dl.New(), game, "9.9", "fabric", &rep{}); err != nil {
		t.Fatal(err)
	}
	Targets[0].Components = Targets[0].Components[:1]
	if err := Install(context.Background(), dl.New(), game, "9.9", "fabric", &rep{}); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(filepath.Join(game, "mods", "b.jar")); err == nil {
		t.Fatal("b.jar should be gone")
	}
}

func TestWrongLoaderInstallsNothing(t *testing.T) {
	game, done := setup(t)
	defer done()
	if err := Install(context.Background(), dl.New(), game, "9.9", "forge", &rep{}); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(filepath.Join(game, "mods", "a.jar")); err == nil {
		t.Fatal("nothing should install")
	}
}
