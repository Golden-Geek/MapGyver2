uniform float rate;
uniform float duty;
uniform float phase;
uniform int off_mode;
uniform vec4 off_color;

void main() {
    vec4 c = texture(iChannel0, gl_FragCoord.xy / iResolution.xy);
    if (rate == 0.0 || fract(iTime * rate + phase) < duty) {
        fragColor = c;
    } else if (off_mode == 1) {
        fragColor = vec4(0.0);
    } else if (off_mode == 2) {
        fragColor = vec4(off_color.rgb, off_color.a * c.a);
    } else {
        fragColor = vec4(0.0, 0.0, 0.0, c.a);
    }
}
