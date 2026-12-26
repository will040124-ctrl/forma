//! Transient status messages. The host owns the state and ticks it; the library
//! owns the hold timer, the spring and the visual.

use forma_material::GlassTier;
use forma_motion::{MotionPreset, MotionValue};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{Div, ElementId, FontWeight, Role, Stateful, canvas, div, prelude::*, px, rgb, rgba};

use crate::support::cap_shadow;

/// Hold-then-fade state for a status line. `show` replaces the message and
/// restarts the hold; `tick` counts down and then springs out.
pub struct ToastState {
    message: String,
    hold: f32,
    remaining: Option<f32>,
    progress: MotionValue,
}

impl Default for ToastState {
    fn default() -> Self {
        Self::new()
    }
}

impl ToastState {
    pub fn new() -> Self {
        Self {
            message: String::new(),
            hold: 2.6,
            remaining: None,
            progress: MotionValue::new(0.0, MotionPreset::Natural).with_bounded_spring(),
        }
    }

    /// Seconds the message stays fully visible before it springs out.
    pub fn set_hold(&mut self, seconds: f32) {
        self.hold = seconds.max(0.0);
    }

    pub fn show(&mut self, message: impl Into<String>) {
        self.message = message.into();
        self.remaining = Some(self.hold);
        self.progress.retarget(1.0);
    }

    /// Dismisses early; the exit spring still runs to completion.
    pub fn dismiss(&mut self) {
        self.remaining = None;
        self.progress.retarget(0.0);
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn progress(&self) -> f32 {
        self.progress.value().clamp(0.0, 1.0)
    }

    pub fn is_visible(&self) -> bool {
        self.progress.value() > 0.001
    }

    pub fn is_holding(&self) -> bool {
        self.remaining.is_some()
    }

    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.progress.set_reduced(reduced);
    }

    /// Advances the hold and the spring. Returns `true` while another frame is
    /// needed — including during the hold, since the countdown is live.
    pub fn tick(&mut self, dt: f32) -> bool {
        let dt = dt.max(1.0 / 240.0);
        if let Some(remaining) = self.remaining {
            let remaining = remaining - dt;
            if remaining <= 0.0 {
                self.remaining = None;
                self.progress.retarget(0.0);
            } else {
                self.remaining = Some(remaining);
            }
        }
        let active = self.progress.step(dt);
        active || self.remaining.is_some()
    }
}

/// A single status line. The accent tints the existing face, leaving the
/// full message in the theme's highest contrast ink.
pub struct Toast {
    id: ElementId,
    message: String,
    progress: f32,
    width: Option<f32>,
    accent: Option<u32>,
    glass: bool,
}

impl Toast {
    pub fn new(id: ElementId, message: impl Into<String>) -> Self {
        Self {
            id,
            message: message.into(),
            progress: 1.0,
            width: None,
            accent: None,
            glass: false,
        }
    }

    pub fn progress(mut self, progress: f32) -> Self {
        self.progress = progress.clamp(0.0, 1.0);
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width.max(80.0));
        self
    }

    pub fn accent(mut self, color: u32) -> Self {
        self.accent = Some(color);
        self
    }

    pub fn glass(mut self, enabled: bool) -> Self {
        self.glass = enabled;
        self
    }

    pub fn into_element(self, palette: ControlPalette, metrics: ControlMetrics) -> Stateful<Div> {
        let tint = self.accent.map(|color| ([color; 3], 0.9));
        let radius = metrics.control_radius;
        div()
            .id(self.id)
            .relative()
            .flex()
            .items_center()
            .px(px(if self.glass { 14. } else { 12. }))
            .py(px(8.))
            .rounded(px(radius))
            .opacity(self.progress)
            .role(Role::Status)
            .aria_label(self.message.clone())
            .when_some(self.width, |root, width| root.w(px(width)))
            .bg(if self.glass { rgba(palette.glass().plate_tint) } else { rgb(palette.card) })
            .when(self.glass, |root| root.shadow(cap_shadow(palette)))
            .child(canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    // Card uses the shared optical finish without the
                    // large cast shadow of a full floating panel.
                    forma_gpui::paint_tinted_glass_plate(
                        window, bounds, radius, GlassTier::Card, palette, None, tint,
                    );
                },
            ).absolute().inset_0())
            .child(
                div()
                    .relative()
                    .min_w_0()
                    .text_size(px(metrics.body_size))
                    .when(self.glass, |label| label.font_weight(FontWeight::MEDIUM))
                    .text_color(rgb(palette.text))
                    .child(self.message),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settle(state: &mut ToastState) {
        for _ in 0..120 {
            state.tick(1.0 / 60.0);
        }
    }

    #[test]
    fn shows_holds_then_springs_out() {
        let mut toast = ToastState::new();
        toast.set_hold(1.0);
        toast.show("正在打开歌单…");
        assert_eq!(toast.message(), "正在打开歌单…");

        // Half a second: the entry spring has settled, the hold is still live.
        for _ in 0..30 {
            toast.tick(1.0 / 60.0);
        }
        assert!(toast.is_holding());
        assert!(toast.progress() > 0.9, "got {}", toast.progress());

        // Past the hold it must leave on its own.
        for _ in 0..120 {
            toast.tick(1.0 / 60.0);
        }
        assert!(!toast.is_holding());
        assert!(toast.progress() < 0.1, "got {}", toast.progress());
        assert!(!toast.is_visible());
    }

    #[test]
    fn a_new_message_restarts_the_hold() {
        let mut toast = ToastState::new();
        toast.set_hold(0.5);
        toast.show("第一");
        for _ in 0..20 {
            toast.tick(1.0 / 60.0);
        }
        toast.show("第二");
        assert_eq!(toast.message(), "第二");
        assert!(toast.is_holding());
        assert!(toast.progress() > 0.5, "replacing must not fade out first");
    }

    #[test]
    fn dismiss_stops_the_hold_and_fades() {
        let mut toast = ToastState::new();
        toast.show("正在加载");
        toast.tick(1.0 / 60.0);
        toast.dismiss();
        assert!(!toast.is_holding());
        settle(&mut toast);
        assert!(!toast.is_visible());
    }

    #[test]
    fn reduced_motion_lands_immediately() {
        let mut toast = ToastState::new();
        toast.set_reduced_motion(true);
        toast.show("完成");
        toast.tick(1.0 / 60.0);
        assert_eq!(toast.progress(), 1.0);
        toast.dismiss();
        toast.tick(1.0 / 60.0);
        assert_eq!(toast.progress(), 0.0);
    }

    #[test]
    fn idle_state_does_not_request_frames() {
        let mut toast = ToastState::new();
        assert!(!toast.tick(1.0 / 60.0));
        assert!(!toast.is_visible());
    }
}
