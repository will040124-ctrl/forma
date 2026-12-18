// The fixed-step solver emits one record per drop, wake or incoming streak.
// Offsets followed by contact indices allow arbitrary overlap in each tile.
struct Contact {
    float4 shape; // center in pixels, radius, slope
    float4 detail; // stretch, roughness or fade, skew, kind
};
StructuredBuffer<Contact> contacts : register(t0);
StructuredBuffer<uint> bins : register(t1);
RWTexture2D<unorm float4> film : register(u0);

[numthreads(16,16,1)]
void film_cs(uint3 id : SV_DispatchThreadID, uint3 group : SV_GroupID) {
    uint w, h;
    film.GetDimensions(w,h);
    if (id.x >= w || id.y >= h) return;
    uint tile = group.y * ((w + 15) / 16) + group.x;
    float4 result = 0;
    float2 p = float2(id.xy) + 0.5;
    uint last = bins[tile + 1];
    for (uint i = bins[tile]; i < last; ++i) {
        Contact c = contacts[bins[i]];
        float r = c.shape.z, slope = c.shape.w, stretch = c.detail.x;
        float extent = r * max(1., stretch) * 1.42 + 1.;
        // Same half-open pixel footprint as the reference CPU rasterizer.
        if (any(id.xy < floor(c.shape.xy - extent)) ||
            any(id.xy >= floor(c.shape.xy + extent))) continue;
        float2 dxy = p - c.shape.xy;
        float inv = rsqrt(1. + slope * slope) / max(r, 0.48);
        float u = (dxy.x + slope * dxy.y) * inv;
        float v = (dxy.y - slope * dxy.x) * inv / stretch;
        if (abs(u) > 1.5 || abs(v) > 1.5) continue;
        float a = c.detail.y, skew = c.detail.z;
        if (c.detail.w == 0.) {
            u += (0.38 * skew) * (v*v - 0.22);
            u *= 1. - (0.12 + 0.25*a)*v + 0.22*skew*v*v;
            v += (u*u - 0.27)*(a - 0.5)*0.62 + u*skew*0.19;
            float d = 1. - u*u - v*v + 0.09*skew*(u*u - v*v)*u;
            if (d <= -0.45) continue;
            float edge = saturate(0.50 + d*r*0.63) * min(r, 1.);
            float height = (max(d,0.)*0.72 + sqrt(max(d,0.))*0.28) * r*22.;
            result.rg = max(result.rg, float2(height, 255.*edge));
        } else {
            float d = max(1. - u*u - v*v, 0.) * a;
            if (c.detail.w == 1.) result.b = max(result.b, d*255.);
            else result.a = max(result.a, d*220.);
        }
    }
    film[id.xy] = floor(result) / 255.;
}

cbuffer Camera : register(b2) {
    float4 target; // viewport width, height, opacity, radius
    float4 rect;
    float4 mask;
};
Texture2D<float4> painted : register(t5);
SamplerState bilinear : register(s1);

struct Varying {
    float4 pos : SV_Position;
    float2 uv : TEXCOORD0;
};
Varying rain_vs(uint id : SV_VertexID) {
    Varying v;
    v.uv = float2(id & 1, (id >> 1) & 1);
    float2 p = (rect.xy + rect.zw*v.uv) / target.xy;
    v.pos = float4(p*float2(2,-2) + float2(-1,1), 0.5, 1);
    return v;
}

float4 rain_ps(Varying v) : SV_Target {
    float2 edge = min(v.pos.xy - mask.xy, mask.xy + mask.zw - v.pos.xy);
    clip(min(edge.x,edge.y));
    float radius = min(target.w, 0.5*min(rect.z, rect.w));
    float2 q = abs(v.pos.xy - rect.xy - 0.5*rect.zw) - 0.5*rect.zw + radius;
    float2 t = max(q, 0);
    float dist = sqrt(length(t*t)) + min(max(q.x,q.y),0) - radius;
    float coverage = saturate(0.5 - dist) * target.z;
    return float4(painted.SampleLevel(bilinear, v.uv, 0).rgb, coverage);
}
