struct Weather {
    seconds: f32,
    cover_mix: f32,
    aspect: f32,
    fog_recovery: f32,
}

struct Drop {
    // x, y, radius in viewport height units, stretch
    shape: vec4<f32>,
    // start y, seconds moving, reset phase, base x
    trail: vec4<f32>,
}

@group(0) @binding(0) var stage: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(1) var<uniform> weather: Weather;
@group(0) @binding(2) var<storage, read> drops: array<Drop>;
@group(0) @binding(3) var fog_sharp: texture_2d<f32>;
@group(0) @binding(4) var fog_glow: texture_2d<f32>;
@group(0) @binding(5) var linear_sampler: sampler;

fn hash(px: vec2<f32>) -> f32 {
    return fract(sin(dot(px, vec2(12.9898, 78.233))) * 43758.5453);
}

fn noise(uv: vec2<f32>) -> f32 {
    let q = floor(uv);
    var f = fract(uv);
    f *= f * (3.0 - 2.0 * f);
    return mix(mix(hash(q), hash(q + vec2(1.0, 0.0)), f.x),
        mix(hash(q + vec2(0.0, 1.0)), hash(q + vec2(1.0)), f.x), f.y);
}

fn street(uv: vec2<f32>, blur: f32) -> vec3<f32> {
    var col = mix(vec3(0.025, 0.098, 0.142), vec3(0.008, 0.031, 0.044), uv.y);
    col += vec3(0.026, 0.07, 0.076) * exp(-12.0 * (uv.y - 0.56) * (uv.y - 0.56));
    for (var i = 0; i < 13; i++) {
        let fi = f32(i);
        let x = fract(fi * 0.382 + weather.seconds * (0.011 + 0.001 * f32(i % 3))) * 1.25 - 0.125;
        let y = 0.40 + 0.34 * hash(vec2(fi, 33.0));
        let d = (uv - vec2(x, y)) * vec2(weather.aspect, 1.0);
        let r = (0.020 + hash(vec2(fi, 22.0)) * 0.031) * (1.0 + blur * 0.9);
        let dist = dot(d, d) / (r * r);
        let lamp = select(vec3(0.98, 0.47, 0.15), vec3(0.12, 0.56, 0.69), i % 4 == 0);
        col += lamp * (0.62 * exp(-dist * 1.45) + 0.10 * exp(-dist * 0.19)) / (1.0 + blur);
    }
    return col;
}

fn environment(uv: vec2<f32>, blur: f32) -> vec3<f32> {
    if weather.cover_mix < 0.5 {
        return street(uv, blur);
    }
    let drift = 0.018 * vec2(sin(weather.seconds * 0.19), cos(weather.seconds * 0.23));
    let dims = vec2<f32>(textureDimensions(fog_sharp));
    let scale = vec2(min(1.0, weather.aspect * dims.y / dims.x),
        min(1.0, dims.x / (weather.aspect * dims.y)));
    let p = (uv - 0.5) * scale * 0.95 + 0.5 + drift;
    let d = 1.4 / dims;
    let sharp = (2.0 * textureSampleLevel(fog_sharp, linear_sampler, p, 0.0).rgb
        + textureSampleLevel(fog_sharp, linear_sampler, p + vec2(d.x, 0.0), 0.0).rgb
        + textureSampleLevel(fog_sharp, linear_sampler, p - vec2(d.x, 0.0), 0.0).rgb
        + textureSampleLevel(fog_sharp, linear_sampler, p + vec2(0.0, d.y), 0.0).rgb
        + textureSampleLevel(fog_sharp, linear_sampler, p - vec2(0.0, d.y), 0.0).rgb) / 6.0;
    let glow = textureSampleLevel(fog_glow, linear_sampler, p, 0.0).rgb;
    return mix(sharp, glow, blur * 0.80) * (0.78 + 0.06 * sin(weather.seconds * 0.52));
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let dims = textureDimensions(stage);
    if any(id.xy >= dims) { return; }
    let uv = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(dims);
    let aspect = vec2(weather.aspect, 1.0);
    var breath = 0.0;
    for (var i = 0; i < 6; i++) {
        let fi = f32(i);
        let centre = vec2(0.13 + f32(i % 3) * 0.36, 0.24 + f32(i / 3) * 0.55);
        let delta = (uv - centre) * aspect;
        let radius = 0.21 + 0.052 * sin(weather.seconds * 0.61 + fi * 2.0);
        let weight = 0.5 + 0.5 * cos(weather.seconds * 0.38 + fi);
        breath = max(breath, weight * exp(-dot(delta, delta) / (radius * radius)));
    }
    let grain = hash(vec2<f32>(id.xy)) - 0.5;
    let mist = clamp(0.53 + 0.16 * noise(uv * 38.0) - 0.30 * breath + grain * 0.057, 0.0, 1.0);
    var clear = 0.0;
    var closest = 1.0;
    var lens = vec2(0.0);
    var lens_radius = 0.0;
    for (var i = 0u; i < arrayLength(&drops); i++) {
        let drop = drops[i];
        let delta = (uv - drop.shape.xy) * aspect;
        if abs(delta.x) < drop.shape.z * 1.05 && abs(delta.y) < drop.shape.z * drop.shape.w * 1.05 {
            let local = delta / (drop.shape.z * vec2(1.0, drop.shape.w));
            let r2 = dot(local, local);
            if r2 < closest {
                closest = r2;
                lens = local;
                lens_radius = drop.shape.z;
            }
        }
        if i >= 64u && drop.trail.y > 0.0 && uv.y > drop.trail.x && uv.y < drop.shape.y {
            let path_x = drop.trail.w + 0.009 * sin(uv.y * 17.0 + f32(i - 64u));
            let distance = abs(uv.x - path_x) * weather.aspect;
            let age = (drop.shape.y - uv.y) * 10.0 + drop.trail.z;
            let strength = 1.0 - smoothstep(0.0, weather.fog_recovery, age);
            clear = max(clear, strength * (1.0 - smoothstep(0.0, drop.shape.z * 0.64, distance)));
        }
    }
    let density = mist * (1.0 - 0.86 * clear);
    let haze = vec3(0.32, 0.43, 0.46);
    var color = environment(uv, density) * (1.0 - 0.23 * density) + haze * density * 0.28;
    color += grain * 0.025 * density;
    if closest < 1.0 {
        let normal = vec3(lens, sqrt(max(0.0, 1.0 - closest)));
        let centre = uv - lens * lens_radius / aspect;
        let inverted = 1.0 - centre - normal.xy * lens_radius * vec2(2.8, 3.2) / aspect;
        let refracted = environment(clamp(inverted, vec2(0.0), vec2(1.0)), 0.0);
        let edge = smoothstep(0.45, 0.97, closest);
        let highlight = pow(max(dot(normal, normalize(vec3(-0.25, -0.59, 0.77))), 0.0), 48.0);
        let caustic = edge * (0.03 - 0.12 * lens.y);
        let bead = mix(color * 0.67, refracted, 0.66) + vec3(caustic + 0.37 * highlight);
        color = mix(color, bead, 1.0 - smoothstep(0.76, 1.0, closest));
    }
    textureStore(stage, id.xy, vec4(clamp(color, vec3(0.0), vec3(1.0)), 1.0));
}
