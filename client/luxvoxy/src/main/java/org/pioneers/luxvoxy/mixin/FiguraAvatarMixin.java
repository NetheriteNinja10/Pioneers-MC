package org.pioneers.luxvoxy.mixin;

import org.pioneers.luxvoxy.ExtraPass;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Pseudo;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

/** Every avatar script call goes through {@code run}: none happen while Luxium draws an extra pass. */
@Pseudo
@Mixin(targets = "org.figuramc.figura.avatar.Avatar", remap = false)
public abstract class FiguraAvatarMixin {
    @Inject(method = "run", at = @At("HEAD"), cancellable = true)
    private void luxvoxy$noScriptsInExtraPass(CallbackInfoReturnable<Object> cir) {
        if (ExtraPass.active()) cir.setReturnValue(null);
    }
}
