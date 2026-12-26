use std::{marker::PhantomData, rc::Rc};

#[cfg(test)]
mod interaction;
mod mark;
use crate::{ControlFeedback, ReliefKind, ReliefMotion};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Context, Div, ElementId, FocusHandle, MouseButton, Role, Stateful, Toggled, Window, div,
    prelude::*, px, rgb, rgba,
};
pub(crate) use mark::Mark;

/// Checkbox row: a square mark plus a label. The caller owns the checked state
/// and replaces it from the callback.
pub struct Checkbox<V> {
    id: ElementId,
    label: String,
    checked: bool,
    enabled: bool,
    reduced_motion: bool,
    error: bool,
    focus: FocusHandle,
    on_toggle: Option<Rc<dyn Fn(&mut V, bool, &mut Window, &mut Context<V>)>>,
    _view: PhantomData<fn(&mut V)>,
}

impl<V: 'static> Checkbox<V> {
    pub fn new(
        id: ElementId,
        label: impl Into<String>,
        checked: bool,
        focus: &FocusHandle,
    ) -> Self {
        Self {
            id,
            label: label.into(),
            checked,
            enabled: true,
            reduced_motion: false,
            error: false,
            focus: focus.clone(),
            on_toggle: None,
            _view: PhantomData,
        }
    }

    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced_motion = reduced;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.enabled = !disabled;
        self
    }

    pub fn error(mut self, error: bool) -> Self {
        self.error = error;
        self
    }

    pub fn on_toggle(
        mut self,
        handler: impl Fn(&mut V, bool, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }

    /// Paint just the checkbox on an existing interactive row. The parent
    /// owns focus, the accessible role, the click and the relief sample.
    pub fn mark(
        palette: ControlPalette,
        motion: ReliefMotion,
        checked: bool,
    ) -> gpui::Canvas<()> {
        Mark::Square.element(palette, motion, checked, true)
    }

    pub fn into_element(
        self,
        palette: ControlPalette,
        metrics: ControlMetrics,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        let checked = self.checked;
        let enabled = self.enabled;
        let toggle = self.on_toggle;
        let motion = ReliefMotion::default();
        let mut row = div()
            .id(self.id)
            .relative()
            .flex()
            .items_center()
            .min_w_0()
            .gap(px(8.))
            .px(px(4.))
            .py(px(3.))
            .text_size(px(metrics.body_size))
            .line_height(px(20.))
            .rounded(px(metrics.control_radius))
            .role(Role::CheckBox)
            .aria_label(self.label.clone())
            .aria_description(if self.error {
                crate::control_text("输入有误", "Invalid input")
            } else if !enabled {
                crate::control_text("已禁用", "Disabled")
            } else {
                ""
            })
            .aria_toggled(if checked {
                Toggled::True
            } else {
                Toggled::False
            })
            .border_1()
            .border_color(if self.error {
                rgb(palette.error)
            } else {
                rgba(0)
            })
            .block_mouse_except_scroll();

        if enabled {
            let focus = self.focus;
            row = row
                .cursor_pointer()
                .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
                .tab_index(0)
                .track_focus(&focus.clone().tab_stop(true))
                .relief_feedback_with_focus(
                    palette,
                    checked,
                    self.reduced_motion,
                    ReliefKind::Inscription,
                    motion.clone(),
                    &focus,
                )
                .on_mouse_down(MouseButton::Left, move |_, w, cx| focus.focus(w, cx))
                .on_click(cx.listener(move |view, _, window, cx| {
                    if let Some(handler) = &toggle {
                        handler(view, !checked, window, cx);
                    }
                }));
        } else {
            row = row.opacity(0.48);
        }
        let ink = if checked {
            palette.text
        } else {
            palette.text_muted
        };
        row.text_color(rgb(ink))
            .child(Mark::Square.element(palette, motion.clone(), checked, enabled))
            .child(motion.wrap(motion.lettering(self.label, ink, palette)))
    }
}
