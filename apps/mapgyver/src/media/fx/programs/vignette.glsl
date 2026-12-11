uniform float intensity;
uniform float radius;
uniform float softness;
uniform vec2 center;

void main() {
    vec2 uv = gl_FragCoord.xy / iResolution.xy;
    float distance_from_center = length((uv - vec2(center.x, 1.0 - center.y)) * 2.0);
    float edge = smoothstep(radius, radius + max(softness, 0.0001), distance_from_center);
    vec4 source = texture(iChannel0, uv);
    fragColor = vec4(source.rgb * (1.0 - intensity * edge), source.a);
}
