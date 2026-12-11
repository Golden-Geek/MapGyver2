uniform bool horizontal;
uniform bool vertical;
uniform vec2 anchor;

void main() {
    vec2 uv = gl_FragCoord.xy / iResolution.xy;
    vec2 pivot = vec2(anchor.x, 1.0 - anchor.y);
    if (horizontal) uv.x = 2.0 * pivot.x - uv.x;
    if (vertical) uv.y = 2.0 * pivot.y - uv.y;
    fragColor = all(greaterThanEqual(uv, vec2(0.0))) && all(lessThanEqual(uv, vec2(1.0)))
        ? texture(iChannel0, uv) : vec4(0.0);
}
