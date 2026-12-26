//! Direct manipulation of the glazed cap. The stem may cross headings
//! without visiting intermediate pages. Commit at most once, on release.
use super::{AXIS, CAP_HEIGHT, Target};
use forma_motion::TimedTransition;
use gpui::{
    App, Bounds, CursorStyle, DispatchPhase, FocusHandle, Hitbox, HitboxBehavior, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Window, point, px, size,
};
use std::{cell::Cell, rc::Rc, time::Instant};

type Slots = Rc<[Cell<Option<Pixels>>]>;

pub(super) fn hitbox(rows: &Slots, b: Bounds<Pixels>, w: &mut Window) -> Option<Hitbox> {
    let start = rows.first()?.get()?;
    let end = rows.last()?.get()?;
    let margin = px(CAP_HEIGHT * 0.5 + 3.);
    let region = Bounds::new(
        point(b.left(), start - margin),
        size(px(AXIS * 2. + 3.), end - start + margin * 2.),
    )
    .intersect(&b);
    (!region.is_empty()).then(|| w.insert_hitbox(region, HitboxBehavior::BlockMouseExceptScroll))
}

#[derive(Clone, Copy)]
struct Grab {
    pointer: Point<Pixels>,
    offset: Pixels,
    initial: Pixels,
    on_cap: bool,
}

impl Grab {
    fn at(pointer: Point<Pixels>, centre: Point<Pixels>) -> Self {
        let distance = pointer.y - centre.y;
        let on_cap = distance.abs() <= px(CAP_HEIGHT * 0.5 + 2.);
        Self {
            pointer,
            initial: pointer.y,
            offset: if on_cap { distance } else { px(0.) },
            on_cap,
        }
    }

    fn dragged(self) -> bool {
        (self.pointer.y - self.initial).abs() > px(2.)
    }

    fn position(self) -> Pixels {
        self.pointer.y - self.offset
    }
}

fn nearest(rows: &[Cell<Option<Pixels>>], y: Pixels) -> Option<usize> {
    rows.iter()
        .enumerate()
        .filter_map(|(i, row)| Some((i, f32::from((row.get()? - y).abs()))))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

#[derive(Clone, Default)]
pub(super) struct Grip(Rc<Cell<Option<Grab>>>);

struct State {
    grip: Grip,
    active: usize,
    last: Option<Instant>,
    pressure: TimedTransition,
    _activation: gpui::Subscription,
}

impl State {
    fn new(w: &mut Window, cx: &mut gpui::Context<Self>) -> Self {
        // GPUI retains the focused element across Alt+Tab. Cancel at the
        // activation edge even if no frame is painted before returning.
        // An initially hidden window has not lost an active drag.
        let mut active = w.is_window_active();
        let activation = cx.observe_window_activation(w, move |state, w, _| {
            let next = w.is_window_active();
            if active && !next {
                state.grip.cancel();
            }
            active = next;
        });
        Self {
            grip: Grip::default(),
            active: 0,
            last: None,
            pressure: TimedTransition::default(),
            _activation: activation,
        }
    }
}

impl Grip {
    pub(super) fn retained(
        focus: &FocusHandle,
        target: Target,
        reduced: bool,
        w: &mut Window,
        cx: &mut App,
    ) -> (Self, f32) {
        w.use_keyed_state("selector-grip", cx, State::new)
            .update(cx, |state, _| {
                if state.active != target.index || !focus.is_focused(w) {
                    state.grip.cancel();
                }
                state.active = target.index;
                let held = state.grip.0.get().is_some_and(|g| g.on_cap || g.dragged());
                let now = Instant::now();
                let dt = state.last.map_or(1. / 120., |t| {
                    now.saturating_duration_since(t).as_secs_f32()
                });
                let moving =
                    state
                        .pressure
                        .step(held, if held { 0.076 } else { 0.132 }, dt, reduced);
                state.last = moving.then_some(now);
                if moving {
                    w.request_animation_frame();
                }
                (state.grip.clone(), state.pressure.value())
            })
    }

    pub(super) fn offset(&self, b: Bounds<Pixels>, target: Target) -> Option<f32> {
        let g = self.0.get()?;
        if !g.on_cap && !g.dragged() {
            return None;
        }
        Some(f32::from(g.position() - b.top()).clamp(target.first, target.last))
    }

    pub(super) fn bind(
        self,
        hit: Hitbox,
        centre: Point<Pixels>,
        slots: Slots,
        focus: FocusHandle,
        change: impl Fn(&usize, &mut Window, &mut App) + 'static,
        w: &mut Window,
    ) {
        let style = if self.0.get().is_some() {
            CursorStyle::ClosedHand
        } else if Grab::at(w.mouse_position(), centre).on_cap {
            CursorStyle::OpenHand
        } else {
            CursorStyle::PointingHand
        };
        w.set_cursor_style(style, &hit);
        let keep = hit.bounds.dilate(px(15.));
        let down = self.0.clone();
        let down_focus = focus.clone();
        w.on_mouse_event(move |event: &MouseDownEvent, phase, w, cx| {
            if phase == DispatchPhase::Capture
                && event.button == MouseButton::Left
                && hit.is_hovered(w)
            {
                down_focus.focus(w, cx);
                down.set(Some(Grab::at(event.position, centre)));
                cx.stop_propagation();
                w.refresh();
            }
        });
        let moved = self.0.clone();
        let move_focus = focus.clone();
        w.on_mouse_event(move |event: &MouseMoveEvent, phase, w, cx| {
            if phase != DispatchPhase::Capture {
                return;
            }
            let Some(mut grab) = moved.get() else { return };
            if event.pressed_button == Some(MouseButton::Left)
                && move_focus.is_focused(w)
                && keep.contains(&event.position)
            {
                grab.pointer = event.position;
                moved.set(Some(grab));
            } else {
                moved.set(None);
            }
            cx.stop_propagation();
            w.refresh();
        });
        let up = self.0.clone();
        w.on_mouse_event(move |event: &MouseUpEvent, phase, w, cx| {
            if phase != DispatchPhase::Capture || event.button != MouseButton::Left {
                return;
            }
            let Some(grab) = up.take() else { return };
            if focus.is_focused(w)
                && keep.contains(&event.position)
                && let Some(i) = nearest(&slots, event.position.y - grab.offset)
            {
                change(&i, w, cx);
            }
            cx.stop_propagation();
            w.refresh();
        });
    }

    pub(super) fn cancel(&self) -> bool {
        self.0.take().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guide(
        cx: &mut gpui::TestAppContext,
    ) -> (
        Rc<Cell<usize>>,
        Rc<Cell<usize>>,
        &mut gpui::VisualTestContext,
    ) {
        use forma_theme::{ControlMetrics, ControlPalette};
        use gpui::{Context, div, prelude::*};

        struct Host {
            selected: Rc<Cell<usize>>,
            changes: Rc<Cell<usize>>,
            focus: FocusHandle,
        }

        impl Render for Host {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let sidebar = crate::Tabs::new(
                    "guide".into(),
                    vec!["Output".into(), "Tuning".into(), "Appearance".into()],
                    self.selected.get(),
                    &self.focus,
                    |s: &mut Self, i, _, cx| {
                        s.changes.set(s.changes.get() + 1);
                        s.selected.set(i);
                        cx.notify();
                    },
                )
                .porcelain_selector()
                .section_headings(vec![(0, "Playback".into()), (2, "Interface".into())])
                .reduced_motion(true)
                .into_element(ControlPalette::LIGHT, ControlMetrics::DEFAULT, cx);
                div().size_full().child(div().w(px(165.)).child(sidebar))
            }
        }

        let selected = Rc::new(Cell::new(0));
        let changes = Rc::new(Cell::new(0));
        let (_, win) = cx.add_window_view(|_, cx| Host {
            selected: selected.clone(),
            changes: changes.clone(),
            focus: cx.focus_handle(),
        });
        (selected, changes, win)
    }

    fn seat(index: usize) -> Point<Pixels> {
        point(px(8.), px([41., 79., 154.][index]))
    }

    #[gpui::test]
    fn one_commit_on_release_and_no_extra_keyboard_stop(cx: &mut gpui::TestAppContext) {
        let (selected, changes, win) = guide(cx);
        let state = || (selected.get(), changes.get());
        let left = MouseButton::Left;
        win.simulate_mouse_down(seat(0), left, Default::default());
        win.simulate_mouse_move(seat(1), left, Default::default());
        win.simulate_mouse_move(seat(2), left, Default::default());
        assert_eq!(state(), (0, 0));
        win.simulate_mouse_up(seat(2), left, Default::default());
        assert_eq!(state(), (2, 1));

        for escape in [false, true] {
            win.simulate_mouse_down(seat(2), left, Default::default());
            win.simulate_mouse_move(seat(0), left, Default::default());
            if escape {
                win.simulate_keystrokes("escape");
            } else {
                win.simulate_mouse_move(point(px(100.), seat(0).y), left, Default::default());
            }
            win.simulate_mouse_up(seat(0), left, Default::default());
            assert_eq!(state(), (2, 1), "cancel via escape={escape}");
        }
        win.simulate_click(seat(1), Default::default());
        assert_eq!(state(), (1, 2));
        win.simulate_keystrokes("down");
        assert_eq!(state(), (2, 3));
        win.simulate_click(point(px(101.), seat(0).y), Default::default());
        assert_eq!(state(), (0, 4));
    }

    #[gpui::test]
    fn deactivation_cancels_the_grip_before_release_or_return(cx: &mut gpui::TestAppContext) {
        let (selected, changes, win) = guide(cx);
        let state = || (selected.get(), changes.get());
        let activate = |win: &mut gpui::VisualTestContext| {
            win.update(|w, _| w.activate_window());
            win.run_until_parked();
        };
        let left = MouseButton::Left;
        activate(win);
        for return_before_release in [false, true] {
            win.simulate_mouse_down(seat(0), left, Default::default());
            win.simulate_mouse_move(seat(2), left, Default::default());
            win.deactivate_window();
            if return_before_release {
                // A quick round-trip can arrive before the next draw.
                activate(win);
            }
            win.simulate_mouse_up(seat(2), left, Default::default());
            assert_eq!(state(), (0, 0));
            if !return_before_release {
                activate(win);
            }
        }

        // Losing local focus must also disarm the original press, even
        // when the pointer is still within the channel.
        win.simulate_mouse_down(seat(0), left, Default::default());
        win.simulate_mouse_move(seat(1), left, Default::default());
        win.update(|w, cx| w.blur(cx));
        win.simulate_mouse_up(seat(1), left, Default::default());
        assert_eq!(state(), (0, 0));

        win.simulate_mouse_down(seat(0), left, Default::default());
        win.simulate_mouse_move(seat(2), left, Default::default());
        win.simulate_mouse_up(seat(2), left, Default::default());
        assert_eq!(state(), (2, 1));
        win.simulate_keystrokes("up");
        assert_eq!(state(), (1, 2));
    }

    #[test]
    fn preserve_grip_and_skip_section_titles() {
        let rows = [40., 78., 153.].map(|y| Cell::new(Some(px(y))));
        let mut grip = Grab::at(point(px(8.), px(85.)), point(px(8.), px(78.)));
        assert_eq!(grip.position(), px(78.));
        grip.pointer.y = px(122.);
        assert_eq!(nearest(&rows, grip.position()), Some(1));
        grip.pointer.y += px(1.);
        assert_eq!(nearest(&rows, grip.position()), Some(2));
        assert_eq!(nearest(&rows, px(-10.)), Some(0));
        assert_eq!(nearest(&rows, px(300.)), Some(2));
    }
}
