package launcher

import (
	"archive/zip"
	"crypto/sha256"
	"encoding/hex"
	"fmt"
	"io"
	"os"
	"path"
	"path/filepath"
	"sort"
	"strings"
	"time"

	"pioneers-mc/internal/pack"
	"pioneers-mc/internal/task"
)

// JarModsDir is the instance folder whose files are merged into the game jar.
func (l *Launcher) JarModsDir(id string) string {
	return filepath.Join(l.Store.GameDir(id), "jarmods")
}

type jarSource struct {
	archive string // a .zip/.jar whose contents are overlaid
	file    string // a loose file...
	rel     string // ...and its path inside the jar
}

// jarModSources lists what to overlay, in order: archives by name, then loose
// files by path (so loose files win).
func jarModSources(dir string) ([]jarSource, error) {
	var archives, loose []jarSource
	err := filepath.WalkDir(dir, func(p string, d os.DirEntry, err error) error {
		if err != nil {
			if os.IsNotExist(err) {
				return nil
			}
			return err
		}
		if d.IsDir() || !d.Type().IsRegular() {
			return nil
		}
		rel, _ := filepath.Rel(dir, p)
		low := strings.ToLower(rel)
		if filepath.Dir(rel) == "." && (strings.HasSuffix(low, ".zip") || strings.HasSuffix(low, ".jar")) {
			archives = append(archives, jarSource{archive: p})
			return nil
		}
		if strings.HasPrefix(filepath.Base(rel), ".") {
			return nil
		}
		loose = append(loose, jarSource{file: p, rel: filepath.ToSlash(rel)})
		return nil
	})
	sort.Slice(archives, func(i, j int) bool { return archives[i].archive < archives[j].archive })
	sort.Slice(loose, func(i, j int) bool { return loose[i].rel < loose[j].rel })
	return append(archives, loose...), err
}

func isSignature(name string) bool {
	u := strings.ToUpper(name)
	return strings.HasPrefix(u, "META-INF/") && (strings.HasSuffix(u, ".SF") || strings.HasSuffix(u, ".RSA") ||
		strings.HasSuffix(u, ".DSA") || strings.HasSuffix(u, ".EC"))
}

// moddedJar returns the game jar to put on the classpath. With nothing in the
// instance's jarmods folder that is base itself. Otherwise it is a patched
// copy that keeps base's file name (NeoForge/Forge match the jar by name), in
// a per-instance cache keyed by the contents of the folder.
func (l *Launcher) moddedJar(id, base string, rep task.Reporter) (string, error) {
	srcs, err := jarModSources(l.JarModsDir(id))
	if err != nil {
		return "", err
	}
	if len(srcs) == 0 {
		return base, nil
	}
	h := sha256.New()
	bst, err := os.Stat(base)
	if err != nil {
		return "", err
	}
	fmt.Fprintf(h, "base %s %d\n", filepath.Base(base), bst.Size())
	for _, s := range srcs {
		p := s.archive
		if p == "" {
			p = s.file
		}
		st, err := os.Stat(p)
		if err != nil {
			return "", err
		}
		fmt.Fprintf(h, "%s %s %d %d\n", p, s.rel, st.Size(), st.ModTime().UnixNano())
	}
	key := hex.EncodeToString(h.Sum(nil))[:16]
	cacheRoot := filepath.Join(l.Store.Dir, id, "jarmods-cache")
	out := filepath.Join(cacheRoot, key, filepath.Base(base))
	if _, err := os.Stat(out); err == nil {
		return out, nil
	}
	rep.Stage("Patching the game jar with jarmods")
	rep.Logf("jarmods: merging %d item(s) into %s", len(srcs), filepath.Base(base))
	_ = os.RemoveAll(cacheRoot)
	if err := os.MkdirAll(filepath.Dir(out), 0o755); err != nil {
		return "", err
	}
	tmp := out + ".tmp"
	if err := buildJar(base, srcs, tmp, rep); err != nil {
		_ = os.Remove(tmp)
		return "", err
	}
	if err := os.Rename(tmp, out); err != nil {
		return "", err
	}
	return out, nil
}

func buildJar(base string, srcs []jarSource, out string, rep task.Reporter) error {
	zr, err := zip.OpenReader(base)
	if err != nil {
		return err
	}
	defer zr.Close()
	// final content: name -> opener
	type entry struct {
		open func() (io.ReadCloser, error)
		mod  time.Time
	}
	files := map[string]entry{}
	var order []string
	put := func(name string, e entry) {
		if _, ok := files[name]; !ok {
			order = append(order, name)
		}
		files[name] = e
	}
	for _, f := range zr.File {
		if f.FileInfo().IsDir() || isSignature(f.Name) {
			continue
		}
		f := f
		put(f.Name, entry{open: f.Open, mod: f.Modified})
	}
	var closers []*zip.ReadCloser
	defer func() {
		for _, c := range closers {
			c.Close()
		}
	}()
	for _, s := range srcs {
		if s.archive != "" {
			ar, err := zip.OpenReader(s.archive)
			if err != nil {
				return fmt.Errorf("%s: %w", filepath.Base(s.archive), err)
			}
			closers = append(closers, ar)
			for _, f := range ar.File {
				if f.FileInfo().IsDir() || isSignature(f.Name) {
					continue
				}
				if _, err := pack.SafeRel(f.Name); err != nil {
					return fmt.Errorf("%s: unsafe entry %q", filepath.Base(s.archive), f.Name)
				}
				f := f
				put(path.Clean(f.Name), entry{open: f.Open, mod: f.Modified})
			}
			continue
		}
		if _, err := pack.SafeRel(s.rel); err != nil {
			return fmt.Errorf("jarmods file %q: %w", s.rel, err)
		}
		p := s.file
		put(s.rel, entry{open: func() (io.ReadCloser, error) { return os.Open(p) }})
	}
	f, err := os.Create(out)
	if err != nil {
		return err
	}
	zw := zip.NewWriter(f)
	for _, name := range order {
		e := files[name]
		w, err := zw.CreateHeader(&zip.FileHeader{Name: name, Method: zip.Deflate, Modified: e.mod})
		if err != nil {
			f.Close()
			return err
		}
		rc, err := e.open()
		if err != nil {
			f.Close()
			return err
		}
		_, err = io.Copy(w, rc)
		rc.Close()
		if err != nil {
			f.Close()
			return err
		}
	}
	if err := zw.Close(); err != nil {
		f.Close()
		return err
	}
	return f.Close()
}
