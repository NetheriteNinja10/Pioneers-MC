#version 330 core

#ifndef MAX_TEXTURE_LOD_BIAS
#error "MAX_TEXTURE_LOD_BIAS constant not specified"
#endif

#import <sodium:include/fog.glsl>
#import <sodium:include/chunk_material.glsl>
#import <pioneers_renderer:include/colour_light.glsl>

in vec4 v_Color;
in vec2 v_TexCoord;
in vec2 v_LightCoord;
in vec3 v_RelPos;
in float v_FragDistance;

flat in uint v_Material;

uniform sampler2D u_BlockTex; // The block texture
uniform sampler2D u_LightTex; // The light map texture

uniform vec4 u_FogColor;
uniform float u_FogStart;
uniform float u_FogEnd;

out vec4 fragColor;

uniform vec4 pr_water[2];   // atlas bounds (u0, v0, u1, v1) of the still and flowing water sprites
uniform vec4 pr_waterCfg;   // x: on, y: seconds, z: strength
uniform vec3 pr_skyColor;

bool pr_inBox(vec2 t, vec4 b) {
    return t.x >= b.x && t.x <= b.z && t.y >= b.y && t.y <= b.w;
}

// Slope of a sum of waves. Wave numbers are whole numbers per 256 blocks, so the pattern tiles with the volume ring.
vec3 pr_waveNormal(vec2 xz, float t) {
    const vec2 K[4] = vec2[4](vec2(48.0, 15.0), vec2(-27.0, 69.0), vec2(93.0, -42.0), vec2(21.0, 123.0));
    const float A[4] = float[4](0.050, 0.035, 0.022, 0.016);
    const float W[4] = float[4](1.1, 1.5, 2.1, 2.6);
    vec2 slope = vec2(0.0);
    for (int i = 0; i < 4; i++) {
        vec2 k = K[i] * (6.2831853 / 256.0);
        slope += A[i] * k * cos(dot(k, xz) + t * W[i]);
    }
    return normalize(vec3(-slope.x * 3.0, 1.0, -slope.y * 3.0));
}

void main() {
    float lodBias = _material_use_mips(v_Material) ? 0.0 : float(-MAX_TEXTURE_LOD_BIAS);

    vec4 color = texture(u_BlockTex, v_TexCoord, lodBias);
    color *= v_Color;

#ifdef USE_FRAGMENT_DISCARD
    if (color.a < _material_alpha_cutoff(v_Material)) {
        discard;
    }
#endif

    vec2 lightCoord = v_LightCoord;
    vec4 tint = vec4(1.0, 1.0, 1.0, 0.0);
    vec3 skyScale = vec3(1.0);
    vec3 normal = vec3(0.0, 1.0, 0.0);
    float skyLevel = 1.0;
    if (pr_mode.x != 0) {
        // The face normal from screen space derivatives, so the sample sits half a block in front of the face
        // (inside the lit air, not in the solid block behind it).
        normal = normalize(cross(dFdx(v_RelPos), dFdy(v_RelPos)));
        float moving;
        tint = pr_sample(v_RelPos + normal * 0.5, moving);
        if (moving > 0.0) {
            lightCoord.x = max(lightCoord.x, (moving * 240.0 + 8.0) / 256.0);
        }
        // the sky level the light map is sampled at: 0..1 from the packed coordinate
        skyLevel = clamp((lightCoord.y * 256.0 - 8.0) / 240.0, 0.0, 1.0);
        skyScale = pr_skyScale(v_RelPos, normal, skyLevel, gl_FragCoord.xy);
    }
    vec3 full = texture(u_LightTex, lightCoord).rgb;
    vec3 zero = texture(u_LightTex, vec2(0.5 / 16.0, lightCoord.y)).rgb;
    vec3 light = pr_combine(full, zero, tint, skyScale);
    color.rgb *= light;

    // water: ripples, a fresnel reflection of the sky and glints of the sun or moon
    if (pr_mode.x != 0 && pr_waterCfg.x > 0.5 && pr_waterCfg.z > 0.0
            && (pr_inBox(v_TexCoord, pr_water[0]) || pr_inBox(v_TexCoord, pr_water[1]))) {
        vec3 n = normal;
        if (normal.y > 0.8) n = pr_waveNormal(v_RelPos.xz + pr_staticOffset.xz, pr_waterCfg.y);
        vec3 view = normalize(-v_RelPos);
        float fresnel = 0.03 + 0.97 * pow(1.0 - clamp(dot(n, view), 0.0, 1.0), 5.0);
        vec3 reflected = reflect(-view, n);
        vec3 horizon = u_FogColor.rgb;
        vec3 sky = reflected.y > 0.0 ? mix(horizon, pr_skyColor, clamp(pow(reflected.y, 0.45), 0.0, 1.0)) : horizon;
        sky *= mix(0.25, 1.0, skyLevel) * pr_skyTint.rgb;
        vec3 glint = pr_skyTint.rgb * pow(max(dot(reflected, normalize(pr_sunDir.xyz)), 0.0), 500.0) * 5.0 * skyLevel;
        float k = clamp(fresnel * pr_waterCfg.z, 0.0, 1.0);
        color.rgb = mix(color.rgb, sky, k) + glint * step(0.01, pr_skyTint.a);
        color.a = max(color.a, k);
    }

    fragColor = _linearFog(color, v_FragDistance, u_FogColor, u_FogStart, u_FogEnd);
}
