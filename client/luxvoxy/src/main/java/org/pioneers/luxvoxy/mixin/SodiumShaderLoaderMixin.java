package org.pioneers.luxvoxy.mixin;

import org.pioneers.luxvoxy.color.ColorLighting;
import org.pioneers.luxvoxy.color.ShaderPatches;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Pseudo;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.ModifyArg;

/** Edits terrain sources on their way to the parser, after Luxium has swapped in its own. */
@Pseudo
@Mixin(targets = "net.caffeinemc.mods.sodium.client.gl.shader.ShaderLoader", remap = false)
public abstract class SodiumShaderLoaderMixin {
    @ModifyArg(method = "loadShader", remap = false, index = 0, at = @At(value = "INVOKE", remap = false,
            target = "Lnet/caffeinemc/mods/sodium/client/gl/shader/ShaderParser;parseShader(Ljava/lang/String;Lnet/caffeinemc/mods/sodium/client/gl/shader/ShaderConstants;)Lnet/caffeinemc/mods/sodium/client/gl/shader/ShaderParser$ParsedShader;"))
    private static String luxvoxy$colorTerrain(String source) {
        ColorLighting.programsChanged();
        return ShaderPatches.sodium(source);
    }
}
