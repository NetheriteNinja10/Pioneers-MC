// Package loader installs mod loaders into the shared data directory.
//
//   - Fabric (and its forks Legacy Fabric for 1.8.9/1.12.2 and Babric for
//     Beta 1.7.3): the meta API serves a ready-made version profile.
//   - Forge / NeoForge: the official installer is run headlessly.
package loader

import (
	"archive/zip"
	"bufio"
	"context"
	"encoding/json"
	"encoding/xml"
	"errors"
	"fmt"
	"io"
	"net/url"
	"os"
	"os/exec"
	"path/filepath"
	"sort"
	"strings"
	"sync"
	"time"

	"pioneers-mc/internal/core"
	"pioneers-mc/internal/dl"
	"pioneers-mc/internal/mc"
	"pioneers-mc/internal/proc"
	"pioneers-mc/internal/task"
)

type Kind string

const (
	Fabric   Kind = "fabric"
	Forge    Kind = "forge"
	NeoForge Kind = "neoforge"
)

var Kinds = []Kind{Fabric, Forge, NeoForge}

func Valid(k string) bool {
	for _, x := range Kinds {
		if string(x) == k {
			return true
		}
	}
	return false
}

type Version struct {
	Version     string `json:"version"`
	Stable      bool   `json:"stable"`
	Recommended bool   `json:"recommended"`
}

type Manager struct {
	Dirs core.Dirs
	EP   core.Endpoints
	HTTP *dl.Client

	mu    sync.Mutex
	cache map[string]cached

	installMu sync.Mutex // loader installers share one libraries directory
}

type cached struct {
	at time.Time
	b  []byte
}

func (m *Manager) fetchCached(ctx context.Context, u string) ([]byte, error) {
	m.mu.Lock()
	if c, ok := m.cache[u]; ok && time.Since(c.at) < 10*time.Minute {
		m.mu.Unlock()
		return c.b, nil
	}
	m.mu.Unlock()
	b, err := m.HTTP.GetBytes(ctx, u)
	if err != nil {
		return nil, err
	}
	m.mu.Lock()
	if m.cache == nil {
		m.cache = map[string]cached{}
	}
	m.cache[u] = cached{time.Now(), b}
	m.mu.Unlock()
	return b, nil
}

// List returns loader builds available for a Minecraft version, newest first.
func (m *Manager) List(ctx context.Context, k Kind, mc string) ([]Version, error) {
	switch k {
	case Fabric:
		return m.listFabric(ctx, mc)
	case Forge:
		return m.listForge(ctx, mc)
	case NeoForge:
		return m.listNeoForge(ctx, mc)
	}
	return nil, fmt.Errorf("unknown loader %q", k)
}

// ---- Fabric family ------------------------------------------------------

func (m *Manager) fabricBases() []string {
	return []string{m.EP.FabricMeta, m.EP.LegacyFabricMeta, m.EP.BabricMeta}
}

func (m *Manager) listFabric(ctx context.Context, mc string) ([]Version, error) {
	var lastErr error
	for _, base := range m.fabricBases() {
		if base == "" {
			continue
		}
		b, err := m.fetchCached(ctx, strings.TrimRight(base, "/")+"/v2/versions/loader/"+url.PathEscape(mc))
		if err != nil {
			var he *dl.HTTPError
			if !errors.As(err, &he) {
				lastErr = err
			}
			continue // 400/404: this meta server doesn't know the version
		}
		var raw []struct {
			Loader struct {
				Version string `json:"version"`
				Stable  bool   `json:"stable"`
			} `json:"loader"`
		}
		if json.Unmarshal(b, &raw) != nil || len(raw) == 0 {
			continue
		}
		var out []Version
		rec := false
		for _, r := range raw {
			v := Version{Version: r.Loader.Version, Stable: r.Loader.Stable}
			if v.Stable && !rec {
				v.Recommended, rec = true, true
			}
			out = append(out, v)
		}
		if !rec {
			out[0].Recommended = true
		}
		return out, nil
	}
	return nil, lastErr
}

func (m *Manager) installFabric(ctx context.Context, mc, ver string, rep task.Reporter) (string, error) {
	var lastErr error
	for _, base := range m.fabricBases() {
		if base == "" {
			continue
		}
		u := fmt.Sprintf("%s/v2/versions/loader/%s/%s/profile/json", strings.TrimRight(base, "/"), url.PathEscape(mc), url.PathEscape(ver))
		b, err := m.HTTP.GetBytes(ctx, u)
		if err != nil {
			var he *dl.HTTPError
			if !errors.As(err, &he) {
				lastErr = err
			}
			continue
		}
		var p struct {
			ID           string `json:"id"`
			InheritsFrom string `json:"inheritsFrom"`
		}
		if err := json.Unmarshal(b, &p); err != nil || p.ID == "" {
			lastErr = fmt.Errorf("fabric profile from %s is invalid", base)
			continue
		}
		dir := filepath.Join(m.Dirs.Versions, p.ID)
		if err := os.MkdirAll(dir, 0o755); err != nil {
			return "", err
		}
		if err := os.WriteFile(filepath.Join(dir, p.ID+".json"), b, 0o644); err != nil {
			return "", err
		}
		rep.Logf("Installed %s", p.ID)
		return p.ID, nil
	}
	if lastErr == nil {
		lastErr = fmt.Errorf("Fabric loader %s is not available for Minecraft %s", ver, mc)
	}
	return "", lastErr
}

// ---- Forge --------------------------------------------------------------

func (m *Manager) listForge(ctx context.Context, mc string) ([]Version, error) {
	b, err := m.fetchCached(ctx, strings.TrimRight(m.EP.ForgeMaven, "/")+"/net/minecraftforge/forge/maven-metadata.xml")
	if err != nil {
		return nil, err
	}
	var md struct {
		Versions []string `xml:"versioning>versions>version"`
	}
	if err := xml.Unmarshal(b, &md); err != nil {
		return nil, err
	}
	// Entries look like "1.12.2-14.23.5.2859" (or "1.8.9-11.15.1.2318-1.8.9").
	var out []Version
	for i := len(md.Versions) - 1; i >= 0; i-- {
		if rest, ok := strings.CutPrefix(md.Versions[i], mc+"-"); ok && rest != "" {
			out = append(out, Version{Version: rest, Stable: true})
		}
	}
	if len(out) == 0 {
		return nil, nil
	}
	sortVersionsDesc(out)
	// Mark the promoted "recommended" (or "latest") build.
	var promos struct {
		Promos map[string]string `json:"promos"`
	}
	if pb, err := m.fetchCached(ctx, m.EP.ForgePromos); err == nil && json.Unmarshal(pb, &promos) == nil {
		want := promos.Promos[mc+"-recommended"]
		if want == "" {
			want = promos.Promos[mc+"-latest"]
		}
		for i := range out {
			if out[i].Version == want || strings.HasPrefix(out[i].Version, want+"-") {
				out[i].Recommended = true
				break
			}
		}
	}
	return out, nil
}

// ---- NeoForge -----------------------------------------------------------

// NeoForgePrefix maps a Minecraft version to the prefix NeoForge uses:
// 1.21.1 -> "21.1.", 1.21 -> "21.0.", and the year-based scheme 26.3 -> "26.3.".
func NeoForgePrefix(mc string) string {
	if rest, ok := strings.CutPrefix(mc, "1."); ok {
		if !strings.Contains(rest, ".") {
			rest += ".0"
		}
		return rest + "."
	}
	return mc + "."
}

func (m *Manager) listNeoForge(ctx context.Context, mc string) ([]Version, error) {
	b, err := m.fetchCached(ctx, strings.TrimRight(m.EP.NeoForgeMaven, "/")+"/api/maven/versions/releases/net/neoforged/neoforge")
	if err != nil {
		return nil, err
	}
	var d struct {
		Versions []string `json:"versions"`
	}
	if err := json.Unmarshal(b, &d); err != nil {
		return nil, err
	}
	prefix := NeoForgePrefix(mc)
	var out []Version
	for _, v := range d.Versions {
		if strings.HasPrefix(v, prefix) {
			out = append(out, Version{Version: v, Stable: !strings.Contains(v, "-")})
		}
	}
	sortVersionsDesc(out)
	for i := range out {
		if out[i].Stable {
			out[i].Recommended = true
			break
		}
	}
	if len(out) > 0 && !out[0].Recommended {
		// No stable build yet: recommend the newest beta.
		anyRec := false
		for _, o := range out {
			anyRec = anyRec || o.Recommended
		}
		if !anyRec {
			out[0].Recommended = true
		}
	}
	return out, nil
}

// sortVersionsDesc orders dotted versions numerically, newest first.
func sortVersionsDesc(vs []Version) {
	sort.SliceStable(vs, func(i, j int) bool { return compareVersions(vs[i].Version, vs[j].Version) > 0 })
}

func compareVersions(a, b string) int {
	pa, pb := splitNum(a), splitNum(b)
	for i := 0; i < len(pa) || i < len(pb); i++ {
		var x, y int
		if i < len(pa) {
			x = pa[i]
		}
		if i < len(pb) {
			y = pb[i]
		}
		if x != y {
			if x > y {
				return 1
			}
			return -1
		}
	}
	// "21.1.5" is newer than "21.1.5-beta"
	sa, sb := strings.Contains(a, "-"), strings.Contains(b, "-")
	switch {
	case sa && !sb:
		return -1
	case !sa && sb:
		return 1
	}
	return 0
}

func splitNum(s string) []int {
	if i := strings.Index(s, "-"); i >= 0 {
		s = s[:i]
	}
	var out []int
	for _, p := range strings.Split(s, ".") {
		n := 0
		for _, c := range p {
			if c < '0' || c > '9' {
				break
			}
			n = n*10 + int(c-'0')
		}
		out = append(out, n)
	}
	return out
}

// ---- Install ------------------------------------------------------------

func (m *Manager) markerPath(k Kind, mc, ver string) string {
	safe := strings.NewReplacer("/", "_", "\\", "_").Replace(fmt.Sprintf("%s_%s_%s", k, mc, ver))
	return filepath.Join(m.Dirs.Cache, "loaders", safe+".id")
}

// Install makes the loader build available as a version in the shared data
// directory and returns the version id to launch. Vanilla mc must already be
// installed. java is used to run the Forge/NeoForge installer.
func (m *Manager) Install(ctx context.Context, k Kind, mc, ver, java string, rep task.Reporter) (string, error) {
	if rep == nil {
		rep = task.Nop
	}
	m.installMu.Lock()
	defer m.installMu.Unlock()
	if ver == "" {
		vs, err := m.List(ctx, k, mc)
		if err != nil {
			return "", err
		}
		if len(vs) == 0 {
			return "", fmt.Errorf("%s has no builds for Minecraft %s", k, mc)
		}
		ver = vs[0].Version
		for _, v := range vs {
			if v.Recommended {
				ver = v.Version
				break
			}
		}
	}
	// Already installed?
	if b, err := os.ReadFile(m.markerPath(k, mc, ver)); err == nil {
		id := strings.TrimSpace(string(b))
		if _, err := os.Stat(filepath.Join(m.Dirs.Versions, id, id+".json")); err == nil {
			return id, nil
		}
	}
	rep.Stage(fmt.Sprintf("Installing %s %s for Minecraft %s", k, ver, mc))
	var id string
	var err error
	switch k {
	case Fabric:
		id, err = m.installFabric(ctx, mc, ver, rep)
	case Forge:
		u := fmt.Sprintf("%s/net/minecraftforge/forge/%s-%s/forge-%s-%s-installer.jar", strings.TrimRight(m.EP.ForgeMaven, "/"), mc, ver, mc, ver)
		id, err = m.runInstaller(ctx, u, "forge-"+mc+"-"+ver+"-installer.jar", ver, java, rep)
	case NeoForge:
		u := fmt.Sprintf("%s/releases/net/neoforged/neoforge/%s/neoforge-%s-installer.jar", strings.TrimRight(m.EP.NeoForgeMaven, "/"), ver, ver)
		id, err = m.runInstaller(ctx, u, "neoforge-"+ver+"-installer.jar", ver, java, rep)
	default:
		err = fmt.Errorf("unknown loader %q", k)
	}
	if err != nil {
		return "", err
	}
	_ = os.MkdirAll(filepath.Dir(m.markerPath(k, mc, ver)), 0o755)
	_ = os.WriteFile(m.markerPath(k, mc, ver), []byte(id), 0o644)
	return id, nil
}

func (m *Manager) versionDirs() map[string]bool {
	out := map[string]bool{}
	ents, _ := os.ReadDir(m.Dirs.Versions)
	for _, e := range ents {
		if e.IsDir() {
			out[e.Name()] = true
		}
	}
	return out
}

func (m *Manager) runInstaller(ctx context.Context, jarURL, name, ver, java string, rep task.Reporter) (string, error) {
	if java == "" {
		return "", errors.New("a Java runtime is required to run the installer")
	}
	jar := filepath.Join(m.Dirs.Cache, "installers", name)
	if err := m.HTTP.File(ctx, dl.Item{URL: jarURL, Path: jar}, nil); err != nil {
		return "", fmt.Errorf("downloading installer: %w", err)
	}
	if ok, err := m.installLegacyProfile(jar, rep); err != nil {
		return "", err
	} else if ok != "" {
		return ok, nil
	}
	// Installers insist on a launcher profile file existing.
	lp := filepath.Join(m.Dirs.Data, "launcher_profiles.json")
	if _, err := os.Stat(lp); err != nil {
		_ = os.WriteFile(lp, []byte(`{"profiles":{},"settings":{},"version":3}`), 0o644)
	}
	before := m.versionDirs()

	rep.Logf("Running %s (this can take a few minutes)...", name)
	cmd := exec.CommandContext(ctx, java, "-jar", jar, "--installClient", m.Dirs.Data)
	cmd.Dir = m.Dirs.Data
	cmd.WaitDelay = 5 * time.Second
	proc.HideWindow(cmd)
	pr, pw := io.Pipe()
	cmd.Stdout, cmd.Stderr = pw, pw
	var tail []string
	done := make(chan struct{})
	go func() {
		defer close(done)
		sc := bufio.NewScanner(pr)
		sc.Buffer(make([]byte, 64<<10), 1<<20)
		for sc.Scan() {
			l := sc.Text()
			rep.Logf("[installer] %s", l)
			if tail = append(tail, l); len(tail) > 15 {
				tail = tail[1:]
			}
		}
	}()
	err := cmd.Run()
	pw.Close()
	<-done
	if err != nil {
		return "", fmt.Errorf("%s failed: %v\n%s", name, err, strings.Join(tail, "\n"))
	}

	after := m.versionDirs()
	var fresh []string
	for d := range after {
		if !before[d] {
			fresh = append(fresh, d)
		}
	}
	sort.Strings(fresh)
	pick := func(cands []string) string {
		for _, d := range cands {
			b, err := os.ReadFile(filepath.Join(m.Dirs.Versions, d, d+".json"))
			if err != nil {
				continue
			}
			var v struct {
				InheritsFrom string `json:"inheritsFrom"`
			}
			if json.Unmarshal(b, &v) == nil && v.InheritsFrom != "" {
				return d
			}
		}
		if len(cands) > 0 {
			return cands[0]
		}
		return ""
	}
	if id := pick(fresh); id != "" {
		return id, nil
	}
	// Re-install over an existing version: match by loader build number.
	var cands []string
	for d := range after {
		if strings.Contains(d, ver) {
			cands = append(cands, d)
		}
	}
	sort.Strings(cands)
	if id := pick(cands); id != "" {
		return id, nil
	}
	return "", errors.New("installer finished but no new version appeared")
}

// installLegacyProfile handles Forge installers from before 2017 (such as
// 1.8.9). They have no command-line mode; their install_profile.json holds
// the finished version JSON ("versionInfo") plus a universal jar to copy into
// the libraries folder, which is all the installer ever did. It returns the
// version id, or "" when the installer is not of that kind.
func (m *Manager) installLegacyProfile(installer string, rep task.Reporter) (string, error) {
	zr, err := zip.OpenReader(installer)
	if err != nil {
		return "", err
	}
	defer zr.Close()
	read := func(name string) ([]byte, error) {
		for _, f := range zr.File {
			if f.Name == name {
				rc, err := f.Open()
				if err != nil {
					return nil, err
				}
				defer rc.Close()
				return io.ReadAll(rc)
			}
		}
		return nil, os.ErrNotExist
	}
	pb, err := read("install_profile.json")
	if err != nil {
		return "", nil
	}
	var prof struct {
		Install struct {
			Path     string `json:"path"`
			FilePath string `json:"filePath"`
		} `json:"install"`
		VersionInfo json.RawMessage `json:"versionInfo"`
	}
	if json.Unmarshal(pb, &prof) != nil || len(prof.VersionInfo) == 0 || prof.Install.Path == "" {
		return "", nil
	}
	var vi struct {
		ID string `json:"id"`
	}
	if json.Unmarshal(prof.VersionInfo, &vi) != nil || vi.ID == "" {
		return "", errors.New("legacy Forge installer has no version id")
	}
	rep.Logf("Legacy Forge installer: installing %s directly", vi.ID)
	jarBytes, err := read(prof.Install.FilePath)
	if err != nil {
		return "", fmt.Errorf("legacy Forge installer is missing %s", prof.Install.FilePath)
	}
	lib := filepath.Join(m.Dirs.Libraries, filepath.FromSlash(mc.MavenPath(prof.Install.Path)))
	if err := os.MkdirAll(filepath.Dir(lib), 0o755); err != nil {
		return "", err
	}
	if err := os.WriteFile(lib, jarBytes, 0o644); err != nil {
		return "", err
	}
	dir := filepath.Join(m.Dirs.Versions, vi.ID)
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return "", err
	}
	if err := os.WriteFile(filepath.Join(dir, vi.ID+".json"), prof.VersionInfo, 0o644); err != nil {
		return "", err
	}
	return vi.ID, nil
}
