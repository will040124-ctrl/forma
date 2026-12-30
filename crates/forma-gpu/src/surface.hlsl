// All distances are physical pixels. The three leading rows match stage_vs.
// GPUI supplies straight-alpha blending and clips the quad before rasterizing.
cbuffer Surface : register(b2) {
    float4 screen;    // viewport, parent opacity, fitted corner radius
    float4 rect;
    float4 crop;
    float4 stage;     // zero when there is no corresponding pre-blurred frame
    float4 body;      // sRGB base colour, desktop coverage
    float4 optics;    // DPI, light theme, frame tint, magnification minus one
    float4 lens;      // max displacement, dispersion, iridescence, roughness
    float4 hazeA;     // first subsurface tint, intensity
    float4 hazeB;     // second tint, matte flag
    float4 finish;    // flute count, contrast, rim width in device px, rim alpha
    float4 lighting;  // incident light direction, pointer weight, text protection
    float4 relief;    // recessed pass, penumbra or unbacked alpha, reflection, reading weight
    float4 section;   // bevel in dp, polish, sample travel (-1 for sheet), hover
    float4 transmissionOptions; // clear lens enabled, highlights, centre/edge sample weight
};
Texture2D<float4> backdrop : register(t4);
SamplerState glassSampler : register(s4);

// The layer uses a single fourth-power silhouette for every finish and effect.
// Its gradient is parallel to (q.x^3,q.y^3) throughout the curved corner.
float outline(float2 p, float2 extent, out float2 normal) {
    float r = min(screen.w, min(extent.x, extent.y));
    float2 q = abs(p) - extent + r;
    float2 outer = max(q, 0.);
    float2 sq = outer * outer;
    float radial = sqrt(sqrt(dot(sq, sq)));
    float distance = radial + min(max(q.x, q.y), 0.) - r;
    float2 n = outer * sq;
    normal = sign(p) * (dot(n, n) > 1.e-8
        ? n * rsqrt(max(dot(n, n), 1.e-8))
        : (q.x > q.y ? float2(1,0) : float2(0,1)));
    // The L4 field is not unit speed on diagonals. A first-order distance
    // correction keeps the polished facet the same width around the corners.
    float scale = radial > .5 ? radial*radial*radial*rsqrt(max(dot(n,n), 1.e-8)) : 1.;
    return distance * min(scale, 1.20);
}

// Stable in plate-local device pixels even as the camera or cursor moves.
float grain(uint2 p) {
    uint v = p.x * 0x23a4375du ^ p.y * 0x59d2f15du;
    v = (v ^ (v >> 16)) * 0x7feb352du;
    return float(v ^ (v >> 15)) * (1. / 4294967295.) - .5;
}

float4 sampleGlass(float2 pos, float2 normal, float bend, float flute) {
    float2 delta = -normal * bend;
    delta.x += flute;
    float2 uv = (pos + delta - stage.xy) / stage.zw;
    float4 c = backdrop.SampleLevel(glassSampler, uv, 0);
    [branch] if (lens.w > .55) {
        // Scatter only the frosted family. The shared frame is already blurred.
        float2 d = (lens.w * 8. * optics.x) / stage.zw;
        float2 a = d * float2(.92,.38);
        float2 b = d * float2(-.38,.92);
        c = .24*c + .19*(
            backdrop.SampleLevel(glassSampler, uv + a, 0) +
            backdrop.SampleLevel(glassSampler, uv - a, 0) +
            backdrop.SampleLevel(glassSampler, uv + b, 0) +
            backdrop.SampleLevel(glassSampler, uv - b, 0));
    } else if (lens.y > .04 && bend > .1) {
        float2 split = normal * min(bend * .24, 1.25 * optics.x) * lens.y / stage.zw;
        c.r = backdrop.SampleLevel(glassSampler, uv + split, 0).r;
        c.b = backdrop.SampleLevel(glassSampler, uv - split, 0).b;
    }
    return c;
}

// Compress only the end of the luminance range that could hide text. An
// unbacked plate assumes the opposite desktop polarity. Keep its alpha intact.
float3 legible(float3 c, float alpha) {
    const float3 weights = float3(.2126, .7152, .0722);
    float light = optics.y;
    float3 ink = abs(light - c);
    float energy = light > .5 ? dot(ink, weights) : sqrt(dot(ink * ink, weights));
    // Dense sheets also carry ordinary muted metadata, whose ink is
    // closer in lightness to the panel than the dedicated glass palette.
    float limit = lighting.w < 0. ? lerp(.145, .10, light) :
        lerp(lerp(.39, .32, light), lerp(.145, .10, light), relief.w);
    float room = saturate(1. - (1. - limit) / max(alpha, .01));
    float knee = room * .76;
    float excess = max(energy - knee, 0.);
    float compressed = min(energy, knee) + excess * (room - knee) / max(.0001, room - knee + excess);
    float gain = lerp(1., compressed / max(energy, .0001), abs(lighting.w));
    return abs(light - ink * gain);
}

// Inside a cut the wall on the source side occludes the light. The
// opposite wall receives a broad reflection, with a tighter meniscus
// where the glaze turns. The field has no coverage outside the opening.
float4 insetLight(float d, float2 n, float coverage) {
    float distance = max(0., d) / max(.5, optics.x);
    float facing = dot(n, lighting.xy);
    float cast = saturate(facing);
    float catchLight = saturate(-facing);
    float radius = max(.35, relief.y * (.32 + .92 * cast));
    float x = distance / radius;
    float soft = exp2(-1.66 * x*x);
    float seam = exp2(-2.45 * distance);
    float wall = saturate(hazeA.a * ((.19 + .81 * cast) * soft + .32 * seam));
    float gleam = saturate(relief.z * catchLight * (.84 * exp2(-1.48 * distance*distance)
                                               + .16 * exp2(-1.02 * distance)));
    // The upper edge faces away when cut into the plate and turns back
    // toward the overhead softbox when hovering just above the surface.
    float lift = section.x;
    float polish = section.y;
    float roll = exp2(-.72 * distance*distance);
    float inside = exp2(-.94 * (distance-1.75)*(distance-1.75));
    wall = saturate(wall + lift * (.038*seam + .14*catchLight*roll));
    gleam = saturate(gleam + polish * (lift * (.35*cast*roll + .035*inside)
                   + relief.z * (.072*cast*seam + .038*catchLight*inside)));
    float3 weights = float3(body.a * (1.-wall) * (1.-gleam), wall * (1.-gleam), gleam);
    float alpha = weights.x + weights.y + weights.z;
    float3 radiance = weights.x * body.rgb + weights.y * hazeA.rgb +
        weights.z * float3(1.,.992,.982);
    return float4(radiance / max(alpha, .00001), alpha * coverage * screen.z);
}

// One broad, warm light at the same elevation as the ceramic controls.
// Only the reflection of the environment moves when the eye moves.
static const float2 keyLight = float2(-.6, -.8);

float softBand(float centre, float width, float x) {
    float a = (x-centre) / width;
    return exp2(-1.45 * a*a);
}

// Evaluate the return from the two interfaces of a thin, low-contrast
// coating at three wavelengths. Changes in incidence alter the optical
// path through the film, rather than just shifting an RGB gradient.
float3 thinFilm(float2 uv, float sine, float2 normal) {
    const float eta = 1.46;
    float view = dot(uv-.5, lighting.xy) + .36 * lighting.x;
    float sinI = saturate(.26 + .24 * view + .56 * sine
                      + .09 * dot(normal, lighting.xy) * sine);
    float cosT = sqrt(saturate(1.-sinI*sinI/(eta*eta)));
    float nm = (385. + view * 92. + 28.*(uv.y-uv.x)) * cosT;
    float3 phase = nm * (12.56637 * eta) / float3(632., 534., 461.);
    return .68 + .29*cos(phase + float3(.42,.12,.25));
}

// Resolve the bright shoulder, the optically thicker edge and the return
// from the rear interface on the same continuous section. The outside
// shadow is drawn by the compositor and follows the same physical travel.
float3 cutGlass(float3 base, float2 uv, float2 n, float d, float width,
                float raised, float depth, float3 coating, float matte) {
    float x = saturate(d / width);
    float polish = section.y;
    float light = optics.y;
    float mounted = step(0., section.z);
    float front = dot(n, keyLight);
    float source = saturate(front);
    float farSide = saturate(-front);
    float2 reflection = normalize(keyLight + .48 * lighting.xy);
    float facing = saturate(dot(n, reflection));
    float glancing = saturate(1.-x);
    float nz = sqrt(saturate(1.-glancing*glancing));
    float cosView = saturate(nz - .12 * glancing * dot(n, lighting.xy));
    float grazing = 1.-cosView;
    float fresnel = .042 + .958 * grazing*grazing*grazing*grazing*grazing;
    float area = dot(uv - .5, float2(.76,-.42));
    float sweep = softBand(-.13 + .36*lighting.x, .36, area);
    float rim = saturate(finish.z + .48 - d * optics.x);
    float shoulder = softBand(.54 + .085*facing, .24 - polish*.08, x);
    float outer = softBand(.14, .16, x);
    float lineBand = softBand(.27, .13, x);
    float glass = 1.-matte;
    float top = (.13 + .87 * facing) * (.72 + .28 * sweep);
    float transmission = .58 + .42 * raised;
    float polishGain = (.66 + .34 * finish.w) * (1. + .13 * section.w * raised);
    // Gloss from the top and the secondary card on the opposite side.
    float sparkle = outer * (.34 + .45 * polish) * (.12 + .88 * source);
    sparkle += shoulder * (.15 + .35*polish) * top*top;
    sparkle += rim * (.11 + .26*source) + fresnel * (.18 + .40*top);
    sparkle += softBand(.70, .13, x) * farSide * glass * polish * .123;
    sparkle *= polishGain * (.35 + .65*raised);
    // The lower wall looks through more material. A narrow light return
    // separates that wall from its contact shadow on a white background.
    float attenuation = glancing * (.03 + farSide * (.12 + .10*light));
    attenuation += rim * (.026 + .115 * light) + lineBand * (.015 + .09 * farSide);
    attenuation *= (.35 + .65 * raised) * (.62 + .38 * polish);
    float3 warm = float3(1.,.991,.963);
    float3 reflected = lerp(warm, coating, glass * saturate(.34*lens.z + .09*lens.y));
    float3 c = base * (1.-attenuation);
    c = sqrt(saturate(lerp(c*c, reflected*reflected, saturate(sparkle * lerp(.66, .96, light)))));
    float returnLight = polish * glass * softBand(.72, .26, x);
    c += (.018 + .032 * light) * returnLight * transmission * (1.-farSide);
    c = lerp(base, c, 1.-smoothstep(.78, 1., x));

    // A selected sample is below the cut. Reverse only the socket light,
    // retaining both the colour and the transmission of the sample itself.
    float seat = mounted * smoothstep(.22, .96, depth);
    float shade = seat * (.21 + .79 * source) * softBand(.08, 2.2 + 1.25*depth, d);
    float catchLight = seat * farSide * softBand(.54, .83, d);
    c = lerp(c, lerp(float3(.002,.004,.012), float3(.195,.166,.158), light),
             shade * lerp(.77, .34, light));
    return lerp(c, warm, catchLight * lerp(.31,.70,light));
}

// Premultiplied while composing optical interfaces, straight for GPUI.
// The body can disappear completely without erasing the specular return.
float4 overLight(float4 below, float3 rgb, float opacity) {
    float a = saturate(opacity);
    return below * (1. - a) + float4(rgb, 1.) * a;
}

float4 liquidSurface(float2 pos, float2 uv, float2 n, float d, float bevel,
                     float slope, float bend, float shoulder, float coverage) {
    float light = optics.y;
    float highlights = transmissionOptions.y;
    float curvature = saturate(screen.w / max(1., 2.*optics.x));
    float polish = section.y;
    float4 layer = 0.;
    [branch] if (stage.z > 0. && stage.w > 0. && all(pos >= stage.xy)
              && all(pos < stage.xy + stage.zw)) {
        // One registered sample for the body, with a separate ray for each
        // colour only in the sloping section. No desktop pixels are acquired.
        // The wallpaper may already be composited over a live desktop.
        // Repainting a full opaque copy would hide that layer under every card.
        float weight = lerp(transmissionOptions.z, transmissionOptions.w,
                            shoulder * smoothstep(0., .7, bend));
        [branch] if (weight > .0001) {
            float4 scene = sampleGlass(pos, n, bend, 0.);
            scene.a *= weight;
            layer = float4(scene.rgb * scene.a, scene.a);
        }
    }

    // Translucent base. No luminance clamp towards paper white on a dark
    // desktop. The tint is light passing through the glass, not its gloss.
    float3 base = lerp(body.rgb, lerp(float3(.045,.075,.103), float3(.868,.925,.965), light),
                       .46 * polish);
    float3 film = thinFilm(uv, slope, n);
    float wash = dot(uv,float2(.56,.44));
    float2 haze = saturate(1.-float2(wash,1.-wash)*1.6);
    base = lerp(base, hazeA.rgb, haze.x*haze.x*hazeA.a*.54);
    base = lerp(base, hazeB.rgb, haze.y*haze.y*hazeA.a*.47);
    base = lerp(base, film, lens.z*.069);
    base += grain(uint2(pos-rect.xy)) * (.003+.052*lens.w);
    layer = overLight(layer, saturate(base), body.a);
    if (curvature <= .001) {
        return float4(layer.rgb/max(.00001,layer.a), layer.a*coverage*screen.z);
    }

    // Front and rear interfaces have different reflection directions.
    // At grazing incidence the outer reflection can be much more opaque
    // than the body. A narrower caustic sits just inside the far wall.
    float x = d / max(.25, bevel);
    float facing = dot(n, normalize(keyLight + .31 * lighting.xy));
    float key = saturate(facing);
    float farWall = saturate(-facing);
    float cosI = sqrt(saturate(1.-slope*slope));
    float grazing = 1.-cosI;
    float fresnel = .04 + .96*grazing*grazing*grazing*grazing*grazing;
    float projection = dot(uv-.5, float2(.81,.59));
    float soft = softBand(-.22+.12*lighting.x, .22, projection);
    float crest = softBand(.35/optics.x, .62/optics.x + .20, d);
    float edge = softBand(.19, .17, x);
    float inside = softBand(.55, .26, x);
    float bounce = softBand(.82, .16, x);
    float active = 1.-smoothstep(.05,.88,section.z);
    float rim = curvature * (.62+.38*polish) * (.54+.46*active);
    float absorb = rim * ((.040+.18*farWall)*edge + (.035+.045*key)*inside)
                 * (.65+.35*light);
    layer = overLight(layer, float3(.026,.079,.117), absorb);
    float sheen = highlights * (.64+.36*polish) * (.003 + .024*soft)
                * (.85+.15*lighting.z);
    float shine = (.22 + .63*key) * crest + (.06+.22*key) * edge
                + (.10+.35*key)*fresnel*slope + (.025+.15*farWall)*bounce;
    float coat = (.16*lens.y + .65*lens.z) * (.40 + .60*shoulder);
    float3 lit = lerp(float3(1.,.996,.985), film, saturate(coat));
    layer = overLight(layer, lit, sheen + rim*highlights*shine*(.80+.20*soft));
    layer = overLight(layer, film, highlights*lens.z*rim*.23*shoulder);
    // A pressed preview rests in its seat even with tint at zero.
    float seat = step(0., section.z)*smoothstep(.22, .96, section.z);
    layer = overLight(layer, float3(.05,.05,.07), seat*(.15+.23*key)*softBand(.12,2.5,d));
    layer = overLight(layer, float3(1.,.99,.98), seat*farWall*highlights*.52*crest);
    return float4(saturate(layer.rgb/max(layer.a,.00001)), coverage * layer.a * screen.z);
}

float4 surface_ps(float4 pos : SV_Position) : SV_Target {
    float2 local = pos.xy - rect.xy;
    float2 uv = local / rect.zw;
    float2 halfSize = rect.zw * .5;
    float2 n;
    float depth = -outline(local - halfSize, halfSize, n);
    float coverage = saturate(depth + .5);
    clip(coverage - .001);
    [branch] if (relief.x > .5) return insetLight(depth, n, coverage);

    float dpi = optics.x;
    float light = optics.y;
    float matte = hazeB.a;
    float d = max(depth, 0.) / dpi;
    float travel = max(0., section.z);
    float raised = 1. - smoothstep(0., .80, travel);
    float clear = (1.-matte) * section.y;
    float panel = smoothstep(58., 156., min(halfSize.x,halfSize.y)/dpi);
    float bevel = max(.6, min(section.x * (1. + .39*panel*clear),
                              min(halfSize.x,halfSize.y) * .48 / dpi));
    float slope = saturate(1.-d/bevel);
    float reach = min(lens.x, max(halfSize.x, halfSize.y) * optics.w);
    float width = min(min(halfSize.x, halfSize.y) * .6, 4.*dpi + 1.2*reach);
    float shoulder = 1. - smoothstep(0., max(width, .5), max(depth, 0.));
    // Snell's law at the rounded shoulder. The image lies behind the
    // facet, so the displaced ray samples inward at steep incidence.
    float sinT = slope / 1.51;
    float spread = slope * sqrt(saturate(1.-sinT*sinT))
                 - sinT * sqrt(saturate(1.-slope*slope));
    float bend = reach * (.82 * shoulder + .64 * spread) * (.84 + .16*raised)
                      * (1. + .53*panel*clear);
    [branch] if (transmissionOptions.x > .5) {
        return liquidSurface(pos.xy, uv, n, d, bevel, slope, bend, shoulder, coverage);
    }
    // Keep more colour on the rim than under the text. The transition is
    // in logical pixels, so a short menu has no miniature ring inside it.
    float filmFalloff = 1. - smoothstep(0., max(.5, min(38.*dpi, min(halfSize.x,halfSize.y)*.56)), depth);
    float reading = relief.w * (1. - .82 * filmFalloff);
    float flute = 0., ridge = 0.;
    [branch] if (finish.x > .5 && finish.y > .001) {
        // One circular cylinder per rib. Limit density when a card collapses.
        float count = min(finish.x, max(1., rect.z / (7.*dpi)));
        float s,c;
        sincos(6.2831853 * uv.x * count, s, c);
        flute = s * min(.16 * rect.z / count, 6.*dpi) * saturate(finish.y * 5.);
        ridge = finish.y * (.33 * c - .19 * s);
    }

    float3 colour = body.rgb;
    // Keep the lip translucent. Where a backdrop is unavailable, protect
    // the interior from sharp text in the desktop window behind this one.
    float alpha = lerp(body.a, relief.y, smoothstep(0., 1.3 * bevel, d));
    [branch] if (stage.z > 0. && stage.w > 0. && all(pos.xy >= stage.xy)
              && all(pos.xy < stage.xy + stage.zw)) {
        float4 scene = sampleGlass(pos.xy, n, bend, flute);
        // Partial wallpaper coverage blends back into the unbacked body.
        alpha = lerp(alpha, 1., scene.a);
        // Densify the backing only under the copy. The clear bevel still
        // sees the wallpaper and its refracted parallax at full strength.
        float backing = optics.z * (1.-clear * (.56*shoulder + .18*filmFalloff));
        colour = lerp(body.rgb, lerp(scene.rgb, body.rgb, backing), scene.a / alpha);
    }
    // Broad, opposing pools of album light leave a neutral reading area.
    float wash = dot(uv, float2(.59, .41));
    float2 haze = saturate(1. - float2(wash, 1.-wash) * 1.47);
    haze = haze * haze * hazeA.a * (1. - .72 * reading);
    colour = lerp(colour, hazeA.rgb, haze.x);
    colour = lerp(colour, hazeB.rgb, haze.y * .72);
    colour += (.5 - dot(uv, float2(.32, .68))) * lerp(.034, .074, matte) * (1. - .47 * reading);
    colour += ridge * lerp(.74, .51, light);

    float3 edge = float3(.90, .96, 1.);
    [branch] if (lens.z > .001 || lens.y > .001) {
        // A quiet thin film in the body, stronger at grazing incidence.
        float3 film = thinFilm(uv, slope, n);
        float strength = lens.z * ((.090 + .062 * lighting.z) * (1. - .64*reading)
                                    + .175 * shoulder + .116 * relief.w * filmFalloff);
        colour = lerp(colour, film, saturate(strength));
        edge = lerp(edge, film, saturate(lens.y*.42 + lens.z*.46));
    }
    colour += grain(uint2(local)) * (.003 + .047 * lens.w);
    // Wide softbox reflection across the face. Avoid blotting out album
    // art or pushing the centre of a dense sheet towards the highlight.
    float softbox = softBand(.20 + lighting.x * .17, .22, uv.y + .35*uv.x);
    // Reflection of the wide window and its dimmer opposite wall. A
    // feathered edge across the plane avoids a specular stripe on text.
    float axis = uv.x + .38 * uv.y;
    float window = softBand(.39+.15*lighting.x, .31, axis)
                 * (1.-smoothstep(.36, .55, axis-.15*lighting.x));
    float returnWall = softBand(1.25+.07*lighting.y, .28, axis);
    float reflected = (.068 + .017*lighting.z) * softbox
                    + panel * (.084*window + .027*returnWall);
    colour += clear * reflected * (1.-.59*reading) * (1.-colour);
    colour = legible(saturate(colour), alpha);
    // A faint shadow under the source-side lip and a caustic just
    // beyond the far facet give a thick sheet a second interface. Kept
    // entirely inside the unlettered margin, without an inset outline.
    float behind = dot(n, keyLight);
    float caustic = softBand(.94, .30, d / bevel);
    float transmitted = panel * clear * caustic * raised;
    colour *= 1.-transmitted * (.022 + .052*saturate(behind));
    colour += transmitted * saturate(-behind) * lerp(.074,.131,light)
                          * (1.-.76*colour);
    [branch] if (d < max(bevel, travel * 8.)) {
        colour = cutGlass(colour, uv, n, d, bevel, raised, travel, edge, matte);
    }
    return float4(saturate(colour), coverage * alpha * screen.z);
}
