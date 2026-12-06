// Package installer implements `pioneers-mc install`: it shows the EULA,
// requires acceptance, copies the launcher into place and adds a shortcut.
package installer

import (
	"bufio"
	"errors"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"

	"pioneers-mc/eula"
	"pioneers-mc/internal/proc"
)

type Options struct {
	Dir         string // install directory ("" = default / ask)
	DataRoot    string // launcher data root (where eula.json lives)
	AcceptEULA  bool   // explicit consent from a flag (for scripted installs)
	NoShortcuts bool
	Purge       bool      // uninstall: also delete all launcher data
	In          io.Reader // defaults to os.Stdin
	Out         io.Writer // defaults to os.Stdout
	Interactive bool      // whether prompts are allowed
}

func (o *Options) init() {
	if o.In == nil {
		o.In = os.Stdin
	}
	o.In = bufio.NewReader(o.In) // shared by every prompt; no-op if already buffered
	if o.Out == nil {
		o.Out = os.Stdout
	}
}

func exeName() string {
	if runtime.GOOS == "windows" {
		return "pioneers-mc.exe"
	}
	return "pioneers-mc"
}

func DefaultDir() string {
	home, _ := os.UserHomeDir()
	switch runtime.GOOS {
	case "windows":
		if d := os.Getenv("LOCALAPPDATA"); d != "" {
			return filepath.Join(d, "Programs", "PioneersMC")
		}
		return filepath.Join(home, "AppData", "Local", "Programs", "PioneersMC")
	case "darwin":
		return filepath.Join(home, "Applications", "PioneersMC")
	default:
		return filepath.Join(home, ".local", "opt", "pioneers-mc")
	}
}

// RequireEULA shows the EULA and records acceptance, unless it was already
// accepted. It is the single gate used by both the installer and the CLI.
func RequireEULA(o Options) error {
	o.init()
	if eula.Accepted(o.DataRoot) {
		return nil
	}
	fmt.Fprintln(o.Out, "\n"+eula.Text)
	switch {
	case o.AcceptEULA:
		fmt.Fprintln(o.Out, "EULA accepted via --accept-eula.")
	case !o.Interactive:
		return errors.New("the EULA has not been accepted; run interactively or pass --accept-eula")
	default:
		fmt.Fprint(o.Out, "Do you accept the EULA? [y/N] ")
		line, _ := bufio.NewReader(o.In).ReadString('\n')
		if a := strings.ToLower(strings.TrimSpace(line)); a != "y" && a != "yes" {
			return errors.New("EULA not accepted; nothing was installed")
		}
	}
	return eula.Accept(o.DataRoot)
}

// Install performs the installation and returns the installed binary path.
func Install(o Options) (string, error) {
	o.init()
	fmt.Fprintln(o.Out, "Pioneers MC installer")
	if err := RequireEULA(o); err != nil {
		return "", err
	}

	dir := o.Dir
	if dir == "" {
		dir = DefaultDir()
		if o.Interactive {
			fmt.Fprintf(o.Out, "Install location [%s]: ", dir)
			if line, _ := bufio.NewReader(o.In).ReadString('\n'); strings.TrimSpace(line) != "" {
				dir = strings.TrimSpace(line)
			}
		}
	}
	dir, err := filepath.Abs(dir)
	if err != nil {
		return "", err
	}
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return "", err
	}
	self, err := os.Executable()
	if err != nil {
		return "", err
	}
	target := filepath.Join(dir, exeName())
	if same(self, target) {
		fmt.Fprintln(o.Out, "Already running from the install directory.")
	} else if err := copyExe(self, target); err != nil {
		return "", fmt.Errorf("copying launcher: %w", err)
	}
	fmt.Fprintf(o.Out, "Installed %s\n", target)

	if !o.NoShortcuts {
		if p, err := createShortcut(target); err != nil {
			fmt.Fprintf(o.Out, "Could not create a shortcut (%v); run %s directly.\n", err, target)
		} else if p != "" {
			fmt.Fprintf(o.Out, "Shortcut: %s\n", p)
		}
	}
	fmt.Fprintf(o.Out, "\nDone. Start it from your applications menu or run: %s\n", target)
	return target, nil
}

func same(a, b string) bool {
	x, e1 := os.Stat(a)
	y, e2 := os.Stat(b)
	return e1 == nil && e2 == nil && os.SameFile(x, y)
}

func copyExe(src, dst string) error {
	in, err := os.Open(src)
	if err != nil {
		return err
	}
	defer in.Close()
	tmp := dst + ".new"
	out, err := os.OpenFile(tmp, os.O_CREATE|os.O_WRONLY|os.O_TRUNC, 0o755)
	if err != nil {
		return err
	}
	if _, err := io.Copy(out, in); err != nil {
		out.Close()
		return err
	}
	if err := out.Close(); err != nil {
		return err
	}
	_ = os.Remove(dst) // allows replacing a binary that is in use on Unix
	return os.Rename(tmp, dst)
}

// Uninstall removes the binary and shortcuts. With Purge it also deletes
// all launcher data (instances, worlds, Java runtimes!).
func Uninstall(o Options) error {
	o.init()
	dir := o.Dir
	if dir == "" {
		dir = DefaultDir()
	}
	_ = os.Remove(filepath.Join(dir, exeName()))
	_ = os.Remove(dir) // only succeeds if empty
	removeShortcut()
	fmt.Fprintln(o.Out, "Removed the launcher and its shortcuts.")
	if o.Purge {
		if err := os.RemoveAll(o.DataRoot); err != nil {
			return err
		}
		fmt.Fprintf(o.Out, "Deleted all data in %s\n", o.DataRoot)
	} else {
		fmt.Fprintf(o.Out, "Your instances and worlds are kept in %s (use --purge to delete them).\n", o.DataRoot)
	}
	return nil
}

// ---- shortcuts ----------------------------------------------------------

func createShortcut(bin string) (string, error) {
	home, _ := os.UserHomeDir()
	switch runtime.GOOS {
	case "windows":
		appdata := os.Getenv("APPDATA")
		if appdata == "" {
			return "", errors.New("APPDATA is not set")
		}
		lnk := filepath.Join(appdata, "Microsoft", "Windows", "Start Menu", "Programs", "Pioneers MC.lnk")
		ps := fmt.Sprintf(`$s=(New-Object -ComObject WScript.Shell).CreateShortcut('%s');$s.TargetPath='%s';$s.WorkingDirectory='%s';$s.Save()`,
			strings.ReplaceAll(lnk, "'", "''"), strings.ReplaceAll(bin, "'", "''"), strings.ReplaceAll(filepath.Dir(bin), "'", "''"))
		c := exec.Command("powershell", "-NoProfile", "-NonInteractive", "-Command", ps)
		proc.HideWindow(c)
		if out, err := c.CombinedOutput(); err != nil {
			return "", fmt.Errorf("%v: %s", err, strings.TrimSpace(string(out)))
		}
		return lnk, nil
	case "darwin":
		app := filepath.Join(home, "Applications", "Pioneers MC.app")
		macos := filepath.Join(app, "Contents", "MacOS")
		if err := os.MkdirAll(macos, 0o755); err != nil {
			return "", err
		}
		script := fmt.Sprintf("#!/bin/sh\nexec %q ui\n", bin)
		if err := os.WriteFile(filepath.Join(macos, "PioneersMC"), []byte(script), 0o755); err != nil {
			return "", err
		}
		plist := `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Pioneers MC</string>
<key>CFBundleExecutable</key><string>PioneersMC</string>
<key>CFBundleIdentifier</key><string>dev.pioneers.mc</string>
<key>CFBundlePackageType</key><string>APPL</string>
</dict></plist>
`
		return app, os.WriteFile(filepath.Join(app, "Contents", "Info.plist"), []byte(plist), 0o644)
	default:
		data := os.Getenv("XDG_DATA_HOME")
		if data == "" {
			data = filepath.Join(home, ".local", "share")
		}
		apps := filepath.Join(data, "applications")
		if err := os.MkdirAll(apps, 0o755); err != nil {
			return "", err
		}
		desktop := filepath.Join(apps, "pioneers-mc.desktop")
		entry := fmt.Sprintf("[Desktop Entry]\nType=Application\nName=Pioneers MC\nComment=Lightweight Minecraft launcher\nExec=%q ui\nTerminal=false\nCategories=Game;\n", bin)
		if err := os.WriteFile(desktop, []byte(entry), 0o644); err != nil {
			return "", err
		}
		// A `pioneers-mc` command on PATH, if ~/.local/bin exists or can be made.
		binDir := filepath.Join(home, ".local", "bin")
		if os.MkdirAll(binDir, 0o755) == nil {
			link := filepath.Join(binDir, "pioneers-mc")
			_ = os.Remove(link)
			_ = os.Symlink(bin, link)
		}
		return desktop, nil
	}
}

func removeShortcut() {
	home, _ := os.UserHomeDir()
	switch runtime.GOOS {
	case "windows":
		_ = os.Remove(filepath.Join(os.Getenv("APPDATA"), "Microsoft", "Windows", "Start Menu", "Programs", "Pioneers MC.lnk"))
	case "darwin":
		_ = os.RemoveAll(filepath.Join(home, "Applications", "Pioneers MC.app"))
	default:
		data := os.Getenv("XDG_DATA_HOME")
		if data == "" {
			data = filepath.Join(home, ".local", "share")
		}
		_ = os.Remove(filepath.Join(data, "applications", "pioneers-mc.desktop"))
		_ = os.Remove(filepath.Join(home, ".local", "bin", "pioneers-mc"))
	}
}
