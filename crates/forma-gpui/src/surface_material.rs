//! GPU-accelerated renderer for Forma's 6 physical optical material families
//! (`AtmosphericSmoke`, `PrismLiquid`, `FlutedRibbed`, `DewFrost`, `DichroicOpal`,
//! `CeramicMatte`). Works seamlessly both with a live `GlassBackdropFrame` and
//! over a transparent Windows desktop.

use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use crate::{
    GlassBackdropFrame, paint_squircle_border, paint_squircle_fill, paint_squircle_image, paint_squircle_shadow,
    squircle_inner_stroke_path,
};
use forma_geometry::CONTINUOUS_RECT_SMOOTHNESS;
use forma_material::{SurfaceMaterial, SurfaceMaterialConfig};
use forma_theme::ControlPalette;
use gpui::{
    Bounds, BoxShadow, Corners, Pixels, Point, RenderImage, Rgba, Window, linear_color_stop,
    linear_gradient, px, rgb, rgba, size,
};

fn crystal_grain() -> Arc<RenderImage> {
    static GRAIN: OnceLock<Arc<RenderImage>> = OnceLock::new();
    GRAIN
        .get_or_init(|| {
            let mut seed = 0x5a3d_91c7u32;
            let pixels = image::RgbaImage::from_fn(768, 768, |_, _| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let v = if seed & 1 == 0 { 0 } else { 255 };
                let a = ((seed >> 9) % 5) as u8;
                image::Rgba([v, v, v, a])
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

#[derive(Clone, Copy)]
struct SmoothCursorState {
    x: f32,
    y: f32,
    last: Instant,
}

/// Smooths the global window cursor position with a 200ms exponential damper
/// so card/panel optical reflections glide seamlessly even during spring morphs
/// with zero per-rect map key thrashing.
fn smooth_cursor_position(raw_x: f32, raw_y: f32, window: &mut Window) -> (f32, f32) {
    static CURSOR: OnceLock<Mutex<Option<SmoothCursorState>>> = OnceLock::new();
    let slot = CURSOR.get_or_init(|| Mutex::new(None));
    let now = Instant::now();
    let (sx, sy, settling) = if let Ok(mut guard) = slot.lock() {
        let state = guard.get_or_insert(SmoothCursorState {
            x: raw_x,
            y: raw_y,
            last: now,
        });
        let dt = now.duration_since(state.last).as_secs_f32().clamp(0.0, 0.08);
        state.last = now;
        let alpha = if dt <= 0.0005 {
            0.0
        } else {
            1.0 - (-dt / 0.20).exp()
        };
        state.x += (raw_x - state.x) * alpha;
        state.y += (raw_y - state.y) * alpha;
        let dist = (raw_x - state.x).hypot(raw_y - state.y);
        (state.x, state.y, dist > 0.75)
    } else {
        (raw_x, raw_y, false)
    };
    if settling {
        window.request_animation_frame();
    }
    (sx, sy)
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
pub fn paint_surface_shadow(window: &mut Window, bounds: Bounds<Pixels>, radius: f32, config: SurfaceMaterialConfig, palette: ControlPalette) {
    let strength = config.resolve(!palette.is_dark()).shadow_strength;
    if strength <= 0.01 {
        return;
    }
    let base = rgba(palette.elevation().shadow);
    let contact = BoxShadow::new(px(0.0), px(2.0), base.opacity(0.58 * strength).into()).blur_radius(px(5.0));
    let ambient = BoxShadow::new(px(0.0), px(7.0), base.opacity(0.53 * strength).into()).blur_radius(px(14.0));
    paint_squircle_shadow(window, bounds, radius, CONTINUOUS_RECT_SMOOTHNESS, &[contact, ambient]);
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
    let smoothness = CONTINUOUS_RECT_SMOOTHNESS;
    let light_theme = !palette.is_dark();
    let tokens = config.resolve(light_theme);
    paint_surface_shadow(window, bounds, radius, config, palette);

    // 2. Live backdrop sampling (skipped for opaque CeramicMatte).
    let sampled = tokens.refract_scale > 1.0
        && backdrop.is_some_and(|frame| {
            let overlap = bounds.intersect(&stage);
            if overlap.size.width <= px(0.0) || overlap.size.height <= px(0.0) {
                return false;
            }
            if config.material == SurfaceMaterial::FlutedRibbed && tokens.flute_count > 0 {
                // Ribbed vertical lens sampling: render base backdrop + per-flute shifted strips.
                let ok = paint_squircle_image(
                    window,
                    bounds,
                    stage,
                    radius,
                    smoothness,
                    frame.image.clone(),
                )
                .is_ok();
                if ok && bw > 40.0 {
                    let flutes = tokens.flute_count.clamp(6, 48) as usize;
                    let flute_w = bw / flutes as f32;
                    let sx = f32::from(stage.origin.x);
                    let sy = f32::from(stage.origin.y);
                    let sw = f32::from(stage.size.width);
                    let sh = f32::from(stage.size.height);
                    for i in 0..flutes {
                        let lx0 = i as f32 * flute_w;
                        let lx1 = lx0 + flute_w;
                        let inset = squircle_vertical_inset(lx0, bw, radius)
                            .max(squircle_vertical_inset(lx1, bw, radius));
                        let h_avail = bh - inset * 2.0;
                        if h_avail <= 2.0 {
                            continue;
                        }
                        let fx = f32::from(bounds.origin.x) + lx0;
                        let strip = Bounds {
                            origin: Point {
                                x: px(fx),
                                y: bounds.origin.y + px(inset),
                            },
                            size: size(px(flute_w.max(1.0)), px(h_avail)),
                        };
                        let shift = if i % 2 == 0 { 6.0 } else { -6.0 } * (tokens.refract_scale - 1.0) * 18.0;
                        let refracted = Bounds {
                            origin: Point {
                                x: px(sx + shift),
                                y: px(sy),
                            },
                            size: size(px(sw), px(sh)),
                        };
                        let _ = window.paint_image(
                            strip,
                            refracted,
                            Corners::default(),
                            frame.image.clone(),
                            0,
                            false,
                        );
                    }
                }
                return ok;
            }
            let lip = tokens.rim_lip;
            if lip > 0.5 && bw > lip * 4.0 && bh > lip * 4.0 {
                let cx = f32::from(bounds.origin.x) + bw * 0.5;
                let cy = f32::from(bounds.origin.y) + bh * 0.5;
                let sx = f32::from(stage.origin.x);
                let sy = f32::from(stage.origin.y);
                let sw = f32::from(stage.size.width);
                let sh = f32::from(stage.size.height);
                let refracted_stage = Bounds {
                    origin: Point {
                        x: px(cx + (sx - cx) * tokens.refract_scale),
                        y: px(cy + (sy - cy) * tokens.refract_scale - 2.5),
                    },
                    size: size(px(sw * tokens.refract_scale), px(sh * tokens.refract_scale)),
                };
                let _ = paint_squircle_image(
                    window,
                    bounds,
                    refracted_stage,
                    radius,
                    smoothness,
                    frame.image.clone(),
                );
                let inner_bounds = Bounds {
                    origin: Point {
                        x: bounds.origin.x + px(lip),
                        y: bounds.origin.y + px(lip),
                    },
                    size: size(px(bw - lip * 2.0), px(bh - lip * 2.0)),
                };
                paint_squircle_image(
                    window,
                    inner_bounds,
                    stage,
                    (radius - lip).max(2.0),
                    smoothness,
                    frame.image.clone(),
                )
                .is_ok()
            } else {
                paint_squircle_image(
                    window,
                    bounds,
                    stage,
                    radius,
                    smoothness,
                    frame.image.clone(),
                )
                .is_ok()
            }
        });

    // 3. Base optical body fill.
    let body_alpha = if sampled {
        tokens.backdrop_tint_alpha
    } else {
        tokens.body_alpha
    };
    let base = rgb(tokens.body_rgb).opacity(body_alpha);
    let matte = config.material == SurfaceMaterial::CeramicMatte;
    let lift = if matte { 0.085 } else { 0.035 };
    let shade = if matte { 0.135 } else if light_theme { 0.055 } else { 0.075 };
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
    paint_squircle_fill(
        window, bounds, radius, smoothness,
        linear_gradient(180.0, linear_color_stop(top, 0.0), linear_color_stop(bottom, 1.0)),
    );

    // 4. Material-specific physical optical phenomena (temporally damped for silky glide).
    let mouse = window.mouse_position();
    let raw_mx = f32::from(mouse.x);
    let raw_my = f32::from(mouse.y);
    let cx = f32::from(bounds.origin.x) + bw * 0.5;
    let cy = f32::from(bounds.origin.y) + bh * 0.5;
    let pointer_valid = (tokens.iridescence > 0.05 || tokens.dispersion > 0.05)
        && raw_mx.is_finite() && raw_my.is_finite() && raw_mx > -200.0 && raw_my > -200.0;
    let (dx, dy) = if pointer_valid {
        let (smx, smy) = smooth_cursor_position(raw_mx, raw_my, window);
        (smx - cx, smy - cy)
    } else {
        (-bw * 0.25, -bh * 0.25)
    };
    let dist_norm = if pointer_valid {
        dx.hypot(dy) / (bw.max(bh) * 0.90).max(1.0)
    } else {
        1.2
    };
    let prox = (1.0 - dist_norm / 1.65).clamp(0.0, 1.0).powf(1.55);
    let angle_deg = dy.atan2(dx).to_degrees() + 90.0;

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
    if config.material == SurfaceMaterial::FlutedRibbed && tokens.flute_count > 0 {
        let flutes = tokens.flute_count.clamp(6, 48) as usize;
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
        let grain = crystal_grain();
        let passes = if tokens.frost_grain > 0.50 { 2 } else { 1 };
        for _ in 0..passes {
            let _ = paint_squircle_image(
                window, bounds, grain_bounds, radius, smoothness, grain.clone(),
            );
        }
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
        let sheen_a = if light_theme { 0.13 } else { 0.075 };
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

    if config.material == SurfaceMaterial::PrismLiquid && tokens.dispersion > 0.05 {
        // Light bends around the perimeter; the warm underside anchors the glass.
        let width = (bw.min(bh) * 0.065).clamp(2.0, 7.0);
        if let Some(lip) = squircle_inner_stroke_path(bounds, radius, smoothness, width) {
            let facing = (angle_deg + 22.0).rem_euclid(360.0);
            let brightness = (0.35 + prox * 0.20) * tokens.dispersion.min(1.0);
            window.paint_path(lip, linear_gradient(
                facing,
                linear_color_stop(rgb(0xe4faff).opacity(brightness), 0.0),
                linear_color_stop(rgb(0x57497e).opacity(brightness * 0.42), 1.0),
            ));
        }
    } else if tokens.dispersion > 0.05 && bw > 14.0 && bh > 14.0 {
        let disp_alpha = (tokens.dispersion * (0.28 + 0.24 * prox)).min(0.55);
        let cyan_bounds = Bounds {
            origin: Point {
                x: bounds.origin.x + px(1.0),
                y: bounds.origin.y + px(0.5),
            },
            size: size(px(bw - 2.0), px(bh - 1.5)),
        };
        paint_squircle_border(
            window,
            cyan_bounds,
            (radius - 1.0).max(1.0),
            smoothness,
            1.1,
            rgb(0x66dcff).opacity(disp_alpha),
        );
        let rose_bounds = Bounds {
            origin: Point {
                x: bounds.origin.x + px(1.5),
                y: bounds.origin.y + px(1.5),
            },
            size: size(px(bw - 3.0), px(bh - 3.0)),
        };
        paint_squircle_border(
            window,
            rose_bounds,
            (radius - 1.5).max(1.0),
            smoothness,
            1.0,
            rgb(0xff92d0).opacity(disp_alpha * 0.78),
        );
    }

    // Keep the bevel within the same analytic superellipse as the material body.
    let edge = if light_theme { rgb(0x1f2b39) } else { rgb(0xd9e7f4) };
    paint_squircle_border(
        window, bounds, radius, smoothness, tokens.rim_width.min(1.0),
        edge.opacity(tokens.rim_alpha * if matte { 0.24 } else { 0.20 }),
    );
}
