package org.pioneers.luxvoxy.mixin;

import net.minecraft.client.renderer.GameRenderer;
import org.pioneers.luxvoxy.color.ColorLighting;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

@Mixin(GameRenderer.class)
public abstract class GameRendererMixin {
    @Inject(method = "renderItemInHand", at = @At("HEAD"))
    private void luxvoxy$handStart(CallbackInfo ci) {
        ColorLighting.handStart();
    }

    @Inject(method = "renderItemInHand", at = @At("RETURN"))
    private void luxvoxy$handEnd(CallbackInfo ci) {
        ColorLighting.handEnd();
    }
}
