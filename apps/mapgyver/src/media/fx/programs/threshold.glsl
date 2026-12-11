uniform float cutoff;
uniform float softness;
uniform bool matte;

void main() {
    vec4 c = texture(iChannel0, gl_FragCoord.xy / iResolution.xy);
    float l = dot(c.rgb, vec3(0.2126, 0.7152, 0.0722));
    float gate = softness == 0.0 ? step(cutoff, l) : smoothstep(cutoff - 0.5 * softness, cutoff + 0.5 * softness, l);
    fragColor = vec4(matte ? c.rgb : vec3(1.0), c.a * gate);
}
