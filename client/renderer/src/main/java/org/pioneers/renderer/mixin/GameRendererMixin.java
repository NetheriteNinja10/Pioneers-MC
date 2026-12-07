package org.pioneers.renderer.mixin;

import net.minecraft.client.DeltaTracker;
import net.minecraft.client.Minecraft;
import net.minecraft.client.renderer.GameRenderer;
import org.pioneers.renderer.post.PostProcessor;
import org.pioneers.renderer.color.ColorLighting;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

@Mixin(GameRenderer.class)
public abstract class GameRendererMixin {
    @Inject(method = "renderItemInHand", at = @At("HEAD"))
    private void pioneers$handStart(CallbackInfo ci) {
        ColorLighting.handStart();
    }

    @Inject(method = "renderItemInHand", at = @At("RETURN"))
    private void pioneers$handEnd(CallbackInfo ci) {
        ColorLighting.handEnd();
    }

    /** After the world and the hand, before the interface. */
    @Inject(method = "renderLevel", at = @At("RETURN"))
    private void pioneers$post(DeltaTracker delta, CallbackInfo ci) {
        Minecraft minecraft = Minecraft.getInstance();
        PostProcessor.render(minecraft, minecraft.gameRenderer.getMainCamera());
    }
}
