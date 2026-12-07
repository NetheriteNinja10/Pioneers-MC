Pioneers MC, a lightweight Minecraft launcher (one ~7 MB file, no installer runtime needed).

## New in 0.2.0
- **Pioneers client**: new instances can install a pinned, hash-checked performance set (Sodium, Lithium, FerriteCore, Entity Culling, Fabric API) on Fabric 1.21.1, 1.21.11 and 26.3, plus the **Pioneers renderer** (coloured light, shadows, sky, fog, water) on 1.21.1. On by default; untick it when creating an instance, or later in its settings (`create --no-client` on the CLI).
- **Instance icons**: pick an image in an instance's settings.
- Fixed a Windows path bug in the test suite.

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
Minecraft 26.3, 1.21.11, 1.21.1, 1.12.2, 1.8.9 and b1.7.3, with Fabric, Forge and NeoForge wherever each exists for that version. The right Java is downloaded automatically.

## Pre-release caveats
- The EULA is a **placeholder**; the real one is not written yet.
- **Offline accounts only** (no Microsoft sign-in yet), so online servers will reject you. You must own Minecraft.
- Tested on Linux x86-64 only. Windows and macOS builds compile but have not been run. macOS may block an unsigned download; right-click > Open, or run `xattr -d com.apple.quarantine <file>`.
