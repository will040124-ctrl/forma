use forma_components::Select;
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Context, FocusHandle, Modifiers, Render, TestAppContext, VisualTestContext, Window,
    WindowHandle, div, point, prelude::*, px, size,
};

struct Picker {
    open: bool,
    value: usize,
    preview: Option<usize>,
    focus: FocusHandle,
}

impl Render for Picker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let select = Select::<Self>::new(
            "picker".into(),
            (0..18).map(|i| format!("Channel {i}")).collect(),
            Some(self.value),
            self.open,
            &self.focus,
        )
        .on_highlight(self.preview, |this, i, _, cx| {
            this.preview = Some(i);
            cx.notify();
        })
        .on_toggle(|this, _, cx| {
            this.open = !this.open;
            this.preview = None;
            cx.notify();
        })
        .on_select(|this, i, _, cx| {
            this.value = i;
            this.open = false;
            this.preview = None;
            cx.notify();
        });
        div().size_full().child(select.into_element(
            ControlPalette::LIGHT,
            ControlMetrics::DEFAULT,
            cx,
        ))
    }
}

fn picker(cx: &mut TestAppContext) -> WindowHandle<Picker> {
    let window = cx.open_window(size(px(420.), px(370.)), |_, cx| Picker {
        open: false,
        value: 2,
        preview: None,
        focus: cx.focus_handle(),
    });
    cx.run_until_parked();
    window.update(cx, |p, w, cx| p.focus.focus(w, cx)).unwrap();
    window
}

#[gpui::test]
fn preview_is_reversible_until_confirmed(cx: &mut TestAppContext) {
    let w = picker(cx);
    let state = |cx: &mut TestAppContext| {
        w.update(cx, |p, _, _| (p.open, p.value, p.preview))
            .unwrap()
    };
    cx.simulate_keystrokes(w.into(), "space down down");
    assert_eq!(state(cx), (true, 2, Some(4)));
    cx.simulate_keystrokes(w.into(), "escape");
    assert_eq!(state(cx), (false, 2, None));
    cx.simulate_keystrokes(w.into(), "enter down enter");
    assert_eq!(state(cx), (false, 3, None));
    cx.simulate_keystrokes(w.into(), "enter home space");
    assert_eq!(state(cx), (false, 0, None));
    cx.simulate_keystrokes(w.into(), "enter end");
    VisualTestContext::from_window(w.into(), cx)
        .simulate_click(point(px(360.), px(340.)), Modifiers::default());
    assert_eq!(state(cx), (false, 0, None));
}

#[gpui::test]
fn last_keyboard_choice_is_under_the_pointer_at_the_bottom(cx: &mut TestAppContext) {
    let w = picker(cx);
    cx.simulate_keystrokes(w.into(), "enter end");
    assert_eq!(w.update(cx, |p, _, _| p.preview).unwrap(), Some(17));
    // The popup sits below the 34px trigger with a 4px gap and 4px padding.
    // Its viewport is 232px high. Click the centre of the last visible row.
    VisualTestContext::from_window(w.into(), cx)
        .simulate_click(point(px(64.), px(258.)), Modifiers::default());
    assert_eq!(
        w.update(cx, |p, _, _| (p.open, p.value)).unwrap(),
        (false, 17)
    );
    // Reopen at the saved value. The first frame should reveal it too.
    cx.simulate_keystrokes(w.into(), "space");
    VisualTestContext::from_window(w.into(), cx)
        .simulate_click(point(px(64.), px(258.)), Modifiers::default());
    assert_eq!(
        w.update(cx, |p, _, _| (p.open, p.value)).unwrap(),
        (false, 17)
    );
}
