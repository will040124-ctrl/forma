//! Icon buttons must keep the button's hit area, focus and click path while the
//! visible content is vector geometry instead of text.

use std::{cell::Cell, rc::Rc};

use forma_components::{IconButton, IconKind, IconSource};
use forma_theme::{ControlMetrics, ControlPalette, tokens};
use gpui::{
    Context, ElementId, FocusHandle, Modifiers, Render, TestAppContext, VisualTestContext, Window,
    div, point, prelude::*, px, size,
};

struct Host {
    focus: FocusHandle,
    fired: Rc<Cell<u32>>,
}

impl Host {
    fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            fired: Rc::new(Cell::new(0)),
        }
    }
}

impl Render for Host {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let palette = ControlPalette::DARK;
        let metrics = ControlMetrics::DEFAULT;
        let mut row = div().flex().flex_row().gap(px(8.0));

        for (index, kind) in [IconKind::Prev, IconKind::Play, IconKind::Pause, IconKind::Next]
            .into_iter()
            .enumerate()
        {
            let fired = self.fired.clone();
            row = row.child(
                IconButton::transport(ElementId::Name(format!("icon:{index}").into()), kind)
                    .focus(&self.focus)
                    .on_click(move |_, _, _| fired.set(fired.get() + 1))
                    .into_element(palette, metrics),
            );
        }

        // Custom geometry and raw SVG must mount alongside the presets.
        row = row.child(
            IconButton::with_icon(
                ElementId::Name("icon:custom".into()),
                "自定义",
                IconSource::polygons(vec![vec![[0.2, 0.2], [0.8, 0.2], [0.5, 0.8]]]),
            )
            .icon_size(tokens::icon_size::LARGE)
            .into_element(palette, metrics),
        );
        row = row.child(
            IconButton::with_icon(
                ElementId::Name("icon:svg".into()),
                "矢量",
                IconSource::svg(
                    &b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 16\"><rect width=\"16\" height=\"16\"/></svg>"[..],
                ),
            )
            .into_element(palette, metrics),
        );

        div().size_full().p(px(8.0)).child(row)
    }
}

#[gpui::test]
fn icon_buttons_mount_fire_clicks_and_take_focus(cx: &mut TestAppContext) {
    let window = cx.open_window(size(px(400.0), px(80.0)), |_, cx| Host::new(cx));
    cx.run_until_parked();

    let mut visual = VisualTestContext::from_window(window.into(), cx);
    // First transport button: 8 px padding + half of the 36 px square.
    visual.simulate_click(point(px(26.0), px(26.0)), Modifiers::default());

    let fired = window.update(cx, |host, _, _| host.fired.get()).unwrap();
    assert_eq!(fired, 1, "the icon button's click path must still fire");

    let focused = window
        .update(cx, |host, window, cx| host.focus.contains_focused(window, cx))
        .unwrap();
    assert!(focused, "clicking an icon button must move focus to it");
}