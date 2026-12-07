package org.pioneers.renderer.mixin;

import com.llamalad7.mixinextras.injector.ModifyExpressionValue;
import com.mojang.blaze3d.shaders.Program;
import org.pioneers.renderer.compat.CoreShaders;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;

@Mixin(Program.class)
public abstract class ProgramMixin {
    @ModifyExpressionValue(method = "compileShaderInternal", at = @At(value = "INVOKE",
            target = "Lorg/apache/commons/io/IOUtils;toString(Ljava/io/InputStream;Ljava/nio/charset/Charset;)Ljava/lang/String;", remap = false))
    private static String pioneers$patch(String source, Program.Type type, String name) {
        return type == Program.Type.VERTEX && source != null ? CoreShaders.patch(name, source) : source;
    }
}
