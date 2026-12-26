mod label;
mod selector;

pub(crate) use label::relief_label;

use std::{marker::PhantomData, rc::Rc};

use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    AnimationExt, Context, Div, ElementId, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    Role, SpringAnimation, Stateful, Window, div, prelude::*, px, rgb, rgba,
};

use crate::{
    ControlFeedback, Icon, IconSource, ReliefKind, ReliefMotion,
    chip_group::{
        indicator::{Indicator, Style},
        keys::KeyBank,
    },
    feedback::Travel,
    support::{selection_spring, spring_playback, sub_id},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TabsVariant {
    #[default]
    Underline,
    Segmented,
    Navigation,
    Sidebar,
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

/// Continuous slot, width and height of the travelling selection indicator.
/// Label spans are given in logical pixels and slots are equally spaced.
pub fn selection_mark(position: f32, spans: &[f32]) -> (f32, f32, f32) {
    if spans.is_empty() {
        return (0., 0., 0.);
    }
    let p = position.clamp(0., (spans.len() - 1) as f32);
    let width = spans[p.round() as usize];
    let stretch = (std::f32::consts::PI * p).cos().powi(2);
    (p, 4. + (width - 4.) * stretch, 4. - 1.6 * stretch)
}

pub struct Tabs<V> {
    id: ElementId,
    labels: Vec<String>,
    active: usize,
    variant: TabsVariant,
    leading: Vec<Option<TabLeading>>,
    headings: Vec<(usize, String)>,
    fit: bool,
    key_size: Option<(f32, f32)>,
    show_marker: bool,
    porcelain_selector: bool,
    reduced_motion: bool,
    indicator_offset: f32,
    indicator_width: f32,
    custom_indicator: Option<gpui::AnyElement>,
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
            headings: Vec::new(),
            fit: false,
            key_size: None,
            show_marker: true,
            porcelain_selector: false,
            reduced_motion: false,
            indicator_offset: 0.0,
            indicator_width: 40.0,
            custom_indicator: None,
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

    /// Label-only equal-width tabs. The indicator travels with the selected label.
    pub fn underline_content(mut self, element: gpui::AnyElement) -> Self {
        self.variant = TabsVariant::Underline;
        self.custom_indicator = Some(element);
        self
    }

    pub fn leading(mut self, leading: Vec<Option<TabLeading>>) -> Self {
        self.leading = leading;
        self
    }

    pub fn section_headings(mut self, headings: Vec<(usize, String)>) -> Self {
        self.headings = headings;
        self
    }

    /// Let short labels size their own slots when placed beside a row title.
    pub fn fit_content(mut self) -> Self {
        self.fit = true;
        self
    }

    /// Prefer equal-sized segmented keys. A narrower parent can constrain
    /// the bank as a whole without changing the individual width ratios.
    pub fn key_size(mut self, width: f32, height: f32) -> Self {
        if width.is_finite() && width > 0. && height.is_finite() && height > 0. {
            self.key_size = Some((width, height));
        }
        self
    }

    pub fn show_marker(mut self, visible: bool) -> Self {
        self.show_marker = visible;
        self
    }

    /// A single rigid ceramic selector moves over printed legends. Headings
    /// take no slots of their own. The tab list remains one keyboard stop.
    pub fn porcelain_selector(mut self) -> Self {
        self.variant = TabsVariant::Sidebar;
        self.show_marker = false;
        self.porcelain_selector = true;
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
        let key_size = self.key_size.filter(|_| segmented);
        let fit = self.fit && key_size.is_none();
        let sidebar = self.variant == TabsVariant::Sidebar;
        let inset_sidebar = sidebar && !self.show_marker;
        let selector = (inset_sidebar && self.porcelain_selector && count > 0)
            .then(|| selector::Selector::new(active, count));
        let navigation = sidebar || self.variant == TabsVariant::Navigation;
        let plain = self.custom_indicator.is_some();
        let playback = spring_playback(self.reduced_motion);
        let font_size = if let Some((_, height)) = key_size {
            Travel::key_font_size(height)
        } else if sidebar {
            14.
        } else {
            metrics.body_size
        };
        let style = if sidebar {
            Style::Sidebar
        } else {
            Style::Navigation
        };
        let bank = segmented.then(|| KeyBank::new(count, palette, self.reduced_motion));
        let marker = (count != 0 && navigation && self.show_marker).then(|| {
            Indicator::new(
                self.labels.iter().map(String::as_str),
                active,
                style,
                fit,
                font_size,
            )
        });
        let mut row = div().w_full().min_w_0().flex().relative().items_center();
        if sidebar {
            row = row.flex_col().items_start();
        }
        if fit {
            row = row.flex_wrap().gap_y(px(4.));
        }
        if let Some(bank) = &bank {
            row = row.child(bank.wells());
        }
        if let Some(marker) = &marker {
            row = row.child(marker.underlay(palette, self.reduced_motion));
        }
        for (index, label) in self.labels.iter().enumerate() {
            if sidebar && let Some((_, heading)) = self.headings.iter().find(|(i, _)| *i == index) {
                row = row.child(
                    div()
                        .flex_none()
                        .pl(px(if selector.is_some() { selector::LABEL_INSET } else if inset_sidebar { 12. } else { 25. }))
                        .pt(px(if index == 0 { 0. } else { 16. }))
                        .pb(px(4.))
                        .text_size(px(11.5))
                        .line_height(px(17.))
                        .text_color(rgb(palette.text_muted))
                        .child(heading.clone()),
                );
            }
            let is_active = index == active;
            let select = select.clone();
            let focus = focus.clone();
            let color = if is_active {
                if navigation && !self.show_marker && !sidebar {
                    palette.accent
                } else {
                    palette.text
                }
            } else {
                palette.text_muted
            };
            let mut tab = div()
                .id(sub_id(&self.id, &format!("tab:{index}")))
                .relative()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(if sidebar { 9. } else { 5. }))
                .role(Role::Tab)
                .aria_label(label.clone())
                .aria_selected(is_active)
                .text_size(px(font_size))
                .line_height(px(19.))
                .font_weight(if is_active && key_size.is_some() {
                    gpui::FontWeight::MEDIUM
                } else if is_active {
                    gpui::FontWeight::SEMIBOLD
                } else {
                    gpui::FontWeight::NORMAL
                })
                .text_color(if segmented && !is_active && palette.is_dark() {
                    crate::relief::blend(rgb(color), rgb(palette.text), 0.32)
                } else {
                    rgb(color)
                })
                .cursor_pointer()
                // Give the key focus immediately, but allow the user to
                // drag off before committing a theme or device change.
                .on_mouse_down(MouseButton::Left, move |_: &MouseDownEvent, w, cx| {
                    focus.focus(w, cx);
                })
                .on_click(cx.listener(move |view, _, window, cx| {
                    select(view, index, window, cx);
                }));
            if sidebar {
                tab = tab.w_full().h(px(38.)).flex_none();
                tab = if selector.is_some() {
                    tab.pl(px(selector::LABEL_INSET)).pr(px(2.))
                } else {
                    tab.px(px(if inset_sidebar { 12. } else { 4. }))
                };
            } else if let Some((_, height)) = key_size {
                tab = tab.flex_1().h(px(height)).px(px(6.)).justify_center();
            } else {
                tab = tab
                    .h(px(if segmented { 35. } else { 34. }))
                    .justify_center()
                    .px(px(if fit {
                        13.
                    } else if navigation {
                        1.
                    } else if segmented {
                        4.
                    } else {
                        10.
                    }));
                if (segmented || navigation || plain) && !fit {
                    tab = tab.flex_1();
                }
            }
            if fit {
                tab = tab.flex_none().max_w_full();
            }
            if navigation && self.show_marker {
                let mut meter = div()
                    .flex_none()
                    .relative()
                    .w(px(if sidebar { 11. } else { 9. }))
                    .h(px(16.));
                if is_active && let Some(marker) = &marker {
                    meter = meter.child(marker.measure());
                }
                tab = tab.child(meter);
            }
            // The printed sidebar stays registered to the glass while the
            // selector slides. Its icon and lettering read one row sample.
            let leading = self.leading.get(index).and_then(Option::as_ref);
            let motion = if let Some(selector) = &selector {
                Some(if is_active { selector.active_motion() } else { ReliefMotion::default() })
            } else {
                ((navigation && !self.show_marker)
                    || (segmented && matches!(leading, Some(TabLeading::Icon(_)))))
                    .then(ReliefMotion::default)
            };
            let leading = match leading {
                Some(TabLeading::Dot(color)) => Some(
                    div()
                        .size(px(6.))
                        .rounded_full()
                        .bg(rgb(*color))
                        .into_any_element(),
                ),
                Some(TabLeading::Icon(icon)) => {
                    let icon = Icon::new(
                        icon.clone(),
                        if inset_sidebar { 16.5 } else { 13. },
                        if inset_sidebar && is_active { palette.accent } else { color },
                    );
                    let icon = if let Some(motion) = &motion {
                        icon.relief(motion.clone(), palette)
                    } else {
                        icon
                    };
                    Some(icon.into_element())
                }
                None => None,
            };
            if let Some(bank) = &bank {
                let travel = Travel::default();
                let content = div()
                    .min_w_0()
                    .max_w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(5.))
                    .children(leading.map(|icon| div().flex_none().child(icon)))
                    .child(Travel::stable_label(label.clone()));
                tab = tab
                    .child(bank.face_with_ink(index, is_active, travel.clone(), motion))
                    .child(travel.wrap(content));
            } else if let (Some(selector), Some(motion)) = (&selector, motion.as_ref()) {
                tab = tab
                    .child(selector.measure(index))
                    .relief_feedback(
                        palette,
                        is_active,
                        self.reduced_motion,
                        ReliefKind::Inscription,
                        motion.clone(),
                    )
                    .children(leading)
                    .child(label::printed_label(label.clone(), palette, motion.clone()));
            } else if let Some(motion) = motion {
                let reserve_width = fit || (!sidebar && leading.is_some());
                tab = tab
                    .relief_feedback(
                        palette,
                        is_active,
                        self.reduced_motion,
                        ReliefKind::Inscription,
                        motion.clone(),
                    )
                    .children(leading.map(|icon| motion.wrap(icon)))
                    .child(label::rail_label(
                        label.clone(),
                        if sidebar {
                            palette.text
                        } else {
                            palette.accent
                        },
                        palette,
                        motion,
                        reserve_width,
                    ));
            } else {
                tab = tab
                    .feedback_radius(palette.accent, false, self.reduced_motion, 9.)
                    .children(leading)
                    .child(div().min_w_0().truncate().child(label.clone()));
            }
            if navigation && is_active {
                let handle = self.focus.clone();
                // The list is one keyboard stop. Only the current item
                // receives its focus ring, never the entire sidebar.
                tab = tab.child(gpui::canvas(
                    |_, _, _| {},
                    move |b, _, w, _| {
                        if w.last_input_was_keyboard() && handle.is_focused(w) {
                            w.paint_quad(gpui::outline(b, rgb(palette.focus_ring), Default::default())
                                .corner_radii(px(9.)));
                        }
                    },
                ).absolute().inset_0());
            }
            row = row.child(tab);
        }
        let cancel_drag = selector.as_ref().map(selector::Selector::cancellation);
        if let Some(selector) = selector {
            let change = select.clone();
            row = row.child(selector.overlay(
                palette,
                self.reduced_motion,
                self.focus.clone(),
                cx.listener(move |view, index: &usize, window, cx| change(view, *index, window, cx)),
            ));
        }
        let root = div()
            .id(id.clone())
            .role(Role::TabList)
            .aria_label(crate::control_text("选项卡", "Tabs"))
            .relative()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .rounded(px(metrics.control_radius))
            .border_1()
            .border_color(rgba(0x00000000))
            .when_some(key_size, |d, (width, _)| {
                // The focus ring is outside the keys' hit rectangles.
                d.flex_none().w(px(width * count as f32 + 2.)).max_w_full()
            })
            .when(!navigation, |d| {
                d.focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
            })
            .track_focus(&self.focus.clone().tab_stop(true))
            .tab_index(0)
            .on_key_down(cx.listener(
                move |view: &mut V,
                      event: &KeyDownEvent,
                      window: &mut Window,
                      cx: &mut Context<V>| {
                    if cancel_drag.as_ref().is_some_and(|cancel| cancel()) {
                        window.refresh();
                        if event.keystroke.key == "escape" {
                            window.prevent_default();
                            cx.stop_propagation();
                            return;
                        }
                    }
                    let mods = &event.keystroke.modifiers;
                    if mods.control || mods.alt || mods.platform || mods.shift || count == 0 {
                        return;
                    }
                    let next = match event.keystroke.key.as_str() {
                        "up" if sidebar => step_index(active, count, -1),
                        "down" if sidebar => step_index(active, count, 1),
                        "left" => step_index(active, count, -1),
                        "right" => step_index(active, count, 1),
                        "home" => 0,
                        "end" => count.saturating_sub(1),
                        _ => return,
                    };
                    cx.stop_propagation();
                    if next != active {
                        select(view, next, window, cx);
                    }
                },
            ))
            .child(row);
        if segmented || navigation {
            return root;
        }
        if let Some(indicator) = self.custom_indicator {
            let part = 1.0 / count.max(1) as f32;
            return root.flex_none().pb(px(10.)).child(
                div()
                    .absolute()
                    .bottom_0()
                    .w(gpui::relative(part))
                    .h(px(14.))
                    .child(indicator)
                    .with_spring(
                        sub_id(&id, "underline-position"),
                        SpringAnimation::new(selection_spring())
                            .to(active as f32 * part)
                            .playback(playback)
                            .with_epsilon(0.0005),
                        |line, offset| line.left(gpui::relative(offset)),
                    ),
            );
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
                    SpringAnimation::new(selection_spring())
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
    use super::{selection_mark, step_index};

    #[gpui::test]
    fn markerless_navigation_keeps_pointer_and_keyboard_targets(cx: &mut gpui::TestAppContext) {
        use super::{Tabs, TabsVariant};
        use forma_theme::{ControlMetrics, ControlPalette};
        use gpui::{Context, FocusHandle, MouseButton, Window, div, point, prelude::*, px};
        use std::{cell::Cell, rc::Rc};

        struct Rail(FocusHandle, Rc<Cell<usize>>, TabsVariant);
        impl Render for Rail {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let tabs = Tabs::new(
                    "settings".into(),
                    vec!["输出".into(), "Klangabstimmung".into(), "歌詞".into()],
                    self.1.get(),
                    &self.0,
                    |rail: &mut Self, index, _, cx| {
                        rail.1.set(index);
                        cx.notify();
                    },
                )
                .variant(self.2)
                .section_headings(vec![(0, "播放".into()), (2, "Interface".into())])
                .show_marker(false)
                .reduced_motion(true)
                .into_element(ControlPalette::DARK, ControlMetrics::DEFAULT, cx);
                div().size_full().child(div().w(px(152.)).child(tabs))
            }
        }

        for variant in [TabsVariant::Sidebar, TabsVariant::Navigation] {
            let selected = Rc::new(Cell::new(0));
            let (_, window) =
                cx.add_window_view(|_, cx| Rail(cx.focus_handle(), selected.clone(), variant));
            let sidebar = variant == TabsVariant::Sidebar;
            let hit = |i: usize| {
                if sidebar {
                    // The second group starts after the heading and its top margin.
                    point(px(46.), px([41., 79., 154.][i]))
                } else {
                    // Check both sides of the first seam as a long label is selected.
                    point(px([48., 53., 104.][i]), px(18.))
                }
            };
            let away = point(px(200.), hit(1).y);
            let left = MouseButton::Left;
            window.simulate_mouse_down(hit(1), left, Default::default());
            assert_eq!(selected.get(), 0);
            window.simulate_mouse_move(away, left, Default::default());
            window.simulate_mouse_up(away, left, Default::default());
            assert_eq!(selected.get(), 0);
            for index in [1, 0, 2, 1] {
                window.simulate_click(hit(index), Default::default());
                assert_eq!(selected.get(), index, "{variant:?}");
            }
            for (key, expected) in [
                ("end", 2),
                ("up", if sidebar { 1 } else { 2 }),
                ("home", 0),
                ("left", 2),
                ("right", 0),
                ("down", usize::from(sidebar)),
            ] {
                window.simulate_keystrokes(key);
                assert_eq!(selected.get(), expected, "{variant:?} {key}");
            }
        }
    }

    #[gpui::test]
    fn segmented_keys_keep_their_pitch_when_selection_changes(cx: &mut gpui::TestAppContext) {
        use super::{Tabs, TabsVariant};
        use forma_theme::{ControlMetrics, ControlPalette};
        use gpui::{Context, FocusHandle, Window, div, point, prelude::*, px, size};
        use std::{cell::Cell, rc::Rc};

        struct Row(FocusHandle, Rc<Cell<usize>>);
        impl Render for Row {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let keys = Tabs::new(
                    "output".into(),
                    vec![
                        "Shared".into(),
                        "Prefer exclusive".into(),
                        "Exclusive only".into(),
                    ],
                    self.1.get(),
                    &self.0,
                    |row: &mut Self, i, _, cx| {
                        row.1.set(i);
                        cx.notify();
                    },
                )
                .variant(TabsVariant::Segmented)
                .key_size(130., 42.)
                .reduced_motion(true)
                .into_element(ControlPalette::LIGHT, ControlMetrics::DEFAULT, cx);
                div()
                    .size_full()
                    .flex()
                    .items_start()
                    .child(keys)
                    .on_children_prepainted(|b, _, _| {
                        assert_eq!(b[0].size, size(px(392.), px(44.)));
                    })
            }
        }

        let selected = Rc::new(Cell::new(0));
        let (_, cx) = cx.add_window_view(|_, cx| Row(cx.focus_handle(), selected.clone()));
        let press = point(px(190.), px(22.));
        let away = point(px(190.), px(72.));
        let left = gpui::MouseButton::Left;
        cx.simulate_mouse_down(press, left, Default::default());
        assert_eq!(selected.get(), 0, "pressing a key is still cancellable");
        cx.simulate_mouse_move(away, left, Default::default());
        cx.simulate_mouse_up(away, left, Default::default());
        assert_eq!(
            selected.get(),
            0,
            "dragging off must preserve the current selection"
        );
        for (x, expected) in [(134., 1), (264., 2), (258., 1), (128., 0)] {
            cx.simulate_click(point(px(x), px(22.)), Default::default());
            assert_eq!(selected.get(), expected);
        }
    }

    #[test]
    fn selection_mark_stays_in_bounds_during_retargeting() {
        let spans = [32., 59., 24.];
        assert_eq!(selection_mark(-0.2, &spans).1, 32.);
        assert_eq!(selection_mark(1., &spans).1, 59.);
        assert_eq!(selection_mark(3., &spans).0, 2.);
        let (_, w, h) = selection_mark(0.5, &spans);
        assert!((w - h).abs() < 0.001);
    }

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
