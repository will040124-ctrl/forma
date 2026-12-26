//! Each example owns one focus return and one transition, including dismissal.
mod commands;
mod floating;

use crate::{Showcase, ui};
use commands::Commands;
use forma_ui::{
    AetherPreset, AetherQuality, Button, ButtonVariant, ControlMetrics, Dialog, GlassSheet,
    GlassTier, IconKind, IconSource, MaterialSpec, MaterialSurface, Menu, MenuEntry, OverlayState,
    Popover, SearchInput, SurfaceMaterial, SurfaceRect,
};
use gpui::{
    AnyElement, Context, Div, ElementId, Entity, FocusHandle, KeyDownEvent, Stateful, Window, div,
    prelude::*, px, rgba,
};
use std::{cell::Cell, rc::Rc};

const DIALOG: usize = 0;
const POPOVER: usize = 1;
const MENU: usize = 2;
const COMMAND: usize = 3;
const FLOATING: usize = 4;
pub const OVERLAYS: [&str; 5] = ["对话框", "气泡提示", "菜单", "命令面板", "浮动窗口"];
const IDS: [&str; OVERLAYS.len()] = [
    "showcase:ov:dialog",
    "showcase:ov:popover",
    "showcase:ov:menu",
    "showcase:ov:command",
    "showcase:ov:window",
];

pub struct OverlayPage {
    pub states: [Entity<OverlayState>; OVERLAYS.len()],
    pub surface: Entity<MaterialSurface>,
    pub menu_active: Option<usize>,
    pub last: String,
    pub search: Entity<SearchInput>,
    commands: Commands,
    finish: SurfaceMaterial,
    position: Option<(f32, f32)>,
    drag: Rc<Cell<Option<(f32, f32)>>>,
}

impl OverlayPage {
    pub fn new(cx: &mut Context<Showcase>) -> Self {
        const WIDTH: usize = 336;
        const HEIGHT: usize = 72;
        let surface = cx.new(|_| {
            MaterialSurface::new(
                ui::scene(WIDTH, HEIGHT),
                WIDTH,
                HEIGHT,
                MaterialSpec::preset(AetherPreset::Clear, AetherQuality::Standard),
                9.,
                SurfaceRect::new(0., 0., WIDTH as f32, HEIGHT as f32),
            )
        });
        Self {
            states: std::array::from_fn(|_| cx.new(|_| OverlayState::new())),
            surface,
            menu_active: Some(0),
            last: "尚未打开浮层".into(),
            search: commands::search(cx),
            commands: Commands::new(),
            finish: SurfaceMaterial::DewFrost,
            position: None,
            drag: Rc::default(),
        }
    }

    fn interactive(&self, index: usize, cx: &gpui::App) -> bool {
        let state = self.states[index].read(cx);
        state.is_visible() && !state.is_closing()
    }

    pub fn set_reduced(&mut self, reduced: bool, cx: &mut Context<Showcase>) {
        let reduced = reduced || cx.reduce_motion();
        for state in &self.states {
            state.update(cx, |overlay, cx| {
                overlay.set_reduced_motion(reduced);
                cx.notify();
            });
        }
        self.search.update(cx, |field, cx| {
            field.set_surface(SurfaceMaterial::DewFrost, reduced, cx)
        });
    }
}

impl Showcase {
    fn overlay_trigger(&self, index: usize, cx: &mut Context<Self>) -> FocusHandle {
        self.bank.get(format!("overlay.trigger.{index}"), cx)
    }

    fn overlay_focus(&self, index: usize, cx: &mut Context<Self>) -> (FocusHandle, FocusHandle) {
        let get = |name: &str, cx: &mut Context<Self>| self.bank.get(name, cx);
        match index {
            DIALOG => (
                get("overlay.dialog.panel", cx),
                get("overlay.dialog.close", cx),
            ),
            POPOVER => {
                let close = get("overlay.popover.close", cx);
                (close.clone(), close)
            }
            MENU => {
                let menu = get("overlay.menu.body", cx);
                (menu.clone(), menu)
            }
            COMMAND => (
                self.overlay.search.read(cx).focus_handle(cx),
                get("overlay.command.close", cx),
            ),
            _ => (
                get("overlay.window.body", cx),
                get("overlay.window.center", cx),
            ),
        }
    }

    pub(crate) fn activate_overlay(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_overlay(index, cx);
        self.overlay_focus(index, cx).0.focus(window, cx);
    }

    pub fn open_overlay(&mut self, index: usize, cx: &mut Context<Self>) {
        if index == COMMAND {
            self.overlay
                .search
                .update(cx, |field, cx| field.set_query("", cx));
            self.overlay.commands.filter("");
        }
        self.overlay.drag.set(None);
        for (other, state) in self.overlay.states.iter().enumerate() {
            if other != index && state.read(cx).is_visible() {
                // A replacement takes over focus immediately. The outgoing
                // sheet must never refocus its trigger under the new one.
                state.update(cx, |overlay, _| *overlay = OverlayState::new());
            }
        }
        let trigger = self.overlay_trigger(index, cx);
        let reduced = self.reduced || cx.reduce_motion();
        self.overlay.states[index].update(cx, |overlay, cx| {
            overlay.set_reduced_motion(reduced);
            overlay.open(&trigger, cx);
        });
        self.overlay.last = format!("已打开{}", OVERLAYS[index]);
        self.say(self.overlay.last.clone());
        cx.notify();
    }

    pub fn close_overlay(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.overlay.interactive(index, cx) {
            return;
        }
        self.overlay.drag.set(None);
        self.overlay.states[index].update(cx, |overlay, cx| overlay.close(cx));
        self.overlay.last = format!("已关闭{}", OVERLAYS[index]);
        self.say(self.overlay.last.clone());
        cx.notify();
    }

    fn overlay_button(
        &self,
        index: usize,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let button = Button::new(ElementId::Name(IDS[index].into()), label)
            .variant(if matches!(index, DIALOG | COMMAND | FLOATING) {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Secondary
            })
            .focus(&self.overlay_trigger(index, cx))
            .on_click(cx.listener(move |this, _, w, cx| this.activate_overlay(index, w, cx)));
        let button = match index {
            COMMAND => button.leading_icon(IconSource::builtin(IconKind::Search), 16.),
            FLOATING => button.leading_icon(IconSource::builtin(IconKind::MiniPlayer), 16.),
            _ => button,
        };
        button.into_animated_element(self.palette(), ControlMetrics::DEFAULT, self.reduced)
    }

    pub fn render_overlay(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let m = ControlMetrics::DEFAULT;
        let controls = ui::section(p, m, "常用浮层", "按 Esc 关闭，焦点会回到打开浮层的按钮。")
            .child(
                ui::row(12.)
                    .flex_wrap()
                    .child(self.overlay_button(DIALOG, OVERLAYS[DIALOG], cx))
                    .child(self.overlay_button(POPOVER, OVERLAYS[POPOVER], cx))
                    .child(self.overlay_button(MENU, OVERLAYS[MENU], cx)),
            )
            .child(ui::readout(p, m, self.overlay.last.clone()));
        let commands = ui::section(p, m, "命令面板", "搜索主题、动效或材质，按回车键执行。")
            .flex_1()
            .min_w_0()
            .child(ui::row(12.).child(self.overlay_button(COMMAND, "搜索命令", cx)))
            .child(ui::meta(
                p,
                m,
                format!("当前主题  ·  {}", if self.light { "暖白" } else { "石墨" }),
            ));
        let floating = ui::section(p, m, "浮动窗口", "拖动标题栏移动窗口，点按“居中”复位。")
            .flex_1()
            .min_w_0()
            .child(ui::row(12.).child(self.overlay_button(FLOATING, "打开浮窗", cx)))
            .child(ui::meta(
                p,
                m,
                format!("当前材质  ·  {}", self.overlay.finish.name_zh()),
            ));
        ui::column(16.)
            .w_full()
            .min_w_0()
            .max_w(px(1000.))
            .child(controls)
            .child(ui::row(16.).items_stretch().child(commands).child(floating))
            .into_any_element()
    }

    fn overlay_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let m = ControlMetrics::DEFAULT;
        let (panel, close) = self.overlay_focus(DIALOG, cx);
        Dialog::<Self>::new("showcase:ov:dialog:panel".into(), "材质预览", &panel)
            .body(format!(
                "当前使用{}，可在命令面板中切换材质。",
                self.overlay.finish.name_zh()
            ))
            .width(416.)
            .backed_glass(
                GlassSheet::new("showcase:ov:dialog:glass".into(), GlassTier::Popover)
                    .material(self.overlay.finish)
                    .reduced_motion(self.reduced),
            )
            .action(
                Button::new("showcase:ov:dialog:ok".into(), "知道了")
                    .variant(ButtonVariant::Primary)
                    .focus(&close)
                    .on_click(cx.listener(|this, _, _, cx| this.close_overlay(DIALOG, cx)))
                    .into_animated_element(p, m, self.reduced),
            )
            .on_close(|this, _, cx| this.close_overlay(DIALOG, cx))
            .reduced_motion(self.reduced)
            .transition(1.)
            .into_element(p, m, cx)
            .into_any_element()
    }

    fn overlay_popover(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let m = ControlMetrics::DEFAULT;
        Popover::new("showcase:ov:popover:panel".into())
            .title("试试命令面板")
            .body("输入“材质”即可查看全部选项。关闭提示后，点按“搜索命令”开始。")
            .width(328.)
            .reduced_motion(self.reduced)
            .transition(1.)
            .child(
                ui::row(0.).justify_end().child(
                    Button::new("showcase:ov:popover:close".into(), "关闭")
                        .variant(ButtonVariant::Secondary)
                        .focus(&self.bank.get("overlay.popover.close", cx))
                        .on_click(cx.listener(|this, _, _, cx| this.close_overlay(POPOVER, cx)))
                        .into_animated_element(p, m, self.reduced),
                ),
            )
            .into_element(p, m)
            .into_any_element()
    }

    fn overlay_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let [theme, motion] = self.menu_actions();
        let entries = vec![
            MenuEntry::item(theme.name()),
            MenuEntry::item(motion.name()),
            MenuEntry::separator(),
            MenuEntry::item("保存为默认设置").disabled(true),
        ];
        Menu::<Self>::new(
            "showcase:ov:menu:panel".into(),
            entries,
            self.overlay.menu_active,
            &self.bank.get("overlay.menu.body", cx),
        )
        .min_width(224.)
        .reduced_motion(self.reduced)
        .transition(1.)
        .on_active(|this, index, _, cx| {
            this.overlay.menu_active = Some(index);
            cx.notify();
        })
        .on_activate(|this, index, _, cx| this.execute_overlay_action(MENU, index, cx))
        .into_element(self.palette(), ControlMetrics::DEFAULT, cx)
        .into_any_element()
    }

    /// Draw one sheet above the whole shell. The single progress value covers
    /// both the backdrop and the panel, so reduced motion has no nested fade.
    pub fn overlay_layer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let index = self
            .overlay
            .states
            .iter()
            .position(|state| state.read(cx).is_visible())?;
        let reduced = self.reduced || cx.reduce_motion();
        let state = &self.overlay.states[index];
        state.update(cx, |overlay, cx| {
            overlay.set_reduced_motion(reduced);
            if overlay.tick(window, cx) {
                window.request_animation_frame();
            }
        });
        let state = state.read(cx);
        if !state.is_visible() {
            return None;
        }
        let progress = state.progress();
        let closing = state.is_closing();
        let panel = match index {
            DIALOG => self.overlay_dialog(cx),
            POPOVER => self.overlay_popover(cx),
            MENU => self.overlay_menu(cx),
            COMMAND => self.command_panel(window, cx),
            _ => self.floating_panel(window, cx),
        };
        let panel = if matches!(index, POPOVER | MENU | COMMAND) {
            div()
                .absolute()
                .inset_0()
                .flex()
                .justify_center()
                .items_center()
                .bg(rgba(self.palette().canvas << 8 | 0xb8))
                .child(
                    div()
                        .on_mouse_down_out(
                            cx.listener(move |this, _, _, cx| this.close_overlay(index, cx)),
                        )
                        .child(panel),
                )
                .into_any_element()
        } else {
            panel
        };
        let (first, last) = self.overlay_focus(index, cx);
        let scope = self.bank.get("overlay.scope", cx).tab_stop(false);
        let host = div()
            .id("showcase:ov:scope")
            .absolute()
            .inset_0()
            .occlude()
            .opacity(progress)
            .when(index == FLOATING, |host| {
                host.bg(rgba(self.palette().canvas << 8 | 0x75))
            })
            .track_focus(&scope)
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, w, cx| {
                let key = &event.keystroke;
                let mods = &key.modifiers;
                if key.key == "escape" && !mods.modified() {
                    cx.stop_propagation();
                    this.close_overlay(index, cx);
                } else if key.key == "tab" && !mods.control && !mods.platform && !mods.alt {
                    // Traverse real children, including the search field's
                    // conditional clear button, without escaping the sheet.
                    cx.stop_propagation();
                    w.prevent_default();
                    if mods.shift && first.is_focused(w) {
                        last.focus(w, cx);
                    } else if !mods.shift && last.is_focused(w) {
                        first.focus(w, cx);
                    } else {
                        if mods.shift {
                            w.focus_prev(cx);
                        } else {
                            w.focus_next(cx);
                        }
                        if !scope.contains_focused(w, cx) {
                            if mods.shift {
                                last.focus(w, cx);
                            } else {
                                first.focus(w, cx);
                            }
                        }
                    }
                }
            }))
            .child(panel)
            .when(closing, |host| {
                host.capture_key_down(|_, _, cx| cx.stop_propagation())
                    .child(div().absolute().inset_0().occlude())
            });
        Some(host.into_any_element())
    }
}
