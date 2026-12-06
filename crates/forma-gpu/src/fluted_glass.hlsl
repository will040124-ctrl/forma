// Architectural Fluted Glass compute shader (Direct3D 11 CS 5.0):
// Cylindrical glass flutes with chromatic dispersion, 13-tap anisotropic Gaussian
// diffusion, dual-edge Fresnel specular bevels, and IGN TPDF anti-banding dither.

cbuffer Uniforms : register(b0) {
    float2 out_size;
    float2 cover_size;
    float ridges;
    float distortion;
    float blur_radius;
    float overlay;
    float grain;
    float light_mode;
    float _pad0;
    float _pad1;
    float4 overlay_color;
};

Texture2D<float4> cover_tex : register(t0);
SamplerState cover_sampler : register(s0);
RWTexture2D<unorm float4> out_tex : register(u0);

float ign(float2 pos) {
    return frac(52.9829189 * frac(dot(pos, float2(0.06711056, 0.00583715))));
}

float2 cover_fit_uv(float2 uv) {
    float out_aspect = out_size.x / max(out_size.y, 1.0);
    float src_aspect = cover_size.x / max(cover_size.y, 1.0);
    float2 crop = float2(min(1.0, out_aspect / src_aspect), min(1.0, src_aspect / out_aspect));
    return uv * crop + (float2(1.0, 1.0) - crop) * 0.5;
}

float3 sample_blurred(float2 uv, float v_step, float h_step, float chroma_dx) {
    float3 acc = float3(0.0, 0.0, 0.0);
    float w_sum = 0.0;
    [unroll]
    for (int i = -6; i <= 6; i++) {
        float fi = (float)i;
        float w = exp(-(fi * fi) / 14.0);
        float2 base = uv + float2(fi * h_step * 0.24, fi * v_step);
        float2 suv_r = clamp(base + float2(chroma_dx, 0.0), float2(0.002, 0.002), float2(0.998, 0.998));
        float2 suv_g = clamp(base, float2(0.002, 0.002), float2(0.998, 0.998));
        float2 suv_b = clamp(base - float2(chroma_dx, 0.0), float2(0.002, 0.002), float2(0.998, 0.998));
        float3 col = float3(
            cover_tex.SampleLevel(cover_sampler, suv_r, 0.0).r,
            cover_tex.SampleLevel(cover_sampler, suv_g, 0.0).g,
            cover_tex.SampleLevel(cover_sampler, suv_b, 0.0).b
        );
        acc += col * w;
        w_sum += w;
    }
    return acc / max(w_sum, 0.001);
}

[numthreads(8, 8, 1)]
void main(uint3 gid : SV_DispatchThreadID) {
    uint w, h;
    out_tex.GetDimensions(w, h);
    if (gid.x >= w || gid.y >= h) {
        return;
    }
    float2 dim = max(float2((float)w, (float)h), float2(1.0, 1.0));
    float2 uv = float2((float)gid.x + 0.5, (float)gid.y + 0.5) / dim;
    float r_count = max(ridges, 8.0);

    float flute_coord = uv.x * r_count + uv.y * 0.22;
    float phase = frac(flute_coord);
    float centered = phase * 2.0 - 1.0;

    // Cylindrical glass rib profile with gentle curved shoulder.
    float lens_slope = sin(centered * 3.14159265) * (0.84 + 0.16 * cos(centered * 3.14159265));
    float refract_x = lens_slope * distortion / r_count;
    float refract_y = 0.006 * distortion * cos(phase * 6.2831853);
    float chroma_dx = lens_slope * 0.0028 * distortion;

    float2 fit_uv = cover_fit_uv(uv);
    float2 sample_uv = fit_uv + float2(refract_x, refract_y);

    float blur_v = clamp(blur_radius, 0.0, 0.08) * 0.72;
    float blur_h = blur_v * 0.30;
    float3 rgb = sample_blurred(sample_uv, blur_v, blur_h, chroma_dx);

    // Subtle groove occlusion + primary & secondary glass Fresnel highlights.
    float edge_shadow = smoothstep(0.62, 0.99, abs(centered));
    float hl1_base = max(0.0, 1.0 - abs(phase - 0.20) * 6.4);
    float hl2_base = max(0.0, 1.0 - abs(phase - 0.84) * 7.8);
    float hl1 = (hl1_base > 1e-6) ? pow(hl1_base, 2.6) : 0.0;
    float hl2 = (hl2_base > 1e-6) ? pow(hl2_base, 3.2) : 0.0;
    float tint_scale = (light_mode > 0.5) ? 0.24 : 0.17;
    float hl_val = (hl1 * 0.38 + hl2 * 0.14) * tint_scale;
    rgb = rgb * (1.0 - edge_shadow * 0.12) + float3(hl_val, hl_val, hl_val);

    float2 p = float2((float)gid.x, (float)gid.y);
    float tpdf_grain = (ign(p) - ign(p + float2(23.0, 11.0))) * clamp(grain, 0.0, 0.12) * 0.65;
    rgb = clamp(rgb + float3(tpdf_grain, tpdf_grain, tpdf_grain), float3(0.0, 0.0, 0.0), float3(1.0, 1.0, 1.0));
    rgb = lerp(rgb, overlay_color.rgb, clamp(overlay, 0.0, 1.0));

    float anti_band = (ign(p + float2(7.0, 5.0)) - ign(p + float2(19.0, 29.0))) * (1.1 / 255.0);
    rgb = clamp(rgb + float3(anti_band, anti_band, anti_band), float3(0.0, 0.0, 0.0), float3(1.0, 1.0, 1.0));

    out_tex[gid.xy] = float4(rgb, 1.0);
}
