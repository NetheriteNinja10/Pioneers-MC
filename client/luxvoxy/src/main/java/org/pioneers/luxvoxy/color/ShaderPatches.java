package org.pioneers.luxvoxy.color;

import java.util.List;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import org.pioneers.luxvoxy.LuxVoxy;

/**
 * Adds coloured light to shader sources: Sodium's terrain shaders (including every Luxium replacement) and
 * the core shaders that light entities, block entities and particles from the lightmap.
 *
 * Light brightness stays whatever the game and Luxium computed. The part of it that block light adds over the
 * sky is recoloured with the colour from the volume, so unlit and sunlit surfaces keep their look.
 */
public final class ShaderPatches {
    private static final Pattern MAIN = Pattern.compile("void\\s+main\\s*\\(\\s*(void)?\\s*\\)\\s*\\{");
    private static final Pattern SUNLIGHT =
            Pattern.compile("diffuseColor\\.rgb \\*= shadowLight \\+ lightDelta \\* (\\w+);");

    private static final String COMMON = """
            uniform ivec4 luxcl_mode; // x: on, y: sunlight through glass, z: first person hand
            uniform sampler3D luxcl_static;
            uniform sampler3D luxcl_dynamic;
            uniform vec3 luxcl_staticOffset;
            uniform vec3 luxcl_dynamicOffset;
            uniform vec4 luxcl_range;
            uniform float luxcl_strength;

            // rgb: colour of the light here, a: how much of it applies; moving: brightness of moving lights, 0..1
            vec4 luxcl_sample(vec3 p, out float moving) {
                vec3 q = abs(p);
                float fade = (1.0 - smoothstep(luxcl_range.x, luxcl_range.y, max(q.x, q.z)))
                        * (1.0 - smoothstep(luxcl_range.z, luxcl_range.w, q.y));
                vec4 fixedLight = vec4(0.0);
                if (fade > 0.0) {
                    fixedLight = textureLod(luxcl_static,
                            (p + luxcl_staticOffset) / vec3(textureSize(luxcl_static, 0)), 0.0);
                }
                vec4 carried = textureLod(luxcl_dynamic,
                        (p + luxcl_dynamicOffset) / vec3(textureSize(luxcl_dynamic, 0)), 0.0);
                moving = carried.a;
                vec4 both = max(fixedLight, carried);
                if (both.a < 0.001) return vec4(1.0, 1.0, 1.0, 0.0);
                float weight = max(clamp(fixedLight.a * 64.0, 0.0, 1.0) * fade, clamp(carried.a * 64.0, 0.0, 1.0));
                return vec4(clamp(both.rgb / both.a, 0.0, 1.0), weight * luxcl_strength);
            }

            vec3 luxcl_recolor(vec3 full, vec3 zero, vec4 tint) {
                vec3 added = max(full - zero, vec3(0.0));
                return mix(full, zero + max(added.r, max(added.g, added.b)) * tint.rgb, tint.a);
            }
            """;

    private static final String NORMALS = """
            vec3 luxcl_normal(uint face) {
                if (face == 1u) return vec3(0.0, -1.0, 0.0);
                if (face == 2u) return vec3(0.0, 1.0, 0.0);
                if (face == 3u) return vec3(0.0, 0.0, -1.0);
                if (face == 4u) return vec3(0.0, 0.0, 1.0);
                if (face == 5u) return vec3(-1.0, 0.0, 0.0);
                if (face == 6u) return vec3(1.0, 0.0, 0.0);
                return vec3(0.0);
            }
            """;

    private static final String TERRAIN_VERTEX = """
            out vec3 luxcl_relPos;
            flat out uint luxcl_face;
            vec4 luxcl_tint;

            void luxcl_terrain(vec3 p, uint face) {
                luxcl_relPos = p;
                luxcl_face = face;
                luxcl_tint = vec4(1.0, 1.0, 1.0, 0.0);
                if (luxcl_mode.x == 0) return;
                float moving;
                luxcl_tint = luxcl_sample(p + luxcl_normal(face) * 0.5, moving);
                if (moving > 0.0) {
                    _vert_tex_light_coord.x = max(_vert_tex_light_coord.x, (moving * 240.0 + 8.0) / 256.0);
                }
            }

            vec4 luxcl_lightmap(sampler2D map, vec2 coord) {
                vec4 full = texture(map, coord);
                if (luxcl_tint.a > 0.0) {
                    full.rgb = luxcl_recolor(full.rgb, texture(map, vec2(0.5 / 16.0, coord.y)).rgb, luxcl_tint);
                }
                return full;
            }
            """;

    private static final String SUN_THROUGH_GLASS = """
            uniform sampler3D luxcl_filter;
            uniform sampler3D luxcl_coarse;
            uniform vec3 luxcl_sunDir;
            in vec3 luxcl_relPos;
            flat in uint luxcl_face;

            // multiplies up the glass between this point and the sun, skipping sections that have none
            vec3 luxcl_sunTint() {
                vec3 dir = normalize(luxcl_sunDir);
                vec3 start = luxcl_relPos + luxcl_normal(luxcl_face) * 0.02 + dir * 0.01;
                vec3 inverse_ = 1.0 / max(abs(dir), vec3(0.0001));
                vec3 ahead = step(vec3(0.0), dir);
                vec3 blocks = vec3(textureSize(luxcl_filter, 0));
                vec3 sections = vec3(textureSize(luxcl_coarse, 0));
                vec3 tint = vec3(1.0);
                float t = 0.0;
                for (int i = 0; i < 80 && t < 64.0; i++) {
                    vec3 p = start + dir * t;
                    if (max(abs(p.x), abs(p.z)) > luxcl_range.y || abs(p.y) > luxcl_range.w) break;
                    vec3 world = p + luxcl_staticOffset;
                    float stride = 16.0;
                    if (texelFetch(luxcl_coarse, ivec3(mod(floor(world / 16.0), sections)), 0).r > 0.5) {
                        stride = 1.0;
                        vec4 glass = texelFetch(luxcl_filter, ivec3(mod(floor(world), blocks)), 0);
                        if (glass.a > 0.5) tint *= glass.rgb;
                    }
                    vec3 local = world - floor(world / stride) * stride;
                    vec3 toEdge = mix(local, vec3(stride) - local, ahead) * inverse_;
                    t += min(toEdge.x, min(toEdge.y, toEdge.z)) + 0.001;
                }
                return mix(vec3(1.0), tint, luxcl_strength);
            }
            """;

    private static volatile boolean terrainVertex;

    private ShaderPatches() {
    }

    /** True once a Sodium terrain shader carries the patch, for the audit client. */
    public static boolean terrainPatched() {
        return terrainVertex;
    }

    /** A Sodium shader source before its imports are expanded. */
    public static String sodium(String source) {
        String clean = source.replace("\r", "");
        try {
            if (clean.contains("_vert_init();") && MAIN.matcher(clean).find()) {
                terrainVertex = false;
                String patched = terrainVertex(clean);
                terrainVertex = true;
                return patched;
            }
            // its inputs only exist if the vertex shader loaded just before took the patch
            if (terrainVertex && SUNLIGHT.matcher(clean).find()) return terrainFragment(clean);
        } catch (IllegalStateException e) {
            LuxVoxy.LOGGER.error("Could not add coloured light to a terrain shader; Luxium or Sodium changed", e);
        }
        return source;
    }

    private static String terrainVertex(String source) {
        String out = source.replace("_vert_init();", "_vert_init();\n    luxcl_terrain(_vert_position + u_RegionOffset"
                + " + vec3(uvec3(_draw_id) >> uvec3(5u, 0u, 2u) & uvec3(7u, 3u, 7u)) * 16.0,"
                + " (_material_params >> 3u) & 7u);");
        // Luxium's own shading: recolour the two lighting endpoints before they are combined
        String anchor = "vec3 vertexFactor = _vert_color.rgb;";
        if (out.contains(anchor) && out.contains("shadowLight") && out.contains("litLight")) {
            String lut = out.contains("luxium_sample_celestial_lut(") ? "luxium_sample_celestial_lut"
                    : out.contains("neo_sample_lut_endpoint(") ? "neo_sample_lut_endpoint" : null;
            String sky = out.contains("bool skyActive") ? "skyActive"
                    : out.contains("u_LuxiumNeoSkyInlineActive") ? "u_LuxiumNeoSkyInlineActive != 0" : null;
            if (lut == null || sky == null || !out.contains("skyCoord")) {
                throw new IllegalStateException("Unknown Luxium lighting");
            }
            out = out.replace(anchor, """
                    if (luxcl_tint.a > 0.0) {
                        vec2 luxcl_dark = vec2(0.5 / 16.0, skyCoord.y);
                        vec2 luxcl_here = skyCoord;
                        if (%2$s) {
                            vec3 luxcl_a = %1$s(luxcl_dark, normalCode, 0.0).rgb;
                            vec3 luxcl_b = %1$s(luxcl_dark, normalCode, 1.0).rgb;
                            vec3 luxcl_c = %1$s(luxcl_here, normalCode, 0.0).rgb;
                            vec3 luxcl_d = %1$s(luxcl_here, normalCode, 1.0).rgb;
                            shadowLight += luxcl_recolor(luxcl_c, luxcl_a, luxcl_tint) - luxcl_c;
                            litLight += luxcl_recolor(luxcl_d, luxcl_b, luxcl_tint) - luxcl_d;
                        } else {
                            vec3 luxcl_c = texture(u_LightTex, luxcl_here).rgb;
                            vec3 luxcl_change = luxcl_recolor(luxcl_c, texture(u_LightTex, luxcl_dark).rgb,
                                    luxcl_tint) - luxcl_c;
                            shadowLight += luxcl_change;
                            litLight += luxcl_change;
                        }
                    }
                    """.formatted(lut, sky) + anchor);
        }
        // plain lightmap shading, vanilla Sodium style
        out = out.replace("texture(u_LightTex, _vert_tex_light_coord)",
                "luxcl_lightmap(u_LightTex, _vert_tex_light_coord)");
        out = out.replace("texture(u_LuxiumBlockOnlyLightTex, _vert_tex_light_coord)",
                "luxcl_lightmap(u_LuxiumBlockOnlyLightTex, _vert_tex_light_coord)");
        return afterImports(out, COMMON + NORMALS + TERRAIN_VERTEX);
    }

    private static String terrainFragment(String source) {
        Matcher matcher = SUNLIGHT.matcher(source);
        if (!matcher.find()) throw new IllegalStateException("No sunlight line");
        String out = source.substring(0, matcher.start())
                + "if (luxcl_mode.y != 0 && " + matcher.group(1) + " > 0.0) lightDelta *= luxcl_sunTint();\n    "
                + source.substring(matcher.start());
        return afterImports(out, COMMON + NORMALS + SUN_THROUGH_GLASS);
    }

    /** After the last import, and past any #if that import sits in, or the block could be compiled out. */
    private static String afterImports(String source, String block) {
        int depth = 0;
        int at = -1;
        boolean imported = false;
        for (int start = 0; start < source.length(); ) {
            int end = source.indexOf('\n', start);
            end = end < 0 ? source.length() : end + 1;
            String line = source.substring(start, end).strip();
            if (line.startsWith("#if")) depth++;
            else if (line.startsWith("#endif")) depth--;
            else if (line.startsWith("#import ")) imported = true;
            if (imported && depth == 0) {
                at = end;
                imported = false;
            }
            start = end;
        }
        if (at < 0) throw new IllegalStateException("No #import line");
        return source.substring(0, at) + block + source.substring(at);
    }

    private static final String[] CORE_SHADERS = {
            "rendertype_entity", "rendertype_armor", "rendertype_item_entity", "rendertype_solid", "rendertype_cutout",
            "rendertype_translucent", "rendertype_tripwire", "rendertype_leash", "particle", "luxium_entity",
    };

    /** A preprocessed core vertex shader, as the lines about to be handed to GL. */
    public static List<String> core(String name, List<String> lines) {
        String path = name.startsWith("minecraft:") ? name.substring(10) : name;
        // Luxium compiles the entity shaders under this folder, for the world and the hand alike
        if (path.startsWith("luxium_hand/")) path = path.substring("luxium_hand/".length());
        boolean ours = false;
        for (String prefix : CORE_SHADERS) ours |= path.startsWith(prefix);
        if (!ours) return lines;
        String source = String.join("", lines).replace("\r", "");
        if (source.contains("luxcl_prepare")) return lines;
        if (!declares(source, "in", "ivec2", "UV2") || !declares(source, "in", "vec3", "Position")
                || !declares(source, "in", "vec4", "Color") || !declares(source, "uniform", "sampler2D", "Sampler2")) {
            return lines;
        }
        Matcher main = MAIN.matcher(source);
        if (!main.find()) return lines;
        // declarations go before the first main; the last one is the one GL enters
        int start = main.start(), entry = main.start(), body = main.end();
        if (main.find()) {
            // two mains only make sense when the first is renamed and wrapped, as Luxium does
            if (!source.contains("#define main ")) return lines;
            do {
                entry = main.start();
                body = main.end();
            } while (main.find());
        }

        String position = declares(source, "uniform", "vec3", "ChunkOffset") ? "(Position + ChunkOffset)" : "Position";
        if (declares(source, "in", "vec3", "Normal")) position += " + Normal * 0.3";
        // Flames drawn on a burning mob are block 15 with no sky, and are the light rather than lit by it.
        // Particles also glow at full on both; a mob at full on both may just be standing by a bright light.
        String selfLit = " || (UV2.x >= 240 && UV2.y == 0)";
        if (path.startsWith("particle")) selfLit += " || (UV2.x >= 240 && UV2.y >= 240)";

        // Where the light leaves the vertex shader on its own, recolour it there: Luxium adds sunlight on top
        // and that must keep its own colour. Elsewhere it is already mixed into the vertex colour.
        boolean ownLightMap = out(source, "lightMapColor");
        boolean handLight = out(source, "luxiumHandFullLight") && out(source, "luxiumHandSkyLight")
                && declares(source, "uniform", "int", "LuxiumHandActive");
        String vertexColour = ownLightMap ? "" : """
                    if (luxcl_tint.a <= 0.0%s) return;
                    vec3 full = texelFetch(Sampler2, luxcl_uv2 / 16, 0).rgb;
                    vec3 zero = texelFetch(Sampler2, ivec2(0, luxcl_uv2.y / 16), 0).rgb;
                    luxcl_color.rgb *= min(luxcl_recolor(full, zero, luxcl_tint) / max(full, vec3(0.02)), vec3(4.0));
                """.formatted(handLight ? " || LuxiumHandActive != 0" : "");

        String block = COMMON + """
                ivec2 luxcl_uv2;
                vec4 luxcl_color;
                vec4 luxcl_tint = vec4(1.0, 1.0, 1.0, 0.0);

                void luxcl_prepare() {
                    luxcl_uv2 = UV2;
                    luxcl_color = Color;
                    if (luxcl_mode.x == 0%s) return;
                    vec3 at = luxcl_mode.z != 0 ? vec3(0.0, -0.4, 0.0) : %s;
                    float moving;
                    luxcl_tint = luxcl_sample(at, moving);
                    if (moving > 0.0) luxcl_uv2.x = max(UV2.x, int(moving * 240.0 + 0.5));
                %s}
                #define UV2 luxcl_uv2
                #define Color luxcl_color
                """.formatted(selfLit, position, vertexColour);

        StringBuilder finish = new StringBuilder("\nvoid luxcl_finish() {\n    if (luxcl_tint.a <= 0.0) return;\n");
        if (ownLightMap) {
            String zero = out(source, "skyOnlyLightMapColor") ? "skyOnlyLightMapColor.rgb"
                    : "texelFetch(Sampler2, ivec2(0, UV2.y / 16), 0).rgb";
            recolour(finish, "lightMapColor", zero);
            if (out(source, "blockOnlyLightMapColor") && out(source, "zeroBlockOnlyLightMapColor")) {
                recolour(finish, "blockOnlyLightMapColor", "zeroBlockOnlyLightMapColor.rgb");
            }
        }
        if (handLight) {
            finish.append("    if (LuxiumHandActive == 0) return;\n");
            recolour(finish, "luxiumHandFullLight", "luxiumHandSkyLight.rgb");
            if (out(source, "luxiumHandBlockLight") && out(source, "luxiumHandZeroBlockLight")) {
                recolour(finish, "luxiumHandBlockLight", "luxiumHandZeroBlockLight.rgb");
            }
        }
        finish.append("}\n\nvoid main() {\n    luxcl_prepare();\n    luxcl_main();\n    luxcl_finish();\n}\n");

        // the entry point keeps its body under another name and is called between the two steps
        return List.of(source.substring(0, start) + block + source.substring(start, entry)
                + "void luxcl_main() {" + source.substring(body) + finish);
    }

    private static void recolour(StringBuilder into, String light, String zero) {
        into.append("    ").append(light).append(".rgb = luxcl_recolor(").append(light).append(".rgb, ")
                .append(zero).append(", luxcl_tint);\n");
    }

    private static boolean out(String source, String name) {
        return declares(source, "out", "vec4", name);
    }

    private static boolean declares(String source, String qualifier, String type, String name) {
        return Pattern.compile("\\b" + qualifier + "\\s+" + type + "\\s+" + name + "\\s*;").matcher(source).find();
    }
}
