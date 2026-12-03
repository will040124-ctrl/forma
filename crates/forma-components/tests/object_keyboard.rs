use forma_components::{SpatialItem, SpatialViewport};
use forma_layout::MorphRect;
use forma_spatial::SpatialCanvas;
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{Context, ElementId, FocusHandle, Render, TestAppContext, Window, div, prelude::*, px, size};

struct Host {
    focus: FocusHandle,
    selected: Option<u64>,
}

impl Render for Host {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let items = vec![
            SpatialItem::new(1, MorphRect::new(20.0, 40.0, 80.0, 60.0)).label("一"),
            SpatialItem::new(2, MorphRect::new(140.0, 40.0, 80.0, 60.0)).label("二"),
            SpatialItem::new(3, MorphRect::new(260.0, 40.0, 80.0, 60.0)).label("三"),
        ];
        let viewport = SpatialViewport::<Self>::new(
            ElementId::Name("keys:spatial".into()),
            SpatialCanvas::new([360.0, 160.0], 1.0, [180.0, 80.0], 0.3, 3.0),
            items,
            &self.focus,
            |_, _, _, _| {},
        )
        .size(360.0, 160.0)
        .selected(self.selected)
        .on_select(|this, id, _, cx| {
            this.selected = Some(id);
            cx.notify();
        })
        .into_element(ControlPalette::DARK, ControlMetrics::DEFAULT, cx);
        div().size_full().p(px(8.0)).child(viewport)
    }
}

#[gpui::test]
fn arrow_keys_walk_selected_objects(cx: &mut TestAppContext) {
    let window = cx.open_window(size(px(400.0), px(220.0)), |_, cx| Host {
        focus: cx.focus_handle(),
        selected: Some(1),
    });
    cx.run_until_parked();
    window
        .update(cx, |host, window, cx| host.focus.focus(window, cx))
        .unwrap();

    cx.simulate_keystrokes(window.into(), "right");
    assert_eq!(window.update(cx, |host, _, _| host.selected).unwrap(), Some(2));
    cx.simulate_keystrokes(window.into(), "right");
    assert_eq!(window.update(cx, |host, _, _| host.selected).unwrap(), Some(3));
    cx.simulate_keystrokes(window.into(), "home");
    assert_eq!(window.update(cx, |host, _, _| host.selected).unwrap(), Some(1));
}
