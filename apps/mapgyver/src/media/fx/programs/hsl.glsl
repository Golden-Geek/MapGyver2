uniform float hue;
uniform float saturation;
uniform float lightness;

void main() {
    vec4 c = texture(iChannel0, gl_FragCoord.xy / iResolution.xy);
    if (hue == 0.0 && saturation == 0.0 && lightness == 0.0) {
        fragColor = c;
        return;
    }
    float headroom = max(1.0, max(c.r, max(c.g, c.b)));
    vec3 rgb = clamp(c.rgb / headroom, 0.0, 1.0);
    float high = max(rgb.r, max(rgb.g, rgb.b));
    float low = min(rgb.r, min(rgb.g, rgb.b));
    float delta = high - low;
    float l = 0.5 * (high + low);
    float h = 0.0;
    float s = 0.0;
    if (delta > 0.00001) {
        h = high == rgb.r ? (rgb.g - rgb.b) / delta :
            (high == rgb.g ? 2.0 + (rgb.b - rgb.r) / delta : 4.0 + (rgb.r - rgb.g) / delta);
        s = delta / max(0.00001, 1.0 - abs(2.0 * l - 1.0));
    }
    h = fract(h / 6.0 + hue / 360.0);
    s = clamp(s * (1.0 + saturation), 0.0, 1.0);
    l = lightness < 0.0 ? l * (1.0 + lightness) : mix(l, 1.0, lightness);
    vec3 wheel = clamp(abs(fract(h + vec3(0.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0) - 1.0, 0.0, 1.0);
    fragColor = vec4((l + (wheel - 0.5) * s * (1.0 - abs(2.0 * l - 1.0))) * headroom, c.a);
}
