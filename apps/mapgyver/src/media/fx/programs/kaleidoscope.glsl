uniform int segments;
uniform float rotation;
uniform vec2 center;

void main() {
    vec2 pivot = vec2(center.x, 1.0 - center.y);
    vec2 aspect = iResolution.xy / min(iResolution.x, iResolution.y);
    vec2 p = (gl_FragCoord.xy / iResolution.xy - pivot) * aspect;
    float orientation = radians(rotation);
    float wedge = 6.28318530718 / float(segments);
    float a = length(p) > 0.00001 ? atan(p.y, p.x) : 0.0;
    a = orientation + abs(mod(a - orientation + 0.5 * wedge, wedge) - 0.5 * wedge);
    fragColor = texture(iChannel0, pivot + length(p) * vec2(cos(a), sin(a)) / aspect);
}
