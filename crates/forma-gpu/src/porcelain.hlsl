// Window-local CeramicMatte controls. Coordinates are derived from the
// transformed GPUI surface, including the soft shadow around the opening.
// The first three registers match the shared clipped stage vertex shader.
cbuffer Porcelain : register(b2) {
    float4 screen;    // viewport size, inherited opacity, reserved
    float4 rect;      // expanded physical bounds
    float4 crop;
    float4 inset;     // L T R B, multiples of opening height
    float4 profile;   // shape, exposed left, exposed right, switch position
    float4 paper;     // body RGB, light theme
    float4 response;  // press travel, hover, local light offset (xy)
    float4 joint;     // left and right neighbour travel
};

// See tools/forma-ceramic/bake.py. Red is the signed AgX light response
// relative to a bare panel. Green and blue contain world-space XY normals
// in screen orientation. Alpha is material coverage, independent of shadow.
Texture2D<float4> field : register(t4);
SamplerState linearField : register(s4);
float4 lookup(float2 texel) {
    float4 f = field.SampleLevel(linearField, texel / float2(1024, 1976), 0.);
    // Inverse square-root encoding from the offline calibration.
    float neutral = lerp(96.,192.,paper.w) / 255.;
    float t = f.r - neutral;
    f.r = t * abs(t) / (t < 0. ? neutral : 1. - neutral);
    return f;
}

// Light at a seam depends on both adjacent heights. A higher key can
// occlude the glint on its neighbour and carry its shadow across the slot.
float4 contactField(float2 p, float i) {
    float row = floor(i / 32.);
    float2 offset = float2(32. * (i - row*32.), 1752. + row*112.);
    return lookup(offset + clamp(p + 16., .5, float2(31.5,111.5)));
}
float4 contactLight(float2 p, float2 heights) {
    float2 uv = saturate(heights) * 6.;
    float2 a = floor(uv);
    float2 b = ceil(uv);
    float2 t = frac(uv);
    float4 low = contactField(p, 7.*a.x + a.y);
    [branch] if (t.x + t.y < .001) return low;
    // Bilinear in the two key heights, in addition to GPU spatial filtering.
    float4 u = lerp(low, contactField(p, 7.*a.x + b.y), t.y);
    float4 v = lerp(contactField(p, 7.*b.x + a.y), contactField(p, 7.*b.x + b.y), t.y);
    return lerp(u,v,t.x);
}

float4 sliderField(float2 uv, float i) {
    float2 cell = float2(i - 6. * floor(i/6.), floor(i/6.));
    float2 p = clamp(uv * float2(144,64) + 12., .5, float2(167.5,87.5));
    return lookup(p + cell * float2(168,88) + float2(0,784));
}

float4 switchLight(float2 uv) {
    float pos = 32. * saturate(profile.w);
    float u = floor(pos), v = min(u + 1., 32.);
    float4 up = lerp(sliderField(uv,u),sliderField(uv,v),frac(pos));
    [branch] if (response.x < .001) return up;
    float4 down = lerp(sliderField(uv,u+33.),sliderField(uv,v+33.),frac(pos));
    return lerp(up,down,response.x);
}

// Preserve the radius and shadow of each end cap. Long labels stretch
// only the almost planar centre, even when an option wraps onto a new row.
float rescale(float x, float span, float source, float corner) {
    float edge = min(corner, min(.48 * source, .48 * span));
    if (x < edge) return x;
    if (x > span - edge) return source - (span - x);
    return edge + (x - edge) * (source - 2.*edge) / max(span - 2.*edge, .001);
}
float4 keyLight(float2 p, float span) {
    float source = 160.;
    float corner = 36.;
    float start = 0.;
    if (profile.x < .5) {
        if (profile.y + profile.z > 1.5) {
            start = 736.;
        } else {
            start = profile.y > .5 ? 0. : (profile.z > .5 ? 320. : 160.);
        }
    } else if (profile.x < 1.5) {
        start = 512.; source = 192.; corner = 47.;
    } else if (profile.x < 2.5) {
        start = 736.;
    } else {
        start = 928.; source = 64.; corner = 28.;
    }
    float x = rescale(p.x*80.,span*80.,source,corner);
    float2 texel = float2(start,0) + clamp(float2(x,p.y*80.)+16.,.5,float2(source+31.5,111.5));
    float d = saturate(response.x)*6.;
    float2 row = float2(0,112.);
    float4 a = lookup(texel + row*floor(d));
    [branch] if (frac(d) >= .001) a = lerp(a,lookup(texel + row*ceil(d)),frac(d));
    // Adjacent keys can be different widths. Work in units of key height
    // so the slot has the same width on both sides, including wrapped rows.
    float2 edges = float2(p.x,span-p.x)*80.;
    bool left = edges.x < edges.y;
    float distance = min(edges.x, edges.y);
    [branch] if (profile.x < .5 && distance < 15. && (left ? profile.y : profile.z) < .5) {
        float2 pair = left ? float2(joint.x,response.x) : float2(response.x,joint.y);
        float2 coord = float2(left ? distance : -distance,p.y*80.);
        float4 seam = contactLight(coord,pair);
        a = lerp(seam,a,smoothstep(8.,15.,distance));
    }
    return a;
}

float4 porcelain_ps(float4 pos : SV_Position) : SV_Target {
    float h = rect.w / (1. + inset.y + inset.w);
    float2 p = (pos.xy - rect.xy) / max(.01,h) - inset.xy;
    float span = max(.01, rect.z / max(.01,h) - inset.x - inset.z);
    float2 uv = float2(p.x/span,p.y);
    bool slider = profile.x > 3.5;
    float4 f;
    [branch] if (slider) f = switchLight(uv);
    else f = keyLight(p,span);
    float2 margin = min(p, float2(span,1.)-p);
    float feather = smoothstep(-.18, -.109, min(margin.x,margin.y));
    float delta = f.r;
    float coverage = max(f.a, saturate(abs(delta) * (delta < 0. ? 1.78 : 12.)));
    float alpha = coverage * feather * screen.z;
    if (alpha < .001) return 0.;

    // The calibrated illumination already contains the broad window, cast
    // shadow, occlusion and indirect light. Re-light only the moving reflection
    // using the local normal and a wide half vector for a satin clear coat.
    float2 nxy = (f.gb * 255. - 128.) / 127.;
    float3 n = float3(nxy, sqrt(saturate(1. - dot(nxy,nxy))));
    float3 l = normalize(float3(float2(-.45,-.60) + response.zw * .23, .83));
    float3 hv = normalize(l + float3(0.,0.,1.));
    float d = saturate(dot(n,hv));
    float f0 = .039; // overglaze IOR 1.49
    float fresnel = f0 + (1.-f0)*pow(1.-saturate(hv.z),5.);
    float a2 = .121;
    float denom = d*d*(a2-1.)+1.;
    float spec = fresnel*a2 / (3.141593*denom*denom);
    float hover = response.y * (.012 + .29*spec + .014*dot(n,l));

    float up = f.a;
    float3 base = paper.rgb;
    float light = paper.w;
    // The two finishes were captured separately. In particular, the
    // graphite control has a different glaze and an ivory switch thumb.
    float3 tint = lerp(float3(1.014,1.,.964),float3(.933,1.0,1.068),light);
    float contrast = lerp(delta < 0. ? .84 : 1., 1., light);
    float3 radiance = tint * delta * contrast;
    if (!slider) {
        radiance -= up * response.x * lerp(.024,.004,light);
        // The atlas has an open mounting plane. In a continuous bank the
        // lip and higher neighbours also clip part of the broad window.
        // Integrate the extra penumbra in units of key height, not width.
        // It reaches the face gradually, never outlines a resting key.
        if (profile.x < .5) {
            float t = saturate(response.x);
            float seat = smoothstep(.14, .94, t);
            float leftRise = saturate(t - joint.x);
            float radius = .055 + .105 * t;
            float2 distance = max(p, 0.) / float2(.68 * radius, radius);
            float2 shade = exp2(-1.7 * distance * distance);
            float upper = shade.y * seat;
            float side = shade.x * (profile.y > .5 ? seat : leftRise);
            float blocked = 1. - (1.-.83 * upper)*(1.-.52 * side);
            float returnY = (1.-p.y-.038)/.045;
            float bounce = exp2(-1.24 * returnY*returnY) * seat;
            float windowLight = (1.-seat) * (.32 + .68 * saturate(1.-p.y));
            float diffuse = windowLight * lerp(.009, .034, light)
                          - blocked * lerp(.085,.144,light)
                          - seat * lerp(.009,.018,light)
                          + bounce * lerp(.037,.064,light);
            radiance += up * diffuse * float3(1.,.985,.94);
        }
    } else {
        // A restrained change in the perceived depth of the channel keeps
        // the on state readable without changing the colour of the thumb.
        float head = .5 + (span-1.)*profile.w;
        float distanceToHead = length(p - float2(head,.5));
        float channel = smoothstep(.412,.476,distanceToHead);
        radiance -= channel * up * profile.w * lerp(.018,.013,light);
    }
    radiance += up * hover;
    float3 rgb = saturate(base + radiance / max(.005,coverage));
    return float4(rgb,alpha);
}
