package org.pioneers.renderer.compat;

import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import org.pioneers.renderer.PioneersRenderer;

/**
 * Version specific: patches vanilla core vertex shaders (entities, particles, item frames, the hand) so the light map
 * lookup goes through our coloured light. Anything that does not look like a light map user is left alone.
 */
public final class CoreShaders {
    private static String library;

    private CoreShaders() {
    }

    public static String patch(String name, String source) {
        if (PioneersRenderer.DISABLED || !source.contains("in vec3 Position;")) return source;
        String normal = source.contains("in vec3 Normal;") ? "Normal" : "vec3(0.0, 1.0, 0.0)";
        String call = "pr_lightmap(Sampler2, UV2, Position, " + normal + ")";
        String out = source
                .replace("texelFetch(Sampler2, UV2 / 16, 0)", call)
                .replace("minecraft_sample_lightmap(Sampler2, UV2)", call);
        if (out.equals(source)) return source;
        int main = out.indexOf("void main");
        if (main < 0) return source;
        PioneersRenderer.LOGGER.debug("Patched core shader {}", name);
        return out.substring(0, main) + library() + "\n" + out.substring(main);
    }

    private static synchronized String library() {
        if (library == null) {
            String path = "assets/" + PioneersRenderer.ID + "/shaders/include/colour_light.glsl";
            try (InputStream in = CoreShaders.class.getClassLoader().getResourceAsStream(path)) {
                if (in == null) throw new IOException("missing " + path);
                library = new String(in.readAllBytes(), StandardCharsets.UTF_8);
            } catch (IOException e) {
                throw new RuntimeException("Could not read " + path, e);
            }
        }
        return library;
    }
}
