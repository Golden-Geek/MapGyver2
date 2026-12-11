uniform float input_black;
uniform float input_white;
uniform float gamma;
uniform float output_black;
uniform float output_white;

void main() {
    vec4 c = texture(iChannel0, gl_FragCoord.xy / iResolution.xy);
    float span = input_white - input_black;
    float safe_span = (span < 0.0 ? -1.0 : 1.0) * max(abs(span), 0.00001);
    vec3 normalized = clamp((c.rgb - input_black) / safe_span, 0.0, 1.0);
    fragColor = vec4(mix(vec3(output_black), vec3(output_white), pow(normalized, vec3(1.0 / gamma))), c.a);
}
