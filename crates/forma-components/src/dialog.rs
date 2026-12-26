//! Modal dialog.
//!
//! The component renders a full-stage scrim plus a centered card panel. It does
//! not own open/closed state or focus: the caller renders it only while open and
//! focuses the dialog handle when opening. The scrim deliberately ignores
//! clicks so an accidental press outside the panel cannot dismiss the dialog;
//! Escape and caller provided close actions are the ways out.

mod surface;
pub(crate) use surface::{panel_entrance, panel_material, panel_plate, selected_material};

use std::rc::Rc;

use gpui::{
    AnyElement, Context, Div, ElementId, FocusHandle, IntoElement, KeyDownEvent, Role,
    Stateful, Window, div, prelude::*, px, rgb, rgba,
};
use forma_theme::{ControlMetrics, ControlPalette, RadiusScale};

use crate::GlassSheet;
use crate::material_state::MaterialState;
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
    reduced: bool,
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
            reduced: false,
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
        self.reduced = reduced;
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
            reduced,
        } = self;
        let reduced = reduced || cx.reduce_motion();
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
        let plain = !nonopaque && material.is_none();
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
            .border_color(if nonopaque || plain {
                rgba(0x00000000)
            } else {
                rgb(palette.border)
            });

        if let Some(glass) = glass {
            let glass = if reduced { glass.reduced_motion(true) } else { glass };
            panel = panel.child(glass.background(palette));
        } else if plain {
            panel = panel.child(panel_plate(palette, radius));
        }

        if let Some(state) = material_state {
            panel = panel_material(panel, state, radius, Some(&focus), reduced);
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

        let panel = panel_entrance(panel.child(content), enter, transition, reduced);
        // The scrim intentionally has no mouse handler: only Escape and the
        // caller's own close actions dismiss the dialog.
        root.child(panel)
    }
}
