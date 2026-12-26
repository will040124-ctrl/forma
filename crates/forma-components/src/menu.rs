//! Token-driven menu card: a vertical stack of items with optional shortcuts
//! and separators. The caller owns the open state, the active entry and what
//! activation means; the component only renders and reports intent.
//!
//! Indices passed to callbacks are entry indices, separators included, so the
//! caller can index the same `Vec<MenuEntry>` it handed in.

pub(crate) mod popup;

use std::{marker::PhantomData, rc::Rc};

use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    AnyElement, Context, Div, ElementId, FocusHandle, KeyDownEvent, MouseButton, MouseMoveEvent,
    Role, Stateful, Window, div, prelude::*, px, rgb, rgba,
};

use crate::{material_state::MaterialState, support::sub_id};
use popup::Popup;

/// Vertical margin around a separator.
const SEPARATOR_MARGIN: f32 = 4.0;
/// Card padding around the item stack.
const CARD_PADDING: f32 = 4.0;
/// Fallback width when the caller never calls `min_width`.
const DEFAULT_MIN_WIDTH: f32 = 200.0;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MenuItem {
    pub label: String,
    pub shortcut: String,
    pub disabled: bool,
}

impl MenuItem {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            shortcut: String::new(),
            disabled: false,
        }
    }

    pub fn shortcut(mut self, shortcut: impl Into<String>) -> Self {
        self.shortcut = shortcut.into();
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

#[derive(Clone, Debug)]
pub enum MenuEntry {
    Item(MenuItem),
    Separator,
}

impl MenuEntry {
    pub fn item(label: impl Into<String>) -> Self {
        Self::Item(MenuItem::new(label))
    }

    pub fn separator() -> Self {
        Self::Separator
    }

    /// Shortcut label; a no-op for separators.
    pub fn shortcut(mut self, shortcut: impl Into<String>) -> Self {
        if let Self::Item(item) = &mut self {
            item.shortcut = shortcut.into();
        }
        self
    }

    /// Disabled flag; a no-op for separators.
    pub fn disabled(mut self, disabled: bool) -> Self {
        if let Self::Item(item) = &mut self {
            item.disabled = disabled;
        }
        self
    }

    /// Whether keyboard navigation and activation may land on this entry.
    pub fn is_selectable(&self) -> bool {
        matches!(self, Self::Item(item) if !item.disabled)
    }
}

/// The next selectable entry from `active` in `delta` steps, wrapping around.
/// `None` when no entry is selectable at all.
fn step_selectable(selectable: &[bool], active: Option<usize>, delta: isize) -> Option<usize> {
    let len = selectable.len();
    if len == 0 || delta == 0 {
        return None;
    }
    let len_i = len as isize;
    let mut cursor = match active {
        Some(index) => index.min(len - 1) as isize,
        // Walking forward starts just before the first entry, walking backward
        // just past the last one, so the first probe wraps onto the edge.
        None if delta > 0 => -1,
        None => len_i,
    };
    for _ in 0..len {
        cursor = (cursor + delta).rem_euclid(len_i);
        if selectable[cursor as usize] {
            return Some(cursor as usize);
        }
    }
    None
}

/// First (`from_end == false`) or last selectable entry.
fn edge_selectable(selectable: &[bool], from_end: bool) -> Option<usize> {
    if from_end {
        selectable.iter().rposition(|entry| *entry)
    } else {
        selectable.iter().position(|entry| *entry)
    }
}

pub struct Menu<V> {
    id: ElementId,
    entries: Vec<MenuEntry>,
    active: Option<usize>,
    focus: FocusHandle,
    min_width: f32,
    enabled: bool,
    reduced_motion: bool,
    material: Option<AnyElement>,
    material_state: Option<MaterialState>,
    material_opacity: f32,
    on_active: Option<Rc<dyn Fn(&mut V, usize, &mut Window, &mut Context<V>)>>,
    on_activate: Option<Rc<dyn Fn(&mut V, usize, &mut Window, &mut Context<V>)>>,
    transition: Option<f32>,
    _view: PhantomData<fn(&mut V)>,
}

impl<V: 'static> Menu<V> {
    pub fn new(
        id: ElementId,
        entries: Vec<MenuEntry>,
        active: Option<usize>,
        focus: &FocusHandle,
    ) -> Self {
        Self {
            id,
            entries,
            active,
            focus: focus.clone(),
            min_width: DEFAULT_MIN_WIDTH,
            enabled: true,
            reduced_motion: false,
            material: None,
            material_state: None,
            material_opacity: 0.55,
            on_active: None,
            on_activate: None,
            transition: None,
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

    pub fn min_width(mut self, min_width: f32) -> Self {
        self.min_width = min_width.max(80.0);
        self
    }

    pub fn material(mut self, material: impl IntoElement) -> Self {
        self.material = Some(material.into_any_element());
        self
    }

    pub fn material_opacity(mut self, opacity: f32) -> Self {
        self.material_opacity = opacity.clamp(0.0, 1.0);
        self
    }

    pub fn material_state(mut self, state: MaterialState) -> Self {
        self.material_state = Some(state);
        self
    }

    /// Called when the pointer enters an item and when the keyboard moves the
    /// active entry.
    pub fn on_active(
        mut self,
        handler: impl Fn(&mut V, usize, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_active = Some(Rc::new(handler));
        self
    }

    /// Called when an enabled item is clicked or activated with Enter / Space.
    pub fn on_activate(
        mut self,
        handler: impl Fn(&mut V, usize, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_activate = Some(Rc::new(handler));
        self
    }

    pub fn transition(mut self, progress: f32) -> Self {
        self.transition = Some(progress.clamp(0.0, 1.0));
        self
    }

    pub fn into_element(
        self,
        palette: ControlPalette,
        metrics: ControlMetrics,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        let style = Popup {
            palette,
            metrics,
            reduced: self.reduced_motion || cx.reduce_motion(),
        };
        let selectable: Vec<_> = self.entries.iter().map(MenuEntry::is_selectable).collect();
        let active = self
            .active
            .filter(|&index| selectable.get(index) == Some(&true));
        let enabled = self.enabled && selectable.contains(&true);
        let focus = self.focus;
        let mut panel = div()
            .id(self.id.clone())
            .relative()
            .occlude()
            .role(Role::Menu)
            .aria_label(crate::control_text("菜单", "Menu"))
            .flex()
            .flex_col()
            .min_w(px(self.min_width))
            .p(px(CARD_PADDING))
            .rounded(px(metrics.control_radius))
            .border_1()
            .border_color(rgba(0));
        if enabled {
            let notify = self.on_active.clone();
            let activate = self.on_activate.clone();
            let down = focus.clone();
            panel = panel
                .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
                .tab_index(0)
                .track_focus(&focus.clone().tab_stop(true))
                .on_mouse_down(MouseButton::Left, move |_, w, cx| down.focus(w, cx))
                .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.modifiers.modified() {
                        return;
                    }
                    let key = event.keystroke.key.as_str();
                    let target = match key {
                        "down" => step_selectable(&selectable, active, 1),
                        "up" => step_selectable(&selectable, active, -1),
                        "home" => edge_selectable(&selectable, false),
                        "end" => edge_selectable(&selectable, true),
                        "enter" | "space" => {
                            if let Some(index) = active {
                                cx.stop_propagation();
                                if !event.is_held
                                    && let Some(activate) = &activate
                                {
                                    activate(view, index, window, cx);
                                }
                            }
                            return;
                        }
                        // Escape belongs to the caller that owns the overlay.
                        _ => return,
                    };
                    cx.stop_propagation();
                    if target != active
                        && let (Some(index), Some(notify)) = (target, &notify)
                    {
                        notify(view, index, window, cx);
                    }
                }));
        } else {
            panel = panel.aria_description(crate::control_text("已禁用", "Disabled"));
        }

        if self.material_state.is_none()
            && let Some(material) = self.material
        {
            panel = panel.bg(rgb(palette.card)).child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(metrics.control_radius))
                    .overflow_hidden()
                    .opacity(self.material_opacity)
                    .child(material),
            );
        } else {
            panel = style.surface(
                panel,
                sub_id(&self.id, "glass"),
                &focus,
                self.material_state,
                enabled,
            );
        }

        for (index, entry) in self.entries.into_iter().enumerate() {
            match entry {
                MenuEntry::Separator => {
                    panel = panel.child(
                        div()
                            .h(px(1.))
                            .mx(px(SEPARATOR_MARGIN))
                            .my(px(SEPARATOR_MARGIN))
                            .bg(rgb(palette.border).opacity(0.65)),
                    );
                }
                MenuEntry::Item(mut item) => {
                    item.disabled |= !enabled;
                    let can_click = !item.disabled;
                    let current = active == Some(index);
                    let mut row = style.row(
                        sub_id(&self.id, &format!("item:{index}")),
                        Role::MenuItem,
                        item,
                        current,
                    );
                    if can_click {
                        if !current && let Some(notify) = self.on_active.clone() {
                            row = row.on_mouse_move(cx.listener(
                                move |view, e: &MouseMoveEvent, w, cx| {
                                    if e.pressed_button.is_none() {
                                        notify(view, index, w, cx);
                                    }
                                },
                            ));
                        }
                        let activate = self.on_activate.clone();
                        row = row.on_click(cx.listener(move |view, _, window, cx| {
                            if let Some(activate) = &activate {
                                activate(view, index, window, cx);
                            }
                        }));
                    }
                    panel = panel.child(row);
                }
            }
        }
        if let Some(progress) = self.transition {
            panel.opacity(progress)
        } else {
            panel
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{edge_selectable, step_selectable};

    #[test]
    fn navigation_skips_separators_and_disabled_entries() {
        // enabled, separator, disabled, enabled
        let selectable = [true, false, false, true];
        assert_eq!(step_selectable(&selectable, Some(0), 1), Some(3));
        assert_eq!(step_selectable(&selectable, Some(3), 1), Some(0));
        assert_eq!(step_selectable(&selectable, Some(0), -1), Some(3));
        assert_eq!(step_selectable(&selectable, Some(3), -1), Some(0));
    }

    #[test]
    fn navigation_wraps_from_both_edges() {
        let selectable = [true, false, false, true];
        assert_eq!(step_selectable(&selectable, None, 1), Some(0));
        assert_eq!(step_selectable(&selectable, None, -1), Some(3));
        // A single selectable entry is also its own target.
        let single = [false, true, false];
        assert_eq!(step_selectable(&single, Some(1), 1), Some(1));
    }

    #[test]
    fn navigation_reports_nothing_when_no_entry_is_selectable() {
        assert_eq!(step_selectable(&[false, false], Some(0), 1), None);
        assert_eq!(step_selectable(&[], None, 1), None);
        assert_eq!(edge_selectable(&[false, false], false), None);
        assert_eq!(edge_selectable(&[], true), None);
    }

    #[test]
    fn edges_land_on_the_nearest_selectable_entry() {
        let selectable = [false, true, false, true, false];
        assert_eq!(edge_selectable(&selectable, false), Some(1));
        assert_eq!(edge_selectable(&selectable, true), Some(3));
    }
}
