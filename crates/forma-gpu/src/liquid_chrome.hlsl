// Forma liquid chrome. Distorted wave crests separate a few sharp reflection
// ribbons from the deeper, quiet water under the lyrics.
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

float ign(float2 px) {
    return frac(52.9829189 * frac(dot(px, float2(0.06711056, 0.00583715))));
}

float2 wave_position(float2 p, float t) {
    return p + float2(
        0.18 * sin(p.y * 4.4 + p.x * 1.5 - t) + 0.048 * sin(p.y * 22.0 + t * 1.7),
        0.16 * sin(p.x * 5.1 - p.y * 2.1 + t * 0.74) + 0.039 * cos(p.x * 28.0 - t)
    );
}

float field(float2 p, float t) {
    float2 q = wave_position(p, t);
    float ring = length((q + float2(0.18, 0.08)) * float2(0.94, 1.38));
    return ring * 9.0 + sin(q.x * 7.0 + q.y * 4.0 - t * 0.63) * 0.53
         + 0.18 * sin(q.x * 29.0 - q.y * 19.0 + t * 1.4) - t * 1.30;
}

float3 spectral_edge(float phase) {
    return 0.55 + 0.45 * cos(6.2831853 * (phase + float3(0.00, 0.27, 0.53)));
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint width, height;
    out_tex.GetDimensions(width, height);
    if (id.x >= width || id.y >= height) return;

    float2 dims = float2(width, height);
    float2 px = float2(id.xy) + 0.5;
    float2 uv = px / dims;
    float2 p = (uv - float2(0.52, 0.46)) * float2(dims.x / dims.y, 1.0);
    float t = time * 0.64;
    float phase = field(p, t);
    float dx = field(p + float2(0.008, 0.0), t) - phase;
    float dy = field(p + float2(0.0, 0.008), t) - phase;
    float3 normal = normalize(float3(-dx * 7.5, -dy * 7.5, 1.0));
    float slope = abs(sin(phase));
    float ridge = 1.0 - smoothstep(0.015, 0.24, slope);
    float shoulder = 1.0 - smoothstep(0.06, 0.61, slope);
    float broken = smoothstep(0.02, 0.8, 0.5 + 0.5 * sin(p.x * 13.0 + p.y * 15.0 + sin(phase) * 2.2 + t));
    float edge = smoothstep(0.20, 0.72, length(p * float2(0.92, 1.36)));

    float3 deep = (light_mode > 0.5) ? float3(0.67, 0.73, 0.81) : float3(0.026, 0.039, 0.089);
    float3 cool = lerp(float3(0.15, 0.33, 0.72), palette[1].rgb, 0.40);
    float3 warm = lerp(float3(0.80, 0.47, 0.36), palette[4].rgb, 0.46);
    float tint = saturate(0.5 + 0.5 * sin(phase * 0.58 + normal.x * 2.8 + normal.y + t * 0.24));
    float3 reflected = lerp(cool, warm, tint);
    float3 chroma = spectral_edge(0.12 + phase * 0.075 + normal.y * 0.34);
    float light_facing = saturate(dot(normal, normalize(float3(-0.48, -0.52, 0.80))));
    float flicker = pow(light_facing, 8.0);
    float intensity = (0.28 + 0.72 * edge) * (0.25 + 0.75 * broken);
    float3 color = deep + reflected * (0.056 + shoulder * 0.33 * intensity);
    color += reflected * ridge * intensity * (0.33 + bass * 0.14);
    color += chroma * ridge * intensity * (0.28 + mid * 0.10);
    color += float3(0.79, 0.89, 1.0) * flicker * shoulder * intensity * (0.35 + vocal * 0.17);

    color = lerp(color, overlay_color.rgb, saturate(overlay + (1.0 - edge) * 0.12));
    float dither = (ign(px) - ign(px + float2(19.0, 31.0))) * (1.2 / 255.0);
    out_tex[id.xy] = float4(saturate(color + dither), 1.0);
}
