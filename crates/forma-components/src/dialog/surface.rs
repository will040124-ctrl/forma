//! A panel owns one optical surface. Custom material and backdrop layers
//! remain mutually exclusive with the default glass finish.
use crate::{GlassSheet, MaterialState, MaterialSurfaceState, support::spring_playback};
use forma_material::{GlassTier, MaterialSpec};
use forma_theme::ControlPalette;
use gpui::{
    AnimationExt, AnyElement, DispatchPhase, Div, ElementId, FocusHandle, HitboxBehavior,
    MouseButton, MouseDownEvent, MouseUpEvent, SpringAnimation, SpringConfig, Stateful,
    canvas, prelude::*,
};
use std::{cell::Cell, rc::Rc};

pub(crate) fn panel_plate(palette: ControlPalette, radius: f32) -> impl IntoElement {
    GlassSheet::new("plate".into(), GlassTier::Popover)
        .radius(radius)
        .background(palette)
}

pub(crate) fn panel_entrance(
    panel: Stateful<Div>,
    id: ElementId,
    transition: Option<f32>,
    reduced: bool,
) -> AnyElement {
    // A caller-supplied transition also drives dismissal and focus return.
    // Never start an independent entrance while that clock is running.
    if let Some(progress) = transition {
        return panel.opacity(progress).into_any_element();
    }
    panel
        .with_spring(
            id,
            SpringAnimation::new(SpringConfig::new(1024., 64., 1.))
                .to(1.)
                .from(0.)
                .with_epsilon(0.01)
                .playback(spring_playback(reduced)),
            |el, opacity| el.opacity(opacity),
        )
        .into_any_element()
}

#[derive(Default)]
struct Input {
    down: Rc<Cell<bool>>,
    previous: Option<(gpui::EntityId, MaterialSurfaceState, bool)>,
}

pub(crate) fn panel_material(
    host: Stateful<Div>,
    surface: MaterialState,
    radius: f32,
    focus: Option<&FocusHandle>,
    reduced: bool,
) -> Stateful<Div> {
    selected_material(host, surface, radius, focus, false, reduced)
}

pub(crate) fn selected_material(
    host: Stateful<Div>,
    surface: MaterialState,
    radius: f32,
    focus: Option<&FocusHandle>,
    selected: bool,
    reduced: bool,
) -> Stateful<Div> {
    let layer = surface.layer(radius);
    let entity_id = surface.entity().entity_id();
    let focus = focus.cloned();
    // Sample actual hover and focus once per paint. A child may consume the
    // release or dismiss the panel, so observe release in capture phase.
    let input = canvas(
        |b, w, _| w.insert_hitbox(b, HitboxBehavior::Normal).id,
        move |_, hit, w, cx| {
            let reduced = reduced || cx.reduce_motion();
            let inside = hit.is_hovered(w);
            let (down, change) = w.with_global_id("material".into(), |id, w| {
                w.with_element_state(id, |old: Option<Input>, w| {
                    let mut input = old.unwrap_or_default();
                    if !inside {
                        input.down.set(false);
                    }
                    let desired = if input.down.get() {
                        MaterialSurfaceState::Press
                    } else if inside && !w.last_input_was_keyboard() && !w.last_input_was_touch() {
                        MaterialSurfaceState::Hover
                    } else if selected || focus.as_ref().is_some_and(|f| f.is_focused(w)) {
                        MaterialSurfaceState::Focus
                    } else {
                        MaterialSurfaceState::Idle
                    };
                    let key = (entity_id, desired, reduced);
                    let old = input.previous.replace(key);
                    let mounted = old.is_none_or(|(id, _, _)| id != entity_id);
                    let change = (old != Some(key)).then_some((desired, mounted));
                    ((input.down.clone(), change), input)
                })
            });
            if let Some((next, mounted)) = change {
                w.defer(cx, move |_, cx| {
                    let entity = surface.entity();
                    let current = entity.read(cx).spec();
                    let spec = MaterialSpec::new(surface.spec(next).params, current.quality);
                    if mounted && spec == current {
                        return;
                    }
                    if reduced {
                        // Do not change a caller-owned material's motion policy.
                        entity.update(cx, |surface, cx| surface.set_spec(spec, cx));
                    } else {
                        surface.animate_app(next, cx);
                    }
                });
            }
            let press = down.clone();
            w.on_mouse_event(move |e: &MouseDownEvent, phase, w, _| {
                if phase == DispatchPhase::Bubble && e.button == MouseButton::Left && hit.is_hovered(w) {
                    press.set(true);
                    w.refresh();
                }
            });
            w.on_mouse_event(move |e: &MouseUpEvent, phase, w, _| {
                if phase == DispatchPhase::Capture && e.button == MouseButton::Left && down.replace(false) {
                    w.refresh();
                }
            });
        },
    );
    host.on_hover(|_, w, _| w.refresh())
        .child(input.absolute().inset_0())
        .child(layer)
}
