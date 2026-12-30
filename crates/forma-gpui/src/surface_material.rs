//! GPU-accelerated renderer for Forma's 6 physical optical material families
//! (`AtmosphericSmoke`, `PrismLiquid`, `FlutedRibbed`, `DewFrost`, `DichroicOpal`,
//! `CeramicMatte`). Works seamlessly both with a live `GlassBackdropFrame` and
//! over a transparent Windows desktop.

#[cfg(windows)]
mod native;

use std::{cell::Cell, rc::Rc, sync::{Arc, OnceLock}};

use crate::{
    GlassBackdropFrame, glass_plate::paint_refracted_backdrop, paint_squircle_border,
    paint_squircle_fill, paint_squircle_image, paint_squircle_shadow,
};
use forma_geometry::CONTINUOUS_RECT_SMOOTHNESS;
use forma_material::{SurfaceMaterial, SurfaceMaterialConfig, SurfaceMaterialTokens};
use forma_theme::ControlPalette;
use forma_material::{Porcelain, SurfaceInset};
use gpui::{
    Bounds, BoxShadow, Pixels, Point, RenderImage, Rgba, Window, linear_color_stop,
    linear_gradient, px, rgb, rgba, size,
};

/// A connected bank needs a common fallback well only on the portable path.
pub fn native_materials_available(window: &mut Window) -> bool {
    #[cfg(windows)]
    { native::available(window) }
    #[cfg(not(windows))]
    { let _ = window; false }
}

/// Start the first decode on a worker before this finish is needed onscreen.
/// GPU allocation and upload still belong to the window's material pass.
pub fn prepare_porcelain(light: bool, cx: &gpui::App) {
    #[cfg(windows)]
    native::prepare_porcelain(light, cx);
    #[cfg(not(windows))]
    let _ = (light, cx);
}

/// Return false if the caller needs the portable relief fallback instead.
pub fn paint_porcelain(
    w: &mut Window, b: Bounds<Pixels>, light: bool, state: Porcelain,
) -> bool {
    paint_control(w, b, light, state, None)
}

/// Only the occlusion and opposite reflection of a cut into its parent.
/// This needs no backdrop, outer shadow, focus border or new hit target.
pub fn paint_surface_inset(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    radius: f32,
    profile: SurfaceInset,
) {
    if !profile.visible() || bounds.is_empty()
        || bounds.intersect(&window.content_mask().bounds).is_empty()
    {
        return;
    }
    let r = crate::squircle::fitted_radius(bounds, radius);
    #[cfg(windows)]
    if native::inset(window, bounds, r, profile) {
        return;
    }
    let radii = gpui::Corners::all(px(r));
    // With a narrow opening the receiving lip only sees a sliver of the
    // source. A panel-sized blur would wash the opposite wall back out,
    // especially over a dark transparent sheet on the portable renderer.
    let short_edge = f32::from(bounds.size.width.min(bounds.size.height));
    let return_width = if profile.polish > 0. {
        (short_edge / (4. * profile.softness).max(1.)).clamp(0.32, 1.)
    } else {
        1.
    };
    if profile.coverage > 0.001 {
        window.paint_quad_with_corner_exponent(
            gpui::fill(bounds, rgb(profile.floor).opacity(profile.coverage)).corner_radii(px(r)),
            2.,
        );
    }
    if profile.occlusion + profile.reflection + profile.lift > 0.001 {
        let penumbra = profile.softness;
        window.paint_inset_shadows(
            bounds,
            radii,
            &[
                BoxShadow::new(px(0.36 * penumbra), px(0.50 * penumbra),
                    rgb(profile.shade).opacity(profile.occlusion).into())
                    .blur_radius(px(penumbra)).inset(),
                BoxShadow::new(px(-0.66 * return_width), px(-0.9 * return_width),
                    rgb(0xfffdfa).opacity(profile.reflection * 0.72 * return_width.sqrt()).into())
                    .blur_radius(px(1.6 * return_width)).inset(),
                BoxShadow::new(px(0.55), px(0.9),
                    rgb(0xfffcf6).opacity(profile.lift * 0.42).into())
                    .blur_radius(px(1.75)).inset(),
                BoxShadow::new(px(-0.54), px(-0.94),
                    rgb(0x292534).opacity(profile.lift * 0.17).into())
                    .blur_radius(px(2.)).inset(),
            ],
        );
    }
}

/// One bank per render. Collect travel at paint time so the material pass
/// can light each joint from both keys regardless of GPUI's paint order.
#[derive(Clone)]
pub struct PorcelainKeys(Rc<[Cell<f32>]>);

impl PorcelainKeys {
    pub fn new(count: usize) -> Self {
        Self((0..count).map(|_| Cell::new(0.)).collect())
    }

    pub fn paint(
        &self, index: usize, w: &mut Window, b: Bounds<Pixels>, light: bool, state: Porcelain,
    ) -> bool {
        self.0[index].set(state.depth);
        paint_control(w, b, light, state, Some((self.clone(), index)))
    }

    #[cfg(any(windows, test))]
    fn neighbours(&self, index: usize) -> [f32; 2] {
        [index.saturating_sub(1), (index + 1).min(self.0.len() - 1)]
            .map(|i| self.0[i].get())
    }
}

fn paint_control(
    w: &mut Window, b: Bounds<Pixels>, light: bool, state: Porcelain,
    bank: Option<(PorcelainKeys, usize)>,
) -> bool {
    if b.is_empty() || state.opacity < 0.002 { return true; }
    #[cfg(windows)]
    {
        let d = w.mouse_position() - b.center();
        let pointer = [d.x/b.size.width,d.y/b.size.height]
            .map(|value| (value * 2.).clamp(-1.,1.) * state.hover);
        native::control(w,b,light,state,pointer,bank)
    }
    #[cfg(not(windows))]
    { let _ = (w,light,bank); false }
}

fn crystal_grain(dense: bool) -> Arc<RenderImage> {
    static FINE: OnceLock<Arc<RenderImage>> = OnceLock::new();
    static FROST: OnceLock<Arc<RenderImage>> = OnceLock::new();
    let texture = if dense { &FROST } else { &FINE };
    texture
        .get_or_init(|| {
            let mut seed = 0x5a3d_91c7u32;
            let pixels = image::RgbaImage::from_fn(768, 768, |_, _| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let v = if seed & 1 == 0 { 0 } else { 255 };
                let a = ((seed >> 9) % 5) as u8;
                image::Rgba([v, v, v, if dense { 2 * a } else { a }])
            });
            Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(
                pixels
            )]))
        })
        .clone()
}

fn lerp_rgb_hex(a: u32, b: u32, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    let ca = rgb(a);
    let cb = rgb(b);
    Rgba {
        r: ca.r + (cb.r - ca.r) * t,
        g: ca.g + (cb.g - ca.g) * t,
        b: ca.b + (cb.b - ca.b) * t,
        a: 1.0,
    }
}

/// Smoothly interpolates iridescent thin-film colors around the 360-degree phase
/// with zero hard palette snaps.
fn smooth_iridescent_pair(phase: f32) -> (Rgba, Rgba) {
    const STOPS_A: [u32; 3] = [0x52e5ff, 0xc878ff, 0xff94c8];
    const STOPS_B: [u32; 3] = [0xb878ff, 0xffb36b, 0x5eead4];
    let p = phase.rem_euclid(1.0) * 3.0;
    let i0 = (p.floor() as usize) % 3;
    let i1 = (i0 + 1) % 3;
    let frac = p - p.floor();
    // Smoothstep easing for liquid-like hue transitions.
    let s = frac * frac * (3.0 - 2.0 * frac);
    (
        lerp_rgb_hex(STOPS_A[i0], STOPS_A[i1], s),
        lerp_rgb_hex(STOPS_B[i0], STOPS_B[i1], s),
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Incidence {
    angle: f32,
    proximity: f32,
}

/// Project the pointer onto a gently tilted light above the panel. A smooth
/// falloff returns to the fixed light at either edge. No angle singularity at
/// the centre, window-global history or animation callbacks after input stops.
fn incidence(bounds: Bounds<Pixels>, pointer: Option<Point<Pixels>>) -> Incidence {
    let rest = Incidence {
        angle: -36.869896, // unit vector (-0.6, -0.8), shared with ceramic
        proximity: 0.,
    };
    let Some(point) = pointer else { return rest };
    let offset = point - bounds.center();
    let x = 2. * f32::from(offset.x) / f32::from(bounds.size.width);
    let y = 2. * f32::from(offset.y) / f32::from(bounds.size.height);
    if !(x.abs() < 1. && y.abs() < 1.) {
        return rest;
    }
    let proximity = ((1. - x.powi(4)) * (1. - y.powi(4))).powi(2);
    Incidence {
        angle: rest.angle + (58. * x + 18. * y) * proximity,
        proximity,
    }
}

fn sample_frame(
    family: SurfaceMaterial,
    area: Bounds<Pixels>,
    stage: Bounds<Pixels>,
    frame: Option<&GlassBackdropFrame>,
) -> Option<&GlassBackdropFrame> {
    if family == SurfaceMaterial::CeramicMatte || area.intersect(&stage).is_empty() {
        return None;
    }
    frame.filter(|f| f.image.frame_count() > 0)
}

// A colourless desktop cannot show what each glass transmits. When a
// sample has no live source, put the *same* softly lit ivory and slate
// surfaces behind it. The renderer still does all refraction, dispersion
// and scattering. This never changes the actual window or its opacity.
fn sample_reference(light: bool) -> &'static GlassBackdropFrame {
    static LIGHT: OnceLock<GlassBackdropFrame> = OnceLock::new();
    static DARK: OnceLock<GlassBackdropFrame> = OnceLock::new();
    let slot = if light { &LIGHT } else { &DARK };
    slot.get_or_init(|| {
        let (ivory, slate, reflection) = if light {
            ([235., 221., 201.], [96., 133., 159.], 44.)
        } else {
            ([139., 124., 110.], [31., 60., 87.], 74.)
        };
        let pixels = image::RgbaImage::from_fn(192, 120, |x, y| {
            let x = x as f32 / 191.;
            let y = y as f32 / 119.;
            let band = y - 0.36 - 0.27 * x + 0.32 * (x - 0.5).powi(2);
            let t = (0.5 + 4.5 * band).clamp(0., 1.);
            let blend = t * t * (3. - 2. * t);
            let window = (-((x + 0.32 * y - 0.31) * 8.).powi(2)).exp();
            let channel = |i: usize| {
                let value = ivory[i] + blend * (slate[i] - ivory[i])
                    + reflection * window - 22. * (x + y - 1.);
                value.round().clamp(0., 255.) as u8
            };
            // GPUI RenderImage uses BGRA in memory.
            image::Rgba([channel(2), channel(1), channel(0), 255])
        });
        GlassBackdropFrame {
            image: Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(pixels)])),
            stamp: 1 + u64::from(light),
        }
    })
}

fn fallback_alpha(
    config: SurfaceMaterialConfig,
    tokens: SurfaceMaterialTokens,
    sampled: bool,
) -> f32 {
    if !sampled {
        return config.unbacked_content_alpha(tokens.body_alpha);
    }
    // A quad cannot inspect the underlying pixels. Prefer the desktop-safe
    // coverage on text panels, and keep the lighter tint on the canvas.
    let tint = tokens.backdrop_tint_alpha;
    if config.sample.is_some() {
        return tint;
    }
    tint + (tokens.body_alpha - tint) * config.contrast_protection()
}

fn fallback_body(
    config: SurfaceMaterialConfig,
    tokens: SurfaceMaterialTokens,
    sampled: bool,
    light_theme: bool,
) -> [Rgba; 2] {
    let body_alpha = fallback_alpha(config, tokens, sampled);
    let base = rgb(tokens.body_rgb).opacity(body_alpha);
    let matte = config.material == SurfaceMaterial::CeramicMatte;
    let lift = if matte { 0.085 } else { 0.035 };
    let shade = if matte {
        0.135
    } else if light_theme {
        0.055
    } else {
        0.075
    };
    let top = Rgba {
        r: base.r + (1.0 - base.r) * lift,
        g: base.g + (1.0 - base.g) * lift,
        b: base.b + (1.0 - base.b) * lift,
        ..base
    };
    let bottom = Rgba {
        r: base.r * (1.0 - shade),
        g: base.g * (1.0 - shade),
        b: base.b * (1.0 - shade),
        ..base
    };
    // Without per-pixel tone mapping, reserve headroom for the highlights
    // over metadata in the high-coverage search and editor sheets.
    let panel = if config.body_opacity.is_some() {
        config.contrast_protection()
    } else {
        config.readability * 0.75
    };
    let anchor = if light_theme {
        rgb(0xffffff)
    } else {
        rgb(0x000000)
    };
    [top, bottom]
        .map(|stop| stop.blend(anchor.opacity(panel * if light_theme { 0.90 } else { 0.72 })))
}

fn fallback_finish(config: SurfaceMaterialConfig, light: bool) -> (SurfaceMaterialTokens, f32) {
    let mut t = config.resolve(light);
    if let Some(glass) = config.glass {
        // Keep the fallback transparent too. Decorative fills are separate
        // quads here, so scale them with coverage rather than stacking tints.
        let strength = t.body_alpha * glass.highlights;
        t.bloom_strength *= 0.48 * strength;
        t.iridescence *= 0.42 * strength;
        t.frost_grain *= t.body_alpha;
        return (t, 0.15 * glass.highlights);
    }
    let gain = if config.body_opacity.is_some() {
        1. - 0.90 * config.contrast_protection()
    } else {
        // Unlike the shader a quad cannot compress a white desktop behind
        // dark text panels. Only protect reading surfaces with automatic alpha.
        t.body_alpha += (0.96 - t.body_alpha).max(0.) * config.readability;
        // With no per-pixel luminance limit all of the decorative stops
        // can brighten the same glyph. Keep the rim at its full strength.
        1. - 0.94 * config.readability
    };
    t.bloom_strength *= gain;
    t.iridescence *= gain;
    t.flute_contrast *= gain;
    t.frost_grain *= gain;
    let sheen = if light { 0.13 } else { 0.075 };
    (t, sheen * gain)
}

fn rib_count(width: f32, tokens: SurfaceMaterialTokens) -> usize {
    if tokens.flute_contrast <= 0.001 {
        return 0;
    }
    (tokens.flute_count as usize).min((width / 7.) as usize)
}

/// Computes the vertical inset needed at horizontal coordinate `local_x` so a
/// vertical rib stays strictly inside a superellipse (`n = 4.0`) of corner `radius`.
fn squircle_vertical_inset(local_x: f32, width: f32, radius: f32) -> f32 {
    if radius <= 0.5 {
        return 0.0;
    }
    let r = radius.min(width * 0.5);
    let dx = if local_x < r {
        r - local_x
    } else if local_x > width - r {
        local_x - (width - r)
    } else {
        return 0.0;
    };
    let u = (dx / r).clamp(0.0, 1.0);
    // Superellipse curve y/r = (1 - u^4)^(1/4) -> vertical inset = r * (1 - y/r).
    r * (1.0 - (1.0 - u.powi(4)).max(0.0).powf(0.25)) + 0.5
}

/// Paint the contact and ambient shadows outside a translucent surface.
pub fn paint_surface_shadow(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    radius: f32,
    config: SurfaceMaterialConfig,
    palette: ControlPalette,
) {
    if let Some(pose) = config.sample {
        // The contact line remains until the shoulder meets the socket.
        // Light falls from the same upper left source as the ceramic keys.
        let h = pose.exposure();
        if h <= 0.002 || !config.show_shadow {
            return;
        }
        let base = if palette.is_dark() { rgb(0x010208) } else { rgb(0x433633) };
        let density = if palette.is_dark() { 0.58 } else { 0.26 };
        let contact = BoxShadow::new(
            px(0.58 * h), px(0.93 * h), base.opacity(density * h.sqrt()).into(),
        ).blur_radius(px(1.25 + 0.55 * h));
        let ambient = BoxShadow::new(
            px(1.08 * h), px(2.32 * h), base.opacity(0.58 * density * h).into(),
        ).blur_radius(px(2.8 + 2.6 * h));
        paint_squircle_shadow(window, bounds, radius, CONTINUOUS_RECT_SMOOTHNESS, &[ambient, contact]);
        return;
    }
    let strength = config.resolve(!palette.is_dark()).shadow_strength;
    if strength <= 0.01 {
        return;
    }
    let base = rgba(palette.elevation().shadow);
    let contact =
        BoxShadow::new(px(0.75), px(1.4), base.opacity(0.86 * strength).into()).blur_radius(px(3.25));
    let ambient = BoxShadow::new(px(3.0), px(6.0), base.opacity(0.44 * strength).into())
        .blur_radius(px(19.0));
    paint_squircle_shadow(
        window,
        bounds,
        radius,
        CONTINUOUS_RECT_SMOOTHNESS,
        &[contact, ambient],
    );
}

/// Paint any `SurfaceMaterialConfig` mapped to the full window viewport.
pub fn paint_surface_material(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    radius: f32,
    config: SurfaceMaterialConfig,
    palette: ControlPalette,
    backdrop: Option<&GlassBackdropFrame>,
) {
    let viewport = Bounds {
        origin: Point::default(),
        size: window.viewport_size(),
    };
    paint_surface_material_region(window, bounds, viewport, radius, config, palette, backdrop);
}

/// Paint a `SurfaceMaterialConfig` aligned to a specific stage rectangle.
pub fn paint_surface_material_region(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    stage: Bounds<Pixels>,
    radius: f32,
    config: SurfaceMaterialConfig,
    palette: ControlPalette,
    backdrop: Option<&GlassBackdropFrame>,
) {
    let bw = f32::from(bounds.size.width);
    let bh = f32::from(bounds.size.height);
    if bw <= 1.0 || bh <= 1.0 {
        return;
    }
    let radius = crate::squircle::fitted_radius(bounds, radius);
    let smoothness = CONTINUOUS_RECT_SMOOTHNESS;
    let light_theme = !palette.is_dark();
    let visible = bounds.intersect(&window.content_mask().bounds);
    if visible.is_empty() {
        return;
    }
    paint_surface_shadow(window, bounds, radius, config, palette);
    let backdrop = sample_frame(config.material, visible, stage, backdrop);
    let (stage, backdrop) = if config.sample.is_some() && backdrop.is_none()
        && config.material != SurfaceMaterial::CeramicMatte
    {
        (bounds, Some(sample_reference(light_theme)))
    } else {
        (stage, backdrop)
    };
    // Menu items can occlude their backing plate. Observe motion during
    // capture, within the plate only. A final refresh on exit returns it to
    // the calibrated resting light, with no idle frame loop.
    if config.tracks_pointer() {
        let previous = window.mouse_position();
        window.on_mouse_event(move |ev: &gpui::MouseMoveEvent, phase, w, _| {
            if phase == gpui::DispatchPhase::Capture
                && !w.last_input_was_touch()
                && ev.position != previous
                && (visible.contains(&ev.position) || visible.contains(&previous))
            {
                w.refresh();
            }
        });
    }
    let pointer =
        (config.tracks_pointer() && window.is_window_hovered()).then(|| window.mouse_position());
    let light = incidence(bounds, pointer);
    #[cfg(windows)]
    if native::paint(
        window,
        bounds,
        stage,
        radius,
        config,
        light_theme,
        light,
        backdrop,
    ) {
        return;
    }

    // Portable fallback. One continuous image mapping avoids seams between
    // narrow alternating strips, which are particularly visible while resizing.
    let (tokens, sheen_a) = fallback_finish(config, light_theme);
    let Incidence {
        angle: angle_deg,
        proximity: prox,
    } = light;
    // The portable path has no per-pixel mask. Preserve the live wallpaper
    // beneath the entire pane when the centre is already composed.
    let repaint = config.glass.is_none_or(|g| g.backdrop_mix[0] > 0.5);
    let sampled = repaint && backdrop.is_some_and(|frame| {
        paint_refracted_backdrop(
            window,
            bounds,
            stage,
            radius,
            frame,
            tokens.refract_scale,
            tokens.rim_lip,
        )
    });

    // 3. Base optical body fill.
    let matte = config.material == SurfaceMaterial::CeramicMatte;
    let [top, bottom] = fallback_body(config, tokens, sampled, light_theme);
    paint_squircle_fill(
        window,
        bounds,
        radius,
        smoothness,
        linear_gradient(
            180.0,
            linear_color_stop(top, 0.0),
            linear_color_stop(bottom, 1.0),
        ),
    );

    // 4a. Subsurface Atmospheric Bloom (signature of AtmosphericSmoke & DichroicOpal).
    if tokens.bloom_strength > 0.005 {
        let [c0, c1] = tokens.bloom_colors;
        let bloom_a = linear_gradient(
            128.0,
            linear_color_stop(rgb(c0).opacity(tokens.bloom_strength), 0.0),
            linear_color_stop(rgb(c0).opacity(0.0), 0.62),
        );
        paint_squircle_fill(window, bounds, radius, smoothness, bloom_a);

        let bloom_b = linear_gradient(
            304.0,
            linear_color_stop(rgb(c1).opacity(tokens.bloom_strength * 0.72), 0.0),
            linear_color_stop(rgb(c1).opacity(0.0), 0.58),
        );
        paint_squircle_fill(window, bounds, radius, smoothness, bloom_b);
    }

    // 4b. Architectural Cylindrical Fluted Ribs (strictly clipped inside superellipse).
    let flutes = rib_count(bw, tokens);
    if flutes > 0 {
        let flute_w = bw / flutes as f32;
        let hi_alpha = tokens.flute_contrast * if light_theme { 0.95 } else { 0.65 };
        let lo_alpha = tokens.flute_contrast * if light_theme { 0.35 } else { 0.60 };
        for i in 0..flutes {
            let lx0 = i as f32 * flute_w;
            let lx1 = lx0 + flute_w;
            let rib_pad_y = squircle_vertical_inset(lx0, bw, radius)
                .max(squircle_vertical_inset(lx1, bw, radius));
            let rib_h = bh - rib_pad_y * 2.0;
            if rib_h <= 2.0 {
                continue;
            }
            let x = f32::from(bounds.origin.x) + lx0;
            let rib_bounds = Bounds {
                origin: Point {
                    x: px(x),
                    y: bounds.origin.y + px(rib_pad_y),
                },
                size: size(px(flute_w.max(1.0)), px(rib_h)),
            };
            // Each rib has a bright Fresnel ridge on the left & soft shadow trough on the right.
            let rib_grad = linear_gradient(
                90.0,
                linear_color_stop(rgb(0xffffff).opacity(hi_alpha), 0.0),
                linear_color_stop(rgba(0x00000000), 0.42),
            );
            paint_squircle_fill(window, rib_bounds, 0.0, 0.0, rib_grad);

            let trough_grad = linear_gradient(
                270.0,
                linear_color_stop(rgb(0x000000).opacity(lo_alpha), 0.0),
                linear_color_stop(rgba(0x00000000), 0.38),
            );
            paint_squircle_fill(window, rib_bounds, 0.0, 0.0, trough_grad);
        }
    }

    // 4c. Fine micro-crystal frost grain (signature of DewFrost & subtle on AtmosphericSmoke).
    if tokens.frost_grain > 0.05 {
        // Keep the grain isotropic across a tall card or a wide Dock.
        let side = px(bw.max(bh).max(768.0));
        let grain_bounds = Bounds {
            origin: bounds.origin,
            size: size(side, side),
        };
        let grain = crystal_grain(tokens.frost_grain > 0.50);
        let _ = paint_squircle_image(window, bounds, grain_bounds, radius, smoothness, grain);
    }

    // 4d. Thin-film Dichroic Interference sheen (smooth continuous hue wheel).
    if tokens.iridescence > 0.05 {
        let phase = (angle_deg / 360.0).rem_euclid(1.0);
        let (irid_a, irid_b) = smooth_iridescent_pair(phase);
        let strength = tokens.iridescence * (0.12 + 0.14 * prox);
        let film = linear_gradient(
            angle_deg + 24.0,
            linear_color_stop(irid_a.opacity(strength), 0.0),
            linear_color_stop(irid_b.opacity(strength * 0.65), 1.0),
        );
        paint_squircle_fill(window, bounds, radius, smoothness, film);
    }

    // 4e. Whisper-thin top optical sheen (never heavy brushed metal!).
    if !matte {
        let sheen_span = (13.0 / bh).clamp(0.015, 0.24);
        paint_squircle_fill(
            window,
            bounds,
            radius,
            smoothness,
            linear_gradient(
                180.0,
                linear_color_stop(rgb(0xffffff).opacity(sheen_a), 0.0),
                linear_color_stop(rgba(0xffffff00), sheen_span),
            ),
        );
    }

    // Give the single analytic edge a faint optical tint. Inset strokes
    // create a second silhouette, especially on short or translucent plates.
    let dispersion = tokens.dispersion.min(1.0) * (0.12 + 0.12 * prox);
    let edge = if light_theme {
        lerp_rgb_hex(0x1f2b39, 0x57497e, dispersion)
    } else {
        lerp_rgb_hex(0xd9e7f4, 0x66dcff, dispersion)
    };
    let hairline = 1.0 / window.scale_factor().max(1.0);
    paint_squircle_border(
        window,
        bounds,
        radius,
        smoothness,
        tokens.rim_width.min(hairline),
        edge.opacity(tokens.rim_alpha * if matte { 0.24 } else { 0.20 }),
    );
    if let Some(pose) = config.sample {
        let mut inset = SurfaceInset::sample(light_theme, pose.depth, pose.hover);
        inset.lift = pose.exposure();
        paint_surface_inset(window, bounds, radius, inset);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unbacked_swatches_share_an_opaque_reference_with_two_distinct_planes() {
        for light in [false, true] {
            let frame = sample_reference(light);
            assert!(Arc::ptr_eq(&frame.image, &sample_reference(light).image));
            assert!(!Arc::ptr_eq(&frame.image, &sample_reference(!light).image));
            let pixels = frame.image.as_bytes(0).unwrap();
            assert!(pixels.chunks_exact(4).all(|p| p[3] == 255));
            let ivory = &pixels[..4];
            let slate = &pixels[pixels.len() - 4..];
            assert!(ivory[2] > ivory[0] && slate[0] > slate[2]);
            let config = SurfaceMaterialConfig::new(SurfaceMaterial::DichroicOpal);
            let tokens = config.resolve(light);
            for depth in [0., 0.9, 1.] {
                assert_eq!(
                    fallback_alpha(config.with_sample(depth, 0.), tokens, true),
                    tokens.backdrop_tint_alpha
                );
            }
            assert!(fallback_alpha(config, tokens, true) > tokens.backdrop_tint_alpha);
        }
    }

    #[test]
    fn fallback_frost_is_stronger_than_grain_in_one_cached_layer() {
        let dense = crystal_grain(true);
        let fine = crystal_grain(false);
        assert!(Arc::ptr_eq(&dense, &crystal_grain(true)));
        let opacity = |image: &RenderImage| {
            image
                .as_bytes(0)
                .unwrap()
                .chunks_exact(4)
                .map(|c| c[3] as usize)
                .sum::<usize>()
        };
        assert!(opacity(&dense) > opacity(&fine) * 3 / 2);
    }

    #[test]
    fn reading_panels_keep_desktop_text_out_of_the_fallback_body() {
        for material in SurfaceMaterial::CHOICES {
            for light in [true, false] {
                let base = SurfaceMaterialConfig::new(material);
                let reader = base.with_readability(1.);
                let alpha = |c: SurfaceMaterialConfig, sampled| {
                    fallback_alpha(c, c.resolve(light), sampled)
                };
                assert!(alpha(reader, false) >= 254. / 255.);
                assert_eq!(alpha(reader.with_body_opacity(0.55), false), 0.55);
                assert_eq!(alpha(base, false), base.resolve(light).body_alpha);
                let swatch = reader.with_sample(0., 0.);
                assert_eq!(alpha(swatch, false), swatch.resolve(light).body_alpha);
                assert_eq!(alpha(reader, true), reader.resolve(light).body_alpha);
            }
        }
    }

    #[test]
    fn fallback_uses_safe_tints_for_content_but_preserves_the_canvas_and_mini() {
        let config = SurfaceMaterialConfig::new(SurfaceMaterial::PrismLiquid);
        for light in [false, true] {
            let alpha =
                |c: SurfaceMaterialConfig, sampled| fallback_alpha(c, c.resolve(light), sampled);
            assert!(alpha(config, true) >= 0.68);
            assert_eq!(alpha(config.with_body_opacity(0.55), false), 0.55);
            let canvas = config.with_opacity_scale(0.45);
            assert_eq!(
                alpha(canvas, true),
                canvas.resolve(light).backdrop_tint_alpha
            );
        }
    }

    #[test]
    fn opaque_text_panels_preserve_contrast_on_both_fallback_backgrounds() {
        for palette in [ControlPalette::DARK, ControlPalette::LIGHT] {
            for (alpha, intensity) in [
                (0.96, 0.26),
                (0.98, 0.28),
                (0.98, 0.22),
                (0.96, 1.),
                (0.98, 1.),
                (0., 1.),
            ] {
                for material in SurfaceMaterial::ALL {
                    let config = SurfaceMaterialConfig::new(material)
                        .with_optics_intensity(intensity);
                    let config = if alpha == 0. {
                        config.with_readability(1.)
                    } else {
                        config.with_body_opacity(alpha)
                    };
                    let (t, sheen) = fallback_finish(config, !palette.is_dark());
                    // Bound the composite using the worst ink-facing polarity
                    // at every decorative stop, even those on opposite edges.
                    let worst = rgb(if palette.is_dark() {
                        0xffffff
                    } else {
                        0x000000
                    });
                    let overlays = [
                        t.bloom_strength,
                        t.bloom_strength * 0.72,
                        t.flute_contrast,
                        if t.frost_grain > 0.05 { 4. / 255. } else { 0. },
                        t.iridescence * 0.26,
                        sheen,
                    ];
                    for sampled in [true, false] {
                        for desktop in [0x000000, 0xffffff] {
                            for stop in fallback_body(config, t, sampled, !palette.is_dark()) {
                                let composed = overlays
                                    .iter()
                                    .fold(rgb(desktop).blend(stop), |fill, &opacity| {
                                        fill.blend(worst.opacity(opacity))
                                    });
                                let fill = u32::from(composed) >> 8;
                                let ratio = forma_theme::contrast_ratio(palette.text_muted, fill);
                                assert!(
                                    ratio >= 4.5,
                                    "{material:?} dark={}, desktop={desktop}, alpha={alpha}, sampled={sampled}, ratio={ratio}",
                                    palette.is_dark()
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_live_frame_is_only_needed_on_visible_refractive_plates() {
        let valid = GlassBackdropFrame::from_rgba(&forma_gpu::BlurredBackdrop {
            width: 1,
            height: 1,
            stamp: 7,
            rgba: vec![1, 2, 3, 255],
        })
        .unwrap();
        let empty = GlassBackdropFrame {
            image: Arc::new(RenderImage::new(smallvec::smallvec![])),
            stamp: 7,
        };
        let area = Bounds::new(Point::default(), size(px(600.), px(500.)));
        let offscreen = Bounds::new(gpui::point(px(-600.), px(20.)), size(px(200.), px(88.)));
        assert!(sample_frame(SurfaceMaterial::PrismLiquid, area, area, Some(&valid)).is_some());
        assert!(sample_frame(SurfaceMaterial::DewFrost, area, area, Some(&empty)).is_none());
        assert!(
            sample_frame(
                SurfaceMaterial::AtmosphericSmoke,
                area,
                offscreen,
                Some(&valid)
            )
            .is_none()
        );
        assert!(sample_frame(SurfaceMaterial::CeramicMatte, area, area, Some(&valid)).is_none());
    }

    #[test]
    fn fallback_limits_ribs_on_collapsed_plates_and_skips_invisible_ones() {
        let cfg = SurfaceMaterialConfig::new(SurfaceMaterial::FlutedRibbed).with_flute_count(26);
        assert_eq!(rib_count(400., cfg.resolve(false)), 26);
        assert!(rib_count(32., cfg.resolve(true)) <= 5);
        assert_eq!(
            rib_count(400., cfg.with_optics_intensity(0.).resolve(true)),
            0
        );
    }

    #[test]
    fn incidence_is_continuous_through_the_center_and_returns_to_rest() {
        let plate = Bounds::new(gpui::point(px(100.), px(20.)), size(px(600.), px(60.)));
        let light = |x, y| incidence(plate, Some(gpui::point(px(x), px(y))));
        let rest = incidence(plate, None);
        assert_eq!(rest, light(700., 50.));
        assert_eq!(rest, light(400., 85.));
        assert_eq!(rest, light(f32::NAN, 35.));
        let a = light(399.9, 50.);
        let b = light(400.1, 50.);
        assert!((a.angle - b.angle).abs() < 0.1);
        assert!(a.proximity > 0.99);
        assert!(light(245., 50.).angle + 25. < light(555., 50.).angle);
    }

    #[test]
    fn an_unrelated_window_cannot_move_a_reflection() {
        let first = Bounds::new(gpui::point(px(72.), px(22.)), size(px(220.), px(340.)));
        let other = Bounds::new(Point::default(), size(px(760.), px(60.)));
        let cursor = Some(gpui::point(px(140.), px(90.)));
        let a = incidence(first, cursor);
        let b = incidence(other, Some(other.center()));
        assert_ne!(a, b);
        assert_eq!(incidence(first, cursor), a);
    }
}
