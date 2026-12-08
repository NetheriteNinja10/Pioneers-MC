Pioneers MC, a lightweight Minecraft launcher (one ~6 MB file, no runtime needed).

## New in 0.8.0
- **AppleSkin** is now part of the Pioneers client on every version it covers.
- **Pioneers utility 0.3.0**: separately movable warnings, HUD elements resized with a middle click, pictures and GIFs on the HUD, PNG and thinner crosshairs, presets, a sound muffler, menu backgrounds (PNG, GIF or panorama), particle previews, and a switch for your own totem pop. The reach display is now off by default.
- **Cosmetics sync** (off by default): see other players' effects and shields, with limits you control. It needs a server someone has set up, and sharing your own needs a signed-in account, which this launcher cannot provide yet.
- **Pioneers renderer 0.6.0** (1.21.1 and Forge 1.20.1): a moving End sky with planets and an optional dramatic black hole, a new End portal effect, and a fuller night sky.

## Earlier: 0.7.0
- **Modpacks that update from GitHub**: give an instance a public repository when you create, edit or import it. On start it installs the newest release for that pack, using patch files where the release has them. Replaced files are backed up. The README describes how to name release files.
- **Import instances** from the vanilla launcher, Prism, ATLauncher, CurseForge and the Modrinth App. For Feather and Lunar use New > Copy files from.
- **Shader presets**, and presets can be exported and imported.
- **Window icon** can be changed in Settings.
- **Pioneers utility 0.2.0**: a text box beside every slider, low health and potion warnings, and configurable particle effects for movement and hits.
- **Pioneers renderer 0.5.0**: the End has a new sky, and a collapsed star that lights it and casts shadows.

## Earlier: 0.6.0
- **Rewritten in Rust with a native window.** No browser window or local web server any more; the launcher uses about 20 MB of memory. Your instances, settings and worlds carry over unchanged.
- **Window size**: opens at 40% of your display's width and height; set any percentage or pixel size in Settings.
- **Background**: put any picture or animated GIF behind the window, with an adjustable darkening.
- On Linux the window needs the usual desktop libraries (X11, Xft, Pango), which desktop distributions already have.

## Earlier: 0.5.0
- **Pioneers utility mod** in the client on Fabric 1.21.1, 1.21.11 and 26.3. Open it from the pause screen: movable HUDs (inventory, armour, potions), custom crosshair, hit reach indicator, shield/fire height and item size, mace and spear effects, custom shield image (PNG, JPG, GIF), input visualizer, totem pop effect, texture and sound replacement, durability and golden apple warnings, shield fixes, and optional optimizers (off by default; some servers disallow them).
- **Pioneers renderer 0.4.0**: fixes the shadow seam between blocks, the pattern on entities and effects painted over your hand; 2 shadow rays and 16 shadow pixels per block by default.

## Earlier: 0.4.0
- **Pioneers renderer 0.3.0** (Fabric and NeoForge 1.21.1, Forge 1.20.1):
  - Softer shadows that cost roughly 2.5-4.5x less, pixelated at 16 per block by default, fading lighter towards their edges.
  - Entity shadows follow the entity's model instead of its hitbox.
  - Water with far less visible tiling.
  - A master switch to turn the whole renderer off (Video Settings, or the `;` key), taking effect live.
  - New ambient occlusion, plus optional chromatic aberration and film grain.

## Earlier: 0.3.0
- **Smaller, centred window** on startup.
- **Import modpacks**: Modrinth `.mrpack` and CurseForge `.zip` (`import <file>` on the CLI). CurseForge needs a free API key in Settings; Modrinth needs none.
- **Add mods from the launcher**: a Mods tab searches Modrinth or CurseForge for the instance's version and loader, installs required dependencies, and can disable or remove mods (`mods search|add|list`).
- **Jarmods folder** per instance: zips and files in it are merged into a copy of the game jar at launch.
- **Presets**: save keybinds, options, server list and configs from one instance and load them into another (`preset save|load|list|delete`). Replaced files are backed up first.
- **Pioneers client** now also covers NeoForge 1.21.1 and Forge 1.20.1, and adds C2ME (all Fabric versions, NeoForge 1.21.1), ModernFix and Noisium (1.21.1).
- **Pioneers renderer 0.2.0**: pixelated shadows, softer shadow floor, glowing armor trims, flare only when the sun is visible, renderer settings in Video Settings, calmer water, and a no-Sodium mode. Builds for Fabric and NeoForge 1.21.1 and Forge 1.20.1.

## Earlier: 0.2.0
- Pioneers client (pinned, hash-checked performance mods) and instance icons.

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
- The utility mod has not been tested on real servers; muffled sounds have not been checked by ear, cosmetics sync has not run between two real players, and AppleSkin has not been tried with the rest of the client. The Forge 1.20.1 renderer has only been run in a dev client, and CurseForge support is untested against the live API. The GitHub modpack updater has only been tried against a test server, and Prism and Modrinth import only with sample data. The Rust version has only been used on Windows; the Linux and macOS builds pass their automated tests, but their window has never been opened. Its downloading has had little real-world testing. macOS may block an unsigned download; right-click > Open, or run `xattr -d com.apple.quarantine <file>`.
