package mc

import (
	"archive/zip"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"strings"
	"time"

	"pioneers-mc/internal/dl"
)

// Supported are the Minecraft versions this launcher targets (and tests).
// Any other version in Mojang's manifest can still be chosen with
// "show all versions", but is not guaranteed to work.
var Supported = []string{"26.3", "1.21.11", "1.21.1", "1.12.2", "1.8.9", "b1.7.3"}

func IsSupported(id string) bool {
	for _, s := range Supported {
		if s == id {
			return true
		}
	}
	return false
}

type ManifestEntry struct {
	ID          string `json:"id"`
	Type        string `json:"type"`
	URL         string `json:"url"`
	SHA1        string `json:"sha1"`
	ReleaseTime string `json:"releaseTime"`
}

type Manifest struct {
	Latest   map[string]string `json:"latest"`
	Versions []ManifestEntry   `json:"versions"`
}

func (m *Manifest) Find(id string) (ManifestEntry, bool) {
	for _, e := range m.Versions {
		if e.ID == id {
			return e, true
		}
	}
	return ManifestEntry{}, false
}

// LoadManifest fetches Mojang's version manifest, caching it on disk. If the
// network is down a stale cache is used so existing instances still launch.
func LoadManifest(ctx context.Context, c *dl.Client, url, cacheFile string) (*Manifest, error) {
	var m Manifest
	if st, err := os.Stat(cacheFile); err == nil && time.Since(st.ModTime()) < 10*time.Minute {
		if b, err := os.ReadFile(cacheFile); err == nil && json.Unmarshal(b, &m) == nil && len(m.Versions) > 0 {
			return &m, nil
		}
	}
	b, err := c.GetBytes(ctx, url)
	if err == nil {
		m = Manifest{}
		if err = json.Unmarshal(b, &m); err == nil && len(m.Versions) > 0 {
			_ = os.MkdirAll(filepath.Dir(cacheFile), 0o755)
			_ = os.WriteFile(cacheFile, b, 0o644)
			return &m, nil
		}
	}
	if b, rerr := os.ReadFile(cacheFile); rerr == nil && json.Unmarshal(b, &m) == nil && len(m.Versions) > 0 {
		return &m, nil
	}
	if err == nil {
		err = fmt.Errorf("empty version manifest")
	}
	return nil, fmt.Errorf("cannot load Minecraft version list: %w", err)
}

// AssetIndex is assets/indexes/<id>.json.
type AssetIndex struct {
	Objects map[string]struct {
		Hash string `json:"hash"`
		Size int64  `json:"size"`
	} `json:"objects"`
	Virtual        bool `json:"virtual"`
	MapToResources bool `json:"map_to_resources"`
}

func (a *AssetIndex) Items(assetsDir, base string) []dl.Item {
	items := make([]dl.Item, 0, len(a.Objects))
	for _, o := range a.Objects {
		items = append(items, dl.Item{
			URL:  base + o.Hash[:2] + "/" + o.Hash,
			Path: filepath.Join(assetsDir, "objects", o.Hash[:2], o.Hash),
			SHA1: o.Hash,
			Size: o.Size,
		})
	}
	return items
}

// MaterializeAssets copies hashed objects to their human-readable names, which
// pre-1.7 versions (virtual) and pre-1.6 versions (map_to_resources) expect.
func (a *AssetIndex) MaterializeAssets(assetsDir, destDir string) error {
	for name, o := range a.Objects {
		dst := filepath.Join(destDir, filepath.FromSlash(name))
		if !within(destDir, dst) {
			continue
		}
		if st, err := os.Stat(dst); err == nil && st.Size() == o.Size {
			continue
		}
		if err := copyFile(filepath.Join(assetsDir, "objects", o.Hash[:2], o.Hash), dst); err != nil {
			return err
		}
	}
	return nil
}

func copyFile(src, dst string) error {
	in, err := os.Open(src)
	if err != nil {
		return err
	}
	defer in.Close()
	if err := os.MkdirAll(filepath.Dir(dst), 0o755); err != nil {
		return err
	}
	out, err := os.Create(dst)
	if err != nil {
		return err
	}
	if _, err := io.Copy(out, in); err != nil {
		out.Close()
		return err
	}
	return out.Close()
}

func within(root, p string) bool {
	rel, err := filepath.Rel(root, p)
	return err == nil && rel != ".." && !strings.HasPrefix(rel, ".."+string(filepath.Separator)) && !filepath.IsAbs(rel)
}

// ExtractNatives unpacks native jars into dir, skipping excluded prefixes
// (normally META-INF/). The directory is recreated so stale libraries from a
// previous version never linger.
func ExtractNatives(jars []NativeJar, dir string) error {
	if err := os.RemoveAll(dir); err != nil {
		return err
	}
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return err
	}
	for _, nj := range jars {
		zr, err := zip.OpenReader(nj.Path)
		if err != nil {
			return fmt.Errorf("natives %s: %w", filepath.Base(nj.Path), err)
		}
		err = func() error {
			defer zr.Close()
		files:
			for _, f := range zr.File {
				if f.FileInfo().IsDir() {
					continue
				}
				for _, ex := range nj.Exclude {
					if strings.HasPrefix(f.Name, ex) {
						continue files
					}
				}
				dst := filepath.Join(dir, filepath.FromSlash(f.Name))
				if !within(dir, dst) {
					continue
				}
				rc, err := f.Open()
				if err != nil {
					return err
				}
				if err := os.MkdirAll(filepath.Dir(dst), 0o755); err != nil {
					rc.Close()
					return err
				}
				out, err := os.OpenFile(dst, os.O_CREATE|os.O_WRONLY|os.O_TRUNC, 0o755)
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
		}()
		if err != nil {
			return err
		}
	}
	return nil
}
