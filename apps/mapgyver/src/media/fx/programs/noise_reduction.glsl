uniform float amount;
uniform float radius;
uniform float detail;
void main() {
    vec2 uv=gl_FragCoord.xy/iResolution.xy;
    vec4 c=texture(iChannel0,uv);
    vec3 center=sqrt(max(c.rgb,vec3(0.0)));
    float sigma=mix(0.40,0.055,detail);
    vec4 sum=vec4(0.0);
    float weight=0.0;
    for(int y=-2;y<=2;++y) for(int x=-2;x<=2;++x) {
        vec2 p=vec2(float(x),float(y));
        vec4 n=texture(iChannel0,uv+p*(0.5*radius)/iResolution.xy);
        vec3 delta=sqrt(max(n.rgb,vec3(0.0)))-center;
        float coverage=n.a-c.a;
        float w=exp2(-0.49*dot(p,p) - (dot(delta,delta)/3.0+coverage*coverage)/(sigma*sigma));
        sum+=w*vec4(n.rgb*n.a,n.a);
        weight+=w;
    }
    vec4 filtered=sum/max(weight,0.00001);
    vec4 blend=mix(vec4(c.rgb*c.a,c.a),filtered,amount);
    fragColor=vec4(blend.rgb/max(blend.a,0.000001),blend.a);
}
