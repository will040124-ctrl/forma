use forma_components::{SearchInput, TextInput};
use forma_theme::ControlPalette;
use gpui::{Context, ElementId, Entity, Render, TestAppContext, Window, div, prelude::*, px, size};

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
    window
        .update(cx, |_, window, cx| {
            input.update(cx, |input, cx| input.clear(window, cx));
        })
        .unwrap();
    assert!(input.update(cx, |input, _| input.value().is_empty()));
}

#[gpui::test]
fn search_clear_notifies_once_and_preserves_an_empty_editor(cx: &mut TestAppContext) {
    use std::{cell::RefCell, rc::Rc};
    let changes = Rc::new(RefCell::new(Vec::new()));
    let log = changes.clone();
    let window = cx.open_window(size(px(360.), px(160.)), |_, cx| {
        let mut input = SearchInput::new("test:search".into(), "搜索", ControlPalette::DARK, cx);
        input.set_on_change(move |text, _, _| log.borrow_mut().push(text.to_owned()));
        input
    });
    window
        .update(cx, |input, window, cx| {
            input.focus_handle(cx).focus(window, cx)
        })
        .unwrap();
    cx.run_until_parked();
    cx.simulate_keystrokes(window.into(), "a b");
    window
        .update(cx, |input, window, cx| {
            assert_eq!(input.value(), "ab");
            input.clear(window, cx);
            assert!(input.value().is_empty());
        })
        .unwrap();
    cx.simulate_keystrokes(window.into(), "c");
    assert_eq!(changes.borrow().as_slice(), ["a", "ab", "", "c"]);
}

#[gpui::test]
fn a_dismissed_search_is_released_with_its_editor(cx: &mut TestAppContext) {
    let field =
        cx.new(|cx| SearchInput::new("test:temporary".into(), "搜索", ControlPalette::DARK, cx));
    let weak = field.downgrade();
    drop(field);
    cx.run_until_parked();
    assert!(weak.upgrade().is_none());
}

#[gpui::test]
fn replacing_a_search_query_updates_the_editor_without_appending(cx: &mut TestAppContext) {
    use std::{cell::RefCell, rc::Rc};
    let changes = Rc::new(RefCell::new(Vec::new()));
    let log = changes.clone();
    let window = cx.open_window(size(px(360.), px(160.)), |_, cx| {
        let mut input = SearchInput::new("test:replace".into(), "搜索", ControlPalette::DARK, cx);
        input.set_on_change(move |text, _, _| log.borrow_mut().push(text.to_owned()));
        input
    });
    window
        .update(cx, |input, w, cx| {
            input.focus_handle(cx).focus(w, cx);
            input.set_query("海岸公路", cx);
            input.set_query("海风电车", cx);
            assert_eq!(input.value(), "海风电车");
        })
        .unwrap();
    cx.run_until_parked();
    assert!(changes.borrow().is_empty());
    cx.simulate_keystrokes(window.into(), "backspace");
    assert_eq!(changes.borrow().as_slice(), ["海风电"]);
    window
        .update(cx, |input, _, cx| input.set_query("", cx))
        .unwrap();
    cx.simulate_keystrokes(window.into(), "a");
    assert_eq!(changes.borrow().as_slice(), ["海风电", "a"]);
}
