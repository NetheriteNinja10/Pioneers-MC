package org.pioneers.renderer.gui;

import java.util.ArrayList;
import java.util.Comparator;
import java.util.EnumMap;
import java.util.HashSet;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.function.Consumer;
import java.util.function.DoubleFunction;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.components.AbstractSliderButton;
import net.minecraft.client.gui.components.Button;
import net.minecraft.client.gui.components.EditBox;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.util.Mth;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.item.SpawnEggItem;
import net.minecraft.world.level.block.BeaconBeamBlock;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import org.lwjgl.glfw.GLFW;
import org.pioneers.renderer.color.ColorConfig;
import org.pioneers.renderer.color.ColorLighting;
import org.pioneers.renderer.color.LightProps;
import org.pioneers.renderer.color.Palette;

/**
 * Chooses what colour each light source gives off. The world keeps running and relights behind the screen,
 * so a change is seen as soon as it is made.
 */
public final class LightEditorScreen extends Screen {
    public enum Tab {
        BLOCKS("Blocks"), ITEMS("Items"), ENTITIES("Entities"), GLASS("Glass"), SETTINGS("Settings");

        final String title;

        Tab(String title) {
            this.title = title;
        }
    }

    private record Entry(ResourceLocation id, String name, String search, Object object, ItemStack icon) {
    }

    private enum Drag { NONE, SQUARE, HUE, LEVEL, SCROLL }

    private static final int ROW = 20;
    private static final int[] SWATCHES = {
            0xFFFFFF, Palette.WARM, 0xFFB066, Palette.FIRE, Palette.LAVA, Palette.REDSTONE, 0xFF4FA0, 0xE050FF, 0xA444FF,
            0x4060FF, Palette.SOUL, 0x30E8E8, 0x40F0B0, 0x50E050, 0xA0FF30, 0xFFE040, 0xFFC24A, 0x8C96A0,
    };

    // kept between openings
    private static Tab tab = Tab.BLOCKS;
    private static String searchText = "";
    private static int presetIndex;
    private static boolean showAll;

    private final Screen parent;
    private final Map<Tab, List<Entry>> everything = new EnumMap<>(Tab.class);
    private List<Entry> shown = List.of();
    private final Set<ResourceLocation> selected = new LinkedHashSet<>();
    private int anchor = -1;
    private double scroll;

    private float hue, saturation, brightness = 1;
    private int level = 15;
    private Drag drag = Drag.NONE;

    private EditBox search;
    private EditBox hex;
    private EditBox presetName;
    private String presetText = "";
    private boolean confirmLoad, confirmDelete;
    private String message = "";
    private long messageUntil;

    // layout
    private int listX, listY, listW, listH;
    private int panelX, panelW, squareY, square, swatchY, levelY;

    public LightEditorScreen(Screen parent) {
        super(Component.literal("Light colours"));
        this.parent = parent;
    }

    // ---- layout

    @Override
    protected void init() {
        panelW = Math.clamp(width / 3, 126, 156);
        panelX = width - panelW - 6;
        listX = 6;
        listY = 50;
        listW = (tab == Tab.SETTINGS ? width - 12 : panelX - 12);
        listH = Math.max(ROW * 2, height - listY - 50);
        square = Math.clamp(height - 196, 36, 100);
        squareY = listY + 14;
        swatchY = squareY + square + 24;
        levelY = swatchY + 50;

        int x = 6;
        for (Tab each : Tab.values()) {
            Button button = Button.builder(Component.literal(each.title), ignored -> switchTab(each))
                    .bounds(x, 6, 58, 18).build();
            button.active = each != tab;
            addRenderableWidget(button);
            x += 60;
        }

        if (tab == Tab.SETTINGS) {
            initSettings();
        } else {
            initList();
        }
        initPresetBar();
        rebuildEntries();
    }

    private void initList() {
        boolean canShowAll = tab != Tab.BLOCKS;
        int searchW = canShowAll ? listW - 80 : listW;
        search = new EditBox(font, listX + 1, 29, searchW - 2, 16, Component.literal("Search"));
        search.setHint(Component.literal("Search name or @mod"));
        search.setMaxLength(80);
        search.setValue(searchText);
        search.setResponder(text -> {
            searchText = text;
            scroll = 0;
            anchor = -1;
            filterEntries();
        });
        addRenderableWidget(search);
        if (canShowAll) {
            addRenderableWidget(Button.builder(Component.literal(showAll ? "Showing all" : "Sources only"), button -> {
                showAll = !showAll;
                scroll = 0;
                rebuildWidgets();
            }).bounds(listX + searchW + 2, 28, 78, 18).build());
        }

        int y = height - 46;
        int w = Math.min(78, (listW - 6) / 4);
        small("All", listX, y, w, () -> shown.forEach(entry -> selected.add(entry.id())));
        small("None", listX + w + 2, y, w, () -> {
            selected.clear();
            anchor = -1;
        });
        small("Same mod", listX + (w + 2) * 2, y, w, this::selectSameMod);
        small("Same colour", listX + (w + 2) * 3, y, w, this::selectSameColor);

        hex = new EditBox(font, panelX + 1, squareY + square + 5, 58, 14, Component.literal("Hex colour"));
        hex.setMaxLength(7);
        hex.setValue(ColorConfig.hex(pickedColor()));
        addRenderableWidget(hex);
        small("Set hex", panelX + 62, squareY + square + 3, 46, this::applyHex);

        int half = (panelW - 2) / 2;
        small("Auto detect", panelX, swatchY + 26, half, this::autoSelected);
        small("Reset", panelX + half + 2, swatchY + 26, half, this::resetSelected);
    }

    private void initSettings() {
        search = null;
        hex = null;
        ColorConfig.Settings settings = ColorConfig.settings;
        int w = Math.min(220, width - 20);
        int x = (width - w) / 2;
        int y = 32;
        int step = Math.clamp((height - 90) / 6, 20, 24);
        toggle("Coloured lighting", settings.enabled, x, y, w, value -> settings.enabled = value);
        toggle("Light from held items and entities", settings.movingLights, x, y += step, w,
                value -> settings.movingLights = value);
        toggle("Coloured sunlight through glass", settings.sunThroughGlass, x, y += step, w,
                value -> settings.sunThroughGlass = value);
        addRenderableWidget(new ValueSlider(x, y += step, w, settings.strength,
                value -> "Colour strength: " + Math.round(value * 100) + "%",
                value -> settings.strength = (float) value));
        addRenderableWidget(new ValueSlider(x, y += step, w, (settings.rangeChunks - 4) / 8.0,
                value -> "Colour range: " + (4 + (int) Math.round(value * 8)) + " chunks",
                value -> settings.rangeChunks = 4 + (int) Math.round(value * 8)));
        addRenderableWidget(Button.builder(Component.literal("Palette: " + styleName()), button -> {
            ColorConfig.Lights lights = ColorConfig.lights();
            lights.style = Palette.Style.values()[(lights.style.ordinal() + 1) % Palette.Style.values().length];
            changed();
            rebuildWidgets();
        }).bounds(x, y + step, w, 18).build());
    }

    private static String styleName() {
        String name = ColorConfig.lights().style.name();
        return name.charAt(0) + name.substring(1).toLowerCase(Locale.ROOT);
    }

    private void initPresetBar() {
        List<ColorConfig.Preset> presets = ColorConfig.presets();
        presetIndex = Math.floorMod(presetIndex, presets.size());
        ColorConfig.Preset preset = presets.get(presetIndex);
        int y = height - 24;
        int nameW = Math.clamp(width - 378, 44, 96);
        int x = 6;
        addRenderableWidget(Button.builder(Component.literal("Preset: " + font.plainSubstrByWidth(preset.name(), 62)),
                button -> {
                    presetIndex += hasShiftDown() ? -1 : 1;
                    confirmLoad = confirmDelete = false;
                    rebuildWidgets();
                }).bounds(x, y, 108, 18).build());
        x += 110;
        small(confirmLoad ? "Sure?" : "Load", x, y, 34, () -> loadPreset(preset));
        x += 36;
        presetName = new EditBox(font, x + 1, y + 1, nameW - 2, 16, Component.literal("Preset name"));
        presetName.setHint(Component.literal("name"));
        presetName.setMaxLength(40);
        presetName.setValue(presetText);
        presetName.setResponder(text -> presetText = text);
        addRenderableWidget(presetName);
        x += nameW + 2;
        small("Save", x, y, 34, () -> savePreset(preset));
        x += 36;
        Button delete = small(confirmDelete ? "Sure?" : "Delete", x, y, 40, () -> deletePreset(preset));
        delete.active = !preset.builtIn();
        x += 42;
        small(ColorConfig.lights().autoDetect ? "Auto: on" : "Auto: off", x, y, 52, () -> {
            ColorConfig.lights().autoDetect = !ColorConfig.lights().autoDetect;
            changed();
            say(ColorConfig.lights().autoDetect ? "Colours now come from textures, except ones you set"
                    : "Colours now come from the built-in palette, except ones you set");
        });
        x += 54;
        addRenderableWidget(Button.builder(Component.literal("Done"), button -> onClose())
                .bounds(Math.min(x, width - 40), y, 36, 18).build());
    }

    private Button small(String label, int x, int y, int w, Runnable action) {
        Button button = Button.builder(Component.literal(label), ignored -> {
            action.run();
            rebuildWidgets();
        }).bounds(x, y, w, 18).build();
        return addRenderableWidget(button);
    }

    private void toggle(String label, boolean value, int x, int y, int w, Consumer<Boolean> set) {
        addRenderableWidget(Button.builder(Component.literal(label + ": " + (value ? "on" : "off")), button -> {
            set.accept(!value);
            changed();
            rebuildWidgets();
        }).bounds(x, y, w, 18).build());
    }

    /** Applies when the mouse lets go, since a new range rebuilds the light volumes. */
    private final class ValueSlider extends AbstractSliderButton {
        private final DoubleFunction<String> label;
        private final java.util.function.DoubleConsumer apply;

        ValueSlider(int x, int y, int w, double start, DoubleFunction<String> label,
                java.util.function.DoubleConsumer apply) {
            super(x, y, w, 18, Component.literal(label.apply(start)), start);
            this.label = label;
            this.apply = apply;
        }

        @Override
        protected void updateMessage() {
            setMessage(Component.literal(label.apply(value)));
        }

        @Override
        protected void applyValue() {
        }

        @Override
        public void onRelease(double mouseX, double mouseY) {
            super.onRelease(mouseX, mouseY);
            apply.accept(value);
            changed();
        }

        @Override
        public boolean keyPressed(int key, int scan, int modifiers) {
            boolean used = super.keyPressed(key, scan, modifiers);
            if (used && (key == GLFW.GLFW_KEY_LEFT || key == GLFW.GLFW_KEY_RIGHT)) {
                apply.accept(value);
                changed();
            }
            return used;
        }
    }

    private void switchTab(Tab next) {
        tab = next;
        selected.clear();
        anchor = -1;
        scroll = 0;
        searchText = "";
        rebuildWidgets();
    }

    // ---- entries

    private void rebuildEntries() {
        if (tab == Tab.SETTINGS) {
            shown = List.of();
            return;
        }
        everything.computeIfAbsent(tab, this::collect);
        filterEntries();
    }

    private List<Entry> collect(Tab which) {
        List<Entry> entries = new ArrayList<>();
        switch (which) {
            case BLOCKS, GLASS -> {
                Set<Block> seen = new HashSet<>();
                for (Block block : BuiltInRegistries.BLOCK) {
                    Block canonical = LightProps.canonical(block);
                    if (canonical == Blocks.AIR || !seen.add(canonical)) continue;
                    Item item = canonical.asItem();
                    entries.add(entry(LightProps.id(canonical), canonical.getName().getString(), canonical,
                            item == Items.AIR ? ItemStack.EMPTY : new ItemStack(item)));
                }
            }
            case ITEMS -> {
                for (Item item : BuiltInRegistries.ITEM) {
                    if (item == Items.AIR) continue;
                    entries.add(entry(LightProps.id(item), item.getDescription().getString(), item,
                            new ItemStack(item)));
                }
            }
            case ENTITIES -> {
                for (EntityType<?> type : BuiltInRegistries.ENTITY_TYPE) {
                    SpawnEggItem egg = SpawnEggItem.byId(type);
                    entries.add(entry(LightProps.id(type), type.getDescription().getString(), type,
                            egg == null ? ItemStack.EMPTY : new ItemStack(egg)));
                }
            }
            default -> {
            }
        }
        entries.sort(Comparator.<Entry, Boolean>comparing(e -> !e.id().getNamespace().equals("minecraft"))
                .thenComparing(e -> e.id().getNamespace())
                .thenComparing(e -> e.name().toLowerCase(Locale.ROOT)));
        return entries;
    }

    private static Entry entry(ResourceLocation id, String name, Object object, ItemStack icon) {
        return new Entry(id, name, (name + " " + id.getPath()).toLowerCase(Locale.ROOT), object, icon);
    }

    /** Whether the entry belongs in the list when "show all" is off. */
    private boolean isSource(Entry entry) {
        ColorConfig.Lights lights = ColorConfig.lights();
        String id = entry.id().toString();
        return switch (tab) {
            case BLOCKS -> lights.blocks.containsKey(id) || groupEmission((Block) entry.object()) > 0;
            case ITEMS -> lights.items.containsKey(id) || LightProps.itemLevel((Item) entry.object()) > 0;
            case ENTITIES -> lights.entities.containsKey(id)
                    || LightProps.entityLevel((EntityType<?>) entry.object()) > 0;
            case GLASS -> {
                String path = entry.id().getPath();
                yield lights.filters.containsKey(id) || entry.object() instanceof BeaconBeamBlock
                        && entry.object() != Blocks.BEACON || path.contains("glass") || path.endsWith("ice")
                        || path.equals("slime_block") || path.equals("honey_block");
            }
            default -> false;
        };
    }

    /** The strongest light of the block or any wall variant listed under it. */
    private static int groupEmission(Block block) {
        int emission = LightProps.emission(block);
        if (emission > 0) return emission;
        ResourceLocation id = LightProps.id(block);
        ResourceLocation wall = id.withPath(id.getPath().replace("torch", "wall_torch"));
        return BuiltInRegistries.BLOCK.containsKey(wall) ? LightProps.emission(BuiltInRegistries.BLOCK.get(wall)) : 0;
    }

    private void filterEntries() {
        if (tab == Tab.SETTINGS) return;
        String[] terms = searchText.toLowerCase(Locale.ROOT).trim().split("\\s+");
        // blocks that give no light cannot be made to: their brightness is the server's
        boolean onlySources = tab == Tab.BLOCKS || !showAll;
        List<Entry> matches = new ArrayList<>();
        for (Entry entry : everything.getOrDefault(tab, List.of())) {
            if (onlySources && !isSource(entry)) continue;
            boolean all = true;
            for (String term : terms) {
                if (term.isEmpty()) continue;
                all &= term.startsWith("@") ? entry.id().getNamespace().contains(term.substring(1))
                        : entry.search().contains(term);
            }
            if (all) matches.add(entry);
        }
        shown = matches;
        scroll = Math.clamp(scroll, 0, maxScroll());
    }

    private LightProps.Resolved resolve(Entry entry) {
        return switch (tab) {
            case BLOCKS -> LightProps.block((Block) entry.object());
            case ITEMS -> LightProps.item((Item) entry.object());
            case ENTITIES -> LightProps.entity((EntityType<?>) entry.object());
            default -> LightProps.filter((Block) entry.object());
        };
    }

    private int levelOf(Entry entry) {
        return switch (tab) {
            case ITEMS -> LightProps.itemLevel((Item) entry.object());
            case ENTITIES -> LightProps.entityLevel((EntityType<?>) entry.object());
            default -> groupEmission((Block) entry.object());
        };
    }

    private List<Entry> selectedEntries() {
        if (selected.isEmpty()) return List.of();
        return everything.getOrDefault(tab, List.of()).stream().filter(e -> selected.contains(e.id())).toList();
    }

    private void selectSameMod() {
        Set<String> mods = new HashSet<>();
        selected.forEach(id -> mods.add(id.getNamespace()));
        shown.stream().filter(e -> mods.contains(e.id().getNamespace())).forEach(e -> selected.add(e.id()));
    }

    private void selectSameColor() {
        Set<Integer> colors = new HashSet<>();
        selectedEntries().forEach(e -> colors.add(resolve(e).color()));
        shown.stream().filter(e -> colors.contains(resolve(e).color())).forEach(e -> selected.add(e.id()));
    }

    // ---- edits

    private int pickedColor() {
        return Mth.hsvToRgb(hue >= 1 ? 0 : hue, saturation, brightness) & 0xFFFFFF;
    }

    private void pick(int color) {
        float r = (color >> 16 & 0xFF) / 255f, g = (color >> 8 & 0xFF) / 255f, b = (color & 0xFF) / 255f;
        float max = Math.max(r, Math.max(g, b)), min = Math.min(r, Math.min(g, b));
        brightness = max;
        saturation = max <= 0 ? 0 : (max - min) / max;
        if (max > min) {
            float h = max == r ? (g - b) / (max - min) : max == g ? 2 + (b - r) / (max - min)
                    : 4 + (r - g) / (max - min);
            hue = (h / 6 + 1) % 1;
        }
        if (hex != null) hex.setValue(ColorConfig.hex(color));
    }

    private Map<String, ColorConfig.Source> sources() {
        return tab == Tab.ITEMS ? ColorConfig.lights().items : ColorConfig.lights().entities;
    }

    private Map<String, Integer> colors() {
        return tab == Tab.BLOCKS ? ColorConfig.lights().blocks : ColorConfig.lights().filters;
    }

    private boolean carried() {
        return tab == Tab.ITEMS || tab == Tab.ENTITIES;
    }

    private void setColor(ResourceLocation id, int color) {
        if (carried()) {
            sources().computeIfAbsent(id.toString(), ignored -> new ColorConfig.Source()).color = color;
        } else {
            colors().put(id.toString(), color);
        }
    }

    /** Gives every selected entry this colour. */
    public void applyColor(int color) {
        if (selected.isEmpty()) {
            say("Select something in the list first");
            return;
        }
        selected.forEach(id -> setColor(id, color));
        changed();
    }

    private void applyHex() {
        int color = ColorConfig.parseHex(hex.getValue().trim());
        if (color < 0) {
            say("Hex colours look like #FF8800");
            return;
        }
        pick(color);
        applyColor(color);
    }

    private void autoSelected() {
        int missed = 0;
        for (Entry entry : selectedEntries()) {
            Integer color = switch (tab) {
                case ITEMS -> LightProps.detected((Item) entry.object());
                case ENTITIES -> LightProps.detected((EntityType<?>) entry.object());
                default -> LightProps.detected((Block) entry.object());
            };
            if (color == null) missed++;
            else setColor(entry.id(), color);
        }
        if (selected.isEmpty()) say("Select something in the list first");
        else if (missed > 0) say("Could not read a colour for " + missed + " of " + selected.size());
        changed();
        updatePickerFromSelection();
    }

    private void resetSelected() {
        for (ResourceLocation id : selected) {
            if (carried()) sources().remove(id.toString());
            else colors().remove(id.toString());
        }
        changed();
        updatePickerFromSelection();
    }

    private void applyLevel() {
        if (!carried() || selected.isEmpty()) return;
        selected.forEach(id ->
                sources().computeIfAbsent(id.toString(), ignored -> new ColorConfig.Source()).level = level);
        changed();
    }

    private void changed() {
        ColorConfig.save();
        ColorLighting.refresh();
    }

    private void updatePickerFromSelection() {
        List<Entry> entries = selectedEntries();
        if (entries.isEmpty()) return;
        Entry last = entries.getLast();
        for (Entry entry : entries) {
            if (anchor >= 0 && anchor < shown.size() && entry.id().equals(shown.get(anchor).id())) last = entry;
        }
        pick(resolve(last).color());
        if (carried()) level = levelOf(last);
    }

    // ---- presets

    private void loadPreset(ColorConfig.Preset preset) {
        if (ColorConfig.lights().hasOverrides() && !confirmLoad) {
            confirmLoad = true;
            say("This replaces your colours. Press again to load " + preset.name());
            return;
        }
        confirmLoad = false;
        if (ColorConfig.applyPreset(preset)) {
            changed();
            say("Loaded " + preset.name());
        } else {
            say("Could not load " + preset.name());
        }
    }

    private void savePreset(ColorConfig.Preset current) {
        String requested = presetText.isBlank() && !current.builtIn() ? current.name() : presetText;
        String saved = ColorConfig.savePreset(requested);
        if (saved == null) {
            say("Type a name that is not a built-in preset");
            return;
        }
        List<ColorConfig.Preset> presets = ColorConfig.presets();
        for (int i = 0; i < presets.size(); i++) {
            if (presets.get(i).name().equals(saved)) presetIndex = i;
        }
        presetText = "";
        say("Saved preset " + saved);
    }

    private void deletePreset(ColorConfig.Preset preset) {
        if (!confirmDelete) {
            confirmDelete = true;
            say("Press again to delete preset " + preset.name());
            return;
        }
        confirmDelete = false;
        if (ColorConfig.deletePreset(preset)) {
            presetIndex--;
            say("Deleted " + preset.name());
        }
    }

    private void say(String text) {
        message = text;
        messageUntil = System.currentTimeMillis() + 4000;
    }

    // ---- drawing

    @Override
    public void renderBackground(GuiGraphics graphics, int mouseX, int mouseY, float partialTick) {
        // light enough that the relit world shows through
        graphics.fill(0, 0, width, height, 0x40000000);
        graphics.fill(2, 2, width - 2, 26, 0xC0101216);
        graphics.fill(2, height - 28, width - 2, height - 2, 0xC0101216);
        if (tab == Tab.SETTINGS) {
            int w = Math.min(220, width - 20) + 12;
            graphics.fill((width - w) / 2, 26, (width + w) / 2, height - 30, 0xC0101216);
        } else {
            graphics.fill(listX - 4, 26, listX + listW + 2, height - 28, 0xC0101216);
            graphics.fill(panelX - 4, 26, width - 2, height - 28, 0xC0101216);
        }
    }

    @Override
    public void render(GuiGraphics graphics, int mouseX, int mouseY, float partialTick) {
        super.render(graphics, mouseX, mouseY, partialTick);
        if (tab != Tab.SETTINGS) {
            drawList(graphics, mouseX, mouseY);
            drawPanel(graphics);
        }
        if (System.currentTimeMillis() < messageUntil) {
            int w = font.width(message) + 8;
            graphics.pose().pushPose();
            graphics.pose().translate(0, 0, 300);
            graphics.fill((width - w) / 2, height - 62, (width + w) / 2, height - 48, 0xF0000000);
            graphics.drawCenteredString(font, message, width / 2, height - 59, 0xFFE080);
            graphics.pose().popPose();
        }
    }

    private void drawList(GuiGraphics graphics, int mouseX, int mouseY) {
        graphics.fill(listX, listY, listX + listW, listY + listH, 0x80000000);
        graphics.enableScissor(listX, listY, listX + listW, listY + listH);
        int first = (int) (scroll / ROW);
        for (int i = first; i < shown.size(); i++) {
            int y = listY + i * ROW - (int) scroll;
            if (y >= listY + listH) break;
            drawRow(graphics, shown.get(i), y, mouseX, mouseY);
        }
        graphics.disableScissor();
        if (shown.isEmpty()) {
            graphics.drawCenteredString(font, "Nothing matches", listX + listW / 2, listY + 8, 0x909090);
        }
        if (maxScroll() > 0) {
            int bar = Math.max(16, (int) (listH * (double) listH / (shown.size() * ROW)));
            int at = listY + (int) ((listH - bar) * (scroll / maxScroll()));
            graphics.fill(listX + listW - 4, listY, listX + listW, listY + listH, 0xFF202020);
            graphics.fill(listX + listW - 4, at, listX + listW, at + bar, 0xFFA0A0A0);
        }
    }

    private void drawRow(GuiGraphics graphics, Entry entry, int y, int mouseX, int mouseY) {
        boolean hover = mouseX >= listX && mouseX < listX + listW - 4 && mouseY >= Math.max(y, listY)
                && mouseY < Math.min(y + ROW, listY + listH);
        if (selected.contains(entry.id())) graphics.fill(listX, y, listX + listW - 4, y + ROW, 0x904A6FC0);
        else if (hover) graphics.fill(listX, y, listX + listW - 4, y + ROW, 0x30FFFFFF);

        LightProps.Resolved resolved = resolve(entry);
        if (entry.icon().isEmpty()) graphics.fill(listX + 5, y + 5, listX + 15, y + 15, 0xFF000000 | resolved.color());
        else graphics.renderItem(entry.icon(), listX + 2, y + 2);

        int right = listX + listW - 8;
        graphics.fill(right - 15, y + 3, right, y + 17, 0xFF000000);
        graphics.fill(right - 14, y + 4, right - 1, y + 16, 0xFF000000 | resolved.color());
        String mark = switch (resolved.origin()) {
            case CUSTOM -> "set";
            case AUTO -> "auto";
            case DEFAULT -> "";
        };
        String info = tab == Tab.GLASS ? mark : (mark.isEmpty() ? "" : mark + " ") + levelOf(entry);
        int infoX = right - 19 - font.width(info);
        graphics.drawString(font, info, infoX, y + 6,
                resolved.origin() == LightProps.Origin.CUSTOM ? 0xFFE070 : 0x90C8D0);

        int room = Math.max(10, infoX - listX - 26);
        graphics.drawString(font, font.plainSubstrByWidth(entry.name(), room), listX + 22, y + 2, 0xFFFFFF);
        graphics.drawString(font, font.plainSubstrByWidth(entry.id().toString(), room), listX + 22, y + 11, 0x808890);
    }

    private void drawPanel(GuiGraphics graphics) {
        String title = selected.isEmpty() ? shown.size() + " listed" : selected.size() + " selected";
        graphics.drawString(font, title, panelX, listY + 2, 0xFFFFFF);

        int top = squareY;
        for (int i = 0; i < square; i++) {
            int color = Mth.hsvToRgb(hue >= 1 ? 0 : hue, i / (float) (square - 1), 1) & 0xFFFFFF;
            graphics.fillGradient(panelX + i, top, panelX + i + 1, top + square, 0xFF000000 | color, 0xFF000000);
        }
        int hueX = panelX + square + 4;
        for (int j = 0; j < square; j++) {
            graphics.fill(hueX, top + j, hueX + 10, top + j + 1,
                    0xFF000000 | Mth.hsvToRgb(j / (float) square, 1, 1));
        }
        int markX = panelX + Math.round(saturation * (square - 1));
        int markY = top + Math.round((1 - brightness) * (square - 1));
        graphics.renderOutline(markX - 2, markY - 2, 5, 5, brightness > 0.5f ? 0xFF000000 : 0xFFFFFFFF);
        graphics.fill(hueX - 1, top + (int) (hue * (square - 1)), hueX + 11,
                top + (int) (hue * (square - 1)) + 1, 0xFFFFFFFF);
        graphics.fill(panelX + 110, squareY + square + 4, panelX + panelW, squareY + square + 20,
                0xFF000000 | pickedColor());

        for (int i = 0; i < SWATCHES.length; i++) {
            int x = swatchX(i), y = swatchY + (i / 9) * 12;
            graphics.fill(x, y, x + swatchSize(), y + 11, 0xFF000000 | SWATCHES[i]);
        }
        if (carried()) {
            graphics.drawString(font, "Brightness " + level, panelX, levelY, 0xFFFFFF);
            graphics.fill(panelX, levelY + 11, panelX + panelW, levelY + 17, 0xFF303030);
            graphics.fill(panelX, levelY + 11, panelX + Math.round(panelW * level / 15f), levelY + 17, 0xFFFFD060);
        } else if (tab == Tab.GLASS) {
            graphics.drawString(font, "White = clear", panelX, levelY, 0x909090);
        } else {
            graphics.drawString(font, "Click, Ctrl, Shift", panelX, levelY, 0x909090);
        }
    }

    private int swatchSize() {
        return Math.min(14, panelW / 9 - 1);
    }

    private int swatchX(int i) {
        return panelX + (i % 9) * (swatchSize() + 1);
    }

    // ---- input

    private double maxScroll() {
        return Math.max(0, shown.size() * ROW - listH);
    }

    private static boolean within(double mx, double my, int x, int y, int w, int h) {
        return mx >= x && mx < x + w && my >= y && my < y + h;
    }

    @Override
    public boolean mouseClicked(double mouseX, double mouseY, int button) {
        if (super.mouseClicked(mouseX, mouseY, button)) return true;
        if (tab == Tab.SETTINGS || button != 0) return false;
        setFocused(null);
        if (maxScroll() > 0 && within(mouseX, mouseY, listX + listW - 5, listY, 6, listH)) {
            drag = Drag.SCROLL;
        } else if (within(mouseX, mouseY, listX, listY, listW - 4, listH)) {
            int index = (int) ((mouseY - listY + scroll) / ROW);
            if (index < shown.size()) click(index, hasControlDown(), hasShiftDown());
            return true;
        } else if (within(mouseX, mouseY, panelX, squareY, square, square)) {
            drag = Drag.SQUARE;
        } else if (within(mouseX, mouseY, panelX + square + 3, squareY, 12, square)) {
            drag = Drag.HUE;
        } else if (carried() && within(mouseX, mouseY, panelX - 2, levelY + 9, panelW + 4, 10)) {
            drag = Drag.LEVEL;
        } else {
            for (int i = 0; i < SWATCHES.length; i++) {
                if (within(mouseX, mouseY, swatchX(i), swatchY + (i / 9) * 12, swatchSize(), 11)) {
                    pick(SWATCHES[i]);
                    applyColor(SWATCHES[i]);
                    return true;
                }
            }
            return false;
        }
        dragTo(mouseX, mouseY);
        return true;
    }

    private void click(int index, boolean control, boolean shift) {
        ResourceLocation id = shown.get(index).id();
        if (shift && anchor >= 0 && anchor < shown.size()) {
            if (!control) selected.clear();
            for (int i = Math.min(anchor, index); i <= Math.max(anchor, index); i++) selected.add(shown.get(i).id());
        } else {
            if (control) {
                if (!selected.remove(id)) selected.add(id);
            } else {
                selected.clear();
                selected.add(id);
            }
            anchor = index;
        }
        if (selected.contains(id)) {
            pick(resolve(shown.get(index)).color());
            if (carried()) level = levelOf(shown.get(index));
        }
    }

    private void dragTo(double mouseX, double mouseY) {
        float down = (float) Math.clamp((mouseY - squareY) / (square - 1), 0, 1);
        switch (drag) {
            case SQUARE -> {
                saturation = (float) Math.clamp((mouseX - panelX) / (square - 1), 0, 1);
                brightness = 1 - down;
                hex.setValue(ColorConfig.hex(pickedColor()));
            }
            case HUE -> {
                hue = Math.min(down, 0.999f);
                hex.setValue(ColorConfig.hex(pickedColor()));
            }
            case LEVEL -> level = (int) Math.clamp(Math.round((mouseX - panelX) / panelW * 15), 0, 15);
            case SCROLL -> scroll = Math.clamp((mouseY - listY) / listH * shown.size() * ROW - listH / 2.0, 0,
                    maxScroll());
            default -> {
            }
        }
    }

    @Override
    public boolean mouseDragged(double mouseX, double mouseY, int button, double dragX, double dragY) {
        if (drag != Drag.NONE) {
            dragTo(mouseX, mouseY);
            return true;
        }
        return super.mouseDragged(mouseX, mouseY, button, dragX, dragY);
    }

    @Override
    public boolean mouseReleased(double mouseX, double mouseY, int button) {
        Drag ended = drag;
        drag = Drag.NONE;
        if ((ended == Drag.SQUARE || ended == Drag.HUE) && !selected.isEmpty()) applyColor(pickedColor());
        if (ended == Drag.LEVEL) applyLevel();
        return super.mouseReleased(mouseX, mouseY, button);
    }

    @Override
    public boolean mouseScrolled(double mouseX, double mouseY, double scrollX, double scrollY) {
        if (tab != Tab.SETTINGS && within(mouseX, mouseY, listX, listY, listW, listH)) {
            scroll = Math.clamp(scroll - scrollY * ROW * 3, 0, maxScroll());
            return true;
        }
        return super.mouseScrolled(mouseX, mouseY, scrollX, scrollY);
    }

    @Override
    public boolean keyPressed(int key, int scan, int modifiers) {
        boolean enter = key == GLFW.GLFW_KEY_ENTER || key == GLFW.GLFW_KEY_KP_ENTER;
        if (enter && hex != null && hex.isFocused()) {
            applyHex();
            return true;
        }
        if (key == GLFW.GLFW_KEY_A && hasControlDown() && tab != Tab.SETTINGS
                && !(getFocused() instanceof EditBox)) {
            shown.forEach(entry -> selected.add(entry.id()));
            return true;
        }
        return super.keyPressed(key, scan, modifiers);
    }

    @Override
    public void onClose() {
        ColorConfig.save();
        minecraft.setScreen(parent);
    }

    @Override
    public boolean isPauseScreen() {
        return false;
    }

    // ---- for the audit client

    public void show(Tab next, String query, int selectCount) {
        switchTab(next);
        if (search != null) search.setValue(query);
        for (int i = 0; i < Math.min(selectCount, shown.size()); i++) click(i, true, false);
    }
}
