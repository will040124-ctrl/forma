//! Anchored popover panel.
//!
//! The caller decides where the panel mounts and when it is visible; mounting
//! the element is what triggers the one-shot entrance animation.

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::{
    AnyElement, Div, ElementId, IntoElement, KeyDownEvent, Role, Window, div, ease_out_quint,
    prelude::*, px, rgb, rgba, Animation, AnimationExt, App,
};
use forma_theme::{ControlMetrics, ControlPalette};

use crate::material_state::{MaterialState, MaterialSurfaceState};
use crate::support::sub_id;

/// Card panel with an optional title/body, an optional material background
/// layer and caller provided action rows.
pub struct Popover {
    id: ElementId,
    title: Option<String>,
    body: Option<String>,
    width: f32,
    material: Option<AnyElement>,
    material_state: Option<MaterialState>,
    material_opacity: f32,
    children: Vec<AnyElement>,
    on_dismiss: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    transition: Option<f32>,
}

impl Popover {
    pub fn new(id: ElementId) -> Self {
        Self {
            id,
            title: None,
            body: None,
            width: 280.0,
            material: None,
            material_state: None,
            material_opacity: 0.55,
            children: Vec::new(),
            on_dismiss: None,
            transition: None,
        }
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn body(mut self, body: impl Into<String>) -> Self {
        self.body = Some(body.into());
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Vertical child placed under the body, typically a row of actions.
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }

    /// Optional background layer painted behind the content (for example a
    /// `MaterialSurface` entity wrapped in a sized div).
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

    pub fn transition(mut self, progress: f32) -> Self {
        self.transition = Some(progress.clamp(0.0, 1.0));
        self
    }

    /// Called when Escape bubbles out of the popover's focused content.
    pub fn on_dismiss(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(handler));
        self
    }

    pub fn into_element(
        self,
        palette: ControlPalette,
        metrics: ControlMetrics,
    ) -> impl IntoElement {
        let enter = sub_id(&self.id, "enter");
        let panel_id = sub_id(&self.id, "panel");
        let panel_label = self.title.clone().unwrap_or_default();
        let material_state = self.material_state.clone();
        let dismiss = self.on_dismiss.clone();

        let mut content = div().relative().flex().flex_col().gap(px(10.0));
        if let Some(title) = self.title {
            content = content.child(
                div()
                    .text_size(px(metrics.body_size))
                    .text_color(rgb(palette.text))
                    .child(title),
            );
        }
        if let Some(body) = self.body {
            content = content.child(
                div()
                    .text_size(px(metrics.meta_size))
                    .text_color(rgb(palette.text_muted))
                    .line_height(px(metrics.meta_size * 1.5))
                    .child(body),
            );
        }
        for child in self.children {
            content = content.child(child);
        }

        let mut panel = div()
            .id(panel_id)
            .role(Role::Pane)
            .aria_label(panel_label)
            .relative()
            .flex()
            .flex_col()
            .w(px(self.width))
            .p(px(metrics.card_padding))
            .rounded(px(metrics.card_radius))
            .bg(if material_state.is_some() {
                rgba(0x00000000)
            } else {
                rgb(palette.card)
            })
            .border_1()
            .border_color(if material_state.is_some() {
                rgba(0x00000000)
            } else {
                rgb(palette.border)
            });

        if let Some(state) = material_state {
            let hovered = Rc::new(Cell::new(false));
            let state_hover = state.clone();
            let state_down = state.clone();
            let state_up = state.clone();
            let state_out = state.clone();
            let hovered_hover = hovered.clone();
            let hovered_up = hovered.clone();
            panel = panel
                .on_hover(move |hovered_now, _window, cx| {
                    hovered_hover.set(*hovered_now);
                    let next = if *hovered_now {
                        MaterialSurfaceState::Hover
                    } else {
                        MaterialSurfaceState::Idle
                    };
                    state_hover.animate_app(next, cx);
                })
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    move |_: &gpui::MouseDownEvent, _window, cx| {
                        state_down.animate_app(MaterialSurfaceState::Press, cx);
                    },
                )
                .on_mouse_up(
                    gpui::MouseButton::Left,
                    move |_: &gpui::MouseUpEvent, _window, cx| {
                        let next = if hovered_up.get() {
                            MaterialSurfaceState::Hover
                        } else {
                            MaterialSurfaceState::Idle
                        };
                        state_up.animate_app(next, cx);
                    },
                )
                .on_mouse_up_out(
                    gpui::MouseButton::Left,
                    move |_: &gpui::MouseUpEvent, _window, cx| {
                        let _ = hovered.get();
                        state_out.animate_app(MaterialSurfaceState::Idle, cx);
                    },
                )
                .child(state.layer(metrics.card_radius));
        } else if let Some(material) = self.material {
            panel = panel.child(
                div()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .size_full()
                    .overflow_hidden()
                    .rounded(px(metrics.card_radius))
                    .opacity(self.material_opacity)
                    .child(material),
            );
        }

        if let Some(handler) = dismiss {
            panel = panel.on_key_down(move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                if event.keystroke.key.as_str() == "escape" {
                    cx.stop_propagation();
                    handler(window, cx);
                }
            });
        }

        let panel = panel.child(content);
        if let Some(progress) = self.transition {
            panel.opacity(progress).into_any_element()
        } else {
            panel.with_animation(
                enter,
                Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()),
                |panel: gpui::Stateful<Div>, t| panel.opacity(t),
            )
            .into_any_element()
        }
    }
}