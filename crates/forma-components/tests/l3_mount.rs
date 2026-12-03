use std::cell::Cell;
use std::rc::Rc;

use forma_components::{
    AdaptivePanel, CommandPalette, FloatingSurface, FocusScope, ListItem, SearchInput, Timeline,
};
use forma_gpui::MaterialSurface;
use forma_interaction::ScrollModel;
use forma_material::{AetherPreset, AetherQuality, InteractionSpecs, MaterialSpec, SurfaceRect};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Context, ElementId, Entity, FocusHandle, Render, TestAppContext, Window, div, prelude::*, px,
    size,
};

struct Host {
    focus: FocusHandle,
    focus_list: FocusHandle,
    search: Entity<SearchInput>,
    surface: Entity<MaterialSurface>,
}

impl Host {
    fn new(cx: &mut Context<Self>) -> Self {
        let palette = ControlPalette::DARK;
        let search = cx.new(|cx| {
            SearchInput::new(ElementId::Name("l3:search".into()), "搜索", palette, cx)
        });
        let scene = vec![80u8; 32 * 32 * 4];
        let surface = cx.new(|_| {
            MaterialSurface::new(
                scene,
                32,
                32,
                MaterialSpec::preset(AetherPreset::Clear, AetherQuality::Lite),
                4.0,
                SurfaceRect::new(0.0, 0.0, 32.0, 32.0),
            )
        });
        Self {
            focus: cx.focus_handle(),
            focus_list: cx.focus_handle(),
            search,
            surface,
        }
    }
}

impl Render for Host {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = ControlPalette::DARK;
        let metrics = ControlMetrics::DEFAULT;
        let drag = Rc::new(Cell::new(false));
        let timeline = Timeline::<Self>::new(
            ElementId::Name("l3:timeline".into()),
            100.0,
            20.0,
            &self.focus,
            drag,
            |_, _, _, _| {},
        )
        .width(320.0)
        .into_element(palette, metrics, cx);

        let focus_scope = FocusScope::new(
            ElementId::Name("l3:scope".into()),
            &self.focus,
            vec![self.focus.clone(), self.focus_list.clone()],
        )
        .child("作用域内容")
        .into_element();

        let palette_view = CommandPalette::<Self>::new(
            ElementId::Name("l3:palette".into()),
            self.search.clone(),
            vec![ListItem::new("命令一"), ListItem::new("命令二")],
            ScrollModel::new(180.0, 200.0),
            Some(0),
            &self.focus_list,
        )
        .on_scroll(|_, _, _, _| {})
        .on_seek(|_, _, _, _| {})
        .on_select(|_, _, _, _| {})
        .on_key(|_, _, _, _| {})
        .into_element(palette, metrics, cx);

        let adaptive = AdaptivePanel::new(ElementId::Name("l3:adaptive".into()), 640.0)
            .main(div().child("主区"))
            .side(div().child("侧区"))
            .into_element();

        let spec = MaterialSpec::preset(AetherPreset::Clear, AetherQuality::Lite);
        let specs = InteractionSpecs::from_base(spec);
        let floating = cx.new(|cx| {
            FloatingSurface::new(
                ElementId::Name("l3:floating".into()),
                240.0,
                120.0,
                self.surface.clone(),
                spec,
                specs.hover,
                specs.press,
                &self.focus,
                palette,
                cx,
            )
            .content(|| div().child("材质浮层").into_any_element())
        });

        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .size_full()
            .p(px(6.0))
            .bg(gpui::rgb(0x0b0d10))
            .child(timeline)
            .child(focus_scope)
            .child(palette_view)
            .child(adaptive)
            .child(floating)
    }
}

#[gpui::test]
fn all_l3_components_mount(cx: &mut TestAppContext) {
    let window = cx.open_window(size(px(700.0), px(900.0)), |_, cx| Host::new(cx));
    cx.run_until_parked();
    let bounds = window
        .update(cx, |_, window, _| window.bounds())
        .unwrap();
    assert!(f32::from(bounds.size.height) > 0.0);
}