#version 330 core
// Fog haze, bloom, god rays, lens flare, then tone mapping and grading.
in vec2 uv;
uniform sampler2D u_Scene;
uniform sampler2D u_Bloom;
uniform sampler2D u_Rays;
uniform sampler2D u_Depth;
uniform vec4 u_Effects;     // x: bloom, y: god rays, z: lens flare, w: fog
uniform vec4 u_Grade;       // x: exposure, y: contrast, z: saturation, w: vignette
uniform vec4 u_Sun;         // xy: light position in uv, z: visibility 0..1, w: 1 when in front of the camera
uniform vec3 u_SunColor;
uniform vec4 u_Fog;         // rgb: haze colour, a: density per block
uniform mat4 u_InvProj;
uniform vec3 u_SunView;     // direction towards the light in view space
uniform vec2 u_Aspect;      // x: width / height
uniform float u_Tone;       // 0..1 how much highlight compression
out vec4 fragColor;

vec3 viewPosition(vec2 coord, float depth) {
    vec4 ndc = vec4(coord * 2.0 - 1.0, depth * 2.0 - 1.0, 1.0);
    vec4 v = u_InvProj * ndc;
    return v.xyz / v.w;
}

float disc(vec2 p, float radius, float softness) {
    return 1.0 - smoothstep(radius - softness, radius + softness, length(p));
}

vec3 flare(vec2 coord) {
    vec2 centre = vec2(0.5);
    vec2 axis = centre - u_Sun.xy;
    vec2 aspect = vec2(u_Aspect.x, 1.0);
    vec3 sum = vec3(0.0);
    // ghosts along the line through the middle of the screen
    float offsets[5] = float[5](0.35, 0.75, 1.25, 1.6, 2.2);
    float sizes[5] = float[5](0.045, 0.07, 0.035, 0.09, 0.05);
    vec3 tints[5] = vec3[5](vec3(1.0, 0.7, 0.4), vec3(0.5, 0.8, 1.0), vec3(0.8, 1.0, 0.6), vec3(1.0, 0.5, 0.7), vec3(0.6, 0.6, 1.0));
    for (int i = 0; i < 5; i++) {
        vec2 ghost = u_Sun.xy + axis * offsets[i];
        float ring = disc((coord - ghost) * aspect, sizes[i], 0.02) - 0.6 * disc((coord - ghost) * aspect, sizes[i] * 0.7, 0.02);
        sum += tints[i] * max(ring, 0.0) * 0.25;
    }
    // a soft halo ring around the middle and a streak through the light
    float halo = exp(-pow(length((coord - u_Sun.xy) * aspect) - 0.28, 2.0) * 300.0) * 0.2;
    float streak = exp(-abs(coord.y - u_Sun.y) * 90.0) * exp(-abs(coord.x - u_Sun.x) * 2.5) * 0.35;
    sum += vec3(1.0, 0.9, 0.75) * (halo + streak);
    float edge = 1.0 - clamp(length(u_Sun.xy - centre) * 1.5, 0.0, 1.0);
    return sum * u_SunColor * edge;
}

void main() {
    vec3 colour = texture(u_Scene, uv).rgb;
    float depth = texture(u_Depth, uv).r;

    // atmospheric haze with a warm glow towards the light
    if (u_Effects.w > 0.5 && u_Fog.a > 0.0 && depth < 0.99999) {
        vec3 view = viewPosition(uv, depth);
        float distance = length(view);
        float amount = 1.0 - exp(-distance * u_Fog.a);
        float glow = pow(max(dot(normalize(view), u_SunView), 0.0), 6.0);
        vec3 haze = mix(u_Fog.rgb, u_SunColor, glow * 0.5);
        colour = mix(colour, haze, amount * 0.6);
    }

    if (u_Effects.x > 0.0) colour += texture(u_Bloom, uv).rgb * u_Effects.x;
    if (u_Effects.y > 0.0) colour += texture(u_Rays, uv).rgb * u_SunColor * u_Effects.y;
    if (u_Effects.z > 0.0 && u_Sun.w > 0.5 && u_Sun.z > 0.0) colour += flare(uv) * u_Sun.z * u_Effects.z;

    colour *= u_Grade.x;
    // soft shoulder: values past 0.8 roll off instead of clipping
    vec3 over = max(colour - 0.8, 0.0);
    colour = mix(colour, min(colour, vec3(0.8)) + 0.2 * (1.0 - exp(-over / 0.2)) , u_Tone);
    // grading: contrast around mid grey, then saturation
    colour = (colour - 0.5) * u_Grade.y + 0.5;
    float grey = dot(colour, vec3(0.2126, 0.7152, 0.0722));
    colour = mix(vec3(grey), colour, u_Grade.z);
    vec2 centred = uv - 0.5;
    colour *= 1.0 - u_Grade.w * dot(centred, centred) * 1.6;
    fragColor = vec4(clamp(colour, 0.0, 1.0), 1.0);
}
