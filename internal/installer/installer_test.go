package installer

import (
	"bytes"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"testing"

	"pioneers-mc/eula"
)

func TestRequireEULA(t *testing.T) {
	var out bytes.Buffer
	root := t.TempDir()
	// Declined.
	err := RequireEULA(Options{DataRoot: root, In: strings.NewReader("n\n"), Out: &out, Interactive: true})
	if err == nil || eula.Accepted(root) {
		t.Fatalf("declined EULA must fail: %v", err)
	}
	if !strings.Contains(out.String(), "PLACEHOLDER") {
		t.Fatal("EULA text was not shown")
	}
	// No input and not interactive: refuse rather than assume consent.
	if err := RequireEULA(Options{DataRoot: root, In: strings.NewReader(""), Out: &out}); err == nil || eula.Accepted(root) {
		t.Fatal("non-interactive without flag must fail")
	}
	// Empty answer (just Enter) is a no.
	if err := RequireEULA(Options{DataRoot: root, In: strings.NewReader("\n"), Out: &out, Interactive: true}); err == nil {
		t.Fatal("blank answer must not accept")
	}
	// Accepted interactively.
	if err := RequireEULA(Options{DataRoot: root, In: strings.NewReader("YES\n"), Out: &out, Interactive: true}); err != nil || !eula.Accepted(root) {
		t.Fatalf("accept: %v", err)
	}
	// Already accepted: no prompt.
	out.Reset()
	if err := RequireEULA(Options{DataRoot: root, In: strings.NewReader(""), Out: &out}); err != nil || out.Len() != 0 {
		t.Fatalf("should be silent when accepted: %v %q", err, out.String())
	}
}

func TestInstallAndUninstall(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("shortcut creation shells out to PowerShell")
	}
	home := t.TempDir()
	t.Setenv("HOME", home)
	t.Setenv("XDG_DATA_HOME", filepath.Join(home, ".local", "share"))
	root := filepath.Join(home, "data")
	dir := filepath.Join(home, "apps", "pmc")
	var out bytes.Buffer

	// Declining installs nothing.
	if _, err := Install(Options{Dir: dir, DataRoot: root, In: strings.NewReader("no\n"), Out: &out, Interactive: true}); err == nil {
		t.Fatal("install must fail when EULA declined")
	}
	if _, err := os.Stat(dir); err == nil {
		t.Fatal("nothing may be created when EULA is declined")
	}

	// Accepting installs the binary, records the EULA, adds a shortcut.
	target, err := Install(Options{Dir: dir, DataRoot: root, In: strings.NewReader("y\n"), Out: &out, Interactive: true})
	if err != nil {
		t.Fatal(err)
	}
	if st, err := os.Stat(target); err != nil || st.Mode()&0o111 == 0 || st.Size() == 0 {
		t.Fatalf("binary not installed: %v", err)
	}
	if !eula.Accepted(root) {
		t.Fatal("acceptance not recorded")
	}
	desktop := filepath.Join(home, ".local", "share", "applications", "pioneers-mc.desktop")
	if b, err := os.ReadFile(desktop); err != nil || !strings.Contains(string(b), target) {
		t.Fatalf("shortcut: %v %s", err, b)
	}

	// Uninstall keeps user data by default.
	os.MkdirAll(filepath.Join(root, "instances", "keepme"), 0o755)
	if err := Uninstall(Options{Dir: dir, DataRoot: root, Out: &out}); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(target); err == nil {
		t.Fatal("binary still present")
	}
	if _, err := os.Stat(desktop); err == nil {
		t.Fatal("shortcut still present")
	}
	if _, err := os.Stat(filepath.Join(root, "instances", "keepme")); err != nil {
		t.Fatal("uninstall deleted user data without --purge")
	}
	if err := Uninstall(Options{Dir: dir, DataRoot: root, Out: &out, Purge: true}); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(root); err == nil {
		t.Fatal("--purge must remove data")
	}
}
