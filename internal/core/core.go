// Package core holds launcher-wide paths, configuration and endpoints.
package core

import (
	"encoding/json"
	"os"
	"path/filepath"
	"runtime"
)

// Version of the launcher. Release builds override it with
// -ldflags "-X pioneers-mc/internal/core.Version=<tag>".
var Version = "0.4.0"

// Dirs is the on-disk layout. Data mirrors a .minecraft directory
// (versions/, libraries/, assets/) and is shared by every instance, so the
// same library or asset is only ever downloaded once.
type Dirs struct {
	Root      string // config, eula
	Data      string // shared minecraft dir (also handed to Forge/NeoForge installers)
	Versions  string
	Libraries string
	Assets    string
	Instances string
	Java      string
	Cache     string
}

func NewDirs(root string) Dirs {
	data := filepath.Join(root, "data")
	return Dirs{
		Root:      root,
		Data:      data,
		Versions:  filepath.Join(data, "versions"),
		Libraries: filepath.Join(data, "libraries"),
		Assets:    filepath.Join(data, "assets"),
		Instances: filepath.Join(root, "instances"),
		Java:      filepath.Join(root, "java"),
		Cache:     filepath.Join(root, "cache"),
	}
}

func (d Dirs) Ensure() error {
	for _, p := range []string{d.Root, d.Versions, d.Libraries, d.Assets, d.Instances, d.Java, d.Cache} {
		if err := os.MkdirAll(p, 0o755); err != nil {
			return err
		}
	}
	return nil
}

// DefaultRoot returns the data directory: $PIONEERS_HOME or an OS default.
func DefaultRoot() string {
	if v := os.Getenv("PIONEERS_HOME"); v != "" {
		return v
	}
	home, _ := os.UserHomeDir()
	switch runtime.GOOS {
	case "windows":
		if a := os.Getenv("APPDATA"); a != "" {
			return filepath.Join(a, "PioneersMC")
		}
		return filepath.Join(home, "AppData", "Roaming", "PioneersMC")
	case "darwin":
		return filepath.Join(home, "Library", "Application Support", "PioneersMC")
	default:
		if x := os.Getenv("XDG_DATA_HOME"); x != "" {
			return filepath.Join(x, "pioneers-mc")
		}
		return filepath.Join(home, ".local", "share", "pioneers-mc")
	}
}

// Config is the global launcher configuration.
type Config struct {
	Username        string `json:"username"`
	DefaultMemoryMB int    `json:"defaultMemoryMB"`
	JavaPath        string `json:"javaPath"` // optional global override; empty = auto-download
	ShowAllVersions bool   `json:"showAllVersions"`
	CurseForgeKey   string `json:"curseforgeKey,omitempty"` // needed for CurseForge packs and mods
}

func DefaultConfig() Config {
	return Config{Username: "Player", DefaultMemoryMB: 2048}
}

func LoadConfig(d Dirs) Config {
	c := DefaultConfig()
	if b, err := os.ReadFile(filepath.Join(d.Root, "config.json")); err == nil {
		_ = json.Unmarshal(b, &c)
	}
	if c.Username == "" {
		c.Username = "Player"
	}
	if c.DefaultMemoryMB < 512 {
		c.DefaultMemoryMB = 2048
	}
	return c
}

func SaveConfig(d Dirs, c Config) error {
	return WriteJSON(filepath.Join(d.Root, "config.json"), c)
}

// WriteJSON writes v atomically (temp file + rename).
func WriteJSON(path string, v any) error {
	b, err := json.MarshalIndent(v, "", "  ")
	if err != nil {
		return err
	}
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		return err
	}
	tmp := path + ".tmp"
	if err := os.WriteFile(tmp, b, 0o644); err != nil {
		return err
	}
	return os.Rename(tmp, path)
}

// Endpoints are every remote service the launcher talks to. They are a struct
// so tests can point them at a local server.
type Endpoints struct {
	VersionManifest  string
	AssetsBase       string
	LibrariesBase    string
	Adoptium         string
	FabricMeta       string
	LegacyFabricMeta string
	BabricMeta       string
	ForgeMaven       string
	ForgePromos      string
	NeoForgeMaven    string
	ModrinthAPI      string
	CurseForgeAPI    string
}

func DefaultEndpoints() Endpoints {
	return Endpoints{
		VersionManifest:  "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json",
		AssetsBase:       "https://resources.download.minecraft.net/",
		LibrariesBase:    "https://libraries.minecraft.net/",
		Adoptium:         "https://api.adoptium.net",
		FabricMeta:       "https://meta.fabricmc.net",
		LegacyFabricMeta: "https://meta.legacyfabric.net",
		BabricMeta:       "https://meta.babric.glass-launcher.net",
		ForgeMaven:       "https://maven.minecraftforge.net",
		ForgePromos:      "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json",
		NeoForgeMaven:    "https://maven.neoforged.net",
		ModrinthAPI:      "https://api.modrinth.com",
		CurseForgeAPI:    "https://api.curseforge.com",
	}
}
