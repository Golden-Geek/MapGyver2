uniform vec2 amount;
uniform int map_mode;
uniform int edges;

void main() {
    vec2 uv = gl_FragCoord.xy / iResolution.xy;
    vec4 map_color = texture(iChannel1, uv);
    vec2 shift = map_mode == 0 ? map_color.rg : vec2(dot(map_color.rgb, vec3(0.2126, 0.7152, 0.0722)));
    uv += (clamp(shift, 0.0, 1.0) * 2.0 - 1.0) * map_color.a * amount / iResolution.xy;
    if (edges == 1) uv = fract(uv);
    bool outside = any(lessThan(uv, vec2(0.0))) || any(greaterThan(uv, vec2(1.0)));
    fragColor = edges == 2 && outside ? vec4(0.0) : texture(iChannel0, uv);
}
