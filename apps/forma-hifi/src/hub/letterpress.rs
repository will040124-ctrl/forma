//! The calendar card draws its two numerals directly on the glass.
use super::*;
use gpui::{TextAlign, TextRun, point};

pub(super) fn date(
    w: &mut Window,
    cx: &mut gpui::App,
    text: &str,
    center: [f32; 2],
    extent: f32,
    ink: u32,
) {
    #[cfg(windows)]
    if pen::impress(
        w,
        text,
        center,
        [extent * 1.28, extent],
        (extent * 0.015).clamp(0.95, 2.2),
        ink,
    ) {
        return;
    }
    let mut face = gpui::font("Segoe UI");
    face.weight = FontWeight::LIGHT;
    let run = TextRun {
        len: text.len(),
        font: face,
        color: rgba(ink).into(),
        ..Default::default()
    };
    let line = w
        .text_system()
        .shape_line(text.to_owned().into(), px(extent * 0.94), &[run], None);
    let origin = point(
        px(center[0]) - line.width() * 0.5,
        px(center[1] - extent * 0.6),
    );
    let _ = line.paint(origin, px(extent * 1.2), TextAlign::Left, None, w, cx);
}

#[cfg(windows)]
mod pen {
    use super::*;
    use gpui::PathBuilder;
    use std::sync::OnceLock;
    use ttf_parser::{Face, OutlineBuilder};
    struct Outline<'a> {
        builder: &'a mut PathBuilder,
        x: f32,
        y: f32,
        scale: f32,
    }
    impl Outline<'_> {
        fn at(&self, a: f32, b: f32) -> gpui::Point<gpui::Pixels> {
            point(px(self.x + a * self.scale), px(self.y - b * self.scale))
        }
    }
    impl OutlineBuilder for Outline<'_> {
        fn move_to(&mut self, x: f32, y: f32) {
            self.builder.move_to(self.at(x, y))
        }
        fn line_to(&mut self, x: f32, y: f32) {
            self.builder.line_to(self.at(x, y))
        }
        fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
            self.builder.curve_to(self.at(x, y), self.at(a, b))
        }
        fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
            self.builder
                .cubic_bezier_to(self.at(x, y), self.at(a, b), self.at(c, d))
        }
        fn close(&mut self) {
            self.builder.close()
        }
    }
    // The display face is also embedded for Korean lyrics.
    fn face() -> Option<&'static Face<'static>> {
        static DIGITS: OnceLock<Option<Face<'static>>> = OnceLock::new();
        DIGITS
            .get_or_init(|| {
                Face::parse(
                    include_bytes!("../../resources/fonts/GowunDodum-Regular.ttf"),
                    0,
                )
                .ok()
            })
            .as_ref()
    }
    pub(super) fn impress(
        w: &mut Window,
        text: &str,
        center: [f32; 2],
        extent: [f32; 2],
        weight: f32,
        ink: u32,
    ) -> bool {
        if extent.iter().any(|&n| n < 2.) || text.is_empty() {
            return false;
        }
        let Some(face) = face() else { return false };
        let mut left = f32::MAX;
        let mut right = f32::MIN;
        let mut top = f32::MIN;
        let mut bottom = f32::MAX;
        let mut pos = 0.;
        let gap = face.units_per_em() as f32 * 0.035;
        let mut glyphs = Vec::with_capacity(2);
        for c in text.chars() {
            let Some(id) = face.glyph_index(c) else {
                return false;
            };
            let Some(b) = face.glyph_bounding_box(id) else {
                return false;
            };
            left = left.min(pos + b.x_min as f32);
            right = right.max(pos + b.x_max as f32);
            bottom = bottom.min(b.y_min as f32);
            top = top.max(b.y_max as f32);
            glyphs.push((id, pos));
            pos += f32::from(face.glyph_hor_advance(id).unwrap_or(0)) + gap;
        }
        let scale = (extent[0] / (right - left).max(1.)).min(extent[1] / (top - bottom).max(1.));
        let mut builder = PathBuilder::stroke(px(weight));
        for (id, offset) in glyphs {
            let mut outline = Outline {
                builder: &mut builder,
                x: center[0] + (offset - (left + right) * 0.5) * scale,
                y: center[1] + (top + bottom) * 0.5 * scale,
                scale,
            };
            if face.outline_glyph(id, &mut outline).is_none() {
                return false;
            }
        }
        if let Ok(path) = builder.build() {
            w.paint_path(path, rgba(ink));
            true
        } else {
            false
        }
    }
}
