package org.pioneers.renderer;

import com.mojang.blaze3d.platform.InputConstants;
import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientChunkEvents;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientTickEvents;
import net.fabricmc.fabric.api.client.keybinding.v1.KeyBindingHelper;
import net.fabricmc.fabric.api.resource.ResourceManagerHelper;
import net.fabricmc.fabric.api.resource.SimpleSynchronousResourceReloadListener;
import net.minecraft.client.KeyMapping;
import net.minecraft.client.Minecraft;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.resources.ResourceManager;
import org.lwjgl.glfw.GLFW;
import org.pioneers.renderer.color.ColorConfig;
import org.pioneers.renderer.color.ColorLighting;
import org.pioneers.renderer.color.LightProps;
import org.pioneers.renderer.gui.LightEditorScreen;
import org.pioneers.renderer.gui.RenderSettingsScreen;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

public final class PioneersRenderer implements ClientModInitializer {
    public static final String ID = "pioneers_renderer";
    public static final Logger LOGGER = LoggerFactory.getLogger("PioneersRenderer");
    /** -Dpioneers.renderer.disable=true turns the mod's rendering off, to compare with and without. */
    public static final boolean DISABLED = Boolean.getBoolean("pioneers.renderer.disable");

    private static final KeyMapping EDITOR = KeyBindingHelper.registerKeyBinding(new KeyMapping(
            "key.pioneers_renderer.editor", InputConstants.Type.KEYSYM, GLFW.GLFW_KEY_PERIOD,
            "key.categories.pioneers_renderer"));

    private static final KeyMapping SETTINGS = KeyBindingHelper.registerKeyBinding(new KeyMapping(
            "key.pioneers_renderer.settings", InputConstants.Type.KEYSYM, GLFW.GLFW_KEY_COMMA,
            "key.categories.pioneers_renderer"));

    @Override
    public void onInitializeClient() {
        ColorConfig.load();
        RenderConfig.load();
        if (System.getProperty("pioneers.renderer.autotest") != null) org.pioneers.renderer.dev.AutoTest.init();
        ResourceManagerHelper.get(PackType.CLIENT_RESOURCES).registerReloadListener(new Reload());

        ClientTickEvents.END_CLIENT_TICK.register(minecraft -> {
            while (EDITOR.consumeClick()) {
                if (minecraft.screen == null) minecraft.setScreen(new LightEditorScreen(null));
            }
            while (SETTINGS.consumeClick()) {
                if (minecraft.screen == null) minecraft.setScreen(new RenderSettingsScreen(null));
            }
            // free the volumes once there is no world to draw
            if (minecraft.level == null) ColorLighting.close();
        });
        ClientChunkEvents.CHUNK_LOAD.register((level, chunk) ->
                ColorLighting.chunkLoaded(level, chunk.getPos().x, chunk.getPos().z));
    }

    private static final class Reload implements SimpleSynchronousResourceReloadListener {
        @Override
        public ResourceLocation getFabricId() {
            return ResourceLocation.fromNamespaceAndPath(ID, "colour_light");
        }

        @Override
        public void onResourceManagerReload(ResourceManager resources) {
            LightProps.invalidateTextures();
            ColorLighting.refresh();
        }
    }
}
