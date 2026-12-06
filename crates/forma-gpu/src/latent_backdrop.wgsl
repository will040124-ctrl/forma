// Folia-inspired Latent background compute shader:
// 6-spot domain-warped mesh gradient + rotated value-noise film grain
// + optional 4x4 Bayer warp dither (soft_light) + theme veil + subtle vignette.

struct Uniforms {
    resolution: vec2<f32>,
    mesh_time: f32,
    dither_time: f32,
    distortion: f32,
    swirl: f32,
    dither_size: f32,
    dither_opacity: f32,
    show_dither: f32,
    overlay: f32,
    mesh_scale: f32,
    dither_scale: f32,
    saturate: f32,
    brightness: f32,
    vignette: f32,
    _pad0: f32,
    dither_back: vec4<f32>,
    dither_front: vec4<f32>,
    overlay_color: vec4<f32>,
    mesh: array<vec4<f32>, 6>,
};

@group(0) @binding(0) var out_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(1) var<uniform> u: Uniforms;

fn hash21(p_in: vec2<f32>) -> f32 {
    var p = fract(p_in * vec2<f32>(0.3183099, 0.3678794)) + vec2<f32>(0.1);
    p = p + vec2<f32>(dot(p, p + vec2<f32>(19.19)));
    return fract(p.x * p.y);
}

fn value_noise(st: vec2<f32>) -> f32 {
    let i = floor(st);
    let f = fract(st);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    let uu = f * f * (vec2<f32>(3.0) - 2.0 * f);
    return mix(mix(a, b, uu.x), mix(c, d, uu.x), uu.y);
}

fn rotate(uv: vec2<f32>, th: f32) -> vec2<f32> {
    let c = cos(th);
    let s = sin(th);
    return vec2<f32>(c * uv.x - s * uv.y, s * uv.x + c * uv.y);
}

fn spot(i: i32, t: f32) -> vec2<f32> {
    let a = f32(i) * 0.37;
    let b = 0.6 + fract(f32(i) / 3.0) * 0.9;
    let c = 0.8 + fract(f32(i + 1) / 4.0);
    let x = sin(t * b + a);
    let y = cos(t * c + a * 1.5);
    return vec2<f32>(0.5) + vec2<f32>(0.5) * vec2<f32>(x, y);
}

fn zoom(uv: vec2<f32>, scale: f32) -> vec2<f32> {
    return vec2<f32>(0.5) + (uv - vec2<f32>(0.5)) / max(scale, 0.001);
}

fn mesh_color(uv_in: vec2<f32>) -> vec4<f32> {
    var uv = uv_in;
    let grain_uv = uv * 1000.0;
    let t = 0.5 * (u.mesh_time + 41.5);
    let radius = smoothstep(0.0, 1.0, length(uv - vec2<f32>(0.5)));
    let center = 1.0 - radius;
    for (var i = 1.0; i <= 2.0; i = i + 1.0) {
        let sy = smoothstep(0.0, 1.0, uv.y);
        let sx = smoothstep(0.0, 1.0, uv.x);
        uv.x = uv.x + u.distortion * center / i * sin(t + i * 0.4 * sy) * cos(0.2 * t + i * 2.4 * sy);
        uv.y = uv.y + u.distortion * center / i * cos(t + i * 2.0 * sx);
    }
    var turned = uv - vec2<f32>(0.5);
    turned = rotate(turned, -3.0 * u.swirl * radius);
    turned = turned + vec2<f32>(0.5);

    var color = vec3<f32>(0.0);
    var opacity = 0.0;
    var total = 0.0;
    for (var i = 0; i < 6; i = i + 1) {
        let pos = spot(i, t);
        let ink = u.mesh[i];
        let dist = pow(length(turned - pos), 3.5);
        let weight = 1.0 / (dist + 0.001);
        color = color + ink.rgb * ink.a * weight;
        opacity = opacity + ink.a * weight;
        total = total + weight;
    }
    let scale = max(0.0001, total);
    color = color / scale;
    opacity = opacity / scale;

    // Two rotated value-noise octaves for organic anti-banding film grain.
    let grain = value_noise(rotate(grain_uv, 1.0) + vec2<f32>(3.0));
    let mixed = mix(grain, value_noise(rotate(grain_uv, 2.0) + vec2<f32>(-1.0)), 0.5);
    let shaped = pow(mixed, 1.3) * 2.0 - 1.0;
    let strength = pow(0.01 * abs(shaped), 0.8);
    let grain_color = vec3<f32>(step(0.0, shaped));
    color = mix(color, grain_color, 0.35 * strength);
    opacity = clamp(opacity + 0.5 * strength, 0.0, 1.0);
    return vec4<f32>(color, opacity);
}

fn bayer4(uv: vec2<f32>) -> f32 {
    let pos = vec2<i32>(fract(uv / 4.0) * 4.0);
    let x = clamp(pos.x, 0, 3);
    let y = clamp(pos.y, 0, 3);
    var m = array<f32, 16>(
        0.0, 8.0, 2.0, 10.0,
        12.0, 4.0, 14.0, 6.0,
        3.0, 11.0, 1.0, 9.0,
        15.0, 7.0, 13.0, 5.0
    );
    return m[y * 4 + x] / 16.0;
}

fn grade(rgb: vec3<f32>) -> vec3<f32> {
    let gray = dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    return clamp(mix(vec3<f32>(gray), rgb, u.saturate) * u.brightness, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn dither_ink(uv: vec2<f32>) -> vec3<f32> {
    let local = zoom(uv, u.dither_scale) * u.resolution;
    let px_size = max(u.dither_size, 1.0);
    let px_uv = (local - 0.5 * u.resolution) / px_size;
    let snapped = (floor(px_uv) + 0.5) * px_size;
    var shape_uv = snapped + vec2<f32>(0.5);
    let t = 0.5 * u.dither_time;
    shape_uv = shape_uv * 0.0045;
    for (var i = 1.0; i < 6.0; i = i + 1.0) {
        shape_uv.x = shape_uv.x + 0.6 / i * cos(i * 2.5 * shape_uv.y + t);
        shape_uv.y = shape_uv.y + 0.6 / i * cos(i * 1.5 * shape_uv.x + t);
    }
    var shape = 0.15 / max(0.001, abs(sin(t - shape_uv.y - shape_uv.x)));
    shape = smoothstep(0.02, 1.0, shape);
    let threshold = bayer4(px_uv) - 0.5;
    let on = step(0.5, shape + threshold);
    return mix(u.dither_back.rgb, u.dither_front.rgb, on);
}

fn soft_channel(b: f32, s: f32) -> f32 {
    if (s <= 0.5) {
        return b - (1.0 - 2.0 * s) * b * (1.0 - b);
    }
    let d = select(sqrt(b), ((16.0 * b - 12.0) * b + 4.0) * b, b <= 0.25);
    return b + (2.0 * s - 1.0) * (d - b);
}

fn soft_light(base: vec3<f32>, blend: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        soft_channel(base.r, blend.r),
        soft_channel(base.g, blend.g),
        soft_channel(base.b, blend.b)
    );
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dim = vec2<u32>(textureDimensions(out_tex));
    if (gid.x >= dim.x || gid.y >= dim.y) {
        return;
    }
    let uv = (vec2<f32>(f32(gid.x) + 0.5, f32(gid.y) + 0.5)) / max(vec2<f32>(dim), vec2<f32>(1.0));

    let mesh = mesh_color(zoom(uv, u.mesh_scale));
    let covered = mesh.rgb * mesh.a + u.overlay_color.rgb * (1.0 - mesh.a);
    var rgb = grade(covered);

    if (u.show_dither > 0.5) {
        let ink = dither_ink(uv);
        let mixed = soft_light(rgb, ink);
        rgb = mix(rgb, mixed, clamp(u.dither_opacity, 0.0, 1.0));
    }

    rgb = mix(rgb, u.overlay_color.rgb, clamp(u.overlay, 0.0, 1.0));

    // Gentle elliptical atmosphere vignette + pixel hash dither to prevent 8-bit banding.
    if (u.vignette > 0.001) {
        let d = (uv - vec2<f32>(0.5, 0.46)) * vec2<f32>(1.15, 1.35);
        let edge = smoothstep(0.32, 1.05, length(d));
        rgb = mix(rgb, u.overlay_color.rgb, edge * clamp(u.vignette, 0.0, 0.65));
    }
    let dither_8bit = (hash21(vec2<f32>(f32(gid.x), f32(gid.y)) + vec2<f32>(fract(u.mesh_time) * 17.0)) - 0.5) / 255.0;
    rgb = clamp(rgb + vec3<f32>(dither_8bit), vec3<f32>(0.0), vec3<f32>(1.0));

    textureStore(out_tex, vec2<i32>(gid.xy), vec4<f32>(rgb, 1.0));
}
