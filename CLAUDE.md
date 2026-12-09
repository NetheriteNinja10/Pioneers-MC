# Pioneers MC
Rust Minecraft launcher: native FLTK window (src/gui) + CLI. Rewritten from Go in 0.6.0; keep memory use low
(no async runtime, no web view). Data files stay compatible with the Go versions.
Build: `cargo build --release` -> target/release/pioneers-mc.exe; test: `cargo test`; lint: `cargo clippy --all-targets`.
Isolate data with `PIONEERS_HOME=<dir>` or `--home`. Rust is in %USERPROFILE%\.cargo\bin (not on PATH).

## Pending
- Release: merge, then `git tag vX.Y.Z && git push origin vX.Y.Z` (workflow publishes). Remote: NetheriteNinja10/Pioneers-MC.
  .github/release-notes.md describes only the version being released (no "Earlier" sections).
- Real EULA text for eula/EULA.txt (placeholder now).
- Microsoft sign-in not implemented (offline mode only); needs Azure client ID from owner.

## Gotchas
- Inheriting profiles need versions/<id>/<id>.jar hard-linked to the vanilla jar (NeoForge -DignoreList).
- Old Forge 1.8.9: no headless installer; apply install_profile.json directly (installLegacyProfile).
- Drop asm-all when modern asm present (Babric b1.7.3).
- Natives-only libs (natives map, no downloads) have no plain jar.
- Linked instances (`external_dir`) live in another launcher's folder: never delete it, and never put account data there.
- Forge 1.8.9 versions carry a -1.8.9 suffix; NeoForge maps 1.21.1 -> 21.1., 26.3 -> 26.3.
- Stray children can keep the game's pipes open: after exit, drain output for a few seconds at most.
- `pioneers-mc ui` skips the terminal EULA prompt (window shows its own).
- FLTK: display scaling is unknown until a window is shown (place the window after `show`); screen 0 is not
  always the primary display; `add_timeout3` closures are never freed (create timers once); `draw_image` on a
  scaled display is very slow (use `RgbImage` there); background-job results are delivered by `awake_callback`.
- 1.21.x mod hooks are only remapped in the built jar: check it with a temporary loom `ClientProductionRunTask`.
- Check the window by capturing it with PrintWindow and posting mouse messages; test offline against copied game
  files with `HTTPS_PROXY=http://127.0.0.1:9`.

## Renderer mod (separate repo NetheriteNinja10/Pioneers-MC-Mods, folder renderer/; local clone Desktop/PioneersMC-Mods)
- Release flow: build the jar there, publish release `renderer-<ver>` in that repo, then pin its URL + SHA-1 in src/client_pins.rs.
Fabric (Loom 1.19.4, Mojang mappings) client mod `pioneers_renderer`, MIT, written from scratch on top of Sodium. Milestones M1-M7 in the task brief; see git log for what is done.
- Build: `cd renderer; ./gradlew build` -> build/libs/pioneers-renderer-*.jar. Loom 1.19 needs Gradle 9.8+ AND a Java 25 JVM to run Gradle (`unset JAVA_HOME` so the default JDK 25 is used); the mod itself compiles to Java 21 via toolchain.
- Version pins live in renderer/gradle.properties (minecraft/loader/fabric api/sodium). Version-specific hooks are isolated in `compat/` and the two `Sodium*Mixin`s; shaders in assets/pioneers_renderer/shaders/.
- Dev run: `./gradlew runClient` (game dir renderer/run). Scripted test session with screenshots: `./gradlew runClient -Pautotest=autotest/colour.txt` (dev/AutoTest.java creates a superflat creative world, runs the script lines, screenshots land in run/screenshots, `quit` exits). `-Pdisable` sets -Dpioneers.renderer.disable=true for before/after comparisons.
- Sodium hooks: SodiumShaderLoaderMixin replaces `sodium:blocks/block_layer_opaque.{vsh,fsh}` with our terrain.{vsh,fsh}; SodiumChunkRendererMixin sets our uniforms/samplers (texture units 24+) after Sodium binds its program each pass.
- Config: config/pioneers_renderer/. Editor key: `.` (period).
- Features and status table: renderer/README.md. Done and verified by screenshot on 1.21.1: M1-M6 (coloured light, entities/hand/dynamic, sky light, voxel-ray shadows, post pass, water, presets). M7: `renderer-1.21.11/` is a full copy (not shared sources; port fixes both ways). 26.x not done: shaders go through SPIR-V and Sodium 0.9 uses the game's GPU layer (26.4 defaults to Vulkan), so it needs a rewrite.
- Edit gotcha: the copied color/*.java files have mixed CRLF/LF; normalise line endings before multi-line string replaces (single-line ones silently pass, multi-line ones silently do nothing without an assert).

## Utility mod and sync server (same mods repo)
- `utility/core/` is shared Java (menus, HUD, sync); adapters in `utility/` (1.21.1), `utility-1.21.11/`, `utility-26.3/`, `utility-26.4/`. A change to the `Game` or `Canvas` interface needs all four. Core key codes are GLFW's; the 26.x adapters translate from SDL's.
- Tests: `./gradlew runClient -Pautotest=autotest/<script>.txt` (the newer ports use `../utility/autotest/<script>.txt`). `sync-server/` (Cloudflare Worker): `node --test`; its limits must match `Sync.java`.
