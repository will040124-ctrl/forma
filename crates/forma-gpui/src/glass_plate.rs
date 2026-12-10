use std::sync::Arc;

use crate::{paint_squircle_fill, paint_squircle_image, paint_squircle_shadow};
use forma_geometry::CONTINUOUS_RECT_SMOOTHNESS;
use forma_gpu::BlurredBackdrop;
use forma_material::GlassTier;
use forma_theme::ControlPalette;
use gpui::{
    Bounds, BoxShadow, Pixels, Point, RenderImage, Rgba, Window, linear_color_stop,
    linear_gradient, px, rgb, rgba,
};

/// One stage-sized Dual-Kawase blur shared by all live Optical Liquid Glass plates in a window.
#[derive(Clone)]
pub struct GlassBackdropFrame {
    pub image: Arc<RenderImage>,
    pub stamp: u64,
}

impl GlassBackdropFrame {
    pub fn from_rgba(frame: &BlurredBackdrop) -> Option<Self> {
        let len = (frame.width as usize)
            .checked_mul(frame.height as usize)?
            .checked_mul(4)?;
        if len == 0 || frame.rgba.len() != len {
            return None;
        }
        let mut bgra = frame.rgba.clone();
        for pixel in bgra.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        let image = image::RgbaImage::from_raw(frame.width, frame.height, bgra)?;
        let image = Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(
            image
        )]));
        Some(Self {
            image,
            stamp: frame.stamp,
        })
    }
}

/// Window-owned frame cache. Call `clear` with the owning window when its
/// backdrop is removed. Cloned frames are for paint consumers in that window.
#[derive(Default)]
pub struct GlassBackdropFeed {
    source: Option<Arc<BlurredBackdrop>>,
    frame: Option<GlassBackdropFrame>,
}

impl GlassBackdropFeed {
    pub fn frame(&self) -> Option<&GlassBackdropFrame> {
        self.frame.as_ref()
    }

    pub fn update(&mut self, source: Arc<BlurredBackdrop>, window: &mut Window) {
        if self
            .source
            .as_ref()
            .is_some_and(|old| Arc::ptr_eq(old, &source))
        {
            return;
        }
        let frame = GlassBackdropFrame::from_rgba(&source);
        self.clear(window);
        if frame.is_some() {
            self.source = Some(source);
            self.frame = frame;
        }
    }

    pub fn clear(&mut self, window: &mut Window) {
        if let Some(old) = self.frame.take() {
            let _ = window.drop_image(old.image);
        }
        self.source = None;
    }
}

/// Paint during GPUI's paint phase. The backdrop is mapped to the entire viewport.
pub fn paint_glass_plate(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    radius: f32,
    tier: GlassTier,
    palette: ControlPalette,
    backdrop: Option<&GlassBackdropFrame>,
) {
    let viewport = Bounds {
        origin: Point::default(),
        size: window.viewport_size(),
    };
    paint_glass_region_tinted(window, bounds, viewport, radius, tier, palette, backdrop, None);
}

/// Paint an Optical Liquid Glass plate with an optional subtle chromatic aura
/// wash (e.g. album palette light inside the center playback card).
pub fn paint_tinted_glass_plate(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    radius: f32,
    tier: GlassTier,
    palette: ControlPalette,
    backdrop: Option<&GlassBackdropFrame>,
    aura: Option<([u32; 3], f32)>,
) {
    let viewport = Bounds {
        origin: Point::default(),
        size: window.viewport_size(),
    };
    paint_glass_region_tinted(window, bounds, viewport, radius, tier, palette, backdrop, aura);
}

/// Align a live plate with a stage that occupies a specific window-space rectangle.
pub fn paint_glass_region(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    stage: Bounds<Pixels>,
    radius: f32,
    tier: GlassTier,
    palette: ControlPalette,
    backdrop: Option<&GlassBackdropFrame>,
) {
    paint_glass_region_tinted(window, bounds, stage, radius, tier, palette, backdrop, None);
}

fn paint_glass_region_tinted(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    stage: Bounds<Pixels>,
    radius: f32,
    tier: GlassTier,
    palette: ControlPalette,
    backdrop: Option<&GlassBackdropFrame>,
    aura: Option<([u32; 3], f32)>,
) {
    let bw = f32::from(bounds.size.width);
    let bh = f32::from(bounds.size.height);
    if bw <= 1.0 || bh <= 1.0 {
        return;
    }
    let smoothness = CONTINUOUS_RECT_SMOOTHNESS;
    let glass = palette.glass();
    let profile = tier.params();
    let is_dark = palette.is_dark();

    // 1. Two-tier physical drop shadows: crisp contact shadow + soft floating ambient shadow.
    if profile.samples_backdrop {
        let dock = tier == GlassTier::Dock;
        let base_shadow = rgba(palette.elevation().shadow);
        let contact = BoxShadow::new(
            px(0.0),
            px(if dock { 2.0 } else { 3.0 }),
            base_shadow.opacity(if dock { 0.48 } else { 0.54 }).into(),
        )
        .blur_radius(px(if dock { 6.0 } else { 10.0 }));
        let ambient = BoxShadow::new(
            px(0.0),
            px(if dock { 10.0 } else { 16.0 }),
            base_shadow.opacity(if dock { 0.68 } else { 0.78 }).into(),
        )
        .blur_radius(px(if dock { 28.0 } else { 38.0 }));
        paint_squircle_shadow(window, bounds, radius, smoothness, &[contact, ambient]);
    }

    // 2. Live Dual-Kawase blurred backdrop + curved-rim optical lens refraction band.
    let sampled = profile.samples_backdrop
        && backdrop.is_some_and(|frame| {
            let overlap = bounds.intersect(&stage);
            if overlap.size.width <= px(0.0) || overlap.size.height <= px(0.0) {
                return false;
            }
            let lip = match tier {
                GlassTier::Dock => 6.5,
                GlassTier::Card => 5.5,
                _ => 4.5,
            };
            if bw > lip * 4.0 && bh > lip * 4.0 {
                // Outer curved glass bezel: magnified & displaced sample creates
                // authentic Liquid Glass rim refraction where wallpaper lines bend.
                let cx = f32::from(bounds.origin.x) + bw * 0.5;
                let cy = f32::from(bounds.origin.y) + bh * 0.5;
                let refract_scale = match tier {
                    GlassTier::Dock => 1.085,
                    GlassTier::Card => 1.060,
                    _ => 1.048,
                };
                let sx = f32::from(stage.origin.x);
                let sy = f32::from(stage.origin.y);
                let sw = f32::from(stage.size.width);
                let sh = f32::from(stage.size.height);
                let refracted_stage = Bounds {
                    origin: Point {
                        x: px(cx + (sx - cx) * refract_scale),
                        y: px(cy + (sy - cy) * refract_scale - 3.0),
                    },
                    size: gpui::size(px(sw * refract_scale), px(sh * refract_scale)),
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
                    size: gpui::size(px(bw - lip * 2.0), px(bh - lip * 2.0)),
                };
                let inner_radius = (radius - lip).max(2.0);
                paint_squircle_image(
                    window,
                    inner_bounds,
                    stage,
                    inner_radius,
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

    // 3. Crystalline optical body fill: sheer & airy glass (never opaque brushed metal!).
    let mut tint = rgba(glass.plate_tint);
    if sampled {
        let crystal_alpha = match (tier, is_dark) {
            (GlassTier::UltraThin, false) => 0.16,
            (GlassTier::UltraThin, true) => 0.22,
            (GlassTier::Dock, false) => 0.24,
            (GlassTier::Dock, true) => 0.30,
            (GlassTier::Card, false) => 0.34,
            (GlassTier::Card, true) => 0.38,
            (GlassTier::Sheet, false) => 0.44,
            (GlassTier::Sheet, true) => 0.48,
            (GlassTier::Popover, false) => 0.56,
            (GlassTier::Popover, true) => 0.60,
        };
        tint.a = crystal_alpha;
        paint_squircle_fill(window, bounds, radius, smoothness, tint);
    } else {
        // Direct desktop-transparent Liquid Glass: let Windows live desktop /
        // Wallpaper Engine shine cleanly through sheer crystal glass instead of
        // painting a heavy opaque grey gradient.
        let sheer_a: f32 = match (tier, is_dark) {
            (GlassTier::UltraThin, false) => 0.22,
            (GlassTier::UltraThin, true) => 0.26,
            (GlassTier::Dock, false) => 0.30,
            (GlassTier::Dock, true) => 0.36,
            (GlassTier::Card, false) => 0.40,
            (GlassTier::Card, true) => 0.44,
            (GlassTier::Sheet, false) => 0.58,
            (GlassTier::Sheet, true) => 0.62,
            (GlassTier::Popover, false) => 0.72,
            (GlassTier::Popover, true) => 0.76,
        };
        let body = if is_dark {
            Rgba { r: 0.08, g: 0.10, b: 0.13, a: sheer_a }
        } else {
            Rgba { r: 0.99, g: 0.99, b: 1.00, a: sheer_a }
        };
        paint_squircle_fill(window, bounds, radius, smoothness, body);
    }

    // Optional whisper-soft album palette aura inside the glass body (for Play card).
    if let Some(([c0, c1, c2], strength)) = aura
        && strength > 0.005
    {
        let a_hi = if is_dark { 0.18 } else { 0.14 } * strength;
        let a_lo = if is_dark { 0.10 } else { 0.08 } * strength;
        let aura_grad = linear_gradient(
            142.0,
            linear_color_stop(rgb(c2).opacity(a_hi), 0.0),
            linear_color_stop(rgb(c0).opacity(a_lo), 1.0),
        );
        paint_squircle_fill(window, bounds, radius, smoothness, aura_grad);
        let accent_sweep = linear_gradient(
            235.0,
            linear_color_stop(rgb(c1).opacity(a_lo * 0.75), 0.0),
            linear_color_stop(rgb(c1).opacity(0.0), 0.72),
        );
        paint_squircle_fill(window, bounds, radius, smoothness, accent_sweep);
    }

    // 4. Delicate top glass sheen (kept whisper-thin so it reads as clear crystal,
    //    NEVER as a bright-top/dark-middle metallic cylinder!).
    let clear_white = Rgba {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 0.0,
    };
    let crown_hi = Rgba {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: if is_dark {
            (0.08 * profile.rim_gain).min(0.12)
        } else {
            (0.20 * profile.rim_gain).min(0.26)
        },
    };
    paint_squircle_fill(
        window,
        bounds,
        radius,
        smoothness,
        linear_gradient(
            180.0,
            linear_color_stop(crown_hi, 0.0),
            linear_color_stop(clear_white, 0.16),
        ),
    );

    // Clean borderless superellipse edge (no harsh white rim stroke).
    let _ = (bw, bh);
}
