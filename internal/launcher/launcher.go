// Package launcher ties everything together: it prepares an instance
// (version, Java, loader, libraries, assets, natives) and runs the game.
package launcher

import (
	"context"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"strings"
	"sync"

	"pioneers-mc/internal/client"
	"pioneers-mc/internal/core"
	"pioneers-mc/internal/dl"
	"pioneers-mc/internal/instance"
	"pioneers-mc/internal/javart"
	"pioneers-mc/internal/loader"
	"pioneers-mc/internal/mc"
	"pioneers-mc/internal/task"
)

type Launcher struct {
	Dirs    core.Dirs
	EP      core.Endpoints
	HTTP    *dl.Client
	Store   *instance.Store
	Java    *javart.Manager
	Loaders *loader.Manager
	Tasks   *task.Manager
	Env     mc.Env

	mu  sync.Mutex
	cfg core.Config
}

func New(dirs core.Dirs, ep core.Endpoints) (*Launcher, error) {
	if err := dirs.Ensure(); err != nil {
		return nil, err
	}
	h := dl.New()
	return &Launcher{
		Dirs:    dirs,
		EP:      ep,
		HTTP:    h,
		Store:   instance.NewStore(dirs),
		Java:    &javart.Manager{Dirs: dirs, EP: ep, HTTP: h},
		Loaders: &loader.Manager{Dirs: dirs, EP: ep, HTTP: h},
		Tasks:   task.NewManager(),
		Env:     mc.HostEnv(),
		cfg:     core.LoadConfig(dirs),
	}, nil
}

func (l *Launcher) Config() core.Config { l.mu.Lock(); defer l.mu.Unlock(); return l.cfg }

func (l *Launcher) SetConfig(c core.Config) error {
	if !mc.ValidUsername(c.Username) {
		return errors.New("username must be 1-16 letters, digits or underscores")
	}
	if c.DefaultMemoryMB < 256 {
		return errors.New("default memory must be at least 256 MB")
	}
	l.mu.Lock()
	l.cfg = c
	l.mu.Unlock()
	return core.SaveConfig(l.Dirs, c)
}

func (l *Launcher) Manifest(ctx context.Context) (*mc.Manifest, error) {
	return mc.LoadManifest(ctx, l.HTTP, l.EP.VersionManifest, filepath.Join(l.Dirs.Cache, "version_manifest_v2.json"))
}

type VersionInfo struct {
	ID          string `json:"id"`
	Type        string `json:"type"`
	Supported   bool   `json:"supported"`
	ReleaseTime string `json:"releaseTime,omitempty"`
}

// Versions lists selectable Minecraft versions: the supported set, or every
// version Mojang publishes when all is true.
func (l *Launcher) Versions(ctx context.Context, all bool) ([]VersionInfo, error) {
	m, err := l.Manifest(ctx)
	if err != nil {
		return nil, err
	}
	var out []VersionInfo
	if all {
		for _, e := range m.Versions {
			out = append(out, VersionInfo{e.ID, e.Type, mc.IsSupported(e.ID), e.ReleaseTime})
		}
		return out, nil
	}
	for _, id := range mc.Supported {
		if e, ok := m.Find(id); ok {
			out = append(out, VersionInfo{e.ID, e.Type, true, e.ReleaseTime})
		}
	}
	return out, nil
}

type LoaderResult struct {
	Versions []loader.Version `json:"versions"`
	Error    string           `json:"error,omitempty"`
}

// LoaderOptions asks every loader what it offers for a Minecraft version.
func (l *Launcher) LoaderOptions(ctx context.Context, mcVersion string) map[string]LoaderResult {
	res := map[string]LoaderResult{}
	var mu sync.Mutex
	var wg sync.WaitGroup
	for _, k := range loader.Kinds {
		wg.Add(1)
		go func(k loader.Kind) {
			defer wg.Done()
			vs, err := l.Loaders.List(ctx, k, mcVersion)
			r := LoaderResult{Versions: vs}
			if vs == nil {
				r.Versions = []loader.Version{}
			}
			if err != nil {
				r.Error = err.Error()
			}
			mu.Lock()
			res[string(k)] = r
			mu.Unlock()
		}(k)
	}
	wg.Wait()
	return res
}

// NewInstance validates a request and creates the instance. Nothing is
// downloaded yet; call Start to install it.
func (l *Launcher) NewInstance(ctx context.Context, in *instance.Instance) error {
	cfg := l.Config()
	if in.MemoryMB == 0 {
		in.MemoryMB = cfg.DefaultMemoryMB
	}
	if in.Client == nil { // on unless the caller says otherwise
		on := true
		in.Client = &on
	}
	if err := in.Validate(); err != nil {
		return err
	}
	if m, err := l.Manifest(ctx); err == nil {
		if _, ok := m.Find(in.MCVersion); !ok {
			return fmt.Errorf("unknown Minecraft version %q", in.MCVersion)
		}
	} else if !mc.IsSupported(in.MCVersion) {
		return err
	}
	if in.Loader != "" {
		if !loader.Valid(in.Loader) {
			return fmt.Errorf("unknown loader %q", in.Loader)
		}
		vs, err := l.Loaders.List(ctx, loader.Kind(in.Loader), in.MCVersion)
		if err != nil {
			return fmt.Errorf("cannot check %s builds: %w", in.Loader, err)
		}
		if len(vs) == 0 {
			return fmt.Errorf("%s does not support Minecraft %s", in.Loader, in.MCVersion)
		}
		if in.LoaderVersion == "" {
			in.LoaderVersion = vs[0].Version
			for _, v := range vs {
				if v.Recommended {
					in.LoaderVersion = v.Version
					break
				}
			}
		} else {
			found := false
			for _, v := range vs {
				found = found || v.Version == in.LoaderVersion
			}
			if !found {
				return fmt.Errorf("%s %s does not exist for Minecraft %s", in.Loader, in.LoaderVersion, in.MCVersion)
			}
		}
	} else {
		in.LoaderVersion = ""
	}
	return l.Store.Create(in)
}

// ---- preparation --------------------------------------------------------

// Plan is everything needed to start the game process.
type Plan struct {
	Java    string
	Args    []string
	Dir     string
	Version *mc.Version
}

func (l *Launcher) ensureVanilla(ctx context.Context, id string, rep task.Reporter) (*mc.Version, error) {
	file := filepath.Join(l.Dirs.Versions, id, id+".json")
	m, merr := l.Manifest(ctx)
	if merr == nil {
		e, ok := m.Find(id)
		if !ok {
			return nil, fmt.Errorf("unknown Minecraft version %q", id)
		}
		it := dl.Item{URL: e.URL, Path: file, SHA1: e.SHA1}
		if err := l.HTTP.File(ctx, it, nil); err != nil {
			return nil, fmt.Errorf("downloading Minecraft %s metadata: %w", id, err)
		}
	} else if _, err := os.Stat(file); err != nil {
		return nil, merr
	} else {
		rep.Logf("Offline: using cached Minecraft %s metadata", id)
	}
	return mc.LoadResolved(l.Dirs.Versions, id)
}

func (l *Launcher) javaFor(ctx context.Context, in *instance.Instance, major int, rep task.Reporter) (string, error) {
	if in.JavaPath != "" {
		return in.JavaPath, nil
	}
	if p := l.Config().JavaPath; p != "" {
		return p, nil
	}
	return l.Java.Ensure(ctx, major, rep)
}

// Prepare downloads and installs everything the instance needs and returns
// the launch plan. It is safe to call repeatedly; finished work is skipped.
func (l *Launcher) Prepare(ctx context.Context, in *instance.Instance, rep task.Reporter) (*Plan, error) {
	if rep == nil {
		rep = task.Nop
	}
	gameDir := l.Store.GameDir(in.ID)
	if err := os.MkdirAll(gameDir, 0o755); err != nil {
		return nil, err
	}
	_ = os.MkdirAll(filepath.Join(gameDir, "jarmods"), 0o755) // files/zips here are merged into the game jar
	progress := func(label string) func(dl.Progress) {
		return func(p dl.Progress) {
			if p.TotalBytes > 0 {
				rep.Frac(float64(p.Bytes) / float64(p.TotalBytes))
			} else if p.TotalFiles > 0 {
				rep.Frac(float64(p.Files) / float64(p.TotalFiles))
			}
		}
	}

	// 1. Vanilla metadata and client jar.
	rep.Stage("Checking Minecraft " + in.MCVersion)
	vanilla, err := l.ensureVanilla(ctx, in.MCVersion, rep)
	if err != nil {
		return nil, err
	}
	if c, ok := vanilla.Downloads["client"]; ok {
		jar := filepath.Join(l.Dirs.Versions, in.MCVersion, in.MCVersion+".jar")
		rep.Stage("Downloading Minecraft " + in.MCVersion)
		if err := l.HTTP.Fetch(ctx, []dl.Item{{URL: c.URL, Path: jar, SHA1: c.SHA1, Size: c.Size}}, progress("")); err != nil {
			return nil, err
		}
	}

	// 2. Java (the loader installer needs it too).
	java, err := l.javaFor(ctx, in, vanilla.JavaMajor(), rep)
	if err != nil {
		return nil, err
	}

	// 3. Mod loader.
	versionID := in.MCVersion
	if in.Loader != "" {
		id, err := l.Loaders.Install(ctx, loader.Kind(in.Loader), in.MCVersion, in.LoaderVersion, java, rep)
		if err != nil {
			return nil, err
		}
		versionID = id
	}
	// 3b. Pioneers client mods (or removal of them when switched off).
	if in.UseClient() {
		rep.Stage("Installing Pioneers client")
		if err := client.Install(ctx, l.HTTP, gameDir, in.MCVersion, in.Loader, rep); err != nil {
			return nil, err
		}
	} else if err := client.Remove(gameDir); err != nil {
		return nil, err
	}
	if in.VersionID != versionID {
		in.VersionID = versionID
		_ = l.Store.Save(in)
	}
	v, err := mc.LoadResolved(l.Dirs.Versions, versionID)
	if err != nil {
		return nil, err
	}
	if v.JavaMajor() != vanilla.JavaMajor() {
		if java, err = l.javaFor(ctx, in, v.JavaMajor(), rep); err != nil {
			return nil, err
		}
	}
	rep.Logf("Java: %s", java)

	// 4. Libraries.
	libs := v.ResolveLibraries(l.Env, l.Dirs.Libraries, l.EP.LibrariesBase)
	rep.Stage("Downloading libraries")
	if err := l.HTTP.Fetch(ctx, libs.Items, progress("")); err != nil {
		return nil, err
	}

	// 5. Assets.
	assetsRoot, gameAssets := l.Dirs.Assets, l.Dirs.Assets
	if v.AssetIndex != nil {
		rep.Stage("Downloading assets")
		idx := *v.AssetIndex
		idxFile := filepath.Join(l.Dirs.Assets, "indexes", idx.ID+".json")
		if err := l.HTTP.File(ctx, dl.Item{URL: idx.URL, Path: idxFile, SHA1: idx.SHA1, Size: idx.Size}, nil); err != nil {
			return nil, err
		}
		var ai mc.AssetIndex
		if err := readJSON(idxFile, &ai); err != nil {
			return nil, err
		}
		if err := l.HTTP.Fetch(ctx, ai.Items(l.Dirs.Assets, l.EP.AssetsBase), progress("")); err != nil {
			return nil, err
		}
		switch {
		case ai.MapToResources:
			gameAssets = filepath.Join(gameDir, "resources")
			assetsRoot = gameAssets
			err = ai.MaterializeAssets(l.Dirs.Assets, gameAssets)
		case ai.Virtual:
			gameAssets = filepath.Join(l.Dirs.Assets, "virtual", idx.ID)
			assetsRoot = gameAssets
			err = ai.MaterializeAssets(l.Dirs.Assets, gameAssets)
		}
		if err != nil {
			return nil, err
		}
	}

	// 6. Logging configuration (fixes Log4Shell on old versions).
	logArg := ""
	if v.Logging != nil && v.Logging.Client != nil && v.Logging.Client.File.URL != "" {
		lc := v.Logging.Client
		f := filepath.Join(l.Dirs.Assets, "log_configs", lc.File.ID)
		if err := l.HTTP.File(ctx, dl.Item{URL: lc.File.URL, Path: f, SHA1: lc.File.SHA1, Size: lc.File.Size}, nil); err != nil {
			return nil, err
		}
		logArg = strings.ReplaceAll(lc.Argument, "${path}", f)
	}

	// 7. Natives.
	rep.Stage("Preparing natives")
	nativesDir := l.Store.NativesDir(in.ID)
	if err := mc.ExtractNatives(libs.Natives, nativesDir); err != nil {
		return nil, err
	}

	// 8. Command line.
	jar, err := l.clientJar(v)
	if err != nil {
		return nil, err
	}
	if jar, err = l.moddedJar(in.ID, jar, rep); err != nil {
		return nil, fmt.Errorf("jarmods: %w", err)
	}
	cp := append(append([]string{}, libs.Classpath...), jar)
	cfg := l.Config()
	user := cfg.Username
	if in.Username != "" {
		user = in.Username
	}
	uuid := mc.OfflineUUID(user)
	userType := "legacy"
	if v.Arguments != nil && v.MinecraftArguments == "" {
		userType = "msa"
	}
	env := l.Env
	env.Features = map[string]bool{"has_custom_resolution": in.Width > 0 && in.Height > 0}
	vars := map[string]string{
		"auth_player_name":    user,
		"auth_uuid":           uuid,
		"auth_access_token":   "0",
		"auth_session":        "token:0:" + uuid,
		"auth_xuid":           "0",
		"clientid":            "0",
		"user_type":           userType,
		"user_properties":     "{}",
		"version_name":        v.ID,
		"version_type":        v.Type,
		"game_directory":      gameDir,
		"assets_root":         assetsRoot,
		"game_assets":         gameAssets,
		"assets_index_name":   v.Assets,
		"natives_directory":   nativesDir,
		"launcher_name":       "PioneersMC",
		"launcher_version":    core.Version,
		"library_directory":   l.Dirs.Libraries,
		"classpath_separator": string(os.PathListSeparator),
		"classpath":           strings.Join(cp, string(os.PathListSeparator)),
		"resolution_width":    fmt.Sprint(in.Width),
		"resolution_height":   fmt.Sprint(in.Height),
	}
	if v.AssetIndex != nil {
		vars["assets_index_name"] = v.AssetIndex.ID
	}

	args := []string{fmt.Sprintf("-Xmx%dM", in.MemoryMB)}
	args = append(args, SplitArgs(in.JVMArgs)...)
	if strings.HasPrefix(in.MCVersion, "b") || strings.HasPrefix(in.MCVersion, "a") {
		args = append(args, "-Djava.util.Arrays.useLegacyMergeSort=true")
	}
	args = append(args, v.JVMArgs(env, vars)...)
	if logArg != "" {
		args = append(args, logArg)
	}
	args = append(args, v.MainClass)
	game := v.GameArgs(env, vars)
	if v.Arguments == nil || len(v.Arguments.Game) == 0 { // legacy: add size by hand
		if in.Width > 0 && in.Height > 0 {
			game = append(game, "--width", fmt.Sprint(in.Width), "--height", fmt.Sprint(in.Height))
		}
	}
	args = append(args, game...)
	return &Plan{Java: java, Args: args, Dir: gameDir, Version: v}, nil
}

// SplitArgs splits a command-line string honouring single and double quotes.
func SplitArgs(s string) []string {
	var out []string
	var cur strings.Builder
	var quote rune
	has := false
	for _, r := range s {
		switch {
		case quote != 0:
			if r == quote {
				quote = 0
			} else {
				cur.WriteRune(r)
			}
		case r == '"' || r == '\'':
			quote, has = r, true
		case r == ' ' || r == '\t' || r == '\n':
			if cur.Len() > 0 || has {
				out = append(out, cur.String())
				cur.Reset()
				has = false
			}
		default:
			cur.WriteRune(r)
		}
	}
	if cur.Len() > 0 || has {
		out = append(out, cur.String())
	}
	return out
}

// clientJar returns the game jar for the classpath. A profile that inherits
// from vanilla (Fabric, Forge, NeoForge...) gets its own <id>/<id>.jar - a hard
// link to the vanilla jar where possible - exactly as the official launcher
// does. NeoForge/Forge depend on this: their -DignoreList names
// "${version_name}.jar", and the vanilla jar under its own name would otherwise
// load as a second copy of Minecraft's packages.
func (l *Launcher) clientJar(v *mc.Version) (string, error) {
	base := filepath.Join(l.Dirs.Versions, v.JarID, v.JarID+".jar")
	if v.ID == v.JarID {
		return base, nil
	}
	own := filepath.Join(l.Dirs.Versions, v.ID, v.ID+".jar")
	bs, err := os.Stat(base)
	if err != nil {
		return "", fmt.Errorf("Minecraft %s client jar is missing: %w", v.JarID, err)
	}
	if st, err := os.Stat(own); err == nil && st.Size() == bs.Size() {
		return own, nil
	}
	_ = os.Remove(own)
	if err := os.Link(base, own); err == nil {
		return own, nil
	}
	in, err := os.Open(base)
	if err != nil {
		return "", err
	}
	defer in.Close()
	out, err := os.Create(own)
	if err != nil {
		return "", err
	}
	if _, err := io.Copy(out, in); err != nil {
		out.Close()
		return "", err
	}
	return own, out.Close()
}
