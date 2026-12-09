Pioneers MC, a lightweight Minecraft launcher (one ~6 MB file, no runtime needed).

## New in 0.11.0
- **Meshelium on 26.3** (Fabric): the client now includes it, with the Sodium it needs. On a new instance the launcher also sets "Prefer Vulkan", because Meshelium only works on Vulkan and needs a GPU with mesh shader support. A choice you made yourself, and instances linked from other launchers, are left alone. 26.4 is not supported yet.
- **Voxy on 1.21.11** (Fabric): distant terrain beyond the render distance. The client now uses Sodium 0.8.12 there, which Voxy requires. An instance's own Voxy, Roxy or Distant Horizons is kept and nothing is added next to it.
- **Pioneers renderer 0.8.0**: render scale with AMD FSR 1.0 upscaling, and optional frame reprojection that turns the last frame while you look around (rotation only, off by default). On Fabric 1.21.1 and 1.21.11, NeoForge 1.21.1 and Forge 1.20.1.
- **Pioneers utility 0.5.0**: item groups, to give several items one border, tooltip and size; seven new tooltip backgrounds, six borders and eight effects. Player sync works again after switching accounts with Essential (the sync server needs redeploying for the extra check) and retries failed lookups sooner.

## Download
Pick the file for your system:

| System | File |
|---|---|
| Windows (most PCs) | `pioneers-mc-windows-amd64.exe` |
| Windows on ARM | `pioneers-mc-windows-arm64.exe` |
| macOS, Apple silicon | `pioneers-mc-macos-arm64` |
| macOS, Intel | `pioneers-mc-macos-amd64` |
| Linux, 64-bit | `pioneers-mc-linux-amd64` |
| Linux, ARM | `pioneers-mc-linux-arm64` |

Then run the installer, which shows the EULA and installs only if you accept:

```bash
chmod +x pioneers-mc-linux-amd64     # Linux/macOS only (use your file's name)
./pioneers-mc-linux-amd64 install
```

On Windows: `.\pioneers-mc-windows-amd64.exe install`. You can also just run the file without installing; the window asks for the EULA first.
Verify downloads with `SHA256SUMS`.

## Supported
Minecraft 26.4, 26.3, 1.21.11, 1.21.1, 1.12.2, 1.8.9 and b1.7.3, with Fabric, Forge and NeoForge wherever each exists for that version. The right Java is downloaded automatically.

## Pre-release caveats
- The EULA is a **placeholder**; the real one is not written yet.
- The launcher itself plays **offline**; to join online servers sign in with the account switcher or through the Minecraft Launcher. You must own Minecraft.
- The utility mod has not been tested on real servers; muffled sounds have not been checked by ear, cosmetics sync has not run between two real players, and AppleSkin and the account switcher have only been run together on Fabric 1.21.1, without signing in. Playing another launcher's instance has only been tried with a stand-in ATLauncher Fabric instance, not with Forge or NeoForge ones. The hand-off to the Minecraft Launcher has only been tried against a stand-in folder. The Forge 1.20.1 renderer has only been run in a dev client, and CurseForge support is untested against the live API. The GitHub modpack updater has only been tried against a test server, and Prism and Modrinth import only with sample data. The Rust version has only been used on Windows; the Linux and macOS builds pass their automated tests, but their window has never been opened. Its downloading has had little real-world testing. macOS may block an unsigned download; right-click > Open, or run `xattr -d com.apple.quarantine <file>`.
