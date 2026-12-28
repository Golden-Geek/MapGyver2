/*{
    "INPUTS": [
        {"NAME":"image","TYPE":"image"}, {"NAME":"blur_type","TYPE":"long"},
        {"NAME":"radius","TYPE":"float"}, {"NAME":"angle","TYPE":"float"}, {"NAME":"center","TYPE":"point2D"}
    ],
    "PASSES": [{"TARGET":"first_pass","FLOAT":true}, {}]
}*/
vec4 blur_along(vec2 uv, vec2 axis, bool zoom) {
    vec4 sum = vec4(0.0);
    float weights = 0.0;
    for (int i = -8; i <= 8; ++i) {
        float position = float(i) / 8.0;
        float w = exp(-2.0 * position * position);
        vec2 tap = uv + (zoom ? -abs(position) : position) * axis;
        vec4 c;
        if (PASSINDEX == 0) {
            c = IMG_NORM_PIXEL(image, tap);
        } else {
            c = IMG_NORM_PIXEL(first_pass, tap);
        }
        sum += vec4(c.rgb * c.a, c.a) * w;
        weights += w;
    }
    return vec4(sum.rgb / max(sum.a, 0.000001), sum.a / weights);
}
void main() {
    vec2 uv = isf_FragNormCoord;
    if (PASSINDEX == 0) {
        if (blur_type == 2) {
            vec2 radial = uv - vec2(center.x, 1.0 - center.y);
            gl_FragColor = blur_along(uv, radial * (0.008 * radius), true);
        } else {
            float a = blur_type == 1 ? radians(angle) : 0.0;
            gl_FragColor = blur_along(uv, radius * vec2(cos(a), sin(a)) / RENDERSIZE, false);
        }
    } else if (blur_type == 0) {
        gl_FragColor = blur_along(uv, vec2(0.0, radius / RENDERSIZE.y), false);
    } else {
        gl_FragColor = IMG_NORM_PIXEL(first_pass, uv);
    }
}
