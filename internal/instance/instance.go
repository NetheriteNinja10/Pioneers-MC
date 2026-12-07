// Package instance stores Minecraft instances. An instance is just a
// directory, so there is no limit on how many can exist.
package instance

import (
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"regexp"
	"sort"
	"strings"
	"sync"
	"time"

	"pioneers-mc/internal/core"
)

type Instance struct {
	ID            string    `json:"id"`
	Name          string    `json:"name"`
	MCVersion     string    `json:"mcVersion"`
	Loader        string    `json:"loader,omitempty"`        // "", fabric, forge, neoforge
	LoaderVersion string    `json:"loaderVersion,omitempty"` // build chosen at creation
	VersionID     string    `json:"versionId,omitempty"`     // resolved version dir to launch
	MemoryMB      int       `json:"memoryMB"`
	JVMArgs       string    `json:"jvmArgs,omitempty"`
	JavaPath      string    `json:"javaPath,omitempty"` // per-instance override
	Username      string    `json:"username,omitempty"` // per-instance override
	Width         int       `json:"width,omitempty"`
	Height        int       `json:"height,omitempty"`
	Client        *bool     `json:"client,omitempty"`  // Pioneers client (coloured lighting mods); nil = off for older instances
	IconRev       int64     `json:"iconRev,omitempty"` // non-zero when icon.png exists; changes with each new icon
	Created       time.Time `json:"created"`
	LastPlayed    time.Time `json:"lastPlayed,omitempty"`
}

type Store struct {
	Dir string // instances directory
	mu  sync.Mutex
}

func NewStore(d core.Dirs) *Store { return &Store{Dir: d.Instances} }

var slugRE = regexp.MustCompile(`[^a-z0-9]+`)

func slug(name string) string {
	s := strings.Trim(slugRE.ReplaceAllString(strings.ToLower(name), "-"), "-")
	if s == "" {
		s = "instance"
	}
	if len(s) > 40 {
		s = strings.Trim(s[:40], "-")
	}
	return s
}

func (s *Store) path(id string) string { return filepath.Join(s.Dir, id) }

// GameDir is the instance's .minecraft equivalent (mods, saves, config...).
func (s *Store) GameDir(id string) string { return filepath.Join(s.path(id), "minecraft") }

// NativesDir is where native libraries are unpacked at launch.
func (s *Store) NativesDir(id string) string { return filepath.Join(s.path(id), "natives") }

// IconPath is the instance icon (a PNG), which may not exist.
func (s *Store) IconPath(id string) string { return filepath.Join(s.path(id), "icon.png") }

// MaxIconBytes bounds an uploaded icon.
const MaxIconBytes = 512 << 10

var pngMagic = []byte{0x89, 'P', 'N', 'G', 0x0d, 0x0a, 0x1a, 0x0a}

// SetIcon stores a PNG as the instance icon; nil png removes it.
func (s *Store) SetIcon(id string, png []byte) error {
	in, err := s.Get(id)
	if err != nil {
		return err
	}
	if png == nil {
		if err := os.Remove(s.IconPath(id)); err != nil && !errors.Is(err, os.ErrNotExist) {
			return err
		}
		in.IconRev = 0
		return s.Save(in)
	}
	if len(png) > MaxIconBytes {
		return fmt.Errorf("icon is too large (max %d KB)", MaxIconBytes>>10)
	}
	if len(png) < 8 || string(png[:8]) != string(pngMagic) {
		return errors.New("icon must be a PNG image")
	}
	if err := os.WriteFile(s.IconPath(id), png, 0o644); err != nil {
		return err
	}
	in.IconRev = time.Now().UnixNano()
	return s.Save(in)
}

func (s *Store) validID(id string) bool {
	return id != "" && id == filepath.Base(id) && !strings.HasPrefix(id, ".") && !strings.ContainsAny(id, `/\`)
}

func (s *Store) Get(id string) (*Instance, error) {
	if !s.validID(id) {
		return nil, fmt.Errorf("invalid instance id %q", id)
	}
	b, err := os.ReadFile(filepath.Join(s.path(id), "instance.json"))
	if err != nil {
		if errors.Is(err, os.ErrNotExist) {
			return nil, fmt.Errorf("no such instance %q", id)
		}
		return nil, err
	}
	var in Instance
	if err := json.Unmarshal(b, &in); err != nil {
		return nil, fmt.Errorf("instance %s: %w", id, err)
	}
	in.ID = id
	return &in, nil
}

// Find resolves an id or (case-insensitive) name.
func (s *Store) Find(ref string) (*Instance, error) {
	if in, err := s.Get(ref); err == nil {
		return in, nil
	}
	for _, in := range s.List() {
		if strings.EqualFold(in.Name, ref) {
			return in, nil
		}
	}
	return nil, fmt.Errorf("no such instance %q", ref)
}

// List returns all instances, most recently played first.
func (s *Store) List() []*Instance {
	ents, _ := os.ReadDir(s.Dir)
	out := []*Instance{}
	for _, e := range ents {
		if !e.IsDir() {
			continue
		}
		if in, err := s.Get(e.Name()); err == nil {
			out = append(out, in)
		}
	}
	sort.Slice(out, func(i, j int) bool {
		a, b := out[i].LastPlayed, out[j].LastPlayed
		if a.Equal(b) {
			return out[i].Created.After(out[j].Created)
		}
		return a.After(b)
	})
	return out
}

func (s *Store) Save(in *Instance) error {
	if !s.validID(in.ID) {
		return fmt.Errorf("invalid instance id %q", in.ID)
	}
	return core.WriteJSON(filepath.Join(s.path(in.ID), "instance.json"), in)
}

// UseClient reports whether the Pioneers client is enabled for the instance.
func (in *Instance) UseClient() bool { return in.Client != nil && *in.Client }

func (in *Instance) Validate() error {
	in.Name = strings.TrimSpace(in.Name)
	switch {
	case in.Name == "":
		return errors.New("instance name is required")
	case len(in.Name) > 64:
		return errors.New("instance name is too long (max 64)")
	case in.MCVersion == "":
		return errors.New("a Minecraft version is required")
	case in.MemoryMB < 256 || in.MemoryMB > 1<<20:
		return errors.New("memory must be between 256 MB and 1 TB")
	case in.Username != "" && !regexp.MustCompile(`^[A-Za-z0-9_]{1,16}$`).MatchString(in.Username):
		return errors.New("username must be 1-16 letters, digits or underscores")
	}
	return nil
}

// Create validates, allocates a unique id and writes the instance.
func (s *Store) Create(in *Instance) error {
	if err := in.Validate(); err != nil {
		return err
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	base := slug(in.Name)
	id := base
	for n := 2; ; n++ {
		if _, err := os.Stat(s.path(id)); errors.Is(err, os.ErrNotExist) {
			break
		}
		id = fmt.Sprintf("%s-%d", base, n)
	}
	in.ID = id
	in.Created = time.Now().UTC()
	if err := os.MkdirAll(s.GameDir(id), 0o755); err != nil {
		return err
	}
	return s.Save(in)
}

func (s *Store) Delete(id string) error {
	if !s.validID(id) {
		return fmt.Errorf("invalid instance id %q", id)
	}
	if _, err := s.Get(id); err != nil {
		return err
	}
	return os.RemoveAll(s.path(id))
}

// Duplicate copies an instance including its worlds and mods.
func (s *Store) Duplicate(id, newName string) (*Instance, error) {
	src, err := s.Get(id)
	if err != nil {
		return nil, err
	}
	cp := *src
	cp.Name = newName
	if cp.Name == "" {
		cp.Name = src.Name + " copy"
	}
	cp.LastPlayed = time.Time{}
	if err := s.Create(&cp); err != nil {
		return nil, err
	}
	cp.IconRev = 0
	if b, err := os.ReadFile(s.IconPath(id)); err == nil {
		_ = s.SetIcon(cp.ID, b)
	}
	if err := copyTree(s.GameDir(id), s.GameDir(cp.ID)); err != nil {
		_ = s.Delete(cp.ID)
		return nil, err
	}
	return &cp, nil
}

func copyTree(src, dst string) error {
	return filepath.WalkDir(src, func(p string, d os.DirEntry, err error) error {
		if err != nil {
			if errors.Is(err, os.ErrNotExist) {
				return nil
			}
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
			out, err := os.Create(target)
			if err != nil {
				return err
			}
			if _, err := io.Copy(out, in); err != nil {
				out.Close()
				return err
			}
			return out.Close()
		}
		return nil // skip symlinks and special files
	})
}
