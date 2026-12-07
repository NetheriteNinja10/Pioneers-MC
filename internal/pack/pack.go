// Package pack imports Modrinth (.mrpack) and CurseForge modpacks and installs
// single mods from either site. Every file path inside a pack is untrusted:
// it is checked to stay inside the instance folder before anything is written.
package pack

import (
	"archive/zip"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/url"
	"os"
	"path"
	"path/filepath"
	"strings"

	"pioneers-mc/internal/dl"
)

// Reporter is the subset of task.Reporter used here.
type Reporter interface {
	Stage(string)
	Frac(float64)
	Logf(format string, args ...any)
}

// Client talks to the two mod sites and downloads files.
type Client struct {
	H            *dl.Client
	ModrinthAPI  string
	CurseAPI     string
	CurseKey     string   // CurseForge needs an API key; empty disables it
	AllowedHosts []string // hosts a Modrinth pack may download from
}

// DefaultAllowedHosts are the hosts the Modrinth pack format permits.
var DefaultAllowedHosts = []string{"cdn.modrinth.com", "github.com", "raw.githubusercontent.com", "gitlab.com"}

// File is one downloadable file of a Modrinth pack.
type File struct {
	Path string // relative to the instance's game folder
	URLs []string
	SHA1 string
	Size int64
}

// CFRef is a CurseForge file reference, resolved through the API.
type CFRef struct{ Project, File int }

// Pack is an opened modpack archive.
type Pack struct {
	Name          string
	MC            string
	Loader        string // fabric, forge or neoforge
	LoaderVersion string
	Files         []File
	CF            []CFRef
	zr            *zip.ReadCloser
	overrides     []string
}

func (p *Pack) Close() {
	if p.zr != nil {
		p.zr.Close()
	}
}

const maxMeta = 32 << 20

func readEntry(f *zip.File) ([]byte, error) {
	rc, err := f.Open()
	if err != nil {
		return nil, err
	}
	defer rc.Close()
	b, err := io.ReadAll(io.LimitReader(rc, maxMeta+1))
	if err != nil {
		return nil, err
	}
	if len(b) > maxMeta {
		return nil, errors.New("pack metadata is too large")
	}
	return b, nil
}

// Open reads a pack and works out which kind it is.
func Open(file string) (*Pack, error) {
	zr, err := zip.OpenReader(file)
	if err != nil {
		return nil, fmt.Errorf("not a modpack archive: %w", err)
	}
	for _, f := range zr.File {
		var p *Pack
		switch f.Name {
		case "modrinth.index.json":
			p, err = parseModrinth(zr, f)
		case "manifest.json":
			p, err = parseCurse(zr, f)
		default:
			continue
		}
		if err != nil {
			zr.Close()
			return nil, err
		}
		return p, nil
	}
	zr.Close()
	return nil, errors.New("not a Modrinth (.mrpack) or CurseForge modpack: no index or manifest found")
}

func parseModrinth(zr *zip.ReadCloser, f *zip.File) (*Pack, error) {
	b, err := readEntry(f)
	if err != nil {
		return nil, err
	}
	var idx struct {
		Name  string `json:"name"`
		Files []struct {
			Path      string            `json:"path"`
			Hashes    map[string]string `json:"hashes"`
			Downloads []string          `json:"downloads"`
			FileSize  int64             `json:"fileSize"`
			Env       struct {
				Client string `json:"client"`
			} `json:"env"`
		} `json:"files"`
		Dependencies map[string]string `json:"dependencies"`
	}
	if err := json.Unmarshal(b, &idx); err != nil {
		return nil, fmt.Errorf("bad modrinth.index.json: %w", err)
	}
	p := &Pack{Name: idx.Name, MC: idx.Dependencies["minecraft"], zr: zr,
		overrides: []string{"overrides/", "client-overrides/"}}
	if p.MC == "" {
		return nil, errors.New("pack does not say which Minecraft version it needs")
	}
	for k, v := range idx.Dependencies {
		switch k {
		case "fabric-loader":
			p.Loader, p.LoaderVersion = "fabric", v
		case "forge":
			p.Loader, p.LoaderVersion = "forge", v
		case "neoforge":
			p.Loader, p.LoaderVersion = "neoforge", v
		case "quilt-loader":
			return nil, errors.New("this pack needs Quilt, which Pioneers MC does not support yet")
		}
	}
	for _, f := range idx.Files {
		if f.Env.Client == "unsupported" {
			continue
		}
		rel, err := SafeRel(f.Path)
		if err != nil {
			return nil, fmt.Errorf("pack file %q: %w", f.Path, err)
		}
		p.Files = append(p.Files, File{Path: rel, URLs: f.Downloads, SHA1: f.Hashes["sha1"], Size: f.FileSize})
	}
	return p, nil
}

func parseCurse(zr *zip.ReadCloser, f *zip.File) (*Pack, error) {
	b, err := readEntry(f)
	if err != nil {
		return nil, err
	}
	var m struct {
		Name      string `json:"name"`
		Overrides string `json:"overrides"`
		Minecraft struct {
			Version    string `json:"version"`
			ModLoaders []struct {
				ID      string `json:"id"`
				Primary bool   `json:"primary"`
			} `json:"modLoaders"`
		} `json:"minecraft"`
		Files []struct {
			ProjectID int `json:"projectID"`
			FileID    int `json:"fileID"`
		} `json:"files"`
	}
	if err := json.Unmarshal(b, &m); err != nil || m.Minecraft.Version == "" {
		return nil, errors.New("not a CurseForge modpack manifest")
	}
	p := &Pack{Name: m.Name, MC: m.Minecraft.Version, zr: zr}
	ov := m.Overrides
	if ov == "" {
		ov = "overrides"
	}
	p.overrides = []string{strings.Trim(ov, "/") + "/"}
	for _, ml := range m.Minecraft.ModLoaders {
		if !ml.Primary && len(m.Minecraft.ModLoaders) > 1 {
			continue
		}
		name, ver, ok := strings.Cut(ml.ID, "-")
		if !ok {
			continue
		}
		switch name {
		case "fabric", "forge", "neoforge":
			p.Loader, p.LoaderVersion = name, ver
		case "quilt":
			return nil, errors.New("this pack needs Quilt, which Pioneers MC does not support yet")
		}
	}
	for _, f := range m.Files {
		p.CF = append(p.CF, CFRef{f.ProjectID, f.FileID})
	}
	return p, nil
}

// SafeRel validates a path from a pack: relative, no "..", no drive letters.
func SafeRel(p string) (string, error) {
	p = strings.ReplaceAll(p, "\\", "/")
	if p == "" || strings.HasPrefix(p, "/") || strings.Contains(p, ":") {
		return "", errors.New("unsafe path")
	}
	for _, part := range strings.Split(p, "/") {
		if part == ".." {
			return "", errors.New("unsafe path")
		}
	}
	c := path.Clean(p)
	if c == "." || strings.HasPrefix(c, "../") {
		return "", errors.New("unsafe path")
	}
	return filepath.FromSlash(c), nil
}

func (c *Client) hostAllowed(raw string) bool {
	u, err := url.Parse(raw)
	if err != nil || (u.Scheme != "https" && u.Scheme != "http") {
		return false
	}
	hosts := c.AllowedHosts
	if hosts == nil {
		hosts = DefaultAllowedHosts
	}
	for _, h := range hosts {
		if strings.EqualFold(u.Hostname(), h) {
			return true
		}
	}
	return false
}

// Install downloads the pack's files and unpacks its overrides into gameDir.
func (p *Pack) Install(ctx context.Context, c *Client, gameDir string, rep Reporter) error {
	if err := os.MkdirAll(gameDir, 0o755); err != nil {
		return err
	}
	var items []dl.Item
	for _, f := range p.Files {
		var u string
		for _, cand := range f.URLs {
			if c.hostAllowed(cand) {
				u = cand
				break
			}
		}
		if u == "" {
			return fmt.Errorf("%s: no download from an allowed host", f.Path)
		}
		items = append(items, dl.Item{URL: u, Path: filepath.Join(gameDir, f.Path), SHA1: f.SHA1, Size: f.Size})
	}
	if len(p.CF) > 0 {
		cfItems, err := c.curseItems(ctx, p.CF, gameDir, rep)
		if err != nil {
			return err
		}
		items = append(items, cfItems...)
	}
	rep.Stage(fmt.Sprintf("Downloading %d modpack files", len(items)))
	err := c.H.Fetch(ctx, items, func(pr dl.Progress) {
		if pr.TotalBytes > 0 {
			rep.Frac(float64(pr.Bytes) / float64(pr.TotalBytes))
		}
	})
	if err != nil {
		return err
	}
	rep.Stage("Copying modpack settings")
	for _, prefix := range p.overrides {
		for _, f := range p.zr.File {
			if !strings.HasPrefix(f.Name, prefix) || strings.HasSuffix(f.Name, "/") {
				continue
			}
			rel, err := SafeRel(strings.TrimPrefix(f.Name, prefix))
			if err != nil {
				return fmt.Errorf("pack override %q: %w", f.Name, err)
			}
			if err := extract(f, filepath.Join(gameDir, rel)); err != nil {
				return err
			}
		}
	}
	return nil
}

func extract(f *zip.File, dst string) error {
	if err := os.MkdirAll(filepath.Dir(dst), 0o755); err != nil {
		return err
	}
	rc, err := f.Open()
	if err != nil {
		return err
	}
	defer rc.Close()
	out, err := os.Create(dst)
	if err != nil {
		return err
	}
	if _, err := io.Copy(out, io.LimitReader(rc, 2<<30)); err != nil {
		out.Close()
		return err
	}
	return out.Close()
}
