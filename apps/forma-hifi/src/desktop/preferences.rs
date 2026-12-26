//! Shortcuts are opt-in. While recording, release the old registrations so
//! Windows will deliver even the player's existing combinations to the panel.
use super::*;
use crate::i18n::text as tr;
use crate::surface_preferences::SurfaceTarget;
use crate::win_shell::{HOTKEY_ALT, HOTKEY_CONTROL, HOTKEY_SHIFT, HOTKEY_WIN};
use forma_ui::{
    Button, ButtonVariant, ControlPalette, GlassSheet, GlassTier, Icon, IconKind, IconSource,
    PillSwitch, SurfaceMaterial, SurfaceMaterialConfig,
};
use gpui::{
    Bounds, FocusHandle, FontWeight, KeyDownEvent, TitlebarOptions, WindowBounds, WindowOptions,
    div, px, rgb, size,
};

enum ShortcutHint {
    Invalid,
    Conflict(ShellAction),
}

impl ShortcutHint {
    fn message(&self) -> String {
        match self {
            Self::Invalid => tr(
                "请搭配 Ctrl、Alt 或 Win 使用，系统保留 F12",
                "Use Ctrl, Alt or Win. Windows reserves F12.",
            )
            .into(),
            Self::Conflict(action) => crate::ui_format!(
                "已分配给「{}」，请换一组按键",
                "Already assigned to “{}”. Try another shortcut.",
                name(*action)
            ),
        }
    }
}

fn warning_text(message: &str) -> String {
    match message {
        "快捷键服务不可用，请重启播放器" => tr("快捷键服务不可用，请重启播放器", "Shortcuts unavailable. Restart Forma."),
        "系统托盘不可用，关闭窗口将退出播放器" => tr("系统托盘不可用，关闭窗口将退出播放器", "The tray is unavailable. Closing the window will quit Forma."),
        "桌面设置写入失败，本次更改仅在当前会话生效" => tr("桌面设置写入失败，本次更改仅在当前会话生效", "Couldn’t save desktop settings. These changes last for this session only."),
        "与其他 Forma 快捷键重复" => tr("与其他 Forma 快捷键重复", "Another Forma action uses this shortcut."),
        "快捷键已被系统或其他应用占用" => tr("快捷键已被系统或其他应用占用", "Windows or another app uses this shortcut."),
        s if s.starts_with("无法注册快捷键（") => {
            let e = s.trim_start_matches("无法注册快捷键（").trim_end_matches('）');
            return crate::ui_format!("无法注册快捷键（{e}）", "Can’t register shortcut ({e})");
        }
        _ => message,
    }
    .to_owned()
}

pub(super) struct Panel {
    focus: FocusHandle,
    tray_focus: FocusHandle,
    keys_focus: FocusHandle,
    bindings: Vec<(ShellAction, FocusHandle)>,
    key_scroll: gpui::ScrollHandle,
    recording: Option<ShellAction>,
    hint: Option<ShortcutHint>,
    language: crate::i18n::Language,
}

pub(super) const W: f32 = 452.;
pub(super) const H: f32 = 602.;

pub(crate) fn open_settings(cx: &mut App) {
    let Some(desk) = cx.try_global::<Desktop>().filter(|d| d.settings_enabled) else {
        return;
    };
    if let Some(panel) = desk.settings {
        let _ = panel.update(cx, |_, window, _| window.activate_window());
        return;
    }
    cx.defer(|cx| {
        if cx.global::<Desktop>().settings.is_some() {
            return;
        }
        let bounds = Bounds::centered(None, size(px(W), px(H)), cx);
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some(tr("Forma · 桌面与快捷键", "Forma · Desktop and shortcuts").into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            is_resizable: false,
            show: !cfg!(test),
            focus: !cfg!(test),
            ..Default::default()
        };
        if let Ok(handle) = cx.open_window(options, |win, cx| {
            cx.new(|cx: &mut Context<Panel>| {
                let focus = cx.focus_handle();
                focus.focus(win, cx);
                cx.observe_global::<Desktop>(|_, cx| cx.notify()).detach();
                cx.observe_window_activation(win, |panel, win, cx| {
                    if !win.is_window_active() && panel.recording.take().is_some() {
                        panel.hint = None;
                        cx.global_mut::<Desktop>().apply_keys();
                        cx.notify();
                    }
                })
                .detach();
                Panel {
                    focus,
                    tray_focus: cx.focus_handle(),
                    keys_focus: cx.focus_handle(),
                    bindings: win_shell::default_hotkeys()
                        .into_iter()
                        .map(|key| (key.action, cx.focus_handle()))
                        .collect(),
                    key_scroll: gpui::ScrollHandle::new(),
                    recording: None,
                    hint: None,
                    language: crate::i18n::current(),
                }
            })
        }) {
            cx.global_mut::<Desktop>().settings = Some(handle);
        }
    });
}

fn name(action: ShellAction) -> &'static str {
    use ShellAction::*;
    match action {
        TogglePlayback => tr("播放或暂停", "Play or pause"),
        Previous => tr("上一首", "Previous track"),
        Next => tr("下一首", "Next track"),
        VolumeUp => tr("增大音量", "Volume up"),
        VolumeDown => tr("减小音量", "Volume down"),
        ToggleFavorite => tr("喜欢或取消喜欢", "Toggle favorite"),
        ToggleLyrics => tr("显示或关闭桌面歌词", "Toggle desktop lyrics"),
        ToggleMiniPlayer => tr("显示或关闭迷你播放器", "Toggle mini player"),
    }
}

fn key_code(key: &str) -> Option<u16> {
    let key = key.to_ascii_uppercase();
    match key.as_str() {
        "LEFT" => Some(0x25),
        "UP" => Some(0x26),
        "RIGHT" => Some(0x27),
        "DOWN" => Some(0x28),
        "SPACE" => Some(0x20),
        _ if key.len() == 1 && key.as_bytes()[0].is_ascii_alphanumeric() => {
            Some(key.as_bytes()[0] as u16)
        }
        _ => key
            .strip_prefix('F')?
            .parse::<u16>()
            .ok()
            .filter(|n| (1..=24).contains(n) && *n != 12)
            .map(|n| 0x6f + n),
    }
}

fn label(binding: HotkeyBinding) -> String {
    let mut text = String::new();
    for (mask, key) in [
        (HOTKEY_CONTROL, "Ctrl"),
        (HOTKEY_ALT, "Alt"),
        (HOTKEY_SHIFT, "Shift"),
        (HOTKEY_WIN, "Win"),
    ] {
        if binding.modifiers & mask != 0 {
            text.push_str(key);
            text.push_str(" + ");
        }
    }
    match binding.key {
        0x25..=0x28 => text.push_str(["←", "↑", "→", "↓"][binding.key as usize - 0x25]),
        0x20 => text.push_str("Space"),
        0x70..=0x87 => text.push_str(&format!("F{}", binding.key - 0x6f)),
        other => text.push(char::from_u32(other as u32).unwrap_or('?')),
    }
    text
}

impl Panel {
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let code = event.keystroke.key.as_str();
        let Some(action) = self.recording else {
            let modifiers = event.keystroke.modifiers;
            if code == "tab" && !modifiers.control && !modifiers.alt && !modifiers.platform {
                cx.stop_propagation();
                window.prevent_default();
                if modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
                if let Some(index) = self.bindings.iter().position(|(_, f)| f.is_focused(window)) {
                    self.key_scroll.scroll_to_item(index);
                }
            } else if code == "escape" && !event.is_held {
                cx.stop_propagation();
                window.remove_window();
            }
            return;
        };
        cx.stop_propagation();
        if event.is_held {
            return;
        }
        let m = event.keystroke.modifiers;
        let modifiers = u16::from(m.control) * HOTKEY_CONTROL
            | u16::from(m.alt) * HOTKEY_ALT
            | u16::from(m.shift) * HOTKEY_SHIFT
            | u16::from(m.platform) * HOTKEY_WIN;
        let desk = cx.global_mut::<Desktop>();
        let keys = &mut desk.prefs.bindings;
        self.hint = None;
        match code {
            "escape" => {}
            "backspace" | "delete" => keys.retain(|b| b.action != action),
            _ => {
                let Some(key) = key_code(code).filter(|key| {
                    modifiers & (HOTKEY_CONTROL | HOTKEY_ALT | HOTKEY_WIN) != 0 || *key >= 0x70
                }) else {
                    self.hint = Some(ShortcutHint::Invalid);
                    cx.notify();
                    return;
                };
                if let Some(old) = keys
                    .iter()
                    .find(|b| b.key == key && b.modifiers == modifiers && b.action != action)
                {
                    self.hint = Some(ShortcutHint::Conflict(old.action));
                    cx.notify();
                    return;
                }
                keys.retain(|b| b.action != action);
                keys.push(HotkeyBinding {
                    action,
                    key,
                    modifiers,
                });
            }
        }
        self.recording = None;
        if code != "escape" {
            desk.save();
        }
        desk.apply_keys();
        if let Some((_, focus)) = self.bindings.iter().find(|(key, _)| *key == action) {
            focus.focus(window, cx);
        }
        cx.notify();
    }

    fn change(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Preferences)) {
        self.recording = None;
        self.hint = None;
        let desk = cx.global_mut::<Desktop>();
        f(&mut desk.prefs);
        desk.save();
        desk.apply_keys();
        cx.notify();
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.language != crate::i18n::current() {
            self.language = crate::i18n::current();
            window.set_window_title(tr("Forma · 桌面与快捷键", "Forma · Desktop and shortcuts"));
        }
        let desk = cx.global::<Desktop>();
        let player = desk.main.read(cx).ok();
        let palette = player.map_or(ControlPalette::DARK, AppState::palette);
        let metrics = player.map_or(forma_ui::ControlMetrics::DEFAULT, AppState::metrics);
        let prefs = desk.prefs.clone();
        let failures = desk.failures.clone();
        let warning = desk.warning.as_deref().map(warning_text);
        let unavailable = desk.shell.is_none();
        let row = |title: &'static str| {
            div()
                .w_full()
                .flex()
                .flex_none()
                .min_h(px(32.))
                .gap(px(12.))
                .items_center()
                .justify_between()
                .child(div().min_w_0().flex_1().text_size(px(13.)).line_height(px(18.)).child(title))
        };
        let reduced = player.is_some_and(|s| s.reduced);
        let material = player.map_or(SurfaceMaterial::CeramicMatte, |s| {
            s.surfaces.get(SurfaceTarget::Settings)
        });
        let finish = SurfaceMaterialConfig::new(material)
            .with_reduced_motion(reduced)
            .with_readability(1.)
            .without_shadow();
        let secondary = if material == SurfaceMaterial::CeramicMatte {
            palette.text_muted
        } else {
            palette.glass_text_muted()
        };
        let tray = PillSwitch::new("tray".into(), prefs.close_to_tray, &self.tray_focus)
            .label(tr(
                "关闭主窗口时留在托盘",
                "Keep in tray when closing the window",
            ))
            .disabled(unavailable)
            .reduced_motion(reduced)
            .on_toggle(|panel: &mut Self, on, _, cx| panel.change(cx, |p| p.close_to_tray = on))
            .into_element(palette, metrics, cx);
        let keys = PillSwitch::new("keys".into(), prefs.hotkeys, &self.keys_focus)
            .label(tr("启用全局快捷键", "Enable global shortcuts"))
            .disabled(unavailable)
            .reduced_motion(reduced)
            .on_toggle(|panel: &mut Self, on, _, cx| panel.change(cx, |p| p.hotkeys = on))
            .into_element(palette, metrics, cx);
        let mut content = div()
            .relative()
            .size_full()
            .px(px(18.))
            .py(px(15.))
            .bg(rgb(palette.canvas))
            .text_color(rgb(palette.text))
            .flex()
            .flex_col()
            .gap(px(10.))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(
                GlassSheet::new("desktop:preferences".into(), GlassTier::Card)
                    .radius(0.)
                    .material_config(finish)
                    .background(palette),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .child(Icon::builtin(IconKind::MiniPlayer, 18., palette.accent).into_element())
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_size(px(18.))
                            .child(tr("桌面与快捷键", "Desktop and shortcuts")),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .px(px(4.))
                    .child(
                        row(tr(
                            "关闭主窗口时留在托盘",
                            "Keep in tray when closing the window",
                        ))
                        .child(tray),
                    )
                    .child(row(tr("全局快捷键", "Global shortcuts")).child(keys)),
            )
            .child(
                div()
                    .flex_none()
                    // German help can wrap. Reserve the second line while
                    // recording so the shortcut rows do not shift upward.
                    .min_h(px(if self.language == crate::i18n::Language::German { 34. } else { 17. }))
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .px(px(4.))
                    .text_color(rgb(secondary))
                    .child(if self.recording.is_some() {
                        tr(
                            "按下新组合键，Esc 取消，退格键清除。",
                            "Press a shortcut. Esc cancels, Backspace clears.",
                        )
                    } else if prefs.hotkeys {
                        tr(
                            "点击按键组合即可修改，变更自动保存。",
                            "Click a shortcut to edit it. Changes save automatically.",
                        )
                    } else {
                        tr(
                            "可先录入按键组合，开启全局快捷键后生效。",
                            "Set shortcuts now and enable them when ready.",
                        )
                    }),
            );
        let mut group = div()
            .id("key-list")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.key_scroll)
            .flex()
            .flex_col()
            .rounded(px(14.))
            .px(px(13.))
            .py(px(5.));
        for (i, &(action, ref focus)) in self.bindings.iter().enumerate() {
            let key = prefs.bindings.iter().find(|b| b.action == action);
            let failed = failures.iter().find(|f| Some(&f.binding) == key);
            let now = self.recording == Some(action);
            let text = if now {
                tr("请按组合键", "Press keys").to_owned()
            } else {
                key.copied()
                    .map(label)
                    .unwrap_or_else(|| tr("未设置", "Unassigned").into())
            };
            let accessible_name = format!("{} · {text}", name(action));
            let button = Button::new(("key", i).into(), text)
                .variant(if now {
                    ButtonVariant::Tinted
                } else if key.is_none() {
                    ButtonVariant::Ghost
                } else {
                    ButtonVariant::Secondary
                })
                .selected(now)
                .focus(focus)
                .disabled(unavailable)
                .on_click(cx.listener(move |panel, _, win, cx| {
                    panel.focus.focus(win, cx);
                    panel.recording = Some(action);
                    panel.hint = None;
                    if let Some(shell) = &cx.global::<Desktop>().shell {
                        shell.set_hotkeys(Vec::new());
                    }
                    cx.notify();
                }))
                .into_animated_element(palette, metrics, reduced)
                .aria_label(accessible_name)
                .flex_none()
                .min_w(px(144.))
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .py(px(5.))
                .px(px(9.));
            // One list child per action keeps keyboard scrolling accurate
            // even when an earlier shortcut has a wrapped error message.
            group = group.child(
                div().w_full().flex_none().child(
                    row(name(action))
                        .min_h(px(40.))
                        .when(now, |r| r.text_color(rgb(palette.accent)))
                        .child(button),
                ).when_some(failed, |r, problem| {
                    r.child(div()
                        .pb(px(4.))
                        .text_size(px(11.5))
                        .line_height(px(16.))
                        .text_color(rgb(palette.error))
                        .child(warning_text(&problem.reason)))
                }),
            );
        }
        // Keep the inset fixed and the scroll handle's children one-to-one
        // with bindings, even when a shortcut conflict wraps onto two lines.
        content = content.child(
            div()
                .relative()
                .w_full()
                .flex_1()
                .min_h_0()
                .child(forma_ui::instrument_panel(palette, 14., material))
                .child(group),
        );
        if let Some(hint) = self.hint.as_ref().map(ShortcutHint::message).or(warning) {
            content = content.child(
                div()
                    .text_color(rgb(palette.error))
                    .text_size(px(12.))
                    .child(hint),
            );
        }
        content.child(
            div()
                .flex()
                .w_full()
                .flex_none()
                .gap(px(8.))
                .items_center()
                .justify_between()
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(secondary))
                        .child(if prefs.close_to_tray {
                            tr(
                                "右键托盘图标可完全退出",
                                "Right-click the tray icon to quit",
                            )
                        } else {
                            tr(
                                "关闭主窗口将退出播放器",
                                "Closing the main window quits Forma",
                            )
                        }),
                )
                .child(
                    Button::new("reset".into(), tr("恢复默认快捷键", "Reset shortcuts"))
                        .variant(ButtonVariant::Ghost)
                        .leading_icon(IconSource::builtin(IconKind::Refresh), 13.)
                        .on_click(cx.listener(|panel, _, _, cx| {
                            panel.change(cx, |p| p.bindings = win_shell::default_hotkeys())
                        }))
                        .into_animated_element(palette, metrics, reduced)
                        .flex_none()
                        .text_size(px(12.))
                        .px(px(8.)),
                ),
        )
    }
}

#[test]
fn shortcut_names_roundtrip_supported_keys() {
    for (k, expected) in [("z", "Z"), ("2", "2"), ("f6", "F6"), ("right", "→")] {
        let key = key_code(k).unwrap();
        assert_eq!(
            label(HotkeyBinding {
                action: ShellAction::Next,
                key,
                modifiers: HOTKEY_CONTROL
            }),
            format!("Ctrl + {expected}")
        );
    }
    assert!(key_code("f12").is_none() && key_code("escape").is_none());
}
