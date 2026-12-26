use std::{cell::Cell, marker::PhantomData, rc::Rc};

use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Anchor, AnchoredPositionMode, Bounds, ClickEvent, Context, Div, ElementId, FocusHandle,
    KeyDownEvent, LineCap, LineJoin, MouseButton, MouseDownEvent, PathBuilder, PathStyle, Pixels,
    Role, Stateful, StrokeOptions, Window, anchored, canvas, deferred, div, point, prelude::*, px,
    rgb, rgba, size,
};

use crate::{
    ControlFeedback, GlassSheet, MenuItem, ReliefKind, ReliefMotion, material_state::MaterialState,
    menu::popup::Popup, relief::Cap, support::sub_id,
};
use forma_material::GlassTier;

const HEIGHT: f32 = 34.;

/// Dropdown select. Open state, options and the current selection are owned by
/// the caller, which is expected to close the popup from `on_select`.
/// Longer lists scroll inside the fixed glass panel.
pub struct Select<V> {
    id: ElementId,
    options: Vec<String>,
    selected: Option<usize>,
    open: bool,
    focus: FocusHandle,
    width: f32,
    placeholder: String,
    error: bool,
    enabled: bool,
    reduced_motion: bool,
    material_state: Option<MaterialState>,
    on_toggle: Option<Rc<dyn Fn(&mut V, &mut Window, &mut Context<V>)>>,
    highlight: Option<usize>,
    on_highlight: Option<Rc<dyn Fn(&mut V, usize, &mut Window, &mut Context<V>)>>,
    on_select: Option<Rc<dyn Fn(&mut V, usize, &mut Window, &mut Context<V>)>>,
    _view: PhantomData<fn(&mut V)>,
}

impl<V: 'static> Select<V> {
    pub fn new(
        id: ElementId,
        options: Vec<String>,
        selected: Option<usize>,
        open: bool,
        focus: &FocusHandle,
    ) -> Self {
        Self {
            id,
            options,
            selected,
            open,
            focus: focus.clone(),
            width: 200.0,
            placeholder: crate::control_text("请选择", "Select").to_string(),
            error: false,
            enabled: true,
            reduced_motion: false,
            material_state: None,
            on_toggle: None,
            highlight: None,
            on_highlight: None,
            on_select: None,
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

    pub fn width(mut self, width: f32) -> Self {
        self.width = width.max(80.0);
        self
    }

    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    pub fn error(mut self, error: bool) -> Self {
        self.error = error;
        self
    }

    pub fn material_state(mut self, state: MaterialState) -> Self {
        self.material_state = Some(state);
        self
    }

    pub fn on_toggle(
        mut self,
        handler: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }

    /// Enable preview while navigating. Keep the tentative index separately
    /// and clear it on toggle or selection. Enter and Space commit it, while
    /// Escape, Tab and outside clicks close the popup without committing.
    /// Without this binding arrow keys still call `on_select` immediately.
    pub fn on_highlight(
        mut self,
        index: Option<usize>,
        handler: impl Fn(&mut V, usize, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.highlight = index;
        self.on_highlight = Some(Rc::new(handler));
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
        let enabled = self.enabled && !self.options.is_empty();
        let open = self.open && enabled;
        let style = Popup {
            palette,
            metrics,
            reduced: self.reduced_motion || cx.reduce_motion(),
        };
        let count = self.options.len();
        let selected = self.selected.filter(|index| *index < count);
        let highlight = self.highlight.filter(|index| *index < count).or(selected);
        let label = selected
            .map(|i| self.options[i].clone())
            .unwrap_or(self.placeholder);
        let ink = if selected.is_some() {
            palette.text
        } else {
            palette.text_muted
        };
        let motion = ReliefMotion::default();
        let trigger_id = sub_id(&self.id, "trigger");
        let hit = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let measure = hit.clone();
        let mut trigger = div()
            .id(trigger_id.clone())
            .relative()
            .role(Role::ComboBox)
            .aria_label(label.clone())
            .aria_description(if self.error {
                crate::control_text("输入有误", "Invalid input")
            } else if !enabled {
                crate::control_text("已禁用", "Disabled")
            } else {
                ""
            })
            .aria_expanded(open)
            .h(px(HEIGHT))
            .flex_none()
            .min_w_0()
            .border_1()
            .border_color(if self.error {
                rgb(palette.error)
            } else {
                rgba(0)
            })
            .pl(px(10.))
            .pr(px(5.))
            .flex()
            .items_center()
            .gap(px(7.))
            .rounded(px(metrics.control_radius))
            .line_height(px(20.))
            .text_size(px(metrics.body_size))
            .text_color(rgb(ink))
            .block_mouse_except_scroll()
            .child(
                GlassSheet::new(sub_id(&trigger_id, "glass"), GlassTier::Card)
                    .radius(metrics.control_radius)
                    .reduced_motion(style.reduced)
                    .background(palette),
            );
        if enabled {
            let focus = self.focus.clone();
            let click = self.on_toggle.clone();
            let toggle = self.on_toggle.clone();
            let preview = self.on_highlight;
            let select = self.on_select.clone();
            trigger = trigger
                .cursor_pointer()
                .tab_index(0)
                .track_focus(&focus.clone().tab_stop(true))
                .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
                .relief_feedback_with_focus(
                    palette,
                    open,
                    style.reduced,
                    ReliefKind::Inscription,
                    motion.clone(),
                    &focus,
                )
                .on_mouse_down(MouseButton::Left, move |_, w, cx| focus.focus(w, cx))
                .on_click(cx.listener(move |view, event: &ClickEvent, w, cx| {
                    // The controlled combo handles Space and Enter on key-down.
                    // Do not toggle twice when GPUI synthesizes a key-up click.
                    if !matches!(event, ClickEvent::Keyboard(_))
                        && let Some(toggle) = &click
                    {
                        toggle(view, w, cx);
                    }
                }))
                .on_key_down(cx.listener(move |view, event: &KeyDownEvent, w, cx| {
                    let key = event.keystroke.key.as_str();
                    if event.keystroke.modifiers.modified() && key != "tab" {
                        return;
                    }
                    let action = key_action(key, open, highlight, count);
                    if action == Action::Ignore {
                        return;
                    }
                    if key != "tab" {
                        cx.stop_propagation();
                    }
                    match action {
                        Action::Toggle if !event.is_held => {
                            if open
                                && preview.is_some()
                                && matches!(key, "space" | "enter")
                                && let Some(commit) = &select
                            {
                                commit(view, highlight.unwrap_or(0), w, cx);
                            } else if let Some(toggle) = &toggle {
                                toggle(view, w, cx);
                            }
                        }
                        Action::Pick(index) if Some(index) != highlight => {
                            if let Some(update) = preview.as_ref().or(select.as_ref()) {
                                update(view, index, w, cx);
                            }
                        }
                        _ => {}
                    }
                }));
        } else {
            trigger = trigger.opacity(0.48);
        }
        let text = motion.lettering(label.clone(), ink, palette);
        trigger = trigger
            .when(open, |d| {
                d.child(
                    canvas(move |bounds, _, _| measure.set(bounds), |_, _, _, _| ())
                        .absolute()
                        .inset_0(),
                )
            })
            .child(div().flex_1().min_w_0().child(motion.wrap(text)))
            .child(chevron(motion, palette));
        let mut root = div()
            .id(self.id)
            .relative()
            .w(px(self.width))
            .flex()
            .flex_col()
            .child(trigger);
        if open {
            let focus = self.focus.clone();
            let mut panel = div()
                .id(sub_id(&trigger_id, "popup"))
                .relative()
                .role(Role::ListBox)
                .aria_label(label)
                .occlude()
                .w(px(self.width))
                .p(px(4.))
                .rounded(px(metrics.control_radius))
                .on_mouse_down(MouseButton::Left, move |_, w, cx| focus.focus(w, cx))
                .on_mouse_down_out(cx.listener(move |view, event: &MouseDownEvent, w, cx| {
                    // The trigger handles its own click, including drag-out cancellation.
                    if !hit.get().contains(&event.position)
                        && let Some(close) = &self.on_toggle
                    {
                        close(view, w, cx);
                    }
                }));
            panel = style.surface(
                panel,
                sub_id(&trigger_id, "panel-glass"),
                &self.focus,
                self.material_state,
                true,
            );
            let mut list = div()
                .id(sub_id(&trigger_id, "choices"))
                .max_h(px(232.))
                .overflow_y_scroll()
                .flex()
                .flex_col();
            for (index, option) in self.options.into_iter().enumerate() {
                let select = self.on_select.clone();
                let row = style
                    .row(
                        sub_id(&trigger_id, &format!("option:{index}")),
                        Role::ListBoxOption,
                        MenuItem::new(option),
                        highlight == Some(index),
                    )
                    .on_click(cx.listener(move |view, _, w, cx| {
                        if let Some(select) = &select {
                            select(view, index, w, cx);
                        }
                    }));
                list = list.child(row);
            }
            // Deferred painting clears surrounding scroll clips. The anchor
            // can flip above the trigger without covering the trigger itself.
            let button = Bounds::new(point(px(0.), px(0.)), size(px(self.width), px(HEIGHT)));
            root = root.child(deferred(
                anchored()
                    .position_mode(AnchoredPositionMode::Local)
                    .attach(button, Anchor::BottomLeft)
                    .offset(point(px(0.), px(4.)))
                    .child(panel.child(Choices { list, highlight })),
            ));
        }
        root
    }
}

// Keep scrolling local to the open popup. Only move when the active index
// changes, so hovering or repainting never cancels manual wheel scrolling.
#[derive(gpui::IntoElement)]
struct Choices {
    list: Stateful<Div>,
    highlight: Option<usize>,
}

impl gpui::RenderOnce for Choices {
    fn render(self, window: &mut Window, _: &mut gpui::App) -> impl IntoElement {
        let scroll = window.with_global_id("choices-viewport".into(), |id, window| {
            window.with_element_state(
                id,
                |prior: Option<(gpui::ScrollHandle, Option<usize>)>, _| {
                    let (handle, previous) = prior.unwrap_or_default();
                    if self.highlight != previous
                        && let Some(index) = self.highlight
                    {
                        handle.scroll_to_item(index);
                    }
                    (handle.clone(), (handle, self.highlight))
                },
            )
        });
        self.list.track_scroll(&scroll)
    }
}

fn chevron(motion: ReliefMotion, palette: ControlPalette) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            let pose = motion.pose();
            let mut cap = Cap::neutral(palette);
            cap.pressure = pose.depth;
            cap.hover = pose.hover;
            cap.paint(bounds, 6., w);
            let travel = if pose.reduced {
                0.
            } else {
                0.3 * pose.depth + 0.4 * pose.press
            };
            let centre = bounds.center() + point(px(0.), px(travel));
            let slope = px(1.95 * (1. - 2. * pose.selection));
            let mut glyph = PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
                line_width: 1.65,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Default::default()
            }));
            glyph.move_to(centre + point(px(-4.), -slope));
            glyph.line_to(centre + point(px(0.), slope));
            glyph.line_to(centre + point(px(4.), -slope));
            motion.paint_paths(w, &[glyph.build().ok()], palette.text, 1., palette);
        },
    )
    .size(px(22.))
    .flex_none()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Ignore,
    Toggle,
    Pick(usize),
}

fn key_action(key: &str, open: bool, selected: Option<usize>, count: usize) -> Action {
    use Action::*;
    if count == 0 {
        return Ignore;
    }
    let selected = selected.filter(|i| *i < count);
    match key {
        "space" | "enter" => Toggle,
        "tab" | "escape" if open => Toggle,
        "up" | "down" if !open => Toggle,
        "up" if open => Pick(selected.map_or(0, |i| i.saturating_sub(1))),
        "down" if open => Pick(selected.map_or(0, |i| (i + 1).min(count - 1))),
        "home" if open => Pick(0),
        "end" if open => Pick(count - 1),
        _ => Ignore,
    }
}

#[cfg(test)]
mod tests {
    use super::{Action::*, key_action};

    #[test]
    fn keys_open_close_and_clamp_without_selecting_on_escape() {
        assert_eq!(key_action("down", false, Some(1), 3), Toggle);
        assert_eq!(key_action("down", true, Some(1), 3), Pick(2));
        assert_eq!(key_action("down", true, Some(2), 3), Pick(2));
        assert_eq!(key_action("down", true, Some(8), 3), Pick(0));
        assert_eq!(key_action("up", true, None, 3), Pick(0));
        assert_eq!(key_action("end", true, None, 3), Pick(2));
        assert_eq!(key_action("escape", true, Some(0), 3), Toggle);
        assert_eq!(key_action("escape", false, Some(0), 3), Ignore);
        assert_eq!(key_action("enter", false, None, 0), Ignore);
    }
}
