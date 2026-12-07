package org.pioneers.renderer;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import net.fabricmc.loader.api.FabricLoader;

/** Quality presets and per-feature toggles (config/pioneers_renderer/renderer.json). */
public final class RenderConfig {
    public enum Preset { LOW, MEDIUM, HIGH, ULTRA }

    public static final class Data {
        public String preset = "MEDIUM";
        /** Time of day, weather and dimension aware colour of the sky light. */
        public boolean skyLight = true;
        public boolean shadows = true;
        /** Entities cast shadows too (their bounding boxes). */
        public boolean entityShadows = true;
        /** Rays per pixel for sun shadows: 1 is hard, more are softer. */
        public int shadowRays = 1;
        /** How far, in blocks, a shadow ray travels. */
        public int shadowDistance = 48;
        public float shadowStrength = 0.65f;

        /** Glow around bright parts of the picture. */
        public boolean bloom = true;
        public float bloomStrength = 0.35f;
        public float bloomThreshold = 0.8f;
        public int bloomLevels = 4;
        /** Light shafts through gaps in terrain and trees. */
        public boolean godRays = true;
        public float godRayStrength = 0.5f;
        public int godRaySteps = 24;
        public boolean lensFlare = true;
        public float flareStrength = 0.8f;
        /** Atmospheric haze, warmed towards the sun. */
        public boolean fog = true;
        public float fogStrength = 1.0f;
        /** Water: waves, fresnel sky reflection and sun glints. */
        public boolean water = true;
        public float waterStrength = 1.0f;
        /** Tone mapping and colour grading. */
        public boolean grading = true;
        public float exposure = 1.0f;
        public float contrast = 1.06f;
        public float saturation = 1.1f;
        public float vignette = 0.12f;
    }

    public static Data settings = new Data();

    private RenderConfig() {
    }

    private static Path file() {
        return FabricLoader.getInstance().getConfigDir().resolve("pioneers_renderer").resolve("renderer.json");
    }

    private static final Gson GSON = new GsonBuilder().setPrettyPrinting().create();

    public static void load() {
        try {
            Path file = file();
            if (Files.exists(file)) {
                Data read = GSON.fromJson(Files.readString(file), Data.class);
                if (read != null) settings = read;
            }
        } catch (IOException | RuntimeException e) {
            PioneersRenderer.LOGGER.error("Could not read {}; using defaults", file(), e);
        }
        save();
    }

    public static void save() {
        try {
            Files.createDirectories(file().getParent());
            Files.writeString(file(), GSON.toJson(settings));
        } catch (IOException e) {
            PioneersRenderer.LOGGER.error("Could not write {}", file(), e);
        }
    }

    /** Sets every quality knob from a preset; per-feature toggles stay as the player left them. */
    public static void apply(Preset preset) {
        settings.preset = preset.name();
        switch (preset) {
            case LOW -> {
                settings.shadowRays = 1;
                settings.shadowDistance = 24;
            }
            case MEDIUM -> {
                settings.shadowRays = 1;
                settings.shadowDistance = 48;
            }
            case HIGH -> {
                settings.shadowRays = 2;
                settings.shadowDistance = 64;
            }
            case ULTRA -> {
                settings.shadowRays = 4;
                settings.shadowDistance = 96;
            }
        }
    }
}
