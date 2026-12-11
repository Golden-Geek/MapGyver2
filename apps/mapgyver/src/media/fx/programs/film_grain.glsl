uniform int mode;
uniform float amount;
uniform float size;
uniform float rate;
float grain(vec2 x, float seed) {
    vec3 p=fract(vec3(x,seed)*vec3(0.1031,0.1099,0.0871));
    p+=dot(p,p.yzx+33.33);
    return fract((p.x+p.y)*p.z);
}
void main() {
    vec4 c=texture(iChannel0,gl_FragCoord.xy/iResolution.xy);
    vec2 cell=floor(gl_FragCoord.xy/max(size,0.5));
    float seed=mod(floor(iTime*rate),1024.0);
    vec3 a=vec3(grain(cell,seed),grain(cell,seed+7.13),grain(cell,seed+13.79));
    vec3 b=vec3(grain(cell.yx+11.7,seed+23.17),grain(cell.yx+11.7,seed+31.7),grain(cell.yx+11.7,seed+45.3));
    vec3 n=a+b-1.0;
    if(mode==0) n=n.xxx;
    vec3 light=sqrt(max(c.rgb,vec3(0.0)));
    float mid=max(0.0,1.0-abs(2.0*clamp(dot(light,vec3(.2126,.7152,.0722)),0.0,1.0)-1.0));
    vec3 result=max(vec3(0.0),light+n*(0.27*amount*mid));
    fragColor=vec4(result*result,c.a);
}
