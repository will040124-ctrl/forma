use forma_components::{
    Clip, ConstraintBox, Divider, Flow, Grid, Node, Shape, Stack, Text, TextKind, ViewportBox,
};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Context, ElementId, Render, TestAppContext, Window, div, prelude::*, px, size,
};

struct Host;

impl Render for Host {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let palette = ControlPalette::DARK;
        let metrics = ControlMetrics::DEFAULT;
        let stack = Stack::new(ElementId::Name("l1:stack".into()), 160.0, 80.0)
            .child(div().size(px(40.0)).bg(gpui::rgb(0x252a32)))
            .into_element();
        let flow = Flow::new(ElementId::Name("l1:flow".into()), 160.0, 4.0)
            .child(div().w(px(40.0)).h(px(20.0)).bg(gpui::rgb(0x252a32)))
            .child(div().w(px(40.0)).h(px(20.0)).bg(gpui::rgb(0x252a32)))
            .into_element();
        let grid = Grid::new(ElementId::Name("l1:grid".into()), 160.0, 48.0, 32.0, 4.0)
            .child(div().bg(gpui::rgb(0x252a32)))
            .into_element();
        let constrained = ConstraintBox::new(ElementId::Name("l1:constraint".into()))
            .min_width(80.0)
            .max_width(160.0)
            .child(div().child("约束"))
            .into_element();
        let viewport = ViewportBox::new(ElementId::Name("l1:viewport".into()), 160.0, 60.0)
            .offset(0.0, 20.0)
            .child(div().h(px(120.0)).child("视口"))
            .into_element();
        let node = Node::new(ElementId::Name("l1:node".into()), 160.0, 40.0)
            .padding(4.0)
            .child("节点")
            .into_element();
        let clip = Clip::new(ElementId::Name("l1:clip".into()), 160.0, 40.0)
            .child(div().h(px(80.0)).child("裁剪"))
            .into_element();
        let text = Text::new("标题", TextKind::Heading)
            .into_element(palette, metrics);
        let divider = Divider::horizontal().into_element(palette);
        let shape = Shape::new(80.0, 40.0, 8.0, 0x252a32).into_element();

        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .size_full()
            .p(px(4.0))
            .bg(gpui::rgb(0x0b0d10))
            .child(stack)
            .child(flow)
            .child(grid)
            .child(constrained)
            .child(viewport)
            .child(node)
            .child(clip)
            .child(text)
            .child(divider)
            .child(shape)
    }
}

#[gpui::test]
fn all_l1_and_l0_primitives_mount(cx: &mut TestAppContext) {
    let window = cx.open_window(size(px(400.0), px(700.0)), |_, _| Host);
    cx.run_until_parked();
    let bounds = window
        .update(cx, |_, window, _| window.bounds())
        .unwrap();
    assert!(f32::from(bounds.size.width) > 0.0);
}