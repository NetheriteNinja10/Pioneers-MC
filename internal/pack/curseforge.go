package pack

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"sort"
	"strings"

	"pioneers-mc/internal/dl"
)

const cfGameMinecraft = 432

// ErrNoCurseKey is returned when CurseForge is used without an API key.
var ErrNoCurseKey = errors.New("CurseForge needs an API key: add one in Settings (free from console.curseforge.com)")

func cfLoaderType(loader string) int {
	switch loader {
	case "forge":
		return 1
	case "fabric":
		return 4
	case "neoforge":
		return 6
	}
	return 0
}

func (c *Client) cf(ctx context.Context, method, p string, body, out any) error {
	if c.CurseKey == "" {
		return ErrNoCurseKey
	}
	var rd io.Reader
	if body != nil {
		b, _ := json.Marshal(body)
		rd = bytes.NewReader(b)
	}
	req, err := http.NewRequestWithContext(ctx, method, strings.TrimRight(c.CurseAPI, "/")+p, rd)
	if err != nil {
		return err
	}
	req.Header.Set("x-api-key", c.CurseKey)
	req.Header.Set("Accept", "application/json")
	if body != nil {
		req.Header.Set("Content-Type", "application/json")
	}
	resp, err := c.H.HTTP.Do(req)
	if err != nil {
		return err
	}
	defer resp.Body.Close()
	if resp.StatusCode == 401 || resp.StatusCode == 403 {
		return errors.New("CurseForge rejected the API key")
	}
	if resp.StatusCode != 200 {
		return fmt.Errorf("CurseForge: HTTP %d", resp.StatusCode)
	}
	return json.NewDecoder(io.LimitReader(resp.Body, 64<<20)).Decode(out)
}

type cfFile struct {
	ID          int    `json:"id"`
	ModID       int    `json:"modId"`
	FileName    string `json:"fileName"`
	DownloadURL string `json:"downloadUrl"`
	FileLength  int64  `json:"fileLength"`
	FileDate    string `json:"fileDate"`
	ReleaseType int    `json:"releaseType"`
	Hashes      []struct {
		Value string `json:"value"`
		Algo  int    `json:"algo"`
	} `json:"hashes"`
	Dependencies []struct {
		ModID    int `json:"modId"`
		Relation int `json:"relationType"`
	} `json:"dependencies"`
}

func (f cfFile) sha1() string {
	for _, h := range f.Hashes {
		if h.Algo == 1 {
			return h.Value
		}
	}
	return ""
}

// SearchCurse finds mods on CurseForge.
func (c *Client) SearchCurse(ctx context.Context, q, mc, loader string) ([]Hit, error) {
	u := fmt.Sprintf("/v1/mods/search?gameId=%d&classId=6&pageSize=20&sortField=2&sortOrder=desc&searchFilter=%s",
		cfGameMinecraft, url.QueryEscape(q))
	if mc != "" {
		u += "&gameVersion=" + url.QueryEscape(mc)
	}
	if t := cfLoaderType(loader); t != 0 {
		u += fmt.Sprintf("&modLoaderType=%d", t)
	}
	var res struct {
		Data []struct {
			ID      int    `json:"id"`
			Name    string `json:"name"`
			Summary string `json:"summary"`
			Count   int    `json:"downloadCount"`
			Authors []struct {
				Name string `json:"name"`
			} `json:"authors"`
			Logo struct {
				Thumb string `json:"thumbnailUrl"`
			} `json:"logo"`
		} `json:"data"`
	}
	if err := c.cf(ctx, "GET", u, nil, &res); err != nil {
		return nil, err
	}
	var out []Hit
	for _, d := range res.Data {
		h := Hit{Source: "curseforge", ID: fmt.Sprint(d.ID), Title: d.Name, Description: d.Summary, Icon: d.Logo.Thumb, Downloads: d.Count}
		if len(d.Authors) > 0 {
			h.Author = d.Authors[0].Name
		}
		out = append(out, h)
	}
	return out, nil
}

func cfDest(gameDir, name string) string {
	if strings.HasSuffix(strings.ToLower(name), ".zip") {
		return filepath.Join(gameDir, "resourcepacks", name)
	}
	return filepath.Join(gameDir, "mods", name)
}

// curseItems resolves pack file references to download items. Files whose
// authors forbid third-party downloads are reported, not fetched.
func (c *Client) curseItems(ctx context.Context, refs []CFRef, gameDir string, rep Reporter) ([]dl.Item, error) {
	rep.Stage("Resolving CurseForge files")
	var items []dl.Item
	for start := 0; start < len(refs); start += 200 {
		end := min(start+200, len(refs))
		ids := make([]int, 0, end-start)
		for _, r := range refs[start:end] {
			ids = append(ids, r.File)
		}
		var res struct {
			Data []cfFile `json:"data"`
		}
		if err := c.cf(ctx, "POST", "/v1/mods/files", map[string]any{"fileIds": ids}, &res); err != nil {
			return nil, err
		}
		for _, f := range res.Data {
			name := filepath.Base(f.FileName)
			if _, err := SafeRel(name); err != nil {
				return nil, fmt.Errorf("unsafe file name %q", f.FileName)
			}
			if f.DownloadURL == "" {
				rep.Logf("SKIPPED %s: its author does not allow downloads outside curseforge.com. Download it from https://www.curseforge.com/minecraft/mc-mods/ (project %d) and put it in the mods folder.", name, f.ModID)
				continue
			}
			items = append(items, dl.Item{URL: f.DownloadURL, Path: cfDest(gameDir, name), SHA1: f.sha1(), Size: f.FileLength})
		}
		if len(res.Data) < len(ids) {
			rep.Logf("%d pack files are no longer on CurseForge", len(ids)-len(res.Data))
		}
	}
	return items, nil
}

// InstallCurse installs a CurseForge mod and its required dependencies.
func (c *Client) InstallCurse(ctx context.Context, project, mc, loader, modsDir string, rep Reporter) ([]string, error) {
	if loader == "" {
		return nil, errors.New("this instance has no mod loader (create it with Fabric, Forge or NeoForge)")
	}
	if err := os.MkdirAll(modsDir, 0o755); err != nil {
		return nil, err
	}
	seen := map[string]bool{}
	var out []string
	var rec func(id string, depth int) error
	rec = func(id string, depth int) error {
		if seen[id] {
			return nil
		}
		seen[id] = true
		u := fmt.Sprintf("/v1/mods/%s/files?pageSize=30&modLoaderType=%d", url.PathEscape(id), cfLoaderType(loader))
		if mc != "" {
			u += "&gameVersion=" + url.QueryEscape(mc)
		}
		var res struct {
			Data []cfFile `json:"data"`
		}
		if err := c.cf(ctx, "GET", u, nil, &res); err != nil {
			return err
		}
		if len(res.Data) == 0 {
			return fmt.Errorf("no %s file of CurseForge project %s for Minecraft %s", loader, id, mc)
		}
		sort.Slice(res.Data, func(i, j int) bool { return res.Data[i].FileDate > res.Data[j].FileDate })
		f := res.Data[0]
		for _, x := range res.Data {
			if x.ReleaseType == 1 {
				f = x
				break
			}
		}
		name := filepath.Base(f.FileName)
		if _, err := SafeRel(name); err != nil {
			return fmt.Errorf("unsafe file name %q", f.FileName)
		}
		if f.DownloadURL == "" {
			return fmt.Errorf("%s: its author does not allow downloads outside curseforge.com", name)
		}
		rep.Logf("Installing %s", name)
		if err := c.H.Fetch(ctx, []dl.Item{{URL: f.DownloadURL, Path: filepath.Join(modsDir, name), SHA1: f.sha1(), Size: f.FileLength}}, nil); err != nil {
			return err
		}
		out = append(out, name)
		if depth >= 4 {
			return nil
		}
		for _, d := range f.Dependencies {
			if d.Relation == 3 { // required dependency
				if err := rec(fmt.Sprint(d.ModID), depth+1); err != nil {
					return err
				}
			}
		}
		return nil
	}
	return out, rec(project, 0)
}
