Pioneers MC, a lightweight Minecraft launcher (one ~6 MB file, no runtime needed).

## New in 0.13.0
- **Fewer stutters while exploring**: with Minecraft on Java 21 or newer, at least 4 GB given to the game and 8 processor threads, the game now uses Java's ZGC garbage collector. Put another one in the instance's Java arguments (for example `-XX:+UseG1GC`) to have that instead.
- **Pixelated lighting** (renderer 0.11.0, Minecraft 1.21.11): block light and moving light step in pixels like the shadows. The renderer also creates less memory garbage.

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
- The utility mod has not been tested on real servers; muffled sounds have not been checked by ear, cosmetics sync has not run between two real players, and AppleSkin and the account switcher have only been run together on Fabric 1.21.1, without signing in. Playing another launcher's instance has only been tried with a stand-in ATLauncher Fabric instance, not with Forge or NeoForge ones. The hand-off to the Minecraft Launcher has only been tried against a stand-in folder. The Forge 1.20.1 renderer has only been run in a dev client, and CurseForge support is untested against the live API. The GitHub modpack updater has only been tried against a test server, and Prism and Modrinth import only with sample data. The Rust version has only been used on Windows; the Linux and macOS builds pass their automated tests, but their window has never been opened. Its downloading has had little real-world testing. macOS may block an unsigned download; right-click > Open, or run `xattr -d com.apple.quarantine <file>`.
