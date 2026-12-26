//! Exercise the real GPUI down/move/up and focus paths, including a popup
//! positioned over other controls and a caller replacing the current value.
use crate::{Checkbox, Menu, MenuEntry, RadioGroup, Select};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Context, FocusHandle, KeyUpEvent, Keystroke, MouseButton, TestAppContext, VisualTestContext,
    Window, div, point, prelude::*, px,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct State {
    checked: bool,
    radio: usize,
    open: bool,
    choice: Option<usize>,
    active: Option<usize>,
    command: Option<usize>,
    count: usize,
}

struct Panel {
    value: State,
    focus: [FocusHandle; 4],
    disabled: bool,
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = ControlPalette::LIGHT;
        let metrics = ControlMetrics::DEFAULT;
        let options = || vec!["本地".into(), "Streaming".into(), "オフライン".into()];
        let check =
            Checkbox::<Self>::new("check".into(), "缓存", self.value.checked, &self.focus[0])
                .disabled(self.disabled)
                .reduced_motion(true)
                .on_toggle(|s, value, _, cx| {
                    s.value.checked = value;
                    s.value.count += 1;
                    cx.notify();
                })
                .into_element(palette, metrics, cx);
        let radio =
            RadioGroup::<Self>::new("radio".into(), options(), self.value.radio, &self.focus[1])
                .horizontal(false)
                .disabled(self.disabled)
                .reduced_motion(true)
                .on_select(|s, index, _, cx| {
                    s.value.radio = index;
                    s.value.count += 1;
                    cx.notify();
                })
                .into_element(palette, metrics, cx);
        let select = Select::<Self>::new(
            "select".into(),
            options(),
            self.value.choice,
            self.value.open,
            &self.focus[2],
        )
        .disabled(self.disabled)
        .reduced_motion(true)
        .on_toggle(|s, _, cx| {
            s.value.open = !s.value.open;
            s.value.count += 1;
            cx.notify();
        })
        .on_select(|s, index, _, cx| {
            s.value.choice = Some(index);
            s.value.open = false;
            s.value.count += 1;
            cx.notify();
        })
        .into_element(palette, metrics, cx);
        let menu = Menu::<Self>::new(
            "menu".into(),
            vec![
                MenuEntry::item("Open").shortcut("Ctrl O"),
                MenuEntry::separator(),
                MenuEntry::item("Unavailable").disabled(true),
                MenuEntry::item("Close"),
            ],
            self.value.active,
            &self.focus[3],
        )
        .disabled(self.disabled)
        .reduced_motion(true)
        .on_active(|s, index, _, cx| {
            s.value.active = Some(index);
            cx.notify();
        })
        .on_activate(|s, index, _, cx| {
            s.value.command = Some(index);
            s.value.count += 1;
            cx.notify();
        })
        .into_element(palette, metrics, cx);
        let at = |x, y| div().absolute().left(px(x)).top(px(y)).w(px(200.));
        div()
            .relative()
            .size_full()
            .child(at(0., 0.).child(check))
            .child(at(0., 40.).child(radio))
            .child(at(0., 174.).child(select))
            .child(at(226., 0.).child(menu))
    }
}

fn cancel(win: &mut VisualTestContext, x: f32, y: f32) {
    let away = point(px(214.), px(10.));
    win.simulate_mouse_down(point(px(x), px(y)), MouseButton::Left, Default::default());
    win.simulate_mouse_move(away, MouseButton::Left, Default::default());
    win.simulate_mouse_up(away, MouseButton::Left, Default::default());
}

#[gpui::test]
fn releases_commit_once_and_dragging_away_cancels(cx: &mut TestAppContext) {
    let (panel, win) = cx.add_window_view(|_, cx| Panel {
        value: State::default(),
        focus: std::array::from_fn(|_| cx.focus_handle()),
        disabled: false,
    });
    let state = |win: &mut VisualTestContext| win.update(|_, cx| panel.read(cx).value.clone());
    for (x, y) in [(43., 14.), (56., 94.), (80., 190.), (263., 96.)] {
        cancel(win, x, y);
        assert_eq!(state(win).count, 0);
    }
    win.simulate_click(point(px(44.), px(14.)), Default::default());
    assert!(state(win).checked);
    win.simulate_click(point(px(44.), px(94.)), Default::default());
    assert_eq!(state(win).radio, 1);
    for (key, expected) in [("end", 2), ("home", 0), ("down", 1)] {
        win.simulate_keystrokes(key);
        assert_eq!(state(win).radio, expected);
    }
    win.simulate_click(point(px(80.), px(190.)), Default::default());
    assert!(state(win).open);
    cancel(win, 50., 260.);
    assert!(state(win).open);
    assert_eq!(state(win).choice, None);
    win.simulate_click(point(px(50.), px(260.)), Default::default());
    assert_eq!(state(win).choice, Some(1));
    assert!(!state(win).open);
    win.simulate_keystrokes("space");
    win.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse("space").unwrap(),
    });
    assert!(state(win).open);
    win.simulate_keystrokes("escape");
    assert!(!state(win).open);
    win.simulate_click(point(px(80.), px(190.)), Default::default());
    win.simulate_click(point(px(214.), px(10.)), Default::default());
    assert!(!state(win).open);
    assert_eq!(state(win).count, 11);

    win.simulate_click(point(px(268.), px(60.)), Default::default());
    assert_eq!(state(win).command, None);
    win.simulate_click(point(px(268.), px(95.)), Default::default());
    assert_eq!(state(win).command, Some(3));
    win.simulate_keystrokes("home");
    win.simulate_keystrokes("enter");
    assert_eq!(state(win).command, Some(0));
    assert_eq!(state(win).count, 13);

    win.update(|_, cx| {
        panel.update(cx, |s, cx| {
            s.disabled = true;
            cx.notify();
        })
    });
    win.run_until_parked();
    let before = state(win);
    for (x, y) in [(43., 14.), (56., 55.), (80., 190.), (263., 96.)] {
        win.simulate_click(point(px(x), px(y)), Default::default());
    }
    win.simulate_keystrokes("down enter");
    assert_eq!(state(win), before);
}
