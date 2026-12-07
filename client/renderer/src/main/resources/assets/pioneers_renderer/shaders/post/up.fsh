#version 330 core
// Bloom: tent upsample, added onto the next larger level.
in vec2 uv;
uniform sampler2D u_Source;
uniform vec2 u_Texel;
out vec4 fragColor;

void main() {
    vec3 c = texture(u_Source, uv + u_Texel * vec2(-1.0, -1.0)).rgb
           + texture(u_Source, uv + u_Texel * vec2( 1.0, -1.0)).rgb
           + texture(u_Source, uv + u_Texel * vec2(-1.0,  1.0)).rgb
           + texture(u_Source, uv + u_Texel * vec2( 1.0,  1.0)).rgb
           + 2.0 * (texture(u_Source, uv + u_Texel * vec2(-1.0, 0.0)).rgb
                  + texture(u_Source, uv + u_Texel * vec2( 1.0, 0.0)).rgb
                  + texture(u_Source, uv + u_Texel * vec2(0.0, -1.0)).rgb
                  + texture(u_Source, uv + u_Texel * vec2(0.0,  1.0)).rgb)
           + 4.0 * texture(u_Source, uv).rgb;
    fragColor = vec4(c / 16.0, 1.0);
}
