use std::{cell::Cell, rc::Rc};

use forma_components::{
    BackdropPipeline, Button, ButtonVariant, FloatingWindow, MaterialState, Menu, MenuEntry,
};
use forma_geometry::exponent_for_corner_radius;
use forma_material::{AetherQuality, InteractionSpecs, MaterialSpec, SurfaceRect};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    App, Bounds, Context, ElementId, Entity, FocusHandle, Render, TitlebarOptions, Window,
    WindowBounds, WindowOptions, div, prelude::*, px, rgb, size,
};
use gpui_platform::application;

struct Demo {
    pipeline: Entity<BackdropPipeline>,
    started: bool,
    focus_window: FocusHandle,
    focus_menu: FocusHandle,
    drag: Rc<Cell<Option<(f32, f32)>>>,
    menu_active: Option<usize>,
    saved_backdrop: bool,
    _pipeline_sub: gpui::Subscription,
}

impl Demo {
    fn new(cx: &mut Context<Self>) -> Self {
        let pipeline = cx.new(|_| BackdropPipeline::new());
        let pipeline_sub = cx.observe(&pipeline, |_this, _entity, cx| cx.notify());
        Self {
            pipeline,
            started: false,
            focus_window: cx.focus_handle(),
            focus_menu: cx.focus_handle(),
            drag: Rc::new(Cell::new(None)),
            menu_active: Some(0),
            saved_backdrop: false,
            _pipeline_sub: pipeline_sub,
        }
    }

    fn base_content() -> impl IntoElement {
        div()
            .size_full()
            .relative()
            .bg(rgb(0x0e1218))
            .child(
                div()
                    .absolute()
                    .left(px(40.0))
                    .top(px(60.0))
                    .w(px(760.0))
                    .h(px(120.0))
                    .rounded(px(18.0))
                    .bg(rgb(0x2b6f8f)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(80.0))
                    .top(px(230.0))
                    .w(px(220.0))
                    .h(px(260.0))
                    .rounded(px(24.0))
                    .bg(rgb(0x8f5a2b)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(330.0))
                    .top(px(190.0))
                    .w(px(360.0))
                    .h(px(80.0))
                    .bg(rgb(0x3c8f6a)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(480.0))
                    .top(px(320.0))
                    .w(px(320.0))
                    .h(px(200.0))
                    .rounded_full()
                    .bg(rgb(0x6a4b9f)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(60.0))
                    .top(px(520.0))
                    .text_size(px(15.0))
                    .text_color(rgb(0xc9ced6))
                    .child("背板捕获示例：浮层材质采样隐藏浮层后的真实窗口帧"),
            )
    }
}

impl Render for Demo {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.started {
            self.started = true;
            self.pipeline
                .update(cx, |pipeline, cx| pipeline.request_capture(window, cx));
        }

        let palette = ControlPalette::DARK;
        let metrics = ControlMetrics::DEFAULT;
        let glass_visible = self.pipeline.read(cx).glass_visible();
        let backdrop_ready = self.pipeline.read(cx).backdrop().is_some();
        if !self.saved_backdrop {
            if let Some(backdrop) = self.pipeline.read(cx).backdrop() {
                self.saved_backdrop = true;
                let mut ppm = format!("P6
{} {}
255
", backdrop.width(), backdrop.height()).into_bytes();
                for pixel in backdrop.rgba().chunks_exact(4) {
                    ppm.extend_from_slice(&pixel[..3]);
                }
                let _ = std::fs::write("docs/phase0/backdrop-debug.ppm", ppm);
            }
        }
        let spec = MaterialSpec::backdrop(AetherQuality::Standard);
        let specs = InteractionSpecs::from_base(spec);

        let mut window_material: Option<MaterialState> = None;
        let mut menu_material: Option<MaterialState> = None;
        if glass_visible && backdrop_ready {
            self.pipeline.update(cx, |pipeline, cx| {
                window_material = pipeline.material_state(
                    1,
                    SurfaceRect::new(90.0, 90.0, 360.0, 240.0),
                    spec,
                    exponent_for_corner_radius(360.0, 240.0, 12.0),
                    specs,
                    cx,
                );
                menu_material = pipeline.material_state(
                    2,
                    SurfaceRect::new(520.0, 90.0, 240.0, 210.0),
                    spec,
                    exponent_for_corner_radius(360.0, 240.0, 12.0),
                    specs,
                    cx,
                );
            });
        }

        let mut root = div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(Self::base_content());

        if glass_visible && backdrop_ready {
            root = root.child(
                div()
                    .absolute()
                    .left(px(620.0))
                    .top(px(540.0))
                    .child(
                        Button::new(ElementId::Name("bd:recapture".into()), "重新捕获")
                            .variant(ButtonVariant::Secondary)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.pipeline.update(cx, |pipeline, cx| {
                                    pipeline.request_capture(window, cx);
                                });
                            }))
                            .into_element(palette, metrics),
                    ),
            );
            if let Some(material) = window_material {
                let panel = FloatingWindow::<Self>::new(
                    ElementId::Name("bd:window".into()),
                    "背板玻璃",
                    90.0,
                    90.0,
                    360.0,
                    240.0,
                    &self.focus_window,
                    self.drag.clone(),
                )
                .material_state(material)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .text_size(px(15.0))
                        .text_color(rgb(0xe7eaef))
                        .child("这个面板采样的是隐藏它之后捕获的窗口帧。")
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(rgb(0xb8bec8))
                                .child("拖动标题栏，背景色块会真实折射。"),
                        ),
                )
                .into_element(palette, metrics, cx);
                root = root.child(panel);
            }
            if let Some(material) = menu_material {
                root = root.child(
                    div()
                        .absolute()
                        .left(px(520.0))
                        .top(px(90.0))
                        .child(
                            Menu::<Self>::new(
                                ElementId::Name("bd:menu".into()),
                                vec![
                                    MenuEntry::item("新建窗口").shortcut("Ctrl+N"),
                                    MenuEntry::item("捕获背板"),
                                    MenuEntry::separator(),
                                    MenuEntry::item("重置"),
                                ],
                                self.menu_active,
                                &self.focus_menu,
                            )
                            .min_width(240.0)
                            .material_state(material)
                            .on_active(|this, index, _, cx| {
                                this.menu_active = Some(index);
                                cx.notify();
                            })
                            .into_element(palette, metrics, cx),
                        ),
                );
            }
        }

        root
    }
}

fn main() {
    application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(900.0), px(620.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(700.0), px(500.0))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Forma Backdrop Layers".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |_, cx| cx.new(Demo::new),
        )
        .expect("open backdrop layers window");
    });
}