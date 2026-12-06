// Folia/Nomand-inspired architectural Fluted Glass compute shader:
// Periodic vertical glass flutes with refractive UV offset, edge specular bevel,
// multi-tap vertical diffusion blur, subtle value-noise grain, and theme veil.

struct Uniforms {
    out_size: vec2<f32>,
    cover_size: vec2<f32>,
    ridges: f32,
    distortion: f32,
    blur_radius: f32,
    overlay: f32,
    grain: f32,
    light_mode: f32,
    _pad0: f32,
    _pad1: f32,
    overlay_color: vec4<f32>,
};

@group(0) @binding(0) var cover_tex: texture_2d<f32>;
@group(0) @binding(1) var cover_sampler: sampler;
@group(0) @binding(2) var out_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(3) var<uniform> u: Uniforms;

fn hash21(p_in: vec2<f32>) -> f32 {
    var p = fract(p_in * vec2<f32>(0.3183099, 0.3678794)) + vec2<f32>(0.1);
    p = p + vec2<f32>(dot(p, p + vec2<f32>(19.19)));
    return fract(p.x * p.y);
}

fn cover_fit_uv(uv: vec2<f32>) -> vec2<f32> {
    let out_aspect = u.out_size.x / max(u.out_size.y, 1.0);
    let src_aspect = u.cover_size.x / max(u.cover_size.y, 1.0);
    let crop = vec2<f32>(min(1.0, out_aspect / src_aspect), min(1.0, src_aspect / out_aspect));
    return uv * crop + (vec2<f32>(1.0) - crop) * 0.5;
}

fn sample_blurred(uv: vec2<f32>, v_step: f32, h_step: f32) -> vec3<f32> {
    var acc = vec3<f32>(0.0);
    var w_sum = 0.0;
    for (var i: i32 = -4; i <= 4; i = i + 1) {
        let fi = f32(i);
        let w = exp(-(fi * fi) / 6.5);
        let suv = clamp(uv + vec2<f32>(fi * h_step * 0.35, fi * v_step), vec2<f32>(0.002), vec2<f32>(0.998));
        acc += textureSampleLevel(cover_tex, cover_sampler, suv, 0.0).rgb * w;
        w_sum += w;
    }
    return acc / max(w_sum, 0.001);
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dim = vec2<u32>(textureDimensions(out_tex));
    if (gid.x >= dim.x || gid.y >= dim.y) {
        return;
    }
    let uv = (vec2<f32>(f32(gid.x) + 0.5, f32(gid.y) + 0.5)) / max(vec2<f32>(dim), vec2<f32>(1.0));
    let ridges = max(u.ridges, 8.0);

    // Subtle 2-degree architectural tilt across the flutes.
    let flute_coord = uv.x * ridges + uv.y * 0.35;
    let phase = fract(flute_coord);
    let centered = phase * 2.0 - 1.0;

    // Smooth curved lens distortion across each glass flute + slight vertical ripple.
    let lens_slope = sin(centered * 3.14159265);
    let refract_x = lens_slope * u.distortion / ridges;
    let refract_y = 0.008 * u.distortion * cos(phase * 6.2831853);

    let fit_uv = cover_fit_uv(uv);
    let sample_uv = fit_uv + vec2<f32>(refract_x, refract_y);

    let blur_v = clamp(u.blur_radius, 0.0, 0.08);
    let blur_h = blur_v * 0.35;
    var rgb = sample_blurred(sample_uv, blur_v, blur_h);

    // Bevel highlight and soft shadow along flute edges.
    let edge_shadow = smoothstep(0.55, 0.98, abs(centered));
    let highlight = pow(max(0.0, 1.0 - abs(phase - 0.22) * 5.2), 2.2);
    let tint_sign = select(0.16, 0.22, u.light_mode > 0.5);
    rgb = rgb * (1.0 - edge_shadow * 0.14) + vec3<f32>(highlight * tint_sign * 0.35);

    // Film grain + theme veil for readable lyric foreground.
    let noise = (hash21(vec2<f32>(f32(gid.x), f32(gid.y))) - 0.5) * clamp(u.grain, 0.0, 0.12);
    rgb = clamp(rgb + vec3<f32>(noise), vec3<f32>(0.0), vec3<f32>(1.0));
    rgb = mix(rgb, u.overlay_color.rgb, clamp(u.overlay, 0.0, 1.0));

    textureStore(out_tex, vec2<i32>(gid.xy), vec4<f32>(rgb, 1.0));
}
