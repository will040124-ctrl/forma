use std::{cell::Cell, marker::PhantomData, rc::Rc};

use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    AnyElement, Context, DispatchPhase, Div, ElementId, FocusHandle, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Role, Stateful, Window, div, prelude::*, px, rgb,
    rgba,
};

use crate::dialog::{panel_material, panel_plate};
use crate::support::sub_id;
use crate::{
    Button, ButtonVariant, ControlFeedback, IconKind, IconSource, MaterialState, ReliefKind,
    ReliefMotion,
};

/// Floating panel with a draggable titlebar. Position, size and drag state are
/// owned by the caller: the cell holds the window-space point of the last
/// mouse-down or mouse-move so `on_move` reports incremental deltas while the
/// titlebar is held.
pub struct FloatingWindow<V> {
    id: ElementId,
    title: String,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    focus: FocusHandle,
    drag: Rc<Cell<Option<(f32, f32)>>>,
    padding: f32,
    reduced: bool,
    material: Option<AnyElement>,
    material_state: Option<MaterialState>,
    material_opacity: f32,
    children: Vec<AnyElement>,
    on_close: Option<Rc<dyn Fn(&mut V, &mut Window, &mut Context<V>)>>,
    on_move: Option<Rc<dyn Fn(&mut V, f32, f32, &mut Window, &mut Context<V>)>>,
    _view: PhantomData<fn(&mut V)>,
}

impl<V: 'static> FloatingWindow<V> {
    pub fn new(
        id: ElementId,
        title: impl Into<String>,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        focus: &FocusHandle,
        drag: Rc<Cell<Option<(f32, f32)>>>,
    ) -> Self {
        Self {
            id,
            title: title.into(),
            x,
            y,
            width,
            height,
            focus: focus.clone(),
            drag,
            padding: 14.0,
            reduced: false,
            material: None,
            material_state: None,
            material_opacity: 0.55,
            children: Vec::new(),
            on_close: None,
            on_move: None,
            _view: PhantomData,
        }
    }

    pub fn on_close(
        mut self,
        handler: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }

    pub fn on_move(
        mut self,
        handler: impl Fn(&mut V, f32, f32, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_move = Some(Rc::new(handler));
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }

    pub fn padding(mut self, padding: f32) -> Self {
        self.padding = padding.max(0.0);
        self
    }

    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced = reduced;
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

    pub fn into_element(
        self,
        palette: ControlPalette,
        metrics: ControlMetrics,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        let Self {
            id,
            title,
            x,
            y,
            width,
            height,
            focus,
            drag,
            padding,
            reduced,
            material,
            material_state,
            material_opacity,
            children,
            on_close,
            on_move,
            _view,
        } = self;

        let reduced = reduced || cx.reduce_motion();
        let motion = ReliefMotion::default();
        let window_label = title.clone();
        let has_material = material.is_some() || material_state.is_some();
        let movable = on_move.is_some();
        let caption = div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_size(px(metrics.body_size))
            .text_color(rgb(palette.text));
        let caption = if movable {
            caption.child(motion.lettering(title, palette.text, palette))
        } else {
            caption.child(title)
        };
        let titlebar = div()
            .id(sub_id(&id, "titlebar"))
            .relative()
            .h(px(36.0))
            .flex_shrink_0()
            .px(px(padding))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .border_b_1()
            .border_color(if has_material {
                rgba(0x00000000)
            } else {
                rgb(palette.border)
            })
            .when(movable, |bar| {
                bar.cursor_pointer().relief_feedback(
                    palette,
                    false,
                    reduced,
                    ReliefKind::Inscription,
                    motion.clone(),
                )
            })
            .on_mouse_down(MouseButton::Left, {
                let focus = focus.clone();
                let drag = drag.clone();
                cx.listener(
                    move |_view: &mut V,
                          event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut Context<V>| {
                        focus.focus(window, cx);
                        if movable {
                            drag.set(Some((
                                f32::from(event.position.x),
                                f32::from(event.position.y),
                            )));
                        }
                    },
                )
            })
            .child(motion.wrap(caption))
            .when_some(on_close, |bar, close| {
                // A close gesture must never arm a titlebar drag. Let GPUI
                // cancel a release outside, and activate keyboard clicks once.
                bar.child(
                    Button::new(sub_id(&id, "close"), crate::control_text("关闭", "Close"))
                        .variant(ButtonVariant::Ghost)
                        .square(true)
                        .square_size(24.)
                        .with_icon(IconSource::builtin(IconKind::Close), 14.)
                        .on_click(cx.listener(move |view, _, window, cx| {
                            cx.stop_propagation();
                            close(view, window, cx);
                        }))
                        .into_animated_element(palette, metrics, reduced)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                )
            });
        let mut content = div()
            .flex_1()
            .flex()
            .flex_col()
            .p(px(padding))
            .overflow_hidden();
        for child in children {
            content = content.child(child);
        }

        let mut root = div()
            .id(id)
            .role(Role::Window)
            .aria_label(window_label)
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(width))
            .h(px(height))
            .flex()
            .flex_col()
            .border_1()
            .border_color(rgba(0))
            .rounded(px(metrics.card_radius))
            .tab_index(0)
            .track_focus(&focus)
            .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)));

        if let Some(movement) = on_move {
            let move_by = cx.listener(move |view, delta: &(f32, f32), window, cx| {
                movement(view, delta.0, delta.1, window, cx);
            });
            root = root.child(titlebar_drag(drag, focus.clone(), move_by));
        } else {
            drag.set(None);
        }

        root = if has_material {
            root.bg(rgba(0x00000000))
        } else {
            root.bg(rgb(palette.card))
        };

        if let Some(state) = material_state {
            root = panel_material(root, state, metrics.card_radius, Some(&focus), reduced);
        } else if let Some(material) = material {
            root = root.child(
                div()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .size_full()
                    .rounded(px(metrics.card_radius))
                    .overflow_hidden()
                    .opacity(material_opacity)
                    .child(material),
            );
        } else {
            root = root.child(panel_plate(palette, metrics.card_radius));
        }

        root.child(titlebar).child(content)
    }
}

/// A fast pointer can leave the old panel bounds before its next layout.
/// Only the titlebar arms this gesture. Observe its continuation in capture,
/// including over a child or sibling that consumes the event in bubble.
fn titlebar_drag(
    drag: Rc<Cell<Option<(f32, f32)>>>,
    focus: FocusHandle,
    move_by: impl Fn(&(f32, f32), &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |_, _, w, _| {
            // Detect a transition, not an initially inactive host (a titlebar
            // may receive the very click which brings the host forward).
            let deactivated = w.with_global_id("window-drag".into(), |id, w| {
                w.with_element_state(id, |active: Option<bool>, w| {
                    let now = w.is_window_active();
                    (active == Some(true) && !now, now)
                })
            });
            if deactivated || !focus.is_focused(w) {
                drag.set(None);
            }

            // A new press cannot continue a gesture whose release was lost.
            let reset = drag.clone();
            w.on_mouse_event(move |e: &MouseDownEvent, phase, _, _| {
                if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                    reset.set(None);
                }
            });
            let moving = drag.clone();
            w.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let Some((x, y)) = moving.get() else {
                    return;
                };
                if e.pressed_button != Some(MouseButton::Left) || !focus.is_focused(w) {
                    moving.set(None);
                    return;
                }
                let next = (f32::from(e.position.x), f32::from(e.position.y));
                if next != (x, y) {
                    moving.set(Some(next));
                    move_by(&(next.0 - x, next.1 - y), w, cx);
                }
            });
            w.on_mouse_event(move |e: &MouseUpEvent, phase, _, _| {
                if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                    drag.set(None);
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
#[gpui::test]
fn closing_can_be_cancelled_without_dragging_the_titlebar(cx: &mut gpui::TestAppContext) {
    use gpui::point;

    #[derive(Default)]
    struct State {
        drag: Rc<Cell<Option<(f32, f32)>>>,
        movement: Cell<(f32, f32)>,
        closes: Cell<usize>,
    }
    struct View(FocusHandle, Rc<State>);
    impl Render for View {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(
                FloatingWindow::<Self>::new(
                    "window".into(),
                    "Panel",
                    0.,
                    0.,
                    220.,
                    112.,
                    &self.0,
                    self.1.drag.clone(),
                )
                .reduced_motion(true)
                .on_move(|s, x, y, _, _| s.1.movement.set((x, y)))
                .on_close(|s, _, _| s.1.closes.set(s.1.closes.get() + 1))
                .into_element(ControlPalette::LIGHT, ControlMetrics::DEFAULT, cx),
            )
        }
    }
    let state = Rc::new(State::default());
    let (_, window) = cx.add_window_view(|_, cx| View(cx.focus_handle(), state.clone()));
    let close = point(px(194.), px(18.));
    let title = point(px(52.), px(18.));
    let left = MouseButton::Left;
    window.simulate_mouse_down(close, left, Default::default());
    assert_eq!(state.drag.get(), None);
    assert_eq!(state.closes.get(), 0);
    window.simulate_mouse_up(title, left, Default::default());
    assert_eq!(state.closes.get(), 0);
    window.simulate_mouse_down(title, left, Default::default());
    window.simulate_mouse_move(point(px(60.), px(22.)), left, Default::default());
    assert_eq!(state.movement.get(), (8., 4.));
    window.simulate_mouse_up(point(px(310.), px(30.)), left, Default::default());
    assert_eq!(state.drag.get(), None);
    window.simulate_click(close, Default::default());
    assert_eq!(state.closes.get(), 1);
}

#[cfg(test)]
#[gpui::test]
fn titlebar_drag_crosses_panels_and_cancels_on_focus_loss(cx: &mut gpui::TestAppContext) {
    use gpui::point;
    use std::cell::RefCell;

    struct View {
        focus: FocusHandle,
        drag: Rc<Cell<Option<(f32, f32)>>>,
        moves: Rc<RefCell<Vec<(f32, f32)>>>,
        movable: bool,
    }

    impl Render for View {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let mut panel = FloatingWindow::<Self>::new(
                "window".into(),
                "Panel",
                0.,
                0.,
                220.,
                112.,
                &self.focus,
                self.drag.clone(),
            )
            .reduced_motion(true);
            if self.movable {
                panel = panel.on_move(|view, dx, dy, _, cx| {
                    view.moves.borrow_mut().push((dx, dy));
                    cx.notify();
                });
            }
            div()
                .relative()
                .size_full()
                .child(panel.into_element(ControlPalette::DARK, ControlMetrics::DEFAULT, cx))
                .child(
                    div()
                        .absolute()
                        .left(px(250.))
                        .top_0()
                        .size(px(170.))
                        .occlude()
                        .on_mouse_move(|_, _, cx| cx.stop_propagation())
                        .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                )
        }
    }

    let drag = Rc::new(Cell::new(None));
    let moves = Rc::new(RefCell::new(Vec::new()));
    let (view, window) = cx.add_window_view(|_, cx| View {
        focus: cx.focus_handle(),
        drag: drag.clone(),
        moves: moves.clone(),
        movable: true,
    });
    window.update(|w, _| w.activate_window());
    window.run_until_parked();
    let title = point(px(52.), px(18.));
    let outside = point(px(301.), px(38.));
    let across = point(px(295.), px(44.));
    let left = MouseButton::Left;

    window.simulate_mouse_down(title, left, Default::default());
    window.simulate_mouse_move(outside, left, Default::default());
    window.simulate_mouse_move(outside, left, Default::default());
    window.simulate_mouse_move(across, left, Default::default());
    window.simulate_mouse_up(across, left, Default::default());
    assert_eq!(drag.get(), None);
    assert_eq!(moves.borrow().as_slice(), &[(249., 20.), (-6., 6.)]);

    window.simulate_mouse_down(title, left, Default::default());
    window.simulate_mouse_move(outside, None, Default::default());
    assert_eq!(drag.get(), None);

    window.simulate_mouse_down(title, left, Default::default());
    window.update(|w, cx| {
        w.blur(cx);
        w.draw(cx).clear(cx);
    });
    assert_eq!(drag.get(), None);

    window.simulate_mouse_down(title, left, Default::default());
    assert!(drag.get().is_some());
    window.deactivate_window();
    window.update(|w, cx| w.draw(cx).clear(cx));
    assert_eq!(drag.get(), None);

    window.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.movable = false;
            cx.notify();
        })
    });
    window.run_until_parked();
    window.simulate_mouse_down(title, left, Default::default());
    window.simulate_mouse_move(outside, left, Default::default());
    assert_eq!(drag.get(), None);
    assert_eq!(moves.borrow().len(), 2);
}
