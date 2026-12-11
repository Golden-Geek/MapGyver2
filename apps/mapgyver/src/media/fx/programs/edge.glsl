/*{
 "INPUTS": [{"NAME":"source","TYPE":"image"},{"NAME":"strength","TYPE":"float"},
 {"NAME":"radius","TYPE":"float"},{"NAME":"overlay","TYPE":"bool"},{"NAME":"denoise","TYPE":"float"},
 {"NAME":"color_mode","TYPE":"long"},{"NAME":"edge_color","TYPE":"color"}],
 "PASSES": [{"TARGET":"prefiltered"},{}]
}*/
float signal(vec2 uv) { return IMG_NORM_PIXEL(prefiltered,uv).r; }
void main() {
    vec2 uv=isf_FragNormCoord;
    if(PASSINDEX==0) {
        float total=0.0;
        for(int y=-1;y<=1;++y) for(int x=-1;x<=1;++x) {
            vec4 c=IMG_NORM_PIXEL(source,uv+vec2(float(x),float(y))*denoise/RENDERSIZE);
            float w=float((2-abs(x))*(2-abs(y)))/16.0;
            total+=w*dot(c.rgb,vec3(0.2126,0.7152,0.0722))*c.a;
        }
        gl_FragColor=vec4(vec3(total),1.0);
        return;
    }
    vec2 d=radius/RENDERSIZE;
    float tl=signal(uv+vec2(-d.x,d.y)), t=signal(uv+vec2(0,d.y)), tr=signal(uv+d);
    float l=signal(uv+vec2(-d.x,0)), r=signal(uv+vec2(d.x,0));
    float bl=signal(uv-d), b=signal(uv-vec2(0,d.y)), br=signal(uv+vec2(d.x,-d.y));
    float gradient=length(vec2(tr+2.0*r+br-tl-2.0*l-bl,tl+2.0*t+tr-bl-2.0*b-br))*0.25;
    float edge=clamp(max(0.0,gradient-denoise*0.0025)*strength,0.0,1.0);
    vec4 c=IMG_NORM_PIXEL(source,uv);
    vec3 ink=color_mode==0 ? edge_color.rgb : c.rgb;
    float alpha=color_mode==0 ? edge*edge_color.a : edge;
    vec3 background=overlay ? c.rgb*(color_mode==0 ? 1.0 : 0.35) : vec3(0.0);
    gl_FragColor=vec4(mix(background,ink,alpha),max(c.a,alpha));
}
