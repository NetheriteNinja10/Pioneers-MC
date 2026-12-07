package org.pioneers.renderer.dev;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayDeque;
import java.util.List;
import java.util.Queue;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientTickEvents;
import net.minecraft.client.Minecraft;
import net.minecraft.client.Screenshot;
import net.minecraft.client.gui.screens.TitleScreen;
import net.minecraft.core.registries.Registries;
import net.minecraft.network.chat.Component;
import net.minecraft.world.Difficulty;
import net.minecraft.world.level.GameRules;
import net.minecraft.world.level.GameType;
import net.minecraft.world.level.LevelSettings;
import net.minecraft.world.level.WorldDataConfiguration;
import net.minecraft.world.level.levelgen.WorldOptions;
import net.minecraft.world.level.levelgen.presets.WorldPresets;
import org.pioneers.renderer.PioneersRenderer;

/**
 * Development only: -Dpioneers.renderer.autotest=<script file>. Creates a superflat creative world, then runs the
 * script one line per step: a slash command, "wait <ticks>", "shot <name>", "log <text>" or "quit".
 */
public final class AutoTest {
    private static final Queue<String> STEPS = new ArrayDeque<>();
    private static boolean created;
    private static int waiting;
    private static int settle;
    private static boolean keepScreen;

    private AutoTest() {
    }

    public static void init() {
        String file = System.getProperty("pioneers.renderer.autotest");
        if (file == null) return;
        try {
            for (String line : Files.readAllLines(Path.of(file))) {
                line = line.strip();
                if (!line.isEmpty() && !line.startsWith("#")) STEPS.add(line);
            }
        } catch (IOException e) {
            PioneersRenderer.LOGGER.error("autotest: cannot read {}", file, e);
            return;
        }
        ClientTickEvents.END_CLIENT_TICK.register(AutoTest::tick);
    }

    private static void tick(Minecraft mc) {
        mc.options.pauseOnLostFocus = false;
        if (mc.level == null || mc.player == null) {
            if (!created && mc.screen instanceof TitleScreen) {
                created = true;
                create(mc);
            }
            return;
        }
        mc.options.pauseOnLostFocus = false;
        if (mc.screen != null && !keepScreen) mc.setScreen(null);
        if (settle < 200) {
            settle++; // let chunks arrive and the light volumes fill
            return;
        }
        if (waiting > 0) {
            waiting--;
            return;
        }
        String step = STEPS.poll();
        if (step == null) return;
        PioneersRenderer.LOGGER.info("autotest: {}", step);
        if (step.equals("clear chat")) {
            mc.gui.getChat().clearMessages(true);
            mc.options.hideGui = false;
        } else if (step.equals("screen settings")) {
            keepScreen = true;
            mc.options.hideGui = false;
            mc.setScreen(new org.pioneers.renderer.gui.RenderSettingsScreen(null));
        } else if (step.equals("screen editor")) {
            keepScreen = true;
            mc.options.hideGui = false;
            mc.setScreen(new org.pioneers.renderer.gui.LightEditorScreen(null));
        } else if (step.equals("screen close")) {
            keepScreen = false;
            mc.setScreen(null);
        } else if (step.startsWith("preset ")) {
            org.pioneers.renderer.RenderConfig.apply(org.pioneers.renderer.RenderConfig.Preset.valueOf(step.substring(7).strip()));
        } else if (step.equals("fps")) {
            mc.options.enableVsync().set(false);
            mc.options.framerateLimit().set(260);
            PioneersRenderer.LOGGER.info("autotest: fps {}", mc.getFps());
        } else if (step.equals("log hide gui")) {
            mc.options.hideGui = true;
        } else if (step.startsWith("/")) {
            mc.player.connection.sendCommand(step.substring(1));
        } else if (step.startsWith("wait ")) {
            waiting = Integer.parseInt(step.substring(5).strip());
        } else if (step.startsWith("shot ")) {
            String name = step.substring(5).strip() + ".png";
            Screenshot.grab(mc.gameDirectory, name, mc.getMainRenderTarget(), msg -> PioneersRenderer.LOGGER
                    .info("autotest: screenshot {}", msg.getString()));
        } else if (step.startsWith("log ")) {
            PioneersRenderer.LOGGER.info("autotest: {}", step.substring(4));
        } else if (step.equals("quit")) {
            mc.stop();
        }
    }

    private static void create(Minecraft mc) {
        String name = "pr_test_" + System.currentTimeMillis();
        LevelSettings settings = new LevelSettings(name, GameType.CREATIVE, false, Difficulty.EASY, true,
                new GameRules(), WorldDataConfiguration.DEFAULT);
        mc.createWorldOpenFlows().createFreshLevel(name, settings, WorldOptions.defaultWithRandomSeed(),
                registries -> registries.registryOrThrow(Registries.WORLD_PRESET).getHolderOrThrow(WorldPresets.FLAT)
                        .value().createWorldDimensions(),
                new TitleScreen());
    }
}
