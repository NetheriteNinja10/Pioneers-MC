// Package javart downloads and manages the Java runtimes Minecraft needs.
// Each Minecraft version declares the Java major it requires; we fetch a
// matching Eclipse Temurin JRE on demand and keep it per major version.
package javart

import (
	"archive/tar"
	"archive/zip"
	"compress/gzip"
	"context"
	"errors"
	"fmt"
	"io"
	"net/url"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"sync"

	"pioneers-mc/internal/core"
	"pioneers-mc/internal/dl"
	"pioneers-mc/internal/task"
)

type Manager struct {
	Dirs core.Dirs
	EP   core.Endpoints
	HTTP *dl.Client

	mu sync.Mutex // one install at a time: two instances may want the same Java
}

func exeName() string {
	if runtime.GOOS == "windows" {
		return "java.exe"
	}
	return "java"
}

// platform maps GOOS/GOARCH to Adoptium's names, most preferred arch first.
func platform() (osName string, archs []string) {
	switch runtime.GOOS {
	case "windows":
		osName = "windows"
	case "darwin":
		osName = "mac"
	default:
		osName = "linux"
	}
	switch runtime.GOARCH {
	case "arm64":
		archs = []string{"aarch64"}
		// Old Java builds don't exist for these; x64 runs under emulation.
		if osName == "windows" || osName == "mac" {
			archs = append(archs, "x64")
		}
	case "386":
		archs = []string{"x32"}
	case "arm":
		archs = []string{"arm"}
	default:
		archs = []string{"x64"}
	}
	return
}

// Find returns the java executable already installed for a major version.
func (m *Manager) Find(major int) string {
	return findJava(m.dirFor(major))
}

func (m *Manager) dirFor(major int) string {
	osName, archs := platform()
	return filepath.Join(m.Dirs.Java, fmt.Sprintf("jre-%d-%s-%s", major, osName, archs[0]))
}

func findJava(root string) string {
	var found string
	filepath.WalkDir(root, func(p string, d os.DirEntry, err error) error {
		if err != nil || found != "" {
			return nil
		}
		if rel, _ := filepath.Rel(root, p); strings.Count(rel, string(filepath.Separator)) > 5 {
			return filepath.SkipDir
		}
		if !d.IsDir() && d.Name() == exeName() && filepath.Base(filepath.Dir(p)) == "bin" {
			found = p
		}
		return nil
	})
	return found
}

type asset struct {
	Binary struct {
		Package struct {
			Name     string `json:"name"`
			Link     string `json:"link"`
			Checksum string `json:"checksum"`
			Size     int64  `json:"size"`
		} `json:"package"`
	} `json:"binary"`
	Version struct {
		Semver string `json:"semver"`
	} `json:"version"`
}

func (m *Manager) lookup(ctx context.Context, major int, osName, arch string) (*asset, error) {
	u := fmt.Sprintf("%s/v3/assets/latest/%d/hotspot?architecture=%s&image_type=jre&os=%s",
		strings.TrimRight(m.EP.Adoptium, "/"), major, url.QueryEscape(arch), url.QueryEscape(osName))
	var list []asset
	if err := m.HTTP.GetJSON(ctx, u, &list); err != nil {
		var he *dl.HTTPError
		if errors.As(err, &he) && (he.Status == 404 || he.Status == 400) {
			return nil, nil
		}
		return nil, err
	}
	for i := range list {
		if list[i].Binary.Package.Link != "" {
			return &list[i], nil
		}
	}
	return nil, nil
}

// Ensure returns a java executable for the given major version, downloading
// a JRE first if none is installed.
func (m *Manager) Ensure(ctx context.Context, major int, rep task.Reporter) (string, error) {
	if rep == nil {
		rep = task.Nop
	}
	m.mu.Lock()
	defer m.mu.Unlock()
	dir := m.dirFor(major)
	if j := findJava(dir); j != "" {
		return j, nil
	}
	osName, archs := platform()
	rep.Stage(fmt.Sprintf("Downloading Java %d", major))
	var a *asset
	var err error
	for _, arch := range archs {
		if a, err = m.lookup(ctx, major, osName, arch); err != nil || a != nil {
			break
		}
	}
	if err != nil {
		return "", fmt.Errorf("looking up Java %d: %w", major, err)
	}
	if a == nil {
		return "", fmt.Errorf("no Java %d runtime is available for %s/%s", major, runtime.GOOS, runtime.GOARCH)
	}
	rep.Logf("Using Eclipse Temurin %s (%s)", a.Version.Semver, a.Binary.Package.Name)

	if err := os.MkdirAll(m.Dirs.Cache, 0o755); err != nil {
		return "", err
	}
	archive := filepath.Join(m.Dirs.Cache, a.Binary.Package.Name)
	it := dl.Item{URL: a.Binary.Package.Link, Path: archive, Size: a.Binary.Package.Size}
	_ = os.Remove(archive)
	err = m.HTTP.Fetch(ctx, []dl.Item{it}, func(p dl.Progress) {
		if p.TotalBytes > 0 {
			rep.Frac(float64(p.Bytes) / float64(p.TotalBytes))
		}
	})
	if err != nil {
		return "", fmt.Errorf("downloading Java %d: %w", major, err)
	}
	defer os.Remove(archive)
	if a.Binary.Package.Checksum != "" {
		if err := dl.VerifySHA256(archive, a.Binary.Package.Checksum); err != nil {
			return "", err
		}
	}

	rep.Stage(fmt.Sprintf("Installing Java %d", major))
	tmp := dir + ".installing"
	_ = os.RemoveAll(tmp)
	if err := extract(archive, tmp); err != nil {
		_ = os.RemoveAll(tmp)
		return "", fmt.Errorf("unpacking Java %d: %w", major, err)
	}
	_ = os.RemoveAll(dir)
	if err := os.Rename(tmp, dir); err != nil {
		return "", err
	}
	j := findJava(dir)
	if j == "" {
		return "", fmt.Errorf("Java %d archive contained no java executable", major)
	}
	if out, err := exec.CommandContext(ctx, j, "-version").CombinedOutput(); err != nil {
		return "", fmt.Errorf("installed Java %d does not run: %v: %s", major, err, strings.TrimSpace(string(out)))
	}
	rep.Logf("Java %d ready at %s", major, j)
	return j, nil
}

func extract(archive, dest string) error {
	if err := os.MkdirAll(dest, 0o755); err != nil {
		return err
	}
	if strings.HasSuffix(archive, ".zip") {
		return unzip(archive, dest)
	}
	return untargz(archive, dest)
}

// stripTop removes the single leading directory Temurin archives have.
func stripTop(name string) string {
	name = filepath.ToSlash(name)
	if i := strings.Index(name, "/"); i >= 0 {
		return name[i+1:]
	}
	return ""
}

func safeJoin(dest, rel string) (string, bool) {
	p := filepath.Join(dest, filepath.FromSlash(rel))
	r, err := filepath.Rel(dest, p)
	if err != nil || r == ".." || strings.HasPrefix(r, ".."+string(filepath.Separator)) {
		return "", false
	}
	return p, true
}

func untargz(archive, dest string) error {
	f, err := os.Open(archive)
	if err != nil {
		return err
	}
	defer f.Close()
	gz, err := gzip.NewReader(f)
	if err != nil {
		return err
	}
	defer gz.Close()
	tr := tar.NewReader(gz)
	for {
		h, err := tr.Next()
		if err == io.EOF {
			return nil
		}
		if err != nil {
			return err
		}
		rel := stripTop(h.Name)
		if rel == "" {
			continue
		}
		p, ok := safeJoin(dest, rel)
		if !ok {
			continue
		}
		switch h.Typeflag {
		case tar.TypeDir:
			if err := os.MkdirAll(p, 0o755); err != nil {
				return err
			}
		case tar.TypeReg:
			if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
				return err
			}
			out, err := os.OpenFile(p, os.O_CREATE|os.O_WRONLY|os.O_TRUNC, os.FileMode(h.Mode)&0o777|0o600)
			if err != nil {
				return err
			}
			_, err = io.Copy(out, tr)
			if cerr := out.Close(); err == nil {
				err = cerr
			}
			if err != nil {
				return err
			}
		case tar.TypeSymlink:
			// Only links that stay inside the runtime are allowed.
			target := h.Linkname
			resolved := target
			if !filepath.IsAbs(target) {
				resolved = filepath.Join(filepath.Dir(p), target)
			}
			if r, err := filepath.Rel(dest, resolved); err != nil || strings.HasPrefix(r, "..") || filepath.IsAbs(target) {
				continue
			}
			if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
				return err
			}
			_ = os.Remove(p)
			if err := os.Symlink(target, p); err != nil {
				return err
			}
		}
	}
}

func unzip(archive, dest string) error {
	zr, err := zip.OpenReader(archive)
	if err != nil {
		return err
	}
	defer zr.Close()
	for _, f := range zr.File {
		rel := stripTop(f.Name)
		if rel == "" {
			continue
		}
		p, ok := safeJoin(dest, rel)
		if !ok {
			continue
		}
		if f.FileInfo().IsDir() {
			if err := os.MkdirAll(p, 0o755); err != nil {
				return err
			}
			continue
		}
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			return err
		}
		rc, err := f.Open()
		if err != nil {
			return err
		}
		out, err := os.OpenFile(p, os.O_CREATE|os.O_WRONLY|os.O_TRUNC, 0o755)
		if err != nil {
			rc.Close()
			return err
		}
		_, err = io.Copy(out, rc)
		rc.Close()
		if cerr := out.Close(); err == nil {
			err = cerr
		}
		if err != nil {
			return err
		}
	}
	return nil
}

// Remove deletes the installed runtime for a major version.
func (m *Manager) Remove(major int) error { return os.RemoveAll(m.dirFor(major)) }

// Installed lists installed runtimes (for display).
func (m *Manager) Installed() []string {
	ents, _ := os.ReadDir(m.Dirs.Java)
	var out []string
	for _, e := range ents {
		if e.IsDir() && strings.HasPrefix(e.Name(), "jre-") && !strings.HasSuffix(e.Name(), ".installing") {
			out = append(out, e.Name())
		}
	}
	return out
}
