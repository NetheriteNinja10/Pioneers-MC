package pack

import (
	"context"
	"errors"
	"fmt"
	"net/url"
	"os"
	"path/filepath"
	"strings"

	"pioneers-mc/internal/dl"
)

// Hit is one search result from either site.
type Hit struct {
	Source      string `json:"source"` // "modrinth" or "curseforge"
	ID          string `json:"id"`
	Title       string `json:"title"`
	Description string `json:"description"`
	Author      string `json:"author"`
	Icon        string `json:"icon"`
	Downloads   int    `json:"downloads"`
}

func (c *Client) mrURL(p string) string { return strings.TrimRight(c.ModrinthAPI, "/") + p }

// SearchModrinth finds mods for a Minecraft version and loader.
func (c *Client) SearchModrinth(ctx context.Context, q, mc, loader string) ([]Hit, error) {
	facets := `[["project_type:mod"]`
	if mc != "" {
		facets += fmt.Sprintf(`,["versions:%s"]`, mc)
	}
	if loader != "" {
		facets += fmt.Sprintf(`,["categories:%s"]`, loader)
	}
	facets += "]"
	var res struct {
		Hits []struct {
			ID, Slug  string
			ProjectID string `json:"project_id"`
			Title     string `json:"title"`
			Desc      string `json:"description"`
			Author    string `json:"author"`
			Icon      string `json:"icon_url"`
			Downloads int    `json:"downloads"`
		} `json:"hits"`
	}
	u := c.mrURL("/v2/search?limit=20&query=" + url.QueryEscape(q) + "&facets=" + url.QueryEscape(facets))
	if err := c.H.GetJSON(ctx, u, &res); err != nil {
		return nil, err
	}
	var out []Hit
	for _, h := range res.Hits {
		out = append(out, Hit{Source: "modrinth", ID: h.ProjectID, Title: h.Title, Description: h.Desc,
			Author: h.Author, Icon: h.Icon, Downloads: h.Downloads})
	}
	return out, nil
}

type mrVersion struct {
	ID          string `json:"id"`
	ProjectID   string `json:"project_id"`
	VersionType string `json:"version_type"`
	Files       []struct {
		URL      string            `json:"url"`
		Filename string            `json:"filename"`
		Primary  bool              `json:"primary"`
		Size     int64             `json:"size"`
		Hashes   map[string]string `json:"hashes"`
	} `json:"files"`
	Dependencies []struct {
		VersionID string `json:"version_id"`
		ProjectID string `json:"project_id"`
		Type      string `json:"dependency_type"`
	} `json:"dependencies"`
}

func (c *Client) mrVersionFor(ctx context.Context, project, mc, loader string) (*mrVersion, error) {
	q := "/v2/project/" + url.PathEscape(project) + "/version?loaders=" + url.QueryEscape(`["`+loader+`"]`)
	if mc != "" {
		q += "&game_versions=" + url.QueryEscape(`["`+mc+`"]`)
	}
	var vs []mrVersion
	if err := c.H.GetJSON(ctx, c.mrURL(q), &vs); err != nil {
		return nil, err
	}
	if len(vs) == 0 {
		return nil, fmt.Errorf("no %s version of %s for Minecraft %s", loader, project, mc)
	}
	for i := range vs {
		if vs[i].VersionType == "release" {
			return &vs[i], nil
		}
	}
	return &vs[0], nil
}

// InstallModrinth installs a project and its required dependencies into
// modsDir and returns the file names it wrote.
func (c *Client) InstallModrinth(ctx context.Context, project, mc, loader, modsDir string, rep Reporter) ([]string, error) {
	if loader == "" {
		return nil, errors.New("this instance has no mod loader (create it with Fabric, Forge or NeoForge)")
	}
	if err := os.MkdirAll(modsDir, 0o755); err != nil {
		return nil, err
	}
	seen := map[string]bool{}
	var out []string
	var rec func(project, versionID string, depth int) error
	rec = func(project, versionID string, depth int) error {
		var v *mrVersion
		var err error
		if versionID != "" {
			v = new(mrVersion)
			err = c.H.GetJSON(ctx, c.mrURL("/v2/version/"+url.PathEscape(versionID)), v)
			project = v.ProjectID
		} else {
			if seen[project] {
				return nil
			}
			v, err = c.mrVersionFor(ctx, project, mc, loader)
		}
		if err != nil {
			return err
		}
		if seen[v.ProjectID] {
			return nil
		}
		seen[v.ProjectID], seen[project] = true, true
		var f = -1
		for i, x := range v.Files {
			if x.Primary || f < 0 {
				f = i
			}
		}
		if f < 0 {
			return fmt.Errorf("%s has no files", project)
		}
		file := v.Files[f]
		name := filepath.Base(file.Filename)
		if _, err := SafeRel(name); err != nil {
			return fmt.Errorf("unsafe file name %q", file.Filename)
		}
		rep.Logf("Installing %s", name)
		if err := c.H.Fetch(ctx, []dl.Item{{URL: file.URL, Path: filepath.Join(modsDir, name), SHA1: file.Hashes["sha1"], Size: file.Size}}, nil); err != nil {
			return err
		}
		out = append(out, name)
		if depth >= 4 {
			return nil
		}
		for _, d := range v.Dependencies {
			if d.Type != "required" {
				continue
			}
			switch {
			case d.VersionID != "":
				if err := rec("", d.VersionID, depth+1); err != nil {
					return err
				}
			case d.ProjectID != "":
				if err := rec(d.ProjectID, "", depth+1); err != nil {
					return err
				}
			}
		}
		return nil
	}
	if err := rec(project, "", 0); err != nil {
		return out, err
	}
	return out, nil
}
