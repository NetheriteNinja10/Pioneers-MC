package org.pioneers.luxvoxy;

import com.mojang.blaze3d.systems.RenderSystem;

/**
 * Marks the times Luxium draws entities a second time: for sun and moon shadows, lamp shadows and reflections.
 *
 * <p>Figura cannot tell these draws from the real one, so it ran avatar scripts again for each of them. Physics that
 * steps once per render (chest, tail and ear bones) then stepped twice a frame in third person, and in first person
 * with the paper doll was fed the shadow's position and the paper doll's in turn. During an extra pass the avatar is
 * only drawn, in the pose it already has.
 */
public final class ExtraPass {
    /** For the before/after test only. */
    private static final boolean OFF = Boolean.getBoolean("luxvoxy.noPassGuard");
    private static int depth;

    private ExtraPass() {
    }

    public static void enter() {
        depth++;
    }

    public static void leave() {
        depth--;
    }

    public static boolean active() {
        return depth > 0 && !OFF && RenderSystem.isOnRenderThread();
    }
}
