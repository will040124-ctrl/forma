// High-fidelity Latent fluid backdrop compute shader (Direct3D 11 CS 5.0):
// 6-spot linear-light domain-warped mesh fluid + silk specular sheen + pixel-aligned
// film micro-grain + optional 4x4 Bayer warp dither + IGN TPDF anti-banding dither.

cbuffer Uniforms : register(b0) {
    float2 resolution;
    float mesh_time;
    float dither_time;
    float distortion;
    float swirl;
    float dither_size;
    float dither_opacity;
    float show_dither;
    float overlay;
    float mesh_scale;
    float dither_scale;
    float saturate_amt;
    float brightness;
    float vignette;
    float _pad0;
    float4 dither_back;
    float4 dither_front;
    float4 overlay_color;
    float4 mesh[6];
};

RWTexture2D<unorm float4> out_tex : register(u0);

float hash21(float2 p_in) {
    float2 p = frac(p_in * float2(0.3183099, 0.3678794)) + float2(0.1, 0.1);
    float d = dot(p, p + float2(19.19, 19.19));
    p = p + float2(d, d);
    return frac(p.x * p.y);
}

// Interleaved Gradient Noise (Jimenez 2014) for invisible blue-noise-like anti-banding.
float ign(float2 pos) {
    return frac(52.9829189 * frac(dot(pos, float2(0.06711056, 0.00583715))));
}

float value_noise(float2 st) {
    float2 i = floor(st);
    float2 f = frac(st);
    float a = hash21(i);
    float b = hash21(i + float2(1.0, 0.0));
    float c = hash21(i + float2(0.0, 1.0));
    float d = hash21(i + float2(1.0, 1.0));
    float2 uu = f * f * (float2(3.0, 3.0) - 2.0 * f);
    return lerp(lerp(a, b, uu.x), lerp(c, d, uu.x), uu.y);
}

float2 rotate_uv(float2 uv, float th) {
    float c = cos(th);
    float s = sin(th);
    return float2(c * uv.x - s * uv.y, s * uv.x + c * uv.y);
}

float3 srgb_to_linear(float3 c) {
    float3 x = clamp(c, float3(0.0, 0.0, 0.0), float3(1.0, 1.0, 1.0));
    return pow(x, float3(2.2, 2.2, 2.2));
}

float3 linear_to_srgb(float3 c) {
    float3 x = clamp(c, float3(0.0, 0.0, 0.0), float3(1.0, 1.0, 1.0));
    return pow(x, float3(1.0 / 2.2, 1.0 / 2.2, 1.0 / 2.2));
}

float2 spot(int i, float t) {
    float fi = (float)i;
    float a = fi * 0.41;
    float b = 0.58 + frac(fi / 3.0) * 0.85;
    float c = 0.76 + frac((fi + 1.0) / 4.0) * 0.92;
    float x = sin(t * b + a) * 0.48 + 0.06 * cos(t * 0.43 + fi * 1.7);
    float y = cos(t * c + a * 1.5) * 0.48 + 0.06 * sin(t * 0.37 + fi * 2.1);
    return float2(0.5, 0.5) + float2(x, y);
}

float2 zoom_uv(float2 uv, float scale) {
    return float2(0.5, 0.5) + (uv - float2(0.5, 0.5)) / max(scale, 0.001);
}

float4 mesh_color(float2 uv_in, float2 pixel_pos, float aspect) {
    float2 uv = uv_in;
    float t = 0.46 * (mesh_time + 41.5);
    float2 centered_ar = (uv - float2(0.5, 0.5)) * float2(aspect, 1.0);
    float radius = smoothstep(0.0, 0.95, length(centered_ar));
    float center = 1.0 - radius * 0.88;

    // Three smooth harmonic fluid warp octaves for silky organic drapery.
    float2 warp_accum = float2(0.0, 0.0);
    [unroll]
    for (int step_idx = 1; step_idx <= 3; step_idx++) {
        float i = (float)step_idx;
        float sy = smoothstep(0.0, 1.0, uv.y);
        float sx = smoothstep(0.0, 1.0, uv.x);
        float dx = distortion * center / (i * 1.08) * sin(t * 0.92 + i * 0.55 * sy + i * 0.7) * cos(0.24 * t + i * 2.25 * sy);
        float dy = distortion * center / (i * 1.08) * cos(t * 0.88 + i * 1.95 * sx - i * 0.4) * sin(0.19 * t + i * 1.35 * sy + 0.8);
        uv.x += dx;
        uv.y += dy;
        warp_accum += float2(dx, dy);
    }

    float2 turned = (uv - float2(0.5, 0.5)) * float2(aspect, 1.0);
    turned = rotate_uv(turned, -2.6 * swirl * radius);
    turned = turned / float2(aspect, 1.0) + float2(0.5, 0.5);

    // Linear-light inverse-distance radial basis blending avoids muddy sRGB dips.
    float3 color_lin = float3(0.0, 0.0, 0.0);
    float opacity = 0.0;
    float total = 0.0;
    [unroll]
    for (int i = 0; i < 6; i++) {
        float2 pos = spot(i, t);
        float4 ink = mesh[i];
        float2 delta = (turned - pos) * float2(aspect * 0.78, 1.0);
        float d2 = dot(delta, delta);
        float dist = pow(max(d2, 1e-6), 1.65);
        float weight = 1.0 / (dist + 0.012);
        color_lin += srgb_to_linear(ink.rgb) * ink.a * weight;
        opacity += ink.a * weight;
        total += weight;
    }
    float inv_scale = max(0.0001, total);
    float3 color = linear_to_srgb(color_lin / inv_scale);
    opacity = opacity / inv_scale;

    // Subtle silk sheen ribbon following the fluid shear field.
    float ribbon = sin(dot(turned, float2(5.2, 3.8)) + t * 0.7 + length(warp_accum) * 6.5);
    float sheen = smoothstep(0.55, 1.0, ribbon) * 0.032 * center;
    color = clamp(color + float3(sheen, sheen, sheen), float3(0.0, 0.0, 0.0), float3(1.0, 1.0, 1.0));

    // Pixel-locked fine film micro-grain (no Nyquist aliasing shimmer).
    float2 grain_uv = pixel_pos * 0.52;
    float g1 = value_noise(rotate_uv(grain_uv, 0.78) + float2(3.1, 1.7));
    float g2 = value_noise(rotate_uv(grain_uv * 1.45, 2.05) + float2(-2.3, 4.1));
    float grain_signed = (g1 + g2) - 1.0; // smooth triangular micro-grain
    color = clamp(color + float3(grain_signed, grain_signed, grain_signed) * 0.014, float3(0.0, 0.0, 0.0), float3(1.0, 1.0, 1.0));
    opacity = clamp(opacity, 0.0, 1.0);
    return float4(color, opacity);
}

static const float BAYER4[16] = {
    0.0, 8.0, 2.0, 10.0,
    12.0, 4.0, 14.0, 6.0,
    3.0, 11.0, 1.0, 9.0,
    15.0, 7.0, 13.0, 5.0
};

float bayer4(float2 uv) {
    int2 pos = int2(frac(uv / 4.0) * 4.0);
    int x = clamp(pos.x, 0, 3);
    int y = clamp(pos.y, 0, 3);
    return BAYER4[y * 4 + x] / 16.0;
}

float3 grade(float3 rgb) {
    float gray = dot(rgb, float3(0.2126, 0.7152, 0.0722));
    return clamp(lerp(float3(gray, gray, gray), rgb, saturate_amt) * brightness, float3(0.0, 0.0, 0.0), float3(1.0, 1.0, 1.0));
}

float3 dither_ink(float2 uv) {
    float2 local = zoom_uv(uv, dither_scale) * resolution;
    float px_size = max(dither_size, 1.0);
    float2 px_uv = (local - 0.5 * resolution) / px_size;
    float2 snapped = (floor(px_uv) + 0.5) * px_size;
    float2 shape_uv = (snapped + float2(0.5, 0.5)) * (0.0045 * (480.0 / max(resolution.x, 1.0)));
    float t = 0.5 * dither_time;
    [unroll]
    for (int step_idx = 1; step_idx < 6; step_idx++) {
        float i = (float)step_idx;
        shape_uv.x = shape_uv.x + 0.6 / i * cos(i * 2.5 * shape_uv.y + t);
        shape_uv.y = shape_uv.y + 0.6 / i * cos(i * 1.5 * shape_uv.x + t);
    }
    float shape = 0.15 / max(0.001, abs(sin(t - shape_uv.y - shape_uv.x)));
    shape = smoothstep(0.02, 1.0, shape);
    float threshold = bayer4(px_uv) - 0.5;
    float on = step(0.5, shape + threshold);
    return lerp(dither_back.rgb, dither_front.rgb, on);
}

float soft_channel(float b, float s) {
    if (s <= 0.5) {
        return b - (1.0 - 2.0 * s) * b * (1.0 - b);
    }
    float d = (b <= 0.25) ? (((16.0 * b - 12.0) * b + 4.0) * b) : sqrt(max(b, 0.0));
    return b + (2.0 * s - 1.0) * (d - b);
}

float3 soft_light(float3 base, float3 blend) {
    return float3(
        soft_channel(base.r, blend.r),
        soft_channel(base.g, blend.g),
        soft_channel(base.b, blend.b)
    );
}

[numthreads(8, 8, 1)]
void main(uint3 gid : SV_DispatchThreadID) {
    uint w, h;
    out_tex.GetDimensions(w, h);
    if (gid.x >= w || gid.y >= h) {
        return;
    }
    float2 dim = max(float2((float)w, (float)h), float2(1.0, 1.0));
    float2 pixel_pos = float2((float)gid.x + 0.5, (float)gid.y + 0.5);
    float2 uv = pixel_pos / dim;
    float aspect = dim.x / dim.y;

    float4 mesh_sample = mesh_color(zoom_uv(uv, mesh_scale), pixel_pos, aspect);
    float3 covered = mesh_sample.rgb * mesh_sample.a + overlay_color.rgb * (1.0 - mesh_sample.a);
    float3 rgb = grade(covered);

    if (show_dither > 0.5) {
        float3 ink = dither_ink(uv);
        float3 mixed = soft_light(rgb, ink);
        rgb = lerp(rgb, mixed, clamp(dither_opacity, 0.0, 1.0));
    }

    rgb = lerp(rgb, overlay_color.rgb, clamp(overlay, 0.0, 1.0));

    if (vignette > 0.001) {
        float2 d = (uv - float2(0.5, 0.46)) * float2(1.12, 1.32);
        float edge = smoothstep(0.30, 1.08, length(d));
        rgb = lerp(rgb, overlay_color.rgb, edge * clamp(vignette, 0.0, 0.65));
    }

    // Triangular PDF Interleaved Gradient Noise completely suppresses 8-bit banding.
    float2 dither_seed = float2((float)gid.x, (float)gid.y) + float2(frac(mesh_time * 3.1) * 19.0, frac(mesh_time * 2.3) * 13.0);
    float tpdf = (ign(dither_seed) - ign(dither_seed + float2(17.0, 31.0))) * (1.15 / 255.0);
    rgb = clamp(rgb + float3(tpdf, tpdf, tpdf), float3(0.0, 0.0, 0.0), float3(1.0, 1.0, 1.0));

    out_tex[gid.xy] = float4(rgb, 1.0);
}
