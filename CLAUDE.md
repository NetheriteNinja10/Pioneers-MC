# Pioneers MC
Go (stdlib only) Minecraft launcher: local web UI + CLI. Module `pioneers-mc`.
Build: `go build -o pmc.exe ./cmd/pioneers-mc`; test: `go test ./...`. Isolate data with `PIONEERS_HOME=<dir>`.
Go is installed at %LOCALAPPDATA%\Programs\go\bin (user PATH).

## Pending
- Release: merge, then `git tag v0.1.0 && git push origin v0.1.0` (workflow publishes). Remote: NetheriteNinja10/Pioneers-MC.
- Real EULA text for eula/EULA.txt (placeholder now).
- Microsoft sign-in not implemented (offline mode only); needs Azure client ID from owner.

## Gotchas
- Inheriting profiles need versions/<id>/<id>.jar hard-linked to the vanilla jar (NeoForge -DignoreList).
- Old Forge 1.8.9: no headless installer; apply install_profile.json directly (installLegacyProfile).
- Drop asm-all when modern asm present (Babric b1.7.3).
- Natives-only libs (natives map, no downloads) have no plain jar.
- Forge 1.8.9 versions carry a -1.8.9 suffix; NeoForge maps 1.21.1 -> 21.1., 26.3 -> 26.3.
- Game process must set WaitDelay or Stop can hang.
- Task API returns `lines: []`, never null; UI poller discards stale responses on task change.
- `pioneers-mc ui` skips the terminal EULA prompt (window shows its own).

## Renderer mod (separate repo NetheriteNinja10/Pioneers-MC-Mods, folder renderer/; local clone Desktop/PioneersMC-Mods)
- Release flow: build the jar there, publish release `renderer-<ver>` in that repo, then pin its URL + SHA-1 in internal/client/client.go.
Fabric (Loom 1.19.4, Mojang mappings) client mod `pioneers_renderer`, MIT, written from scratch on top of Sodium. Milestones M1-M7 in the task brief; see git log for what is done.
- Build: `cd renderer; ./gradlew build` -> build/libs/pioneers-renderer-*.jar. Loom 1.19 needs Gradle 9.8+ AND a Java 25 JVM to run Gradle (`unset JAVA_HOME` so the default JDK 25 is used); the mod itself compiles to Java 21 via toolchain.
- Version pins live in renderer/gradle.properties (minecraft/loader/fabric api/sodium). Version-specific hooks are isolated in `compat/` and the two `Sodium*Mixin`s; shaders in assets/pioneers_renderer/shaders/.
- Dev run: `./gradlew runClient` (game dir renderer/run). Scripted test session with screenshots: `./gradlew runClient -Pautotest=autotest/colour.txt` (dev/AutoTest.java creates a superflat creative world, runs the script lines, screenshots land in run/screenshots, `quit` exits). `-Pdisable` sets -Dpioneers.renderer.disable=true for before/after comparisons.
- Sodium hooks: SodiumShaderLoaderMixin replaces `sodium:blocks/block_layer_opaque.{vsh,fsh}` with our terrain.{vsh,fsh}; SodiumChunkRendererMixin sets our uniforms/samplers (texture units 24+) after Sodium binds its program each pass.
- Config: config/pioneers_renderer/. Editor key: `.` (period).
- Features and status table: renderer/README.md. Done and verified by screenshot on 1.21.1: M1-M6 (coloured light, entities/hand/dynamic, sky light, voxel-ray shadows, post pass, water, presets). NOT done: M7 (ports to 1.21.11 / 26.3).
- Edit gotcha: the copied color/*.java files have mixed CRLF/LF; normalise line endings before multi-line string replaces (single-line ones silently pass, multi-line ones silently do nothing without an assert).
- Not in client.go yet: the jar needs a public download URL + SHA-1 first (TODO comment in Targets).
