package org.pioneers.renderer.compat;

import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.Map;
import net.minecraft.resources.ResourceLocation;
import org.pioneers.renderer.PioneersRenderer;

/** Version specific: which Sodium shader files we replace, and where ours live. */
public final class SodiumShaders {
    private static final Map<String, String> REPLACED = Map.of(
            "blocks/block_layer_opaque.vsh", "terrain.vsh",
            "blocks/block_layer_opaque.fsh", "terrain.fsh");
    private static final Map<String, String> CACHE = new HashMap<>();

    private SodiumShaders() {
    }

    /** Our source for a Sodium shader id, or null to leave Sodium's alone. */
    public static synchronized String replacement(ResourceLocation id) {
        if (PioneersRenderer.DISABLED || !id.getNamespace().equals("sodium")) return null;
        String ours = REPLACED.get(id.getPath());
        if (ours == null) return null;
        return CACHE.computeIfAbsent(ours, SodiumShaders::read);
    }

    private static String read(String name) {
        String path = "assets/" + PioneersRenderer.ID + "/shaders/sodium/" + name;
        try (InputStream in = SodiumShaders.class.getClassLoader().getResourceAsStream(path)) {
            if (in == null) throw new IOException("missing " + path);
            return new String(in.readAllBytes(), StandardCharsets.UTF_8);
        } catch (IOException e) {
            throw new RuntimeException("Could not read shader " + path, e);
        }
    }
}
