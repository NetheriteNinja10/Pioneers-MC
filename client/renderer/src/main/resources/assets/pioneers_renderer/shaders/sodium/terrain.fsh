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
    if (pr_mode.x != 0) {
        // The face normal from screen space derivatives, so the sample sits half a block in front of the face
        // (inside the lit air, not in the solid block behind it).
        vec3 normal = normalize(cross(dFdx(v_RelPos), dFdy(v_RelPos)));
        float moving;
        tint = pr_sample(v_RelPos + normal * 0.5, moving);
        if (moving > 0.0) {
            lightCoord.x = max(lightCoord.x, (moving * 240.0 + 8.0) / 256.0);
        }
        // the sky level the light map is sampled at: 0..1 from the packed coordinate
        float skyLevel = clamp((lightCoord.y * 256.0 - 8.0) / 240.0, 0.0, 1.0);
        skyScale = pr_skyScale(v_RelPos, normal, skyLevel, gl_FragCoord.xy);
    }
    vec3 full = texture(u_LightTex, lightCoord).rgb;
    vec3 zero = texture(u_LightTex, vec2(0.5 / 16.0, lightCoord.y)).rgb;
    vec3 light = pr_combine(full, zero, tint, skyScale);
    color.rgb *= light;

    fragColor = _linearFog(color, v_FragDistance, u_FogColor, u_FogStart, u_FogEnd);
}
