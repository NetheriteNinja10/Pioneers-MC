// Package preset saves chosen files of an instance (keybinds, options,
// server list, mod configs...) under a name and applies them to any other
// instance, for example after moving to an updated modpack for a server.
package preset

import (
	"bufio"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"regexp"
	"sort"
	"strings"
	"time"

	"pioneers-mc/internal/pack"
)

const (
	ModeCopy = "copy" // the file or folder is copied as it is
	ModeKeys = "keys" // options.txt only: just the key_* lines are saved and applied
)

// MaxBytes bounds a preset so a stray world folder cannot fill the disk.
const MaxBytes = 256 << 20

type Item struct {
	Path string `json:"path"` // relative to the instance's game folder
	Mode string `json:"mode"`
}

type Preset struct {
	Name    string    `json:"name"`
	Created time.Time `json:"created"`
	Items   []Item    `json:"items"`
}

var slugRE = regexp.MustCompile(`[^a-z0-9]+`)

func slug(name string) string {
	return strings.Trim(slugRE.ReplaceAllString(strings.ToLower(name), "-"), "-")
}

func dirOf(root, name string) (string, error) {
	s := slug(name)
	if s == "" || len(name) > 64 {
		return "", errors.New("preset name must be 1-64 characters with letters or digits")
	}
	return filepath.Join(root, s), nil
}

// Common lists the usual things worth saving that exist in gameDir.
func Common(gameDir string) []Item {
	var out []Item
	add := func(p, mode string) {
		if _, err := os.Stat(filepath.Join(gameDir, filepath.FromSlash(p))); err == nil {
			out = append(out, Item{Path: p, Mode: mode})
		}
	}
	add("options.txt", ModeKeys)
	add("options.txt", ModeCopy)
	add("optionsof.txt", ModeCopy)
	add("optionsshaders.txt", ModeCopy)
	add("servers.dat", ModeCopy)
	add("config", ModeCopy)
	return out
}

func validate(items []Item) error {
	if len(items) == 0 {
		return errors.New("choose at least one file to save")
	}
	for _, it := range items {
		if _, err := pack.SafeRel(it.Path); err != nil {
			return fmt.Errorf("%q: %w", it.Path, err)
		}
		if it.Mode != ModeCopy && it.Mode != ModeKeys {
			return fmt.Errorf("%q: unknown mode %q", it.Path, it.Mode)
		}
		if it.Mode == ModeKeys && it.Path != "options.txt" {
			return errors.New("keys-only mode works on options.txt")
		}
	}
	return nil
}

// stored file name for an item inside the preset folder
func stored(it Item) string {
	if it.Mode == ModeKeys {
		return filepath.Join("keys", "options.txt")
	}
	return filepath.Join("files", filepath.FromSlash(it.Path))
}

// Save replaces the preset called name with the given items from gameDir.
func Save(root, gameDir, name string, items []Item) (*Preset, error) {
	if err := validate(items); err != nil {
		return nil, err
	}
	dir, err := dirOf(root, name)
	if err != nil {
		return nil, err
	}
	tmp := dir + ".tmp"
	_ = os.RemoveAll(tmp)
	if err := os.MkdirAll(tmp, 0o755); err != nil {
		return nil, err
	}
	var total int64
	var kept []Item
	for _, it := range items {
		src := filepath.Join(gameDir, filepath.FromSlash(it.Path))
		dst := filepath.Join(tmp, stored(it))
		if it.Mode == ModeKeys {
			ok, err := writeKeys(src, dst)
			if err != nil {
				os.RemoveAll(tmp)
				return nil, err
			}
			if !ok {
				continue
			}
		} else if _, err := os.Stat(src); err != nil {
			continue // not there: nothing to save
		} else if err := copyTree(src, dst, &total); err != nil {
			os.RemoveAll(tmp)
			return nil, err
		}
		kept = append(kept, it)
	}
	if len(kept) == 0 {
		os.RemoveAll(tmp)
		return nil, errors.New("none of the chosen files exist in this instance yet (start the game once first)")
	}
	p := &Preset{Name: strings.TrimSpace(name), Created: time.Now().UTC(), Items: kept}
	b, _ := json.MarshalIndent(p, "", "  ")
	if err := os.WriteFile(filepath.Join(tmp, "preset.json"), b, 0o644); err != nil {
		os.RemoveAll(tmp)
		return nil, err
	}
	_ = os.RemoveAll(dir)
	if err := os.Rename(tmp, dir); err != nil {
		return nil, err
	}
	return p, nil
}

// List returns all saved presets, newest first.
func List(root string) []Preset {
	ents, _ := os.ReadDir(root)
	out := []Preset{}
	for _, e := range ents {
		if !e.IsDir() || strings.HasSuffix(e.Name(), ".tmp") {
			continue
		}
		b, err := os.ReadFile(filepath.Join(root, e.Name(), "preset.json"))
		if err != nil {
			continue
		}
		var p Preset
		if json.Unmarshal(b, &p) == nil {
			out = append(out, p)
		}
	}
	sort.Slice(out, func(i, j int) bool { return out[i].Created.After(out[j].Created) })
	return out
}

func Delete(root, name string) error {
	dir, err := dirOf(root, name)
	if err != nil {
		return err
	}
	if _, err := os.Stat(filepath.Join(dir, "preset.json")); err != nil {
		return fmt.Errorf("no preset %q", name)
	}
	return os.RemoveAll(dir)
}

// Apply writes the preset into gameDir. Files it would overwrite are first
// copied to backupDir. It returns the paths it applied.
func Apply(root, name, gameDir, backupDir string) ([]string, error) {
	dir, err := dirOf(root, name)
	if err != nil {
		return nil, err
	}
	b, err := os.ReadFile(filepath.Join(dir, "preset.json"))
	if err != nil {
		return nil, fmt.Errorf("no preset %q", name)
	}
	var p Preset
	if err := json.Unmarshal(b, &p); err != nil {
		return nil, err
	}
	if err := validate(p.Items); err != nil {
		return nil, fmt.Errorf("preset is damaged: %w", err)
	}
	var applied []string
	for _, it := range p.Items {
		dst := filepath.Join(gameDir, filepath.FromSlash(it.Path))
		src := filepath.Join(dir, stored(it))
		if _, err := os.Stat(dst); err == nil {
			var n int64
			if err := copyTree(dst, filepath.Join(backupDir, filepath.FromSlash(it.Path)), &n); err != nil {
				return applied, fmt.Errorf("backup of %s: %w", it.Path, err)
			}
		}
		if it.Mode == ModeKeys {
			if err := mergeKeys(src, dst); err != nil {
				return applied, err
			}
		} else {
			var n int64
			if err := copyTree(src, dst, &n); err != nil {
				return applied, err
			}
		}
		label := it.Path
		if it.Mode == ModeKeys {
			label += " (keybinds)"
		}
		applied = append(applied, label)
	}
	return applied, nil
}

func isKey(line string) bool { return strings.HasPrefix(line, "key_") }

func readLines(p string) ([]string, error) {
	f, err := os.Open(p)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	var out []string
	sc := bufio.NewScanner(f)
	sc.Buffer(make([]byte, 1<<20), 1<<20)
	for sc.Scan() {
		out = append(out, strings.TrimRight(sc.Text(), "\r"))
	}
	return out, sc.Err()
}

// writeKeys saves only the key_* lines of an options.txt.
func writeKeys(src, dst string) (bool, error) {
	lines, err := readLines(src)
	if err != nil {
		if errors.Is(err, os.ErrNotExist) {
			return false, nil
		}
		return false, err
	}
	var keys []string
	for _, l := range lines {
		if isKey(l) {
			keys = append(keys, l)
		}
	}
	if len(keys) == 0 {
		return false, nil
	}
	if err := os.MkdirAll(filepath.Dir(dst), 0o755); err != nil {
		return false, err
	}
	return true, os.WriteFile(dst, []byte(strings.Join(keys, "\n")+"\n"), 0o644)
}

// mergeKeys replaces the key_* lines of dst with those in src and keeps every
// other line, so the rest of the game's options are left alone.
func mergeKeys(src, dst string) error {
	keys, err := readLines(src)
	if err != nil {
		return err
	}
	byName := map[string]string{}
	for _, k := range keys {
		name, _, _ := strings.Cut(k, ":")
		byName[name] = k
	}
	cur, err := readLines(dst)
	if err != nil && !errors.Is(err, os.ErrNotExist) {
		return err
	}
	var out []string
	done := map[string]bool{}
	for _, l := range cur {
		if isKey(l) {
			name, _, _ := strings.Cut(l, ":")
			if nl, ok := byName[name]; ok {
				out = append(out, nl)
				done[name] = true
				continue
			}
		}
		out = append(out, l)
	}
	for _, k := range keys {
		name, _, _ := strings.Cut(k, ":")
		if !done[name] {
			out = append(out, k)
		}
	}
	if err := os.MkdirAll(filepath.Dir(dst), 0o755); err != nil {
		return err
	}
	return os.WriteFile(dst, []byte(strings.Join(out, "\n")+"\n"), 0o644)
}

func copyTree(src, dst string, total *int64) error {
	return filepath.WalkDir(src, func(p string, d os.DirEntry, err error) error {
		if err != nil {
			return err
		}
		rel, _ := filepath.Rel(src, p)
		target := filepath.Join(dst, rel)
		switch {
		case d.IsDir():
			return os.MkdirAll(target, 0o755)
		case d.Type().IsRegular():
			in, err := os.Open(p)
			if err != nil {
				return err
			}
			defer in.Close()
			if err := os.MkdirAll(filepath.Dir(target), 0o755); err != nil {
				return err
			}
			out, err := os.Create(target)
			if err != nil {
				return err
			}
			n, err := io.Copy(out, in)
			*total += n
			if err == nil && *total > MaxBytes {
				err = errors.New("preset is too large (max 256 MB); choose fewer folders")
			}
			if cerr := out.Close(); err == nil {
				err = cerr
			}
			return err
		}
		return nil
	})
}
