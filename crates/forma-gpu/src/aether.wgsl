struct Uniforms {
    rect: vec4<f32>,
    p0: vec4<f32>,
    p1: vec4<f32>,
    tint: vec4<f32>,
    info: vec4<f32>,
};

@group(0) @binding(0) var scene_tex: texture_2d<f32>;
@group(0) @binding(1) var out_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(2) var<uniform> u: Uniforms;

fn scene_dims() -> vec2<f32> { return u.info.zw; }

fn load_scene(p: vec2<f32>) -> vec3<f32> {
    let d = scene_dims();
    let q = clamp(p, vec2<f32>(0.5), d - vec2<f32>(0.5));
    return textureLoad(scene_tex, vec2<i32>(q), 0).rgb;
}

fn sample_diffused(p: vec2<f32>, radius: f32) -> vec3<f32> {
    let r = max(radius, 0.5);
    let a = load_scene(p + vec2<f32>(r, 0.0));
    let b = load_scene(p - vec2<f32>(r, 0.0));
    let c = load_scene(p + vec2<f32>(0.0, r));
    let d = load_scene(p - vec2<f32>(0.0, r));
    let e = load_scene(p + vec2<f32>(r, r) * 0.7071);
    let f = load_scene(p - vec2<f32>(r, r) * 0.7071);
    return (a + b + c + d + e + f) / 6.0;
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let out_dim = vec2<u32>(textureDimensions(out_tex));
    if (gid.x >= out_dim.x || gid.y >= out_dim.y) { return; }

    let local = vec2<f32>(f32(gid.x) + 0.5, f32(gid.y) + 0.5);
    let half = u.rect.zw * 0.5;
    let c = (local - half) / max(half, vec2<f32>(1.0));
    let n = max(u.p1.z, 1.0);
    let ax = abs(c.x);
    let ay = abs(c.y);
    let r = pow(ax, n) + pow(ay, n);
    let coverage = 1.0 - smoothstep(0.965, 1.0, r);
    if (coverage <= 0.001) {
        textureStore(out_tex, vec2<i32>(gid.xy), vec4<f32>(0.0));
        return;
    }

    let thickness = sqrt(clamp(1.0 - r, 0.0, 1.0));
    var g = vec2<f32>(
        n * pow(max(ax, 1e-4), n - 1.0) * sign(c.x) / max(half.x, 1.0),
        n * pow(max(ay, 1e-4), n - 1.0) * sign(c.y) / max(half.y, 1.0)
    );
    let glen = length(g);
    let normal = select(vec2<f32>(0.0), g / glen, glen > 1e-5);

    let transmission = u.p0.x;
    let refraction = u.p0.y;
    let diffusion = clamp(u.p0.z, 0.0, 1.0);
    let absorption = u.p0.w;
    let depth = u.p1.x;
    let scattering = u.p1.y;
    let quality = i32(u.p1.w + 0.5);

    let disp = 240.0 * refraction * (1.0 - thickness * thickness);
    let offset = local - normal * disp;
    let base = load_scene(u.rect.xy + offset);

    var col = base;
    if (quality >= 1 && diffusion > 0.001) {
        let diffused = sample_diffused(u.rect.xy + offset, 2.0 + depth * 12.0);
        col = mix(base, diffused, diffusion);
    }

    if (quality >= 2 && scattering > 0.001) {
        let far = sample_diffused(u.rect.xy + offset, 18.0 + depth * 40.0);
        let lum = dot(far, vec3<f32>(0.2126, 0.7152, 0.0722));
        let local_uv = local / max(u.rect.zw, vec2<f32>(1.0));
        let lp = vec2<f32>(u.tint.w, u.info.x);
        let d2 = dot(local_uv - lp, local_uv - lp);
        let field = exp(-d2 * 3.2);
        col += far * (scattering * field * (0.25 + lum * 0.5));
    }

    col *= transmission;
    let sigma = -log(max(u.tint.rgb, vec3<f32>(1e-3)));
    let tau = absorption * 2.4 * thickness;
    col *= exp(-sigma * tau);

    let srgb = pow(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 2.2));
    textureStore(out_tex, vec2<i32>(gid.xy), vec4<f32>(srgb, coverage));
}
