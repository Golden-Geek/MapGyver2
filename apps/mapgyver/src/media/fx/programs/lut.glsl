uniform float intensity;
uniform int space;
uniform int preset;
uniform int image_layout;

vec3 encode_srgb(vec3 rgb) {
    return mix(12.92 * rgb, 1.055 * pow(max(rgb, 0.0), vec3(1.0 / 2.4)) - 0.055,
        greaterThan(rgb, vec3(0.0031308)));
}
vec3 decode_srgb(vec3 rgb) {
    return mix(rgb / 12.92, pow(max((rgb + 0.055) / 1.055, 0.0), vec3(2.4)),
        greaterThan(rgb, vec3(0.04045)));
}
vec3 look(vec3 c) {
    float l=dot(c,vec3(.2126,.7152,.0722));
    vec3 rich=mix(vec3(l),c,1.10);
    if(preset==2) return clamp((rich-.5)*1.17+.5,0.0,1.0);
    if(preset==3) return clamp(pow(c,vec3(.91,.99,1.20))*vec3(1.02,1.0,.95),0.0,1.0);
    if(preset==4) return clamp(c+vec3(-.022,.025,.115)*(1.0-l)*(1.0-l),0.0,1.0);
    if(preset==5) return clamp(c+vec3(.11,.050,-.075)*smoothstep(.15,.80,l),0.0,1.0);
    if(preset==6) return clamp(mix(vec3(l),c,.78)*.83+vec3(.08,.071,.062),0.0,1.0);
    if(preset==7) return clamp(rich+mix(vec3(-.073,.04,.067),vec3(.085,.027,-.058),smoothstep(.25,.78,l)),0.0,1.0);
    if(preset==8) return clamp((mix(vec3(l),c,.54)-.5)*1.38+.5,0.0,1.0);
    if(preset==9) return clamp((mix(vec3(l),c,1.35)-.5)*1.24+.5,0.0,1.0);
    if(preset==10) return vec3(smoothstep(.03,.97,l));
    return clamp(vec3(l)*vec3(1.11,1.0,.81)+vec3(.044,.018,.002),0.0,1.0);
}
vec3 sample_lattice(ivec3 cell,int n,ivec2 atlas,int tiles_x) {
    if(preset>0) return look(vec3(cell)/float(n-1));
    ivec2 p;
    if(image_layout==2) {
        int i=cell.x+n*(cell.y+n*cell.z);
        p=ivec2(i%atlas.x,i/atlas.x);
    } else {
        p=ivec2((cell.z%tiles_x)*n+cell.x,(cell.z/tiles_x)*n+cell.y+int(image_layout==0));
    }
    vec4 c=texelFetch(iChannel1,p,0);
    if(image_layout==0) return c.rgb;
    // The raster input passed through Golden's standard sRGB-to-linear compositor.
    // Restore the encoded table samples before interpolating their numeric values.
    return encode_srgb(c.rgb/max(c.a,0.000001));
}
void main() {
    vec4 c=texture(iChannel0,gl_FragCoord.xy/iResolution.xy);
    if(preset==1 || intensity<=0.0) { fragColor=c; return; }
    ivec2 atlas=textureSize(iChannel1,0);
    int n=17, tiles_x=1;
    vec3 low=vec3(0), high=vec3(1);
    if(preset==0) {
        if(any(lessThan(atlas,ivec2(2)))) { fragColor=c; return; }
        if(image_layout==0) {
            vec2 metadata=texelFetch(iChannel1,ivec2(0,0),0).rg;
            n=int(metadata.x);
            tiles_x=int(metadata.y);
            low=texelFetch(iChannel1,ivec2(1,0),0).rgb;
            high=texelFetch(iChannel1,ivec2(2,0),0).rgb;
        } else {
            n=int(round(pow(float(atlas.x)*float(atlas.y),1.0/3.0)));
            if(n<2 || atlas.x*atlas.y!=n*n*n ||
                (image_layout==1 && (atlas.x%n!=0 || atlas.y%n!=0))) { fragColor=c; return; }
            tiles_x=max(atlas.x/n,1);
        }
        if(n<2 || tiles_x<1) { fragColor=c; return; }
    }
    bool srgb=space==0 || preset>0;
    vec3 encoded=srgb ? encode_srgb(c.rgb) : c.rgb;
    vec3 cell=clamp((encoded-low)/(high-low),0.0,1.0)*float(n-1);
    ivec3 a=ivec3(floor(cell)), b=min(a+1,ivec3(n-1));
    vec3 f=fract(cell), color=vec3(0);
    for(int z=0;z<2;++z) for(int y=0;y<2;++y) for(int x=0;x<2;++x) {
        ivec3 p=ivec3(x==0?a.x:b.x,y==0?a.y:b.y,z==0?a.z:b.z);
        float w=(x==0?1.0-f.x:f.x)*(y==0?1.0-f.y:f.y)*(z==0?1.0-f.z:f.z);
        color+=w*sample_lattice(p,n,atlas,tiles_x);
    }
    fragColor=vec4(mix(c.rgb,srgb ? decode_srgb(color) : color,intensity),c.a);
}
