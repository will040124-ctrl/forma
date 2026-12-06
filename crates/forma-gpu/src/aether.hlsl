cbuffer Uniforms : register(b0) {
    float4 rect;
    float4 p0;
    float4 p1;
    float4 tint;
    float4 info;
};

Texture2D<float4> scene_tex : register(t0);
RWTexture2D<unorm float4> out_tex : register(u0);

float2 scene_dims() {
    return info.zw;
}

float3 load_scene(float2 p) {
    float2 d = scene_dims();
    float2 q = clamp(p, float2(0.5, 0.5), d - float2(0.5, 0.5));
    return scene_tex.Load(int3(int2(q), 0)).rgb;
}

float3 sample_diffused(float2 p, float radius) {
    float r = max(radius, 0.5);
    float3 a = load_scene(p + float2(r, 0.0));
    float3 b = load_scene(p - float2(r, 0.0));
    float3 c = load_scene(p + float2(0.0, r));
    float3 d = load_scene(p - float2(0.0, r));
    float3 e = load_scene(p + float2(r, r) * 0.7071);
    float3 f = load_scene(p - float2(r, r) * 0.7071);
    return (a + b + c + d + e + f) / 6.0;
}

[numthreads(8, 8, 1)]
void main(uint3 gid : SV_DispatchThreadID) {
    uint out_w, out_h;
    out_tex.GetDimensions(out_w, out_h);
    if (gid.x >= out_w || gid.y >= out_h) {
        return;
    }

    float2 local = float2((float)gid.x + 0.5, (float)gid.y + 0.5);
    float2 half_ext = rect.zw * 0.5;
    float2 c = (local - half_ext) / max(half_ext, float2(1.0, 1.0));
    float n = max(p1.z, 1.0);
    float ax = abs(c.x);
    float ay = abs(c.y);
    float r = pow(max(ax, 1e-6), n) + pow(max(ay, 1e-6), n);
    float coverage = 1.0 - smoothstep(0.965, 1.0, r);
    if (coverage <= 0.001) {
        out_tex[gid.xy] = float4(0.0, 0.0, 0.0, 0.0);
        return;
    }

    float thickness = sqrt(clamp(1.0 - r, 0.0, 1.0));
    float2 g = float2(
        n * pow(max(ax, 1e-4), n - 1.0) * sign(c.x) / max(half_ext.x, 1.0),
        n * pow(max(ay, 1e-4), n - 1.0) * sign(c.y) / max(half_ext.y, 1.0)
    );
    float glen = length(g);
    float2 normal = (glen > 1e-5) ? (g / glen) : float2(0.0, 0.0);

    float transmission = p0.x;
    float refraction = p0.y;
    float diffusion = clamp(p0.z, 0.0, 1.0);
    float absorption = p0.w;
    float depth = p1.x;
    float scattering = p1.y;
    int quality = (int)(p1.w + 0.5);

    float disp = 240.0 * refraction * (1.0 - thickness * thickness);
    float2 offset = local - normal * disp;
    float3 base = load_scene(rect.xy + offset);

    float3 col = base;
    if (quality >= 1 && diffusion > 0.001) {
        float3 diffused = sample_diffused(rect.xy + offset, 2.0 + depth * 12.0);
        col = lerp(base, diffused, diffusion);
    }

    if (quality >= 2 && scattering > 0.001) {
        float3 far_col = sample_diffused(rect.xy + offset, 18.0 + depth * 40.0);
        float lum = dot(far_col, float3(0.2126, 0.7152, 0.0722));
        float2 local_uv = local / max(rect.zw, float2(1.0, 1.0));
        float2 lp = float2(tint.w, info.x);
        float2 dv = local_uv - lp;
        float d2 = dot(dv, dv);
        float field = exp(-d2 * 3.2);
        col += far_col * (scattering * field * (0.25 + lum * 0.5));
    }

    col *= transmission;
    float3 sigma = -log(max(tint.rgb, float3(1e-3, 1e-3, 1e-3)));
    float tau = absorption * 2.4 * thickness;
    col *= exp(-sigma * tau);

    float3 clamped = clamp(col, float3(0.0, 0.0, 0.0), float3(1.0, 1.0, 1.0));
    float3 srgb = pow(max(clamped, float3(1e-6, 1e-6, 1e-6)), float3(1.0 / 2.2, 1.0 / 2.2, 1.0 / 2.2));
    srgb = (clamped <= float3(1e-6, 1e-6, 1e-6)) ? float3(0.0, 0.0, 0.0) : srgb;
    out_tex[gid.xy] = float4(srgb, coverage);
}
