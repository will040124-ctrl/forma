// Perspective light corridor behind the Depth3D lyric planes.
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

float ign(float2 px) {
    return frac(52.9829189 * frac(dot(px, float2(0.06711056, 0.00583715))));
}

// An arched opening stands above two straight jambs on each plane.
float arch(float2 p) {
    return length(float2(p.x, min(p.y, 0.0)));
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint width, height;
    out_tex.GetDimensions(width, height);
    if (id.x >= width || id.y >= height) return;

    float2 dim = float2(width, height);
    float2 px = float2(id.xy) + 0.5;
    float2 uv = px / dim;
    float2 vanishing = float2(0.54, 0.46)
        + float2(0.017 * sin(time * 0.16), 0.012 * sin(time * 0.13));
    float2 p = (uv - vanishing) * float2(dim.x / dim.y, 1.0);

    float3 cool = lerp(float3(0.18, 0.51, 0.76), palette[1].rgb, 0.26);
    float3 warm = lerp(float3(0.92, 0.50, 0.25), palette[4].rgb, 0.28);
    float3 void_color = float3(0.029, 0.040, 0.069);
    float3 stone = float3(0.078, 0.098, 0.13);
    float distance_to_axis = length(p * float2(0.92, 1.38));
    float volume = exp(-dot(p * float2(1.85, 2.4), p * float2(1.85, 2.4)));
    float3 color = lerp(void_color, stone, volume * 0.8);
    color += cool * volume * (0.12 + vocal * 0.025);

    // Floor and ceiling converge on the same point as the projected arches.
    float floor_y = max(0.018, p.y);
    float floor_mask = smoothstep(0.12, 0.53, p.y);
    float lane = abs(p.x / floor_y);
    float floor_rim = exp(-abs(lane - 1.27) * 9.0);
    float reflection = exp(-abs(lane - 1.19) * 1.65) * floor_mask;
    color += lerp(cool, warm, smoothstep(-0.28, 0.38, p.x))
        * (floor_rim * 0.072 + reflection * 0.088) * floor_mask;
    color *= lerp(1.0, 0.86, smoothstep(0.13, 0.57, -p.y));

    float passage = frac(time * 0.12);
    float3 direct_light = float3(0.0, 0.0, 0.0);
    float3 bounce_light = float3(0.0, 0.0, 0.0);
    float structure = 0.0;
    [unroll]
    for (int plane = 0; plane < 7; ++plane) {
        float z = (float)plane + 1.15 - passage;
        float inverse_z = 1.0 / z;
        float2 q = p * z / float2(0.92, 0.56);
        q.y += 0.13;
        float opening = arch(q);

        float depth_fade = smoothstep(0.25, 0.83, z) * (1.0 - smoothstep(5.4, 7.4, z));
        float termination = 1.0 - smoothstep(0.86, 1.27, q.y);
        float corridor_sides = smoothstep(0.13, 0.50, distance_to_axis);
        float depth_sharpness = lerp(0.003, 0.017, smoothstep(1.0, 7.0, z));
        float aa = max(depth_sharpness, 1.5 * z / dim.y);
        float beam_width = 0.075 + 0.032 * inverse_z;
        float beam = 1.0 - smoothstep(beam_width, beam_width + aa * 3.0, abs(opening - 1.10));
        float rim = 1.0 - smoothstep(aa, 2.7 * aa, abs(opening - 1.027));
        float glow = exp(-abs(opening - 1.025) / (0.12 + z * 0.018));
        float3 tone = lerp(cool, warm, smoothstep(-0.32, 0.62, q.x));
        float weight = termination * depth_fade * (0.22 + 0.78 * corridor_sides);

        structure = max(structure, beam * weight);
        bounce_light += tone * glow * weight * (0.032 + 0.061 * inverse_z);
        direct_light += tone * rim * weight * (0.14 + 0.32 * inverse_z);
    }

    float breathing = 1.0 + 0.09 * bass + 0.07 * onset;
    color = lerp(color, color * 0.52 + stone * 0.15, structure * 0.8);
    color += (direct_light + bounce_light) * breathing;
    color += warm * volume * smoothstep(0.0, 0.45, p.y) * 0.034;
    if (light_mode > 0.5) {
        float3 plaster = lerp(float3(0.89, 0.92, 0.94), float3(0.72, 0.78, 0.84), 1.0 - volume);
        color = plaster - structure * 0.25 + (direct_light + bounce_light) * 0.40;
    }

    float vignette = smoothstep(0.62, 1.24, distance_to_axis);
    color = lerp(color, overlay_color.rgb, saturate(overlay * 0.56 + vignette * 0.16));
    float grain = (ign(px) - ign(px + float2(17.0, 29.0))) * (1.22 / 255.0);
    out_tex[id.xy] = float4(saturate(color + grain), 1.0);
}
