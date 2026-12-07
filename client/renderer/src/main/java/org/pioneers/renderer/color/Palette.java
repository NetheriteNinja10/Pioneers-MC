package org.pioneers.renderer.color;

import java.util.HashMap;
import java.util.Map;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.item.DyeColor;

/** The built-in colours, and the styles that reshade them. */
public final class Palette {
    public enum Style {
        DEFAULT, VIVID, SOFT, WARM;

        static Style byName(String name) {
            for (Style style : values()) {
                if (style.name().equalsIgnoreCase(name)) return style;
            }
            return DEFAULT;
        }
    }

    /** Close to Minecraft's own block light. */
    public static final int WARM = 0xFFCD9E;
    public static final int FIRE = 0xFFA04A;
    public static final int SOUL = 0x45C4FF;
    public static final int LAVA = 0xFF6A1C;
    public static final int REDSTONE = 0xFF3524;

    private static final Map<String, Integer> BLOCKS = new HashMap<>();
    private static final Map<String, Integer> ITEMS = new HashMap<>();
    private static final Map<String, int[]> ENTITIES = new HashMap<>();

    private Palette() {
    }

    private static void blocks(int color, String... paths) {
        for (String path : paths) BLOCKS.put(path, color);
    }

    static {
        blocks(0xFFB066, "torch", "wall_torch", "lantern");
        blocks(FIRE, "campfire", "fire", "jack_o_lantern", "furnace", "blast_furnace", "smoker");
        blocks(0xFFC57A, "candle", "candle_cake", "brewing_stand", "redstone_lamp", "cave_vines", "cave_vines_plant");
        blocks(SOUL, "soul_torch", "soul_wall_torch", "soul_lantern", "soul_campfire", "soul_fire");
        blocks(REDSTONE, "redstone_torch", "redstone_wall_torch", "redstone_ore", "deepslate_redstone_ore",
                "repeater", "comparator");
        blocks(0xFFC470, "glowstone");
        blocks(0xB4EEF5, "sea_lantern");
        blocks(0xFF9A48, "shroomlight");
        blocks(0xFFC24A, "ochre_froglight");
        blocks(0x7CFF8E, "verdant_froglight");
        blocks(0xE38CFF, "pearlescent_froglight");
        blocks(LAVA, "lava", "lava_cauldron");
        blocks(0xFF5A1E, "magma_block");
        blocks(0xA444FF, "nether_portal", "crying_obsidian", "respawn_anchor");
        blocks(0x3FE0C4, "end_portal", "end_gateway", "ender_chest");
        blocks(0xE9E0FF, "end_rod");
        blocks(0xB878FF, "amethyst_cluster", "large_amethyst_bud", "medium_amethyst_bud", "small_amethyst_bud");
        blocks(0x7A8CFF, "enchanting_table");
        blocks(0x1FD8E6, "sculk_catalyst", "sculk_sensor", "calibrated_sculk_sensor");
        blocks(0x84E0C0, "glow_lichen");
        blocks(0xB6FF7A, "sea_pickle");
        blocks(0xDCF2FF, "beacon");
        blocks(0x6FE4FF, "conduit");
        blocks(0xFFAE66, "copper_bulb", "waxed_copper_bulb");
        blocks(0xE8C080, "exposed_copper_bulb", "waxed_exposed_copper_bulb");
        blocks(0xA6D28C, "weathered_copper_bulb", "waxed_weathered_copper_bulb");
        blocks(0x74D8B0, "oxidized_copper_bulb", "waxed_oxidized_copper_bulb");
        blocks(0x5CC88C, "end_portal_frame");
        blocks(0xC8A884, "brown_mushroom");
        blocks(0xA040D0, "dragon_egg");
        blocks(0xFFB040, "trial_spawner", "vault");

        ITEMS.put("lava_bucket", LAVA);
        ITEMS.put("blaze_rod", FIRE);
        ITEMS.put("blaze_powder", FIRE);
        ITEMS.put("fire_charge", FIRE);
        ITEMS.put("glowstone_dust", 0xFFC470);
        ITEMS.put("glow_berries", 0xFFC57A);
        ITEMS.put("nether_star", 0xEAF4FF);

        entity("blaze", 0xFF9C33, 10);
        entity("magma_cube", LAVA, 8);
        entity("glow_squid", 0x40F0D0, 10);
        entity("allay", 0x70D8FF, 7);
        entity("vex", 0x9CC8FF, 6);
        entity("fireball", 0xFF8A2A, 15);
        entity("small_fireball", 0xFF8A2A, 12);
        entity("dragon_fireball", 0xC040FF, 14);
        entity("wither_skull", 0x8C9CFF, 8);
        entity("end_crystal", 0xF09CFF, 15);
        entity("lightning_bolt", 0xD8E6FF, 15);
        entity("tnt", FIRE, 10);
        entity("spectral_arrow", 0xFFE47A, 8);
        entity("experience_orb", 0xAEFF5A, 7);
        entity("firework_rocket", 0xFFD2A0, 12);
        entity("shulker_bullet", 0xE8F0FF, 8);
    }

    private static void entity(String path, int color, int level) {
        ENTITIES.put(path, new int[] {color, level});
    }

    /** Teal, for the Casualties glow fruit and its bush. */
    private static final int GLOW_FRUIT = 0x20E0C0;

    /** The designed colour for a block, or null when there is none. */
    public static Integer block(ResourceLocation id) {
        if (id.toString().equals("casualties_cubed:glow_fruit_bush")) return GLOW_FRUIT;
        String path = id.getPath();
        if (id.getNamespace().equals("minecraft")) {
            Integer exact = BLOCKS.get(path);
            if (exact != null) return exact;
        }
        Integer dyed = dyeWord(path);
        if (dyed != null) return dyed;
        if (path.contains("soul")) return SOUL;
        if (path.contains("redstone")) return REDSTONE;
        return null;
    }

    public static Integer item(ResourceLocation id) {
        if (id.toString().equals("casualties_cubed:glow_fruit")) return GLOW_FRUIT;
        return id.getNamespace().equals("minecraft") ? ITEMS.get(id.getPath()) : null;
    }

    /** {colour, level} for entities that glow by default, or null. */
    public static int[] entity(ResourceLocation id) {
        return id.getNamespace().equals("minecraft") ? ENTITIES.get(id.getPath()) : null;
    }

    /** The colour named in an id such as light_blue_candle or lamp_red. */
    public static Integer dyeWord(String path) {
        String padded = "_" + path + "_";
        // two-word dyes first, or light_blue would match blue
        for (DyeColor dye : new DyeColor[] {DyeColor.LIGHT_BLUE, DyeColor.LIGHT_GRAY}) {
            if (padded.contains("_" + dye.getName() + "_")) return light(dye);
        }
        for (DyeColor dye : DyeColor.values()) {
            if (padded.contains("_" + dye.getName() + "_")) return light(dye);
        }
        return null;
    }

    /** A dye as the colour of a lamp. */
    public static int light(DyeColor dye) {
        return switch (dye) {
            case WHITE -> 0xF4F6FF;
            case ORANGE -> 0xFF8C28;
            case MAGENTA -> 0xF050F0;
            case LIGHT_BLUE -> 0x60BCFF;
            case YELLOW -> 0xFFE040;
            case LIME -> 0x90FF30;
            case PINK -> 0xFF88B8;
            case GRAY -> 0x8C96A0;
            case LIGHT_GRAY -> 0xC8CCD0;
            case CYAN -> 0x30E8E8;
            case PURPLE -> 0xA040FF;
            case BLUE -> 0x4060FF;
            case BROWN -> 0xC08050;
            case GREEN -> 0x40D050;
            case RED -> 0xFF3A30;
            case BLACK -> 0x6A6478;
        };
    }

    /** A dye as what passes through glass of it. Dark dyes dim, the rest only colour. */
    public static int glass(DyeColor dye) {
        return switch (dye) {
            case WHITE -> 0xF0F0F0;
            case ORANGE -> 0xFF9428;
            case MAGENTA -> 0xF058F0;
            case LIGHT_BLUE -> 0x70C0FF;
            case YELLOW -> 0xFFE848;
            case LIME -> 0x98FF38;
            case PINK -> 0xFF90C0;
            case GRAY -> 0x808080;
            case LIGHT_GRAY -> 0xBCBCBC;
            case CYAN -> 0x38E0E8;
            case PURPLE -> 0xA848FF;
            case BLUE -> 0x3858FF;
            case BROWN -> 0xB07848;
            case GREEN -> 0x48D040;
            case RED -> 0xFF3830;
            case BLACK -> 0x404040;
        };
    }

    public static int apply(Style style, int color) {
        return switch (style) {
            case DEFAULT -> color;
            case VIVID -> saturate(color, 1.45f);
            case SOFT -> saturate(color, 0.55f);
            case WARM -> WARM;
        };
    }

    private static int saturate(int color, float factor) {
        int r = color >> 16 & 0xFF, g = color >> 8 & 0xFF, b = color & 0xFF;
        int top = Math.max(r, Math.max(g, b));
        r = Math.clamp(Math.round(top - (top - r) * factor), 0, 255);
        g = Math.clamp(Math.round(top - (top - g) * factor), 0, 255);
        b = Math.clamp(Math.round(top - (top - b) * factor), 0, 255);
        return r << 16 | g << 8 | b;
    }
}
