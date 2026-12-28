/*{
    "INPUTS": [
        {"NAME":"image","TYPE":"image"}, {"NAME":"threshold","TYPE":"float"},
        {"NAME":"intensity","TYPE":"float"}, {"NAME":"radius","TYPE":"float"},
        {"NAME":"downsample","TYPE":"long","DEFAULT":4}
    ],
    "PASSES": [
        {"TARGET":"highlights","FLOAT":true,"WIDTH":"$WIDTH/$downsample","HEIGHT":"$HEIGHT/$downsample"},
        {"TARGET":"horizontal_glow","FLOAT":true,"WIDTH":"$WIDTH/$downsample","HEIGHT":"$HEIGHT/$downsample"},
        {"TARGET":"glow","FLOAT":true,"WIDTH":"$WIDTH/$downsample","HEIGHT":"$HEIGHT/$downsample"}, {}
    ]
}*/
vec4 gaussian(vec2 uv, vec2 axis) {
    vec4 sum = vec4(0.0);
    float weights = 0.0;
    int half_taps = 24 / downsample;
    for (int i = -half_taps; i <= half_taps; ++i) {
        float t = float(i) / float(half_taps);
        float w = exp(-2.0 * t * t);
        vec2 tap = uv + t * axis;
        vec4 c;
        if (PASSINDEX == 1) {
            c = IMG_NORM_PIXEL(highlights, tap);
        } else {
            c = IMG_NORM_PIXEL(horizontal_glow, tap);
        }
        sum += vec4(c.rgb * c.a, c.a) * w;
        weights += w;
    }
    return vec4(sum.rgb / max(sum.a, 0.000001), sum.a / weights);
}
void main() {
    vec2 uv = isf_FragNormCoord;
    if (PASSINDEX == 0) {
        vec4 highlight = vec4(0.0);
        vec2 d = 1.0 / IMG_SIZE(image);
        for (int x = -1; x <= 1; x += 2) {
            for (int y = -1; y <= 1; y += 2) {
                vec4 c = IMG_NORM_PIXEL(image, uv + vec2(float(x), float(y)) * d);
                float peak = max(c.r, max(c.g, c.b));
                float a = smoothstep(threshold, threshold + 0.18, peak) * c.a;
                highlight += vec4(c.rgb * a, a) * 0.25;
            }
        }
        gl_FragColor = vec4(highlight.rgb / max(highlight.a, 0.000001), highlight.a);
    } else if (PASSINDEX == 1) {
        gl_FragColor = gaussian(uv, vec2(radius / IMG_SIZE(image).x, 0.0));
    } else if (PASSINDEX == 2) {
        gl_FragColor = gaussian(uv, vec2(0.0, radius / IMG_SIZE(image).y));
    } else {
        vec4 c = IMG_NORM_PIXEL(image, uv);
        vec4 bloom = IMG_NORM_PIXEL(glow, uv);
        float a = clamp(bloom.a * intensity, 0.0, 1.0);
        float coverage = a + c.a * (1.0 - a);
        gl_FragColor = vec4((c.rgb * c.a + bloom.rgb * bloom.a * intensity) / max(coverage, 0.000001), coverage);
    }
}
