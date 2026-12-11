uniform int mode;
uniform float low;
uniform float high;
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
float band(float x, float lo, float hi, float feather, bool circular) {
    float distance_to_range;
    if (circular) {
        if (hi - lo >= 0.99999) return 1.0;
        float width = fract(hi-lo + 1.0);
        float offset = fract(x-lo);
        distance_to_range = offset <= width ? 0.0 : min(offset-width, 1.0-offset);
    } else {
        distance_to_range = max(max(min(lo,hi)-x, x-max(lo,hi)), 0.0);
    }
    return feather <= 0.0 ? float(distance_to_range == 0.0) : 1.0-smoothstep(0.0,feather,distance_to_range);
}
vec4 matte(vec4 c, float removal, bool preview) {
    return preview ? vec4(mix(c.rgb,vec3(1.0,0.06,0.42),0.70*removal),c.a)
        : vec4(c.rgb,c.a*(1.0-removal));
}

void main() {
    vec4 c=texture(iChannel0,gl_FragCoord.xy/iResolution.xy);
    vec3 color=hsv(c.rgb);
    float component=mode==0 ? color.x : mode==1 ? color.y : color.z;
    fragColor=matte(c,1.0-band(component,low,high,softness*(mode==0 ? 0.25 : 1.0),mode==0),preview);
}
