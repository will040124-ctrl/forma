use std::{marker::PhantomData, rc::Rc};

use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Context, Div, ElementId, FocusHandle, KeyDownEvent, MouseButton, Role, Stateful, Toggled,
    Window, div, prelude::*, px, rgb, rgba,
};

use crate::{ControlFeedback, ReliefKind, ReliefMotion, checkbox::Mark, support::sub_id};

/// Single-choice radio group. The group owns focus and arrow-key navigation;
/// the selected index stays with the caller.
pub struct RadioGroup<V> {
    id: ElementId,
    labels: Vec<String>,
    selected: usize,
    horizontal: bool,
    enabled: bool,
    reduced_motion: bool,
    error: bool,
    focus: FocusHandle,
    on_select: Option<Rc<dyn Fn(&mut V, usize, &mut Window, &mut Context<V>)>>,
    _view: PhantomData<fn(&mut V)>,
}

impl<V: 'static> RadioGroup<V> {
    pub fn new(id: ElementId, labels: Vec<String>, selected: usize, focus: &FocusHandle) -> Self {
        Self {
            id,
            labels,
            selected,
            horizontal: true,
            enabled: true,
            reduced_motion: false,
            error: false,
            focus: focus.clone(),
            on_select: None,
            _view: PhantomData,
        }
    }

    pub fn horizontal(mut self, horizontal: bool) -> Self {
        self.horizontal = horizontal;
        self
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

    pub fn on_select(
        mut self,
        handler: impl Fn(&mut V, usize, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }

    pub fn into_element(
        self,
        palette: ControlPalette,
        metrics: ControlMetrics,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        let count = self.labels.len();
        let selected = self.selected.min(count.saturating_sub(1));
        let enabled = self.enabled && count > 0;
        let focus = self.focus;
        let mut container = div()
            .id(self.id.clone())
            .flex()
            .min_w_0()
            .gap(px(12.))
            .p(px(2.))
            .rounded(px(metrics.control_radius))
            .role(Role::RadioGroup)
            .aria_label(crate::control_text("单选组", "Choose one"))
            .aria_description(if self.error {
                crate::control_text("选择有误", "Invalid selection")
            } else if !enabled {
                crate::control_text("已禁用", "Disabled")
            } else {
                ""
            })
            .border_1()
            .border_color(if self.error {
                rgb(palette.error)
            } else {
                rgba(0)
            });
        container = if self.horizontal {
            container.flex_row().items_center()
        } else {
            container.flex_col()
        };

        if enabled {
            let handler = self.on_select.clone();
            container = container
                .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
                .tab_index(0)
                .track_focus(&focus.clone().tab_stop(true))
                .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.modifiers.modified() {
                        return;
                    }
                    let key = event.keystroke.key.as_str();
                    let Some(index) = key_target(key, selected, count) else {
                        return;
                    };
                    cx.stop_propagation();
                    if matches!(key, "space" | "enter") && event.is_held {
                        return;
                    }
                    if let Some(handler) = &handler {
                        handler(view, index, window, cx);
                    }
                }));
        } else {
            container = container.block_mouse_except_scroll().opacity(0.48);
        }

        for (index, label) in self.labels.into_iter().enumerate() {
            let active = index == selected;
            let ink = if active {
                palette.text
            } else {
                palette.text_muted
            };
            let motion = ReliefMotion::default();
            let mut option = div()
                .id(sub_id(&self.id, &format!("option:{index}")))
                .relative()
                .flex()
                .items_center()
                .min_w_0()
                .gap(px(8.))
                .px(px(4.))
                .py(px(3.))
                .role(Role::RadioButton)
                .aria_label(label.clone())
                .aria_selected(active)
                .aria_toggled(if active {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .when(active && enabled, |row| row.aria_active_descendant())
                .text_size(px(metrics.body_size))
                .line_height(px(20.))
                .text_color(rgb(ink));
            if enabled {
                let focus = focus.clone();
                let handler = self.on_select.clone();
                option = option
                    .cursor_pointer()
                    .block_mouse_except_scroll()
                    .relief_feedback(
                        palette,
                        active,
                        self.reduced_motion,
                        ReliefKind::Inscription,
                        motion.clone(),
                    )
                    .on_mouse_down(MouseButton::Left, move |_, w, cx| focus.focus(w, cx))
                    .on_click(cx.listener(move |view, _, window, cx| {
                        if let Some(handler) = &handler {
                            handler(view, index, window, cx);
                        }
                    }));
            }
            container = container.child(
                option
                    .child(Mark::Round.element(palette, motion.clone(), active, enabled))
                    .child(motion.wrap(motion.lettering(label, ink, palette))),
            );
        }
        container
    }
}

fn key_target(key: &str, selected: usize, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let current = selected.min(last);
    Some(match key {
        "left" | "up" => current.saturating_sub(1),
        "right" | "down" => (current + 1).min(last),
        "home" => 0,
        "end" => last,
        "enter" | "space" => current,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::key_target;

    #[test]
    fn radio_keyboard_clamps_both_axes_and_retargets_after_removal() {
        assert_eq!(key_target("home", 1, 0), None);
        assert_eq!(key_target("escape", 0, 3), None);
        assert_eq!(key_target("left", 0, 3), Some(0));
        assert_eq!(key_target("up", 2, 3), Some(1));
        assert_eq!(key_target("right", 1, 3), Some(2));
        assert_eq!(key_target("down", 2, 3), Some(2));
        assert_eq!(key_target("end", 0, 3), Some(2));
        assert_eq!(key_target("home", 2, 3), Some(0));
        assert_eq!(key_target("space", 7, 2), Some(1));
    }
}
