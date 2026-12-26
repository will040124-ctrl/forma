//! Drive the mounted control, including GPUI focus traversal and capture.
use super::*;
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};

struct Panel {
    ends: [FocusHandle; 2],
    after: FocusHandle,
    disabled: bool,
    values: [f32; 2],
    changes: Vec<[f32; 2]>,
    shortcuts: Vec<String>,
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let slider = RangeSlider::<Self>::new(
            "cue".into(),
            self.values,
            0.,
            20.,
            [&self.ends[0], &self.ends[1]],
            |panel, pair, _, cx| {
                panel.values = pair;
                panel.changes.push(pair);
                cx.notify();
            },
        )
        .labels("In", "Out")
        .minimum_gap(3.)
        .step(1.)
        .disabled(self.disabled)
        .reduced_motion(true)
        .into_element(ControlPalette::LIGHT, ControlMetrics::DEFAULT, cx);
        div()
            .id("range-host")
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, _, _| {
                s.shortcuts.push(e.keystroke.key.to_string())
            }))
            .child(div().w(px(200.)).child(slider))
            .child(
                div()
                    .id("after")
                    .size(px(12.))
                    .tab_index(0)
                    .track_focus(&self.after),
            )
    }
}

fn mount(cx: &mut TestAppContext) -> (Entity<Panel>, &mut VisualTestContext) {
    let (panel, win) = cx.add_window_view(|_, cx| Panel {
        ends: std::array::from_fn(|_| cx.focus_handle()),
        after: cx.focus_handle().tab_stop(true),
        disabled: false,
        values: [5., 15.],
        changes: Vec::new(),
        shortcuts: Vec::new(),
    });
    win.update(|w, _| w.activate_window());
    win.run_until_parked();
    (panel, win)
}

#[gpui::test]
fn off_center_drag_keeps_its_handle_and_releases_outside(cx: &mut TestAppContext) {
    let (host, win) = mount(cx);
    let left = MouseButton::Left;
    let mods = Modifiers::default();
    let at = |x, y| point(px(x), px(y));
    // A 200 px slot places the initial cap centres at x = 52 and 148.
    // Grabbing four pixels off-centre must not cause a half-step jump.
    win.simulate_mouse_down(at(56., 18.), left, mods);
    win.update(|w, cx| {
        assert!(host.read(cx).ends[0].is_focused(w));
        assert!(host.read(cx).changes.is_empty());
    });
    win.simulate_mouse_move(at(72., 18.), left, mods);
    win.simulate_mouse_move(at(324., 100.), left, mods);
    win.simulate_mouse_up(at(324., 100.), left, mods);
    win.simulate_mouse_move(at(2., 18.), left, mods);
    win.update(|_, cx| {
        assert_eq!(host.read(cx).changes, [[7., 15.], [12., 15.]]);
    });

    win.simulate_mouse_down(at(148., 18.), left, mods);
    win.simulate_mouse_move(at(3., 104.), left, mods);
    win.simulate_mouse_move(at(326., 104.), left, mods);
    win.simulate_mouse_up(at(326., 104.), left, mods);
    win.update(|w, cx| {
        let panel = host.read(cx);
        assert!(panel.ends[1].is_focused(w));
        assert_eq!(panel.changes, [[7., 15.], [12., 15.], [12., 20.]]);
    });
}

#[gpui::test]
fn both_tab_stops_respect_the_gap_and_leave_shortcuts_to_the_parent(cx: &mut TestAppContext) {
    let (host, win) = mount(cx);
    win.simulate_click(point(px(52.), px(18.)), Modifiers::default());
    win.simulate_keystrokes("ctrl-right alt-home");
    win.simulate_keystrokes("shift-right");
    win.simulate_keystrokes("end");
    win.simulate_keystrokes("right");
    win.update(|w, cx| {
        let panel = host.read(cx);
        assert_eq!(panel.shortcuts, ["right", "home"]);
        assert_eq!(panel.changes, [[9., 15.], [12., 15.]]);
        w.focus_next(cx);
        assert!(host.read(cx).ends[1].is_focused(w));
    });
    win.simulate_keystrokes("end");
    win.simulate_keystrokes("home");
    win.simulate_keystrokes("left");
    win.update(|w, cx| {
        let panel = host.read(cx);
        assert_eq!(
            panel.changes,
            [[9., 15.], [12., 15.], [12., 20.], [12., 15.]]
        );
        assert_eq!(panel.shortcuts, ["right", "home"]);
        w.focus_next(cx);
        assert!(host.read(cx).after.is_focused(w));
    });
}

#[gpui::test]
fn disabling_mid_drag_cancels_capture_even_after_reenable(cx: &mut TestAppContext) {
    let (host, win) = mount(cx);
    let mods = Modifiers::default();
    let at = |x| point(px(x), px(18.));
    let set_disabled = |win: &mut VisualTestContext, disabled| {
        win.update(|w, cx| {
            host.update(cx, |panel, cx| {
                panel.disabled = disabled;
                cx.notify();
            });
            w.draw(cx).clear(cx);
        });
    };
    win.simulate_mouse_down(at(52.), MouseButton::Left, mods);
    set_disabled(win, true);
    win.simulate_mouse_move(at(4.), MouseButton::Left, mods);
    win.simulate_keystrokes("end");
    win.simulate_click(at(193.), mods);
    set_disabled(win, false);
    win.simulate_mouse_move(at(183.), MouseButton::Left, mods);
    win.simulate_mouse_up(at(183.), MouseButton::Left, mods);
    win.update(|_, cx| assert!(host.read(cx).changes.is_empty()));
    win.simulate_click(at(188.), mods);
    win.update(|_, cx| assert_eq!(host.read(cx).changes, [[5., 20.]]));
}
