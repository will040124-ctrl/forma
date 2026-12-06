use std::sync::{Arc, OnceLock};

use crate::{paint_squircle_image, squircle_fill_path, squircle_inner_stroke_path};
use forma_geometry::CONTINUOUS_RECT_SMOOTHNESS;
use forma_gpu::BlurredBackdrop;
use forma_material::GlassTier;
use forma_theme::ControlPalette;
use gpui::{
    Bounds, BoxShadow, Corners, Pixels, Point, RenderImage, Window, linear_color_stop,
    linear_gradient, px, rgba,
};

fn frost_grain() -> Arc<RenderImage> {
    static GRAIN: OnceLock<Arc<RenderImage>> = OnceLock::new();
    GRAIN
        .get_or_init(|| {
            let mut seed = 0x2c4f_b9a1u32;
            let pixels = image::RgbaImage::from_fn(128, 128, |_, _| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let luminance = if seed & 1 == 0 { 0 } else { 255 };
                image::Rgba([luminance, luminance, luminance, ((seed >> 8) % 9) as u8])
            });
            Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(
                pixels
            )]))
        })
        .clone()
}

/// One stage-sized blur shared by all live glass plates in a window.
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
    paint_glass_region(window, bounds, viewport, radius, tier, palette, backdrop);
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
    let smoothness = CONTINUOUS_RECT_SMOOTHNESS;
    let Some(surface) = squircle_fill_path(bounds, radius, smoothness) else {
        return;
    };
    let glass = palette.glass();
    let profile = tier.params();
    let corners = Corners::all(px(radius.max(0.0)));
    if profile.samples_backdrop {
        let dock = tier == GlassTier::Dock;
        let shadow = rgba(palette.elevation().shadow).opacity(if dock { 0.68 } else { 1.0 });
        let shadow = BoxShadow::new(px(0.0), px(if dock { 4.0 } else { 6.0 }), shadow.into())
            .blur_radius(px(if dock { 16.0 } else { 20.0 }));
        window.paint_drop_shadows(bounds, corners, &[shadow]);
    }

    // GPUI computes the atlas sub-rectangle from bounds relative to stage, so
    // every plate uses the same image and stays aligned as it moves.
    let sampled = profile.samples_backdrop
        && backdrop.is_some_and(|frame| {
            let overlap = bounds.intersect(&stage);
            overlap.size.width > px(0.0)
                && overlap.size.height > px(0.0)
                && paint_squircle_image(
                    window,
                    bounds,
                    stage,
                    radius,
                    smoothness,
                    frame.image.clone(),
                )
                .is_ok()
        });

    let mut tint = rgba(glass.plate_tint);
    tint.a = tint.a.max(profile.min_tint_alpha);
    if sampled {
        window.paint_path(surface.clone(), tint);
    }
    let mut rim = rgba(glass.plate_rim);
    rim.a = (rim.a * profile.rim_gain).min(1.0);
    let (top, bottom) = if sampled {
        (rim.opacity(0.15), rim.opacity(0.0))
    } else {
        let fog = rgba((glass.plate_tint & 0xffffff00) | 0xff);
        let bright = (0.07 * profile.rim_gain).min(1.0);
        let top = gpui::Rgba {
            r: fog.r + (1.0 - fog.r) * bright,
            g: fog.g + (1.0 - fog.g) * bright,
            b: fog.b + (1.0 - fog.b) * bright,
            a: (tint.a + 0.13).min(1.0),
        };
        (top, fog.opacity((tint.a + 0.06).min(1.0)))
    };
    let sheen = linear_gradient(
        180.0,
        linear_color_stop(top, 0.0),
        linear_color_stop(bottom, 1.0),
    );
    window.paint_path(surface, sheen);
    if !sampled && profile.samples_backdrop && tier != GlassTier::Dock {
        let _ = paint_squircle_image(window, bounds, bounds, radius, smoothness, frost_grain());
    }
    if let Some(edge) = squircle_inner_stroke_path(bounds, radius, smoothness, 1.0) {
        window.paint_path(edge, rim);
    }

    let mouse = window.mouse_position();
    let mx = f32::from(mouse.x);
    let my = f32::from(mouse.y);
    let bw = f32::from(bounds.size.width).max(1.0);
    let bh = f32::from(bounds.size.height).max(1.0);
    if mx.is_finite() && my.is_finite() && mx > -200.0 && my > -200.0 {
        let cx = f32::from(bounds.origin.x) + bw * 0.5;
        let cy = f32::from(bounds.origin.y) + bh * 0.5;
        let dx = mx - cx;
        let dy = my - cy;
        let dist_norm = dx.hypot(dy) / (bw.max(bh) * 0.85).max(1.0);
        if dist_norm < 1.65
            && let Some(spec_edge) = squircle_inner_stroke_path(bounds, radius, smoothness, 1.25)
        {
            let prox = (1.0 - dist_norm / 1.65).powi(2).clamp(0.0, 1.0);
            let angle_deg = dy.atan2(dx).to_degrees() + 90.0;
            let spec_hi = gpui::Rgba {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: (0.42 * prox * profile.rim_gain).min(0.65),
            };
            let spec_lo = gpui::Rgba {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.0,
            };
            let spec = linear_gradient(
                angle_deg,
                linear_color_stop(spec_hi, 0.0),
                linear_color_stop(spec_lo, 0.62),
            );
            window.paint_path(spec_edge, spec);
        }
    }
}
