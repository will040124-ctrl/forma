//! Exercise both ceramic keys and the numeric focus target through GPUI.
use super::*;
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point};

struct Panel {
    focus: FocusHandle,
    after: FocusHandle,
    disabled: bool,
    value: f32,
    changes: Vec<f32>,
    shortcuts: Vec<String>,
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let stepper = NumberStepper::<Self>::new(
            "gain".into(),
            self.value,
            -0.5,
            1.1,
            &self.focus,
            |panel, value, _, cx| {
                panel.value = value;
                panel.changes.push(value);
                cx.notify();
            },
        )
        .label("Gain")
        .unit("dB")
        .step(0.25)
        .readout_width(92.)
        .disabled(self.disabled)
        .reduced_motion(true)
        .into_element(ControlPalette::DARK, ControlMetrics::DEFAULT, cx);
        div()
            .id("numeric-host")
            .flex()
            .flex_col()
            .items_start()
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, _, _| {
                s.shortcuts.push(e.keystroke.key.to_string())
            }))
            .child(stepper)
            .child(
                div()
                    .id("after")
                    .size(px(12.))
                    .tab_index(0)
                    .track_focus(&self.after),
            )
    }
}

fn mount(cx: &mut TestAppContext, disabled: bool) -> (Entity<Panel>, &mut VisualTestContext) {
    let (host, win) = cx.add_window_view(|_, cx| Panel {
        focus: cx.focus_handle(),
        after: cx.focus_handle().tab_stop(true),
        disabled,
        value: 0.,
        changes: Vec::new(),
        shortcuts: Vec::new(),
    });
    win.update(|w, _| w.activate_window());
    win.run_until_parked();
    (host, win)
}

#[gpui::test]
fn clicking_rapidly_reaches_the_short_last_step_and_focus_returns_to_the_readout(
    cx: &mut TestAppContext,
) {
    let (host, win) = mount(cx, false);
    let mods = Modifiers::default();
    let minus = point(px(16.), px(16.));
    let plus = point(px(147.), px(16.));
    let away = point(px(255.), px(88.));
    win.simulate_mouse_down(plus, MouseButton::Left, mods);
    win.simulate_mouse_move(away, MouseButton::Left, mods);
    win.simulate_mouse_up(away, MouseButton::Left, mods);
    win.update(|_, cx| assert!(host.read(cx).changes.is_empty()));

    for _ in 0..5 {
        win.simulate_click(plus, mods);
    }
    win.update(|w, cx| {
        assert!(host.read(cx).focus.is_focused(w));
        assert_eq!(host.read(cx).changes, [0.25, 0.5, 0.75, 1., 1.1]);
    });
    // The disabled end key emits nothing. The first decrement returns to
    // 1.00 even though the short last interval was only 0.10.
    win.simulate_click(plus, mods);
    win.simulate_click(minus, mods);
    win.simulate_keystrokes("shift-down");
    win.update(|w, cx| {
        let panel = host.read(cx);
        assert!(panel.focus.is_focused(w));
        assert_eq!(panel.changes, [0.25, 0.5, 0.75, 1., 1.1, 1., 0.]);
        assert!(panel.shortcuts.is_empty());
    });
}

#[gpui::test]
fn keyboard_limits_consume_plain_arrows_and_preserve_parent_shortcuts(cx: &mut TestAppContext) {
    let (host, win) = mount(cx, false);
    win.simulate_click(point(px(80.), px(16.)), Modifiers::default());
    win.update(|w, cx| assert!(host.read(cx).focus.is_focused(w)));
    win.simulate_keystrokes("ctrl-right alt-home");
    win.simulate_keystrokes("home");
    win.simulate_keystrokes("left");
    for _ in 0..3 {
        win.simulate_keystrokes("up");
    }
    win.simulate_keystrokes("end");
    win.simulate_keystrokes("right");
    win.simulate_keystrokes("down");
    win.update(|_, cx| {
        let panel = host.read(cx);
        assert_eq!(panel.shortcuts, ["right", "home"]);
        assert_eq!(panel.changes, [-0.5, -0.25, 0., 0.25, 1.1, 1.]);
    });
}

#[gpui::test]
fn disabled_keys_and_readout_are_inert_and_skipped_by_tab(cx: &mut TestAppContext) {
    let (host, win) = mount(cx, true);
    for x in [16., 80., 147.] {
        win.simulate_click(point(px(x), px(16.)), Modifiers::default());
        win.update(|w, cx| assert!(!host.read(cx).focus.is_focused(w)));
    }
    win.update(|w, cx| {
        w.focus_next(cx);
        assert!(host.read(cx).after.is_focused(w));
    });
    win.simulate_keystrokes("up");
    win.update(|_, cx| {
        let panel = host.read(cx);
        assert!(panel.changes.is_empty());
        assert_eq!(panel.shortcuts, ["up"]);
    });
}
