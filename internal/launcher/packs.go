package launcher

import (
	"context"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"strings"

	"pioneers-mc/internal/instance"
	"pioneers-mc/internal/loader"
	"pioneers-mc/internal/pack"
	"pioneers-mc/internal/task"
)

// Packs returns a client for the mod sites using the current settings.
func (l *Launcher) Packs() *pack.Client {
	key := l.Config().CurseForgeKey
	if v := os.Getenv("PIONEERS_CURSEFORGE_KEY"); v != "" {
		key = v
	}
	return &pack.Client{H: l.HTTP, ModrinthAPI: l.EP.ModrinthAPI, CurseAPI: l.EP.CurseForgeAPI, CurseKey: key}
}

// matchLoaderVersion finds the build a pack asks for among the available ones.
func matchLoaderVersion(vs []loader.Version, want string) string {
	for _, v := range vs {
		if v.Version == want || strings.HasPrefix(v.Version, want+"-") || strings.HasSuffix(v.Version, "-"+want) {
			return v.Version
		}
	}
	return ""
}

// ImportPack creates an instance from a .mrpack or CurseForge .zip and starts
// installing it. name may be empty (the pack's own name is used).
func (l *Launcher) ImportPack(ctx context.Context, file, name string) (*instance.Instance, *task.Task, error) {
	p, err := pack.Open(file)
	if err != nil {
		return nil, nil, err
	}
	in := &instance.Instance{Name: name, MCVersion: p.MC, Loader: p.Loader}
	if in.Name == "" {
		in.Name = p.Name
	}
	if in.Name == "" {
		in.Name = "Imported pack"
	}
	off := false // a modpack brings its own mods
	in.Client = &off
	if p.Loader != "" {
		vs, err := l.Loaders.List(ctx, loader.Kind(p.Loader), p.MC)
		if err != nil || len(vs) == 0 {
			p.Close()
			return nil, nil, fmt.Errorf("%s is not available for Minecraft %s", p.Loader, p.MC)
		}
		in.LoaderVersion = matchLoaderVersion(vs, p.LoaderVersion)
		if in.LoaderVersion == "" {
			if p.Loader != "fabric" { // newer Fabric loaders are compatible; Forge builds are not interchangeable
				p.Close()
				return nil, nil, fmt.Errorf("%s %s is not available for Minecraft %s", p.Loader, p.LoaderVersion, p.MC)
			}
			in.LoaderVersion = vs[0].Version
			for _, v := range vs {
				if v.Recommended {
					in.LoaderVersion = v.Version
					break
				}
			}
		}
	}
	if err := l.NewInstance(ctx, in); err != nil {
		p.Close()
		return nil, nil, err
	}
	game := l.Store.GameDir(in.ID)
	pc := l.Packs()
	t, _, err := l.startWith(in.ID, false, func(ctx context.Context, rep task.Reporter) error {
		defer p.Close()
		rep.Stage("Installing modpack " + in.Name)
		return p.Install(ctx, pc, game, rep)
	})
	if err != nil {
		p.Close()
		return nil, nil, err
	}
	return in, t, nil
}

// SearchMods searches one site for mods that fit the instance.
func (l *Launcher) SearchMods(ctx context.Context, source, q, instanceID string) ([]pack.Hit, error) {
	var mcv, ld string
	if instanceID != "" {
		in, err := l.Store.Get(instanceID)
		if err != nil {
			return nil, err
		}
		mcv, ld = in.MCVersion, in.Loader
	}
	switch source {
	case "curseforge":
		return l.Packs().SearchCurse(ctx, q, mcv, ld)
	case "", "modrinth":
		return l.Packs().SearchModrinth(ctx, q, mcv, ld)
	}
	return nil, fmt.Errorf("unknown source %q", source)
}

// AddMod installs a mod (and its required dependencies) into an instance.
func (l *Launcher) AddMod(ctx context.Context, instanceID, source, project string, rep task.Reporter) ([]string, error) {
	in, err := l.Store.Get(instanceID)
	if err != nil {
		return nil, err
	}
	mods := filepath.Join(l.Store.GameDir(in.ID), "mods")
	switch source {
	case "curseforge":
		return l.Packs().InstallCurse(ctx, project, in.MCVersion, in.Loader, mods, rep)
	case "", "modrinth":
		return l.Packs().InstallModrinth(ctx, project, in.MCVersion, in.Loader, mods, rep)
	}
	return nil, fmt.Errorf("unknown source %q", source)
}

// ModFile is one jar in an instance's mods folder.
type ModFile struct {
	Name     string `json:"name"`
	Size     int64  `json:"size"`
	Disabled bool   `json:"disabled"`
}

// ListMods lists the instance's mod jars (disabled ones end in .disabled).
func (l *Launcher) ListMods(instanceID string) ([]ModFile, error) {
	if _, err := l.Store.Get(instanceID); err != nil {
		return nil, err
	}
	ents, _ := os.ReadDir(filepath.Join(l.Store.GameDir(instanceID), "mods"))
	out := []ModFile{}
	for _, e := range ents {
		n := e.Name()
		if e.IsDir() || !(strings.HasSuffix(n, ".jar") || strings.HasSuffix(n, ".jar.disabled")) {
			continue
		}
		st, err := e.Info()
		if err != nil {
			continue
		}
		out = append(out, ModFile{Name: n, Size: st.Size(), Disabled: strings.HasSuffix(n, ".disabled")})
	}
	sort.Slice(out, func(i, j int) bool { return strings.ToLower(out[i].Name) < strings.ToLower(out[j].Name) })
	return out, nil
}

func (l *Launcher) modPath(instanceID, name string) (string, error) {
	if _, err := l.Store.Get(instanceID); err != nil {
		return "", err
	}
	if name != filepath.Base(name) || name == "" || strings.HasPrefix(name, ".") {
		return "", errors.New("invalid mod file name")
	}
	return filepath.Join(l.Store.GameDir(instanceID), "mods", name), nil
}

// RemoveMod deletes a mod jar.
func (l *Launcher) RemoveMod(instanceID, name string) error {
	p, err := l.modPath(instanceID, name)
	if err != nil {
		return err
	}
	return os.Remove(p)
}

// SetModEnabled renames a jar to or from <name>.disabled.
func (l *Launcher) SetModEnabled(instanceID, name string, enabled bool) error {
	p, err := l.modPath(instanceID, name)
	if err != nil {
		return err
	}
	if enabled {
		return os.Rename(p, strings.TrimSuffix(p, ".disabled"))
	}
	if strings.HasSuffix(p, ".disabled") {
		return nil
	}
	return os.Rename(p, p+".disabled")
}
