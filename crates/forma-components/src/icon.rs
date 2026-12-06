//! Vector icons. Glyph text (including emoji) is not an icon source: the shape
//! has to come from geometry so it scales, tints from the palette and stays
//! identical across fonts.

use std::rc::Rc;

use forma_theme::tokens;
use gpui::{AnyElement, PathBuilder, canvas, div, point, prelude::*, px, rgba, svg};

/// Preset transport set. Polygons are normalized to a unit box with y down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconKind {
    Play,
    Pause,
    Stop,
    Prev,
    Next,
}

impl IconKind {
    pub fn polygons(self) -> &'static [&'static [[f32; 2]]] {
        match self {
            IconKind::Play => &[&[[0.30, 0.18], [0.84, 0.50], [0.30, 0.82]]],
            IconKind::Pause => &[
                &[[0.32, 0.18], [0.44, 0.18], [0.44, 0.82], [0.32, 0.82]],
                &[[0.58, 0.18], [0.70, 0.18], [0.70, 0.82], [0.58, 0.82]],
            ],
            IconKind::Stop => &[&[[0.26, 0.26], [0.74, 0.26], [0.74, 0.74], [0.26, 0.74]]],
            IconKind::Prev => &[
                &[[0.24, 0.20], [0.33, 0.20], [0.33, 0.80], [0.24, 0.80]],
                &[[0.78, 0.18], [0.40, 0.50], [0.78, 0.82]],
            ],
            IconKind::Next => &[
                &[[0.22, 0.18], [0.60, 0.50], [0.22, 0.82]],
                &[[0.67, 0.20], [0.76, 0.20], [0.76, 0.80], [0.67, 0.80]],
            ],
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            IconKind::Play => "播放",
            IconKind::Pause => "暂停",
            IconKind::Stop => "停止",
            IconKind::Prev => "上一首",
            IconKind::Next => "下一首",
        }
    }
}

#[derive(Clone)]
pub enum IconSource {
    Builtin(IconKind),
    /// Closed polygons in a unit box, same convention as [`IconKind`].
    Polygons(Rc<Vec<Vec<[f32; 2]>>>),
    /// Raw SVG bytes. Rendered as authored — GPUI cannot retint an SVG, so use
    /// `Polygons` when the icon must follow the control's palette color.
    Svg(Rc<Vec<u8>>),
}

impl IconSource {
    pub fn polygons(polygons: Vec<Vec<[f32; 2]>>) -> Self {
        Self::Polygons(Rc::new(polygons))
    }

    pub fn svg(bytes: impl Into<Vec<u8>>) -> Self {
        Self::Svg(Rc::new(bytes.into()))
    }

    fn owned_polygons(&self) -> Vec<Vec<[f32; 2]>> {
        match self {
            IconSource::Builtin(kind) => kind
                .polygons()
                .iter()
                .map(|polygon| polygon.to_vec())
                .collect(),
            IconSource::Polygons(polygons) => polygons.as_ref().clone(),
            IconSource::Svg(_) => Vec::new(),
        }
    }
}

/// A tinted vector icon sized to a square box from `tokens::icon_size`.
pub struct Icon {
    source: IconSource,
    size: f32,
    color: u32,
    alpha: f32,
}

impl Icon {
    pub fn new(source: IconSource, size: f32, color: u32) -> Self {
        Self {
            source,
            size: size.max(1.0),
            color,
            alpha: 1.0,
        }
    }

    pub fn builtin(kind: IconKind, size: f32, color: u32) -> Self {
        Self::new(IconSource::Builtin(kind), size, color)
    }

    /// Optical softening of the glyph. `color` stays `0xRRGGBB` like the rest of
    /// the palette; alpha is separate so tokens never carry two meanings.
    pub fn alpha(mut self, alpha: f32) -> Self {
        self.alpha = alpha.clamp(0.0, 1.0);
        self
    }

    pub fn into_element(self) -> AnyElement {
        let size = self.size;
        if let IconSource::Svg(bytes) = &self.source {
            return svg()
                .data(bytes.as_slice())
                .w(px(size))
                .h(px(size))
                .into_any_element();
        }

        let polygons = self.source.owned_polygons();
        let color = rgba((self.color << 8) | (self.alpha * 255.0).round() as u32);
        div()
            .w(px(size))
            .h(px(size))
            .child(
                canvas(
                    move |bounds, _, _| bounds,
                    move |_outer, bounds, window, _| {
                        let ox = f32::from(bounds.origin.x);
                        let oy = f32::from(bounds.origin.y);
                        let scale = f32::from(bounds.size.width).min(f32::from(bounds.size.height));
                        let mut path = PathBuilder::fill();
                        for polygon in &polygons {
                            let points: Vec<_> = polygon
                                .iter()
                                .map(|&[x, y]| point(px(ox + x * scale), px(oy + y * scale)))
                                .collect();
                            path.add_polygon(&points, true);
                        }
                        if let Ok(path) = path.build() {
                            window.paint_path(path, color);
                        }
                    },
                )
                .size_full(),
            )
            .into_any_element()
    }
}

/// Default icon box for compact controls.
pub const DEFAULT_ICON_SIZE: f32 = tokens::icon_size::MEDIUM;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_polygons_stay_inside_the_unit_box() {
        for kind in [IconKind::Play, IconKind::Pause, IconKind::Prev, IconKind::Next] {
            let polygons = kind.polygons();
            assert!(!polygons.is_empty(), "{kind:?} has no geometry");
            for polygon in polygons {
                assert!(polygon.len() >= 3, "{kind:?} polygon is not closed");
                for &[x, y] in *polygon {
                    assert!((0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y));
                }
            }
        }
    }

    #[test]
    fn every_builtin_has_a_readable_label() {
        for kind in [IconKind::Play, IconKind::Pause, IconKind::Prev, IconKind::Next] {
            assert!(!kind.label_zh().is_empty());
        }
    }

    #[test]
    fn custom_polygons_round_trip() {
        let source = IconSource::polygons(vec![vec![[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]]]);
        assert_eq!(source.owned_polygons().len(), 1);
        assert_eq!(source.owned_polygons()[0].len(), 3);
    }

    #[test]
    fn alpha_defaults_to_opaque_and_clamps() {
        let make = || Icon::builtin(IconKind::Play, 16.0, 0xf4f2ec);
        assert_eq!(make().alpha, 1.0);
        assert_eq!(make().alpha(0.93).alpha, 0.93);
        assert_eq!(make().alpha(2.0).alpha, 1.0);
        assert_eq!(make().alpha(-1.0).alpha, 0.0);
    }

    #[test]
    fn svg_source_carries_bytes_not_polygons() {
        let source = IconSource::svg(&b"<svg/>"[..]);
        assert!(source.owned_polygons().is_empty());
        assert!(matches!(source, IconSource::Svg(_)));
    }
}
