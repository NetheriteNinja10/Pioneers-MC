#version 330 core
// God rays: smear the open sky towards the light on screen, so terrain and trees cut it into shafts.
in vec2 uv;
uniform sampler2D u_Depth;
uniform vec4 u_Sun;        // xy: light position in uv, z: how much of it to show, w: 1 when in front of the camera
uniform int u_Steps;
out vec4 fragColor;

void main() {
    if (u_Sun.z <= 0.0 || u_Sun.w < 0.5) {
        fragColor = vec4(0.0);
        return;
    }
    vec2 toSun = u_Sun.xy - uv;
    float dist = length(toSun);
    vec2 step = toSun / float(u_Steps) * 0.9;
    vec2 p = uv;
    float light = 0.0;
    float weight = 1.0;
    float noise = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
    p += step * noise;
    for (int i = 0; i < u_Steps; i++) {
        p += step;
        float sky = texture(u_Depth, p).r >= 0.99999 ? 1.0 : 0.0;
        light += sky * weight;
        weight *= 0.965;
    }
    light /= float(u_Steps) * 1.6;
    // strongest near the light, fading with distance from it
    float falloff = exp(-dist * 1.6);
    fragColor = vec4(vec3(light * falloff * u_Sun.z), 1.0);
}
