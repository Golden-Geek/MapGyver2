// The first four registers accept Golden's live editor camera overrides.
struct Layer { float4 zone, axis, fx; float4 curve[8]; };
cbuffer Scene : register(b0) {
    float4 frame, work;
    float4 axisX, axisY, axisZ, origin, lens, limits, look, focus, fx, tint, style;
    float4 fades, sizing, streamInfo;
    float4 modelX, modelY, modelZ, modelOrigin;
    float4 viewRight, viewUp, viewBack;
    float4 previewStyle;
    Layer layers[16];
};
/*library*/
float maskAt(float3 p, Layer m) {
    if (m.zone.w < 0) return 1;
    float r = length(p - m.zone.xyz) / max(m.zone.w, 0.000001);
    if (r >= 1) return 0;
    float t = saturate((1 - r) / max(m.axis.w, 0.00001));
    if (m.curve[0].x < 0) return smoothstep(0,1,t);
    float idx = t * 31;
    uint i = min(30u, uint(idx));
    return lerp(m.curve[i/4][i%4],m.curve[(i+1)/4][(i+1)%4],idx-i);
}

struct Batch { float4 data[3]; float3 birth; };
Texture2D<float4> geometry : register(t1);
RWStructuredBuffer<Batch> outputData : register(u0);
StructuredBuffer<Batch> sprites : register(t0);

[numthreads(64,1,1)]
void advance(uint3 invocation : SV_DispatchThreadID) {
    uint slot = invocation.x;
    if (slot >= uint(work.x)) return;
    Batch b = (Batch)0;
    if (streamInfo.w > 0) {
        b.data[0] = geometry.Load(int3(slot%1024, uint(streamInfo.z)+slot/1024, 0));
    } else {
        [unroll] for (uint j=0; j<3; j++) {
            uint i = slot*3+j;
            if (i < uint(limits.w)) {
                b.data[j] = geometry.Load(int3(i%1024, i/1024, 0));
                b.birth[j] = geometry.Load(int3((i/4)%1024, uint(streamInfo.y)+i/4096, 0))[i%4];
            }
        }
    }
    outputData[slot] = b;
}
struct Vertex {
    float4 position : SV_Position;
    float4 color : COLOR;
    float2 uv : TEXCOORD0;
    float feather : TEXCOORD1;
};

float reveal(float3 rest, float start) {
    if (start < 0 || fades.z + fades.w <= 0) return 1;
    // A point keeps its phase when another block moves to a different slot.
    float3 h = frac(rest * float3(.1031,.1030,.0973));
    h += dot(h,h.yzx+33.33);
    float phase = frac((h.x+h.y)*h.z);
    float age = streamInfo.x - start - phase*fades.w;
    return fades.z > 0 ? smoothstep(0, fades.z, age) : step(0,age);
}
Vertex vertex(uint id : SV_VertexID, uint slot : SV_InstanceID) {
    Vertex o = (Vertex)0;
    o.position = float4(2,2,2,1);
    float4 sampleData = sprites[slot].data[id/6];
    if (sampleData.w < 1) return o;
    uint rgb = uint(sampleData.w-1);
    float4 color = float4(float3(rgb&255,(rgb>>8)&255,(rgb>>16)&255)/255.,1);
    float3 rest = sampleData.xyz;
    float3 p = rest;
    float radius = look.x*.5;
    bool editor = streamInfo.w > 0;
    float3 q;
    float2 xy;
    float blur = 0;
    if (editor) {
        float3 relative = modelX.xyz*p.x + modelY.xyz*p.y + modelZ.xyz*p.z + modelOrigin.xyz - axisX.xyz;
        q = float3(dot(relative,axisY.xyz),dot(relative,axisZ.xyz),dot(relative,origin.xyz));
        if (q.z < .05) return o;
        float2 viewport = float2(-axisZ.w,origin.w);
        xy = q.xy * float2(viewport.y / viewport.x,1) / max(.00001, q.z*axisX.w-axisY.w);
        radius = previewStyle.x * .5;
        color.rgb = max(previewStyle.w,color.rgb * previewStyle.z);
        color.a = previewStyle.y;
        o.uv = float2(id%2,id/2)*2-1;
    } else {
        hook0::mgAbi(p,color,radius,rest,work.y*fx.z,fx.x,fx.y,fx.w,float3(0,0,0),float3(0,1,0));
        float3 local = p;
        p = modelX.xyz*p.x + modelY.xyz*p.y + modelZ.xyz*p.z + modelOrigin.xyz;
        float3 world = p;
        /*layers*/
        q = axisX.xyz*local.x + axisY.xyz*local.y + axisZ.xyz*local.z + origin.xyz;
        // Modifier displacement is in world units, including for nonuniform model scale.
        float3 delta = p-world;
        q += float3(dot(delta,viewRight.xyz),dot(delta,viewUp.xyz),dot(delta,viewBack.xyz));
        float d = lens.x < 2 ? -q.z : length(q);
        if (d < lens.w || d > limits.x || radius <= 0) return o;
        float aspect = frame.x/frame.y;
        xy = q.xy/float2(aspect,1);
        if (lens.x==0) xy /= d*lens.y;
        else if (lens.x==1) xy *= 2/max(lens.z,.0001);
        else if (lens.x==2) xy = float2(atan2(q.x,-q.z)/3.141593,q.y/max(.00001,length(q.xz)*lens.y));
        else if (lens.x==3) xy = xy/max(.00001,length(q.xy))*acos(clamp(-q.z/d,-1,1))/atan(lens.y);
        else xy = float2(atan2(q.x,-q.z)/3.141593,asin(clamp(q.y/d,-1,1))/1.570796);
        if (sizing.w>=0) radius *= lerp(1.,sizing.w/max(.00001,look.x),saturate(d/limits.x));
        else if (sizing.x>0 && lens.x!=1) radius *= sizing.x/max(.00001,d);
        radius = clamp(radius,.5*sizing.y,.5*sizing.z);
        if (fades.x>0) color.a *= smoothstep(0,fades.x,d-lens.w);
        if (fades.y>0) color.a *= smoothstep(0,fades.y,limits.x-d);
        color.a *= reveal(rest,sprites[slot].birth[id/6]);
        if (color.a<=0) return o;
        blur = focus.z*saturate((abs(d-focus.x)-focus.y)/max(d,.001));
        uint i = id%6;
        o.uv = float2(i==1||i==2||i==4?1:-1,i==2||i==4||i==5?1:-1);
        color *= tint;
        color.rgb *= look.w;
    }
    float r = clamp(radius+blur,.001,256);
    o.position = float4(xy+o.uv*2*r/frame.xy,0.5,1);
    if (!editor) color.a = saturate(color.a*look.z*lerp(1,focus.w,blur/r)*radius*radius/(r*r));
    o.color = color;
    o.feather = style.x==1 ? 1 : max(look.y,style.y==1?0:blur/r);
    return o;
}
float4 pixel(Vertex v) : SV_Target {
    float a = v.color.a;
    if (style.x!=2) a *= 1-smoothstep(1-max(.001,v.feather),1,length(v.uv));
    return float4(v.color.rgb*a,a);
}
