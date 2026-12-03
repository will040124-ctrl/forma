use forma_components::{ElasticBar, ElasticBarItem};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{Context, ElementId, FocusHandle, Render, TestAppContext, Window, div, prelude::*, px, size};

struct Host {
    focus: FocusHandle,
    active: Option<usize>,
    activated: Option<usize>,
}

impl Render for Host {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bar = ElasticBar::<Self>::new(
            ElementId::Name("elastic:activate".into()),
            vec![
                ElasticBarItem::new("一", 80.0, 200.0, 1.0),
                ElasticBarItem::new("二", 80.0, 200.0, 1.0),
                ElasticBarItem::new("三", 80.0, 200.0, 0.7),
            ],
            self.active,
            320.0,
            &self.focus,
        )
        .on_focus(|this, focus, _, cx| {
            this.active = focus;
            cx.notify();
        })
        .on_activate(|this, index, _, cx| {
            this.activated = Some(index);
            cx.notify();
        })
        .into_element(ControlPalette::DARK, ControlMetrics::DEFAULT, cx);

        div()
            .size_full()
            .p(px(8.0))
            .bg(gpui::rgb(0x0b0d10))
            .child(bar)
    }
}

#[gpui::test]
fn elastic_bar_activates_focused_segment(cx: &mut TestAppContext) {
    let window = cx.open_window(size(px(400.0), px(180.0)), |_, cx| Host {
        focus: cx.focus_handle(),
        active: Some(0),
        activated: None,
    });
    cx.run_until_parked();

    window
        .update(cx, |host, window, cx| host.focus.focus(window, cx))
        .unwrap();
    cx.simulate_keystrokes(window.into(), "right");
    assert_eq!(window.update(cx, |host, _, _| host.active).unwrap(), Some(1));

    cx.simulate_keystrokes(window.into(), "enter");
    assert_eq!(
        window.update(cx, |host, _, _| host.activated).unwrap(),
        Some(1)
    );
}