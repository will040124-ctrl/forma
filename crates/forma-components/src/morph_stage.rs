use std::{
    collections::HashMap,
    rc::Rc,
};

use forma_layout::{MorphLayout, ObjectId};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    AnyElement, Context, Div, ElementId, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, Role,
    Stateful, Window, div, prelude::*, px, rgb,
};

use crate::button::{Button, ButtonVariant};
use crate::material_state::MaterialState;
use crate::primitives::{Shape, ShapeOutline};
use crate::support::sub_id;

/// Keyboard selection step across an ordered id list.
pub fn step_morph_id(ids: &[ObjectId], current: Option<ObjectId>, delta: isize) -> Option<ObjectId> {
    if ids.is_empty() {
        return None;
    }
    let Some(index) = current.and_then(|id| ids.iter().position(|candidate| *candidate == id)) else {
        return Some(ids[0]);
    };
    let next = (index as isize + delta).clamp(0, ids.len() as isize - 1) as usize;
    Some(ids[next])
}

/// Shared-element stage. The caller owns the `MorphLayout` springs; retargeting
/// and stepping them produces the transition, while this component renders the
/// current element rects, labels and optional materials.
pub struct MorphStage<V> {
    id: ElementId,
    morph: MorphLayout,
    labels: HashMap<ObjectId, String>,
    materials: HashMap<ObjectId, MaterialState>,
    backgrounds: HashMap<ObjectId, Rc<dyn Fn() -> AnyElement>>,
    hover: Option<ObjectId>,
    pressed: Option<ObjectId>,
    selected: Option<ObjectId>,
    focus: FocusHandle,
    width: f32,
    height: f32,
    on_select: Option<Rc<dyn Fn(&mut V, ObjectId, &mut Window, &mut Context<V>)>>,
    on_hover: Option<Rc<dyn Fn(&mut V, Option<ObjectId>, &mut Window, &mut Context<V>)>>,
    on_press: Option<Rc<dyn Fn(&mut V, Option<ObjectId>, &mut Window, &mut Context<V>)>>,
}

impl<V: 'static> MorphStage<V> {
    pub fn new(
        id: ElementId,
        morph: MorphLayout,
        selected: Option<ObjectId>,
        focus: &FocusHandle,
    ) -> Self {
        Self {
            id,
            morph,
            labels: HashMap::new(),
            materials: HashMap::new(),
            backgrounds: HashMap::new(),
            hover: None,
            pressed: None,
            selected,
            focus: focus.clone(),
            width: 640.0,
            height: 420.0,
            on_select: None,
            on_hover: None,
            on_press: None,
        }
    }

    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.width = width.max(80.0);
        self.height = height.max(80.0);
        self
    }

    pub fn label(mut self, id: ObjectId, label: impl Into<String>) -> Self {
        self.labels.insert(id, label.into());
        self
    }

    pub fn material(mut self, id: ObjectId, material: MaterialState) -> Self {
        self.materials.insert(id, material);
        self
    }

    pub fn background(mut self, id: ObjectId, background: impl Fn() -> AnyElement + 'static) -> Self {
        self.backgrounds.insert(id, Rc::new(background));
        self
    }

    pub fn states(mut self, hover: Option<ObjectId>, pressed: Option<ObjectId>) -> Self {
        self.hover = hover;
        self.pressed = pressed;
        self
    }

    pub fn on_hover(
        mut self,
        handler: impl Fn(&mut V, Option<ObjectId>, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_hover = Some(Rc::new(handler));
        self
    }

    pub fn on_press(
        mut self,
        handler: impl Fn(&mut V, Option<ObjectId>, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_press = Some(Rc::new(handler));
        self
    }

    pub fn on_select(
        mut self,
        handler: impl Fn(&mut V, ObjectId, &mut Window, &mut Context<V>) + 'static,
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
        let width = self.width;
        let height = self.height;
        let selected = self.selected;
        let on_select = self.on_select.clone();
        let on_hover = self.on_hover.clone();
        let on_press = self.on_press.clone();
        let focus = self.focus.clone();
        let ids: Vec<ObjectId> = self.morph.elements.iter().map(|e| e.id).collect();
        let current_index = selected.and_then(|id| ids.iter().position(|x| *x == id));

        let mut root = div()
            .id(self.id.clone())
            .role(Role::Group)
            .aria_label("形变舞台")
            .relative()
            .w(px(width))
            .h(px(height))
            .overflow_hidden()
            .rounded(px(metrics.card_radius))
            .border_1()
            .border_color(gpui::rgba(0x00000000))
            .focus(move |style| style.border_color(rgb(palette.focus_ring)))
                          .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
            .track_focus(&self.focus)
            .on_key_down(cx.listener({
                let on_select = on_select.clone();
                let focus = focus.clone();
                let ids = ids.clone();
                move |view: &mut V,
                      event: &KeyDownEvent,
                      window: &mut Window,
                      cx: &mut Context<V>| {
                    if ids.is_empty() {
                        return;
                    }
                    let index = match event.keystroke.key.as_str() {
                        "left" | "up" => step_morph_id(&ids, selected, -1)
                            .and_then(|id| ids.iter().position(|candidate| *candidate == id)),
                        "right" | "down" => step_morph_id(&ids, selected, 1)
                            .and_then(|id| ids.iter().position(|candidate| *candidate == id)),
                        "home" => Some(0),
                        "end" => Some(ids.len() - 1),
                        "enter" | "space" => {
                            if let (Some(handler), Some(id)) =
                                (on_select.as_ref(), current_index.map(|i| ids[i]))
                            {
                                focus.focus(window, cx);
                                handler(view, id, window, cx);
                            }
                            return;
                        }
                        _ => return,
                    };
                    if let Some(handler) = on_select.as_ref() {
                        if let Some(i) = index {
                            focus.focus(window, cx);
                            handler(view, ids[i], window, cx);
                        }
                    }
                }
            }));

        for element in &self.morph.elements {
            let element_id = element.id;
            let rect = element.rect();
            if rect.w < 1.0 || rect.h < 1.0 {
                continue;
            }
            let exponent = element.exponent().clamp(1.0, 16.0);
            let is_selected = selected == Some(element_id);
            let is_hovered = self.hover == Some(element_id);
            let is_pressed = self.pressed == Some(element_id);
            let fill = if is_pressed {
                palette.surface_pressed
            } else if is_hovered || is_selected {
                palette.surface_hover
            } else {
                palette.card
            };
            let mut card = div()
                .id(ElementId::Name(format!("{:?}:morph:{}", self.id, element_id).into()))
                .role(Role::Button)
                .aria_label(self.labels.get(&element_id).cloned().unwrap_or_default())
                .aria_selected(is_selected)
                .on_click(|_, _, _| {})
                .absolute()
                .left(px(rect.x))
                .top(px(rect.y))
                .w(px(rect.w))
                .h(px(rect.h))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener({
                        let on_select = on_select.clone();
                        let press_down = on_press.clone();
                        let focus = focus.clone();
                        move |view: &mut V,
                              _: &MouseDownEvent,
                              window: &mut Window,
                              cx: &mut Context<V>| {
                            focus.focus(window, cx);
                            if let Some(handler) = on_select.as_ref() {
                                handler(view, element_id, window, cx);
                            }
                            if let Some(handler) = press_down.as_ref() {
                                handler(view, Some(element_id), window, cx);
                            }
                        }
                    }),
                )
                .on_hover(cx.listener({
                    let on_hover = on_hover.clone();
                    move |view: &mut V, hovered: &bool, window: &mut Window, cx: &mut Context<V>| {
                        if let Some(handler) = on_hover.as_ref() {
                            handler(
                                view,
                                if *hovered { Some(element_id) } else { None },
                                window,
                                cx,
                            );
                        }
                    }
                }))
                .on_mouse_up(MouseButton::Left, {
                    let on_press = on_press.clone();
                    cx.listener(move |view: &mut V, _: &gpui::MouseUpEvent, window: &mut Window, cx: &mut Context<V>| {
                        if let Some(handler) = on_press.as_ref() {
                            handler(view, None, window, cx);
                        }
                    })
                })
                .on_mouse_up_out(MouseButton::Left, {
                    let on_press = on_press.clone();
                    cx.listener(move |view: &mut V, _: &gpui::MouseUpEvent, window: &mut Window, cx: &mut Context<V>| {
                        if let Some(handler) = on_press.as_ref() {
                            handler(view, None, window, cx);
                        }
                    })
                });
            card = card.child(
                Shape::new(rect.w, rect.h, exponent, fill)
                    .into_element()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0)),
            );
            if is_selected {
                card = card.child(
                    ShapeOutline::new(
                        rect.w,
                        rect.h,
                        exponent,
                        palette.focus_ring,
                        1.5,
                    )
                    .into_element()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0)),
                );
            }
            if let Some(background) = self.backgrounds.get(&element_id) {
                card = card.child(
                    div()
                        .absolute()
                        .top(px(0.0))
                        .left(px(0.0))
                        .size_full()
                        .child(background()),
                );
            }
            if let Some(material) = self.materials.get(&element_id) {
                card = card.child(material.layer(6.0));
            }
            if let Some(label) = self.labels.get(&element_id) {
                if rect.w > 46.0 {
                    card = card.child(
                        div()
                            .relative()
                            .text_size(px(metrics.body_size))
                            .text_color(rgb(if is_selected {
                                palette.text
                            } else {
                                palette.text_muted
                            }))
                            .max_w(px((rect.w - 16.0).max(10.0)))
                            .truncate()
                            .child(label.clone()),
                    );
                }
            }
            let select_hit = on_select.clone();
            let focus_hit = focus.clone();
            let label_hit = self.labels.get(&element_id).cloned().unwrap_or_default();
            card = card.child(
                Button::new(sub_id(&self.id, &format!("a11y:{element_id}")), label_hit)
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(
                        move |view: &mut V, _, window: &mut Window, cx: &mut Context<V>| {
                            focus_hit.focus(window, cx);
                            if let Some(handler) = select_hit.as_ref() {
                                handler(view, element_id, window, cx);
                            }
                        },
                    ))
                    .into_element(palette, metrics)
                    .absolute()
                    .size_full()
                    .opacity(0.01),
            );
            root = root.child(card);
        }
        root
    }
}
#[cfg(test)]
mod tests {
    use super::step_morph_id;

    #[test]
    fn morph_selection_clamps_and_starts_at_first() {
        let ids = [4, 9, 12];
        assert_eq!(step_morph_id(&ids, None, 1), Some(4));
        assert_eq!(step_morph_id(&ids, Some(4), 1), Some(9));
        assert_eq!(step_morph_id(&ids, Some(12), 1), Some(12));
        assert_eq!(step_morph_id(&ids, Some(4), -1), Some(4));
        assert_eq!(step_morph_id(&[], Some(4), 1), None);
    }
}
