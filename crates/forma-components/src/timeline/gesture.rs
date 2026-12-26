use super::ScrubInspector;
use gpui::{Context, FocusHandle, Subscription, Window};
use std::{cell::Cell, rc::Rc};

/// A scrub is provisional until a real left-button release. Losing focus,
/// deactivating or unmounting the lane must not seek to the next pointer event.
pub(super) struct Gesture {
    preview: Rc<Cell<Option<f32>>>,
    inspector: Option<ScrubInspector>,
    _window: Subscription,
    _focus: Subscription,
}

impl Drop for Gesture {
    fn drop(&mut self) {
        if self.preview.take().is_some()
            && let Some(inspector) = &self.inspector
        {
            inspector.clear();
        }
    }
}

impl Gesture {
    pub fn start(
        focus: &FocusHandle,
        preview: Rc<Cell<Option<f32>>>,
        inspector: Option<ScrubInspector>,
        window: &mut Window,
        cx: &mut Context<Option<Self>>,
    ) -> Self {
        let mut active = window.is_window_active();
        let activation = cx.observe_window_activation(window, move |capture, w, cx| {
            let next = w.is_window_active();
            if active && !next && capture.take().is_some() {
                cx.notify();
            }
            active = next;
        });
        let blur = cx.on_blur(focus, window, |capture, _, cx| {
            if capture.take().is_some() {
                cx.notify();
            }
        });
        Self {
            preview,
            inspector,
            _window: activation,
            _focus: blur,
        }
    }
}
