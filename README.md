# Pioneers MC

A lightweight Minecraft launcher. One small static binary (~10 MB, no runtime,
no Electron), a clean local web UI, and a CLI.

- **Unlimited instances** - an instance is just a folder with its own mods, worlds and settings.
- **Automatic Java** - reads the Java version each Minecraft version needs (8 / 17 / 21 / 25) and downloads a matching Eclipse Temurin JRE. Nothing to install by hand.
- **Mod loaders** - Fabric, Forge and NeoForge, offered per Minecraft version only where a build actually exists.
- **Shared downloads** - libraries, assets and Java are stored once and shared by every instance.
- **Installer** with an EULA gate (placeholder text for now, see below).

## Supported versions

| Minecraft | Vanilla | Fabric | Forge | NeoForge |
|-----------|:-------:|:------:|:-----:|:--------:|
| 26.3      | yes | yes | yes | yes |
| 1.21.11   | yes | yes | yes | yes |
| 1.21.1    | yes | yes | yes | yes |
| 1.12.2    | yes | yes (Legacy Fabric) | yes | - |
| 1.8.9     | yes | yes (Legacy Fabric) | yes | - |
| b1.7.3    | yes | yes (Babric) | - | - |

A "-" means that loader does not exist for that Minecraft version, so the
launcher does not offer it. Availability is queried live from each loader's
servers, so new builds show up without a launcher update. Any other version in
Mojang's manifest can be chosen with "Show all versions" but is untested.

## Pioneers client

New instances have **Use the Pioneers client** ticked by default (`create --no-client` or the checkbox to turn it
off; it can be changed later in the instance settings). On **Fabric** for Minecraft 1.21.1, 1.21.11 and 26.3 it
installs Fabric API, Sodium, Lithium, FerriteCore, Entity Culling and C2ME (plus ModernFix and Noisium on 1.21.1, the only version they exist for), each pinned to an exact Modrinth file and
SHA-1 checked. **NeoForge 1.21.1** gets Sodium, Lithium, FerriteCore, Entity Culling, ModernFix, Noisium and C2ME, and
**Forge 1.20.1** gets FerriteCore, Entity Culling, ModernFix and Noisium (Sodium and Lithium have no Forge 1.20.1 build).
Both also get the Pioneers renderer.
Other versions and loaders accept the option but install nothing yet. Turning it off removes only the mods the client
installed.

On Fabric (1.21.1, 1.21.11, 26.3) it also installs the Pioneers utility mod: HUDs, crosshair, hit reach indicator,
mace and spear effects, custom shield image and more, from a menu on the pause screen. Its optimizers are off by default.

On 1.21.1 (Fabric, NeoForge) and Forge 1.20.1 it also installs the Pioneers renderer (coloured light, shadows, sky, fog, water), built in the
[Pioneers-MC-Mods](https://github.com/NetheriteNinja10/Pioneers-MC-Mods) repo and downloaded from its releases. Ports to
1.21.11 and 26.3 are still to do. The Forge 1.20.1 build has only been run in a dev client, and without Sodium it uses
the vanilla renderer path (no per-pixel shadows).

## Modpacks, mods, jarmods and presets

- **Import modpacks**: *Import modpack* in the window (or `import <file>`) takes a Modrinth `.mrpack` or a CurseForge
  `.zip` and creates an instance with the right Minecraft, loader and files. Downloads are hash-checked, pack paths
  cannot escape the instance folder, and Modrinth packs may only download from the hosts the format allows.
- **Add mods from inside the launcher**: the *Mods* tab of an instance searches Modrinth or CurseForge for mods that fit
  its Minecraft version and loader, installs them with their required dependencies, and can disable or remove installed
  mods (`mods search|add|list` on the CLI).
- **CurseForge needs an API key** (free from console.curseforge.com): put it in Settings or in
  `PIONEERS_CURSEFORGE_KEY`. Modrinth needs none. CurseForge support is written against their public API and tested
  with a mock server only, not live. Some CurseForge mods forbid downloads outside their site; those are listed in the
  console so you can add them by hand.
- **Jarmods**: every instance has a `jarmods` folder (button in the instance header). Loose files and `.zip`/`.jar`
  archives in it are merged into a copy of the game jar at launch (zips first, then loose files, which win; signature
  files are dropped). The original jar is never touched, and the patched copy is rebuilt when the folder changes.
- **Presets**: the *Presets* tab saves chosen files of an instance (keybinds only, options, server list, mod
  configs, or any path) under a name and loads them into another instance, for example after moving to an updated
  modpack for a server. Keybinds-only mode merges just the `key_*` lines so other settings stay. Replaced files are
  backed up to `<instance>/preset-backups/` (`preset save|load|list|delete` on the CLI).

## Install

Download the file for your system from the [Releases page](../../releases/latest)
(or build it yourself, below), then run the installer. It shows the EULA and only
installs if you accept:

```bash
./install.sh            # Linux / macOS   (uses dist/ or builds with Go)
```

```powershell
.\install.ps1           # Windows
```

or directly: `pioneers-mc install [--dir DIR] [--no-shortcuts]`
(`--accept-eula` skips the prompt for scripted installs). It copies the launcher
into place and adds a Start-menu / applications-menu entry. `pioneers-mc uninstall`
removes it again and keeps your worlds unless you pass `--purge`.

You can also just run the binary: if the EULA has not been accepted, the window
asks for it before anything else works.

### The EULA is a placeholder

There is no real EULA yet. `eula/EULA.txt` holds clearly-labelled placeholder
text. Acceptance is recorded together with a hash of the text, so when the real
EULA replaces it, everyone is asked to accept again - nothing else to change.

## Use

```bash
pioneers-mc                      # open the launcher window
pioneers-mc create "Survival" --mc 1.21.1 --loader neoforge
pioneers-mc launch survival      # installs what is missing, then plays
pioneers-mc list | versions | loaders 1.12.2
```

Data lives in `~/.local/share/pioneers-mc` (Linux), `~/Library/Application Support/PioneersMC`
(macOS) or `%APPDATA%\PioneersMC` (Windows). Override with `--home DIR` or `$PIONEERS_HOME`.

## Releasing

Push a version tag and GitHub Actions tests, builds all six binaries and publishes the
release (marked pre-release while the version is 0.x):

```bash
git tag v0.1.0 && git push origin v0.1.0
```

Edit `.github/release-notes.md` first; it becomes the release description.

## Build

```bash
go build ./cmd/pioneers-mc       # needs Go 1.24+, standard library only
scripts/build.sh                 # all platforms into dist/
go test ./...
```

## How it works

```
cmd/pioneers-mc      CLI entry point
eula/                embedded EULA text + acceptance record
internal/core        paths, config, endpoints
internal/dl          parallel, hash-verifying, retrying downloader
internal/mc          Mojang version JSON: rules, libraries, args, assets, natives, inheritance
internal/javart      Temurin JRE download / extraction
internal/loader      Fabric (+Legacy Fabric, Babric), Forge, NeoForge
internal/instance    instance storage
internal/launcher    prepare + launch orchestration, log formatting
internal/ui          localhost web UI (token-protected) + embedded page
internal/installer   `install` / `uninstall`
```

- Fabric-family loaders publish a ready-made version profile; the launcher
  writes it and layers it on the vanilla version (`inheritsFrom`).
- Forge/NeoForge: the official installer runs headlessly. Pre-2017 Forge
  installers (1.8.9) have no command-line mode, so their install profile is
  applied directly.
- The window is a local web page served on `127.0.0.1` (random port, per-run
  token, Host check). It opens in an app-style window when a Chromium browser
  is present, otherwise in your default browser.

## Known limitations (honest list)

- **Offline accounts only.** Microsoft sign-in is not implemented yet; the
  game starts in offline mode with a player name you choose. Online-mode
  servers will reject it. You must own Minecraft.
- **Tested on Linux x86-64.** Windows and macOS builds compile and the platform
  code (shortcuts, folder opening, rules) is written for them, but they have not
  been run. Apple-silicon/ARM with old LWJGL 2 versions (1.8.9, 1.12.2, b1.7.3)
  depends on Java/LWJGL availability for that platform.
- Launching was verified up to the game's own initialisation on every
  version/loader above. In the headless test environment 1.8.9/1.12.2/b1.7.3
  (LWJGL 2) cannot open a display and 26.3 cannot create a GL context, so
  actual rendering of those was not confirmed.
- No mod browser/downloader, no modpack import, no skins. Drop jars into the
  instance's `mods` folder (the "Mods folder" button opens it).
