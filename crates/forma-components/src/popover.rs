//! Anchored popover panel.
//!
//! The caller decides where the panel mounts and when it is visible; mounting
//! the element is what triggers the one-shot entrance animation.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, IntoElement, KeyDownEvent, Role, Window, div, prelude::*, px, rgb,
    rgba,
};
use forma_theme::{ControlMetrics, ControlPalette};

use crate::dialog::{panel_entrance, panel_material, panel_plate};
use crate::material_state::MaterialState;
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
    reduced: bool,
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
            reduced: false,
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

    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced = reduced;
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
            .border_color(if material_state.is_none() && self.material.is_some() {
                rgb(palette.border)
            } else {
                rgba(0x00000000)
            });

        if let Some(state) = material_state {
            panel = panel_material(panel, state, metrics.card_radius, None, self.reduced);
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
        } else {
            panel = panel.child(panel_plate(palette, metrics.card_radius));
        }

        if let Some(handler) = dismiss {
            panel = panel.on_key_down(move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                if event.keystroke.key.as_str() == "escape" {
                    cx.stop_propagation();
                    handler(window, cx);
                }
            });
        }

        panel_entrance(panel.child(content), enter, self.transition, self.reduced)
    }
}
