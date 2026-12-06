package org.pioneers.luxvoxy.mixin;

import net.minecraft.client.renderer.ShaderInstance;
import org.pioneers.luxvoxy.color.ColorLighting;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Unique;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

@Mixin(ShaderInstance.class)
public abstract class ShaderInstanceMixin {
    @Unique
    private int luxvoxy$program;

    @Inject(method = "apply", at = @At("TAIL"))
    private void luxvoxy$bindColorLight(CallbackInfo ci) {
        int program = ((ShaderInstance) (Object) this).getId();
        // Veil swaps in recompiled programs, which need their uniforms looked up again
        if (program != luxvoxy$program) {
            ColorLighting.forget(program);
            luxvoxy$program = program;
        }
        ColorLighting.apply(program);
    }
}
