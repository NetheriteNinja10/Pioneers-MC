package org.pioneers.renderer.color;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.TreeMap;
import java.util.stream.Stream;
import net.fabricmc.loader.api.FabricLoader;
import org.pioneers.renderer.PioneersRenderer;

/**
 * What the editor edits: the settings and the light colours. The colours are also what a preset stores.
 * Colours are 0xRRGGBB. Only what differs from the palette is written down.
 */
public final class ColorConfig {
    public static final class Settings {
        public boolean enabled = true;
        public boolean movingLights = true;
        public boolean sunThroughGlass = true;
        public float strength = 1.0f;
        public int rangeChunks = 10;
    }

    /** A light carried by an item or entity: either part may be left to the defaults. */
    public static final class Source {
        public Integer color;
        public Integer level;

        public boolean isEmpty() {
            return color == null && level == null;
        }

        Source copy() {
            Source copy = new Source();
            copy.color = color;
            copy.level = level;
            return copy;
        }
    }

    public static final class Lights {
        public Palette.Style style = Palette.Style.DEFAULT;
        public boolean autoDetect;
        public final TreeMap<String, Integer> blocks = new TreeMap<>();
        public final TreeMap<String, Source> items = new TreeMap<>();
        public final TreeMap<String, Source> entities = new TreeMap<>();
        public final TreeMap<String, Integer> filters = new TreeMap<>();

        public boolean hasOverrides() {
            return !blocks.isEmpty() || !items.isEmpty() || !entities.isEmpty() || !filters.isEmpty();
        }
    }

    public record Preset(String name, boolean builtIn, Palette.Style style, boolean autoDetect) {
    }

    private static final List<Preset> BUILT_IN = List.of(
            new Preset("Default", true, Palette.Style.DEFAULT, false),
            new Preset("Auto detect", true, Palette.Style.DEFAULT, true),
            new Preset("Vivid", true, Palette.Style.VIVID, false),
            new Preset("Soft", true, Palette.Style.SOFT, false),
            new Preset("Warm only", true, Palette.Style.WARM, false));

    private static final Gson GSON = new GsonBuilder().setPrettyPrinting().create();

    public static final Settings settings = new Settings();
    private static Lights lights = new Lights();

    private ColorConfig() {
    }

    public static Lights lights() {
        return lights;
    }

    private static Path directory() {
        return FabricLoader.getInstance().getConfigDir().resolve("pioneers_renderer");
    }

    private static Path activeFile() {
        return directory().resolve("lights.json");
    }

    private static Path presetDirectory() {
        return directory().resolve("presets");
    }

    public static void load() {
        Path file = activeFile();
        if (!Files.isRegularFile(file)) return;
        try {
            JsonObject root = JsonParser.parseString(Files.readString(file)).getAsJsonObject();
            if (root.has("settings")) {
                Settings read = GSON.fromJson(root.get("settings"), Settings.class);
                settings.enabled = read.enabled;
                settings.movingLights = read.movingLights;
                settings.sunThroughGlass = read.sunThroughGlass;
                settings.strength = Math.clamp(read.strength, 0f, 1f);
                settings.rangeChunks = Math.clamp(read.rangeChunks, 4, 12);
            }
            if (root.has("lights")) lights = fromJson(root.getAsJsonObject("lights"));
        } catch (IOException | RuntimeException e) {
            PioneersRenderer.LOGGER.error("Could not read {}; using the default light colours", file, e);
        }
    }

    public static void save() {
        JsonObject root = new JsonObject();
        root.add("settings", GSON.toJsonTree(settings));
        root.add("lights", toJson(lights));
        write(activeFile(), root);
    }

    public static List<Preset> presets() {
        List<Preset> all = new ArrayList<>(BUILT_IN);
        Path directory = presetDirectory();
        if (Files.isDirectory(directory)) {
            try (Stream<Path> files = Files.list(directory)) {
                files.map(path -> path.getFileName().toString())
                        .filter(name -> name.endsWith(".json"))
                        .map(name -> name.substring(0, name.length() - 5))
                        .sorted(String.CASE_INSENSITIVE_ORDER)
                        .forEach(name -> all.add(new Preset(name, false, Palette.Style.DEFAULT, false)));
            } catch (IOException e) {
                PioneersRenderer.LOGGER.error("Could not list light presets", e);
            }
        }
        return all;
    }

    /** Replaces the colours with the preset's. Built-in presets carry no per-source colours of their own. */
    public static boolean applyPreset(Preset preset) {
        if (preset.builtIn()) {
            Lights fresh = new Lights();
            fresh.style = preset.style();
            fresh.autoDetect = preset.autoDetect();
            lights = fresh;
            return true;
        }
        try {
            Path file = presetDirectory().resolve(preset.name() + ".json");
            lights = fromJson(JsonParser.parseString(Files.readString(file)).getAsJsonObject());
            return true;
        } catch (IOException | RuntimeException e) {
            PioneersRenderer.LOGGER.error("Could not load light preset {}", preset.name(), e);
            return false;
        }
    }

    /** @return the name saved under, or null if the name has nothing usable in it or the write failed */
    public static String savePreset(String requested) {
        String name = requested.replaceAll("[^A-Za-z0-9 _()\\-]", "").trim();
        if (name.isEmpty() || BUILT_IN.stream().anyMatch(p -> p.name().equalsIgnoreCase(name))) return null;
        return write(presetDirectory().resolve(name + ".json"), toJson(lights)) ? name : null;
    }

    public static boolean deletePreset(Preset preset) {
        if (preset.builtIn()) return false;
        try {
            return Files.deleteIfExists(presetDirectory().resolve(preset.name() + ".json"));
        } catch (IOException e) {
            PioneersRenderer.LOGGER.error("Could not delete light preset {}", preset.name(), e);
            return false;
        }
    }

    private static boolean write(Path file, JsonObject json) {
        try {
            Files.createDirectories(file.getParent());
            Files.writeString(file, GSON.toJson(json), StandardCharsets.UTF_8);
            return true;
        } catch (IOException e) {
            PioneersRenderer.LOGGER.error("Could not write {}", file, e);
            return false;
        }
    }

    public static String hex(int color) {
        return String.format(Locale.ROOT, "#%06X", color & 0xFFFFFF);
    }

    /** @return 0xRRGGBB, or -1 when the text is not six hex digits */
    public static int parseHex(String text) {
        String digits = text.startsWith("#") ? text.substring(1) : text;
        if (!digits.matches("[0-9a-fA-F]{6}")) return -1;
        return Integer.parseInt(digits, 16);
    }

    private static JsonObject toJson(Lights source) {
        JsonObject json = new JsonObject();
        json.addProperty("style", source.style.name());
        json.addProperty("autoDetect", source.autoDetect);
        json.add("blocks", colorsToJson(source.blocks));
        json.add("items", sourcesToJson(source.items));
        json.add("entities", sourcesToJson(source.entities));
        json.add("glass", colorsToJson(source.filters));
        return json;
    }

    private static JsonObject colorsToJson(Map<String, Integer> colors) {
        JsonObject json = new JsonObject();
        colors.forEach((id, color) -> json.addProperty(id, hex(color)));
        return json;
    }

    private static JsonObject sourcesToJson(Map<String, Source> sources) {
        JsonObject json = new JsonObject();
        sources.forEach((id, source) -> {
            JsonObject entry = new JsonObject();
            if (source.color != null) entry.addProperty("color", hex(source.color));
            if (source.level != null) entry.addProperty("level", source.level);
            json.add(id, entry);
        });
        return json;
    }

    private static Lights fromJson(JsonObject json) {
        Lights read = new Lights();
        if (json.has("style")) read.style = Palette.Style.byName(json.get("style").getAsString());
        if (json.has("autoDetect")) read.autoDetect = json.get("autoDetect").getAsBoolean();
        colorsFromJson(json.getAsJsonObject("blocks"), read.blocks);
        colorsFromJson(json.getAsJsonObject("glass"), read.filters);
        sourcesFromJson(json.getAsJsonObject("items"), read.items);
        sourcesFromJson(json.getAsJsonObject("entities"), read.entities);
        return read;
    }

    private static void colorsFromJson(JsonObject json, Map<String, Integer> into) {
        if (json == null) return;
        for (Map.Entry<String, JsonElement> entry : json.entrySet()) {
            int color = parseHex(entry.getValue().getAsString());
            if (color >= 0) into.put(entry.getKey(), color);
        }
    }

    private static void sourcesFromJson(JsonObject json, Map<String, Source> into) {
        if (json == null) return;
        for (Map.Entry<String, JsonElement> entry : json.entrySet()) {
            JsonObject value = entry.getValue().getAsJsonObject();
            Source source = new Source();
            if (value.has("color")) {
                int color = parseHex(value.get("color").getAsString());
                if (color >= 0) source.color = color;
            }
            if (value.has("level")) source.level = Math.clamp(value.get("level").getAsInt(), 0, 15);
            if (!source.isEmpty()) into.put(entry.getKey(), source);
        }
    }
}
