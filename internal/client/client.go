// Package client installs the "Pioneers client": a small set of mods (coloured
// lighting and what it needs) that an instance can opt into. Which mods apply
// depends on the Minecraft version and loader; combinations with no entry in
// Targets simply get nothing.
package client

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"strings"

	"pioneers-mc/internal/dl"
)

// Component is one mod jar in the client.
type Component struct {
	ID   string // short name, also the drop-folder prefix for manual components
	File string // file name inside the instance's mods folder
	URL  string // empty for manual components
	SHA1 string
	Size int64
	// Manual components are third-party mods we may not download or host.
	// They are copied from <root>/client/ when the user has put them there.
	Manual   bool
	Homepage string // where the user gets a manual component
}

// Target is the client for one Minecraft version + loader.
type Target struct {
	MC, Loader string
	Components []Component
}

// Pioneers-hosted jar, attached to the client-1 release of the launcher repo.
const hostedBase = "https://github.com/NetheriteNinja10/Pioneers-MC/releases/download/client-1/"

// Targets is what the client contains. 26.3 and 1.21.11 are listed so the
// option is understood there, but have no build yet (empty Components).
var Targets = []Target{
	{MC: "1.21.1", Loader: "neoforge", Components: []Component{
		{ID: "sodium", File: "sodium-neoforge-0.8.13+mc1.21.1.jar",
			URL:  "https://cdn.modrinth.com/data/AANobbMI/versions/uMOpc5uV/sodium-neoforge-0.8.13%2Bmc1.21.1.jar",
			SHA1: "1757289be21ed18db5b0d90703fa3db1b2de5693", Size: 1292934},
		{ID: "luxium", File: "luxium.jar", Manual: true, Homepage: "https://www.curseforge.com/minecraft/mc-mods/luxium"},
		{ID: "luxvoxy", File: "luxvoxy-1.2.0.jar", URL: hostedBase + "luxvoxy-1.2.0.jar",
			SHA1: "2d327cebd822fd84eecb572be2ddebee64348839"},
	}},
	{MC: "1.21.11"}, {MC: "26.3"},
}

// Known reports whether the client option applies to this version at all.
func Known(mc string) bool {
	for _, t := range Targets {
		if t.MC == mc {
			return true
		}
	}
	return false
}

// Find returns the target for a version and loader ("" is vanilla), if it has components.
func Find(mc, loader string) (Target, bool) {
	for _, t := range Targets {
		if t.MC == mc && (t.Loader == loader) && len(t.Components) > 0 {
			return t, true
		}
	}
	return Target{}, false
}

const stateFile = ".pioneers-client.json"

type state struct {
	Files []string `json:"files"`
}

// Reporter is the subset of task.Reporter the installer needs.
type Reporter interface {
	Logf(format string, args ...any)
}

// Remove deletes the mods this package installed earlier (and nothing else).
func Remove(gameDir string) error {
	mods := filepath.Join(gameDir, "mods")
	var st state
	if b, err := os.ReadFile(filepath.Join(mods, stateFile)); err == nil {
		_ = json.Unmarshal(b, &st)
	}
	for _, f := range st.Files {
		if f == filepath.Base(f) {
			_ = os.Remove(filepath.Join(mods, f))
		}
	}
	err := os.Remove(filepath.Join(mods, stateFile))
	if err != nil && !errors.Is(err, os.ErrNotExist) {
		return err
	}
	return nil
}

// Install makes the instance's mods folder match the client for (mc, loader).
// Mods installed by an earlier run that are no longer wanted are removed.
// It never fails because a manual component is missing: it logs where to get
// it and installs the rest. dropDir is where manual jars are looked up.
func Install(ctx context.Context, h *dl.Client, dropDir, gameDir, mc, loader string, rep Reporter) error {
	t, ok := Find(mc, loader)
	if !ok {
		_ = Remove(gameDir)
		if Known(mc) {
			rep.Logf("Pioneers client: no build for Minecraft %s with %s yet", mc, loaderName(loader))
		} else {
			rep.Logf("Pioneers client: not available for Minecraft %s", mc)
		}
		return nil
	}
	mods := filepath.Join(gameDir, "mods")
	if err := os.MkdirAll(mods, 0o755); err != nil {
		return err
	}
	var items []dl.Item
	var want []string
	var missing []Component
	for _, c := range t.Components {
		if c.Manual {
			if src := findManual(dropDir, c.ID); src != "" {
				if err := copyFile(src, filepath.Join(mods, c.File)); err != nil {
					return err
				}
				want = append(want, c.File)
			} else {
				missing = append(missing, c)
			}
			continue
		}
		items = append(items, dl.Item{URL: c.URL, Path: filepath.Join(mods, c.File), SHA1: c.SHA1, Size: c.Size})
		want = append(want, c.File)
	}
	// The coloured lighting mod cannot load without every manual dependency,
	// so skip it (and say so) rather than leave an instance that crashes.
	if len(missing) > 0 {
		items, want = dropDependents(items, want, t, mods)
		for _, c := range missing {
			rep.Logf("Pioneers client: %s is needed for coloured lighting. Download it from %s and put the jar in %s, then launch again.",
				c.ID, c.Homepage, dropDir)
		}
	}
	if err := h.Fetch(ctx, items, nil); err != nil {
		return fmt.Errorf("pioneers client: %w", err)
	}
	return writeState(mods, want, t)
}

// dropDependents removes components that need a missing manual mod.
func dropDependents(items []dl.Item, want []string, t Target, mods string) ([]dl.Item, []string) {
	skip := map[string]bool{}
	for _, c := range t.Components {
		if c.ID == "luxvoxy" {
			skip[filepath.Join(mods, c.File)] = true
			skip[c.File] = true
		}
	}
	var i2 []dl.Item
	for _, it := range items {
		if !skip[it.Path] {
			i2 = append(i2, it)
		}
	}
	var w2 []string
	for _, f := range want {
		if !skip[f] {
			w2 = append(w2, f)
		}
	}
	return i2, w2
}

func writeState(mods string, want []string, t Target) error {
	var old state
	if b, err := os.ReadFile(filepath.Join(mods, stateFile)); err == nil {
		_ = json.Unmarshal(b, &old)
	}
	keep := map[string]bool{}
	for _, f := range want {
		keep[f] = true
	}
	for _, f := range old.Files {
		if !keep[f] && f == filepath.Base(f) {
			_ = os.Remove(filepath.Join(mods, f))
		}
	}
	// a skipped component from an earlier run must not linger either
	for _, c := range t.Components {
		if !keep[c.File] {
			_ = os.Remove(filepath.Join(mods, c.File))
		}
	}
	sort.Strings(want)
	b, _ := json.Marshal(state{Files: want})
	return os.WriteFile(filepath.Join(mods, stateFile), b, 0o644)
}

func findManual(dir, id string) string {
	ents, _ := os.ReadDir(dir)
	for _, e := range ents {
		n := strings.ToLower(e.Name())
		if !e.IsDir() && strings.HasPrefix(n, id) && strings.HasSuffix(n, ".jar") {
			return filepath.Join(dir, e.Name())
		}
	}
	return ""
}

func copyFile(src, dst string) error {
	b, err := os.ReadFile(src)
	if err != nil {
		return err
	}
	return os.WriteFile(dst, b, 0o644)
}

func loaderName(l string) string {
	if l == "" {
		return "vanilla"
	}
	return l
}
