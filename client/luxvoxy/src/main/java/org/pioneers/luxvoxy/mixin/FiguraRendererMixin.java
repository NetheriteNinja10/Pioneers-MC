package org.pioneers.luxvoxy.mixin;

import com.llamalad7.mixinextras.injector.ModifyExpressionValue;
import org.objectweb.asm.Opcodes;
import org.pioneers.luxvoxy.ExtraPass;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Pseudo;
import org.spongepowered.asm.mixin.injection.At;

/**
 * Stops an extra pass overwriting what {@code part:partToWorldMatrix()} returns, which physics scripts read, so
 * they only ever see where the real draw put each part.
 */
@Pseudo
@Mixin(targets = "org.figuramc.figura.model.rendering.ImmediateAvatarRenderer", remap = false)
public abstract class FiguraRendererMixin {
    @ModifyExpressionValue(method = "renderPart", at = @At(value = "FIELD", opcode = Opcodes.GETFIELD,
            target = "Lorg/figuramc/figura/model/rendering/ImmediateAvatarRenderer;allowMatrixUpdate:Z"))
    private boolean luxvoxy$keepMatrices(boolean allowed) {
        return allowed && !ExtraPass.active();
    }
}
