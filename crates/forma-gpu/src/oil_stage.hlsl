// Painted meshes, projected on the lyric stage. Uses the window's straight
// alpha blend state. Texture filtering takes place in premultiplied space.
struct BrushVertex {
    float3 position;
    uint layer;
    float2 uv;
    float focus;
    float light;
    float4 tint;
};

cbuffer Camera : register(b2) {
    float4 target;
    float4 rect;
    float4 mask;
    float4 atmosphere;
};

StructuredBuffer<BrushVertex> vertices : register(t4);
Texture2D<float4> meadow : register(t5);
Texture2D<float4> wind : register(t6);
Texture2D<float4> path : register(t7);
Texture2D<float4> poppy : register(t8);
Texture2D<float4> parasol : register(t9);
Texture2D<float4> dress : register(t10);
SamplerState pigment : register(s1);

struct Varying {
    float4 pos : SV_Position;
    float2 uv : TEXCOORD0;
    float2 depthLight : TEXCOORD1;
    float4 tint : COLOR0;
    nointerpolation uint layer : TEXCOORD2;
};

Varying oil_vs(uint id : SV_VertexID) {
    BrushVertex v = vertices[id];
    Varying o;
    float2 p = (rect.xy + rect.zw * v.position.xy) / target.xy;
    o.pos = float4(p * float2(2, -2) + float2(-1, 1), 0.5, 1) * v.position.z;
    o.uv = v.uv;
    o.depthLight = float2(v.focus, v.light);
    o.tint = v.tint;
    o.layer = v.layer;
    return o;
}

float hash(float2 a) {
    float3 h = frac(a.xyx * float3(0.1031, 0.1030, 0.0973));
    h += dot(h, h.yzx + 33.33);
    return frac((h.x + h.y) * h.z);
}

float pigmentNoise(float2 p) {
    float2 base = floor(p);
    float2 f = frac(p);
    f = f * f * (3 - 2 * f);
    return lerp(lerp(hash(base), hash(base + float2(1,0)), f.x),
                lerp(hash(base + float2(0,1)), hash(base + 1), f.x), f.y);
}

// A slow, broad penumbra crosses the ground. Flecks of sunlight beneath the
// trees use the same wind phase as the meadow. The grain stays on the paint.
float3 outdoors(float3 colour, float2 uv, uint kind) {
    float t = atmosphere.x;
    float phase = atmosphere.y;
    float2 p = uv * float2(1.776, 1.0);
    float cloud = pigmentNoise(p * float2(2.4, 4.2) + float2(phase - 0.19*t, 0.04*t));
    float ground = kind == 0 ? smoothstep(0.7,0.81,uv.y)
                  : kind == 1 ? 1 : smoothstep(0.26, 0.49, uv.y);
    float light = (cloud - 0.48) * (0.045 + ground * 0.26);
    if (kind == 2) {
        float2 leaf = float2(p.x - 0.36*p.y, p.y + 0.22*p.x) * float2(23, 48);
        leaf += float2(0.68*sin(t*1.77+uv.y*8), 0.47*sin(t*1.25+uv.x*13));
        float dapple = pigmentNoise(leaf + cloud);
        // A bank of shade extends from the tree across the lettering.
        float shade = 1 - smoothstep(0.11,0.53,uv.x - uv.y*0.07 + 0.07*dapple);
        colour = lerp(colour,colour*float3(0.61,0.68,0.83)+float3(0.018,0.014,0.042),shade*ground);
        light += (smoothstep(0.48, 0.84, dapple) - 0.3)
               * (1 - smoothstep(0.26, 0.85, uv.x - 0.25*uv.y)) * 0.21;
    }
    float3 sun = float3(1.0, 0.73, 0.37);
    colour += light * sun * (0.31 + 0.57*colour);
    return colour;
}

float4 oil_ps(Varying i) : SV_Target {
    float2 xy = i.pos.xy - rect.xy;
    float2 edge = min(i.pos.xy - mask.xy, mask.xy + mask.zw - i.pos.xy);
    float radius = target.w;
    float2 q = abs(xy - 0.5 * rect.zw) - 0.5 * rect.zw + radius;
    // Same continuous superellipse as forma_geometry::continuous_rect_sdf
    // at the player's 0.6 smoothness, i.e. exponent 4.
    float2 outside = max(q, 0);
    float2 square = outside * outside;
    float dist = sqrt(sqrt(dot(square,square))) + min(max(q.x,q.y), 0) - radius;
    float coverage = saturate(0.5 - dist) * target.z;
    float2 uv = i.uv;
    uint kind = i.layer;
    float2 dim = kind < 3 ? float2(1672,941) : kind == 5 ? float2(1024,1536) : float2(1254,1254);
    float2 dx = ddx(uv) * dim, dy = ddy(uv) * dim;
    float lod = max(i.depthLight.x, 0.5*log2(max(1, max(dot(dx,dx),dot(dy,dy)))) - 0.16);
    clip(min(min(edge.x,edge.y), coverage-0.0001));

    if (kind == 9) {
        float2 d = abs(uv) - i.depthLight.yx;
        float distance = length(max(d,0)) + min(max(d.x,d.y),0);
        float shade = 1 - smoothstep(-0.022,0.14,distance);
        return float4(i.tint.rgb,coverage*i.tint.a*shade);
    }
    float4 paint = 1;
    [branch] if (kind == 0) paint = meadow.SampleLevel(pigment, uv, lod);
    else if (kind == 1) paint = wind.SampleLevel(pigment, uv, lod);
    else if (kind == 2) paint = path.SampleLevel(pigment, uv, lod);
    else if (kind == 3) paint = poppy.SampleLevel(pigment, uv, lod);
    else if (kind == 4) paint = parasol.SampleLevel(pigment, uv, lod);
    else if (kind == 5) paint = dress.SampleLevel(pigment, uv, lod);
    else if (kind == 7) {
        // Soft-edged ground contact shadow or pollen in defocus.
        float2 d = uv*2 - 1;
        coverage *= pow(saturate(1 - dot(d,d)), 2.5);
    } else if (kind == 8) {
        // Tapered brush stroke with a broken edge.
        float rib = 0.87 + 0.13 * pigmentNoise(uv * float2(6, 23));
        coverage *= (1 - smoothstep(0.47, 1, abs(2*uv.x-1))) * rib;
    }
    float3 c = paint.rgb / max(paint.a, 1.0/255.0);
    if (kind < 3) c = outdoors(c, uv, kind);
    float warm = atmosphere.z;
    c *= i.tint.rgb * i.depthLight.y;
    c += (warm * float3(0.066,0.014,-0.058) + atmosphere.w) * (0.37 + 0.64*c);
    float alpha = i.tint.a;
    if (kind == 1 && alpha < 1.) {
        // The lens descends into the grass. Strokes in the lower left take
        // focus first, then the tall stems, following their painted slant.
        float2 axis = float2(uv.x + 0.64*uv.y, uv.y - 0.37*uv.x);
        float bristles = pigmentNoise(axis*float2(68, 3));
        float sweep = 1. - uv.y + 0.23*uv.x + 0.236*(bristles-0.5)
                    + 0.16*(paint.g-0.5);
        float front = alpha * 1.98 - 0.38;
        alpha = smoothstep(sweep - 0.20, sweep + 0.20, front);
    }
    return float4(saturate(c), paint.a * alpha * coverage);
}
