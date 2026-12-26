// Matches forma_scene::Look and Frame register-for-register.
struct SceneLook {
    float4 eye, sun, grade, climate, flags, shadows;
    float4 fog, optics, ink, kind;
};
cbuffer Weather : register(b0) {
    float seconds;
    float cover_mix;
    float aspect;
    float fog_recovery;
    float4 spotlight;
    uint ambient_drops;
    uint total_drops;
    float has_wipe;
    float side_window;
    SceneLook previousLight, incomingLight;
    float4 change;
};

// The transition moves the light behind the pane. A single physical water
// film and a single handwriting mask survive the entire exposure.
float scene_weight(float2 uv) {
    float k = change.x;
    if (k <= 0. || k >= 1. || change.y < .5) return k;
    float across = (uv.x + .16 * (1. - uv.y)) / 1.16;
    float radial = length((uv - .5)*float2(aspect,1.)) / (.5*length(float2(aspect,1.)));
    float progress = change.y < 1.5 ? across : radial;
    return 1. - smoothstep(k*1.24-.24,k*1.24,progress);
}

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
Texture2D<float> wipe_mask : register(t3);
Texture2D<float4> rain_film : register(t4);
SamplerState linear_sampler : register(s0);

float hash(float2 px) {
    return frac(sin(dot(px, float2(12.9898, 78.233))) * 43758.5453);
}

float h1(float n) {
    float p = frac(n * 0.1031);
    p *= p + 33.33;
    p *= p + p;
    return frac(p);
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

// One dreamy out-of-focus parallax city skyline layer behind the rainy night bus window.
float4 building_layer(float2 q, float blur, float t, float near_layer) {
    float x = q.x + t * lerp(0.012, 0.022, near_layer) + near_layer * 7.7;
    float cw = lerp(0.115, 0.185, near_layer);
    float aa = max(blur * 0.13, 0.0045);
    float c0 = floor(x / cw);
    float4 res = float4(0.0, 0.0, 0.0, 0.0);
    [loop]
    for (int k = -1; k <= 1; k++) {
        float n = c0 + (float)k + near_layer * 100.0;
        float w = cw * (0.58 + 0.34 * h1(n));
        float left = (c0 + (float)k) * cw + (cw - w) * h1(n + 1.3);
        float lx = x - left;
        float hgt = lerp(0.16, 0.24, near_layer) + lerp(0.28, 0.42, near_layer) * pow(h1(n + 2.7), 1.30);
        float base_y = 0.72 + near_layer * 0.015;
        float top_y = base_y - hgt;
        float body = smoothstep(-aa, aa, lx) * smoothstep(-aa, aa, w - lx) * smoothstep(-aa, aa, q.y - top_y);
        float tw = w * (0.46 + 0.24 * h1(n + 4.1));
        float tl = (w - tw) * 0.5;
        float th = hgt * (0.12 + 0.14 * h1(n + 5.2));
        float tier = (h1(n + 3.1) < 0.55)
            ? (smoothstep(-aa, aa, lx - tl) * smoothstep(-aa, aa, tl + tw - lx) * smoothstep(-aa, aa, q.y - (top_y - th)))
            : 0.0;
        float cov = max(body, tier);
        if (cov > 0.001) {
            float shade = 0.014 + 0.018 * h1(n + 8.4);
            float3 fac = float3(shade * 0.85, shade * 1.12, shade * 1.24);
            // Soft atmospheric rim glow near building base and blurred vertical light wash (no blocky grid dots)
            float low = pow(saturate((q.y - top_y) / max(base_y - top_y, 0.01)), 2.2);
            fac += float3(0.035, 0.075, 0.088) * low;
            float edge_rim = smoothstep(0.014 + aa, 0.0, lx) * body;
            fac += float3(0.04, 0.11, 0.13) * edge_rim * (0.5 + 0.5 * h1(n + 6.2));
            // Subtle out-of-focus soft circular window bokeh glow (never harsh pixel squares)
            float2 bcell = float2((lx / max(w, 0.02)) * 3.0, (q.y - top_y) * 14.0);
            float2 bid = floor(bcell);
            float2 bf = frac(bcell) - 0.5;
            float b_on = step(0.76, hash(bid + float2(n * 3.1, 2.3)));
            float b_disc = exp(-dot(bf, bf) * (7.5 - 4.0 * saturate(blur))) * b_on;
            float3 wcol = (hash(bid + float2(n * 1.7, 5.0)) > 0.5)
                ? float3(0.32, 0.82, 0.88)
                : float3(0.95, 0.70, 0.36);
            float3 bc = fac + wcol * b_disc * lerp(0.10, 0.18, near_layer) * body;
            bc = lerp(bc, float3(0.032, 0.068, 0.080), lerp(0.38, 0.10, near_layer));
            res.rgb = lerp(res.rgb, bc, cov);
            res.a = max(res.a, cov);
        }
    }
    return res;
}

// Traffic behind the glass. The same lights must move through the refracted
// image in each bead and through the blurred background.
float3 traffic(float2 uv, float blur) {
    float2 q = float2(uv.x * aspect, uv.y);
    // Storefronts at different depths, seen past dark bridge piers.
    float shop = q.x + seconds * 0.063;
    float block = floor(shop * 3.8);
    float tint = h1(block+21.3);
    float awning = 0.54 - 0.11 * tint;
    float2 shop_uv = float2(frac(shop * 3.8) - 0.5, q.y - awning);
    float sign = exp(-pow(abs(shop_uv.x * 2.35),4.0) - shop_uv.y*shop_uv.y*1060.0);
    float windows = exp(-pow(abs(shop_uv.x * 2.6),4.0) - pow(abs((shop_uv.y-0.089)*14.0),4.0));
    float3 col = lerp(float3(0.50,0.77,0.93),float3(1.12,0.54,0.17),tint*tint)
        * (sign*0.39 + windows*0.23) * (0.28+0.72*h1(block+12.9));
    float pier = abs(frac((shop+0.09)*1.26)-0.5);
    col *= smoothstep(0.015,0.13,pier);
    float ref_noise = noise(float2(q.x*31.0+seconds*0.83,q.y*124.0));
    float perspective = smoothstep(0.64,0.78,q.y) * (1.0-smoothstep(0.75,1.06,q.y));
    [loop]
    for (int i = 0; i < 24; ++i) {
        float seed = (float)i;
        bool car = i >= 12;
        float key = car ? floor(seed * 0.5) + 37.0 : seed;
        float lane = h1(key + 13.33);
        float speed = car ? lerp(0.031, 0.085, lane) : lerp(0.009, 0.027, lane);
        float x = frac(h1(key+37.1) - seconds * speed) * 1.28 - 0.14;
        if (car) x += (i % 2) * (0.018 + lane * 0.068) / aspect;
        float y = car ? 0.561 + 0.124 * lane : 0.215 + 0.34 * h1(seed + 1.31);
        float2 d = (uv - float2(x,y)) * float2(aspect,1);
        float radius = (car ? 0.005 + 0.014 * lane : 0.006 + 0.032 * lane*lane);
        float r = radius * (0.52 + blur * 0.97);
        float z = dot(d,d) / (r*r);
        float3 lamp = car ? (fmod(key,2.0)<1.0 ? float3(1.42,0.125,0.043) : float3(0.78,0.94,1.08))
            : ((i % 3 == 0) ? float3(1.24,0.62,0.18) : float3(0.18,0.69,0.91));
        lamp *= 0.52 + 0.53 * h1(seed+14.2);
        float disc = 1.0 - smoothstep(0.23, 1.55, z);
        float glow = 0.40 * exp(-z * 0.36) + 0.08 * exp(-z * 0.042);
        col += lamp * (disc * 0.79 + glow) / (0.76 + blur * 0.76);
        // Stretched, broken reflections below the headlights.
        if (uv.y > 0.64) {
            float shift = (ref_noise-0.5)*0.049 + d.y*(0.5-x)*0.11;
            float tx = (d.x-shift) / (r + 0.011 + 0.09 * d.y);
            col += lamp * exp(-tx*tx*1.7) * (0.06 + ref_noise * 0.36)
                * perspective * (car ? 1.0 : 0.44);
        }
    }
    return col;
}

float3 street(float2 uv, float blur) {
    float2 q = float2(uv.x * aspect, uv.y);
    // Deep moody rainy teal-slate night sky behind the bus window
    float3 sky_top = float3(0.020, 0.056, 0.074);
    float3 sky_hor = float3(0.058, 0.132, 0.148);
    float3 col = lerp(sky_top, sky_hor, smoothstep(0.0, 0.70, uv.y));

    // Soft atmospheric cyan-teal sky glow near upper-center (matching Folia Nebbia mood)
    float2 orb_pos = float2(0.42 + 0.04 * sin(seconds * 0.12), 0.34 + 0.03 * cos(seconds * 0.09));
    float2 orb_d = (uv - orb_pos) * float2(aspect, 1.0);
    float orb_r = 0.24 + blur * 0.18;
    col += float3(0.10, 0.44, 0.52) * exp(-dot(orb_d, orb_d) / max(orb_r * orb_r, 0.01)) * (0.85 - blur * 0.15);

    // Two parallax layers of dark city buildings
    float4 far_b = building_layer(q, blur, seconds, 0.0);
    col = lerp(col, far_b.rgb, far_b.a * lerp(0.86, 0.38, blur));
    float4 near_b = building_layer(q, blur, seconds, 1.0);
    col = lerp(col, near_b.rgb, near_b.a * lerp(0.92, 0.46, blur));

    // Luminous cyan, turquoise, and warm sodium street bokeh lights
    [loop]
    for (int i = 0; i < (side_window > 0.5 ? 0 : 16); i++) {
        float fi = (float)i;
        float speed = 0.008 + 0.0016 * (float)(i % 4);
        float x = frac(fi * 0.381966 + seconds * speed) * 1.24 - 0.12;
        float y = 0.24 + 0.44 * hash(float2(fi, 33.0));
        float2 d = (uv - float2(x, y)) * float2(aspect, 1.0);
        float base_r = ((i % 4) == 0)
            ? (0.048 + hash(float2(fi, 22.0)) * 0.042)
            : (0.012 + hash(float2(fi, 22.0)) * 0.022);
        float r = base_r * (1.0 + blur * 0.95);
        float dist = dot(d, d) / max(r * r, 1e-6);
        float3 lamp = ((i % 3) != 2)
            ? float3(0.18, 0.86, 0.92)
            : (((i % 6) == 2) ? float3(0.98, 0.66, 0.26) : float3(0.32, 0.95, 0.78));
        float disc = smoothstep(1.32, 0.16, sqrt(dist)) * 0.44 + 0.46 * exp(-dist * 1.35);
        float halo = 0.12 * exp(-dist * 0.20);
        col += lamp * (disc + halo) / (1.0 + blur * 0.95);
    }

    // Wet dark night road below horizon with soft vertical light reflection
    float road = smoothstep(0.70 - blur * 0.04, 0.76 + blur * 0.04, uv.y);
    col = lerp(col, float3(0.022, 0.036, 0.046) + col * 0.28, road * 0.82);
    if (side_window > 0.5) {
        col = col * float3(0.88,0.84,0.97) + traffic(uv,blur);
    }

    // Subtle backlit cyan-amber halo around the live writing tip
    if (spotlight.w > 0.01) {
        float2 sd = (uv - spotlight.xy) * float2(aspect, 1.0);
        float sr = max(spotlight.z, 0.10) * (1.0 + blur * 0.55);
        float beam = exp(-dot(sd, sd) / (sr * sr)) * spotlight.w;
        col += float3(0.18, 0.31, 0.32) * beam * (0.50 + 0.21 * blur);
    }

    return col;
}

float3 environment(float2 uv, float blur) {
    if (cover_mix < 0.5) {
        return street(uv, blur);
    }
    float2 drift = 0.014 * float2(sin(seconds * 0.18), cos(seconds * 0.22));
    uint sharp_w, sharp_h;
    fog_sharp.GetDimensions(sharp_w, sharp_h);
    float2 dims = max(float2((float)sharp_w, (float)sharp_h), float2(1.0, 1.0));
    float2 scale = float2(
        min(1.0, aspect * dims.y / dims.x),
        min(1.0, dims.x / (aspect * dims.y))
    );
    float2 p = (uv - float2(0.5, 0.5)) * scale * 0.94 + float2(0.5, 0.5) + drift;
    float3 sharp = fog_sharp.SampleLevel(linear_sampler, p, 0.0).rgb;
    float3 glow = fog_glow.SampleLevel(linear_sampler, p, 0.0).rgb;
    return lerp(sharp, glow, smoothstep(0.0, 1.0, blur) * 0.84) * (0.78 + 0.04 * sin(seconds * 0.50));
}

// Off-axis rain behind the focal plane. Shear before tiling so streaks cross
// tile boundaries without bending; each depth band has its own speed and angle.
float showers(float2 pane, float slant, float speed, float cells, float seed) {
    float2 p = float2(pane.x + slant * pane.y, pane.y - seconds*speed);
    p = p * float2(cells, cells*0.56) + seed;
    float2 key = floor(p);
    float2 f = frac(p) - 0.5;
    f.x += (hash(key+seed) - 0.5) * 0.85;
    float power = hash(key+9.45);
    float edge = 1.0 - smoothstep(0.0,0.035,abs(f.x));
    return edge * (1.0-smoothstep(0.02,0.12+0.26*power,abs(f.y))) * power * power;
}

struct SurfaceWater {
    float4 film;
    float3 normal;
    float2 wake;
    float2 bent;
};

SurfaceWater sample_water(float2 uv) {
    SurfaceWater water = (SurfaceWater)0;
    float4 film = rain_film.SampleLevel(linear_sampler, uv, 0);
    water.film = film;
    [branch]
    if (film.g + film.b > 0.002) {
        // The gradient of the accumulated film bends at a contact line, not
        // around an assumed circular centre. A thin wake refracts much less.
        uint fw, fh;
        rain_film.GetDimensions(fw,fh);
        float2 step_uv = 1.0 / max(float2(fw,fh),1.0);
        float4 l = rain_film.SampleLevel(linear_sampler, uv - float2(step_uv.x,0), 0);
        float4 r = rain_film.SampleLevel(linear_sampler, uv + float2(step_uv.x,0), 0);
        float4 t = rain_film.SampleLevel(linear_sampler, uv - float2(0,step_uv.y), 0);
        float4 b = rain_film.SampleLevel(linear_sampler, uv + float2(0,step_uv.y), 0);
        float2 wake = float2(l.b-r.b,t.b-b.b);
        float2 grad = float2(l.r-r.r,t.r-b.r)*5.80 + wake*0.48;
        float3 n = normalize(float3(grad,1.0));
        float2 ray = float2(n.x/aspect,n.y);
        water.normal = n;
        water.wake = wake;
        water.bent = saturate(uv - ray * lerp(0.09,0.50,film.g));
    }
    return water;
}

float3 side_glass(float2 uv, float3 glass, float3 back, float clear, SurfaceWater water_sample, float3 scene,
                  float4 lightPos, float4 optics, float wetness) {
    float4 film = water_sample.film;
    float2 pane = uv * float2(aspect,1.0);
    float far_rain = showers(pane,0.78,1.21,23.0,1.58)
                   + showers(pane,0.97,1.76,14.0,6.72);
    float3 light = float3(0.11,0.15,0.185) + back * 0.60;
    glass += light * wetness * (far_rain * 0.25 + film.a * 1.26);
    [branch]
    if (film.g + film.b > 0.002) {
        float3 n = water_sample.normal;
        float2 wake = water_sample.wake;
        float coverage = saturate(film.g + 0.77*film.b);
        float edge = 1.0-smoothstep(0.44,0.97,n.z);
        float3 transmitted = lerp(glass,scene,0.60) * (0.99-0.43*edge);
        float3 skylight = float3(0.49,0.68,0.83) + 0.43 * back;
        float3 key = normalize(float3(lightPos.xy,max(.05,lightPos.z/60.)));
        float glint = pow(saturate(dot(n,key)),31.0/optics.x);
        float rim = smoothstep(0.31,0.86,n.y) * (1.0-smoothstep(0.78,0.97,n.y));
        float3 water = transmitted + optics.y * (glint * (0.58 + 0.40 * back)
            + skylight * (0.64 * rim + 0.085 * edge + 0.18 * wake.x));
        glass = lerp(glass, water, wetness * coverage * (1.0 - clear * 0.80));
    }
    return glass;
}

// One bit per drop. Traversing the bits in ascending index order avoids
// scheduling-dependent truncation and resolves equal-depth ties consistently.
groupshared uint tile_bits[9];

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID, uint3 gid : SV_GroupID, uint gi : SV_GroupIndex) {
    uint w, h;
    stage.GetDimensions(w, h);
    float2 dim = max(float2((float)w, (float)h), float2(1.0, 1.0));

    // Cooperative 8x8 tile culling reduces per-pixel drop iterations from 268 to ~0-4.
    if (gi < 9u) tile_bits[gi] = 0u;
    GroupMemoryBarrierWithGroupSync();

    uint count = min(total_drops, 268u);
    float2 tile_min = float2((float)(gid.x * 8u), (float)(gid.y * 8u)) / dim;
    float2 tile_max = float2((float)min((gid.x + 1u) * 8u, w), (float)min((gid.y + 1u) * 8u, h)) / dim;
    float inv_aspect = 1.0 / max(aspect, 0.1);
    for (uint di = gi; di < count; di += 64u) {
        Drop d = drops[di];
        float dx = d.shape.z * 1.28 * inv_aspect;
        float dy = d.shape.z * d.shape.w * 1.38;
        bool hit_body = (d.shape.x + dx >= tile_min.x) && (d.shape.x - dx <= tile_max.x)
                     && (d.shape.y + dy >= tile_min.y) && (d.shape.y - dy <= tile_max.y);
        bool hit_trail = false;
        if (!hit_body && (di >= ambient_drops || (di >= 82u && di % 3u == 0u)) && d.trail.y > 0.0) {
            float tpad = 0.0035 + d.shape.z * 0.50 * inv_aspect;
            float wet_start = max(d.trail.x, d.shape.y - (0.042 + h1((float)di) * 0.082));
            hit_trail = (tile_max.y > wet_start) && (tile_min.y < d.shape.y)
                     && (max(d.trail.w, d.shape.x) + tpad >= tile_min.x)
                     && (min(d.trail.w, d.shape.x) - tpad <= tile_max.x);
        }
        if (hit_body || hit_trail) {
            InterlockedOr(tile_bits[di >> 5u], 1u << (di & 31u));
        }
    }
    GroupMemoryBarrierWithGroupSync();

    if (id.x >= w || id.y >= h) {
        return;
    }
    float2 px = float2((float)id.x + 0.5, (float)id.y + 0.5);
    float2 uv = px / dim;
    float2 aspect_vec = float2(aspect, 1.0);
    float k = scene_weight(uv);
    float4 lensPose=lerp(previousLight.eye,incomingLight.eye,k);
    float4 keyLight=lerp(previousLight.sun,incomingLight.sun,k);
    float4 climate=lerp(previousLight.climate,incomingLight.climate,k);
    float4 optical=lerp(previousLight.optics,incomingLight.optics,k);
    float4 steam=lerp(previousLight.fog,incomingLight.fog,k);
    float4 tint=lerp(previousLight.grade,incomingLight.grade,k);

    // Condensation stays on the pane while the city and its light move behind it.
    float2 pane = uv * aspect_vec;
    float banks = noise(pane * float2(3.0, 5.3) + float2(9.1, 1.9));
    float edge_fog = smoothstep(0.37, 0.70, length((uv - 0.5) * float2(1.04, 1.09)));
    float moisture = fbm_mist(pane);
    float grain = ign(px) - ign(px + float2(13.0, 29.0));
    float mist = saturate(0.59 + banks * 0.22 + moisture * 0.15 + edge_fog * 0.24);
    mist = saturate(mist + (climate.x-.5)*.6);
    float tooth = noise(pane * 185.0 + 7.4) - 0.5;

    // Sample finger-wiped fog handwriting mask with smooth organic condensation edge
    float stroke_clear = 0.0;
    float stroke_bevel = 0.0;
    if (has_wipe > 0.5) {
        // 5-tap subtle pre-filter keeps diagonal handwriting curves silky even on HiDPI screens
        float2 t1 = 0.65 / dim;
        float m = (
            2.4 * wipe_mask.SampleLevel(linear_sampler, uv, 0.0).r
            + wipe_mask.SampleLevel(linear_sampler, uv + float2(t1.x, 0.0), 0.0).r
            + wipe_mask.SampleLevel(linear_sampler, uv - float2(t1.x, 0.0), 0.0).r
            + wipe_mask.SampleLevel(linear_sampler, uv + float2(0.0, t1.y), 0.0).r
            + wipe_mask.SampleLevel(linear_sampler, uv - float2(0.0, t1.y), 0.0).r
        ) / 6.4;
        if (m > 0.01) {
            float fine = noise(px * 0.34) * 0.6 + noise(px * 0.76) * 0.4;
            float blotch = noise(px * 0.042 + float2(3.1, 7.4));
            float th = 0.36 + (fine - 0.5) * 0.10 + (blotch - 0.5) * 0.08;
            stroke_clear = smoothstep(th - 0.055, th + 0.20, m);
            // Finite-difference wet meniscus highlight along top-left/bottom-right stroke ridge
            float2 texel = 1.4 / dim;
            float mx = wipe_mask.SampleLevel(linear_sampler, uv + float2(texel.x, 0.0), 0.0).r
                     - wipe_mask.SampleLevel(linear_sampler, uv - float2(texel.x, 0.0), 0.0).r;
            float my = wipe_mask.SampleLevel(linear_sampler, uv + float2(0.0, texel.y), 0.0).r
                     - wipe_mask.SampleLevel(linear_sampler, uv - float2(0.0, texel.y), 0.0).r;
            stroke_bevel = clamp((-mx * 0.55 - my * 0.85) * 1.35, -0.5, 0.85);
        }
    }

    // Evaluate ambient raindrops, stroke-edge water beads, and vertical gravity drips
    float trail_clear = 0.0;
    float closest = 1.0;
    float shadow_mask = 0.0;
    float2 lens = float2(0.0, 0.0);
    float2 lens_centre = float2(0.0, 0.0);
    float lens_radius = 0.0;
    float lens_seed = 0.0;
    bool lens_is_rain = false;

    [loop] for (uint lane=0;lane<(count+31u)/32u;lane++) {
      uint hits=tile_bits[lane];
      [loop] while (hits != 0u) {
        uint i = 32u*lane + (uint)firstbitlow(hits);
        hits &= hits-1u;
        Drop drop = drops[i];
        float2 delta = (uv - drop.shape.xy) * aspect_vec;
        float max_x = drop.shape.z * 1.25;
        float max_y = drop.shape.z * drop.shape.w * 1.35;
        if (abs(delta.x) < max_x && abs(delta.y) < max_y) {
            float2 local = delta / (drop.shape.z * float2(1.0, drop.shape.w));
            // Surface tension pins the head while gravity narrows the shoulder above it.
            local.x *= 1.0 + 0.18 * max(-local.y, 0.0);
            local.x += 0.08 * sin(local.y * 2.9 + (float)i * 0.92) * local.y;
            float r2 = dot(local, local);
            if (r2 < closest) {
                closest = r2;
                lens = local;
                lens_centre = drop.shape.xy;
                lens_radius = drop.shape.z;
                lens_seed = (float)i;
                lens_is_rain = i < ambient_drops;
            }
            float2 sh = (delta - float2(0.0, drop.shape.z * 0.22)) / (drop.shape.z * float2(1.08, drop.shape.w * 1.12));
            float sr2 = dot(sh, sh);
            if (sr2 < 1.0 && r2 >= 0.85) {
                shadow_mask = max(shadow_mask, (1.0 - sr2) * 0.15);
            }
        }
        float wet_start = max(drop.trail.x, drop.shape.y - (0.042 + h1((float)i) * 0.082));
        if ((i >= ambient_drops || (i >= 82u && i % 3u == 0u))
            && drop.trail.y > 0.0 && uv.y > wet_start && uv.y < drop.shape.y) {
            float along = saturate((uv.y - drop.trail.x) / max(drop.shape.y - drop.trail.x, 0.0001));
            float branch = sin(uv.y * 36.0 + (float)i * 0.91) * sin(along * 3.14159);
            float path_x = lerp(drop.trail.w, drop.shape.x, along) + branch * 0.0032;
            float distance = abs(uv.x - path_x) * aspect;
            float age = (drop.shape.y - uv.y) * 9.0 + drop.trail.z;
            float dry = smoothstep(0.0, 0.032, uv.y - wet_start);
            float strength = (1.0 - smoothstep(0.0, fog_recovery, age)) * dry;
            float wet_width = drop.shape.z * lerp(0.17, 0.49, along * along);
            trail_clear = max(trail_clear, strength * 0.22 * (1.0 - smoothstep(0.0, wet_width, distance)));
        }
      }
    }

    float clear = stroke_clear;
    float3 haze = lerp(float3(0.48, 0.53, 0.54), float3(0.50, 0.54, 0.58), cover_mix);

    // Steamed-up frosted window surface (untouched fog)
    SurfaceWater rain = (SurfaceWater)0;
    if (side_window > 0.5) rain = sample_water(uv);
    float nz = sqrt(max(0.0, 1.0 - closest));
    float2 lens_slope = lens / max(0.32, nz);
    float2 refracted_uv = saturate(lens_centre - lens_slope * lens_radius * float2(2.6, 3.1) / aspect_vec);

    // Keep one copy of the procedural city in the compiled shader. Evaluate
    // only the rays that actually reach it through fog, ink or a water lens.
    float3 soft_scene = 0, sharp_scene = 0, through_rain = 0, refracted = 0;
    [loop]
    for (int ray = 0; ray < 4; ++ray) {
        if (ray == 1 && clear <= 0.001) continue;
        if (ray == 2 && rain.film.g + rain.film.b <= 0.002) continue;
        if (ray == 3 && closest >= 1.0) continue;
        float2 point_uv = ray == 2 ? rain.bent : (ray == 3 ? refracted_uv : uv);
        float blur = ray == 0 ? saturate(0.28 + 0.77 * mist)
                   : ray == 1 ? 0.018 : ray == 2 ? 0.12 : 0.05;
        // Keep glyphs and droplets on the window. Only the outdoor rays
        // receive the lens/camera transform, including refracted rays.
        point_uv = lerp(uv,point_uv,optical.z);
        float zoom = max(.45,lensPose.w * (1.+.08*clamp(lensPose.z+4.,-3.,4.)));
        float2 shift = .029*float2(lensPose.x,1.5-lensPose.y);
        point_uv = (point_uv-.5) / zoom + .5 + shift;
        float3 sample_color = environment(point_uv, saturate(blur * optical.x));
        if (ray == 0) soft_scene = sample_color;
        else if (ray == 1) sharp_scene = sample_color;
        else if (ray == 2) through_rain = sample_color;
        else refracted = sample_color;
    }
    float soft_luma = dot(soft_scene, float3(0.2126, 0.7152, 0.0722));
    soft_scene = lerp(soft_scene, soft_luma.xxx, mist * lerp(0.43, 0.19, cover_mix));
    float veil = mist * lerp(0.63, 0.49, cover_mix);
    float3 scattered = haze * (0.57 + 0.65 * sqrt(saturate(soft_luma)));
    float3 fog_col = lerp(soft_scene, scattered, veil);
    fog_col += (tooth * 0.034 + grain * 0.014) * mist;
    if (side_window > 0.5) {
        float3 scatter = float3(0.33,0.42,0.50) * (0.42+0.62*sqrt(saturate(soft_luma)));
        fog_col = lerp(soft_scene,scatter,0.26*mist+0.06*edge_fog);
        // Interior condensation is densest across the writing area. Keep
        // the corners dark and let bright street lights through the steam.
        float fog_bank = 1.0 - smoothstep(0.32,0.71,length((uv-0.5)*float2(0.99,1.14)));
        float smoke = has_wipe * fog_bank * (0.14 + 0.16*banks + 0.095*moisture);
        fog_col += max(0.0, float3(0.51,0.60,0.64)-fog_col) * smoke;
        fog_col += (tooth*0.017 + grain*0.009)*mist;
    }

    float3 color = fog_col;
    if (clear > 0.001) {
        // The wipe uncovers the same city, including the lights hidden by the fog.
        float3 wiped = lerp(sharp_scene, fog_col, 0.105 + moisture * 0.10);
        if (side_window > 0.5) {
            // Preserve dark, readable finger writing even under passing headlights.
            wiped = min(wiped*0.54, fog_col*0.44) + float3(0.004,0.009,0.012);
        }
        float rim = stroke_clear * (1.0 - stroke_clear) * 4.0;
        color = lerp(fog_col, wiped, clear);
        color += rim * haze * (0.095 + 0.25 * max(stroke_bevel, 0.0)) * mist;
        color += side_window * rim * max(stroke_bevel,0.0) * float3(0.10,0.14,0.16);
        color -= rim * max(-stroke_bevel, 0.0) * 0.06;
    }

    color = color * (1.0 - shadow_mask) + trail_clear * haze * 0.11;
    if (side_window > 0.5) {
        color = side_glass(uv,color,soft_scene,stroke_clear,rain,through_rain,keyLight,optical,climate.z);
    }

    // Refracting convex raindrop & stroke-bead lenses with chromatic dispersion and catchlight
    if (closest < 1.0) {
        float3 normal = float3(lens, nz);
        // Subtle optical dispersion tint from lens surface normal without 3x environment re-eval.
        refracted *= float3(1.0 + normal.x * 0.05, 1.0, 1.0 - normal.x * 0.05);
        float lamp_side = lerp(-0.48, 0.28, h1(lens_seed + 13.0));
        float ndl = saturate(dot(normal, normalize(float3(lamp_side, -0.53, 0.77))));
        float highlight = pow(ndl, 48.0);
        float meniscus = smoothstep(0.13, 0.58, 1.0 - nz) * (1.0 - smoothstep(0.67, 0.92, 1.0 - nz));
        float caustic = meniscus * smoothstep(0.18, 0.91, lens.y) * 0.30;
        float3 bead = lerp(color * 0.91, refracted, 0.54 + nz * 0.22)
            + caustic * lerp(float3(0.36, 0.52, 0.56), refracted, 0.38)
            + highlight * lerp(float3(0.34, 0.39, 0.40), refracted, 0.47);
        float aa_edge = clamp(1.75 / max(lens_radius * dim.y, 1.0), 0.07, 0.90);
        float mask = 1.0 - smoothstep(max(0.0, 1.0 - aa_edge), 1.0, closest);
        color = lerp(color, bead, mask * (lens_is_rain ? 1.0 - stroke_clear * 0.70 : 1.0));
    }

    float4 letters=lerp(previousLight.ink,incomingLight.ink,k);
    float2 effects=lerp(float2(previousLight.kind.z==1., previousLight.kind.z==2.),
                        float2(incomingLight.kind.z==1., incomingLight.kind.z==2.),k);
    float glyph=saturate(stroke_clear*letters.a);
    color=lerp(color,steam.rgb,steam.a * (1.-.88*glyph));
    color=lerp(color,letters.rgb,effects.x*glyph);
    color+=letters.rgb * effects.y * glyph * (1.3-.48*glyph);
    [branch] if(optical.w>.001) {
        float2 f=pane*31.+float2(.26*climate.y,-.18)*change.w+climate.ww;
        float seed=h1(dot(floor(f),float2(7.47,73.19)));
        float2 r=frac(f)-.5;
        color+=steam.rgb * (1.-glyph) * optical.w * smoothstep(.87,.99,seed)
            * exp2(-dot(r,r)*195.)*.24;
    }
    color*=tint.rgb*tint.w;
    float tpdf = (ign(px + float2(5.0, 11.0)) - ign(px + float2(31.0, 17.0))) * (1.15 / 255.0);
    color = clamp(color + float3(tpdf, tpdf, tpdf), float3(0.0, 0.0, 0.0), float3(1.0, 1.0, 1.0));
    stage[id.xy] = float4(color, 1.0);
}
