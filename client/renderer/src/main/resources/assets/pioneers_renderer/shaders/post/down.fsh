#version 330 core
// Bloom: downsample with a 4 tap box; the first level also keeps only what is bright.
in vec2 uv;
uniform sampler2D u_Source;
uniform vec2 u_Texel;       // texel size of the source
uniform vec2 u_Threshold;   // x: threshold, y: 1 when this is the first (prefilter) level
out vec4 fragColor;

void main() {
    vec3 c = texture(u_Source, uv + u_Texel * vec2(-0.5, -0.5)).rgb
           + texture(u_Source, uv + u_Texel * vec2( 0.5, -0.5)).rgb
           + texture(u_Source, uv + u_Texel * vec2(-0.5,  0.5)).rgb
           + texture(u_Source, uv + u_Texel * vec2( 0.5,  0.5)).rgb;
    c *= 0.25;
    if (u_Threshold.y > 0.5) {
        float peak = dot(c, vec3(0.2126, 0.7152, 0.0722));
        c *= smoothstep(u_Threshold.x, u_Threshold.x + 0.15, peak) * max(peak - u_Threshold.x, 0.0) / max(peak, 0.001);
    }
    fragColor = vec4(c, 1.0);
}
