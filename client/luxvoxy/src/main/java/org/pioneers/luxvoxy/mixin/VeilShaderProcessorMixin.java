package org.pioneers.luxvoxy.mixin;

import com.llamalad7.mixinextras.sugar.Local;
import java.util.List;
import net.minecraft.resources.ResourceLocation;
import org.pioneers.luxvoxy.color.ShaderPatches;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Pseudo;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

/**
 * Veil, which comes inside Sable, compiles its own copies of the vanilla shaders and never passes
 * through {@link ProgramMixin}, so held blocks, dropped items and particles need the patch here as well.
 */
@Pseudo
@Mixin(targets = "foundry.veil.impl.client.render.shader.processor.VanillaShaderProcessor", remap = false)
public abstract class VeilShaderProcessorMixin {
    @Inject(method = "modify", at = @At("RETURN"), cancellable = true, require = 0)
    private static void luxvoxy$colorEntities(CallbackInfoReturnable<String> cir,
            @Local(argsOnly = true) ResourceLocation file, @Local(argsOnly = true, ordinal = 1) int type) {
        String source = cir.getReturnValue();
        if (type != 0x8B31 || file == null || source == null) return; // vertex shaders only
        // the file rather than the shader instance, so that several instances sharing it all match
        String name = file.getPath().replaceFirst("^shaders/core/", "").replaceFirst("[.]vsh$", "");
        if (!file.getNamespace().equals("minecraft")) name = file.getNamespace() + ":" + name;
        cir.setReturnValue(String.join("", ShaderPatches.core(name, List.of(source))));
    }
}
