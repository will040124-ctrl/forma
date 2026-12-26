use std::{cell::Cell, collections::HashMap, rc::Rc};

use forma_layout::{MorphLayout, ObjectId};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    AnyElement, Context, Div, ElementId, FocusHandle, KeyDownEvent, MouseButton, Role, Stateful,
    Window, div, prelude::*, px, rgb,
};

use crate::{
    ControlFeedback, ReliefKind, ReliefMotion, material_state::MaterialState,
    motion_clock::morph_face,
};

/// Report one press and one release, including cancellation off the control.
/// Keep ownership on the original item's ID across a host re-render. Sibling
/// buttons must not all emit a release on an unrelated mouse-up.
pub(crate) fn press_observer(
    notify: impl Fn(&bool, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    gpui::canvas(
        |bounds, w, _| w.insert_hitbox(bounds, gpui::HitboxBehavior::Normal).id,
        move |_, hit, w, _| {
            let down = w.with_global_id("press-observer".into(), |id, w| {
                w.with_element_state(id, |prior: Option<Rc<Cell<bool>>>, _| {
                    let down = prior.unwrap_or_default();
                    (down.clone(), down)
                })
            });
            let notify = Rc::new(notify);
            let set = down.clone();
            let begin = notify.clone();
            w.on_mouse_event(move |e: &gpui::MouseDownEvent, phase, w, cx| {
                if phase == gpui::DispatchPhase::Capture
                    && e.button == MouseButton::Left
                    && hit.is_hovered(w)
                    && !set.replace(true)
                {
                    begin(&true, w, cx);
                }
            });
            let pending = down.clone();
            let cancel = notify.clone();
            w.on_mouse_event(move |e: &gpui::MouseMoveEvent, phase, w, cx| {
                if phase == gpui::DispatchPhase::Capture
                    && pending.get()
                    && (!hit.is_hovered(w) || e.pressed_button != Some(MouseButton::Left))
                    && pending.replace(false)
                {
                    cancel(&false, w, cx);
                }
            });
            w.on_mouse_event(move |e: &gpui::MouseUpEvent, phase, w, cx| {
                if phase == gpui::DispatchPhase::Capture
                    && e.button == MouseButton::Left
                    && down.replace(false)
                {
                    notify(&false, w, cx);
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

/// Keyboard selection step across an ordered id list.
pub fn step_morph_id(
    ids: &[ObjectId],
    current: Option<ObjectId>,
    delta: isize,
) -> Option<ObjectId> {
    if ids.is_empty() {
        return None;
    }
    let Some(index) = current.and_then(|id| ids.iter().position(|candidate| *candidate == id))
    else {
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
    reduced_motion: bool,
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
            reduced_motion: false,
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

    pub fn background(
        mut self,
        id: ObjectId,
        background: impl Fn() -> AnyElement + 'static,
    ) -> Self {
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

    /// Snap shared geometry and tactile feedback to their rest positions.
    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced_motion = reduced;
        self
    }

    pub fn into_element(
        mut self,
        palette: ControlPalette,
        metrics: ControlMetrics,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        let reduced = self.reduced_motion || cx.reduce_motion();
        if reduced {
            self.morph.finish();
        }
        let ids: Vec<ObjectId> = self.morph.elements.iter().map(|e| e.id).collect();
        let selected = self.selected.filter(|id| ids.contains(id));
        let mut root = div()
            .id(self.id.clone())
            .role(Role::Group)
            .aria_label(crate::control_text("形变舞台", "Morphing cards"))
            .relative()
            .w(px(self.width))
            .h(px(self.height))
            .overflow_hidden()
            .rounded(px(metrics.card_radius))
            .border_1()
            .border_color(gpui::rgba(0))
            .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
            .when(!ids.is_empty(), |el| el.tab_index(0))
            .track_focus(&self.focus.clone().tab_stop(!ids.is_empty()))
            .on_key_down(cx.listener({
                let on_select = self.on_select.clone();
                move |view: &mut V, event: &KeyDownEvent, window, cx| {
                    if ids.is_empty() || event.keystroke.modifiers.modified() {
                        return;
                    }
                    let Some(select) = on_select.as_ref() else {
                        return;
                    };
                    let next = match event.keystroke.key.as_str() {
                        "left" | "up" => step_morph_id(&ids, selected, -1),
                        "right" | "down" => step_morph_id(&ids, selected, 1),
                        "home" => ids.first().copied(),
                        "end" => ids.last().copied(),
                        "enter" | "space" if !event.is_held => selected,
                        _ => return,
                    };
                    if let Some(id) = next {
                        cx.stop_propagation();
                        select(view, id, window, cx);
                    }
                }
            }));

        // Keep a crossing card on top without changing keyboard traversal.
        self.morph.elements.sort_by_key(|e| selected == Some(e.id));
        for element in &self.morph.elements {
            let id = element.id;
            let rect = element.rect();
            if rect.w < 1.0 || rect.h < 1.0 {
                continue;
            }
            let exponent = element.exponent().clamp(1., 16.);
            let active = selected == Some(id);
            let hovered = self.hover == Some(id);
            let pressed = self.pressed == Some(id);
            let focus = self.focus.clone();
            let motion = ReliefMotion::default();
            let face = motion.clone();
            let mut card = div()
                .id(ElementId::Name(format!("{:?}:morph:{id}", self.id).into()))
                .role(Role::Button)
                .aria_label(
                    self.labels
                        .get(&id)
                        .cloned()
                        .unwrap_or_else(|| id.to_string()),
                )
                .aria_selected(active)
                .when(active, |el| el.aria_active_descendant())
                .absolute()
                .left(px(rect.x))
                .top(px(rect.y))
                .w(px(rect.w))
                .h(px(rect.h))
                .cursor_pointer()
                .block_mouse_except_scroll()
                .flex()
                .items_center()
                .justify_center()
                .on_mouse_down(MouseButton::Left, move |_, w, cx| focus.focus(w, cx))
                .on_click(cx.listener({
                    let select = self.on_select.clone();
                    move |view, _, w, cx| {
                        if let Some(select) = &select {
                            select(view, id, w, cx);
                        }
                    }
                }))
                .relief_feedback(
                    palette,
                    active,
                    reduced,
                    ReliefKind::Inscription,
                    motion.clone(),
                )
                .child(
                    gpui::canvas(
                        |_, _, _| (),
                        move |bounds, _, w, _| {
                            let pose = face.pose();
                            morph_face(
                                palette,
                                exponent,
                                if pressed { 1. } else { pose.depth },
                                if hovered { 1. } else { pose.hover },
                                bounds,
                                w,
                            );
                        },
                    )
                    .absolute()
                    .inset_0(),
                );
            if let Some(press) = self.on_press.clone() {
                card = card.child(press_observer(cx.listener(
                    move |view, down: &bool, w, cx| {
                        press(view, down.then_some(id), w, cx);
                    },
                )));
            }
            if let Some(hover) = self.on_hover.clone() {
                card = card.on_hover(cx.listener(move |view, over: &bool, w, cx| {
                    hover(view, over.then_some(id), w, cx);
                }));
            }
            if let Some(background) = self.backgrounds.get(&id) {
                card = card.child(div().absolute().inset_0().child(background()));
            }
            if let Some(material) = self.materials.get(&id) {
                card = card.child(material.layer(6.0));
            }
            if let Some(label) = self.labels.get(&id)
                && rect.w > 46.
                && rect.h >= metrics.body_size
            {
                let ink = if active {
                    palette.text
                } else {
                    palette.text_muted
                };
                card = card.child(
                    div()
                        .relative()
                        .text_size(px(metrics.body_size))
                        .text_color(rgb(ink))
                        .max_w(px(rect.w - 16.))
                        .truncate()
                        .child(motion.wrap(motion.lettering(label.clone(), ink, palette))),
                );
            }
            root = root.child(card);
        }
        root
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ElasticBar, ElasticBarItem};
    use forma_layout::MorphRect;
    use gpui::{TestAppContext, VisualTestContext, point};

    #[derive(Clone, Debug, PartialEq)]
    enum Event {
        CardPress(Option<u64>),
        BarPress(Option<usize>),
        Select(u64),
        Focus(Option<usize>),
        Activate(usize),
    }
    use Event::*;

    struct Panel {
        focus: [FocusHandle; 2],
        reduced: bool,
        selected: Option<u64>,
        active: Option<usize>,
        events: Vec<Event>,
    }

    impl Render for Panel {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let mut morph = MorphLayout::new();
            morph.add(0, MorphRect::new(10., 6., 80., 52.), 4.);
            morph.add(1, MorphRect::new(110., 6., 80., 52.), 4.);
            // No clock has stepped. Under either reduction preference only
            // the target of the last retarget should be interactive.
            morph.retarget(1, MorphRect::new(180., 6., 100., 52.), 5., 0.);
            morph.retarget(1, MorphRect::new(225., 6., 92., 52.), 6., 1.);
            let cards = MorphStage::<Self>::new(
                "cards".into(),
                morph.clone(),
                self.selected,
                &self.focus[0],
            )
            .size(340., 80.)
            .reduced_motion(self.reduced)
            .label(0, "本地")
            .label(1, "Streaming")
            .on_press(|s, down, _, cx| {
                s.events.push(CardPress(down));
                cx.notify();
            })
            .on_select(|s, id, _, cx| {
                s.selected = Some(id);
                s.events.push(Select(id));
                cx.notify();
            })
            .into_element(ControlPalette::LIGHT, ControlMetrics::DEFAULT, cx);
            let bar = ElasticBar::<Self>::new(
                "bar".into(),
                vec![
                    ElasticBarItem::new("本地", 70., 220., 1.),
                    ElasticBarItem::new("在线", 70., 220., 1.),
                ],
                self.active,
                340.,
                &self.focus[1],
            )
            .morph(morph)
            .reduced_motion(self.reduced)
            .on_press(|s, down, _, cx| {
                s.events.push(BarPress(down));
                cx.notify();
            })
            .on_focus(|s, index, _, cx| {
                s.active = index;
                s.events.push(Focus(index));
                cx.notify();
            })
            .on_activate(|s, index, _, cx| {
                s.events.push(Activate(index));
                cx.notify();
            })
            .into_element(ControlPalette::DARK, ControlMetrics::DEFAULT, cx);
            div()
                .relative()
                .size_full()
                .child(cards)
                .child(div().absolute().top(px(100.)).left(px(0.)).child(bar))
        }
    }

    fn exercise(cx: &mut TestAppContext, system: bool) {
        cx.update(|cx| cx.set_reduce_motion(system));
        let (panel, win) = cx.add_window_view(|_, cx| Panel {
            focus: [cx.focus_handle(), cx.focus_handle()],
            reduced: !system,
            selected: Some(0),
            active: Some(0),
            events: vec![],
        });
        let events = |win: &mut VisualTestContext| {
            win.update(|_, cx| panel.update(cx, |view, _| std::mem::take(&mut view.events)))
        };
        let at = |x, y| point(px(x), px(y));
        for (y, down, release) in [
            (30., CardPress(Some(1)), CardPress(None)),
            (128., BarPress(Some(1)), BarPress(None)),
        ] {
            win.simulate_click(at(150., y), Default::default());
            assert!(events(win).is_empty());
            win.simulate_mouse_down(at(302., y), MouseButton::Left, Default::default());
            assert_eq!(events(win), vec![down]);
            win.simulate_mouse_move(at(40., y), MouseButton::Left, Default::default());
            win.simulate_mouse_up(at(40., y), MouseButton::Left, Default::default());
            assert_eq!(events(win), vec![release]);
        }
        win.simulate_click(at(302., 30.), Default::default());
        assert_eq!(
            events(win),
            vec![CardPress(Some(1)), CardPress(None), Select(1)]
        );
        win.simulate_keystrokes("home");
        assert_eq!(events(win), vec![Select(0)]);
        win.simulate_keystrokes("right");
        assert_eq!(events(win), vec![Select(1)]);
        win.simulate_click(at(302., 128.), Default::default());
        assert_eq!(
            events(win),
            vec![
                BarPress(Some(1)),
                BarPress(None),
                Focus(Some(1)),
                Activate(1)
            ]
        );
        win.simulate_keystrokes("ctrl-left");
        assert!(events(win).is_empty());
        win.simulate_keystrokes("home");
        win.simulate_keystrokes("enter");
        assert_eq!(events(win), vec![Focus(Some(0)), Activate(0)]);
    }

    #[gpui::test]
    fn cards_and_bar_commit_on_release_after_retarget(cx: &mut TestAppContext) {
        exercise(cx, false);
    }

    #[gpui::test]
    fn system_preference_snaps_both_hit_targets(cx: &mut TestAppContext) {
        exercise(cx, true);
    }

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
