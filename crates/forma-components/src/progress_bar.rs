//! Non-interactive progress: a determinate bar with an optional buffered range,
//! plus a caller-held spring for coarse jumps.

use forma_motion::{MotionPreset, MotionValue};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{DefiniteLength, ElementId, Length, Role, Stateful, Div, div, prelude::*, px, rgb};

fn fraction(value: f32) -> Length {
    Length::Definite(DefiniteLength::Fraction(value.clamp(0.0, 1.0)))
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
            value: MotionValue::new(value.clamp(0.0, 1.0), MotionPreset::Precision),
        }
    }

    pub fn value(&self) -> f32 {
        self.value.value().clamp(0.0, 1.0)
    }

    pub fn set_target(&mut self, target: f32) {
        self.value.retarget(target.clamp(0.0, 1.0));
    }

    /// Snaps without animating, for seeks and resets.
    pub fn jump_to(&mut self, value: f32) {
        let value = value.clamp(0.0, 1.0);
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
    indeterminate: bool,
    label: String,
}

impl ProgressBar {
    pub fn new(id: ElementId, value: f32) -> Self {
        Self {
            id,
            value: value.clamp(0.0, 1.0),
            buffer: None,
            height: 4.0,
            width: None,
            indeterminate: false,
            label: "进度".to_string(),
        }
    }

    /// Buffered extent, drawn between the filled portion and this value.
    pub fn buffer(mut self, buffered: f32) -> Self {
        self.buffer = Some(buffered.clamp(0.0, 1.0));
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
        let mut root = div()
            .id(self.id)
            .relative()
            .h(px(self.height))
            .rounded_full()
            .overflow_hidden()
            .bg(rgb(palette.surface_pressed))
            .role(Role::ProgressIndicator)
            .aria_label(self.label);

        root = match self.width {
            Some(width) => root.w(px(width)),
            None => root.w_full(),
        };

        if self.indeterminate {
            return root
                .aria_description("总量未知")
                .child(
                    div()
                        .absolute()
                        .left(fraction(0.34))
                        .top(px(0.0))
                        .h_full()
                        .w(fraction(0.32))
                        .rounded_full()
                        .bg(rgb(palette.text_muted)),
                );
        }

        root = root
            .aria_numeric_value(f64::from(self.value))
            .aria_min_numeric_value(0.0)
            .aria_max_numeric_value(1.0);

        if let Some(buffered) = self.buffer {
            if buffered > self.value {
                root = root.child(
                    div()
                        .absolute()
                        .left(px(0.0))
                        .top(px(0.0))
                        .h_full()
                        .w(fraction(buffered))
                        .rounded_full()
                        .bg(rgb(palette.surface_hover)),
                );
            }
        }

        root.child(
            div()
                .absolute()
                .left(px(0.0))
                .top(px(0.0))
                .h_full()
                .w(fraction(self.value))
                .rounded_full()
                .bg(rgb(palette.text)),
        )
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
        let bar = ProgressBar::new(ElementId::Name("t".into()), 4.0).buffer(-1.0);
        assert_eq!(bar.value, 1.0);
        assert_eq!(bar.buffer, Some(0.0));
    }

    #[test]
    fn indeterminate_drops_the_numeric_semantics() {
        let bar = ProgressBar::new(ElementId::Name("t".into()), 0.5).indeterminate(true);
        assert!(bar.indeterminate);
        assert_eq!(bar.value, 0.5, "the caller's value is kept, just not shown");
    }
}