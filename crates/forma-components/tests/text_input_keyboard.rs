use forma_components::TextInput;
use forma_theme::ControlPalette;
use gpui::{
    Context, ElementId, Entity, Render, TestAppContext, Window, div, prelude::*, px, size,
};

struct Host {
    input: Entity<TextInput>,
}

impl Render for Host {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p(px(12.0))
            .bg(gpui::rgb(0x0b0d10))
            .child(self.input.clone())
    }
}

#[gpui::test]
fn text_input_edits_with_keyboard(cx: &mut TestAppContext) {
    let window = cx.open_window(size(px(360.0), px(160.0)), |_, cx| {
        let input = cx.new(|cx| {
            TextInput::new(
                ElementId::Name("ti:input".into()),
                "输入",
                ControlPalette::DARK,
                cx,
            )
            .error_message("必须填写")
        });
        Host { input }
    });
    cx.run_until_parked();

    let input = window.update(cx, |host, _, _| host.input.clone()).unwrap();
    input.update(cx, |input, cx| input.set_value("abc", cx));
    let focus = input.update(cx, |input, _| input.focus_handle());
    window
        .update(cx, |_, window, cx| focus.focus(window, cx))
        .unwrap();

    cx.simulate_keystrokes(window.into(), "backspace");
    assert_eq!(input.update(cx, |input, _| input.value().to_string()), "ab");
}