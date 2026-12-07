// Coloured block light. The volumes are written by the Java side (color/StaticVolume, DynamicVolume):
// rgb is colour * brightness and a is brightness, so rgb / a is the colour even after filtering.

uniform ivec4 pr_mode;        // x: on, z: first person hand
uniform sampler3D pr_static;
uniform sampler3D pr_dynamic;
uniform vec3 pr_staticOffset;
uniform vec3 pr_dynamicOffset;
uniform vec4 pr_range;        // horizontal fade start/end, vertical fade start/end (blocks from the camera)
uniform float pr_strength;

// p is relative to the camera. Returns rgb: colour of the light here, a: how much of it applies.
// moving: brightness (0..1) of moving lights at this point.
vec4 pr_sample(vec3 p, out float moving) {
    vec3 q = abs(p);
    float fade = (1.0 - smoothstep(pr_range.x, pr_range.y, max(q.x, q.z)))
            * (1.0 - smoothstep(pr_range.z, pr_range.w, q.y));
    vec4 fixedLight = vec4(0.0);
    if (fade > 0.0) {
        fixedLight = textureLod(pr_static, (p + pr_staticOffset) / vec3(textureSize(pr_static, 0)), 0.0);
    }
    vec4 carried = textureLod(pr_dynamic, (p + pr_dynamicOffset) / vec3(textureSize(pr_dynamic, 0)), 0.0);
    moving = carried.a;
    vec4 both = max(fixedLight, carried);
    if (both.a < 0.001) return vec4(1.0, 1.0, 1.0, 0.0);
    float weight = max(clamp(fixedLight.a * 64.0, 0.0, 1.0) * fade, clamp(carried.a * 64.0, 0.0, 1.0));
    return vec4(clamp(both.rgb / both.a, 0.0, 1.0), weight * pr_strength);
}

// full: the light map colour with block light, zero: the same with none; only the block part is recoloured.
vec3 pr_recolor(vec3 full, vec3 zero, vec4 tint) {
    vec3 added = max(full - zero, vec3(0.0));
    return mix(full, zero + max(added.r, max(added.g, added.b)) * tint.rgb, tint.a);
}
