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

// Sky: pr_skyTint.rgb multiplies the sky part of the light map, .a is how strongly shadows darken it (0 = off).
// pr_sunDir.xyz points at the main light (sun or moon), .w is how far a shadow ray travels in blocks.
uniform sampler3D pr_filter;  // per block: glass tint (rgb), only read where pr_shade marks glass
uniform sampler3D pr_shade;   // per block: how much of the light it stops, 0..1
uniform vec4 pr_skyTint;
uniform vec4 pr_sunDir;
uniform int pr_shadowRays;

uniform vec4 pr_casters[64];  // entity boxes: minimum corner, maximum corner, relative to the camera
uniform int pr_casterCount;

// How much of a ray survives the entity boxes it passes through.
vec3 pr_casterTransmit(vec3 origin, vec3 dir, float maxDist) {
    vec3 transmit = vec3(1.0);
    vec3 inv = 1.0 / (dir + vec3(1e-6));
    for (int i = 0; i < pr_casterCount; i++) {
        vec3 t0 = (pr_casters[i * 2].xyz - origin) * inv;
        vec3 t1 = (pr_casters[i * 2 + 1].xyz - origin) * inv;
        vec3 lo = min(t0, t1), hi = max(t0, t1);
        float near = max(max(lo.x, lo.y), lo.z);
        float far = min(min(hi.x, hi.y), hi.z);
        // starting inside a box (the entity's own surface) does not shade it
        if (near > 0.03 && near < far && near < maxDist) transmit *= 0.3;
    }
    return transmit;
}

// Walks a ray through the shade volume (one cell per block, Amanatides and Woo) and returns how much light is left.
vec3 pr_trace(vec3 origin, vec3 dir, float maxDist) {
    vec3 size = vec3(textureSize(pr_shade, 0));
    vec3 q = origin + pr_staticOffset;
    ivec3 cell = ivec3(floor(q));
    ivec3 stp = ivec3(sign(dir));
    vec3 inv = 1.0 / (abs(dir) + 1e-6);
    vec3 next = mix(q - vec3(cell), vec3(cell) + 1.0 - q, greaterThan(dir, vec3(0.0)));
    vec3 tMax = next * inv;
    vec3 transmit = pr_casterTransmit(origin, dir, maxDist);
    for (int i = 0; i < 128; i++) {
        float t;
        if (tMax.x < tMax.y && tMax.x < tMax.z) { cell.x += stp.x; t = tMax.x; tMax.x += inv.x; }
        else if (tMax.y < tMax.z) { cell.y += stp.y; t = tMax.y; tMax.y += inv.y; }
        else { cell.z += stp.z; t = tMax.z; tMax.z += inv.z; }
        if (t > maxDist) break;
        vec3 rel = origin + dir * t;
        // past what the volume holds, everything counts as open sky
        if (abs(rel.y) > pr_range.w || max(abs(rel.x), abs(rel.z)) > pr_range.y) break;
        ivec3 at = ivec3(mod(vec3(cell), size));
        float blocked = texelFetch(pr_shade, at, 0).r;
        if (blocked > 0.02) transmit *= 1.0 - blocked;
        else if (blocked > 0.0) transmit *= texelFetch(pr_filter, at, 0).rgb;
        if (max(transmit.r, max(transmit.g, transmit.b)) < 0.04) return vec3(0.0);
    }
    return transmit;
}

float pr_noise(vec2 seed) {
    return fract(52.9829189 * fract(dot(seed, vec2(0.06711056, 0.00583715))));
}

// How much of the main light reaches p (relative to the camera) on a surface facing normal: 0 shadowed, 1 lit.
vec3 pr_sunVisibility(vec3 p, vec3 normal, vec2 seed) {
    vec3 light = normalize(pr_sunDir.xyz);
    float facing = smoothstep(-0.02, 0.25, dot(normal, light));
    if (facing <= 0.0) return vec3(0.0);
    vec3 origin = p + normal * 0.05;
    int rays = max(pr_shadowRays, 1);
    if (rays == 1) return facing * pr_trace(origin, light, pr_sunDir.w);
    vec3 a = normalize(cross(light, abs(light.y) < 0.99 ? vec3(0.0, 1.0, 0.0) : vec3(1.0, 0.0, 0.0)));
    vec3 b = cross(light, a);
    float turn = pr_noise(seed);
    vec3 lit = vec3(0.0);
    for (int r = 0; r < rays; r++) {
        float angle = 6.2831853 * fract(turn + float(r) * 0.61803399);
        float spread = 0.05 * sqrt((float(r) + 0.5) / float(rays));
        vec3 dir = normalize(light + (a * cos(angle) + b * sin(angle)) * spread);
        lit += pr_trace(origin, dir, pr_sunDir.w);
    }
    return facing * lit / float(rays);
}

// Block part of the light map in the light's own colour.
vec3 pr_blockColour(vec3 block, vec4 tint) {
    return mix(block, max(block.r, max(block.g, block.b)) * tint.rgb, tint.a);
}

// full: light map colour with block light, zero: the same with none, skyScale: sky tint with shadows applied.
vec3 pr_combine(vec3 full, vec3 zero, vec4 tint, vec3 skyScale) {
    return zero * skyScale + pr_blockColour(max(full - zero, vec3(0.0)), tint);
}

// Sky light scale for a surface: tint, darkened where the main light is blocked. skyLevel is 0..1.
vec3 pr_skyScale(vec3 p, vec3 normal, float skyLevel, vec2 seed) {
    vec3 scale = pr_skyTint.rgb;
    if (pr_skyTint.a > 0.0 && skyLevel > 0.05) {
        vec3 visible = pr_sunVisibility(p, normal, seed);
        scale *= 1.0 - pr_skyTint.a * skyLevel * (1.0 - visible);
    }
    return scale;
}

uniform mat3 pr_viewToWorld;  // first person hand: its geometry is in view space

// Replaces vanilla's light map fetch in entity, particle and item shaders. Vertex positions are relative to the camera.
vec4 pr_lightmap(sampler2D map, ivec2 uv2, vec3 position, vec3 normal) {
    vec4 full = texelFetch(map, uv2 / 16, 0);
    if (pr_mode.x == 0) return full;
    bool hand = pr_mode.z != 0;
    vec3 p = hand ? pr_viewToWorld * position : position;
    float moving;
    vec4 tint = pr_sample(p, moving);
    if (moving > 0.0) {
        uv2.x = max(uv2.x, int(moving * 15.0 + 0.5) * 16);
        full = texelFetch(map, uv2 / 16, 0);
    }
    vec3 zero = texelFetch(map, ivec2(0, uv2.y / 16), 0).rgb;
    vec3 n = hand ? pr_viewToWorld * normal : normal;
    vec3 skyScale = hand ? pr_skyTint.rgb : pr_skyScale(p, n, float(uv2.y) / 240.0, position.xy * 91.0 + position.z * 37.0);
    full.rgb = pr_combine(full.rgb, zero, tint, skyScale);
    return full;
}
