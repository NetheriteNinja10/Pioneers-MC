package org.pioneers.renderer.mixin;

import net.minecraft.client.Camera;
import net.minecraft.client.DeltaTracker;
import net.minecraft.client.renderer.GameRenderer;
import net.minecraft.client.renderer.LevelRenderer;
import net.minecraft.client.renderer.LightTexture;
import org.joml.Matrix4f;
import org.pioneers.renderer.color.ColorLighting;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

@Mixin(LevelRenderer.class)
public abstract class LevelRendererMixin {
    @Inject(method = "renderLevel", at = @At("HEAD"))
    private void pioneers$frameStart(DeltaTracker delta, boolean outline, Camera camera, GameRenderer renderer,
            LightTexture lightTexture, Matrix4f frustum, Matrix4f projection, CallbackInfo ci) {
        org.pioneers.renderer.post.PostProcessor.setProjection(projection);
        ColorLighting.frameStart(camera, delta.getGameTimeDeltaPartialTick(false));
    }

    @Inject(method = "renderLevel", at = @At("RETURN"))
    private void pioneers$frameEnd(CallbackInfo ci) {
        ColorLighting.frameEnd();
    }
}
