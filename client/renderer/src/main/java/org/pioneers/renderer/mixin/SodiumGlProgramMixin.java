package org.pioneers.renderer.mixin;

import net.caffeinemc.mods.sodium.client.gl.GlObject;
import org.pioneers.renderer.color.ColorLighting;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Program names get reused after Sodium recompiles its shaders, so forget what we learnt about a deleted one. */
@Mixin(targets = "net.caffeinemc.mods.sodium.client.gl.shader.GlProgram", remap = false)
public abstract class SodiumGlProgramMixin extends GlObject {
    @Inject(method = "delete", at = @At("HEAD"), remap = false)
    private void pioneers$delete(CallbackInfo ci) {
        ColorLighting.forget(handle());
    }
}
