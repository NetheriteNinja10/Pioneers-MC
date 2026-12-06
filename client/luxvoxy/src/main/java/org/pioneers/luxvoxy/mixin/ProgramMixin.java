package org.pioneers.luxvoxy.mixin;

import com.llamalad7.mixinextras.sugar.Local;
import com.mojang.blaze3d.shaders.Program;
import java.util.List;
import org.pioneers.luxvoxy.color.ColorLighting;
import org.pioneers.luxvoxy.color.ShaderPatches;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.ModifyArg;

@Mixin(Program.class)
public abstract class ProgramMixin {
    @ModifyArg(method = "compileShaderInternal", index = 1, at = @At(value = "INVOKE",
            target = "Lcom/mojang/blaze3d/platform/GlStateManager;glShaderSource(ILjava/util/List;)V"))
    private static List<String> luxvoxy$colorEntities(List<String> lines, @Local(argsOnly = true) Program.Type type,
            @Local(argsOnly = true, ordinal = 0) String name) {
        ColorLighting.programsChanged();
        return type == Program.Type.VERTEX ? ShaderPatches.core(name, lines) : lines;
    }
}
