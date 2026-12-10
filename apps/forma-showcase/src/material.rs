//! Dedicated Standalone Optical Material Lab:
//! Full-width 3x2 gallery of all 6 physical `SurfaceMaterial` families +
//! live `FloatingDock` preview + real-time optical tuning sliders.

use std::cell::Cell;
use std::rc::Rc;

use forma_ui::{
    Button, ButtonVariant, ControlMetrics, ControlPalette, FloatingDock, GlassSheet, GlassTier,
    Icon, IconKind, Slider, SurfaceMaterial, SurfaceMaterialConfig,
};
use gpui::{
    AnyElement, Context, ElementId, FontWeight, Window, div, linear_color_stop, linear_gradient,
    prelude::*, px, rgb, rgba,
};

use crate::{Showcase, ui};

pub struct MaterialPage {
    pub selected_family: SurfaceMaterial,
    pub opacity_scale: f32,
    pub optics_intensity: f32,
    pub flute_count: f32,
    pub opacity_drag: Rc<Cell<bool>>,
    pub optics_drag: Rc<Cell<bool>>,
    pub flute_drag: Rc<Cell<bool>>,
}

impl MaterialPage {
    pub fn new(_cx: &mut Context<Showcase>) -> Self {
        Self {
            selected_family: SurfaceMaterial::AtmosphericSmoke,
            opacity_scale: 1.0,
            optics_intensity: 1.0,
            flute_count: 22.0,
            opacity_drag: Rc::new(Cell::new(false)),
            optics_drag: Rc::new(Cell::new(false)),
            flute_drag: Rc::new(Cell::new(false)),
        }
    }

    pub fn set_palette(&mut self, _palette: ControlPalette, _cx: &mut Context<Showcase>) {}

    fn active_config(&self, family: SurfaceMaterial) -> SurfaceMaterialConfig {
        let mut cfg = SurfaceMaterialConfig::new(family)
            .with_opacity_scale(self.opacity_scale)
            .with_optics_intensity(self.optics_intensity);
        if family == SurfaceMaterial::FlutedRibbed {
            cfg = cfg.with_flute_count(self.flute_count.round() as u32);
        }
        cfg
    }
}

impl Showcase {
    pub fn render_material(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let metrics = ControlMetrics::DEFAULT;
        let selected_family = self.material.selected_family;
        let transparent = self.transparent_desktop;

        // Full-width live optical stage (transparent over live desktop when toggled,
        // or rich atmospheric art wallpaper with luminous orbs & geometry).
        let mut stage = div()
            .relative()
            .w_full()
            .p(px(24.0))
            .rounded(px(22.0))
            .overflow_hidden()
            .flex()
            .flex_col()
            .gap(px(22.0));

        if !transparent {
            stage = stage
                .bg(linear_gradient(
                    135.0,
                    linear_color_stop(rgb(0x0a1c2b), 0.0),
                    linear_color_stop(rgb(0x28173c), 1.0),
                ))
                .child(
                    div()
                        .absolute()
                        .top(px(-60.0))
                        .left(px(60.0))
                        .size(px(320.0))
                        .rounded_full()
                        .bg(linear_gradient(
                            140.0,
                            linear_color_stop(rgba(0x2cd8ebbb), 0.0),
                            linear_color_stop(rgba(0x2cd8eb00), 1.0),
                        )),
                )
                .child(
                    div()
                        .absolute()
                        .bottom(px(-70.0))
                        .right(px(90.0))
                        .size(px(360.0))
                        .rounded_full()
                        .bg(linear_gradient(
                            120.0,
                            linear_color_stop(rgba(0xf59d70bb), 0.0),
                            linear_color_stop(rgba(0xf59d7000), 1.0),
                        )),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(110.0))
                        .left(px(460.0))
                        .size(px(280.0))
                        .rounded_full()
                        .bg(linear_gradient(
                            200.0,
                            linear_color_stop(rgba(0xb77dff99), 0.0),
                            linear_color_stop(rgba(0xb77dff00), 1.0),
                        )),
                );
        }

        // 3x2 responsive grid of large specimen cards for all 6 materials
        let mut row1 = div().relative().w_full().flex().gap(px(18.0));
        let mut row2 = div().relative().w_full().flex().gap(px(18.0));

        for (idx, family) in SurfaceMaterial::ALL.into_iter().enumerate() {
            let active = family == selected_family;
            let cfg = self.material.active_config(family);
            let dark_text =
                (family == SurfaceMaterial::CeramicMatte && self.light) || (self.light && family != SurfaceMaterial::AtmosphericSmoke);
            let title_col = if dark_text { 0x161b22 } else { 0xf5f8fb };
            let sub_col = if dark_text { 0x4b5563 } else { 0xc0d0e0 };

            let body = div()
                .w_full()
                .min_h(px(168.0))
                .flex()
                .flex_col()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(17.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(title_col))
                                .child(family.name_zh()),
                        )
                        .when(active, |r| {
                            r.child(
                                div()
                                    .px(px(8.0))
                                    .py(px(2.0))
                                    .rounded(px(999.0))
                                    .bg(if dark_text {
                                        rgba(0x00000018)
                                    } else {
                                        rgba(0xffffff2c)
                                    })
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(title_col))
                                    .child("已选 · 同步至下方控制岛"),
                            )
                        }),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(rgb(sub_col))
                        .child(family.tagline_zh()),
                )
                .child(
                    div()
                        .pt(px(10.0))
                        .border_t_1()
                        .border_color(if dark_text {
                            rgba(0x00000014)
                        } else {
                            rgba(0xffffff1e)
                        })
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .font_family("Consolas")
                                .text_size(px(10.5))
                                .text_color(rgb(sub_col).opacity(0.85))
                                .child(format!("SurfaceMaterial::{}", family.id())),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(rgb(title_col).opacity(0.8))
                                .child("点击预览 Dock →"),
                        ),
                );

            let sheet = GlassSheet::new(
                ElementId::Name(format!("lab:mat:{}", family.id()).into()),
                GlassTier::Card,
            )
            .material_config(cfg)
            .radius(20.0)
            .padding(18.0)
            .animate(false)
            .into_element(body, palette);

            let slot = div()
                .id(ElementId::Name(format!("lab:pick:{}", family.id()).into()))
                .flex_1()
                .min_w_0()
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.material.selected_family = family;
                    cx.notify();
                }))
                .child(sheet);

            if idx < 3 {
                row1 = row1.child(slot);
            } else {
                row2 = row2.child(slot);
            }
        }

        // Live FloatingDock preview dressed in the selected SurfaceMaterial!
        let dock_cfg = self.material.active_config(selected_family);
        let dock_text_dark =
            (selected_family == SurfaceMaterial::CeramicMatte && self.light)
                || (self.light && selected_family != SurfaceMaterial::AtmosphericSmoke);
        let dock_ink = if dock_text_dark { 0x161b22 } else { 0xf5f8fb };
        let dock_muted = if dock_text_dark { 0x525c68 } else { 0xc0d0e0 };

        let dock_identity = div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(
                div()
                    .size(px(38.0))
                    .rounded(px(9.0))
                    .bg(linear_gradient(
                        135.0,
                        linear_color_stop(rgb(0x38bdf8), 0.0),
                        linear_color_stop(rgb(0x818cf8), 1.0),
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(dock_ink))
                            .child(format!("FloatingDock · {}", selected_family.name_zh())),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgb(dock_muted))
                            .child("RADWIMPS · 天気の子"),
                    ),
            );

        let dock_transport = div()
            .flex()
            .items_center()
            .gap(px(14.0))
            .child(Icon::builtin(IconKind::Prev, 15.0, dock_ink).into_element())
            .child(
                div()
                    .size(px(34.0))
                    .rounded_full()
                    .bg(rgb(palette.accent))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Icon::builtin(IconKind::Play, 15.0, 0xffffff).into_element()),
            )
            .child(Icon::builtin(IconKind::Next, 15.0, dock_ink).into_element());

        let dock_tools = div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(Icon::builtin(IconKind::Sparkles, 14.0, dock_muted).into_element())
            .child(
                div()
                    .w(px(72.0))
                    .h(px(4.0))
                    .rounded_full()
                    .bg(if dock_text_dark { rgba(0x0000001e) } else { rgba(0xffffff2c) })
                    .child(div().w(px(48.0)).h_full().rounded_full().bg(rgb(dock_ink))),
            )
            .child(Icon::builtin(IconKind::Sliders, 14.0, dock_muted).into_element());

        let live_dock = FloatingDock::new("lab:dock".into(), dock_identity, dock_transport, dock_tools)
            .material_config(dock_cfg)
            .reduced_motion(true)
            .into_element(palette);

        stage = stage
            .child(row1)
            .child(row2)
            .child(div().pt(px(6.0)).child(live_dock));

        // Real-time optical parameter console below the stage
        let opacity_slider = Slider::<Self>::new(
            ElementId::Name("lab:opacity".into()),
            0.40,
            1.60,
            self.material.opacity_scale,
            &self.bank.get("mat.opacity", cx),
            self.material.opacity_drag.clone(),
            |this, v, _, cx| {
                this.material.opacity_scale = v;
                cx.notify();
            },
        )
        .width(200.0)
        .into_element(palette, metrics, cx);

        let optics_slider = Slider::<Self>::new(
            ElementId::Name("lab:optics".into()),
            0.0,
            2.0,
            self.material.optics_intensity,
            &self.bank.get("mat.optics", cx),
            self.material.optics_drag.clone(),
            |this, v, _, cx| {
                this.material.optics_intensity = v;
                cx.notify();
            },
        )
        .width(200.0)
        .into_element(palette, metrics, cx);

        let flute_slider = Slider::<Self>::new(
            ElementId::Name("lab:flutes".into()),
            8.0,
            40.0,
            self.material.flute_count,
            &self.bank.get("mat.flutes", cx),
            self.material.flute_drag.clone(),
            |this, v, _, cx| {
                this.material.flute_count = v;
                cx.notify();
            },
        )
        .width(200.0)
        .into_element(palette, metrics, cx);

        let reset_btn = Button::new(ElementId::Name("lab:reset".into()), "重置参数")
            .variant(ButtonVariant::Ghost)
            .focus(&self.bank.get("mat.reset", cx))
            .on_click(cx.listener(|this, _, _, cx| {
                this.material.opacity_scale = 1.0;
                this.material.optics_intensity = 1.0;
                this.material.flute_count = 22.0;
                cx.notify();
            }))
            .into_element(palette, metrics);

        let tuner_bar = GlassSheet::new("lab:tuner".into(), GlassTier::Sheet)
            .material(SurfaceMaterial::AtmosphericSmoke)
            .radius(16.0)
            .padding(14.0)
            .animate(false)
            .into_element(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(20.0))
                    .child(ui::field(
                        palette,
                        metrics,
                        format!("通透缩放 · {:.2}×", self.material.opacity_scale),
                        opacity_slider,
                    ))
                    .child(ui::field(
                        palette,
                        metrics,
                        format!("光学强度（光晕/色散/虹彩）· {:.2}×", self.material.optics_intensity),
                        optics_slider,
                    ))
                    .child(ui::field(
                        palette,
                        metrics,
                        format!("长虹棱纹 · {:.0} 条", self.material.flute_count),
                        flute_slider,
                    ))
                    .child(reset_btn),
                palette,
            );

        div()
            .w_full()
            .p(px(20.0))
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(stage)
            .child(tuner_bar)
            .into_any_element()
    }
}
