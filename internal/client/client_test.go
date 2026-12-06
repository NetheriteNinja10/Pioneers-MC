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

func setup(t *testing.T) (drop, game string, restore func()) {
	body := []byte("jar")
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) { w.Write(body) }))
	sum := sha1.Sum(body)
	h := hex.EncodeToString(sum[:])
	old := Targets
	Targets = []Target{{MC: "9.9", Loader: "neoforge", Components: []Component{
		{ID: "dep", File: "dep.jar", URL: srv.URL + "/dep", SHA1: h},
		{ID: "luxium", File: "luxium.jar", Manual: true, Homepage: "http://x"},
		{ID: "luxvoxy", File: "luxvoxy.jar", URL: srv.URL + "/lv", SHA1: h},
	}}, {MC: "9.8"}}
	d := t.TempDir()
	return filepath.Join(d, "drop"), filepath.Join(d, "game"), func() { Targets = old; srv.Close() }
}

func TestInstallSkipsDependentWhenManualMissing(t *testing.T) {
	drop, game, done := setup(t)
	defer done()
	r := &rep{}
	if err := Install(context.Background(), dl.New(), drop, game, "9.9", "neoforge", r); err != nil {
		t.Fatal(err)
	}
	mods := filepath.Join(game, "mods")
	if _, err := os.Stat(filepath.Join(mods, "dep.jar")); err != nil {
		t.Fatal("dep missing")
	}
	if _, err := os.Stat(filepath.Join(mods, "luxvoxy.jar")); err == nil {
		t.Fatal("luxvoxy must not install without luxium")
	}
	if len(r.lines) == 0 {
		t.Fatal("expected a hint about luxium")
	}
}

func TestInstallFullAndRemove(t *testing.T) {
	drop, game, done := setup(t)
	defer done()
	os.MkdirAll(drop, 0o755)
	os.WriteFile(filepath.Join(drop, "Luxium-2.8.6.jar"), []byte("lux"), 0o644)
	mods := filepath.Join(game, "mods")
	os.MkdirAll(mods, 0o755)
	os.WriteFile(filepath.Join(mods, "mine.jar"), []byte("x"), 0o644)
	if err := Install(context.Background(), dl.New(), drop, game, "9.9", "neoforge", &rep{}); err != nil {
		t.Fatal(err)
	}
	for _, f := range []string{"dep.jar", "luxium.jar", "luxvoxy.jar", "mine.jar"} {
		if _, err := os.Stat(filepath.Join(mods, f)); err != nil {
			t.Fatalf("%s missing", f)
		}
	}
	if err := Remove(game); err != nil {
		t.Fatal(err)
	}
	for _, f := range []string{"dep.jar", "luxium.jar", "luxvoxy.jar"} {
		if _, err := os.Stat(filepath.Join(mods, f)); err == nil {
			t.Fatalf("%s should be removed", f)
		}
	}
	if _, err := os.Stat(filepath.Join(mods, "mine.jar")); err != nil {
		t.Fatal("user's own mod must stay")
	}
}

func TestUnsupportedTargetInstallsNothing(t *testing.T) {
	drop, game, done := setup(t)
	defer done()
	if err := Install(context.Background(), dl.New(), drop, game, "9.8", "", &rep{}); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(filepath.Join(game, "mods", "dep.jar")); err == nil {
		t.Fatal("nothing should install")
	}
}
