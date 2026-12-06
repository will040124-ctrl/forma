// Original Forma HiFi Liquid Chrome compute shader (Direct3D 11 CS 5.0):
// Sculptural molten-chrome heightfield with analytic central-difference normals,
// studio cyclorama reflections mapped from album 6-color palette, thin-film
// iridescent Fresnel edge highlights, brushed sheen, and IGN TPDF anti-banding.

cbuffer Uniforms : register(b0) {
    float2 resolution;
    float time;
    float bass;
    float mid;
    float vocal;
    float light_mode;
    float overlay;
    float4 overlay_color;
    float4 palette[6];
};

RWTexture2D<unorm float4> out_tex : register(u0);

float ign(float2 pos) {
    return frac(52.9829189 * frac(dot(pos, float2(0.06711056, 0.00583715))));
}

float3 srgb_to_linear(float3 c) {
    return pow(clamp(c, float3(0.0, 0.0, 0.0), float3(1.0, 1.0, 1.0)), float3(2.2, 2.2, 2.2));
}

float3 linear_to_srgb(float3 c) {
    return pow(clamp(c, float3(0.0, 0.0, 0.0), float3(1.0, 1.0, 1.0)), float3(1.0 / 2.2, 1.0 / 2.2, 1.0 / 2.2));
}

float2 rot2(float2 p, float a) {
    float c = cos(a);
    float s = sin(a);
    return float2(c * p.x - s * p.y, s * p.x + c * p.y);
}

// Smooth sculptural fluid metal elevation field (3 harmonic warped octaves).
float chrome_height(float2 p_in, float t, float amp) {
    float2 p = p_in * 1.45;
    float2 q = p;
    q.x += 0.42 * sin(p.y * 1.65 + t * 0.72) + 0.22 * cos(p.x * 1.25 - t * 0.53);
    q.y += 0.42 * cos(p.x * 1.55 - t * 0.64) + 0.22 * sin(p.y * 1.35 + t * 0.48);

    float2 r = rot2(q, 0.48 + 0.12 * sin(t * 0.25));
    float h = 0.0;
    h += 0.50 * sin(r.x * 2.1 + t * 0.62) * cos(r.y * 1.7 - t * 0.44);
    h += 0.30 * sin(dot(q, float2(2.6, -2.1)) + t * 0.88 + 0.9 * sin(r.x * 1.8));
    h += 0.16 * cos(length(q * float2(1.1, 1.35)) * 4.4 - t * 1.15);
    return h * amp;
}

// Spectral thin-film interference tint (Iridescent Fresnel).
float3 thin_film(float phase) {
    float3 c = 0.5 + 0.5 * cos(6.2831853 * (phase + float3(0.0, 0.33, 0.67)));
    return clamp(c, float3(0.0, 0.0, 0.0), float3(1.0, 1.0, 1.0));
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
    float2 p = (uv - float2(0.5, 0.5)) * float2(aspect, 1.0);

    float t = time * (0.68 + mid * 0.28);
    float amp = 0.58 + bass * 0.32;
    float eps = 0.0065;

    float h0 = chrome_height(p, t, amp);
    float hx = chrome_height(p + float2(eps, 0.0), t, amp) - chrome_height(p - float2(eps, 0.0), t, amp);
    float hy = chrome_height(p + float2(0.0, eps), t, amp) - chrome_height(p - float2(0.0, eps), t, amp);
    float3 N = normalize(float3(-hx / (2.0 * eps), -hy / (2.0 * eps), 1.45));
    float3 V = float3(0.0, 0.0, 1.0);
    float3 R = reflect(-V, N);

    float3 c0 = srgb_to_linear(palette[0].rgb);
    float3 c1 = srgb_to_linear(palette[1].rgb);
    float3 c2 = srgb_to_linear(palette[2].rgb);
    float3 c3 = srgb_to_linear(palette[3].rgb);
    float3 c4 = srgb_to_linear(palette[4].rgb);
    float3 c5 = srgb_to_linear(palette[5].rgb);

    // Studio cyclorama reflection bands mapped from reflection vector R.
    float azimuth = atan2(R.y, R.x) / 6.2831853 + 0.5;
    float elev = clamp(R.y * 0.5 + 0.5, 0.0, 1.0);
    float band1 = smoothstep(0.18, 0.52, sin(R.x * 5.2 + R.y * 2.6 + time * 0.35) * 0.5 + 0.5);
    float band2 = smoothstep(0.45, 0.92, cos(R.y * 6.8 - R.x * 3.1 - time * 0.28) * 0.5 + 0.5);
    float dark_ribbon = smoothstep(0.25, 0.78, sin((R.x - R.y) * 4.2 + h0 * 1.8) * 0.5 + 0.5);

    float3 studio_warm = lerp(c0, c2, band1);
    float3 studio_cool = lerp(c3, c5, band2);
    float3 env = lerp(studio_cool, studio_warm, smoothstep(0.15, 0.85, elev));
    env = lerp(env, c1, 0.28 * sin(azimuth * 6.2831853 + 1.2) * 0.5 + 0.14);

    // Metallic dark negative-fill contrast ribbons give liquid chrome real depth.
    float3 base_metal = (light_mode > 0.5)
        ? lerp(float3(0.62, 0.64, 0.68), env * 0.88 + float3(0.24, 0.24, 0.25), 0.72)
        : lerp(float3(0.025, 0.030, 0.042), env * 1.15, 0.26 + 0.74 * dark_ribbon);

    // Dual studio softbox specular glints driven by vocal presence.
    float3 L1 = normalize(float3(-0.42, -0.58, 0.70));
    float3 L2 = normalize(float3(0.55, 0.42, 0.72));
    float3 H1 = normalize(L1 + V);
    float3 H2 = normalize(L2 + V);
    float ndh1 = max(dot(N, H1), 0.0);
    float ndh2 = max(dot(N, H2), 0.0);
    float spec_exp = 36.0 + vocal * 28.0;
    float spec1 = pow(max(ndh1, 1e-6), spec_exp) * (0.72 + 0.28 * vocal);
    float spec2 = pow(max(ndh2, 1e-6), 14.0) * 0.34;
    float satin = pow(max(ndh1, 1e-6), 6.0) * 0.18;

    // Grazing thin-film iridescence rim.
    float fresnel = pow(clamp(1.0 - max(N.z, 0.0), 0.0, 1.0), 2.8);
    float3 irid = lerp(c4, thin_film(fresnel * 0.9 + h0 * 0.35 + time * 0.08), 0.42);

    float3 col_lin = base_metal
        + lerp(float3(0.95, 0.97, 1.0), c2, 0.35) * spec1
        + lerp(c5, float3(0.92, 0.95, 1.0), 0.40) * spec2
        + c1 * satin
        + irid * fresnel * ((light_mode > 0.5) ? 0.36 : 0.68);

    // Subtle tonal compression + theme readability overlay.
    float3 mapped = col_lin / (col_lin + float3(0.75, 0.75, 0.75));
    float3 rgb = linear_to_srgb(clamp(mapped * 1.32, float3(0.0, 0.0, 0.0), float3(1.0, 1.0, 1.0)));
    rgb = lerp(rgb, overlay_color.rgb, clamp(overlay, 0.0, 1.0));

    // Gentle framing vignette + TPDF IGN anti-banding.
    float2 vig_d = (uv - float2(0.5, 0.48)) * float2(1.12, 1.30);
    float vig = smoothstep(0.35, 1.12, length(vig_d));
    rgb = lerp(rgb, overlay_color.rgb, vig * ((light_mode > 0.5) ? 0.20 : 0.34));

    float tpdf = (ign(px) - ign(px + float2(19.0, 31.0))) * (1.25 / 255.0);
    rgb = clamp(rgb + float3(tpdf, tpdf, tpdf), float3(0.0, 0.0, 0.0), float3(1.0, 1.0, 1.0));

    out_tex[gid.xy] = float4(rgb, 1.0);
}
