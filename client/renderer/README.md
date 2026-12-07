# Pioneers Renderer

Client-side Fabric mod (`pioneers_renderer`, MIT) for Minecraft 1.21.1 that adds lighting and post effects on top of
[Sodium](https://modrinth.com/mod/sodium). Written from scratch for Pioneers MC; no code, shaders or algorithms are taken
from Luxium or any other shader mod.

Settings: `,` opens the renderer settings, `.` opens the light colour editor. Config lives in
`config/pioneers_renderer/` (`renderer.json` for features and quality, the other files for light colours).

## What it does

| Feature | How | Status |
| --- | --- | --- |
| Coloured block light on terrain | Per-section flood fill off-thread into a ring-buffered 3D texture; Sodium terrain fragment shader recolours the light map's block part | verified, M1 |
| Entities, items, item frames, particles, hand | Vanilla core vertex shaders are patched at load so their light map fetch goes through the same volumes | verified, M2 (particles: patched, not separately screenshotted) |
| Dynamic lights (held items, dropped items, burning mobs, ...) | Second small volume rebuilt every frame around the camera | verified, M2 |
| Light through stained glass | Flood carries a tint; sunlight rays also pick up the glass colour | verified, M2/M5 |
| Light colour editor, presets, auto-detect colour from texture | Ported from the earlier NeoForge mod | ported, opens in game (screenshot); picking and saving colours not re-tested in depth |
| Sky light by time of day, weather, dimension | `SkyState` tints the sky part of the light map; neutral where there is no sky | verified, M3 |
| Sun and moon shadows | Rays marched through a per-block shade volume (leaves partial, glass tinted) plus entity bounding boxes; 1-4 rays per pixel for soft edges | verified, M3 |
| Haze, bloom, god rays, lens flare, tone mapping, grading | One post pass between world and interface | verified, M4 |
| Water | Ripple normals, fresnel sky reflection, sun/moon glints | verified, M5 (no refraction, no screen-space reflection of terrain) |
| Quality presets (Low/Medium/High/Ultra) and per-feature toggles | `RenderConfig`, settings screen | verified, M6 |

### Differences from what was asked

* **Shadows are ray-marched through a voxel volume, not cascaded shadow maps.** Sodium builds chunk meshes for the
  camera only, so redrawing terrain from the light's view would mean replaying Sodium's internals. Voxel rays give hard
  or softened (multi-ray) shadows with block-accurate edges and cost nothing per chunk, but are not a general shadow map:
  only full blocks and leaves cast, non-cubic shapes (slabs, fences, plants) do not.
* Water has no refraction and no reflection of terrain (it would need the opaque scene copied mid-frame inside Sodium).
* Not ported yet: 1.21.11 and 26.3 (M7). Their rendering code changed enough that the shader patching and the post pass
  need a rewrite, not a rename; see the hand-over note in the repo's session notes.

## Compatibility

* **Sodium 0.8.13**: terrain shaders are swapped through `ShaderLoader.getShaderSource`; uniforms are set after
  `ShaderChunkRenderer.begin`. Only those two Sodium classes (and `GlProgram.delete`) are touched.
* **Figura**: the renderer never draws entities a second time (no shadow-map or reflection pass), so avatar scripts are
  not re-run. The earlier NeoForge mod needed Figura mixins only because Luxium did extra entity passes.
* **Entity Culling**: shadow casters come from `ClientLevel.entitiesForRendering()`, so culled entities are simply not
  casters. Not run in the Loom dev client (its bundled libraries do not load there); needs a check in a real instance.
* **Lithium, FerriteCore**: run together with the renderer in the dev client (screenshot in `docs/screenshots`).

## Build and test

```
cd client/renderer
unset JAVA_HOME        # Loom 1.19 needs Gradle 9.8 and a Java 25 JVM to run; the mod compiles for Java 21
./gradlew build        # build/libs/pioneers-renderer-0.1.0+mc1.21.1.jar
./gradlew runClient -Pautotest=autotest/colour.txt   # scripted session with screenshots in run/screenshots
```

Scripts in `autotest/` create a superflat world, run commands, and take screenshots (`dev/AutoTest.java`). `-Pdisable`
turns the renderer off for before/after comparisons. `docs/screenshots/` holds the evidence for each milestone.

## Performance (one number, one machine)

Plain scene, RX 9070 XT, vsync off, frames per second: Sodium alone ~3000-3500; Low 1942; Medium 1678; High 1294;
Ultra 718. That is roughly 0.3 ms per frame at Medium on a fast GPU. It says nothing yet about low-end GPUs: the
shadow rays and the post pass are the parts that scale with resolution, so Low turns bloom, god rays, flare and entity
shadows off and shortens shadow rays to 24 blocks.
