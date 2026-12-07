package org.pioneers.renderer.color;

import com.mojang.blaze3d.platform.NativeImage;
import java.io.InputStream;
import java.util.LinkedHashSet;
import java.util.Set;
import net.minecraft.client.Minecraft;
import net.minecraft.client.renderer.entity.EntityRenderer;
import net.minecraft.client.renderer.texture.TextureAtlasSprite;
import net.minecraft.client.resources.model.BakedModel;
import net.minecraft.core.Direction;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.util.RandomSource;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.inventory.InventoryMenu;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.material.FluidState;
import net.fabricmc.fabric.api.client.render.fluid.v1.FluidRenderHandler;
import net.fabricmc.fabric.api.client.render.fluid.v1.FluidRenderHandlerRegistry;

/**
 * Guesses a light colour from a texture: the bright, saturated pixels are taken to be the glowing part.
 * Client thread only. Returns null when there is nothing to read.
 */
public final class AutoColor {
    private AutoColor() {
    }

    private static final class Tally {
        double red, green, blue, weight;

        void add(NativeImage image) {
            for (int y = 0; y < image.getHeight(); y++) {
                for (int x = 0; x < image.getWidth(); x++) {
                    int abgr = image.getPixelRGBA(x, y);
                    if ((abgr >>> 24) < 128) continue;
                    int r = abgr & 0xFF, g = abgr >> 8 & 0xFF, b = abgr >> 16 & 0xFF;
                    int max = Math.max(r, Math.max(g, b));
                    if (max == 0) continue;
                    int min = Math.min(r, Math.min(g, b));
                    double value = max / 255.0;
                    double saturation = (max - min) / (double) max;
                    double w = value * value * value * (0.03 + saturation * saturation);
                    red += r * w;
                    green += g * w;
                    blue += b * w;
                    weight += w;
                }
            }
        }

        Integer color() {
            if (weight <= 0) return null;
            double r = red / weight, g = green / weight, b = blue / weight;
            double max = Math.max(r, Math.max(g, b));
            if (max <= 0) return null;
            // light is brighter and a little purer than the paint that stands for it
            double[] c = {r / max, g / max, b / max};
            int packed = 0;
            for (double channel : c) {
                double boosted = Math.clamp(1.0 - (1.0 - channel) * 1.3, 0.0, 1.0);
                packed = packed << 8 | (int) Math.round(boosted * 255);
            }
            return packed;
        }
    }

    public static Integer block(Block block) {
        Tally tally = new Tally();
        try {
            BlockState state = brightest(block);
            FluidState fluid = state.getFluidState();
            if (!fluid.isEmpty() && state.getRenderShape() != net.minecraft.world.level.block.RenderShape.MODEL) {
                FluidRenderHandler handler = FluidRenderHandlerRegistry.INSTANCE.get(fluid.getType());
                TextureAtlasSprite[] sprites = handler == null ? null : handler.getFluidSprites(null, null, fluid);
                if (sprites != null && sprites.length > 0 && sprites[0] != null) {
                    int tint = handler.getFluidColor(null, null, fluid);
                    tally.add(((org.pioneers.renderer.mixin.SpriteContentsAccessor) sprites[0].contents()).pioneers$originalImage());
                    Integer color = tally.color();
                    return color == null ? null : multiply(color, tint);
                }
            }
            BakedModel model = Minecraft.getInstance().getBlockRenderer().getBlockModel(state);
            for (TextureAtlasSprite sprite : sprites(model, state)) tally.add(((org.pioneers.renderer.mixin.SpriteContentsAccessor) sprite.contents()).pioneers$originalImage());
        } catch (RuntimeException e) {
            return null;
        }
        return tally.color();
    }

    public static Integer item(Item item) {
        Tally tally = new Tally();
        try {
            BakedModel model = Minecraft.getInstance().getItemRenderer().getModel(new ItemStack(item), null, null, 0);
            for (TextureAtlasSprite sprite : sprites(model, null)) tally.add(((org.pioneers.renderer.mixin.SpriteContentsAccessor) sprite.contents()).pioneers$originalImage());
        } catch (RuntimeException e) {
            return null;
        }
        return tally.color();
    }

    @SuppressWarnings("unchecked")
    public static Integer entity(EntityType<?> type) {
        Minecraft minecraft = Minecraft.getInstance();
        if (minecraft.level == null) return null;
        try {
            Entity entity = type.create(minecraft.level);
            if (entity == null) return null;
            EntityRenderer<Entity> renderer =
                    (EntityRenderer<Entity>) minecraft.getEntityRenderDispatcher().getRenderer(entity);
            ResourceLocation texture = renderer.getTextureLocation(entity);
            if (texture == null || texture.equals(InventoryMenu.BLOCK_ATLAS)) return null;
            try (InputStream in = minecraft.getResourceManager().open(texture);
                    NativeImage image = NativeImage.read(in)) {
                Tally tally = new Tally();
                tally.add(image);
                return tally.color();
            }
        } catch (Exception e) {
            return null;
        }
    }

    /** A lit furnace rather than a cold one. */
    private static BlockState brightest(Block block) {
        BlockState best = block.defaultBlockState();
        for (BlockState state : block.getStateDefinition().getPossibleStates()) {
            if (LightProps.emission(state) > LightProps.emission(best)) best = state;
        }
        return best;
    }

    private static Set<TextureAtlasSprite> sprites(BakedModel model, BlockState state) {
        Set<TextureAtlasSprite> sprites = new LinkedHashSet<>();
        RandomSource random = RandomSource.create(42);
        for (Direction side : new Direction[] {null, Direction.DOWN, Direction.UP, Direction.NORTH,
                Direction.SOUTH, Direction.WEST, Direction.EAST}) {
            random.setSeed(42);
            model.getQuads(state, side, random)
                    .forEach(quad -> sprites.add(quad.getSprite()));
        }
        if (sprites.isEmpty()) sprites.add(model.getParticleIcon());
        return sprites;
    }

    private static int multiply(int color, int tint) {
        int r = (color >> 16 & 0xFF) * (tint >> 16 & 0xFF) / 255;
        int g = (color >> 8 & 0xFF) * (tint >> 8 & 0xFF) / 255;
        int b = (color & 0xFF) * (tint & 0xFF) / 255;
        return r << 16 | g << 8 | b;
    }
}
