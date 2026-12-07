package org.pioneers.renderer.color;

import it.unimi.dsi.fastutil.ints.Int2ObjectOpenHashMap;
import net.minecraft.client.Camera;
import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.core.BlockPos;
import net.minecraft.core.SectionPos;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.Vec3;
import org.joml.Matrix3f;
import org.joml.Quaternionf;
import org.lwjgl.opengl.GL20;
import org.lwjgl.opengl.GL30;
import org.lwjgl.opengl.GL33;
import org.lwjgl.opengl.GL45;
import org.pioneers.renderer.PioneersRenderer;
import org.pioneers.renderer.RenderConfig;
import org.pioneers.renderer.sky.SkyState;

/**
 * Owns the light volumes and hands them to every patched shader program. Render thread only.
 * With nothing to show, the programs get a mode of zero and shade exactly as before.
 */
public final class ColorLighting {
    /** Above anything Minecraft's state tracker or Sodium binds (Sodium uses 0 and 2). */
    private static final int FIRST_UNIT = 24;

    private static final class Program {
        int mode, staticOffset, dynamicOffset, range, strength, viewInverse, skyTint, sunDirection, shadowRays, casters, casterCount, water, waterConfig, skyColor;
        int[] samplers;
    }

    private static final Program UNPATCHED = new Program();
    private static final Int2ObjectOpenHashMap<Program> PROGRAMS = new Int2ObjectOpenHashMap<>();

    private static Cells cells = new Cells();
    private static StaticVolume fixedLight;
    private static DynamicVolume movingLight;
    private static ClientLevel level;

    private static boolean inWorld;
    private static boolean inHand;
    private static boolean active;
    private static Vec3 camera = Vec3.ZERO;
    /** Camera orientation: view space to world space, for geometry that is drawn in view space (the hand). */
    private static final float[] VIEW_TO_WORLD = new float[9];

    private ColorLighting() {
    }

    private static boolean wanted() {
        return !PioneersRenderer.DISABLED && ColorConfig.settings.enabled && Texture3d.supported();
    }

    /** Before the level is drawn. */
    public static void frameStart(Camera viewCamera, float partialTick) {
        Vec3 cameraPosition = viewCamera.getPosition();
        Quaternionf rotation = viewCamera.rotation();
        Camera cameraObject = viewCamera;
        inWorld = true;
        active = false;
        ClientLevel current = Minecraft.getInstance().level;
        if (current != level) {
            close();
            level = current;
        }
        if (current == null || !wanted()) {
            if (fixedLight != null) close();
            return;
        }
        camera = cameraPosition;
        SkyState.update(current, cameraPosition, partialTick);
        new Matrix3f().rotation(rotation).get(VIEW_TO_WORLD);
        int range = ColorConfig.settings.rangeChunks;
        if (fixedLight != null && fixedLight.sectionsWide != range * 2) close();
        if (fixedLight == null) {
            level = current;
            fixedLight = new StaticVolume(cells, range);
            movingLight = new DynamicVolume(cells, fixedLight::snapshot);
        }
        fixedLight.follow(SectionPos.posToSectionCoord(camera.x), SectionPos.posToSectionCoord(camera.y),
                SectionPos.posToSectionCoord(camera.z));
        fixedLight.takeSnapshots(current, 2_000_000L);
        fixedLight.upload();
        movingLight.frame(current, camera, partialTick, ColorConfig.settings.movingLights);
        RenderConfig.Data config = RenderConfig.settings;
        Casters.update(current, cameraObject, partialTick, config.shadowDistance,
                config.shadows && config.entityShadows && SkyState.hasSky && SkyState.strength > 0.01f);

        bind(FIRST_UNIT, fixedLight.light.id);
        bind(FIRST_UNIT + 1, movingLight.texture.id);
        bind(FIRST_UNIT + 2, fixedLight.filter.id);
        bind(FIRST_UNIT + 3, fixedLight.coarse.id);
        bind(FIRST_UNIT + 4, fixedLight.shade.id);
        active = true;
    }

    public static void frameEnd() {
        inWorld = false;
    }

    public static void handStart() {
        inHand = true;
    }

    public static void handEnd() {
        inHand = false;
    }

    private static void bind(int unit, int texture) {
        GL33.glBindSampler(unit, 0);
        GL45.glBindTextureUnit(unit, texture);
    }

    /**
     * Called with the program bound. Uploads every time: in a large pack something else writes over these
     * values between two draws of one frame. Samplers must be set even when off, or they would clash on unit 0.
     */
    public static void apply(int program) {
        Program known = PROGRAMS.get(program);
        if (known == null) {
            known = inspect(program);
            PROGRAMS.put(program, known);
        }
        if (known == UNPATCHED) return;
        for (int i = 0; i < known.samplers.length; i++) {
            if (known.samplers[i] >= 0) GL20.glUniform1i(known.samplers[i], FIRST_UNIT + i);
        }
        if (!active || !(inWorld || inHand)) {
            GL30.glUniform4i(known.mode, 0, 0, 0, 0);
            return;
        }
        GL30.glUniform4i(known.mode, 1, 0, inHand ? 1 : 0, 0);

        int width = fixedLight.light.width, height = fixedLight.light.height;
        if (known.staticOffset >= 0) {
            GL20.glUniform3f(known.staticOffset, (float) wrap(camera.x, width), (float) wrap(camera.y, height),
                    (float) wrap(camera.z, width));
        }
        if (known.dynamicOffset >= 0) {
            GL20.glUniform3f(known.dynamicOffset, (float) (camera.x - movingLight.originX),
                    (float) (camera.y - movingLight.originY), (float) (camera.z - movingLight.originZ));
        }
        if (known.range >= 0) {
            // end inside the loaded chunks, so distant terrain drawn by Voxy meets plain light
            float loaded = Minecraft.getInstance().options.getEffectiveRenderDistance() * 16 - 16;
            float reach = Math.max(32, Math.min(fixedLight.reachXz(), loaded));
            GL20.glUniform4f(known.range, reach - 16, reach, fixedLight.reachY() - 12, fixedLight.reachY());
        }
        if (known.strength >= 0) GL20.glUniform1f(known.strength, ColorConfig.settings.strength);
        if (known.viewInverse >= 0) GL20.glUniformMatrix3fv(known.viewInverse, false, VIEW_TO_WORLD);
        RenderConfig.Data config = RenderConfig.settings;
        boolean shadows = config.shadows && SkyState.hasSky && SkyState.strength > 0.01f;
        if (known.skyTint >= 0) {
            GL20.glUniform4f(known.skyTint, SkyState.TINT[0], SkyState.TINT[1], SkyState.TINT[2],
                    shadows ? config.shadowStrength * SkyState.strength : 0);
        }
        if (known.sunDirection >= 0) {
            float distance = Math.min(config.shadowDistance, Math.min(fixedLight.reachXz(), fixedLight.reachY()));
            GL20.glUniform4f(known.sunDirection, SkyState.LIGHT_DIRECTION[0], SkyState.LIGHT_DIRECTION[1],
                    SkyState.LIGHT_DIRECTION[2], distance);
        }
        if (known.water >= 0) GL20.glUniform4fv(known.water, waterUv());
        if (known.waterConfig >= 0) {
            GL20.glUniform4f(known.waterConfig, config.water ? 1 : 0, (float) (System.nanoTime() / 1.0e9 % 4000.0),
                    config.waterStrength, 0);
        }
        if (known.skyColor >= 0) GL20.glUniform3f(known.skyColor, SkyState.SKY_COLOR[0], SkyState.SKY_COLOR[1], SkyState.SKY_COLOR[2]);
        if (known.shadowRays >= 0) GL20.glUniform1i(known.shadowRays, config.shadowRays);
        if (known.casterCount >= 0) GL20.glUniform1i(known.casterCount, shadows ? Casters.count : 0);
        if (known.casters >= 0 && shadows && Casters.count > 0) {
            GL20.glUniform4fv(known.casters, java.util.Arrays.copyOf(Casters.BOXES, Casters.count * 8));
        }
    }

    private static float[] waterBounds;

    /** Where the still and flowing water sprites sit in the block atlas, so the shader can tell water apart. */
    private static float[] waterUv() {
        if (waterBounds == null) {
            var atlas = Minecraft.getInstance().getModelManager()
                    .getAtlas(net.minecraft.world.inventory.InventoryMenu.BLOCK_ATLAS);
            waterBounds = new float[8];
            String[] names = {"block/water_still", "block/water_flow"};
            for (int i = 0; i < 2; i++) {
                var sprite = atlas.getSprite(net.minecraft.resources.ResourceLocation.withDefaultNamespace(names[i]));
                waterBounds[i * 4] = sprite.getU0();
                waterBounds[i * 4 + 1] = sprite.getV0();
                waterBounds[i * 4 + 2] = sprite.getU1();
                waterBounds[i * 4 + 3] = sprite.getV1();
            }
        }
        return waterBounds;
    }

    private static double wrap(double value, int size) {
        double rest = value % size;
        return rest < 0 ? rest + size : rest;
    }

    private static Program inspect(int program) {
        int mode = GL20.glGetUniformLocation(program, "pr_mode");
        if (mode < 0) return UNPATCHED;
        Program found = new Program();
        found.mode = mode;
        found.samplers = new int[] {
                GL20.glGetUniformLocation(program, "pr_static"),
                GL20.glGetUniformLocation(program, "pr_dynamic"),
                GL20.glGetUniformLocation(program, "pr_filter"),
                GL20.glGetUniformLocation(program, "pr_coarse"),
                GL20.glGetUniformLocation(program, "pr_shade"),
        };
        found.staticOffset = GL20.glGetUniformLocation(program, "pr_staticOffset");
        found.dynamicOffset = GL20.glGetUniformLocation(program, "pr_dynamicOffset");
        found.range = GL20.glGetUniformLocation(program, "pr_range");
        found.strength = GL20.glGetUniformLocation(program, "pr_strength");
        found.viewInverse = GL20.glGetUniformLocation(program, "pr_viewToWorld");
        found.skyTint = GL20.glGetUniformLocation(program, "pr_skyTint");
        found.sunDirection = GL20.glGetUniformLocation(program, "pr_sunDir");
        found.shadowRays = GL20.glGetUniformLocation(program, "pr_shadowRays");
        found.water = GL20.glGetUniformLocation(program, "pr_water");
        found.waterConfig = GL20.glGetUniformLocation(program, "pr_waterCfg");
        found.skyColor = GL20.glGetUniformLocation(program, "pr_skyColor");
        found.casters = GL20.glGetUniformLocation(program, "pr_casters");
        found.casterCount = GL20.glGetUniformLocation(program, "pr_casterCount");
        return found;
    }

    /** A shader was compiled: program names may be reused. */
    public static void programsChanged() {
        PROGRAMS.clear();
    }

    /** A shader swapped its program: the number may have meant something else before. */
    public static void forget(int program) {
        PROGRAMS.remove(program);
    }

    public static void blockChanged(net.minecraft.world.level.Level where, BlockPos pos, BlockState before,
            BlockState after) {
        if (fixedLight != null && where == level && cells.index(before) != cells.index(after)) {
            fixedLight.changed(SectionPos.asLong(pos));
        }
    }

    public static void chunkLoaded(ClientLevel where, int x, int z) {
        if (fixedLight != null && where == level) fixedLight.chunkLoaded(where, x, z);
    }

    /** The colours or levels changed. */
    public static void refresh() {
        waterBounds = null;
        LightProps.invalidate();
        cells.forgetStates();
        if (fixedLight != null) fixedLight.refresh();
    }

    public static void close() {
        if (fixedLight == null && level == null) return;
        if (fixedLight != null) {
            movingLight.close();
            fixedLight.close();
            fixedLight = null;
            movingLight = null;
        }
        cells = new Cells();
        level = null;
        active = false;
    }

    public static String status() {
        if (fixedLight == null) return "off";
        return "sections pending " + fixedLight.pending() + ", moving lights " + movingLight.lightCount();
    }

    public static boolean idle() {
        return fixedLight != null && fixedLight.pending() == 0;
    }
}
