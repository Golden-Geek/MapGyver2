uniform float hue_low;
uniform float hue_high;
uniform float sat_low;
uniform float sat_high;
uniform float value_low;
uniform float value_high;
uniform float softness;
uniform bool preview;
vec3 hsv(vec3 rgb) {
    rgb = clamp(rgb, 0.0, 1.0);
    rgb = mix(12.92 * rgb, 1.055 * pow(rgb, vec3(1.0 / 2.4)) - 0.055, greaterThan(rgb, vec3(0.0031308)));
    float hi = max(rgb.r, max(rgb.g, rgb.b)), lo = min(rgb.r, min(rgb.g, rgb.b));
    float d = hi - lo, h = 0.0;
    if (d > 0.00001) {
        h = hi == rgb.r ? (rgb.g - rgb.b) / d :
            (hi == rgb.g ? 2.0 + (rgb.b - rgb.r) / d : 4.0 + (rgb.r - rgb.g) / d);
    }
    return vec3(fract(h / 6.0), d / max(hi, 0.00001), hi);
}
float distance_outside(float x, float lo, float hi) {
    return max(max(lo - x, x - hi), 0.0);
}
float hue_distance_outside(float hue) {
    float lo = hue_low / 360.0;
    float hi = hue_high / 360.0;
    return lo <= hi ? distance_outside(hue, lo, hi) : max(min(lo - hue, hue - hi), 0.0);
}
vec4 matte(vec4 c, float removal, bool preview) {
    return preview ? vec4(mix(c.rgb,vec3(1.0,0.06,0.42),0.70*removal),c.a)
        : vec4(c.rgb,c.a*(1.0-removal));
}

void main() {
    vec4 c=texture(iChannel0,gl_FragCoord.xy/iResolution.xy);
    vec3 color = clamp(hsv(c.rgb), 0.0, 1.0);
    float outside = max(4.0 * hue_distance_outside(color.x),
        max(distance_outside(color.y, sat_low, sat_high),
            distance_outside(color.z, value_low, value_high)));
    float removal = softness > 0.0 ? smoothstep(0.0, softness, outside) : float(outside > 0.0);
    fragColor=matte(c,removal,preview);
}
