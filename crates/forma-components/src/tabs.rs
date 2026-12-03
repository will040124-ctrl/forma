use std::{marker::PhantomData, rc::Rc};

use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    AnimationExt, Context, Div, ElementId, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    Role, SpringAnimation, SpringConfig, Stateful, Window, div, prelude::*, px, rgb, rgba,
};

use crate::support::sub_id;

/// Wraps an index by `delta` within `len` (used for arrow-key tab navigation).
pub fn step_index(current: usize, len: usize, delta: isize) -> usize {
    if len == 0 {
        return 0;
    }
    let len_i = len as isize;
    let mut next = current as isize + delta;
    next = ((next % len_i) + len_i) % len_i;
    next as usize
}

pub struct Tabs<V> {
    id: ElementId,
    labels: Vec<String>,
    active: usize,
    indicator_offset: f32,
    indicator_width: f32,
    focus: FocusHandle,
    on_select: Rc<dyn Fn(&mut V, usize, &mut Window, &mut Context<V>)>,
    _view: PhantomData<fn(&mut V)>,
}

impl<V: 'static> Tabs<V> {
    pub fn new(
        id: ElementId,
        labels: Vec<String>,
        active: usize,
        focus: &FocusHandle,
        on_select: impl Fn(&mut V, usize, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        Self {
            id,
            labels,
            active,
            indicator_offset: 0.0,
            indicator_width: 40.0,
            focus: focus.clone(),
            on_select: Rc::new(on_select),
            _view: PhantomData,
        }
    }

    pub fn indicator(mut self, offset: f32, width: f32) -> Self {
        self.indicator_offset = offset;
        self.indicator_width = width.max(8.0);
        self
    }

    pub fn into_element(
        self,
        palette: ControlPalette,
        metrics: ControlMetrics,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        let id = self.id.clone();
        let active = self.active.min(self.labels.len().saturating_sub(1));
        let count = self.labels.len();
        let select = self.on_select.clone();
        let focus = self.focus.clone();
        let indicator_offset = self.indicator_offset;
        let indicator_width = self.indicator_width;

        let mut row = div().flex().flex_row().gap(px(4.0));
        for (index, label) in self.labels.iter().enumerate() {
            let select = select.clone();
            let focus = focus.clone();
            row = row.child(
                div()
                    .id(sub_id(&self.id, &format!("tab:{index}")))
                    .role(Role::Tab)
                    .aria_label(label.clone())
                    .aria_selected(index == active)
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(metrics.control_radius))
                    .text_size(px(metrics.body_size))
                    .text_color(rgb(if index == active {
                        palette.text
                    } else {
                        palette.text_muted
                    }))
                    .hover(move |style| style.bg(rgb(palette.card_hover)))
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(
                            move |view: &mut V,
                                  _: &MouseDownEvent,
                                  window: &mut Window,
                                  cx: &mut Context<V>| {
                                focus.focus(window, cx);
                                select(view, index, window, cx);
                            },
                        ),
                    )
                    .child(label.clone()),
            );
        }

        div()
            .id(id.clone())
            .role(Role::TabList)
            .aria_label("选项卡")
            .relative()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .pb(px(6.0))
            .rounded(px(metrics.control_radius))
            .border_1()
            .border_color(rgba(0x00000000))
            .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(
                move |view: &mut V,
                      event: &KeyDownEvent,
                      window: &mut Window,
                      cx: &mut Context<V>| {
                    let next = match event.keystroke.key.as_str() {
                        "left" => step_index(active, count, -1),
                        "right" => step_index(active, count, 1),
                        "home" => 0,
                        "end" => count.saturating_sub(1),
                        _ => return,
                    };
                    if next != active {
                        cx.stop_propagation();
                        select(view, next, window, cx);
                    }
                },
            ))
            .child(row)
            .child(
                div()
                    .absolute()
                    .bottom(px(0.0))
                    .w(px(indicator_width))
                    .h(px(2.0))
                    .rounded_full()
                    .bg(rgb(palette.accent))
                    .with_spring(
                        sub_id(&id, "indicator"),
                        SpringAnimation::new(SpringConfig::new(520.0, 38.0, 1.0))
                            .to(indicator_offset)
                            .with_epsilon(0.3),
                        |indicator, left| indicator.left(px(left)),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::step_index;

    #[test]
    fn step_wraps_both_directions() {
        assert_eq!(step_index(0, 3, 1), 1);
        assert_eq!(step_index(2, 3, 1), 0);
        assert_eq!(step_index(0, 3, -1), 2);
        assert_eq!(step_index(1, 3, -1), 0);
    }

    #[test]
    fn empty_tabs_stay_at_zero() {
        assert_eq!(step_index(0, 0, 1), 0);
        assert_eq!(step_index(0, 0, -1), 0);
    }
}