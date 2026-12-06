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
off; it can be changed later in the instance settings). It adds coloured lighting to Luxium. Right now it exists for
**NeoForge 1.21.1** only: Sodium (downloaded and hash-checked), the `luxvoxy` mod from `client/luxvoxy` (a release
asset), and Luxium. Other versions and loaders accept the option but install nothing until a build exists.

Luxium is by Vinlanx under a licence that forbids hosting or redistributing it, so the launcher never fetches it.
Download it from its [official page](https://www.curseforge.com/minecraft/mc-mods/luxium) and put the jar in
`<data folder>/client/`; it is copied into each instance on the next launch. Without it the coloured lighting mod is
left out so the game still starts.

Maintainer: `client/luxvoxy` builds with `gradlew build` after you place your own `libs/luxium.jar`. Attach the jar
to a release named `client-1` and keep its SHA-1 in `internal/client/client.go` in step.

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
