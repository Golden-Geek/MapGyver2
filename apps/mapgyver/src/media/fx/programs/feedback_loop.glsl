/*{
    "INPUTS": [
        {"NAME":"image","TYPE":"image"}, {"NAME":"feedback","TYPE":"float"},
        {"NAME":"source_opacity","TYPE":"float"}, {"NAME":"blend","TYPE":"long"},
        {"NAME":"zoom","TYPE":"float"}, {"NAME":"rotation","TYPE":"float"},
        {"NAME":"offset","TYPE":"point2D"}, {"NAME":"pivot","TYPE":"point2D"},
        {"NAME":"edges","TYPE":"long"}, {"NAME":"blur","TYPE":"float"},
        {"NAME":"hue_shift","TYPE":"float"}, {"NAME":"saturation","TYPE":"float"}
    ],
    "PASSES": [{"TARGET":"history","PERSISTENT":true}]
}*/

vec4 sampleHistory(vec2 uv) {
    if (edges == 2) { // Wrap
        uv = fract(uv);
    } else if (edges == 3) { // Mirror
        uv = 1.0 - abs(mod(uv, 2.0) - 1.0);
    } else if (edges == 0 && (any(lessThan(uv, vec2(0.0))) || any(greaterThan(uv, vec2(1.0))))) {
        return vec4(0.0);
    }
    vec4 color = IMG_NORM_PIXEL(history, clamp(uv, 0.0, 1.0));
    return vec4(color.rgb * color.a, color.a);
}

vec4 feedbackTrail(vec2 uv) {
    vec2 center = vec2(pivot.x, 1.0 - pivot.y);
    vec2 aspect = RENDERSIZE / min(RENDERSIZE.x, RENDERSIZE.y);
    vec2 p = (uv - center - vec2(offset.x, -offset.y)) * aspect / zoom;
    float angle = radians(-rotation);
    float c = cos(angle), s = sin(angle);
    p = mat2(c, s, -s, c) * p / aspect + center;

    vec4 trail = sampleHistory(p);
    if (blur > 0.0) {
        vec2 radius = blur / RENDERSIZE;
        trail = (4.0 * trail + sampleHistory(p + vec2(radius.x, 0.0)) + sampleHistory(p - vec2(radius.x, 0.0))
            + sampleHistory(p + vec2(0.0, radius.y)) + sampleHistory(p - vec2(0.0, radius.y))) * 0.125;
    }

    if (hue_shift != 0.0) {
        // Rotate around the neutral RGB axis, leaving grays unchanged.
        vec3 axis = vec3(0.577350269);
        vec3 chroma = trail.rgb - axis * dot(axis, trail.rgb);
        float shift = radians(hue_shift);
        trail.rgb += (cos(shift) - 1.0) * chroma + sin(shift) * cross(axis, chroma);
    }
    float gray = dot(trail.rgb, vec3(0.2126, 0.7152, 0.0722));
    trail.rgb = mix(vec3(gray), trail.rgb, saturation);
    return trail * feedback;
}

vec3 blendLoop(vec4 source, vec4 trail) {
    if (blend == 1) return source.rgb + trail.rgb; // Add
    if (blend == 3) return source.rgb + trail.rgb * (1.0 - source.a); // Source Over
    if (blend == 4) return trail.rgb + source.rgb * (1.0 - trail.a); // Feedback Over

    // Apply the blend over the covered intersection. Other areas keep their own color.
    vec3 srcOverlap = source.rgb * trail.a;
    vec3 trailOverlap = trail.rgb * source.a;
    vec3 overlap = blend == 2 ? abs(srcOverlap - trailOverlap) : max(srcOverlap, trailOverlap);
    return source.rgb * (1.0 - trail.a) + trail.rgb * (1.0 - source.a) + overlap;
}

void main() {
    vec4 source = IMG_THIS_NORM_PIXEL(image);
    source.a *= source_opacity;
    if (feedback == 0.0) {
        gl_FragColor = source;
        return;
    }
    source.rgb *= source.a;
    vec4 trail = feedbackTrail(isf_FragNormCoord);
    float alpha = source.a + trail.a * (1.0 - source.a);
    vec3 rgb = alpha > 0.0 ? blendLoop(source, trail) / alpha : vec3(0.0);
    // Keep repeated additive and saturation boosts representable in half-float targets.
    gl_FragColor = vec4(clamp(rgb, -65504.0, 65504.0), alpha);
}
