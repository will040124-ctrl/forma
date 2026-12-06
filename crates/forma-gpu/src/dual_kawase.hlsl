Texture2D<float4> source : register(t0);
RWTexture2D<unorm float4> destination : register(u0);
SamplerState bilinear : register(s0);

float4 tap(float2 uv, float2 delta, float x, float y) {
    return source.SampleLevel(bilinear, uv + delta * float2(x, y), 0.0);
}

[numthreads(8, 8, 1)]
void down(uint3 id : SV_DispatchThreadID) {
    uint dst_w, dst_h;
    destination.GetDimensions(dst_w, dst_h);
    if (id.x >= dst_w || id.y >= dst_h) {
        return;
    }
    uint src_w, src_h;
    source.GetDimensions(src_w, src_h);
    float2 uv = (float2((float)id.x, (float)id.y) + 0.5) / float2((float)dst_w, (float)dst_h);
    float2 d = 0.5 / max(float2((float)src_w, (float)src_h), float2(1.0, 1.0));
    float4 color = 4.0 * tap(uv, d, 0.0, 0.0)
        + tap(uv, d, -1.0, -1.0) + tap(uv, d, 1.0, -1.0)
        + tap(uv, d, -1.0, 1.0) + tap(uv, d, 1.0, 1.0);
    destination[id.xy] = color / 8.0;
}

[numthreads(8, 8, 1)]
void up(uint3 id : SV_DispatchThreadID) {
    uint dst_w, dst_h;
    destination.GetDimensions(dst_w, dst_h);
    if (id.x >= dst_w || id.y >= dst_h) {
        return;
    }
    uint src_w, src_h;
    source.GetDimensions(src_w, src_h);
    float2 uv = (float2((float)id.x, (float)id.y) + 0.5) / float2((float)dst_w, (float)dst_h);
    float2 d = 0.5 / max(float2((float)src_w, (float)src_h), float2(1.0, 1.0));
    float4 axial = tap(uv, d, -2.0, 0.0) + tap(uv, d, 2.0, 0.0)
        + tap(uv, d, 0.0, -2.0) + tap(uv, d, 0.0, 2.0);
    float4 diagonals = tap(uv, d, -1.0, -1.0) + tap(uv, d, 1.0, -1.0)
        + tap(uv, d, -1.0, 1.0) + tap(uv, d, 1.0, 1.0);
    float4 color = (axial + 2.0 * diagonals) / 12.0;
    float luma = dot(color.rgb, float3(0.2126, 0.7152, 0.0722));
    destination[id.xy] = float4(lerp(float3(luma, luma, luma), color.rgb, 1.45), color.a);
}
