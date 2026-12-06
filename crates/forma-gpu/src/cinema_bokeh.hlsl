// Original Forma HiFi Cinema Darkroom Bokeh compute shader (Direct3D 11 CS 5.0):
// 35mm panavision anamorphic oval bokeh across 3 depth planes, bright-ring lens
// aberration, onset-driven horizontal anamorphic flare streak, warm edge light leak,
// Kodak-inspired film curve, silver-halide micro-grain, and IGN TPDF anti-banding.

cbuffer Uniforms : register(b0) {
    float2 resolution;
    float time;
    float bass;
    float onset;
    float vocal;
    float light_mode;
    float overlay;
    float4 overlay_color;
    float4 palette[6];
};

RWTexture2D<unorm float4> out_tex : register(u0);

float hash11(float p) {
    p = frac(p * 0.1031);
    p *= p + 33.33;
    p *= p + p;
    return frac(p);
}

float ign(float2 pos) {
    return frac(52.9829189 * frac(dot(pos, float2(0.06711056, 0.00583715))));
}

float3 srgb_to_linear(float3 c) {
    return pow(clamp(c, float3(0.0, 0.0, 0.0), float3(1.0, 1.0, 1.0)), float3(2.2, 2.2, 2.2));
}

float3 linear_to_srgb(float3 c) {
    return pow(clamp(c, float3(0.0, 0.0, 0.0), float3(1.0, 1.0, 1.0)), float3(1.0 / 2.2, 1.0 / 2.2, 1.0 / 2.2));
}

// Filmic tone curve with lifted darkroom shadows and soft shoulder compression.
float3 film_curve(float3 x) {
    float3 a = x * (2.51 * x + 0.03);
    float3 b = x * (2.43 * x + 0.59) + 0.14;
    return clamp(a / max(b, float3(1e-4, 1e-4, 1e-4)), float3(0.0, 0.0, 0.0), float3(1.0, 1.0, 1.0));
}

[numthreads(8, 8, 1)]
void main(uint3 gid : SV_DispatchThreadID) {
    uint w, h;
    out_tex.GetDimensions(w, h);
    if (gid.x >= w || gid.y >= h) {
        return;
    }

    float2 dim = max(float2((float)w, (float)h), float2(1.0, 1.0));
    float2 px = float2((float)gid.x + 0.5, (float)gid.y + 0.5);
    float2 uv = px / dim;
    float aspect = dim.x / dim.y;

    float3 p0 = srgb_to_linear(palette[0].rgb);
    float3 p1 = srgb_to_linear(palette[1].rgb);
    float3 p2 = srgb_to_linear(palette[2].rgb);
    float3 p3 = srgb_to_linear(palette[3].rgb);
    float3 p4 = srgb_to_linear(palette[4].rgb);
    float3 p5 = srgb_to_linear(palette[5].rgb);
    float3 ov_lin = srgb_to_linear(overlay_color.rgb);

    // Warm darkroom studio base wash with slow atmospheric breathing.
    float base_mix = clamp(uv.x * 0.55 + uv.y * 0.45 + 0.08 * sin(time * 0.22 + uv.x * 2.1), 0.0, 1.0);
    float3 col_lin = lerp(p0, p3, base_mix) * ((light_mode > 0.5) ? 0.62 : 0.34);
    col_lin = lerp(ov_lin, col_lin, (light_mode > 0.5) ? 0.58 : 0.78);

    // Three depth layers of 35mm anamorphic oval bokeh discs (24 orbs total).
    float focus_breath = 1.0 + bass * 0.16;
    float3 bokeh_acc = float3(0.0, 0.0, 0.0);

    for (int i = 0; i < 24; i++) {
        float fi = (float)i;
        float depth = (i < 8) ? 0.35 : ((i < 17) ? 0.72 : 1.12); // far, mid, near
        float seed_x = hash11(fi * 17.3 + 1.1);
        float seed_y = hash11(fi * 29.7 + 4.3);
        float seed_r = hash11(fi * 43.1 + 9.7);
        float speed = (0.045 + 0.035 * seed_r) * depth;

        float2 pos = float2(
            frac(seed_x + time * speed * ((i % 2 == 0) ? 0.42 : -0.34) + 0.04 * sin(time * 0.31 + fi)),
            0.08 + 0.84 * frac(seed_y + 0.055 * cos(time * 0.27 + fi * 1.4))
        );
        pos.x = pos.x * 1.24 - 0.12;

        // 1.85:1 anamorphic squeeze: vertical cinema bokeh ovals.
        float2 d = (uv - pos) * float2(aspect * 1.38, 0.86);
        float radius = (0.048 + 0.135 * seed_r * depth) * focus_breath;
        float r = length(d) / max(radius, 0.005);

        if (r < 1.85) {
            float softness = (i < 8) ? 0.42 : ((i < 17) ? 0.16 : 0.26);
            float disc = 1.0 - smoothstep(1.0 - softness, 1.0 + softness * 0.45, r);
            // Authentic cinema spherical-aberration bright aperture ring on mid-plane orbs.
            float ring = smoothstep(0.64, 0.91, r) * (1.0 - smoothstep(0.92, 1.06, r));
            float halo = exp(-r * r * 1.35) * 0.28;
            float ring_weight = (i >= 8 && i < 17) ? 0.46 : 0.18;
            float energy = (disc * 0.62 + ring * ring_weight + halo) * (0.20 + 0.22 * (1.0 - depth * 0.32));

            int ci = i % 6;
            float3 orb_col = (ci == 0) ? p0 : ((ci == 1) ? p1 : ((ci == 2) ? p2 : ((ci == 3) ? p3 : ((ci == 4) ? p4 : p5))));
            // Subtle warm halation shift on bright discs.
            orb_col = lerp(orb_col, float3(1.0, 0.82, 0.62), 0.14 * ring);
            bokeh_acc += orb_col * energy;
        }
    }

    float bokeh_gain = (light_mode > 0.5) ? 0.55 : 0.88;
    col_lin += bokeh_acc * bokeh_gain;

    // Horizontal anamorphic lens flare streak pulsed gently by vocal & onset transients.
    float streak_y = 0.46 + 0.09 * sin(time * 0.38);
    float streak_x = 0.50 + 0.18 * cos(time * 0.24);
    float streak_env = exp(-abs(uv.y - streak_y) * 26.0) * exp(-abs(uv.x - streak_x) * 2.1);
    float streak_amp = (0.06 + 0.18 * vocal + 0.24 * onset) * ((light_mode > 0.5) ? 0.45 : 0.90);
    float3 flare_col = lerp(p2, p5, 0.45) * float3(0.95, 1.02, 1.15);
    col_lin += flare_col * streak_env * streak_amp;

    // 35mm darkroom warm edge light leak sweeping gently along left/bottom frame border.
    float leak_phase = 0.5 + 0.5 * sin(time * 0.29 + uv.y * 2.4);
    float left_edge = exp(-uv.x * 5.2) * (0.55 + 0.45 * leak_phase);
    float corner_edge = exp(-length((uv - float2(0.96, 0.88)) * float2(aspect, 1.0)) * 2.8);
    float3 leak_warm = lerp(float3(0.92, 0.34, 0.16), p1, 0.42);
    float leak_scale = (light_mode > 0.5) ? 0.12 : 0.24;
    col_lin += leak_warm * (left_edge * 0.65 + corner_edge * 0.55) * leak_scale * (1.0 + bass * 0.35);

    // Filmic tone mapping & conversion to sRGB.
    float3 rgb = (light_mode > 0.5)
        ? linear_to_srgb(clamp(col_lin, float3(0.0, 0.0, 0.0), float3(1.0, 1.0, 1.0)))
        : linear_to_srgb(film_curve(col_lin * 1.18));

    // Theme readability veil + soft cinema lens vignette.
    rgb = lerp(rgb, overlay_color.rgb, clamp(overlay, 0.0, 1.0));
    float2 vig_d = (uv - float2(0.5, 0.48)) * float2(1.10, 1.28);
    float vig = smoothstep(0.32, 1.08, length(vig_d));
    rgb = lerp(rgb, overlay_color.rgb * ((light_mode > 0.5) ? 0.94 : 0.60), vig * ((light_mode > 0.5) ? 0.24 : 0.42));

    // Fine 35mm silver-halide grain (pixel-locked triangular distribution) + anti-banding.
    float2 grain_seed = px + float2(frac(time * 2.1) * 31.0, frac(time * 1.7) * 19.0);
    float grain = (ign(grain_seed) - ign(grain_seed + float2(17.0, 29.0))) * 0.022;
    rgb = clamp(rgb + float3(grain, grain, grain), float3(0.0, 0.0, 0.0), float3(1.0, 1.0, 1.0));

    out_tex[gid.xy] = float4(rgb, 1.0);
}
