use forma_components::{
    Shape, ShapeOutline, SpatialItem, SpatialViewport, TextAnchor, TextMorph,
};
use forma_components::{ElasticBar, ElasticBarItem, MorphStage, SemanticStage};
use forma_layout::{MorphLayout, MorphRect};
use forma_spatial::{SemanticZoom, SpatialCanvas};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Context, ElementId, FocusHandle, Render, TestAppContext, Window, div, prelude::*, px, size,
};

struct Host {
    focus_a: FocusHandle,
    focus_b: FocusHandle,
    focus_c: FocusHandle,
    semantic: gpui::Entity<SemanticStage>,
    elastic_focus: Option<usize>,
    morph_selected: Option<u64>,
    spatial_moves: u32,
}

impl Host {
    fn new(cx: &mut Context<Self>) -> Self {
        let semantic = cx.new(|_| {
            SemanticStage::new(
                SemanticZoom::new([1.2, 2.0, 3.0], 0.08),
                ControlPalette::DARK,
            )
            .size(320.0, 160.0)
            .content(|level| {
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(gpui::rgb(0xc9ced6))
                    .child(format!("{level:?}"))
                    .into_any_element()
            })
        });
        Self {
            focus_a: cx.focus_handle(),
            focus_b: cx.focus_handle(),
            focus_c: cx.focus_handle(),
            semantic,
            elastic_focus: Some(0),
            morph_selected: Some(1),
            spatial_moves: 0,
        }
    }
}

impl Render for Host {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = ControlPalette::DARK;
        let metrics = ControlMetrics::DEFAULT;
        let canvas = SpatialCanvas::new([320.0, 160.0], 0.8, [200.0, 120.0], 0.3, 4.0);
        let items = vec![
            SpatialItem::new(1, MorphRect::new(80.0, 40.0, 120.0, 80.0)).label("甲"),
            SpatialItem::new(2, MorphRect::new(240.0, 80.0, 120.0, 80.0)).label("乙"),
        ];
        let spatial = SpatialViewport::<Self>::new(
            ElementId::Name("mount:spatial".into()),
            canvas,
            items,
            &self.focus_a,
            |this, _, _, cx| {
                this.spatial_moves += 1;
                cx.notify();
            },
        )
        .size(320.0, 160.0)
        .into_element(palette, metrics, cx);

        let elastic = ElasticBar::<Self>::new(
            ElementId::Name("mount:elastic".into()),
            vec![
                ElasticBarItem::new("一", 60.0, 200.0, 1.0),
                ElasticBarItem::new("二", 60.0, 200.0, 1.0),
                ElasticBarItem::new("三", 60.0, 200.0, 0.6),
            ],
            Some(0),
            320.0,
            &self.focus_b,
        )
        .on_focus(|this, focus, _, cx| {
            this.elastic_focus = focus;
            cx.notify();
        })
        .into_element(palette, metrics, cx);

        let mut morph_layout = MorphLayout::new();
        morph_layout.add(1, MorphRect::new(20.0, 10.0, 100.0, 70.0), 5.0);
        morph_layout.add(2, MorphRect::new(150.0, 20.0, 100.0, 70.0), 5.0);
        let morph = MorphStage::<Self>::new(
            ElementId::Name("mount:morph".into()),
            morph_layout,
            Some(1),
            &self.focus_c,
        )
        .size(300.0, 110.0)
        .label(1, "一")
        .label(2, "二")
        .on_select(|this, id, _, cx| {
            this.morph_selected = Some(id);
            cx.notify();
        })
        .into_element(palette, metrics, cx);

        let text = TextMorph::new("甲", "乙", 0.5)
            .anchor(TextAnchor::Start)
            .size(160.0, 24.0)
            .into_element(palette, metrics);
        let shape = Shape::new(80.0, 40.0, 8.0, 0x252a32).into_element();
        let outline = ShapeOutline::new(80.0, 40.0, 8.0, 0xc9ced6, 1.5).into_element();

        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .size_full()
            .p(px(8.0))
            .bg(gpui::rgb(0x0b0d10))
            .child(spatial)
            .child(elastic)
            .child(morph)
            .child(self.semantic.clone())
            .child(text)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .child(shape)
                    .child(outline),
            )
    }
}

#[gpui::test]
fn spatial_components_mount_without_panic(cx: &mut TestAppContext) {
    let window = cx.open_window(size(px(380.0), px(760.0)), |_, cx| Host::new(cx));
    cx.run_until_parked();
    let bounds = window
        .update(cx, |_, window, _| window.bounds())
        .unwrap();
    assert!(f32::from(bounds.size.width) > 0.0);
    assert!(f32::from(bounds.size.height) > 0.0);

    window
        .update(cx, |host, window, cx| host.focus_b.focus(window, cx))
        .unwrap();
    cx.simulate_keystrokes(window.into(), "right");
    let focus = window
        .update(cx, |host, _, _| host.elastic_focus)
        .unwrap();
    assert_eq!(focus, Some(1));

    window
        .update(cx, |host, window, cx| host.focus_a.focus(window, cx))
        .unwrap();
    cx.simulate_keystrokes(window.into(), "right");
    let moves = window
        .update(cx, |host, _, _| host.spatial_moves)
        .unwrap();
    assert!(moves > 0);

    window
        .update(cx, |host, window, cx| host.focus_c.focus(window, cx))
        .unwrap();
    cx.simulate_keystrokes(window.into(), "right");
    let selected = window
        .update(cx, |host, _, _| host.morph_selected)
        .unwrap();
    assert_eq!(selected, Some(2));
}