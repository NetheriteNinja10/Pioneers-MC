package instance

import (
	"os"
	"path/filepath"
	"testing"

	"pioneers-mc/internal/core"
)

func newStore(t *testing.T) *Store {
	d := core.NewDirs(t.TempDir())
	d.Ensure()
	return NewStore(d)
}

func TestLifecycle(t *testing.T) {
	s := newStore(t)
	mk := func(name string) *Instance {
		in := &Instance{Name: name, MCVersion: "1.21.1", MemoryMB: 2048}
		if err := s.Create(in); err != nil {
			t.Fatal(err)
		}
		return in
	}
	a, b, c := mk("My Pack!"), mk("My Pack!"), mk("???")
	if a.ID != "my-pack" || b.ID != "my-pack-2" || c.ID != "instance" {
		t.Fatalf("ids: %s %s %s", a.ID, b.ID, c.ID)
	}
	// Unlimited: make lots.
	for i := 0; i < 300; i++ {
		mk("bulk")
	}
	if n := len(s.List()); n != 303 {
		t.Fatalf("list: %d", n)
	}
	if got, err := s.Find("MY PACK!"); err != nil || got.Name != "My Pack!" {
		t.Fatalf("find by name: %v %v", got, err)
	}
	if got, err := s.Find("my-pack-2"); err != nil || got.ID != "my-pack-2" {
		t.Fatalf("find by id: %v %v", got, err)
	}

	// Duplicate copies the game folder.
	os.MkdirAll(filepath.Join(s.GameDir(a.ID), "mods"), 0o755)
	os.WriteFile(filepath.Join(s.GameDir(a.ID), "mods", "x.jar"), []byte("jar"), 0o644)
	d, err := s.Duplicate(a.ID, "")
	if err != nil || d.Name != "My Pack! copy" {
		t.Fatalf("dup: %+v %v", d, err)
	}
	if b, err := os.ReadFile(filepath.Join(s.GameDir(d.ID), "mods", "x.jar")); err != nil || string(b) != "jar" {
		t.Fatalf("dup contents: %v", err)
	}
	if err := s.Delete(a.ID); err != nil {
		t.Fatal(err)
	}
	if _, err := s.Get(a.ID); err == nil {
		t.Fatal("deleted instance still there")
	}
	if _, err := os.Stat(filepath.Join(s.GameDir(d.ID), "mods", "x.jar")); err != nil {
		t.Fatal("deleting the original must not touch the copy")
	}
}

func TestValidationAndTraversal(t *testing.T) {
	s := newStore(t)
	for _, bad := range []*Instance{
		{Name: "", MCVersion: "1.8.9", MemoryMB: 1024},
		{Name: "x", MCVersion: "", MemoryMB: 1024},
		{Name: "x", MCVersion: "1.8.9", MemoryMB: 16},
		{Name: "x", MCVersion: "1.8.9", MemoryMB: 1024, Username: "bad name!"},
	} {
		if err := s.Create(bad); err == nil {
			t.Errorf("accepted %+v", bad)
		}
	}
	os.WriteFile(filepath.Join(s.Dir, "..", "secret.json"), []byte(`{}`), 0o644)
	for _, id := range []string{"..", "../x", ".hidden", "a/b", `a\b`, ""} {
		if _, err := s.Get(id); err == nil {
			t.Errorf("Get(%q) accepted", id)
		}
		if err := s.Delete(id); err == nil {
			t.Errorf("Delete(%q) accepted", id)
		}
	}
	if _, err := os.Stat(s.Dir); err != nil {
		t.Fatal("instances dir was damaged")
	}
}

func TestIcon(t *testing.T) {
	s := newStore(t)
	in := &Instance{Name: "Icon", MCVersion: "1.21.1", MemoryMB: 2048}
	if err := s.Create(in); err != nil {
		t.Fatal(err)
	}
	png := append(append([]byte{}, pngMagic...), 1, 2, 3)
	if err := s.SetIcon(in.ID, []byte("not a png at all")); err == nil {
		t.Fatal("non-PNG accepted")
	}
	if err := s.SetIcon(in.ID, append(append([]byte{}, pngMagic...), make([]byte, MaxIconBytes)...)); err == nil {
		t.Fatal("oversized icon accepted")
	}
	if err := s.SetIcon(in.ID, png); err != nil {
		t.Fatal(err)
	}
	got, _ := s.Get(in.ID)
	if got.IconRev == 0 {
		t.Fatal("IconRev not set")
	}
	dup, err := s.Duplicate(in.ID, "Copy")
	if err != nil {
		t.Fatal(err)
	}
	if b, err := os.ReadFile(s.IconPath(dup.ID)); err != nil || len(b) != len(png) {
		t.Fatal("icon not copied on duplicate")
	}
	if err := s.SetIcon(in.ID, nil); err != nil {
		t.Fatal(err)
	}
	if got, _ = s.Get(in.ID); got.IconRev != 0 {
		t.Fatal("IconRev not cleared")
	}
	if _, err := os.Stat(s.IconPath(in.ID)); err == nil {
		t.Fatal("icon file not removed")
	}
}
