@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var destination: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(2) var bilinear: sampler;

fn tap(uv: vec2<f32>, delta: vec2<f32>, x: f32, y: f32) -> vec4<f32> {
    return textureSampleLevel(source, bilinear, uv + delta * vec2(x, y), 0.0);
}

@compute @workgroup_size(8, 8)
fn down(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(destination);
    if any(id.xy >= size) { return; }
    let uv = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(size);
    let d = 0.5 / vec2<f32>(textureDimensions(source));
    let color = 4.0 * tap(uv, d, 0.0, 0.0)
        + tap(uv, d, -1.0, -1.0) + tap(uv, d, 1.0, -1.0)
        + tap(uv, d, -1.0, 1.0) + tap(uv, d, 1.0, 1.0);
    textureStore(destination, id.xy, color / 8.0);
}

@compute @workgroup_size(8, 8)
fn up(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(destination);
    if any(id.xy >= size) { return; }
    let uv = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(size);
    let d = 0.5 / vec2<f32>(textureDimensions(source));
    let axial = tap(uv, d, -2.0, 0.0) + tap(uv, d, 2.0, 0.0)
        + tap(uv, d, 0.0, -2.0) + tap(uv, d, 0.0, 2.0);
    let diagonals = tap(uv, d, -1.0, -1.0) + tap(uv, d, 1.0, -1.0)
        + tap(uv, d, -1.0, 1.0) + tap(uv, d, 1.0, 1.0);
    let color = (axial + 2.0 * diagonals) / 12.0;
    let luma = dot(color.rgb, vec3(0.2126, 0.7152, 0.0722));
    textureStore(destination, id.xy, vec4(mix(vec3(luma), color.rgb, 1.45), color.a));
}
