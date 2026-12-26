//! One source direction and one mechanical stroke for both the parent
//! sheet and its raised ink. All changes are paint-only.
use super::{Response, Travel};
use crate::relief::{Cap, blend};
use forma_theme::ControlPalette;
use gpui::{
    Bounds, CachedPath, IntoElement, Pixels, Rgba, ScaledPixels,
    TransformationMatrix, Window, linear_color_stop, linear_gradient, point, px, rgb, size,
};
use std::{cell::Cell, rc::Rc};

/// Select the footprint independently of the control's focus rectangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReliefKind {
    /// Only the ink and vector contours see the light. Particularly useful
    /// on short titles where the remaining hit-test width is blank space.
    Inscription,
    /// The primary play or retry control on a round porcelain cap.
    Disc,
}

/// Values for the material, icon and text in one paint pass.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ReliefPose {
    pub hover: f32,
    pub press: f32,
    pub depth: f32,
    pub selection: f32,
    pub reduced: bool,
}

impl ReliefPose {
    /// Keep a small reserve of travel on a latched key. A click takes
    /// the legend further down, with no layout or hit-area movement.
    pub fn offset_y(self) -> f32 {
        if self.reduced {
            0.
        } else {
            0.92 * self.depth + 0.66 * self.press - 0.28 * self.hover * (1. - self.depth)
        }
    }
}

/// Construct one per rendered key. Clones share the same instant of input.
/// Retained timing lives only on the stable ID of the owning control.
#[derive(Clone, Default)]
pub struct ReliefMotion {
    pose: Rc<Cell<ReliefPose>>,
    travel: Travel,
}

impl ReliefMotion {
    /// Reserve the heavier weight's advance on a self-sizing toggle.
    pub fn stable_label(label: impl Into<gpui::SharedString>) -> gpui::Div {
        Travel::stable_label(label)
    }

    /// Illuminate the shaped strokes, including ellipses and font fallback.
    /// Wrap the legend once, including any icons beside the lettering.
    pub fn lettering(
        &self,
        label: impl Into<String>,
        ink: u32,
        palette: ControlPalette,
    ) -> gpui::AnyElement {
        crate::tabs::relief_label(label.into(), ink, palette, self.clone()).into_any_element()
    }

    pub fn pose(&self) -> ReliefPose {
        self.pose.get()
    }

    pub fn offset_y(&self) -> f32 {
        self.pose().offset_y()
    }

    /// Snap text to device pixels. Native vector painters can instead use
    /// `offset_y()` directly for continuous, unsnapped displacement.
    pub fn wrap<E: IntoElement>(&self, content: E) -> impl IntoElement + use<E> {
        self.travel.wrap(content)
    }

    pub(super) fn paint(
        &self,
        w: &mut Window,
        b: Bounds<Pixels>,
        palette: ControlPalette,
        kind: ReliefKind,
        state: Response,
    ) {
        self.update_pose(state);
        let pose = self.pose();
        if kind == ReliefKind::Inscription {
            return;
        }
        let edge = b.size.width.min(b.size.height);
        if kind == ReliefKind::Disc {
            let d = edge.min(px(38.));
            let mut cap = Cap::neutral(palette);
            cap.pressure = pose.depth;
            cap.hover = pose.hover;
            cap.paint(Bounds::centered_at(b.center(), size(d, d)), 99., w);
        }
    }

    /// Let a porcelain host reuse its input sample for its own artwork.
    /// The host still controls the travel of the entire legend.
    pub(crate) fn update_pose(&self, state: Response) {
        let pose = ReliefPose {
            hover: state.hover,
            press: state.press,
            depth: state.choice_depth,
            selection: state.selection,
            reduced: state.reduced,
        };
        self.pose.set(pose);
        self.travel.set(pose.offset_y());
    }

    /// Illuminate a vector without rebuilding its geometry for each light.
    /// The parent displaces the complete legend once.
    pub fn paint_paths(
        &self,
        w: &mut Window,
        paths: &[Option<gpui::Path>],
        ink: u32,
        alpha: f32,
        palette: ControlPalette,
    ) {
        let light = GlyphLight::new(self.pose(), palette.is_dark(), rgb(ink).opacity(alpha));
        let slope = linear_gradient(
            148.,
            linear_color_stop(light.top, 0.),
            linear_color_stop(light.base, 1.),
        );
        for path in paths.iter().flatten() {
            let mut cache = CachedPath::default();
            light.edges(w.scale_factor(), |transform, color| {
                w.with_paint_transform(transform, |w| {
                    w.paint_cached_path(&mut cache, color, || Some(path.clone()));
                });
            });
            w.paint_cached_path(&mut cache, slope, || Some(path.clone()));
        }
    }

    /// Paint a monochrome SVG in the same light as the other legends.
    /// Give each artwork one stable, distinct cache key for its alpha mask.
    /// The parent handles travel so a mixed icon/text label stays aligned.
    pub fn paint_svg_mask(
        &self,
        w: &mut Window,
        cx: &gpui::App,
        bounds: Bounds<Pixels>,
        mask: (gpui::SharedString, &[u8]),
        ink: Rgba,
        palette: ControlPalette,
    ) {
        if ink.a <= 0. || bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
            return;
        }
        let light = GlyphLight::new(self.pose(), palette.is_dark(), ink);
        let scale = w.scale_factor();
        let (key, bytes) = mask;
        let mut paint = |transform, color: Rgba| {
            let _ = w.paint_svg(bounds, key.clone(), Some(bytes), transform, color.into(), cx);
        };
        light.edges(scale, &mut paint);
        // GPUI tints an atlas sprite with a single colour. Sample the middle
        // of the vector gradient so the SVG keeps its original antialiasing.
        paint(TransformationMatrix::unit(), blend(light.top, light.base, 0.5));
    }
}

struct GlyphLight {
    top: Rgba,
    base: Rgba,
    edges: [(f32, f32, Rgba); 3],
}

impl GlyphLight {
    fn new(pose: ReliefPose, dark: bool, ink: Rgba) -> Self {
        let depth = pose.depth;
        let level = (1. - depth) * (1. + 0.28 * pose.hover);
        let shadow = rgb(if dark { 0x000105 } else { 0x372c2a });
        let light = rgb(0xfffcf4);
        let face = Rgba { a: 1., ..ink };
        let top = blend(face, light, if dark { 0.27 } else { 0.098 } * level);
        let base = blend(face, shadow, if dark { 0.15 } else { 0.08 } * level);
        // The cast contracts on contact. As the ink sinks, the upper edge
        // darkens and the lower lip catches the same light from above left.
        let cast = shadow.opacity(level * if dark { 0.42 } else { 0.20 });
        let upper = blend(
            light.opacity(if dark { 0.44 } else { 0.88 }),
            shadow.opacity(0.46),
            depth,
        );
        let lower = blend(
            shadow.opacity(0.28),
            light.opacity(if dark { 0.36 } else { 0.88 }),
            depth,
        );
        Self {
            top: top.opacity(ink.a),
            base: base.opacity(ink.a),
            edges: [
                (0.64 * level, 1.18 * level, cast.opacity(ink.a)),
                (-0.26, -0.60, upper.opacity(ink.a)),
                (0.24, 0.65, lower.opacity(ink.a)),
            ],
        }
    }

    fn edges(&self, scale: f32, mut paint: impl FnMut(TransformationMatrix, Rgba)) {
        for (x, y, color) in self.edges {
            if color.a >= 0.002 {
                let transform = TransformationMatrix::unit()
                    .translate(point(ScaledPixels(x * scale), ScaledPixels(y * scale)));
                paint(transform, color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_and_vector_edges_invert_together_without_a_cast_at_contact() {
        for palette in [ControlPalette::LIGHT, ControlPalette::DARK] {
            let ink = rgb(palette.text).opacity(0.75);
            let sample = |depth, hover| {
                GlyphLight::new(
                    ReliefPose { depth, hover, ..Default::default() },
                    palette.is_dark(),
                    ink,
                )
            };
            let rest = sample(0., 0.);
            let hover = sample(0., 1.);
            let down = sample(1., 1.);
            let layers = |light: &GlyphLight| {
                let mut result = Vec::new();
                light.edges(1.25, |m, c| result.push((m.translation, c)));
                result
            };
            let up = layers(&rest);
            let held = layers(&down);
            assert_eq!((up.len(), held.len()), (3, 2));
            assert!(up[0].0[0] > 0. && up[0].0[1] > 0.);
            assert!(layers(&hover)[0].0[1] > up[0].0[1]);
            assert!(up[1].0[0] < 0. && up[1].0[1] < 0.);
            assert_eq!((up[1].0, up[2].0), (held[0].0, held[1].0));
            assert!(up[1].1.r > up[2].1.r && held[0].1.r < held[1].1.r);
            assert_eq!(down.top, ink);
            assert_eq!(down.base, ink);
            assert!(up.iter().chain(&held).all(|(_, color)| color.a <= ink.a));
            let invisible = GlyphLight::new(Default::default(), palette.is_dark(), ink.opacity(0.));
            assert!(layers(&invisible).is_empty());
        }
    }

    #[test]
    fn held_latched_and_released_legends_have_distinct_depths() {
        let selected = ReliefPose {
            depth: forma_material::Porcelain::LATCH,
            ..Default::default()
        };
        let held = ReliefPose {
            press: 1.,
            depth: 1.,
            hover: 1.,
            ..selected
        };
        for scale in [1_f32, 1.25, 1.5, 2.] {
            let latched = (selected.offset_y() * scale).round();
            let pressed = (held.offset_y() * scale).round();
            assert!(0. < latched && latched < pressed);
        }
        assert_eq!(
            ReliefPose {
                reduced: true,
                ..held
            }
            .offset_y(),
            0.
        );
        assert_eq!(ReliefPose::default().offset_y(), 0.);
    }
}
