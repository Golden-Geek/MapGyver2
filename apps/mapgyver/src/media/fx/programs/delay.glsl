/*{
    "INPUTS": [
        {"NAME":"image","TYPE":"image"}, {"NAME":"feedback_r","TYPE":"float"},
        {"NAME":"feedback_g","TYPE":"float"}, {"NAME":"feedback_b","TYPE":"float"},
        {"NAME":"scale","TYPE":"float"}, {"NAME":"rotation","TYPE":"float"}, {"NAME":"offset","TYPE":"point2D"}
    ],
    "PASSES": [{"TARGET":"history","FLOAT":true,"PERSISTENT":true}, {}]
}*/
void main() {
    vec2 uv = isf_FragNormCoord;
    if (PASSINDEX == 0) {
        vec4 c = IMG_NORM_PIXEL(image, uv);
        vec3 feedback = vec3(feedback_r, feedback_g, feedback_b);
        float angle = radians(-rotation);
        vec2 aspect = RENDERSIZE / min(RENDERSIZE.x, RENDERSIZE.y);
        vec2 p = (uv - 0.5 - vec2(offset.x, -offset.y)) * aspect / scale;
        p = mat2(cos(angle), sin(angle), -sin(angle), cos(angle)) * p / aspect + 0.5;
        vec4 echo = all(greaterThanEqual(p, vec2(0.0))) && all(lessThanEqual(p, vec2(1.0)))
            ? IMG_NORM_PIXEL(history, p) : vec4(0.0);
        float a = max(c.a, echo.a * max(feedback.r, max(feedback.g, feedback.b)));
        vec3 rgb = max(c.rgb * c.a, echo.rgb * echo.a * feedback);
        gl_FragColor = vec4(rgb / max(a, 0.000001), a);
    } else {
        gl_FragColor = IMG_NORM_PIXEL(history, uv);
    }
}
