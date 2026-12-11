/*{
    "INPUTS": [{"NAME":"image","TYPE":"image"},{"NAME":"axis","TYPE":"long"},{"NAME":"reverse","TYPE":"bool"},
    {"NAME":"low","TYPE":"float"},{"NAME":"high","TYPE":"float"},{"NAME":"span","TYPE":"long"},
    {"NAME":"mode","TYPE":"long"},{"NAME":"feedback","TYPE":"float"}],
    "PASSES": [{"TARGET":"history","PERSISTENT":true},{}]
}*/

vec4 read_pixel(ivec2 start, ivec2 direction, int index) {
    vec2 p = (vec2(start + direction * index) + 0.5) / RENDERSIZE;
    return IMG_NORM_PIXEL(image, p);
}
uint key_at(ivec2 start, ivec2 direction, int index) {
    vec4 p = read_pixel(start, direction, index);
    float luma = dot(p.rgb, vec3(0.2126, 0.7152, 0.0722));
    if (p.a <= 0.0 || luma < low || luma > high) return 0xffffffffu;
    uint order = uint(round(clamp(luma, 0.0, 1.0) * 65535.0));
    if (reverse) order = 65535u - order;
    return (order << 5u) | uint(index);
}
void sorted_line() {
    ivec2 pixel = ivec2(gl_FragCoord.xy);
    ivec2 direction = axis == 0 ? ivec2(1, 0) : ivec2(0, 1);
    int position = axis == 0 ? pixel.x : pixel.y;
    int limit = int(axis == 0 ? RENDERSIZE.x : RENDERSIZE.y);
    int i = position % span;
    ivec2 start = pixel - direction * i;
    if (key_at(start, direction, i) == 0xffffffffu) {
        gl_FragColor = read_pixel(start, direction, i);
        return;
    }
    uint keys[32];
    int first = i;
    int end = i + 1;
    keys[i] = key_at(start, direction, i);
    for (int j = i - 1; j >= 0; --j) {
        uint key = key_at(start, direction, j);
        if (key == 0xffffffffu) break;
        keys[j] = key;
        first = j;
    }
    int bound = min(span, limit - (position - i));
    for (int j = i + 1; j < bound; ++j) {
        uint key = key_at(start, direction, j);
        if (key == 0xffffffffu) break;
        keys[j] = key;
        end = j + 1;
    }
    int count = end - first;
    // Bitonic network, padded with sentinel keys. The original index breaks luminance ties.
    uint sorted[32];
    int padded = 1;
    while (padded < count) padded *= 2;
    for (int j = 0; j < padded; ++j) {
        sorted[j] = j < count ? keys[j + first] : 0xffffffffu;
    }
    for (int stage = 2; stage <= padded; stage *= 2) {
        for (int stride = stage / 2; stride > 0; stride /= 2) {
            for (int j = 0; j < padded; ++j) {
                int pair = j ^ stride;
                if (pair <= j) continue;
                uint a = sorted[j];
                uint b = sorted[pair];
                bool ascending = (j & stage) == 0;
                sorted[j] = ascending ? min(a, b) : max(a, b);
                sorted[pair] = ascending ? max(a, b) : min(a, b);
            }
        }
    }
    gl_FragColor = read_pixel(start, direction, int(sorted[i - first] & 31u));
}

float hash(vec2 p) {
    vec3 q=fract(p.xyx*0.1031);
    q+=dot(q,q.yzx+33.33);
    return fract((q.x+q.y)*q.z);
}
void main() {
    vec2 uv=isf_FragNormCoord;
    if(PASSINDEX==1) { gl_FragColor=IMG_NORM_PIXEL(history,uv); return; }
    if(mode==1) { sorted_line(); return; }
    vec4 c=IMG_NORM_PIXEL(image,uv);
    float luma=dot(c.rgb,vec3(.2126,.7152,.0722));
    if(c.a<=0.0 || luma<low || luma>high || FRAMEINDEX==0 || feedback==0.0) {
        gl_FragColor=c; return;
    }
    vec2 direction=axis==0 ? vec2(1,0) : vec2(0,1);
    vec2 normal=direction.yx;
    float signum=reverse ? -1.0 : 1.0;
    float length_px=float(span)*3.0;
    vec2 pixel=uv*RENDERSIZE;
    vec2 block=floor(vec2(dot(pixel,direction)/length_px,dot(pixel,normal)/max(3.0,float(span)*.32)));
    float frame=floor(float(FRAMEINDEX)/9.0);
    float rnd=hash(block+vec2(frame*5.31,frame*2.13));
    float position=dot(pixel,direction)-block.x*length_px;
    if(reverse) position=length_px-position;
    float spread=(0.10+0.90*rnd*rnd)*length_px;
    vec2 upstream=uv-signum*direction*min(spread,position+1.0)/RENDERSIZE;
    vec4 stretch=IMG_NORM_PIXEL(image,upstream);
    vec2 drift_uv=uv-signum*direction*(1.0+5.0*rnd)/RENDERSIZE;
    vec4 old=IMG_NORM_PIXEL(history,drift_uv);
    float motion=length(c.rgb-IMG_NORM_PIXEL(history,uv).rgb);
    float hold=feedback*smoothstep(.15,.80,rnd)*mix(.7,1.0,smoothstep(.025,.20,motion));
    vec4 spread_color=mix(vec4(c.rgb*c.a,c.a),vec4(stretch.rgb*stretch.a,stretch.a),.72*smoothstep(.22,.88,rnd));
    vec4 carried=mix(spread_color,vec4(old.rgb*old.a,old.a),hold);
    gl_FragColor=vec4(carried.rgb/max(carried.a,0.000001),carried.a);
}
