# Pioneers MC

A lightweight Minecraft launcher written in Rust. One small binary (~6 MB, no
runtime, no Electron, no browser), a native window and a CLI. The window uses
about 20 MB of memory (3-7 MB of it private).

- **Unlimited instances** - an instance is just a folder with its own mods, worlds and settings.
- **Automatic Java** - reads the Java version each Minecraft version needs (8 / 17 / 21 / 25) and downloads a matching Eclipse Temurin JRE. Nothing to install by hand.
- **Mod loaders** - Fabric, Forge and NeoForge, offered per Minecraft version only where a build actually exists.
- **Shared downloads** - libraries, assets and Java are stored once and shared by every instance.
- **Installer** with an EULA gate (placeholder text for now, see below).
- **Your window, your way** - opens at 40% of the display's width and height; set any other size, and put any
  picture or animated GIF behind it.

## Supported versions

| Minecraft | Vanilla | Fabric | Forge | NeoForge |
|-----------|:-------:|:------:|:-----:|:--------:|
| 26.4      | yes | yes | not out yet | yes (beta) |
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

## Window and background

*Settings* has:

- **Window size**: width and height, each a percentage of the display (`40%`, the default) or a number of pixels
  (`900`). Pixels follow your display scaling. The smallest size is 460x270.
- **Background**: a PNG, JPEG, BMP, WebP or GIF (animated GIFs play). The launcher keeps its own copy, so the
  original can be moved or deleted. **Darken** keeps the text readable over bright pictures.

An animated background costs some processor time (about 15% of one core in a large window on a scaled display).
It pauses while the window is minimised and while a game is running. A still picture costs nothing.

*Settings* also sets the **window icon** (title bar and taskbar) from any of those picture types.

## Pioneers client

New instances have **Use the Pioneers client** ticked by default (`create --no-client` or the checkbox to turn it
off; it can be changed later in the instance settings). On **Fabric** for Minecraft 1.21.1, 1.21.11, 26.3 and 26.4 it
installs Fabric API, Sodium, Lithium, FerriteCore, Entity Culling and C2ME (plus ModernFix and Noisium on 1.21.1, the only version they exist for), each pinned to an exact Modrinth file and
SHA-1 checked. 26.4 is new: FerriteCore has no build for it yet, and neither do AppleSkin and the account switcher
below; its C2ME is an alpha. **NeoForge 1.21.1** gets Sodium, Lithium, FerriteCore, Entity Culling, ModernFix, Noisium and C2ME, and
**Forge 1.20.1** gets FerriteCore, Entity Culling, ModernFix and Noisium (Sodium and Lithium have no Forge 1.20.1 build).
Both also get the Pioneers renderer. Every one of these builds also gets AppleSkin (food and saturation on the HUD) and
[In-Game Account Switcher](https://github.com/The-Fireplace-Minecraft-Mods/In-Game-Account-Switcher) (sign in with
your Microsoft account from the game menu). It keeps sign-ins in the instance's game folder; Pioneers never copies
them into presets or imports.

**Figura** (player avatars) comes with the client on Fabric and NeoForge 1.21.1 and Forge 1.20.1 (official builds) and on
Fabric 1.21.11, as an [unofficial build](https://github.com/NetheriteNinja10/Pioneers-MC-Mods/releases/tag/figura-0.1.6-mc1.21.11)
of Figura's own 1.21.11 branch. Figura is licensed for noncommercial use only.

**Beta 1.7.3** (Fabric) gets a one-off backport in a single mod, run on Java 21: the client features, the renderer and
local Figura-style avatars (`figura/avatars` in the game folder). It does not follow releases of the other versions.

**Always current.** On every launch the launcher reads the client list that the mods repository publishes
(`client-pins.json`, updated automatically when a utility or renderer release is published) and installs what it says, so a
new client version reaches you on your next launch without a new launcher. Only components from `github.com` and
`cdn.modrinth.com` with a SHA-1 are accepted; if the list cannot be had or looks wrong, the list built into the launcher is
used, and the last good list is kept for offline starts.

## Signing in with the Minecraft Launcher

Settings > **Play through the Minecraft Launcher** makes **Play** install the instance, add a profile for it to the
official launcher and open that launcher, where you choose the profile and press Play. It signs you in; Pioneers
never opens its account files. The game then runs outside Pioneers, so its log is not shown here. Instances with
jarmods are still started by Pioneers (offline). Fabric on b1.7.3 works there too.
Other versions and loaders accept the option but install nothing yet. Turning it off removes only the mods the client
installed.

On Fabric (1.21.1, 1.21.11, 26.3, 26.4) it also installs the Pioneers utility mod: HUDs, crosshair, hit reach indicator,
mace and spear effects, custom shield image, shulker box preview, item borders and fancy item tooltips, enchant glint
colours, a main menu you can rearrange (with buttons straight to your servers), panoramas taken where you stand as the
menu background, and more. Its menu is on the pause screen and
the title screen. Its optimizers are off by default.

On 1.21.1 (Fabric, NeoForge), 1.21.11 (Fabric) and Forge 1.20.1 it also installs the Pioneers renderer (coloured light, shadows, sky, fog, water, and an
optional render scale with AMD FSR 1.0 and frame reprojection), built in the
[Pioneers-MC-Mods](https://github.com/NetheriteNinja10/Pioneers-MC-Mods) repo and downloaded from its releases. It is not on
26.3 or 26.4: those draw through a new graphics layer that it would have to be rewritten for. The Forge 1.20.1 build has only been run in a dev client, and without Sodium it uses
the vanilla renderer path (no per-pixel shadows).

**Meshelium** ([source](https://github.com/ajz811/Meshelium), LGPL-3.0) is installed on **Fabric 26.3** with the Sodium
0.9.2 it is made for. It draws Sodium's terrain with Vulkan mesh shaders, so it only works on a GPU with
`VK_EXT_mesh_shader` and on Minecraft's Vulkan backend: Pioneers asks for "Prefer Vulkan" in a new instance's
options (an instance that already says what it wants is left alone; a linked instance is never touched), and on a GPU
without mesh shaders the game goes on with Sodium alone. It is not on 26.4 yet: 26.4 changed how the game draws terrain
and renders in Vulkan, and Meshelium has no build for it.

**Voxy** (level of detail terrain far past the render distance, 0.2.16-beta) is installed on **Fabric 1.21.11**, the one
version of the client it has an official build for. It accepts only a few Sodium releases, so 1.21.11 now pins Sodium
0.8.12. Where Voxy has no build, an unofficial one such as [Roxy](https://modrinth.com/mod/roxy) (runs Voxy's own jar on
NeoForge 1.21.1) can be added to the instance's mods by hand: Pioneers does not add a second Voxy beside Roxy or a Voxy of
the instance's own, nor beside Distant Horizons, and it does not install Meshelium or Voxy beside a Sodium of the
instance's own that is another release than the one it pins. Roxy itself has not been run with the Pioneers renderer yet.

## Modpacks, mods, jarmods and presets

- **Import modpacks**: *Import* > *Choose file* in the window (or `import <file>`) takes a Modrinth `.mrpack` or a CurseForge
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
- **Shader presets** save the shader packs and shader settings (Iris, Oculus, OptiFine, Pioneers renderer).
- **Sharing presets**: *Export* writes a `.pmcpreset` file and *Import* adds one. A preset holding mod files warns
  before it is loaded.

## Importing from other launchers

*Import* lists the instances of the vanilla launcher, Prism Launcher, ATLauncher, CurseForge and the Modrinth App.
Pick one, then:

- **Play in place** (`link <number>`) starts it from its own folder, so worlds, mods and settings stay shared with the
  other launcher, and a Minecraft or loader update made there is picked up at the next start. Deleting it in Pioneers
  leaves those files alone.
- **Copy here** (`migrate <number>`) copies it (worlds, mods, configs, packs; not logs) into a separate instance and
  does not change the original.

Either way you can tick **Add the Pioneers client mods** (`--client`). Mods the instance already has, or that clash
with its own, are left out. For a linked Fabric instance the client mods are kept in Pioneers' folder, so the other
launcher's mod list does not change; for a linked Forge or NeoForge instance they are added to its `mods` folder. The
account switcher is not added to a linked instance, because it would save sign-ins in the other launcher's folder.
Accounts are never imported. For anything else, including Feather and Lunar, use *New* and **Copy files from** with its game folder
(those two normally use `.minecraft`). Prism and Modrinth support is tested with sample data only.

## Modpacks that update from GitHub

Give an instance a **GitHub repo** (in *New*, *Import* or the *Instance* tab) and every start checks the repo's
releases and updates the pack if there is a newer one. Drafts and pre-releases are ignored; the repo must be public.
If GitHub cannot be reached, the installed version starts as it is.

**Pack name** picks one pack from releases that hold several. A release file belongs to the pack `name` when it is
called `name.zip`, `name-<version>.zip` or `name-<version>.mrpack`; so `modpackA-lite` only ever gets
`modpackA-lite` files. A full pack is a Modrinth, CurseForge or plain zip (game folder layout; creating an instance
straight from a repo needs one of the first two).

A **patch** is a zip with `patch` after the name, such as `modpackA-lite-1.3-patch.zip`, holding:

```
removed.txt              one path per line, such as mods/old-mod.jar or config/oldmod
mods/new-mod.jar         new and changed files, in the folders they belong in
config/newmod/a.toml
patch.json               only if versions change: {"minecraft": "1.21.1", "loader": "fabric", "loaderVersion": "0.16.14"}
```

Each patch is relative to the release before it. Patches are used when every release since the installed one has one;
otherwise the newest full pack is downloaded. Updates never overwrite `saves`, `options.txt` or `servers.dat`, keep
mods you disabled and mods you added, and move whatever they replace to `<instance>/pack-backups/`.
When a repo is added to an instance that already has mods, the first full update moves those mods to the backup.

## Install

Download the file for your system from the [Releases page](../../releases/latest)
(or build it yourself, below), then run the installer. It shows the EULA and only
installs if you accept:

```bash
./install.sh            # Linux / macOS   (uses dist/ or builds with Rust)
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
cargo build --release            # needs Rust, CMake and a C++ compiler
cargo test
```

The binary is `target/release/pioneers-mc`. The window toolkit (FLTK) is compiled from source. Linux also needs
the X11, Xft, Pango and OpenGL development packages (the list is in `.github/workflows/release.yml`), and running
it needs those libraries, which desktop distributions already have.

## How it works

```
src/main.rs          CLI entry point
src/gui              native window (FLTK), dialogs, background
src/core.rs          paths, config, small file helpers
src/dl.rs            parallel, hash-verifying, retrying downloader
src/mc               Mojang version JSON: rules, libraries, args, assets, natives, inheritance
src/javart.rs        Temurin JRE download / extraction
src/loader.rs        Fabric (+Legacy Fabric, Babric), Forge, NeoForge
src/instance.rs      instance storage
src/launcher         prepare + launch orchestration, jarmods, log formatting
src/pack             Modrinth and CurseForge
src/installer.rs     `install` / `uninstall`
eula/EULA.txt        EULA text, built into the binary
```

- Fabric-family loaders publish a ready-made version profile; the launcher
  writes it and layers it on the vanilla version (`inheritsFrom`).
- Forge/NeoForge: the official installer runs headlessly. Pre-2017 Forge
  installers (1.8.9) have no command-line mode, so their install profile is
  applied directly.
- Smoother play: with Minecraft on Java 21 or newer, at least 4 GB given to the game and 8 processor threads, the
  game gets Java's ZGC collector, which tidies memory without pausing the game. Put another one in the instance's Java
  arguments (for example `-XX:+UseG1GC`) to have that instead; a Java of your own choosing gets no extra flags.
- Low memory: no async runtime and no local web server, downloads stream to disk, the console keeps 3000 lines,
  and only one window-sized picture of the background is held (GIF frames are decoded from disk as they play).

## Known limitations (honest list)

- **Offline accounts only.** Microsoft sign-in is not implemented yet; the
  game starts in offline mode with a player name you choose. Online-mode
  servers will reject it. You must own Minecraft.
- **The Rust version has only been run on Windows** (x86-64), where 1.21.1 Fabric was launched with it from
  already-downloaded files. Linux and macOS builds pass the automated tests but their window has never been opened, and downloading (game, Java, loaders, mods, packs)
  has only been tested against a local mock server since the rewrite.
- Apple-silicon/ARM with old LWJGL 2 versions (1.8.9, 1.12.2, b1.7.3)
  depends on Java/LWJGL availability for that platform.
- No skins.
