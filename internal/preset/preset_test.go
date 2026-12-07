package preset

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func w(t *testing.T, p, c string) {
	os.MkdirAll(filepath.Dir(p), 0o755)
	if err := os.WriteFile(p, []byte(c), 0o644); err != nil {
		t.Fatal(err)
	}
}

func TestKeybindsOnlyMerge(t *testing.T) {
	root, a, b := t.TempDir(), t.TempDir(), t.TempDir()
	w(t, filepath.Join(a, "options.txt"), "fov:90.0\nkey_key.jump:key.keyboard.c\nkey_key.sneak:key.keyboard.z\nguiScale:3\n")
	w(t, filepath.Join(a, "config", "x", "y.toml"), "v=1")
	w(t, filepath.Join(a, "servers.dat"), "srv")
	p, err := Save(root, a, "My Server Setup", []Item{{"options.txt", ModeKeys}, {"config", ModeCopy}, {"servers.dat", ModeCopy}, {"nothere.txt", ModeCopy}})
	if err != nil || len(p.Items) != 3 {
		t.Fatalf("%+v %v", p, err)
	}
	// target: different fov, a different jump key, and a key the preset lacks
	w(t, filepath.Join(b, "options.txt"), "fov:70.0\nkey_key.jump:key.keyboard.space\nkey_key.drop:key.keyboard.q\n")
	w(t, filepath.Join(b, "config", "x", "y.toml"), "old")
	backup := filepath.Join(t.TempDir(), "bk")
	applied, err := Apply(root, "my server setup", b, backup)
	if err != nil || len(applied) != 3 {
		t.Fatalf("%v %v", applied, err)
	}
	got, _ := os.ReadFile(filepath.Join(b, "options.txt"))
	s := string(got)
	for _, want := range []string{"fov:70.0", "key_key.jump:key.keyboard.c", "key_key.drop:key.keyboard.q", "key_key.sneak:key.keyboard.z"} {
		if !strings.Contains(s, want) {
			t.Errorf("options.txt lacks %q:\n%s", want, s)
		}
	}
	if strings.Contains(s, "guiScale") || strings.Contains(s, "fov:90") {
		t.Errorf("non-key options leaked:\n%s", s)
	}
	if c, _ := os.ReadFile(filepath.Join(b, "config", "x", "y.toml")); string(c) != "v=1" {
		t.Errorf("config not applied: %s", c)
	}
	if c, _ := os.ReadFile(filepath.Join(backup, "config", "x", "y.toml")); string(c) != "old" {
		t.Errorf("old config not backed up: %s", c)
	}
	if c, _ := os.ReadFile(filepath.Join(backup, "options.txt")); !strings.Contains(string(c), "fov:70.0") {
		t.Errorf("old options not backed up")
	}
	if l := List(root); len(l) != 1 || l[0].Name != "My Server Setup" {
		t.Fatalf("list %+v", l)
	}
	if err := Delete(root, "My Server Setup"); err != nil || len(List(root)) != 0 {
		t.Fatal("delete failed")
	}
}

func TestPresetRejectsBadInput(t *testing.T) {
	root, g := t.TempDir(), t.TempDir()
	w(t, filepath.Join(g, "options.txt"), "a:1\n")
	for _, items := range [][]Item{
		nil,
		{{"../secret", ModeCopy}},
		{{"/etc/passwd", ModeCopy}},
		{{"servers.dat", ModeKeys}},
		{{"options.txt", "weird"}},
	} {
		if _, err := Save(root, g, "x", items); err == nil {
			t.Errorf("accepted %v", items)
		}
	}
	if _, err := Save(root, g, "!!!", []Item{{"options.txt", ModeCopy}}); err == nil {
		t.Error("bad name accepted")
	}
	if _, err := Save(root, g, "ok", []Item{{"missing.txt", ModeCopy}}); err == nil {
		t.Error("saving nothing accepted")
	}
}
