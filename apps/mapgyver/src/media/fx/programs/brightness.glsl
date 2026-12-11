uniform float brightness;
uniform float contrast;

void main() {
    vec4 c = texture(iChannel0, gl_FragCoord.xy / iResolution.xy);
    fragColor = vec4(max(vec3(0.0), (c.rgb - 0.5) * contrast + 0.5 + brightness), c.a);
}
