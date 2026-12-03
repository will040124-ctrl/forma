use std::sync::Arc;

use forma_geometry::superellipse_points;
use forma_theme::ControlMetrics;
use gpui::{
    AnyElement, Div, ElementId, IntoElement, ObjectFit, RenderImage, Stateful, div, img, point,
    prelude::*, px, rgb,
};

pub type Clip = crate::layout_primitives::ViewportBox;

/// Superellipse fill primitive. Shape is geometry, not a decoration: the same
/// exponent drives both the outline and the sampled material mask.
pub struct Shape {
    width: f32,
    height: f32,
    exponent: f32,
    color: u32,
}

impl Shape {
    pub fn new(width: f32, height: f32, exponent: f32, color: u32) -> Self {
        Self {
            width: width.max(1.0),
            height: height.max(1.0),
            exponent: exponent.clamp(1.0, 16.0),
            color,
        }
    }

    pub fn into_element(self) -> Div {
        let width = self.width;
        let height = self.height;
        let exponent = self.exponent;
        let color = self.color;
        div().w(px(width)).h(px(height)).child(
            gpui::canvas(
                move |bounds, _, _| bounds,
                move |_outer, bounds, window, _| {
                    let ox = f32::from(bounds.origin.x);
                    let oy = f32::from(bounds.origin.y);
                    let w = f32::from(bounds.size.width);
                    let h = f32::from(bounds.size.height);
                    let points = superellipse_points(
                        (ox + w * 0.5, oy + h * 0.5),
                        (w * 0.5, h * 0.5),
                        exponent,
                        128,
                    );
                    let mut path = gpui::PathBuilder::fill();
                    path.add_polygon(
                        &points
                            .iter()
                            .map(|&(x, y)| point(px(x), px(y)))
                            .collect::<Vec<_>>(),
                        true,
                    );
                    if let Ok(path) = path.build() {
                        window.paint_path(path, rgb(color));
                    }
                },
            )
            .size_full(),
        )
    }
}

/// Superellipse outline that matches a material mask's geometry.
pub struct ShapeOutline {
    width: f32,
    height: f32,
    exponent: f32,
    color: u32,
    thickness: f32,
}

impl ShapeOutline {
    pub fn new(width: f32, height: f32, exponent: f32, color: u32, thickness: f32) -> Self {
        Self {
            width: width.max(1.0),
            height: height.max(1.0),
            exponent: exponent.clamp(1.0, 16.0),
            color,
            thickness: thickness.max(0.5),
        }
    }

    pub fn into_element(self) -> Div {
        let width = self.width;
        let height = self.height;
        let exponent = self.exponent;
        let color = self.color;
        let thickness = self.thickness;
        div().w(px(width)).h(px(height)).child(
            gpui::canvas(
                move |bounds, _, _| bounds,
                move |_outer, bounds, window, _| {
                    let ox = f32::from(bounds.origin.x);
                    let oy = f32::from(bounds.origin.y);
                    let w = f32::from(bounds.size.width);
                    let h = f32::from(bounds.size.height);
                    let center = (ox + w * 0.5, oy + h * 0.5);
                    let outer = superellipse_points(
                        center,
                        (w * 0.5, h * 0.5),
                        exponent,
                        128,
                    );
                    let inner = superellipse_points(
                        center,
                        ((w * 0.5 - thickness).max(0.5), (h * 0.5 - thickness).max(0.5)),
                        exponent,
                        128,
                    );
                    let mut path = gpui::PathBuilder::fill();
                    path.add_polygon(
                        &outer
                            .iter()
                            .map(|&(x, y)| point(px(x), px(y)))
                            .collect::<Vec<_>>(),
                        true,
                    );
                    path.add_polygon(
                        &inner
                            .iter()
                            .rev()
                            .map(|&(x, y)| point(px(x), px(y)))
                            .collect::<Vec<_>>(),
                        true,
                    );
                    if let Ok(path) = path.build() {
                        window.paint_path(path, rgb(color));
                    }
                },
            )
            .size_full(),
        )
    }
}

/// Static GPU image primitive with explicit fit.
pub struct Image {
    image: Arc<RenderImage>,
    width: f32,
    height: f32,
    fit: ObjectFit,
    corner_radius: f32,
    fixed_size: bool,
}

impl Image {
    pub fn new(image: Arc<RenderImage>, width: f32, height: f32) -> Self {
        Self {
            image,
            width: width.max(1.0),
            height: height.max(1.0),
            fit: ObjectFit::Cover,
            corner_radius: 0.0,
            fixed_size: false,
        }
    }

    pub fn fit(mut self, fit: ObjectFit) -> Self {
        self.fit = fit;
        self
    }

    /// Applies rounded clipping at the displayed size.
    pub fn with_corner_radius(mut self, radius: f32) -> Self {
        self.corner_radius = radius.max(0.0);
        self
    }

    /// Keeps explicit display dimensions even in a compressed flex slot.
    pub fn fixed_size(mut self) -> Self {
        self.fixed_size = true;
        self
    }

    pub fn into_element(self) -> impl IntoElement {
        img(self.image)
            .w(px(self.width))
            .h(px(self.height))
            .rounded(px(self.corner_radius))
            .object_fit(self.fit)
            .when(self.fixed_size, |image| {
                image.flex_none().min_w(px(self.width)).min_h(px(self.height))
            })
    }
}

/// Corner radius proportional to the shorter side, matching how cover art is
/// rounded across the library.
pub fn corner_radius_for(width: usize, height: usize, ratio: f32) -> usize {
    let short = width.min(height) as f32;
    ((short * ratio.clamp(0.0, 0.5)).round().max(2.0)) as usize
}

/// GPUI's content mask is rect-only, so a rounded image must carry its own
/// alpha. Bakes the four corners into a 4-byte-per-pixel buffer; only the alpha
/// channel is written, so RGBA and BGRA both work. Call this once before
/// building the `RenderImage`, not per frame.
pub fn round_alpha_corners(pixels: &mut [u8], width: usize, height: usize, radius: usize) {
    if width == 0 || height == 0 || pixels.len() < width * height * 4 {
        return;
    }
    let r = radius.min(width / 2).min(height / 2) as i64;
    if r == 0 {
        return;
    }
    let limit = r * r;
    for y in 0..r {
        for x in 0..r {
            let dx = r - x;
            let dy = r - y;
            if dx * dx + dy * dy <= limit {
                continue;
            }
            for &(px_x, px_y) in &[
                (x as usize, y as usize),
                (width - 1 - x as usize, y as usize),
                (x as usize, height - 1 - y as usize),
                (width - 1 - x as usize, height - 1 - y as usize),
            ] {
                pixels[(px_y * width + px_x) * 4 + 3] = 0;
            }
        }
    }
}

/// Translation/clip container. Arbitrary matrices are intentionally not
/// exposed by GPUI; this primitive covers the layout-level transform.
pub struct Node {
    id: ElementId,
    width: f32,
    height: f32,
    offset: (f32, f32),
    opacity: f32,
    clip: bool,
    padding: f32,
    children: Vec<AnyElement>,
}

impl Node {
    pub fn new(id: ElementId, width: f32, height: f32) -> Self {
        Self {
            id,
            width: width.max(1.0),
            height: height.max(1.0),
            offset: (0.0, 0.0),
            opacity: 1.0,
            clip: true,
            padding: 0.0,
            children: Vec::new(),
        }
    }

    pub fn offset(mut self, x: f32, y: f32) -> Self {
        self.offset = (x, y);
        self
    }

    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity.clamp(0.0, 1.0);
        self
    }

    pub fn clip(mut self, clip: bool) -> Self {
        self.clip = clip;
        self
    }

    pub fn padding(mut self, padding: f32) -> Self {
        self.padding = padding.max(0.0);
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }

    pub fn into_element(self) -> Stateful<Div> {
        let metrics = ControlMetrics::DEFAULT;
        let mut root = div()
            .id(self.id)
            .relative()
            .w(px(self.width))
            .h(px(self.height))
            .opacity(self.opacity)
            .rounded(px(metrics.card_radius));
        if self.clip {
            root = root.overflow_hidden();
        }
        let mut content = div()
            .relative()
            .left(px(self.offset.0))
            .top(px(self.offset.1))
            .p(px(self.padding))
            .flex()
            .flex_col();
        for child in self.children {
            content = content.child(child);
        }
        root.child(content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(width: usize, height: usize) -> Vec<u8> {
        vec![255u8; width * height * 4]
    }

    fn alpha_at(pixels: &[u8], width: usize, x: usize, y: usize) -> u8 {
        pixels[(y * width + x) * 4 + 3]
    }

    #[test]
    fn clears_all_four_corners_and_keeps_the_center() {
        let (w, h) = (32, 32);
        let mut pixels = solid(w, h);
        round_alpha_corners(&mut pixels, w, h, 8);
        assert_eq!(alpha_at(&pixels, w, 0, 0), 0);
        assert_eq!(alpha_at(&pixels, w, w - 1, 0), 0);
        assert_eq!(alpha_at(&pixels, w, 0, h - 1), 0);
        assert_eq!(alpha_at(&pixels, w, w - 1, h - 1), 0);
        assert_eq!(alpha_at(&pixels, w, w / 2, h / 2), 255);
    }

    #[test]
    fn leaves_color_channels_untouched() {
        let (w, h) = (16, 16);
        let mut pixels: Vec<u8> = (0..w * h * 4).map(|i| (i % 251) as u8).collect();
        let before = pixels.clone();
        round_alpha_corners(&mut pixels, w, h, 4);
        for i in 0..pixels.len() {
            if i % 4 != 3 {
                assert_eq!(pixels[i], before[i], "channel {i} was modified");
            }
        }
    }

    #[test]
    fn radius_is_clamped_to_half_the_shorter_side() {
        let (w, h) = (10, 40);
        let mut pixels = solid(w, h);
        round_alpha_corners(&mut pixels, w, h, 999);
        // Mid-row pixels survive: the radius never exceeds width / 2.
        assert_eq!(alpha_at(&pixels, w, w / 2, h / 2), 255);
    }

    #[test]
    fn tiny_covers_do_not_index_out_of_bounds() {
        // A forced minimum radius without clamping used to panic here.
        for &(w, h) in &[(1usize, 1usize), (2, 2), (3, 1), (1, 5)] {
            let mut pixels = solid(w, h);
            let radius = corner_radius_for(w, h, 0.09);
            round_alpha_corners(&mut pixels, w, h, radius);
            assert_eq!(pixels.len(), w * h * 4);
        }
    }

    #[test]
    fn zero_radius_and_short_buffers_are_no_ops() {
        let mut pixels = solid(8, 8);
        let before = pixels.clone();
        round_alpha_corners(&mut pixels, 8, 8, 0);
        assert_eq!(pixels, before);
        let mut short = vec![255u8; 8];
        round_alpha_corners(&mut short, 8, 8, 4);
        assert_eq!(short, vec![255u8; 8]);
    }

    #[test]
    fn proportional_radius_matches_cover_convention() {
        assert_eq!(corner_radius_for(300, 300, 0.09), 27);
        assert_eq!(corner_radius_for(4, 4, 0.09), 2);
    }
}
