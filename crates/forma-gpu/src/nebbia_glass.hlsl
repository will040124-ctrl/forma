cbuffer Weather : register(b0) {
    float seconds;
    float cover_mix;
    float aspect;
    float fog_recovery;
};

struct Drop {
    // x, y, radius in viewport height units, stretch
    float4 shape;
    // start y, seconds moving, reset phase, base x
    float4 trail;
};

RWTexture2D<unorm float4> stage : register(u0);
StructuredBuffer<Drop> drops : register(t0);
Texture2D<float4> fog_sharp : register(t1);
Texture2D<float4> fog_glow : register(t2);
SamplerState linear_sampler : register(s0);

float hash(float2 px) {
    return frac(sin(dot(px, float2(12.9898, 78.233))) * 43758.5453);
}

float ign(float2 pos) {
    return frac(52.9829189 * frac(dot(pos, float2(0.06711056, 0.00583715))));
}

float noise(float2 uv) {
    float2 q = floor(uv);
    float2 f = frac(uv);
    f *= f * (3.0 - 2.0 * f);
    return lerp(
        lerp(hash(q), hash(q + float2(1.0, 0.0)), f.x),
        lerp(hash(q + float2(0.0, 1.0)), hash(q + float2(1.0, 1.0)), f.x),
        f.y
    );
}

// 3-octave condensation mist texture for fine realistic glass frosting.
float fbm_mist(float2 uv) {
    float a = noise(uv * 16.0);
    float b = noise(uv * 42.0 + float2(13.7, 5.9));
    float c = noise(uv * 96.0 + float2(-7.3, 19.1));
    return a * 0.55 + b * 0.30 + c * 0.15;
}

float3 street(float2 uv, float blur) {
    float3 col = lerp(float3(0.022, 0.088, 0.136), float3(0.007, 0.026, 0.042), pow(clamp(uv.y, 0.0, 1.0), 0.92));
    col += float3(0.024, 0.068, 0.078) * exp(-10.5 * (uv.y - 0.55) * (uv.y - 0.55));
    col += float3(0.018, 0.022, 0.036) * exp(-18.0 * (uv.y - 0.82) * (uv.y - 0.82));
    for (int i = 0; i < 18; i++) {
        float fi = (float)i;
        float speed = 0.009 + 0.0012 * (float)(i % 4);
        float x = frac(fi * 0.381966 + seconds * speed) * 1.28 - 0.14;
        float y = 0.34 + 0.42 * hash(float2(fi, 33.0));
        float2 d = (uv - float2(x, y)) * float2(aspect, 1.0);
        float base_r = 0.016 + hash(float2(fi, 22.0)) * 0.032;
        float r = base_r * (1.0 + blur * 0.95);
        float dist = dot(d, d) / max(r * r, 1e-6);
        float3 lamp = ((i % 5) == 0)
            ? float3(0.14, 0.62, 0.74)
            : (((i % 7) == 0) ? float3(0.92, 0.32, 0.24) : float3(0.98, 0.52, 0.18));
        // Soft bokeh disc + outer atmospheric halo.
        float disc = smoothstep(1.35, 0.18, sqrt(dist)) * 0.42 + 0.42 * exp(-dist * 1.35);
        float halo = 0.11 * exp(-dist * 0.18);
        col += lamp * (disc + halo) / (1.0 + blur * 1.05);
    }
    return col;
}

float3 environment(float2 uv, float blur) {
    if (cover_mix < 0.5) {
        return street(uv, blur);
    }
    float2 drift = 0.016 * float2(sin(seconds * 0.18), cos(seconds * 0.22));
    uint sharp_w, sharp_h;
    fog_sharp.GetDimensions(sharp_w, sharp_h);
    float2 dims = max(float2((float)sharp_w, (float)sharp_h), float2(1.0, 1.0));
    float2 scale = float2(
        min(1.0, aspect * dims.y / dims.x),
        min(1.0, dims.x / (aspect * dims.y))
    );
    float2 p = (uv - float2(0.5, 0.5)) * scale * 0.94 + float2(0.5, 0.5) + drift;
    float2 d = 1.6 / dims;
    float3 sharp = (
        2.4 * fog_sharp.SampleLevel(linear_sampler, p, 0.0).rgb
        + fog_sharp.SampleLevel(linear_sampler, p + float2(d.x, 0.0), 0.0).rgb
        + fog_sharp.SampleLevel(linear_sampler, p - float2(d.x, 0.0), 0.0).rgb
        + fog_sharp.SampleLevel(linear_sampler, p + float2(0.0, d.y), 0.0).rgb
        + fog_sharp.SampleLevel(linear_sampler, p - float2(0.0, d.y), 0.0).rgb
        + 0.7 * fog_sharp.SampleLevel(linear_sampler, p + float2(d.x, d.y) * 0.75, 0.0).rgb
        + 0.7 * fog_sharp.SampleLevel(linear_sampler, p + float2(-d.x, d.y) * 0.75, 0.0).rgb
        + 0.7 * fog_sharp.SampleLevel(linear_sampler, p + float2(d.x, -d.y) * 0.75, 0.0).rgb
        + 0.7 * fog_sharp.SampleLevel(linear_sampler, p + float2(-d.x, -d.y) * 0.75, 0.0).rgb
    ) / 9.2;
    float3 glow = fog_glow.SampleLevel(linear_sampler, p, 0.0).rgb;
    return lerp(sharp, glow, smoothstep(0.0, 1.0, blur) * 0.82) * (0.80 + 0.05 * sin(seconds * 0.50));
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint w, h;
    stage.GetDimensions(w, h);
    if (id.x >= w || id.y >= h) {
        return;
    }
    float2 dim = float2((float)w, (float)h);
    float2 px = float2((float)id.x + 0.5, (float)id.y + 0.5);
    float2 uv = px / dim;
    float2 aspect_vec = float2(aspect, 1.0);
    float breath = 0.0;
    for (int bi = 0; bi < 6; bi++) {
        float fi = (float)bi;
        float2 centre = float2(0.13 + (float)(bi % 3) * 0.36, 0.24 + (float)(bi / 3) * 0.55);
        float2 delta = (uv - centre) * aspect_vec;
        float radius = 0.22 + 0.055 * sin(seconds * 0.58 + fi * 2.0);
        float weight = 0.5 + 0.5 * cos(seconds * 0.35 + fi);
        breath = max(breath, weight * exp(-dot(delta, delta) / (radius * radius)));
    }
    float micro = (ign(px) - ign(px + float2(13.0, 29.0)));
    float mist = clamp(0.50 + 0.20 * fbm_mist(uv * aspect_vec) - 0.28 * breath + micro * 0.026, 0.0, 1.0);
    float clear = 0.0;
    float closest = 1.0;
    float shadow_mask = 0.0;
    float2 lens = float2(0.0, 0.0);
    float lens_radius = 0.0;

    uint drop_count, drop_stride;
    drops.GetDimensions(drop_count, drop_stride);
    for (uint i = 0u; i < drop_count; i++) {
        Drop drop = drops[i];
        float2 delta = (uv - drop.shape.xy) * aspect_vec;
        float max_x = drop.shape.z * 1.25;
        float max_y = drop.shape.z * drop.shape.w * 1.35;
        if (abs(delta.x) < max_x && abs(delta.y) < max_y) {
            float2 local = delta / (drop.shape.z * float2(1.0, drop.shape.w));
            float r2 = dot(local, local);
            if (r2 < closest) {
                closest = r2;
                lens = local;
                lens_radius = drop.shape.z;
            }
            // Soft bottom meniscus contact shadow directly underneath each bead.
            float2 sh = (delta - float2(0.0, drop.shape.z * 0.22)) / (drop.shape.z * float2(1.08, drop.shape.w * 1.12));
            float sr2 = dot(sh, sh);
            if (sr2 < 1.0 && r2 >= 0.85) {
                shadow_mask = max(shadow_mask, (1.0 - sr2) * 0.22);
            }
        }
        if (i >= 82u && drop.trail.y > 0.0 && uv.y > drop.trail.x && uv.y < drop.shape.y) {
            float path_x = drop.trail.w + 0.009 * sin(uv.y * 17.0 + (float)(i - 82u));
            float distance = abs(uv.x - path_x) * aspect;
            float age = (drop.shape.y - uv.y) * 10.0 + drop.trail.z;
            float strength = 1.0 - smoothstep(0.0, fog_recovery, age);
            clear = max(clear, strength * (1.0 - smoothstep(0.0, drop.shape.z * 0.68, distance)));
        }
    }

    float density = mist * (1.0 - 0.88 * clear);
    float3 haze = (cover_mix < 0.5) ? float3(0.28, 0.39, 0.44) : float3(0.36, 0.42, 0.46);
    float3 color = environment(uv, density) * (1.0 - 0.22 * density) + haze * density * 0.24;
    color *= (1.0 - shadow_mask);
    color += micro * 0.014 * density;

    if (closest < 1.0) {
        float nz = sqrt(max(0.0, 1.0 - closest));
        float3 normal = float3(lens, nz);
        float2 centre = uv - lens * lens_radius / aspect_vec;
        float2 refract_vec = normal.xy * lens_radius * float2(2.65, 3.05) / aspect_vec;
        float2 inverted = float2(1.0, 1.0) - centre - refract_vec;
        float2 disp = refract_vec * 0.045;
        float3 refracted = float3(
            environment(clamp(inverted + disp, float2(0.0, 0.0), float2(1.0, 1.0)), 0.0).r,
            environment(clamp(inverted, float2(0.0, 0.0), float2(1.0, 1.0)), 0.0).g,
            environment(clamp(inverted - disp, float2(0.0, 0.0), float2(1.0, 1.0)), 0.0).b
        );
        float fresnel = pow(clamp(1.0 - nz, 0.0, 1.0), 3.0);
        float ndl = max(dot(normal, normalize(float3(-0.28, -0.58, 0.76))), 0.0);
        float highlight = (ndl > 1e-6) ? pow(ndl, 56.0) : 0.0;
        float rim_ndl = max(dot(normal, normalize(float3(0.22, 0.65, 0.55))), 0.0);
        float caustic = fresnel * (0.08 + 0.14 * rim_ndl);
        float3 bead = lerp(color * 0.62, refracted, 0.74)
            + float3(caustic * 0.92 + 0.44 * highlight, caustic * 0.98 + 0.44 * highlight, caustic * 1.06 + 0.46 * highlight);
        float aa_edge = max(0.08, 2.2 / max(lens_radius * dim.y, 2.0));
        float mask = 1.0 - smoothstep(max(0.0, 1.0 - aa_edge), 1.0, closest);
        color = lerp(color, bead, mask);
    }

    float tpdf = (ign(px + float2(5.0, 11.0)) - ign(px + float2(31.0, 17.0))) * (1.15 / 255.0);
    color = clamp(color + float3(tpdf, tpdf, tpdf), float3(0.0, 0.0, 0.0), float3(1.0, 1.0, 1.0));
    stage[id.xy] = float4(color, 1.0);
}
