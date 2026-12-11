uniform float amount;
uniform float radial_intensity;
uniform vec2 center;

void main() {
    vec2 uv = gl_FragCoord.xy / iResolution.xy;
    vec2 direction = (uv - vec2(center.x, 1.0 - center.y)) * 2.0;
    float radial_weight = clamp(dot(direction, direction), 0.0, 1.0);
    vec2 offset = amount * mix(1.0, radial_weight, radial_intensity) * direction / iResolution.xy;
    vec4 r = texture(iChannel0, uv + offset);
    vec4 g = texture(iChannel0, uv);
    vec4 b = texture(iChannel0, uv - offset);
    float coverage = max(r.a, max(g.a, b.a));
    fragColor = vec4(vec3(r.r * r.a, g.g * g.a, b.b * b.a) / max(coverage, 0.000001), coverage);
}
