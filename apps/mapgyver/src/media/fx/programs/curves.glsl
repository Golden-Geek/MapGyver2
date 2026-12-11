uniform vec4 k0;
uniform vec4 k1;
uniform vec4 k2;
uniform vec4 k3;
uniform vec4 k4;
uniform vec4 k5;
uniform vec4 k6;
uniform vec4 k7;
uniform vec4 k8;
uniform vec4 k9;
uniform vec4 k10;
uniform vec4 k11;
uniform vec4 k12;
uniform vec4 k13;
uniform vec4 k14;
uniform vec4 k15;
uniform vec4 k16;
uniform vec4 k17;
uniform vec4 k18;
uniform vec4 k19;
uniform vec4 k20;
uniform vec4 k21;
uniform vec4 k22;
uniform vec4 k23;
uniform vec4 k24;
uniform vec4 k25;
uniform vec4 k26;
uniform vec4 k27;
uniform vec4 k28;
uniform vec4 k29;
uniform vec4 k30;
uniform vec4 k31;

vec4 lookup_curve(float x) {
    vec4 knots[32] = vec4[32](k0, k1, k2, k3, k4, k5, k6, k7, k8, k9, k10, k11, k12, k13, k14, k15, k16, k17, k18, k19, k20, k21, k22, k23, k24, k25, k26, k27, k28, k29, k30, k31);
    float p = clamp(x, 0.0, 1.0) * 31.0;
    int i = min(int(p), 30);
    return mix(knots[i], knots[i + 1], p - float(i));
}
void main() {
    vec4 c = texture(iChannel0, gl_FragCoord.xy / iResolution.xy);
    vec3 master = vec3(lookup_curve(c.r).x, lookup_curve(c.g).x, lookup_curve(c.b).x);
    vec3 rgb = vec3(lookup_curve(master.r).y, lookup_curve(master.g).z, lookup_curve(master.b).w);
    fragColor = vec4(rgb + max(c.rgb - 1.0, 0.0), c.a);
}
