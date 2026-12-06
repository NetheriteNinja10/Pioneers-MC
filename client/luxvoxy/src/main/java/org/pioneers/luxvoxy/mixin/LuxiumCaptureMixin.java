package org.pioneers.luxvoxy.mixin;

import com.llamalad7.mixinextras.injector.wrapoperation.Operation;
import com.llamalad7.mixinextras.injector.wrapoperation.WrapOperation;
import com.mojang.blaze3d.vertex.PoseStack;
import net.minecraft.client.renderer.MultiBufferSource;
import net.minecraft.client.renderer.entity.EntityRenderer;
import net.minecraft.world.entity.Entity;
import org.pioneers.luxvoxy.ExtraPass;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Pseudo;
import org.spongepowered.asm.mixin.injection.At;

/** The entity meshes Luxium captures for shadows from lamps and torches. See {@link ExtraPass}. */
@Pseudo
@Mixin(targets = "com.vinlanx.luxium.client.DynamicShadowMeshCapture", remap = false)
public abstract class LuxiumCaptureMixin {
    @SuppressWarnings({"rawtypes", "unchecked"})
    @WrapOperation(method = "captureEntity", at = @At(value = "INVOKE",
            target = "Lnet/minecraft/client/renderer/entity/EntityRenderer;render(Lnet/minecraft/world/entity/Entity;FFLcom/mojang/blaze3d/vertex/PoseStack;Lnet/minecraft/client/renderer/MultiBufferSource;I)V"))
    private static void luxvoxy$extraPass(EntityRenderer renderer, Entity entity, float yaw, float partialTick,
            PoseStack pose, MultiBufferSource buffers, int light, Operation<Void> original) {
        ExtraPass.enter();
        try {
            original.call(renderer, entity, yaw, partialTick, pose, buffers, light);
        } finally {
            ExtraPass.leave();
        }
    }
}
