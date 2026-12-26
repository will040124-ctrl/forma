//! Non-interactive progress: a determinate bar with an optional buffered range,
//! plus a caller-held spring for coarse jumps.

use forma_material::{SurfaceInset, SurfaceMaterial};
use forma_motion::{MotionPreset, MotionValue};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Bounds, Div, ElementId, Pixels, Role, Stateful, Window, canvas, div, fill, point, prelude::*,
    px, rgb, size,
};

use crate::{relief::paint_control_well, support::cap_finish};

fn fraction(value: f32) -> f32 {
    if value.is_nan() {
        0.
    } else {
        value.clamp(0., 1.)
    }
}

/// Caller-held spring for progress that arrives in coarse steps (a download
/// percentage, a transcode). Continuous sources such as audio position should
/// pass their value straight to [`ProgressBar`] instead of springing behind it.
pub struct ProgressState {
    value: MotionValue,
}

impl ProgressState {
    pub fn new(value: f32) -> Self {
        Self {
            value: MotionValue::new(fraction(value), MotionPreset::Precision),
        }
    }

    pub fn value(&self) -> f32 {
        self.value.value().clamp(0.0, 1.0)
    }

    pub fn set_target(&mut self, target: f32) {
        self.value.retarget(fraction(target));
    }

    /// Snaps without animating, for seeks and resets.
    pub fn jump_to(&mut self, value: f32) {
        let value = fraction(value);
        self.value.jump_to(value);
        self.value.retarget(value);
    }

    pub fn set_reduced(&mut self, reduced: bool) {
        self.value.set_reduced(reduced);
    }

    /// Returns `true` while another frame is needed.
    pub fn tick(&mut self, dt: f32) -> bool {
        self.value.step(dt.max(1.0 / 240.0))
    }
}

/// A progress lane. Fills the parent width by default so callers never compute
/// pixel widths for the filled portion.
///
/// The indeterminate state is deliberately static: `docs/design-usage.md` §9
/// forbids looping breathing animations for loading. Apps that want motion drive
/// it from their own clock by passing changing values.
pub struct ProgressBar {
    id: ElementId,
    value: f32,
    buffer: Option<f32>,
    height: f32,
    width: Option<f32>,
    material: SurfaceMaterial,
    indeterminate: bool,
    label: String,
}

impl ProgressBar {
    pub fn new(id: ElementId, value: f32) -> Self {
        Self {
            id,
            value: fraction(value),
            buffer: None,
            height: 4.0,
            width: None,
            material: SurfaceMaterial::CeramicMatte,
            indeterminate: false,
            label: crate::control_text("进度", "Progress").to_string(),
        }
    }

    /// Buffered extent, drawn between the filled portion and this value.
    pub fn buffer(mut self, buffered: f32) -> Self {
        self.buffer = Some(fraction(buffered));
        self
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height = height.max(1.0);
        self
    }

    /// Fixed width. Omit it to fill the parent.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width.max(8.0));
        self
    }

    /// A translucent host keeps its own colour underneath the lane.
    pub fn surface(mut self, material: SurfaceMaterial) -> Self {
        self.material = material;
        self
    }

    /// Total is unknown. Renders a static segment rather than a looping sweep.
    pub fn indeterminate(mut self, indeterminate: bool) -> Self {
        self.indeterminate = indeterminate;
        self
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    pub fn into_element(self, palette: ControlPalette, _metrics: ControlMetrics) -> Stateful<Div> {
        let material = self.material;
        let value = self.value;
        let buffer = self.buffer.filter(|&buffered| buffered > value);
        let unknown = self.indeterminate;
        let mut root = div()
            .id(self.id)
            .relative()
            .h(px(self.height))
            .role(Role::ProgressIndicator)
            .aria_label(self.label);

        root = match self.width {
            Some(width) => root.w(px(width)),
            None => root.w_full(),
        };

        root = if unknown {
            root.aria_description(crate::control_text("总量未知", "Unknown total"))
        } else {
            root.aria_numeric_value(f64::from(value))
                .aria_min_numeric_value(0.0)
                .aria_max_numeric_value(1.0)
        };

        root.child(
            canvas(
                |_, _, _| (),
                move |b, _, w, _| {
                    if b.is_empty() {
                        return;
                    }
                    let radius = f32::from(b.size.height) * 0.5;
                    if material == SurfaceMaterial::CeramicMatte {
                        paint_control_well(b, radius, palette, w);
                    } else {
                        let mut well = SurfaceInset::instrument(!palette.is_dark(), material);
                        well.softness = radius.clamp(0.8, 2.6);
                        well.coverage *= 1.55;
                        well.occlusion *= 1.35;
                        forma_gpui::paint_surface_inset(w, b, radius, well);
                    }
                    // One coordinate system keeps buffered and played ends
                    // aligned at fractional DPI. Unknown totals own no clock.
                    w.with_unsnapped_paint(|w| {
                        if unknown {
                            paint_span(w, b, 0.34, 0.66, palette.text, 0.66);
                            return;
                        }
                        if let Some(end) = buffer {
                            paint_span(w, b, 0., end, palette.text, 0.30);
                        }
                        paint_span(w, b, 0., value, palette.text, 1.);
                    });
                },
            )
            .absolute()
            .inset_0(),
        )
    }
}

fn span(b: Bounds<Pixels>, start: f32, end: f32) -> Bounds<Pixels> {
    let width = b.size.width * (end - start).max(0.);
    // Leave the upper and lower inner walls visible. A very short
    // segment stays inside the rounded end of the channel.
    let height = (b.size.height * 0.70)
        .max(px(1.))
        .min(b.size.height)
        .min(width);
    Bounds::new(
        point(b.left() + b.size.width * start, b.center().y - height * 0.5),
        size(width, height),
    )
}

fn paint_span(w: &mut Window, b: Bounds<Pixels>, start: f32, end: f32, ink: u32, alpha: f32) {
    let strip = span(b, start, end);
    if !strip.is_empty() {
        let finish = cap_finish(rgb(ink).opacity(alpha), 0.16);
        w.paint_quad_with_corner_exponent(
            fill(strip, finish).corner_radii(strip.size.height * 0.5),
            2.,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_spring_converges_and_reports_activity() {
        let mut state = ProgressState::new(0.0);
        state.set_target(1.0);
        assert!(state.tick(1.0 / 60.0));
        for _ in 0..120 {
            state.tick(1.0 / 60.0);
        }
        assert!((state.value() - 1.0).abs() < 0.01, "got {}", state.value());
        assert!(!state.tick(1.0 / 60.0), "settled spring must stop asking for frames");
    }

    #[test]
    fn jump_to_snaps_without_animating() {
        let mut state = ProgressState::new(0.0);
        state.jump_to(0.75);
        assert_eq!(state.value(), 0.75);
        assert!(!state.tick(1.0 / 60.0));
    }

    #[test]
    fn reduced_motion_lands_on_the_target() {
        let mut state = ProgressState::new(0.0);
        state.set_reduced(true);
        state.set_target(0.5);
        state.tick(1.0 / 60.0);
        assert_eq!(state.value(), 0.5);
    }

    #[test]
    fn values_are_clamped_to_the_unit_range() {
        assert_eq!(ProgressState::new(-3.0).value(), 0.0);
        assert_eq!(ProgressState::new(9.0).value(), 1.0);
        assert_eq!(ProgressState::new(f32::NAN).value(), 0.0);
        let bar = ProgressBar::new(ElementId::Name("t".into()), 4.0).buffer(-1.0);
        assert_eq!(bar.value, 1.0);
        assert_eq!(bar.buffer, Some(0.0));
    }

    #[test]
    fn painted_positions_share_the_same_origin_even_below_one_pixel() {
        let b = Bounds::new(point(px(11.5), px(30.)), size(px(151.), px(4.)));
        assert!(span(b, 0., 0.).is_empty());
        let small = span(b, 0., 0.001);
        assert!(small.size.width < px(1.) && !small.is_empty());
        assert_eq!(small.size.height, small.size.width);
        let played = span(b, 0., 0.5);
        let buffered = span(b, 0., 0.75);
        assert_eq!(played.right(), b.center().x);
        assert_eq!(played.left(), buffered.left());
        assert_eq!(played.size.height, buffered.size.height);
        assert!(played.top() > b.top() && played.bottom() < b.bottom());
        assert_eq!(span(b, 0., 1.).right(), b.right());
        let unknown = span(b, 0.34, 0.66);
        assert!(f32::from(unknown.center().x - b.center().x).abs() < 0.001);
    }

    #[test]
    fn indeterminate_drops_the_numeric_semantics() {
        let bar = ProgressBar::new(ElementId::Name("t".into()), 0.5).indeterminate(true);
        assert!(bar.indeterminate);
        assert_eq!(bar.value, 0.5, "the caller's value is kept, just not shown");
    }
}
