use std::{cell::Cell, rc::Rc};

use forma_components::{Button, Popover};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Context, ElementId, FocusHandle, Render, TestAppContext, Window, div, prelude::*, px, size,
};

struct Host {
    dismissed: Rc<Cell<bool>>,
    focus: FocusHandle,
}

impl Render for Host {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let palette = ControlPalette::DARK;
        let metrics = ControlMetrics::DEFAULT;
        let dismissed = self.dismissed.clone();
        let popover = Popover::new(ElementId::Name("pop:root".into()))
            .title("弹出层")
            .on_dismiss(move |_, _| dismissed.set(true))
            .child(
                Button::new(ElementId::Name("pop:action".into()), "操作")
                    .focus(&self.focus)
                    .into_element(palette, metrics),
            )
            .into_element(palette, metrics);

        div()
            .size_full()
            .p(px(12.0))
            .bg(gpui::rgb(0x0b0d10))
            .child(popover)
    }
}

#[gpui::test]
fn escape_from_focused_content_dismisses_popover(cx: &mut TestAppContext) {
    let dismissed = Rc::new(Cell::new(false));
    let window = cx.open_window(size(px(420.0), px(320.0)), |_, cx| Host {
        dismissed: dismissed.clone(),
        focus: cx.focus_handle(),
    });
    cx.run_until_parked();

    window
        .update(cx, |host, window, cx| host.focus.focus(window, cx))
        .unwrap();
    cx.simulate_keystrokes(window.into(), "escape");
    assert!(dismissed.get());
}