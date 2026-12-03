//! Token-driven menu card: a vertical stack of items with optional shortcuts
//! and separators. The caller owns the open state, the active entry and what
//! activation means; the component only renders and reports intent.
//!
//! Indices passed to callbacks are entry indices, separators included, so the
//! caller can index the same `Vec<MenuEntry>` it handed in.

use std::{cell::Cell, marker::PhantomData, rc::Rc};

use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    AnyElement, Context, Div, ElementId, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Role, Stateful, Window, div, prelude::*, px, rgb, rgba,
};

use crate::material_state::{MaterialState, MaterialSurfaceState};

/// Height of one item row.
const ROW_HEIGHT: f32 = 32.0;
/// Horizontal padding inside an item row.
const ITEM_PADDING: f32 = 12.0;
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
            material: None,
            material_state: None,
            material_opacity: 0.55,
            on_active: None,
            on_activate: None,
            transition: None,
            _view: PhantomData,
        }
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
        let container_id = self.id.clone();
        let active = self.active;
        let focus = self.focus.clone();
        let material_state = self.material_state.clone();
        let has_material = material_state.is_some() || self.material.is_some();
        let width = self.min_width;
        let notify = self.on_active.clone();
        let activate = self.on_activate.clone();
        let selectable = Rc::new(
            self.entries
                .iter()
                .map(MenuEntry::is_selectable)
                .collect::<Vec<bool>>(),
        );

        let mut container = div()
            .id(container_id.clone())
            .relative()
            .role(Role::Menu)
            .aria_label("菜单")
            .flex()
            .flex_col()
            .min_w(px(width))
            .p(px(CARD_PADDING))
            .rounded(px(metrics.control_radius))
            .bg(if self.material_state.is_some() {
                rgba(0x00000000)
            } else {
                rgb(palette.card)
            })
            .border_1()
            .border_color(if has_material {
                rgba(0x00000000)
            } else {
                rgb(palette.border)
            })
            .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
            .track_focus(&self.focus)
            .tab_index(0)
            .on_key_down({
                let selectable = selectable.clone();
                let notify = notify.clone();
                let activate = activate.clone();
                cx.listener(
                    move |view: &mut V,
                          event: &KeyDownEvent,
                          window: &mut Window,
                          cx: &mut Context<V>| {
                        match event.keystroke.key.as_str() {
                            "down" | "up" | "home" | "end" => {
                                let target = match event.keystroke.key.as_str() {
                                    "down" => step_selectable(selectable.as_slice(), active, 1),
                                    "up" => step_selectable(selectable.as_slice(), active, -1),
                                    "home" => edge_selectable(selectable.as_slice(), false),
                                    _ => edge_selectable(selectable.as_slice(), true),
                                };
                                let target = match target {
                                    Some(target) => target,
                                    None => return,
                                };
                                if Some(target) != active {
                                    if let Some(notify) = notify.as_ref() {
                                        notify(view, target, window, cx);
                                    }
                                }
                            }
                            "enter" | "space" => {
                                let index = match active {
                                    Some(index) => index,
                                    None => return,
                                };
                                if !selectable.get(index).copied().unwrap_or(false) {
                                    return;
                                }
                                if let Some(activate) = activate.as_ref() {
                                    activate(view, index, window, cx);
                                }
                            }
                            // Escape and everything else stay with the caller.
                            _ => {}
                        }
                    },
                )
            })
            .on_mouse_down(MouseButton::Left, {
                let focus = focus.clone();
                cx.listener(
                    move |_view: &mut V,
                          _event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut Context<V>| {
                        focus.focus(window, cx);
                    },
                )
            });

        if let Some(state) = material_state {
            let hovered = Rc::new(Cell::new(false));
            let state_hover = state.clone();
            let state_down = state.clone();
            let state_up = state.clone();
            let state_out = state.clone();
            let hovered_hover = hovered.clone();
            let hovered_up = hovered.clone();
            let focus_hover = focus.clone();
            let focus_up = focus.clone();
            let focus_out = focus.clone();
            container = container
                .on_hover(cx.listener(move |_view: &mut V, hovered_now, window, cx| {
                    hovered_hover.set(*hovered_now);
                    let next = if *hovered_now {
                        MaterialSurfaceState::Hover
                    } else if focus_hover.is_focused(window) {
                        MaterialSurfaceState::Focus
                    } else {
                        MaterialSurfaceState::Idle
                    };
                    state_hover.animate(next, cx);
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_view: &mut V, _: &MouseDownEvent, _window, cx| {
                        state_down.animate(MaterialSurfaceState::Press, cx);
                    }),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |_view: &mut V, _: &MouseUpEvent, window, cx| {
                        let next = if focus_up.is_focused(window) {
                            MaterialSurfaceState::Focus
                        } else if hovered_up.get() {
                            MaterialSurfaceState::Hover
                        } else {
                            MaterialSurfaceState::Idle
                        };
                        state_up.animate(next, cx);
                    }),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(move |_view: &mut V, _: &MouseUpEvent, window, cx| {
                        let next = if focus_out.is_focused(window) {
                            MaterialSurfaceState::Focus
                        } else {
                            MaterialSurfaceState::Idle
                        };
                        state_out.animate(next, cx);
                    }),
                );
            container = container.child(state.layer(metrics.control_radius));
        } else if let Some(material) = self.material {
            container = container.child(
                div()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .size_full()
                    .rounded(px(metrics.control_radius))
                    .overflow_hidden()
                    .opacity(self.material_opacity)
                    .child(material),
            );
        }

        for (index, entry) in self.entries.iter().enumerate() {
            match entry {
                MenuEntry::Separator => {
                    container = container.child(
                        div()
                            .h(px(1.0))
                            .mx(px(SEPARATOR_MARGIN))
                            .my(px(SEPARATOR_MARGIN))
                            .bg(rgb(palette.border)),
                    );
                }
                MenuEntry::Item(item) => {
                    let is_active = active == Some(index);
                    let enabled = !item.disabled;
                    let mut row = div()
                        .id(ElementId::Name(
                            format!("{container_id:?}:item:{index}").into(),
                        ))
                        .role(Role::MenuItem)
                        .aria_label(item.label.clone())
                        .aria_selected(is_active)
                        .h(px(ROW_HEIGHT))
                        .px(px(ITEM_PADDING))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(12.0))
                        .rounded(px(metrics.control_radius))
                        .text_size(px(metrics.body_size))
                        .text_color(rgb(if enabled {
                            palette.text
                        } else {
                            palette.text_muted
                        }))
                        .when(is_active, |row| row.bg(rgb(palette.surface_hover)))
                        .child(div().flex_1().truncate().child(item.label.clone()));

                    if !item.shortcut.is_empty() {
                        row = row.child(
                            div()
                                .text_size(px(metrics.meta_size))
                                .text_color(rgb(palette.text_muted))
                                .child(item.shortcut.clone()),
                        );
                    }

                    if enabled {
                        if !is_active {
                            row = row.hover(move |style| style.bg(rgb(palette.surface_hover)));
                            if let Some(notify) = notify.clone() {
                                row = row.on_mouse_move(cx.listener(
                                    move |view: &mut V,
                                          _event: &MouseMoveEvent,
                                          window: &mut Window,
                                          cx: &mut Context<V>| {
                                        notify(view, index, window, cx);
                                    },
                                ));
                            }
                        }
                        row = row.cursor_pointer().on_mouse_down(MouseButton::Left, {
                            let focus = focus.clone();
                            let activate = activate.clone();
                            cx.listener(
                                move |view: &mut V,
                                      _event: &MouseDownEvent,
                                      window: &mut Window,
                                      cx: &mut Context<V>| {
                                    focus.focus(window, cx);
                                    if let Some(activate) = activate.as_ref() {
                                        activate(view, index, window, cx);
                                    }
                                },
                            )
                        });
                    } else {
                        row = row.opacity(0.4);
                    }

                    container = container.child(row);
                }
            }
        }

        if let Some(progress) = self.transition {
            container.opacity(progress)
        } else {
            container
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
