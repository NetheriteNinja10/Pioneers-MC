package org.pioneers.luxvoxy;

import com.mojang.blaze3d.platform.InputConstants;
import net.minecraft.client.KeyMapping;
import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.server.packs.resources.ResourceManagerReloadListener;
import net.neoforged.api.distmarker.Dist;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.ModContainer;
import net.neoforged.fml.common.Mod;
import net.neoforged.neoforge.client.event.ClientTickEvent;
import net.neoforged.neoforge.client.event.RegisterClientReloadListenersEvent;
import net.neoforged.neoforge.client.event.RegisterKeyMappingsEvent;
import net.neoforged.neoforge.client.gui.IConfigScreenFactory;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.event.level.ChunkEvent;
import org.lwjgl.glfw.GLFW;
import org.pioneers.luxvoxy.color.ColorConfig;
import org.pioneers.luxvoxy.color.ColorLighting;
import org.pioneers.luxvoxy.color.LightProps;
import org.pioneers.luxvoxy.gui.LightEditorScreen;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

@Mod(value = LuxVoxy.ID, dist = Dist.CLIENT)
public final class LuxVoxy {
    public static final String ID = "luxvoxy";
    public static final Logger LOGGER = LoggerFactory.getLogger("LuxVoxy");
    /** -Dluxvoxy.disable=true turns the mod's rendering off, to compare with and without. */
    public static final boolean DISABLED = Boolean.getBoolean("luxvoxy.disable");

    private static final KeyMapping EDITOR = new KeyMapping("key.luxvoxy.editor", InputConstants.Type.KEYSYM,
            GLFW.GLFW_KEY_PERIOD, "key.categories.luxvoxy");

    public LuxVoxy(IEventBus modBus, ModContainer container) {
        ColorConfig.load();
        modBus.addListener((RegisterKeyMappingsEvent event) -> event.register(EDITOR));
        modBus.addListener((RegisterClientReloadListenersEvent event) ->
                event.registerReloadListener((ResourceManagerReloadListener) resources -> {
                    LightProps.invalidateTextures();
                    ColorLighting.refresh();
                }));
        container.registerExtensionPoint(IConfigScreenFactory.class,
                (IConfigScreenFactory) (mod, parent) -> new LightEditorScreen(parent));

        NeoForge.EVENT_BUS.addListener((ClientTickEvent.Post event) -> {
            Minecraft minecraft = Minecraft.getInstance();
            while (EDITOR.consumeClick()) {
                if (minecraft.screen == null) minecraft.setScreen(new LightEditorScreen(null));
            }
            // free the volumes once there is no world to draw
            if (minecraft.level == null) ColorLighting.close();
        });
        NeoForge.EVENT_BUS.addListener((ChunkEvent.Load event) -> {
            if (event.getLevel() instanceof ClientLevel level) {
                ColorLighting.chunkLoaded(level, event.getChunk().getPos().x, event.getChunk().getPos().z);
            }
        });
    }
}
