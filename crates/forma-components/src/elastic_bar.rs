use std::rc::Rc;

use forma_layout::{ElasticItem, ElasticLayout, ObjectId};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    ClickEvent, Context, Div, ElementId, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    Role, Stateful, Window, div, prelude::*, px, rgb, rgba,
};

use crate::material_state::MaterialState;

#[derive(Clone)]
pub struct ElasticBarItem {
    pub label: String,
    pub min: f32,
    pub max: f32,
    pub weight: f32,
}

impl ElasticBarItem {
    pub fn new(label: impl Into<String>, min: f32, max: f32, weight: f32) -> Self {
        Self {
            label: label.into(),
            min: min.max(0.0),
            max: max.max(min.max(0.0)),
            weight: weight.max(0.0),
        }
    }
}

/// Layout solution for an elastic bar, including x positions.
pub fn elastic_positions(
    elastic: &ElasticLayout,
    total: f32,
) -> Vec<(f32, f32)> {
    let widths = elastic.solve(total);
    let mut x = 0.0;
    widths
        .into_iter()
        .map(|width| {
            let rect = (x, width);
            x += width + elastic.gap;
            rect
        })
        .collect()
}

/// Constraint-driven bar. The focused segment receives the layout's weight
/// boost; the caller owns focus and can supply an animated `MorphLayout` to
/// override the solved widths.
pub struct ElasticBar<V> {
    id: ElementId,
    items: Vec<ElasticBarItem>,
    focus: Option<usize>,
    hover: Option<usize>,
    pressed: Option<usize>,
    focus_boost: f32,
    show_detail: bool,
    gap: f32,
    width: f32,
    height: f32,
    focus_handle: FocusHandle,
    morph: Option<forma_layout::MorphLayout>,
    material: Option<MaterialState>,
    on_focus: Option<Rc<dyn Fn(&mut V, Option<usize>, &mut Window, &mut Context<V>)>>,
    on_activate: Option<Rc<dyn Fn(&mut V, usize, &mut Window, &mut Context<V>)>>,
    on_hover: Option<Rc<dyn Fn(&mut V, Option<usize>, &mut Window, &mut Context<V>)>>,
    on_press: Option<Rc<dyn Fn(&mut V, Option<usize>, &mut Window, &mut Context<V>)>>,
}

impl<V: 'static> ElasticBar<V> {
    pub fn new(
        id: ElementId,
        items: Vec<ElasticBarItem>,
        focus: Option<usize>,
        width: f32,
        focus_handle: &FocusHandle,
    ) -> Self {
        Self {
            id,
            items,
            focus,
            hover: None,
            pressed: None,
            focus_boost: 4.0,
            show_detail: true,
            gap: 8.0,
            width: width.max(120.0),
            height: 56.0,
            focus_handle: focus_handle.clone(),
            morph: None,
            material: None,
            on_focus: None,
            on_activate: None,
            on_hover: None,
            on_press: None,
        }
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height = height.max(24.0);
        self
    }

    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap.max(0.0);
        self
    }

    pub fn focus_boost(mut self, boost: f32) -> Self {
        self.focus_boost = boost.max(1.0);
        self
    }

    pub fn show_detail(mut self, show: bool) -> Self {
        self.show_detail = show;
        self
    }

    pub fn morph(mut self, morph: forma_layout::MorphLayout) -> Self {
        self.morph = Some(morph);
        self
    }

    pub fn material(mut self, material: MaterialState) -> Self {
        self.material = Some(material);
        self
    }

    pub fn on_focus(
        mut self,
        handler: impl Fn(&mut V, Option<usize>, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_focus = Some(Rc::new(handler));
        self
    }

    /// Called when a segment is clicked or activated with Enter / Space.
    pub fn on_activate(
        mut self,
        handler: impl Fn(&mut V, usize, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_activate = Some(Rc::new(handler));
        self
    }

    pub fn states(mut self, hover: Option<usize>, pressed: Option<usize>) -> Self {
        self.hover = hover;
        self.pressed = pressed;
        self
    }

    pub fn on_hover(
        mut self,
        handler: impl Fn(&mut V, Option<usize>, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_hover = Some(Rc::new(handler));
        self
    }

    pub fn on_press(
        mut self,
        handler: impl Fn(&mut V, Option<usize>, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_press = Some(Rc::new(handler));
        self
    }

    pub fn into_element(
        self,
        palette: ControlPalette,
        metrics: ControlMetrics,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        let ids: Vec<ObjectId> = (0..self.items.len()).map(|i| i as ObjectId).collect();
        let elastic = ElasticLayout {
            items: self
                .items
                .iter()
                .map(|item| ElasticItem::new(item.min, item.max, item.weight))
                .collect(),
            gap: self.gap,
            focus: self.focus,
            focus_boost: self.focus_boost,
            compact_at: 100.0,
            detail_at: 230.0,
        };
        let solved = elastic_positions(&elastic, self.width);
        let on_focus = self.on_focus.clone();
        let on_activate = self.on_activate.clone();
        let on_hover = self.on_hover.clone();
        let on_press = self.on_press.clone();
        let focus_handle = self.focus_handle.clone();
        let focus = self.focus;
        let count = self.items.len();

        let mut root = div()
            .id(self.id.clone())
            .role(Role::Toolbar)
            .aria_label("弹性栏")
            .relative()
            .w(px(self.width))
            .h(px(self.height))
            .rounded(px(metrics.card_radius))
            .border_1()
            .border_color(rgba(0x00000000))
            .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
            .tab_index(0)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener({
                let on_focus = on_focus.clone();
                let on_activate = on_activate.clone();
                move |view: &mut V,
                      event: &KeyDownEvent,
                      window: &mut Window,
                      cx: &mut Context<V>| {
                    if count == 0 {
                        return;
                    }
                    if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                        cx.stop_propagation();
                        if let (Some(index), Some(handler)) = (focus, on_activate.as_ref()) {
                            handler(view, index, window, cx);
                        }
                        return;
                    }
                    let next = match event.keystroke.key.as_str() {
                        "left" | "up" => focus.map(|i| i.saturating_sub(1)).or(Some(0)),
                        "right" | "down" => {
                            Some(focus.map(|i| (i + 1).min(count - 1)).unwrap_or(0))
                        }
                        "home" => Some(0),
                        "end" => Some(count - 1),
                        "escape" => None,
                        _ => return,
                    };
                    cx.stop_propagation();
                    if let Some(handler) = on_focus.as_ref() {
                        handler(view, next, window, cx);
                    }
                }
            }));

        for (index, item) in self.items.iter().enumerate() {
            let (x, width) = self
                .morph
                .as_ref()
                .and_then(|morph| morph.element(ids[index]))
                .map(|element| {
                    let rect = element.rect();
                    (rect.x, rect.w)
                })
                .unwrap_or(solved[index]);
            let selected = focus == Some(index);
            let hovered = self.hover == Some(index);
            let pressed = self.pressed == Some(index);
            let fill = if pressed {
                palette.surface_pressed
            } else if hovered || selected {
                palette.surface_hover
            } else {
                palette.card
            };
            let mut segment = div()
                .id(ElementId::Name(format!("{:?}:segment:{index}", self.id).into()))
                .absolute()
                .left(px(x))
                .top(px(0.0))
                .w(px(width))
                .h(px(self.height))
                .role(Role::Button)
                .aria_label(item.label.clone())
                .aria_selected(selected)
                .overflow_hidden()
                .rounded(px(metrics.control_radius))
                .bg(rgb(fill))
                .flex()
                .flex_col()
                .justify_center()
                .px(px(10.0))
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener({
                        let on_focus = on_focus.clone();
                        let press_down = on_press.clone();
                        let focus_handle = focus_handle.clone();
                        move |view: &mut V,
                              _: &MouseDownEvent,
                              window: &mut Window,
                              cx: &mut Context<V>| {
                            focus_handle.focus(window, cx);
                            if let Some(handler) = on_focus.as_ref() {
                                handler(view, Some(index), window, cx);
                            }
                            if let Some(handler) = press_down.as_ref() {
                                handler(view, Some(index), window, cx);
                            }
                        }
                    }),
                )
                .on_hover(cx.listener({
                    let on_hover = on_hover.clone();
                    move |view: &mut V, hovered_now: &bool, window: &mut Window, cx: &mut Context<V>| {
                        if let Some(handler) = on_hover.as_ref() {
                            handler(
                                view,
                                if *hovered_now { Some(index) } else { None },
                                window,
                                cx,
                            );
                        }
                    }
                }))
                .on_click(cx.listener({
                    let activate = on_activate.clone();
                    move |view: &mut V, _: &ClickEvent, window: &mut Window, cx: &mut Context<V>| {
                        if let Some(handler) = activate.as_ref() {
                            handler(view, index, window, cx);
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
            if selected {
                if let Some(material) = &self.material {
                    segment = segment.child(material.layer(metrics.control_radius));
                }
            }
            segment = segment.child(
                div()
                    .relative()
                    .text_size(px(metrics.body_size))
                    .text_color(rgb(if selected {
                        palette.text
                    } else {
                        palette.text_muted
                    }))
                    .truncate()
                    .child(item.label.clone()),
            );
            if self.show_detail {
                let detail_t = ((width - 140.0) / 80.0).clamp(0.0, 1.0);
                let detail = detail_t * detail_t * (3.0 - 2.0 * detail_t);
                // An invisible detail row must not consume layout space, or the
                // label sits above the vertical centre.
                if detail > 0.01 {
                    segment = segment.child(
                        div()
                            .relative()
                            .text_size(px(metrics.meta_size))
                            .text_color(rgb(palette.text_muted))
                            .opacity(detail)
                            .child(format!(
                                "{:.0}/{:.0} · w{:.1}",
                                item.min, item.max, item.weight
                            )),
                    );
                }
            }
            root = root.child(segment);
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_respect_gaps_and_edges() {
        let layout = ElasticLayout {
            items: vec![
                ElasticItem::new(100.0, 200.0, 1.0),
                ElasticItem::new(120.0, 260.0, 1.0),
                ElasticItem::new(80.0, 180.0, 0.5),
            ],
            gap: 10.0,
            focus: Some(0),
            focus_boost: 4.0,
            compact_at: 100.0,
            detail_at: 230.0,
        };
        let rects = elastic_positions(&layout, 600.0);
        assert_eq!(rects[0].0, 0.0);
        assert!((rects[1].0 - rects[0].1 - 10.0).abs() < 1e-3);
        assert!((rects[2].0 - rects[1].0 - rects[1].1 - 10.0).abs() < 1e-3);
        let total: f32 = rects.iter().map(|(_, w)| *w).sum::<f32>() + 20.0;
        assert!((total - 600.0).abs() < 0.01);
    }

    #[test]
    fn focused_weight_expands() {
        let base = ElasticLayout {
            items: vec![
                ElasticItem::new(80.0, 400.0, 1.0),
                ElasticItem::new(80.0, 400.0, 1.0),
            ],
            gap: 0.0,
            focus: None,
            focus_boost: 1.0,
            compact_at: 100.0,
            detail_at: 230.0,
        };
        let focused = ElasticLayout {
            focus: Some(0),
            focus_boost: 4.0,
            ..base.clone()
        };
        let base_sizes = base.solve(600.0);
        let focused_sizes = focused.solve(600.0);
        assert!((focused_sizes[0] - focused_sizes[1]).abs() > 0.1);
        assert!((base_sizes[0] - base_sizes[1]).abs() < 0.1);
    }
}