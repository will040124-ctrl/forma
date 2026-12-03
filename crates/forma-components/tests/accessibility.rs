use forma_components::{Button, ButtonVariant};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Context, ElementId, FocusHandle, Render, TestAppContext, Window, div, prelude::*, px, size,
};

struct Host {
    focus: FocusHandle,
}

impl Host {
    fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
        }
    }
}

impl Render for Host {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            Button::new(ElementId::Name("a11y:save".into()), "保存")
                .variant(ButtonVariant::Primary)
                .focus(&self.focus)
                .into_element(ControlPalette::DARK, ControlMetrics::DEFAULT),
        )
    }
}

#[gpui::test]
#[ignore = "TestPlatform does not activate the platform accessibility adapter"]
fn button_role_and_label_reach_accessibility_tree(cx: &mut TestAppContext) {
    let window = cx.open_window(size(px(240.0), px(120.0)), |_, cx| Host::new(cx));
    cx.run_until_parked();
    let tree = window
        .update(cx, |_, window, _| window.debug_a11y_tree_json())
        .unwrap()
        .expect("a11y tree");
    println!("{tree}");
    let lower = tree.to_lowercase();
    assert!(lower.contains("button"), "missing button role: {tree}");
    assert!(tree.contains("保存"), "missing accessible label: {tree}");
}