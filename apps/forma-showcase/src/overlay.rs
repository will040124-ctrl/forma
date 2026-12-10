//! Overlay page: Dialog / Popover / Menu driven by `OverlayState`, so the exit
//! animation finishes before focus is handed back to the trigger.

use forma_ui::{
    AetherPreset, AetherQuality, Button, ButtonVariant, ControlMetrics, Dialog,
    InteractionSpecs, MaterialSpec, MaterialState, MaterialSurface, Menu, MenuEntry, OverlayState,
    Popover, SurfaceRect,
};
use gpui::{
    AnyElement, Context, ElementId, Entity, KeyDownEvent, Window, div, prelude::*, px,
};

use crate::{Showcase, ui};

const SCENE_W: usize = 640;
const SCENE_H: usize = 400;

pub const OVERLAYS: [&str; 3] = ["Dialog", "Popover", "Menu"];

pub struct OverlayPage {
    pub states: [Entity<OverlayState>; 3],
    pub surface: Entity<MaterialSurface>,
    pub menu_active: Option<usize>,
    pub last: String,
}

impl OverlayPage {
    pub fn new(cx: &mut Context<Showcase>) -> Self {
        let surface = cx.new(|_| {
            MaterialSurface::new(
                ui::scene(SCENE_W, SCENE_H),
                SCENE_W,
                SCENE_H,
                MaterialSpec::preset(AetherPreset::Clear, AetherQuality::Standard),
                9.0,
                SurfaceRect::new(0.0, 0.0, SCENE_W as f32, SCENE_H as f32),
            )
        });
        Self {
            states: [
                cx.new(|_| OverlayState::new()),
                cx.new(|_| OverlayState::new()),
                cx.new(|_| OverlayState::new()),
            ],
            surface,
            menu_active: Some(0),
            last: "尚未打开浮层".to_string(),
        }
    }

    pub fn set_reduced(&mut self, reduced: bool, cx: &mut Context<Showcase>) {
        for state in &self.states {
            state.update(cx, |overlay, cx| {
                overlay.set_reduced_motion(reduced);
                cx.notify();
            });
        }
    }
}

impl Showcase {
    fn overlay_trigger(&self, index: usize, cx: &mut Context<Self>) -> gpui::FocusHandle {
        self.bank.get(format!("overlay.trigger.{index}"), cx)
    }

    pub fn open_overlay(&mut self, index: usize, cx: &mut Context<Self>) {
        for (other, state) in self.overlay.states.iter().enumerate() {
            if other != index {
                state.update(cx, |overlay, cx| overlay.close(cx));
            }
        }
        let trigger = self.overlay_trigger(index, cx);
        self.overlay.states[index].update(cx, |overlay, cx| overlay.open(&trigger, cx));
        self.overlay.last = format!("{} 打开 · 焦点已移入浮层", OVERLAYS[index]);
        self.say(format!("OverlayState::open · {}", OVERLAYS[index]));
        cx.notify();
    }

    pub fn close_overlay(&mut self, index: usize, cx: &mut Context<Self>) {
        self.overlay.states[index].update(cx, |overlay, cx| overlay.close(cx));
        self.overlay.last = format!("{} 退场中 · 进度归零后焦点归还触发者", OVERLAYS[index]);
        self.say(format!("OverlayState::close · {}", OVERLAYS[index]));
        cx.notify();
    }

    fn overlay_material(&self) -> MaterialState {
        MaterialState::new(
            self.overlay.surface.clone(),
            InteractionSpecs::from_base(MaterialSpec::preset(
                AetherPreset::Clear,
                AetherQuality::Standard,
            )),
        )
        .opacity(0.62)
    }

    pub fn render_overlay(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let metrics = ControlMetrics::DEFAULT;
        let progress: Vec<f32> = self
            .overlay
            .states
            .iter()
            .map(|state| state.read(cx).progress())
            .collect();
        let last = self.overlay.last.clone();

        let triggers = ui::section(
            palette,
            metrics,
            "打开浮层",
            "同一时刻只有一层材质；Escape 关闭，退场结束后焦点回到触发按钮",
        )
        .child(
            ui::row(8.0)
                .child(
                    Button::new(ElementId::Name("showcase:ov:dialog".into()), "Dialog")
                        .variant(ButtonVariant::Primary)
                        .focus(&self.overlay_trigger(0, cx))
                        .on_click(cx.listener(|this, _, _, cx| this.open_overlay(0, cx)))
                        .into_element(palette, metrics),
                )
                .child(
                    Button::new(ElementId::Name("showcase:ov:popover".into()), "Popover")
                        .variant(ButtonVariant::Secondary)
                        .focus(&self.overlay_trigger(1, cx))
                        .on_click(cx.listener(|this, _, _, cx| this.open_overlay(1, cx)))
                        .into_element(palette, metrics),
                )
                .child(
                    Button::new(ElementId::Name("showcase:ov:menu".into()), "Menu")
                        .variant(ButtonVariant::Secondary)
                        .focus(&self.overlay_trigger(2, cx))
                        .on_click(cx.listener(|this, _, _, cx| this.open_overlay(2, cx)))
                        .into_element(palette, metrics),
                ),
        )
        .child(ui::readout(palette, metrics, last));

        let springs = ui::section(
            palette,
            metrics,
            "OverlayState 进度",
            "close() 之后组件继续渲染，直到弹簧进度归零；减少动效时直接落到目标",
        )
        .child(ui::readout(
            palette,
            metrics,
            format!(
                "Dialog {:.3} · Popover {:.3} · Menu {:.3}",
                progress[0], progress[1], progress[2]
            ),
        ));

        let sampling = ui::section(
            palette,
            metrics,
            "采样来源说明",
            "这里的浮层材质采样的是应用自绘的合成场景，不是任意窗口背板",
        )
        .child(ui::body(
            palette,
            metrics,
            "真实背板链路（隐藏玻璃 → 捕获干净窗口 → 恢复玻璃 → 生成材质）在材质页演示。",
        ));

        ui::column(16.0)
            .w(px(720.0))
            .child(triggers)
            .child(springs)
            .child(sampling)
            .into_any_element()
    }

    /// Full-window overlay layer. Rendered above the shell so the scrim covers
    /// the whole application, and skipped while the backdrop pipeline hides glass.
    pub fn overlay_layer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let mut active = None;
        for (index, state) in self.overlay.states.iter().enumerate() {
            if state.read(cx).is_visible() {
                state.update(cx, |overlay, cx| {
                    if overlay.tick(window, cx) {
                        window.request_animation_frame();
                    }
                });
                active = Some(index);
            }
        }
        let index = active?;
        let progress = self.overlay.states[index].read(cx).progress();
        let palette = self.palette();
        let metrics = ControlMetrics::DEFAULT;
        let material = self.overlay_material();

        let element = match index {
            0 => {
                let panel_focus = self.bank.get("overlay.dialog.panel", cx);
                let close_focus = self.bank.get("overlay.dialog.close", cx);
                Dialog::<Self>::new(
                    ElementId::Name("showcase:ov:dialog:panel".into()),
                    "确认采样来源",
                    &panel_focus,
                )
                .body("浮层底材来自应用自绘场景。Escape 或下方按钮关闭，焦点会回到 Dialog 触发按钮。")
                .width(460.0)
                .material(material.layer(metrics.card_radius))
                .material_state(material)
                .action(
                    Button::new(ElementId::Name("showcase:ov:dialog:ok".into()), "知道了")
                        .variant(ButtonVariant::Primary)
                        .focus(&close_focus)
                        .on_click(cx.listener(|this, _, _, cx| this.close_overlay(0, cx)))
                        .into_element(palette, metrics),
                )
                .on_close(|this, _, cx| this.close_overlay(0, cx))
                .transition(progress)
                .into_element(palette, metrics, cx)
                .into_any_element()
            }
            1 => {
                let weak = cx.weak_entity();
                Popover::new(ElementId::Name("showcase:ov:popover:panel".into()))
                    .title("光学状态")
                    .body("悬停 / 按下 / 聚焦切换的是折射、扩散、吸光与光学深度，不是透明度开关。")
                    .width(360.0)
                    .material(material.layer(metrics.card_radius))
                    .material_state(material)
                    .transition(progress)
                    .on_dismiss(move |_, cx| {
                        let _ = weak.update(cx, |this: &mut Showcase, cx| this.close_overlay(1, cx));
                    })
                    .into_element(palette, metrics)
                    .into_any_element()
            }
            _ => {
                let entries = vec![
                    MenuEntry::item("重新捕获背板").shortcut("Ctrl R"),
                    MenuEntry::item("切换材质预设").shortcut("Ctrl M"),
                    MenuEntry::separator(),
                    MenuEntry::item("导出材质缓存").disabled(true),
                ];
                let active = self.overlay.menu_active;
                let menu = Menu::<Self>::new(
                    ElementId::Name("showcase:ov:menu:panel".into()),
                    entries,
                    active,
                    &self.bank.get("overlay.menu.body", cx),
                )
                .min_width(260.0)
                .material(material.layer(metrics.card_radius))
                .material_state(material)
                .transition(progress)
                .on_active(|this, index, _, cx| {
                    this.overlay.menu_active = Some(index);
                    cx.notify();
                })
                .on_activate(|this, index, _, cx| {
                    this.say(format!("Menu::on_activate · 第 {} 项", index + 1));
                    this.close_overlay(2, cx);
                })
                .into_element(palette, metrics, cx);

                div()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .occlude()
                    .on_key_down(cx.listener(
                        |this: &mut Self, event: &KeyDownEvent, _, cx| {
                            if event.keystroke.key.as_str() == "escape" {
                                this.close_overlay(2, cx);
                                cx.stop_propagation();
                            }
                        },
                    ))
                    .child(menu)
                    .into_any_element()
            }
        };

        Some(
            div()
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .size_full()
                .child(element)
                .into_any_element(),
        )
    }
}