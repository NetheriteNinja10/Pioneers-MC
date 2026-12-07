package org.pioneers.renderer.mixin;

import com.mojang.blaze3d.pipeline.RenderTarget;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.gen.Accessor;

@Mixin(RenderTarget.class)
public interface RenderTargetAccessor {
    /** The depth attachment, which is a texture. */
    @Accessor("depthBufferId")
    int pioneers$depthTexture();
}
