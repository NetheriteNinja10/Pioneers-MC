package org.pioneers.renderer.mixin;

import net.minecraft.resources.ResourceLocation;
import org.pioneers.renderer.compat.SodiumShaders;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

/** Swaps Sodium's terrain shaders for ours, which keep its vertex format and includes. */
@Mixin(targets = "net.caffeinemc.mods.sodium.client.gl.shader.ShaderLoader", remap = false)
public abstract class SodiumShaderLoaderMixin {
    @Inject(method = "getShaderSource", at = @At("HEAD"), cancellable = true, remap = false)
    private static void pioneers$source(ResourceLocation id, CallbackInfoReturnable<String> cir) {
        String ours = SodiumShaders.replacement(id);
        if (ours != null) cir.setReturnValue(ours);
    }
}
