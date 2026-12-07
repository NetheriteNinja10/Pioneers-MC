package org.pioneers.renderer.gui;

import java.util.function.BooleanSupplier;
import java.util.function.Consumer;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.components.Button;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.network.chat.Component;
import org.pioneers.renderer.RenderConfig;

/** Quality preset and one switch per feature. Changes apply at once and are saved when the screen closes. */
public final class RenderSettingsScreen extends Screen {
    private final Screen parent;

    public RenderSettingsScreen(Screen parent) {
        super(Component.literal("Pioneers Renderer"));
        this.parent = parent;
    }

    private static Component label(String name, boolean on) {
        return Component.literal(name + ": " + (on ? "On" : "Off"));
    }

    private void toggle(int column, int row, String name, BooleanSupplier get, Consumer<Boolean> set) {
        int x = width / 2 - 154 + column * 158, y = height / 6 + 30 + row * 24;
        addRenderableWidget(Button.builder(label(name, get.getAsBoolean()), button -> {
            set.accept(!get.getAsBoolean());
            button.setMessage(label(name, get.getAsBoolean()));
        }).bounds(x, y, 150, 20).build());
    }

    @Override
    protected void init() {
        RenderConfig.Data d = RenderConfig.settings;
        addRenderableWidget(Button.builder(Component.literal("Quality preset: " + d.preset), button -> {
            RenderConfig.Preset[] all = RenderConfig.Preset.values();
            RenderConfig.Preset current = RenderConfig.Preset.valueOf(d.preset);
            RenderConfig.apply(all[(current.ordinal() + 1) % all.length]);
            rebuildWidgets();
        }).bounds(width / 2 - 154, height / 6, 308, 20).build());
        toggle(0, 0, "Sky light", () -> d.skyLight, v -> d.skyLight = v);
        toggle(1, 0, "Sun and moon shadows", () -> d.shadows, v -> d.shadows = v);
        toggle(0, 1, "Entity shadows", () -> d.entityShadows, v -> d.entityShadows = v);
        toggle(1, 1, "Water", () -> d.water, v -> d.water = v);
        toggle(0, 2, "Bloom", () -> d.bloom, v -> d.bloom = v);
        toggle(1, 2, "God rays", () -> d.godRays, v -> d.godRays = v);
        toggle(0, 3, "Lens flare", () -> d.lensFlare, v -> d.lensFlare = v);
        toggle(1, 3, "Haze", () -> d.fog, v -> d.fog = v);
        toggle(0, 4, "Tone mapping and grading", () -> d.grading, v -> d.grading = v);
        addRenderableWidget(Button.builder(Component.literal("Light colours..."),
                button -> minecraft.setScreen(new LightEditorScreen(this))).bounds(width / 2 - 154 + 158, height / 6 + 30 + 4 * 24, 150, 20).build());
        addRenderableWidget(Button.builder(Component.literal("Done"), button -> onClose())
                .bounds(width / 2 - 100, height / 6 + 30 + 6 * 24, 200, 20).build());
    }

    @Override
    public void render(GuiGraphics graphics, int mouseX, int mouseY, float partialTick) {
        super.render(graphics, mouseX, mouseY, partialTick);
        graphics.drawCenteredString(font, title, width / 2, 20, 0xFFFFFF);
    }

    @Override
    public void onClose() {
        RenderConfig.save();
        minecraft.setScreen(parent);
    }
}
