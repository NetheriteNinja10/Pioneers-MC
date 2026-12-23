Pioneers MC, a lightweight Minecraft launcher (one ~6 MB file, no runtime needed).

## New in 0.14.0
- **Figura** is part of the Pioneers client on 1.21.1 (Fabric and NeoForge), Forge 1.20.1 and 1.21.11. The 1.21.11 one is an unofficial build of Figura's own 1.21.11 branch. Figura is licensed for noncommercial use only.
- **Beta 1.7.3 gets the Pioneers client** (a b1.7.3 Fabric instance with the client on): the HUD and other features, the renderer (coloured light, shadows, water, post effects, FSR), and local Figura-style avatars from `figura/avatars`. It is a one-off backport and leaves out parts of both the renderer and Figura.
- **Real accounts and skins on beta 1.7.3:** such instances now work with "Play through the Minecraft Launcher".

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
- The ZGC garbage collector has only been tried with Minecraft 1.21.11 on AMD graphics.
- The utility mod has not been tested on real servers; muffled sounds have not been checked by ear, cosmetics sync has not run between two real players, and AppleSkin and the account switcher have only been run together on Fabric 1.21.1, without signing in. Playing another launcher's instance has only been tried with a stand-in ATLauncher Fabric instance, not with Forge or NeoForge ones. The hand-off to the Minecraft Launcher has only been tried against a stand-in folder, for beta 1.7.3 too. Figura has not been run on NeoForge or Forge, and the beta client not on online servers. The Forge 1.20.1 renderer has only been run in a dev client, and CurseForge support is untested against the live API. The GitHub modpack updater has only been tried against a test server, and Prism and Modrinth import only with sample data. The Rust version has only been used on Windows; the Linux and macOS builds pass their automated tests, but their window has never been opened. Its downloading has had little real-world testing. macOS may block an unsigned download; right-click > Open, or run `xattr -d com.apple.quarantine <file>`.
