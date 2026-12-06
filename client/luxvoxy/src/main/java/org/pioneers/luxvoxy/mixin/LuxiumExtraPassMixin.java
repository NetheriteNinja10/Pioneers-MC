package org.pioneers.luxvoxy.mixin;

import com.llamalad7.mixinextras.injector.wrapoperation.Operation;
import com.llamalad7.mixinextras.injector.wrapoperation.WrapOperation;
import com.mojang.blaze3d.vertex.PoseStack;
import net.minecraft.client.renderer.MultiBufferSource;
import net.minecraft.client.renderer.entity.EntityRenderDispatcher;
import net.minecraft.world.entity.Entity;
import org.pioneers.luxvoxy.ExtraPass;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Pseudo;
import org.spongepowered.asm.mixin.injection.At;

/** Sun and moon entity shadows, and planar reflections. See {@link ExtraPass}. */
@Pseudo
@Mixin(targets = {
        "com.vinlanx.luxium.client.shadows.neoskycelestia.NeoSkyEntityShadowMap",
        "com.vinlanx.luxium.client.ReflectionSystem"}, remap = false)
public abstract class LuxiumExtraPassMixin {
    @WrapOperation(method = {"render", "renderReflectionWorld"}, at = @At(value = "INVOKE",
            target = "Lnet/minecraft/client/renderer/entity/EntityRenderDispatcher;render(Lnet/minecraft/world/entity/Entity;DDDFFLcom/mojang/blaze3d/vertex/PoseStack;Lnet/minecraft/client/renderer/MultiBufferSource;I)V"))
    private void luxvoxy$extraPass(EntityRenderDispatcher dispatcher, Entity entity, double x, double y, double z,
            float yaw, float partialTick, PoseStack pose, MultiBufferSource buffers, int light,
            Operation<Void> original) {
        ExtraPass.enter();
        try {
            original.call(dispatcher, entity, x, y, z, yaw, partialTick, pose, buffers, light);
        } finally {
            ExtraPass.leave();
        }
    }
}
