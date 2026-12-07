package org.pioneers.renderer.sky;

import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.util.Mth;
import org.pioneers.renderer.RenderConfig;

/**
 * What the sky is doing this frame, as numbers the shaders can use: the colour of sky light by time of day and
 * weather, and the direction and strength of the main light (the sun by day, the moon by night).
 * Dimensions without a sky get a neutral tint and no shadows.
 */
public final class SkyState {
    /** Multiplier for the sky part of the light map. */
    public static final float[] TINT = {1, 1, 1};
    /** Unit vector towards the main light. */
    public static final float[] LIGHT_DIRECTION = {0, 1, 0};
    /** 0 to 1: how much direct light the main light gives right now. */
    public static float strength;
    /** Sun elevation, -1 to 1, for effects that follow the sun. */
    public static float sunHeight;
    public static boolean hasSky;
    /** The colour of the sky overhead, for reflections. */
    public static final float[] SKY_COLOR = {0.5f, 0.7f, 1f};

    private static final float[] NOON = {1.00f, 0.98f, 0.93f};
    private static final float[] HORIZON = {1.00f, 0.62f, 0.38f};
    private static final float[] MOON = {0.62f, 0.74f, 1.00f};

    private SkyState() {
    }

    public static void update(ClientLevel level, net.minecraft.world.phys.Vec3 camera, float partialTick) {
        net.minecraft.world.phys.Vec3 overhead = level.getSkyColor(camera, partialTick);
        SKY_COLOR[0] = (float) overhead.x;
        SKY_COLOR[1] = (float) overhead.y;
        SKY_COLOR[2] = (float) overhead.z;
        hasSky = level.dimensionType().hasSkyLight() && !level.dimensionType().hasFixedTime();
        TINT[0] = TINT[1] = TINT[2] = 1;
        strength = 0;
        if (!hasSky) return;
        double angle = level.getTimeOfDay(partialTick) * Math.PI * 2;
        float sx = (float) -Math.sin(angle), sy = (float) Math.cos(angle);
        sunHeight = sy;
        // sun by day, moon by night, blended through dusk and dawn
        float day = (float) Mth.smoothstep(Mth.clamp((sy + 0.06f) / 0.26f, 0, 1));
        float dx = Mth.lerp(day, -sx, sx), dy = Mth.lerp(day, -sy, sy);
        float length = Mth.sqrt(dx * dx + dy * dy);
        LIGHT_DIRECTION[0] = dx / length;
        LIGHT_DIRECTION[1] = dy / length;
        LIGHT_DIRECTION[2] = 0;

        float low = 1 - (float) Mth.smoothstep(Mth.clamp(sy / 0.4f, 0, 1));
        float rain = level.getRainLevel(partialTick), storm = level.getThunderLevel(partialTick);
        float cloud = Math.max(rain, storm * 0.7f);
        float moon = 0.35f * level.getMoonBrightness();
        strength = Mth.lerp(day, moon, 1) * (1 - cloud * 0.85f);
        if (!RenderConfig.settings.skyLight) return;
        for (int i = 0; i < 3; i++) {
            float sun = Mth.lerp(low, NOON[i], HORIZON[i]);
            float colour = Mth.lerp(day, MOON[i], sun);
            float grey = (NOON[0] + NOON[1] + NOON[2]) / 3 * (0.9f - 0.2f * storm);
            TINT[i] = Mth.lerp(cloud * 0.6f, colour, grey);
        }
    }
}
