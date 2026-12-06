package org.pioneers.luxvoxy.color;

import java.util.HashMap;
import java.util.IdentityHashMap;
import java.util.Map;

import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.item.BlockItem;
import net.minecraft.world.item.Item;
import net.minecraft.world.level.block.BeaconBeamBlock;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.EmptyBlockGetter;

/**
 * What each block, item and entity emits once the config, the palette and auto detection are combined.
 * Client thread only; results are cached until the config changes.
 */
public final class LightProps {
    /** Where a colour in the editor came from. */
    public enum Origin { CUSTOM, AUTO, DEFAULT }

    public record Resolved(int color, Origin origin) {
    }

    private static final Map<Block, Resolved> BLOCKS = new IdentityHashMap<>();
    private static final Map<Item, Resolved> ITEMS = new IdentityHashMap<>();
    private static final Map<EntityType<?>, Resolved> ENTITIES = new IdentityHashMap<>();
    // texture reads survive config changes
    private static final Map<Object, Integer> DETECTED = new HashMap<>();
    private static final int NOTHING = -1;

    private LightProps() {
    }

    public static void invalidate() {
        BLOCKS.clear();
        ITEMS.clear();
        ENTITIES.clear();
    }

    /** Also forgets what was read from textures, for a resource reload. */
    public static void invalidateTextures() {
        invalidate();
        DETECTED.clear();
    }

    public static ResourceLocation id(Block block) {
        return BuiltInRegistries.BLOCK.getKey(block);
    }

    public static ResourceLocation id(Item item) {
        return BuiltInRegistries.ITEM.getKey(item);
    }

    public static ResourceLocation id(EntityType<?> type) {
        return BuiltInRegistries.ENTITY_TYPE.getKey(type);
    }

    public static Integer detected(Block block) {
        return cached(block, () -> AutoColor.block(block));
    }

    public static Integer detected(Item item) {
        return cached(item, () -> AutoColor.item(item));
    }

    public static Integer detected(EntityType<?> type) {
        // needs a world to build the entity in; ask again once there is one
        if (net.minecraft.client.Minecraft.getInstance().level == null) return null;
        return cached(type, () -> AutoColor.entity(type));
    }

    /** The block whose colour entry this one shares: a wall torch follows the torch. */
    public static Block canonical(Block block) {
        ResourceLocation id = id(block);
        if (id.getPath().equals("cave_vines_plant")) return Blocks.CAVE_VINES;
        if (id.getPath().contains("wall_") && block.asItem() instanceof BlockItem item && item.getBlock() != block) {
            return item.getBlock();
        }
        return block;
    }

    private static Integer cached(Object key, java.util.function.Supplier<Integer> read) {
        int color = DETECTED.computeIfAbsent(key, ignored -> {
            Integer found = read.get();
            return found == null ? NOTHING : found;
        });
        return color == NOTHING ? null : color;
    }

    public static Resolved block(Block any) {
        Block block = canonical(any);
        Resolved known = BLOCKS.get(block);
        if (known != null) return known;
        ResourceLocation id = id(block);
        Integer custom = ColorConfig.lights().blocks.get(id.toString());
        Resolved resolved = custom != null ? new Resolved(custom, Origin.CUSTOM)
                : fallback(Palette.block(id), () -> detected(block));
        BLOCKS.put(block, resolved);
        return resolved;
    }

    /** Designed colour first, or the texture first when auto detect is on; the other one fills the gap. */
    private static Resolved fallback(Integer designed, java.util.function.Supplier<Integer> texture) {
        ColorConfig.Lights lights = ColorConfig.lights();
        Integer color;
        Origin origin;
        if (lights.autoDetect) {
            color = texture.get();
            origin = Origin.AUTO;
            if (color == null) {
                color = designed;
                origin = Origin.DEFAULT;
            }
        } else {
            color = designed;
            origin = Origin.DEFAULT;
            if (color == null && lights.style != Palette.Style.WARM) {
                color = texture.get();
                origin = Origin.AUTO;
            }
        }
        if (color == null) {
            color = Palette.WARM;
            origin = Origin.DEFAULT;
        }
        return new Resolved(Palette.apply(lights.style, color), origin);
    }

    public static Resolved item(Item item) {
        Resolved known = ITEMS.get(item);
        if (known != null) return known;
        ResourceLocation id = id(item);
        ColorConfig.Source custom = ColorConfig.lights().items.get(id.toString());
        Resolved resolved;
        if (custom != null && custom.color != null) {
            resolved = new Resolved(custom.color, Origin.CUSTOM);
        } else if (item instanceof BlockItem blockItem && emission(blockItem.getBlock()) > 0) {
            resolved = block(blockItem.getBlock());
        } else {
            resolved = fallback(Palette.item(id), () -> detected(item));
        }
        ITEMS.put(item, resolved);
        return resolved;
    }

    public static int itemLevel(Item item) {
        ResourceLocation id = id(item);
        ColorConfig.Source custom = ColorConfig.lights().items.get(id.toString());
        if (custom != null && custom.level != null) return custom.level;
        return defaultItemLevel(item);
    }

    public static int defaultItemLevel(Item item) {
        if (item instanceof BlockItem blockItem) {
            int emission = emission(blockItem.getBlock().defaultBlockState());
            if (emission > 0) return emission;
        }
        ResourceLocation id = id(item);
        // the fruit places a young bush, which is dark, so it needs its own level
        if (id.toString().equals("casualties_cubed:glow_fruit")) return 8;
        if (!id.getNamespace().equals("minecraft")) return 0;
        return switch (id.getPath()) {
            case "lava_bucket" -> 15;
            case "nether_star" -> 12;
            case "blaze_rod", "fire_charge" -> 10;
            case "glowstone_dust", "glow_berries" -> 8;
            case "blaze_powder" -> 6;
            default -> 0;
        };
    }

    public static Resolved entity(EntityType<?> type) {
        Resolved known = ENTITIES.get(type);
        if (known != null) return known;
        ResourceLocation id = id(type);
        ColorConfig.Source custom = ColorConfig.lights().entities.get(id.toString());
        Resolved resolved;
        if (custom != null && custom.color != null) {
            resolved = new Resolved(custom.color, Origin.CUSTOM);
        } else {
            int[] designed = Palette.entity(id);
            resolved = fallback(designed == null ? null : designed[0], () -> detected(type));
        }
        ENTITIES.put(type, resolved);
        return resolved;
    }

    public static int entityLevel(EntityType<?> type) {
        ColorConfig.Source custom = ColorConfig.lights().entities.get(id(type).toString());
        if (custom != null && custom.level != null) return custom.level;
        return defaultEntityLevel(type);
    }

    public static int defaultEntityLevel(EntityType<?> type) {
        int[] designed = Palette.entity(id(type));
        return designed == null ? 0 : designed[1];
    }

    /**
     * The light a state gives off, asked the way NeoForge asks it: some blocks (the Casualties glow fruit bush)
     * only answer the position aware method and report 0 from the plain one.
     */
    @SuppressWarnings("deprecation")
    public static int emission(BlockState state) {
        try {
            return state.getLightEmission(EmptyBlockGetter.INSTANCE, BlockPos.ZERO);
        } catch (RuntimeException e) {
            return state.getLightEmission(); // needs a real world to answer
        }
    }

    /** The strongest light any state of the block gives off. */
    public static int emission(Block block) {
        int max = 0;
        for (var state : block.getStateDefinition().getPossibleStates()) {
            max = Math.max(max, emission(state));
        }
        return max;
    }

    /** What light turns into on passing through the block; white leaves it alone. */
    public static Resolved filter(Block any) {
        Block block = canonical(any);
        ResourceLocation id = id(block);
        Integer custom = ColorConfig.lights().filters.get(id.toString());
        if (custom != null) return new Resolved(custom, Origin.CUSTOM);
        return new Resolved(defaultFilter(block, id), Origin.DEFAULT);
    }

    private static int defaultFilter(Block block, ResourceLocation id) {
        if (block == Blocks.BEACON) return 0xFFFFFF;
        if (block instanceof BeaconBeamBlock beam) {
            return Palette.glass(beam.getColor());
        }
        String path = id.getPath();
        if (path.contains("glass") && !path.contains("tinted")) {
            for (var dye : net.minecraft.world.item.DyeColor.values()) {
                String padded = "_" + path + "_";
                if (padded.contains("_" + dye.getName() + "_")
                        && !(dye == net.minecraft.world.item.DyeColor.BLUE && padded.contains("_light_blue_"))
                        && !(dye == net.minecraft.world.item.DyeColor.GRAY && padded.contains("_light_gray_"))) {
                    return Palette.glass(dye);
                }
            }
            return 0xFFFFFF;
        }
        if (block == Blocks.ICE) return 0xCCE6FF;
        if (block == Blocks.SLIME_BLOCK) return 0xB0FFB0;
        if (block == Blocks.HONEY_BLOCK) return 0xFFD480;
        return 0xFFFFFF;
    }
}
