package org.pioneers.renderer.mixin;

import net.minecraft.client.renderer.ShaderInstance;
import org.pioneers.renderer.color.ColorLighting;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

@Mixin(ShaderInstance.class)
public abstract class ShaderInstanceMixin {
    @Inject(method = "apply", at = @At("RETURN"))
    private void pioneers$apply(CallbackInfo ci) {
        ColorLighting.apply(((ShaderInstance) (Object) this).getId());
    }

    @Inject(method = "close", at = @At("HEAD"))
    private void pioneers$close(CallbackInfo ci) {
        ColorLighting.forget(((ShaderInstance) (Object) this).getId());
    }
}
