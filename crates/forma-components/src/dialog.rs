//! Modal dialog.
//!
//! The component renders a full-stage scrim plus a centered card panel. It does
//! not own open/closed state or focus: the caller renders it only while open and
//! focuses the dialog handle when opening. The scrim deliberately ignores
//! clicks so an accidental press outside the panel cannot dismiss the dialog;
//! Escape and caller provided close actions are the ways out.

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::{
    AnyElement, Animation, AnimationExt, Context, Div, ElementId, FocusHandle, IntoElement,
    KeyDownEvent, MouseButton, Role, Stateful, Window, div, ease_out_quint, prelude::*, px, rgb, rgba,
};
use forma_theme::{ControlMetrics, ControlPalette, RadiusScale};

use crate::GlassSheet;
use crate::material_state::{MaterialState, MaterialSurfaceState};
use crate::support::sub_id;

pub struct Dialog<V> {
    id: ElementId,
    title: String,
    body: Option<String>,
    extra: Option<AnyElement>,
    width: f32,
    actions: Vec<AnyElement>,
    material: Option<AnyElement>,
    glass: Option<GlassSheet>,
    glass_backing: bool,
    material_state: Option<MaterialState>,
    material_opacity: f32,
    focus: FocusHandle,
    on_close: Option<Rc<dyn Fn(&mut V, &mut Window, &mut Context<V>) + 'static>>,
    transition: Option<f32>,
}

impl<V: 'static> Dialog<V> {
    pub fn new(id: ElementId, title: impl Into<String>, focus: &FocusHandle) -> Self {
        Self {
            id,
            title: title.into(),
            body: None,
            extra: None,
            width: 380.0,
            actions: Vec::new(),
            material: None,
            glass: None,
            glass_backing: false,
            material_state: None,
            material_opacity: 0.55,
            focus: focus.clone(),
            on_close: None,
            transition: None,
        }
    }

    pub fn body(mut self, body: impl Into<String>) -> Self {
        self.body = Some(body.into());
        self
    }

    pub fn content(mut self, element: impl IntoElement) -> Self {
        self.extra = Some(element.into_any_element());
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Child of the right-aligned actions row, typically a `Button`.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }

    /// Optional background layer painted behind the panel content (for example
    /// a `MaterialSurface` entity wrapped in a sized div).
    pub fn material(mut self, material: impl IntoElement) -> Self {
        self.material = Some(material.into_any_element());
        self
    }

    pub fn glass(mut self, glass: GlassSheet) -> Self {
        self.glass = Some(glass);
        self
    }

    /// Keep dense text legible over album grids, including when no sampled
    /// backdrop is available. Preserve the glass layer and its rounded rim.
    pub fn backed_glass(mut self, glass: GlassSheet) -> Self {
        self.glass = Some(glass);
        self.glass_backing = true;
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

    pub fn on_close(
        mut self,
        handler: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }

    pub fn transition(mut self, progress: f32) -> Self {
        self.transition = Some(progress.clamp(0.0, 1.0));
        self
    }

    /// Present the settled dialog immediately when system animations are disabled.
    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        if reduced {
            self.transition = Some(1.0);
        }
        self
    }

    pub fn into_element(
        self,
        palette: ControlPalette,
        metrics: ControlMetrics,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        let Self {
            id,
            title,
            body,
            extra,
            width,
            actions,
            material,
            glass,
            glass_backing,
            material_state,
            material_opacity,
            focus,
            on_close,
            transition,
        } = self;
        let enter = sub_id(&id, "enter");
        let panel_id = sub_id(&id, "panel");
        let dialog_label = title.clone();

        let mut root = div()
            .id(id)
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(palette.canvas << 8 | 0xb8))
            .occlude()
            .track_focus(&focus)
            .tab_index(0);

        if let Some(on_close) = on_close {
            root = root.on_key_down(cx.listener(
                move |view: &mut V,
                      event: &KeyDownEvent,
                      window: &mut Window,
                      cx: &mut Context<V>| {
                    if event.keystroke.key.as_str() == "escape" {
                        on_close(view, window, cx);
                        cx.stop_propagation();
                    }
                },
            ));
        }

        let mut content = div().relative().flex().flex_col().gap(px(10.0)).child(
            div()
                .text_size(px(metrics.title_size))
                .text_color(rgb(palette.text))
                .child(title),
        );
        if let Some(body) = body {
            content = content.child(
                div()
                    .text_size(px(metrics.body_size))
                    .text_color(rgb(palette.text_muted))
                    .child(body),
            );
        }
        if let Some(extra) = extra {
            content = content.child(extra);
        }
        if !actions.is_empty() {
            let mut row = div()
                .flex()
                .flex_row()
                .items_center()
                .justify_end()
                .gap(px(8.0));
            for action in actions {
                row = row.child(action);
            }
            content = content.child(row);
        }

        let nonopaque = material_state.is_some() || glass.is_some();
        let radius = if glass.is_some() { RadiusScale::SHEET } else { metrics.card_radius };
        let mut panel = div()
            .id(panel_id)
            .role(Role::Dialog)
            .aria_label(dialog_label)
            .relative()
            .flex()
            .flex_col()
            .w(px(width))
            .p(px(metrics.card_padding))
            .rounded(px(radius))
            .bg(if glass_backing {
                rgba(palette.card << 8 | 0xee)
            } else if nonopaque {
                rgba(0x00000000)
            } else {
                rgb(palette.card)
            })
            .border_1()
            .border_color(if nonopaque {
                rgba(0x00000000)
            } else {
                rgb(palette.border)
            });

        if let Some(glass) = glass {
            panel = panel.child(glass.background(palette));
        }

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
            panel = panel
                .on_hover(cx.listener(move |_: &mut V, hovered_now, window, cx| {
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
                    cx.listener(move |_: &mut V, _: &gpui::MouseDownEvent, _window, cx| {
                        state_down.animate(MaterialSurfaceState::Press, cx);
                    }),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |_: &mut V, _: &gpui::MouseUpEvent, window, cx| {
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
                    cx.listener(move |_: &mut V, _: &gpui::MouseUpEvent, window, cx| {
                        let next = if focus_out.is_focused(window) {
                            MaterialSurfaceState::Focus
                        } else {
                            MaterialSurfaceState::Idle
                        };
                        state_out.animate(next, cx);
                    }),
                )
                .child(state.layer(metrics.card_radius));
        } else if let Some(material) = material {
            panel = panel.child(
                div()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .size_full()
                    .overflow_hidden()
                    .rounded(px(metrics.card_radius))
                    .opacity(material_opacity)
                    .child(material),
            );
        }

        let panel = panel.child(content);
        let panel = if let Some(progress) = transition {
            panel.opacity(progress).into_any_element()
        } else {
            panel.with_animation(
                enter,
                Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()),
                |panel: Stateful<Div>, t| panel.opacity(t),
            )
            .into_any_element()
        };

        // The scrim intentionally has no mouse handler: only Escape and the
        // caller's own close actions dismiss the dialog.
        root.child(panel)
    }
}
