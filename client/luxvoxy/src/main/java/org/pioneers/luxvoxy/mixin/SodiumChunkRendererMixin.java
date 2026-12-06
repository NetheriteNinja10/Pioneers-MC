package org.pioneers.luxvoxy.mixin;

import org.lwjgl.opengl.GL11;
import org.lwjgl.opengl.GL20;
import org.pioneers.luxvoxy.color.ColorLighting;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Pseudo;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

@Pseudo
@Mixin(targets = "net.caffeinemc.mods.sodium.client.render.chunk.ShaderChunkRenderer", remap = false)
public abstract class SodiumChunkRendererMixin {
    @Inject(method = "begin", at = @At("TAIL"), remap = false)
    private void luxvoxy$bindColorLight(CallbackInfo ci) {
        ColorLighting.apply(GL11.glGetInteger(GL20.GL_CURRENT_PROGRAM));
    }
}
