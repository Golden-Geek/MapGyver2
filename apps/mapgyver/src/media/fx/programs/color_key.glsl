uniform float tolerance;
uniform float softness;
uniform bool preview;
uniform int key_count;
uniform vec4 key0;
uniform vec4 key1;
uniform vec4 key2;
uniform vec4 key3;
uniform vec4 key4;
uniform vec4 key5;
uniform vec4 key6;
uniform vec4 key7;
vec3 linear_rgb(vec3 c) {
    return mix(c / 12.92, pow((c + 0.055) / 1.055, vec3(2.4)), greaterThan(c, vec3(0.04045)));
}
vec3 lab(vec3 c) {
    vec3 lms=pow(max(vec3(
        dot(c,vec3(0.41222147,0.53633254,0.05144599)),
        dot(c,vec3(0.21190350,0.68069954,0.10739696)),
        dot(c,vec3(0.08830246,0.28171884,0.62997870))),vec3(0.0)),vec3(1.0/3.0));
    return vec3(dot(lms,vec3(0.21045426,0.79361779,-0.00407205)),
        dot(lms,vec3(1.97799850,-2.42859221,0.45059371)),
        dot(lms,vec3(0.02590404,0.78277177,-0.80867577)));
}
void main() {
    vec4 c=texture(iChannel0,gl_FragCoord.xy/iResolution.xy);
    vec4 keys[8]=vec4[8](key0,key1,key2,key3,key4,key5,key6,key7);
    vec3 color=lab(clamp(c.rgb,0.0,1.0));
    float nearest=2.0;
    for(int i=0;i<key_count;++i) nearest=min(nearest,length(color-lab(linear_rgb(keys[i].rgb))));
    float removal=softness==0.0 ? float(nearest<=tolerance) : 1.0-smoothstep(tolerance,tolerance+softness,nearest);
    fragColor=preview ? vec4(mix(c.rgb,vec3(1,0.06,0.42),0.7*removal),c.a)
        : vec4(c.rgb,c.a*(1.0-removal));
}
