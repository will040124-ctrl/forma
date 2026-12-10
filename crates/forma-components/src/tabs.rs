use std::{marker::PhantomData, rc::Rc};

use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    AnimationExt, Context, DefiniteLength, Div, ElementId, FocusHandle, KeyDownEvent, Length,
    MouseButton, MouseDownEvent, Role, SpringAnimation, SpringConfig, Stateful, Window, div,
    prelude::*, px, rgb, rgba,
};

use crate::{
    Icon, IconSource,
    support::{cap_finish, cap_shadow, spring_playback, sub_id, well_finish},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TabsVariant {
    #[default]
    Underline,
    Segmented,
}

#[derive(Clone)]
pub enum TabLeading {
    Dot(u32),
    Icon(IconSource),
}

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
    variant: TabsVariant,
    leading: Vec<Option<TabLeading>>,
    reduced_motion: bool,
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
            variant: TabsVariant::Underline,
            leading: Vec::new(),
            reduced_motion: false,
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

    pub fn variant(mut self, variant: TabsVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn leading(mut self, leading: Vec<Option<TabLeading>>) -> Self {
        self.leading = leading;
        self
    }

    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced_motion = reduced;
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
        let segmented = self.variant == TabsVariant::Segmented;
        let elevation = palette.elevation();
        let playback = spring_playback(self.reduced_motion);

        let mut row = div()
            .flex()
            .flex_row()
            .relative()
            .gap(px(if segmented { 0.0 } else { 4.0 }));
        if segmented && count > 0 {
            let part = 1.0 / count as f32;
            let pct = |value| Length::Definite(DefiniteLength::Fraction(value));
            let spring = |value| {
                SpringAnimation::new(SpringConfig::new(520.0, 38.0, 1.0))
                    .to(value)
                    .with_epsilon(0.001)
                    .playback(playback)
            };
            let cap = div()
                .absolute()
                .top_0()
                .bottom_0()
                .rounded_full()
                .bg(cap_finish(rgba(elevation.cap_bg), 0.0))
                .shadow(cap_shadow(palette))
                .with_spring(sub_id(&id, "cap-width"), spring(part), move |cap, width| {
                    cap.w(pct(width.max(0.0)))
                });
            row = row.child(cap.with_spring(
                sub_id(&id, "cap-position"),
                spring(active as f32 * part),
                move |cap, offset| cap.map_element(|cap| cap.left(pct(offset))),
            ));
        }
        for (index, label) in self.labels.iter().enumerate() {
            let is_active = index == active;
            let select = select.clone();
            let focus = focus.clone();
            let mut tab = div()
                .id(sub_id(&self.id, &format!("tab:{index}")))
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(5.0))
                .role(Role::Tab)
                .aria_label(label.clone())
                .aria_selected(is_active)
                .px(px(if segmented { 6.0 } else { 10.0 }))
                .py(px(6.0))
                .rounded(px(if segmented {
                    999.0
                } else {
                    metrics.control_radius
                }))
                .text_size(px(metrics.body_size))
                .font_weight(if is_active {
                    gpui::FontWeight::MEDIUM
                } else {
                    gpui::FontWeight::NORMAL
                })
                .text_color(rgb(if is_active {
                    palette.text
                } else if segmented {
                    palette.glass_text_muted()
                } else {
                    palette.text_muted
                }))
                .hover(move |style| {
                    if segmented && is_active {
                        style
                    } else if segmented {
                        style.bg(well_finish(rgba(elevation.well_hover), false))
                    } else {
                        style.bg(rgb(palette.card_hover))
                    }
                })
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
                );
            if segmented {
                tab = tab.flex_1().min_w_0();
            }
            let lead_color = if is_active {
                palette.text
            } else {
                palette.glass_text_muted()
            };
            tab = match self.leading.get(index).and_then(Option::as_ref) {
                Some(TabLeading::Dot(color)) => {
                    tab.child(div().size(px(6.0)).rounded_full().bg(rgb(*color)))
                }
                Some(TabLeading::Icon(icon)) => {
                    tab.child(Icon::new(icon.clone(), 13.0, lead_color).into_element())
                }
                None => tab,
            };
            row = row.child(tab.child(div().min_w_0().truncate().child(label.clone())));
        }

        let root = div()
            .id(id.clone())
            .role(Role::TabList)
            .aria_label("选项卡")
            .relative()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .rounded(px(if segmented {
                999.0
            } else {
                metrics.control_radius
            }))
            .border_1()
            .border_color(rgba(0x00000000))
            .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
            .track_focus(&self.focus)
            .tab_index(0)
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
            .child(row);
        if segmented {
            return root
                .p(px(3.0))
                .bg(well_finish(rgba(elevation.well_bg), false))
                .border_color(rgba(elevation.hairline));
        }
        root.pb(px(6.0)).child(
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
                        .playback(playback)
                        .with_epsilon(0.3),
                    |indicator, left| indicator.left(px(left)),
                ),
        )
    }
}

pub type SegmentedControl<V> = Tabs<V>;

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
