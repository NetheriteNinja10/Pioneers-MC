package launcher

import (
	"archive/zip"
	"io"
	"os"
	"path/filepath"
	"testing"

	"pioneers-mc/internal/core"
	"pioneers-mc/internal/instance"
	"pioneers-mc/internal/task"
)

func writeZip(t *testing.T, p string, files map[string]string) {
	f, err := os.Create(p)
	if err != nil {
		t.Fatal(err)
	}
	zw := zip.NewWriter(f)
	for n, c := range files {
		w, _ := zw.Create(n)
		w.Write([]byte(c))
	}
	zw.Close()
	f.Close()
}

func readZip(t *testing.T, p string) map[string]string {
	zr, err := zip.OpenReader(p)
	if err != nil {
		t.Fatal(err)
	}
	defer zr.Close()
	out := map[string]string{}
	for _, f := range zr.File {
		rc, _ := f.Open()
		b, _ := io.ReadAll(rc)
		rc.Close()
		out[f.Name] = string(b)
	}
	return out
}

func TestJarMods(t *testing.T) {
	d := core.NewDirs(t.TempDir())
	d.Ensure()
	store := instance.NewStore(d)
	in := &instance.Instance{Name: "J", MCVersion: "1.8.9", MemoryMB: 1024}
	if err := store.Create(in); err != nil {
		t.Fatal(err)
	}
	l := &Launcher{Store: store}
	base := filepath.Join(t.TempDir(), "1.8.9-forge.jar")
	writeZip(t, base, map[string]string{"a.class": "orig", "b.class": "orig", "META-INF/MANIFEST.MF": "m", "META-INF/MOJANG.SF": "sig", "META-INF/MOJANG.RSA": "sig"})

	// no jarmods: the original jar is used untouched
	if got, err := l.moddedJar(in.ID, base, task.Nop); err != nil || got != base {
		t.Fatalf("expected base, got %q %v", got, err)
	}

	jm := l.JarModsDir(in.ID)
	os.MkdirAll(filepath.Join(jm, "net", "x"), 0o755)
	writeZip(t, filepath.Join(jm, "01-mod.zip"), map[string]string{"a.class": "from-zip", "c.class": "from-zip"})
	os.WriteFile(filepath.Join(jm, "net", "x", "d.class"), []byte("loose"), 0o644)
	os.WriteFile(filepath.Join(jm, "c.class"), []byte("loose-wins"), 0o644)

	out, err := l.moddedJar(in.ID, base, task.Nop)
	if err != nil {
		t.Fatal(err)
	}
	if filepath.Base(out) != "1.8.9-forge.jar" || out == base {
		t.Fatalf("modded jar must keep the base name in another folder: %s", out)
	}
	got := readZip(t, out)
	want := map[string]string{"a.class": "from-zip", "b.class": "orig", "c.class": "loose-wins", "net/x/d.class": "loose", "META-INF/MANIFEST.MF": "m"}
	if len(got) != len(want) {
		t.Fatalf("entries %v", got)
	}
	for k, v := range want {
		if got[k] != v {
			t.Errorf("%s = %q want %q", k, got[k], v)
		}
	}
	// cached on the second call, rebuilt (old cache removed) after a change
	st1, _ := os.Stat(out)
	out2, _ := l.moddedJar(in.ID, base, task.Nop)
	st2, _ := os.Stat(out2)
	if out2 != out || !st1.ModTime().Equal(st2.ModTime()) {
		t.Fatal("not cached")
	}
	os.WriteFile(filepath.Join(jm, "c.class"), []byte("changed!"), 0o644)
	out3, err := l.moddedJar(in.ID, base, task.Nop)
	if err != nil || out3 == out {
		t.Fatalf("not rebuilt: %v", err)
	}
	if readZip(t, out3)["c.class"] != "changed!" {
		t.Fatal("change not applied")
	}
	if _, err := os.Stat(out); err == nil {
		t.Fatal("stale cache not removed")
	}
}
