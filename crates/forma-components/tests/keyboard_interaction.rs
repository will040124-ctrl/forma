use std::{cell::Cell, rc::Rc};

use forma_components::{Button, ButtonVariant, Checkbox, Toggle};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    AnyWindowHandle, Context, ElementId, FocusHandle, InputEvent, KeyUpEvent, Keystroke, Modifiers,
    Render, TestAppContext, Window, div, prelude::*, px, size,
};

struct Host {
    toggle: bool,
    checked: bool,
    focus_toggle: FocusHandle,
    focus_check: FocusHandle,
    focus_button: FocusHandle,
    activations: Rc<Cell<usize>>,
}

impl Render for Host {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = ControlPalette::DARK;
        let metrics = ControlMetrics::DEFAULT;
        let toggle = Toggle::<Self>::new(
            ElementId::Name("kb:toggle".into()),
            self.toggle,
            &self.focus_toggle,
        )
        .on_toggle(|this, on, _, cx| {
            this.toggle = on;
            cx.notify();
        })
        .into_element(palette, metrics, cx);
        let check = Checkbox::<Self>::new(
            ElementId::Name("kb:check".into()),
            "复选",
            self.checked,
            &self.focus_check,
        )
        .on_toggle(|this, on, _, cx| {
            this.checked = on;
            cx.notify();
        })
        .into_element(palette, metrics, cx);
        let activations = self.activations.clone();
        let button = Button::new(ElementId::Name("kb:button".into()), "执行")
            .variant(ButtonVariant::Elevated)
            .pill()
            .focus(&self.focus_button)
            .on_click(move |_, _, _| activations.set(activations.get() + 1))
            .into_element(palette, metrics);

        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .p(px(8.0))
            .size_full()
            .bg(gpui::rgb(0x0b0d10))
            .child(toggle)
            .child(check)
            .child(button)
    }
}

fn press(cx: &mut TestAppContext, window: AnyWindowHandle, key: &str) {
    cx.simulate_keystrokes(window, key);
    let keystroke = Keystroke {
        modifiers: Modifiers::default(),
        key: key.to_string(),
        key_char: None,
    };
    window
        .update(cx, |_, window, cx| {
            window.dispatch_event(KeyUpEvent { keystroke }.to_platform_input(), cx);
        })
        .unwrap();
    cx.run_until_parked();
}

#[gpui::test]
fn space_and_enter_activate_focused_controls(cx: &mut TestAppContext) {
    let activations = Rc::new(Cell::new(0));
    let window = cx.open_window(size(px(320.0), px(220.0)), |_, cx| Host {
        toggle: false,
        checked: false,
        focus_toggle: cx.focus_handle(),
        focus_check: cx.focus_handle(),
        focus_button: cx.focus_handle(),
        activations: activations.clone(),
    });
    cx.run_until_parked();

    window
        .update(cx, |host, window, cx| host.focus_toggle.focus(window, cx))
        .unwrap();
    press(cx, window.into(), "space");
    assert!(window.update(cx, |host, _, _| host.toggle).unwrap());

    window
        .update(cx, |host, window, cx| host.focus_check.focus(window, cx))
        .unwrap();
    press(cx, window.into(), "enter");
    assert!(window.update(cx, |host, _, _| host.checked).unwrap());

    window
        .update(cx, |host, window, cx| host.focus_button.focus(window, cx))
        .unwrap();
    press(cx, window.into(), "space");
    press(cx, window.into(), "enter");
    assert_eq!(activations.get(), 2);
}
