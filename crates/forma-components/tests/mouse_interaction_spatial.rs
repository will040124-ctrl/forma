use forma_components::{ElasticBar, ElasticBarItem, SpatialItem, SpatialViewport};
use forma_layout::MorphRect;
use forma_spatial::SpatialCanvas;
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Context, ElementId, FocusHandle, Modifiers, Render, TestAppContext, VisualTestContext, Window,
    div, point, prelude::*, px, size,
};

struct Host {
    spatial_focus: FocusHandle,
    bar_focus: FocusHandle,
    spatial_selected: Option<u64>,
    spatial_canvas: SpatialCanvas,
    bar_focus_index: Option<usize>,
}

impl Host {
    fn new(cx: &mut Context<Self>) -> Self {
        Self {
            spatial_focus: cx.focus_handle(),
            bar_focus: cx.focus_handle(),
            spatial_selected: None,
            spatial_canvas: SpatialCanvas::new([300.0, 160.0], 1.0, [60.0, 40.0], 0.2, 4.0),
            bar_focus_index: None,
        }
    }
}

impl Render for Host {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = ControlPalette::DARK;
        let metrics = ControlMetrics::DEFAULT;
        let items = vec![SpatialItem::new(7, MorphRect::new(0.0, 0.0, 120.0, 80.0)).label("目标")];
        let spatial = SpatialViewport::<Self>::new(
            ElementId::Name("mouse:spatial".into()),
            self.spatial_canvas,
            items,
            &self.spatial_focus,
            |this, next, _, cx| {
                this.spatial_canvas = next;
                cx.notify();
            },
        )
        .size(300.0, 160.0)
        .follow_selection(2.0)
        .on_select(|this, id, _, cx| {
            this.spatial_selected = Some(id);
            cx.notify();
        })
        .into_element(palette, metrics, cx);
        let bar = ElasticBar::<Self>::new(
            ElementId::Name("mouse:bar".into()),
            vec![
                ElasticBarItem::new("一", 60.0, 200.0, 1.0),
                ElasticBarItem::new("二", 60.0, 200.0, 1.0),
                ElasticBarItem::new("三", 60.0, 200.0, 1.0),
            ],
            None,
            300.0,
            &self.bar_focus,
        )
        .on_focus(|this, focus, _, cx| {
            this.bar_focus_index = focus;
            cx.notify();
        })
        .into_element(palette, metrics, cx);

        div()
            .flex()
            .flex_col()
            .size_full()
            .child(spatial)
            .child(bar)
    }
}

#[gpui::test]
fn spatial_and_elastic_mouse_selection(cx: &mut TestAppContext) {
    let window = cx.open_window(size(px(320.0), px(320.0)), |_, cx| Host::new(cx));
    cx.run_until_parked();

    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_click(point(px(150.0), px(80.0)), Modifiers::default());
    let selected = window
        .update(cx, |host, _, _| host.spatial_selected)
        .unwrap();
    assert_eq!(selected, Some(7));

    let zoom = window
        .update(cx, |host, _, _| {
            let mut canvas = host.spatial_canvas;
            for _ in 0..12 {
                canvas.step(1.0 / 60.0);
            }
            canvas.camera().zoom
        })
        .unwrap();
    assert!(zoom > 1.1, "follow selection should zoom in, got {zoom}");

    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_click(point(px(20.0), px(190.0)), Modifiers::default());
    let focus = window
        .update(cx, |host, _, _| host.bar_focus_index)
        .unwrap();
    assert_eq!(focus, Some(0));
}
