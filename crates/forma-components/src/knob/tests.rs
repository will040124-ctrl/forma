use super::*;
use gpui::{Modifiers, TestAppContext, point};

#[test]
fn scale_runs_clockwise_with_ninety_degrees_clear_at_bottom() {
    let start = paint::radial(0.);
    let end = paint::radial(1.);
    assert!(start.x < px(0.) && end.x > px(0.) && start.y > px(0.));
    assert_eq!(paint::radial(0.5), point(px(0.), px(-1.)));
    assert_eq!(start.x, -end.x);
    assert_eq!(start.y, end.y);
    assert!((f32::from(end.y) - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.001);
}

#[test]
fn changing_gain_preserves_substeps_and_stops_at_both_extremes() {
    let scale = Scale {
        min: -10.,
        max: 10.,
        step: 1.,
    };
    let mut drag = Drag {
        y: 80.,
        fraction: 0.5,
        value: 0.,
    };
    assert_eq!(drag.advance(64., false, scale), Some(2.));
    assert_eq!(drag.advance(64., true, scale), None);
    assert_eq!(drag.advance(40., true, scale), None);
    assert_eq!(drag.advance(15., true, scale), Some(3.));
    let uneven = Scale { step: 3., ..scale };
    assert_eq!(drag.advance(-500., false, uneven), Some(10.));
    assert_eq!(drag.advance(500., false, uneven), Some(-10.));
}

struct Fixture {
    focus: FocusHandle,
    drag: Rc<Cell<bool>>,
    value: Rc<Cell<f32>>,
    disabled: bool,
}

impl Render for Fixture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().flex().items_start().child(
            RotaryKnob::<Self>::new(
                "gain".into(),
                self.value.get(),
                0.,
                100.,
                &self.focus,
                self.drag.clone(),
                |view, value, _, _| view.value.set(value),
            )
            .step(1.)
            .label("Gain")
            .reset_value(25.)
            .disabled(self.disabled)
            .reduced_motion(true)
            .into_element(ControlPalette::LIGHT, ControlMetrics::DEFAULT, cx),
        )
    }
}

#[gpui::test]
fn drag_outside_then_reset_and_operate_from_keyboard(cx: &mut TestAppContext) {
    let drag = Rc::new(Cell::new(false));
    let value = Rc::new(Cell::new(50.));
    let (host, win) = cx.add_window_view(|_, cx| Fixture {
        focus: cx.focus_handle(),
        drag: drag.clone(),
        value: value.clone(),
        disabled: false,
    });
    win.update(|w, _| w.activate_window());
    win.run_until_parked();
    let at = |y| point(px(44.), px(y));
    let left = MouseButton::Left;
    let right = MouseButton::Right;
    win.simulate_mouse_down(at(44.), left, Modifiers::default());
    assert!(drag.get());
    assert_eq!(value.get(), 50.);
    win.simulate_mouse_move(at(108.), left, Modifiers::default());
    assert_eq!(value.get(), 10.);
    win.simulate_mouse_move(
        at(28.),
        left,
        Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    assert_eq!(value.get(), 15.);
    win.simulate_mouse_up(at(180.), left, Modifiers::default());
    assert!(!drag.get());
    win.simulate_mouse_down(at(44.), right, Modifiers::default());
    win.simulate_mouse_up(at(44.), right, Modifiers::default());
    assert_eq!(value.get(), 25.);
    win.simulate_keystrokes("shift-up");
    assert_eq!(value.get(), 29.);
    win.simulate_keystrokes("ctrl-left");
    assert_eq!(value.get(), 29.);
    win.simulate_keystrokes("home");
    assert_eq!(value.get(), 0.);
    win.simulate_keystrokes("end");
    assert_eq!(value.get(), 100.);
    win.simulate_event(MouseDownEvent {
        button: left,
        position: at(44.),
        click_count: 2,
        ..Default::default()
    });
    assert!(!drag.get());
    assert_eq!(value.get(), 25.);
    win.simulate_mouse_up(at(44.), left, Modifiers::default());
    win.simulate_mouse_down(at(44.), left, Modifiers::default());
    assert!(drag.get());
    win.update(|w, cx| {
        host.update(cx, |view, cx| {
            view.disabled = true;
            cx.notify();
        });
        w.draw(cx).clear(cx);
    });
    assert!(!drag.get());
    win.simulate_mouse_move(at(16.), left, Modifiers::default());
    win.simulate_mouse_up(at(16.), left, Modifiers::default());
    win.simulate_keystrokes("up");
    assert_eq!(value.get(), 25.);
}
