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

	"pioneers-mc/internal/dl"
)

// Component is one mod jar in the client.
type Component struct {
	ID   string // short name, also the drop-folder prefix for manual components
	File string // file name inside the instance's mods folder
	URL  string
	SHA1 string
	Size int64
}

// Target is the client for one Minecraft version + loader.
type Target struct {
	MC, Loader string
	Components []Component
}

// Targets is what the client contains: the performance set per version and
// loader, every jar pinned to an exact file and verified by SHA-1. Versions or
// loaders with no entry get nothing. Regenerate the pins when moving to newer
// mod versions.
var Targets = []Target{
	{MC: "1.21.1", Loader: "fabric", Components: []Component{
		{ID: "fabric-api", File: "fabric-api-0.116.19+1.21.1.jar",
			URL:  "https://cdn.modrinth.com/data/P7dR8mSH/versions/xAFIszFy/fabric-api-0.116.19%2B1.21.1.jar",
			SHA1: "4f99f687dd94ef664b6c43f7ad038f1cf861e8cf", Size: 2453994},
		{ID: "sodium", File: "sodium-fabric-0.8.13+mc1.21.1.jar",
			URL:  "https://cdn.modrinth.com/data/AANobbMI/versions/SMxNOGZ6/sodium-fabric-0.8.13%2Bmc1.21.1.jar",
			SHA1: "003c114c85ca88ef3362e018deb6aca0c682d6a1", Size: 1574609},
		{ID: "lithium", File: "lithium-fabric-0.15.4+mc1.21.1.jar",
			URL:  "https://cdn.modrinth.com/data/gvQqBUqZ/versions/N08Z8wog/lithium-fabric-0.15.4%2Bmc1.21.1.jar",
			SHA1: "7d82a004403b7780d4443d8e40361a55cfd0ae63", Size: 797454},
		{ID: "ferrite-core", File: "ferritecore-7.0.3-fabric.jar",
			URL:  "https://cdn.modrinth.com/data/uXXizFIs/versions/sOzRw3CG/ferritecore-7.0.3-fabric.jar",
			SHA1: "a8a6a34fcda177da2828cedef44e0e538cf78aad", Size: 123450},
		{ID: "entityculling", File: "entityculling-fabric-1.12.2-mc1.21.1.jar",
			URL:  "https://cdn.modrinth.com/data/NNAgCjsB/versions/sbniofKw/entityculling-fabric-1.12.2-mc1.21.1.jar",
			SHA1: "720c5d1bc6cf06e0db8fdde8c8f95fa22c49e86b", Size: 1533920},
		{ID: "pioneers-renderer", File: "pioneers-renderer-0.4.0-mc1.21.1.jar",
			URL:  "https://github.com/NetheriteNinja10/Pioneers-MC-Mods/releases/download/renderer-0.4.0/pioneers-renderer-0.4.0-mc1.21.1.jar",
			SHA1: "f3f5a7ec45d8847c1d32a4a2e0d78f842e50cb66", Size: 199385},
		{ID: "modernfix", File: "modernfix-fabric-5.25.1+mc1.21.1.jar",
			URL:  "https://cdn.modrinth.com/data/nmDcB62a/versions/NnNX8LBn/modernfix-fabric-5.25.1%2Bmc1.21.1.jar",
			SHA1: "4ab39e9c736e7204146792c545ec5b29fc0a3872", Size: 471258},
		{ID: "noisium", File: "noisium-fabric-2.3.0+mc1.21-1.21.1.jar",
			URL:  "https://cdn.modrinth.com/data/KuNKN7d2/versions/4sGQgiu2/noisium-fabric-2.3.0%2Bmc1.21-1.21.1.jar",
			SHA1: "642a672cfc60ff1e1262a39d7e160b1381c5120c", Size: 216183},
		{ID: "c2me-fabric", File: "c2me-fabric-mc1.21.1-0.4.0-alpha.0.30.jar",
			URL:  "https://cdn.modrinth.com/data/VSNURh3q/versions/KxcgERSN/c2me-fabric-mc1.21.1-0.4.0-alpha.0.30.jar",
			SHA1: "7ce266eb1d7ff617751ed1f0ebb203662ed641b3", Size: 3810456},
		{ID: "pioneers-utility", File: "pioneers-utility-0.1.0-mc1.21.1.jar",
			URL:  "https://github.com/NetheriteNinja10/Pioneers-MC-Mods/releases/download/utility-0.1.0/pioneers-utility-0.1.0-mc1.21.1.jar",
			SHA1: "772d3996136fc66282ffdb8c40e99c14b33a9f47", Size: 171761},
	}},
	{MC: "1.21.11", Loader: "fabric", Components: []Component{
		{ID: "fabric-api", File: "fabric-api-0.141.7+1.21.11.jar",
			URL:  "https://cdn.modrinth.com/data/P7dR8mSH/versions/aBAd8A8F/fabric-api-0.141.7%2B1.21.11.jar",
			SHA1: "e5805026aba354802b6117cc69ec483650909a73", Size: 2426111},
		{ID: "sodium", File: "sodium-fabric-0.8.14+mc1.21.11.jar",
			URL:  "https://cdn.modrinth.com/data/AANobbMI/versions/rkdTcxoT/sodium-fabric-0.8.14%2Bmc1.21.11.jar",
			SHA1: "4a8733fe544168068d12fa94b2ab03e6c0c7bf91", Size: 1909150},
		{ID: "lithium", File: "lithium-fabric-0.21.4+mc1.21.11.jar",
			URL:  "https://cdn.modrinth.com/data/gvQqBUqZ/versions/Ow7wA0kG/lithium-fabric-0.21.4%2Bmc1.21.11.jar",
			SHA1: "203bdcb26e97b3217b045e1182651a7d7b6462ec", Size: 900462},
		{ID: "ferrite-core", File: "ferritecore-8.2.0-fabric.jar",
			URL:  "https://cdn.modrinth.com/data/uXXizFIs/versions/Ii0gP3D8/ferritecore-8.2.0-fabric.jar",
			SHA1: "c2e2f5e008f5bc9f401dfad8ca94909917006b65", Size: 80138},
		{ID: "entityculling", File: "entityculling-fabric-1.12.2-mc1.21.11.jar",
			URL:  "https://cdn.modrinth.com/data/NNAgCjsB/versions/bTu42fvx/entityculling-fabric-1.12.2-mc1.21.11.jar",
			SHA1: "6e3ea8f9c8bc14ac91328314f4b270b6cf6927ab", Size: 1543912},
		{ID: "c2me-fabric", File: "c2me-fabric-mc1.21.11-0.3.6.0.0.jar",
			URL:  "https://cdn.modrinth.com/data/VSNURh3q/versions/olrVZpJd/c2me-fabric-mc1.21.11-0.3.6.0.0.jar",
			SHA1: "587f9a3d9e4591e8e1a1c3eda61ed2f7bfa5dc46", Size: 4687147},
		{ID: "pioneers-utility", File: "pioneers-utility-0.1.0-mc1.21.11.jar",
			URL:  "https://github.com/NetheriteNinja10/Pioneers-MC-Mods/releases/download/utility-0.1.0/pioneers-utility-0.1.0-mc1.21.11.jar",
			SHA1: "f309575f48d7712d86a4cf265d1cfc9d315ea464", Size: 174243},
	}},
	{MC: "26.3", Loader: "fabric", Components: []Component{
		{ID: "fabric-api", File: "fabric-api-0.169.0+26.3.jar",
			URL:  "https://cdn.modrinth.com/data/P7dR8mSH/versions/nhe4QKNC/fabric-api-0.169.0%2B26.3.jar",
			SHA1: "c44058a55280aea963774abe2861bdb21a22620f", Size: 1830910},
		{ID: "sodium", File: "sodium-fabric-0.9.3+mc26.3.jar",
			URL:  "https://cdn.modrinth.com/data/AANobbMI/versions/tFcTKXDx/sodium-fabric-0.9.3%2Bmc26.3.jar",
			SHA1: "818009279d57d8c8c4fa814e685e7c9122f7677f", Size: 1914989},
		{ID: "lithium", File: "lithium-fabric-0.26.5+mc26.3.jar",
			URL:  "https://cdn.modrinth.com/data/gvQqBUqZ/versions/rdd6X1L9/lithium-fabric-0.26.5%2Bmc26.3.jar",
			SHA1: "ea61a6f4b777b6ed9fad82fae361fd72ead710ec", Size: 924082},
		{ID: "ferrite-core", File: "ferritecore-9.0.0-fabric.jar",
			URL:  "https://cdn.modrinth.com/data/uXXizFIs/versions/d5ddUdiB/ferritecore-9.0.0-fabric.jar",
			SHA1: "eac76ff0f3753422c61b2c44487d0d195d88d4bc", Size: 72677},
		{ID: "entityculling", File: "entityculling-fabric-1.12.2-mc26.3.jar",
			URL:  "https://cdn.modrinth.com/data/NNAgCjsB/versions/42iHT1ru/entityculling-fabric-1.12.2-mc26.3.jar",
			SHA1: "56c3a85e1e665526861a701e6fcd0d65e922dd11", Size: 1522839},
		{ID: "c2me-fabric", File: "c2me-fabric-mc26.3-0.4.2-alpha.0.126.jar",
			URL:  "https://cdn.modrinth.com/data/VSNURh3q/versions/uJXIGMNg/c2me-fabric-mc26.3-0.4.2-alpha.0.126.jar",
			SHA1: "de15fbe4ca4357271d07771f0d31507702d0ce27", Size: 4706917},
		{ID: "pioneers-utility", File: "pioneers-utility-0.1.0-mc26.3.jar",
			URL:  "https://github.com/NetheriteNinja10/Pioneers-MC-Mods/releases/download/utility-0.1.0/pioneers-utility-0.1.0-mc26.3.jar",
			SHA1: "c1757c38ab2f5561349c84bbc5e3a7faa598375c", Size: 176014},
	}},
	// NeoForge 1.21.1.
	{MC: "1.21.1", Loader: "neoforge", Components: []Component{
		{ID: "sodium", File: "sodium-neoforge-0.8.13+mc1.21.1.jar",
			URL:  "https://cdn.modrinth.com/data/AANobbMI/versions/uMOpc5uV/sodium-neoforge-0.8.13%2Bmc1.21.1.jar",
			SHA1: "1757289be21ed18db5b0d90703fa3db1b2de5693", Size: 1292934},
		{ID: "lithium", File: "lithium-neoforge-0.15.4+mc1.21.1.jar",
			URL:  "https://cdn.modrinth.com/data/gvQqBUqZ/versions/DDUrRVCA/lithium-neoforge-0.15.4%2Bmc1.21.1.jar",
			SHA1: "97212e45c963730bbfc7c44780df99317814c21b", Size: 774220},
		{ID: "ferrite-core", File: "ferritecore-7.0.3-neoforge.jar",
			URL:  "https://cdn.modrinth.com/data/uXXizFIs/versions/x7kQWVju/ferritecore-7.0.3-neoforge.jar",
			SHA1: "9563692efb708b6b568df27a01ec52f6311928ef", Size: 121559},
		{ID: "entityculling", File: "entityculling-neoforge-1.12.2-mc1.21.1.jar",
			URL:  "https://cdn.modrinth.com/data/NNAgCjsB/versions/8uamSG2K/entityculling-neoforge-1.12.2-mc1.21.1.jar",
			SHA1: "c99da414f58cf75b97a9e6f0f688a12e3b6ae01b", Size: 1524256},
		{ID: "modernfix", File: "modernfix-neoforge-5.28.0+mc1.21.1.jar",
			URL:  "https://cdn.modrinth.com/data/nmDcB62a/versions/bxqTIGhS/modernfix-neoforge-5.28.0%2Bmc1.21.1.jar",
			SHA1: "394ceee6751bb4139972337828d6b2fb61272a85", Size: 643128},
		{ID: "noisium", File: "noisium-neoforge-2.3.0+mc1.21-1.21.1.jar",
			URL:  "https://cdn.modrinth.com/data/KuNKN7d2/versions/nJBE6tif/noisium-neoforge-2.3.0%2Bmc1.21-1.21.1.jar",
			SHA1: "1bea6b61378ba80f038256c4345d9ff3b67928c4", Size: 60296},
		{ID: "c2me-neoforge", File: "c2me-neoforge-mc1.21.1-0.4.0-alpha.0.124.jar",
			URL:  "https://cdn.modrinth.com/data/COlSi5iR/versions/VACgDPOc/c2me-neoforge-mc1.21.1-0.4.0-alpha.0.124.jar",
			SHA1: "469497c209e77742a85020845a361851f14d99e2", Size: 3717706},
		{ID: "pioneers-renderer", File: "pioneers-renderer-0.4.0-mc1.21.1-neoforge.jar",
			URL:  "https://github.com/NetheriteNinja10/Pioneers-MC-Mods/releases/download/renderer-0.4.0/pioneers-renderer-0.4.0-mc1.21.1-neoforge.jar",
			SHA1: "eb7397e8731e12e8e363d7932b36b90394b22176", Size: 197824},
	}},
	// Forge 1.20.1: no Sodium or Lithium build exists, so the renderer runs on
	// the vanilla renderer there.
	{MC: "1.20.1", Loader: "forge", Components: []Component{
		{ID: "ferrite-core", File: "ferritecore-6.0.1-forge.jar",
			URL:  "https://cdn.modrinth.com/data/uXXizFIs/versions/DG5Fn9Sz/ferritecore-6.0.1-forge.jar",
			SHA1: "417fb6ce8f52abf40bd9d0390371790f9576f8ba", Size: 123034},
		{ID: "entityculling", File: "entityculling-forge-1.12.2-mc1.20.1.jar",
			URL:  "https://cdn.modrinth.com/data/NNAgCjsB/versions/emm9vBGn/entityculling-forge-1.12.2-mc1.20.1.jar",
			SHA1: "f8f6564ad5a3861fbf6751438e8fd830c3da88d9", Size: 1529393},
		{ID: "modernfix", File: "modernfix-forge-5.28.9+mc1.20.1.jar",
			URL:  "https://cdn.modrinth.com/data/nmDcB62a/versions/bN1zN6sT/modernfix-forge-5.28.9%2Bmc1.20.1.jar",
			SHA1: "3bc9424f39067142bea6852c33cd6e88d8e9adf9", Size: 1045690},
		{ID: "noisium", File: "noisium-forge-2.3.0+mc1.20-1.20.1.jar",
			URL:  "https://cdn.modrinth.com/data/KuNKN7d2/versions/gbYUKrDP/noisium-forge-2.3.0%2Bmc1.20-1.20.1.jar",
			SHA1: "7da1cdf00c0ae5cad31e17f765f6ea021c8ac808", Size: 218152},
		{ID: "pioneers-renderer", File: "pioneers-renderer-0.4.0-mc1.20.1-forge.jar",
			URL:  "https://github.com/NetheriteNinja10/Pioneers-MC-Mods/releases/download/renderer-0.4.0/pioneers-renderer-0.4.0-mc1.20.1-forge.jar",
			SHA1: "986138bce27637b83b59fda4fe0ebfb8f586789f", Size: 180182},
	}},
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
func Install(ctx context.Context, h *dl.Client, gameDir, mc, loader string, rep Reporter) error {
	t, ok := Find(mc, loader)
	if !ok {
		_ = Remove(gameDir)
		if Known(mc) {
			rep.Logf("Pioneers client: no build for Minecraft %s with %s yet (Fabric, NeoForge and Forge builds exist for some versions)", mc, loaderName(loader))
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
	for _, c := range t.Components {
		items = append(items, dl.Item{URL: c.URL, Path: filepath.Join(mods, c.File), SHA1: c.SHA1, Size: c.Size})
		want = append(want, c.File)
	}
	if err := h.Fetch(ctx, items, nil); err != nil {
		return fmt.Errorf("pioneers client: %w", err)
	}
	return writeState(mods, want, t)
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

func loaderName(l string) string {
	if l == "" {
		return "vanilla"
	}
	return l
}
