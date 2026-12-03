use std::time::Instant;

use gpui::{Context, FocusHandle, Window};
use forma_motion::{MotionPreset, MotionValue};

/// Open/close choreography for overlays with focus return.
///
/// The host keeps rendering while `is_visible` is true, passes
/// `progress()` to Dialog/Popover/Menu, and calls `tick` each frame.
/// When the exit settles, visibility flips and focus returns to the trigger.
pub struct OverlayState {
    visible: bool,
    closing: bool,
    progress: MotionValue,
    focus_return: Option<FocusHandle>,
    last: Instant,
}

impl Default for OverlayState {
    fn default() -> Self {
        Self::new()
    }
}

impl OverlayState {
    pub fn new() -> Self {
        Self {
            visible: false,
            closing: false,
            progress: MotionValue::new(0.0, MotionPreset::Focus),
            focus_return: None,
            last: Instant::now(),
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn is_closing(&self) -> bool {
        self.closing
    }

    pub fn progress(&self) -> f32 {
        self.progress.value().clamp(0.0, 1.0)
    }

    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.progress.set_reduced(reduced);
    }

    /// Opens from the trigger, recording it for focus return.
    pub fn open(&mut self, trigger: &FocusHandle, cx: &mut Context<Self>) {
        self.visible = true;
        self.closing = false;
        self.focus_return = Some(trigger.clone());
        self.progress.jump_to(0.0);
        self.progress.retarget(1.0);
        self.last = Instant::now();
        cx.notify();
    }

    /// Starts the exit. The overlay stays visible until the spring settles.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        if !self.visible || self.closing {
            return;
        }
        self.closing = true;
        self.progress.retarget(0.0);
        self.last = Instant::now();
        cx.notify();
    }

    /// Advances the transition and returns focus when the exit completes.
    /// Call from `Render`; when this returns `true`, request the next frame
    /// there (`window.request_animation_frame()`), not from event code.
    pub fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.visible {
            return false;
        }
        let now = Instant::now();
        let dt = now
            .duration_since(self.last)
            .as_secs_f32()
            .clamp(0.0, 0.1);
        self.last = now;
        let active = self.progress.step(dt.max(1.0 / 240.0));
        if self.closing && self.progress.is_settled() {
            self.visible = false;
            self.closing = false;
            if let Some(trigger) = self.focus_return.take() {
                trigger.focus(window, cx);
            }
            cx.notify();
        }
        active
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Render, TestAppContext, div, prelude::*, px, size};

    struct Host;

    impl Render for Host {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full()
        }
    }

    #[gpui::test]
    fn closes_and_returns_focus(cx: &mut TestAppContext) {
        let window = cx.open_window(size(px(240.0), px(160.0)), |_, _| Host);
        let trigger = cx.update(|cx| cx.focus_handle());
        let overlay = cx.new(|_| OverlayState::new());

        window
            .update(cx, |_, window, cx| {
                trigger.focus(window, cx);
                overlay.update(cx, |overlay, cx| overlay.open(&trigger, cx));
            })
            .unwrap();
        for _ in 0..240 {
            window
                .update(cx, |_, window, cx| {
                    overlay.update(cx, |overlay, cx| {
                        overlay.tick(window, cx);
                    });
                })
                .unwrap();
        }
        assert!(overlay.update(cx, |overlay, _| overlay.is_visible()));
        assert!(overlay.update(cx, |overlay, _| overlay.progress() > 0.99));

        window
            .update(cx, |_, _, cx| overlay.update(cx, |overlay, cx| overlay.close(cx)))
            .unwrap();
        for _ in 0..240 {
            window
                .update(cx, |_, window, cx| {
                    overlay.update(cx, |overlay, cx| {
                        overlay.tick(window, cx);
                    });
                })
                .unwrap();
        }
        assert!(!overlay.update(cx, |overlay, _| overlay.is_visible()));
        assert!(
            window
                .update(cx, |_, window, _cx| trigger.is_focused(window))
                .unwrap()
        );
    }
}