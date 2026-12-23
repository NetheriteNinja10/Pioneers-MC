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
- The game drops every setting of an options.txt that has no `version:` line, so `client::prefer_vulkan` (Meshelium
  needs "Prefer Vulkan", `preferredGraphicsBackend:"vulkan"`) only writes one when it can name the data version
  (`world_version` in the vanilla jar's version.json). Linked instances' options are never touched.
- Meshelium (LGPL, github.com/ajz811/Meshelium) is official for 26.2/26.3 only and needs Sodium exactly 0.9.2 plus
  Vulkan + VK_EXT_mesh_shader; pinned on 26.3 only. 26.4 is not ported (assessed, not done): 26.4 replaced Vulkan dynamic
  rendering with VkRenderPass2 subpasses (`RenderPassCache`, `RenderPassLayout`: its 5 raw pipelines and 34
  `createRenderPass` calls need layouts) and rebuilt terrain/OIT (`ChunkSectionLayer.pipeline(...)`, new
  `ChunkSectionsToRender` signatures, `OitRenderPassProvider` gone), so its terrain mixins and Sodium chunk renderer must
  be redone; its `versions/mc<ver>/` overlay system is the way to carry both.
- Voxy (0.2.16-beta, 1.21.11) is All-Rights-Reserved (pinned from Modrinth, never rebuilt) and accepts only Sodium
  =0.8.4/.6/.7/.11/.12, so 1.21.11 pins Sodium 0.8.12. Roxy (MIT) runs that same jar on NeoForge 1.21.1 (needs Forgified
  Fabric API and Sodium 0.8.12 NeoForge); Pioneers does not ship it (Voxy only where it has an official build) but leaves
  an instance's own Voxy or Roxy alone (`client::same_mod`).

## Renderer mod (separate repo NetheriteNinja10/Pioneers-MC-Mods, folder renderer/; local clone Desktop/PioneersMC-Mods)
- Release flow: build the jar there and publish release `renderer-<ver>` / `utility-<ver>` in that repo. Its workflow `pin-client.yml` (script `scripts/pin-client.py <tag>`) then updates `client-pins.json` in the mods repo, which the launcher reads on every launch (`client::targets`, validated, 10-minute cache, falls back to the built-in `src/client_pins.rs`). No launcher release is needed for a mod update. Third-party pins (Sodium etc.) are edited in `client-pins.json`; regenerate the built-in table's fallback at launcher releases (`pioneers-mc client-manifest` prints the built-in list as JSON; keep `client_pins.rs` in step with `client-pins.json`).
Fabric (Loom 1.19.4, Mojang mappings) client mod `pioneers_renderer`, MIT, written from scratch on top of Sodium. Milestones M1-M7 in the task brief; see git log for what is done.
- Build: `cd renderer; ./gradlew build` -> build/libs/pioneers-renderer-*.jar. Loom 1.19 needs Gradle 9.8+ AND a Java 25 JVM to run Gradle (`unset JAVA_HOME` so the default JDK 25 is used); the mod itself compiles to Java 21 via toolchain.
- Version pins live in renderer/gradle.properties (minecraft/loader/fabric api/sodium). Version-specific hooks are isolated in `compat/` and the two `Sodium*Mixin`s; shaders in assets/pioneers_renderer/shaders/.
- Dev run: `./gradlew runClient` (game dir renderer/run). Scripted test session with screenshots: `./gradlew runClient -Pautotest=autotest/colour.txt` (dev/AutoTest.java creates a superflat creative world, runs the script lines, screenshots land in run/screenshots, `quit` exits). `-Pdisable` sets -Dpioneers.renderer.disable=true for before/after comparisons.
- Sodium hooks: SodiumShaderLoaderMixin replaces `sodium:blocks/block_layer_opaque.{vsh,fsh}` with our terrain.{vsh,fsh}; SodiumChunkRendererMixin sets our uniforms/samplers (texture units 24+) after Sodium binds its program each pass.
- Config: config/pioneers_renderer/. Editor key: `.` (period).
- Reset the GL unpack state (pixel buffer, row length, skips) before any texture upload: `Far.upload` did not, and the
  AMD driver crashed under ZGC (1.21.11 renderer 0.10.0). The launcher gives Java 21+ games ZGC (`gc_args`), so a
  launcher release with it must come after a renderer release with that fix, and `client_pins.rs` must list it.
- Features and status table: renderer/README.md. Done and verified by screenshot on 1.21.1: M1-M6 (coloured light, entities/hand/dynamic, sky light, voxel-ray shadows, post pass, water, presets). M7: `renderer-1.21.11/` is a full copy (not shared sources; port fixes both ways). 26.x not done: shaders go through SPIR-V and Sodium 0.9 uses the game's GPU layer (26.4 defaults to Vulkan), so it needs a rewrite.
- Render scale + FSR 1.0 (`post/Upscaler`, shaders `fsr_easu/fsr_rcas`, `NOTICE-FSR.txt`) and frame reprojection (`post/TemporalFrames`, rotation only) exist in all four builds; hooks: `MinecraftMixin` (main target redirect), `RenderTargetMixin` (own viewport: 1.21.1's `renderLevel` clears `entityTarget`, which leaves a window-sized viewport), `GameRendererMixin`, `LevelRendererMixin`. `renderer-forge1201` has its own `dev/AutoTest` copy: add new steps there by hand.
- Edit gotcha: the copied color/*.java files have mixed CRLF/LF; normalise line endings before multi-line string replaces (single-line ones silently pass, multi-line ones silently do nothing without an assert).

## Beta 1.7.3 and Figura
- `beta-1.7.3/` in the mods repo is a one-off Babric backport (client, renderer, Figura-style avatar loader), built with
  Java 21 and released as `beta-<ver>`. It is frozen: it does not follow releases of the modern mods.
- The list names its build under loader `babric` so that older launchers ignore it; `client::listed_loader` maps b1.7.3 +
  Fabric to it, and `client::java_needed` raises that instance to Java 21.
- The Minecraft Launcher hand-off gives Babric one self-contained version (`official::babric_version`): inheriting from
  b1.7.3 would leave the game's old libraries beside Babric's.
- Figura: official Modrinth builds where they exist; on 1.21.11 an unofficial build of FiguraMC/Figura's 1.21.11 branch
  (release `figura-<ver>-mc1.21.11`, PolyForm Noncommercial: ship the licence and our patch with it).

## Utility mod and sync server (same mods repo)
- `utility/core/` is shared Java (menus, HUD, sync); adapters in `utility/` (1.21.1), `utility-1.21.11/`, `utility-26.3/`, `utility-26.4/`. A change to the `Game` or `Canvas` interface needs all four. Core key codes are GLFW's; the 26.x adapters translate from SDL's.
- Tests: `./gradlew runClient -Pautotest=autotest/<script>.txt` (the newer ports use `../utility/autotest/<script>.txt`). `sync-server/` (Cloudflare Worker): `node --test`; its limits must match `Sync.java`.
- Mojang's session server (hasJoined) refuses Cloudflare Workers (403 block page), so sync publishes are proved with the chat key pair (`Game.sign`, Worker `verify`, Mojang's certificate keys embedded). Account switchers (Essential's `setSession`) replace `Minecraft.user` while the game runs: read name/id/token fresh each time, never cache them. The custom trim colour is granted per account by the admin (`PUT /v1/admin/grants/<uuid>` with `ADMIN_KEY`, KV `g:<uuid>`); the Worker drops trim colours from accounts without a grant, and `Game.drawsTrimColours()` gates the groups menu button. A mixin whose descriptor is invalid makes the 26.x game render black (screenshots included): check the log for `Mixin apply ... failed`. Viewing others' cosmetics must never depend on publishing (GET needs no account); failed lookups retry after 30 s, backing off to 10 min.
- The `"voicechat"` entry point (`core/VoicePlugin`) is the only class that may name the Simple Voice Chat API: touching it
  from the mod's own start-up crashes the game without that mod.
- Rear view mirror: a second world pass in panoramic mode before the frame's own (1.21.x inside `GameRenderer.render`,
  26.x in `Minecraft.renderFrame`; test `autotest/mirror_new.txt`). Renderer passes must leave panoramic mode alone, and
  releasing GL buffers there leaves the window bound (`MirrorTargetMixin` covers renderers already released). The mod
  HUD registers below the player list, or the mirror hides it.
