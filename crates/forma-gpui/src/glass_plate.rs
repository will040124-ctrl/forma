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
        let (near_y, near_blur, near_alpha, far_y, far_blur, far_alpha) = match tier {
            GlassTier::Dock => (2., 6., 0.48, 10., 28., 0.68),
            GlassTier::Popover => (1.5, 4., 0.58, 7., 19., 0.62),
            _ => (3., 10., 0.54, 16., 38., 0.78),
        };
        let base_shadow = rgba(palette.elevation().shadow);
        let contact = BoxShadow::new(px(0.), px(near_y), base_shadow.opacity(near_alpha).into())
            .blur_radius(px(near_blur));
        let ambient = BoxShadow::new(px(0.), px(far_y), base_shadow.opacity(far_alpha).into())
            .blur_radius(px(far_blur));
        paint_squircle_shadow(window, bounds, radius, smoothness, &[contact, ambient]);
    }

    // A single mapping keeps the backdrop continuous all the way to the edge.
    let sampled = profile.samples_backdrop
        && backdrop.is_some_and(|frame| {
            let (scale, max_shift) = match tier {
                GlassTier::Dock => (1.085, 6.5),
                GlassTier::Card => (1.060, 5.5),
                _ => (1.048, 4.5),
            };
            paint_refracted_backdrop(window, bounds, stage, radius, frame, scale, max_shift)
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
    } else if tier == GlassTier::Popover {
        // Without a sampled backdrop there is no blur to suppress lettering
        // below a popup. A diffusing inner layer leaves a narrow clear bevel.
        let lip = 1.4_f32.min(bw.min(bh) * 0.2);
        paint_squircle_fill(
            window,
            bounds,
            radius,
            smoothness,
            linear_gradient(
                150.,
                linear_color_stop(rgb(palette.card).opacity(0.90), 0.),
                linear_color_stop(rgb(palette.text).opacity(if is_dark { 0.10 } else { 0.16 }), 1.),
            ),
        );
        paint_squircle_fill(
            window,
            bounds.inset(px(lip)),
            (radius - lip).max(0.),
            smoothness,
            linear_gradient(
                154.,
                linear_color_stop(rgb(palette.surface).opacity(0.989), 0.),
                linear_color_stop(rgb(palette.canvas).opacity(0.989), 1.),
            ),
        );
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
            (GlassTier::Popover, _) => unreachable!("diffused popover handled above"),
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
}

/// Bound the displacement at the long edge so a wide dock stays aligned with
/// the wallpaper. The point under the center of the plate never moves.
fn refracted_stage(
    bounds: Bounds<Pixels>,
    stage: Bounds<Pixels>,
    scale: f32,
    max_shift: f32,
) -> Bounds<Pixels> {
    let half_span = f32::from(bounds.size.width.max(bounds.size.height)) * 0.5;
    let zoom = (scale - 1.0).clamp(0.0, max_shift.max(0.0) / half_span.max(1.0));
    let center = bounds.center();
    Bounds {
        origin: Point {
            x: stage.origin.x + (stage.origin.x - center.x) * zoom,
            y: stage.origin.y + (stage.origin.y - center.y) * zoom,
        },
        size: gpui::size(
            stage.size.width * (1.0 + zoom),
            stage.size.height * (1.0 + zoom),
        ),
    }
}

pub(crate) fn paint_refracted_backdrop(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    stage: Bounds<Pixels>,
    radius: f32,
    frame: &GlassBackdropFrame,
    scale: f32,
    max_shift: f32,
) -> bool {
    let overlap = bounds.intersect(&stage);
    if overlap.size.width <= px(0.0) || overlap.size.height <= px(0.0) {
        return false;
    }
    paint_squircle_image(
        window,
        bounds,
        refracted_stage(bounds, stage, scale, max_shift),
        radius,
        CONTINUOUS_RECT_SMOOTHNESS,
        frame.image.clone(),
    )
    .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size};

    #[test]
    fn dock_refraction_preserves_center_and_limits_displacement() {
        let dock = Bounds::new(point(px(120.), px(700.)), size(px(920.), px(76.)));
        let stage = Bounds::new(point(px(-10.), px(22.)), size(px(1200.), px(800.)));
        let mapped = refracted_stage(dock, stage, 1.132, 12.);
        let zoom = f32::from(mapped.size.width) / f32::from(stage.size.width);
        let center = dock.center();
        for (a, b, c) in [
            (stage.origin.x, mapped.origin.x, center.x),
            (stage.origin.y, mapped.origin.y, center.y),
        ] {
            assert!((f32::from(b + (c - a) * zoom - c)).abs() < 0.001);
        }
        assert!((1.0..1.132).contains(&zoom));
        assert!((zoom - 1.) * 460. <= 12.001);
        assert_eq!(refracted_stage(dock, stage, 1., 12.), stage);
    }
}
