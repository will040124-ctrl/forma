//! Shortcuts are opt-in. While recording, release the old registrations so
//! Windows will deliver even the player's existing combinations to the panel.
use super::*;
use crate::win_shell::{HOTKEY_ALT, HOTKEY_CONTROL, HOTKEY_SHIFT, HOTKEY_WIN};
use forma_ui::{Button, ButtonVariant, ControlPalette, Icon, IconKind, PillSwitch};
use gpui::{
    Bounds, FocusHandle, FontWeight, KeyDownEvent, TitlebarOptions, WindowBounds, WindowOptions,
    div, px, rgb, size,
};

pub(super) struct Panel {
    focus: FocusHandle,
    tray_focus: FocusHandle,
    keys_focus: FocusHandle,
    recording: Option<ShellAction>,
    hint: Option<String>,
}

pub(super) const W: f32 = 452.;
pub(super) const H: f32 = 602.;

pub(crate) fn open_settings(cx: &mut App) {
    let Some(desk) = cx.try_global::<Desktop>() else {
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
                title: Some("Forma · 桌面与快捷键".into()),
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
                        cx.global_mut::<Desktop>().apply_keys();
                        cx.notify();
                    }
                })
                .detach();
                Panel {
                    focus,
                    tray_focus: cx.focus_handle(),
                    keys_focus: cx.focus_handle(),
                    recording: None,
                    hint: None,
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
        TogglePlayback => "播放或暂停",
        Previous => "上一首",
        Next => "下一首",
        VolumeUp => "增大音量",
        VolumeDown => "减小音量",
        ToggleFavorite => "喜欢或取消喜欢",
        ToggleLyrics => "显示或关闭桌面歌词",
        ToggleMiniPlayer => "显示或关闭迷你播放器",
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
            if code == "escape" {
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
                    self.hint = Some("请搭配 Ctrl、Alt 或 Win 使用，系统保留 F12".into());
                    cx.notify();
                    return;
                };
                if let Some(old) = keys
                    .iter()
                    .find(|b| b.key == key && b.modifiers == modifiers && b.action != action)
                {
                    self.hint = Some(format!("已分配给「{}」，请换一组按键", name(old.action)));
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let desk = cx.global::<Desktop>();
        let player = desk.main.read(cx).ok();
        let palette = player.map_or(ControlPalette::DARK, AppState::palette);
        let metrics = player.map_or(forma_ui::ControlMetrics::DEFAULT, AppState::metrics);
        let prefs = desk.prefs.clone();
        let failures = desk.failures.clone();
        let warning = desk.warning.clone();
        let unavailable = desk.shell.is_none();
        let row = |title: &'static str| {
            div()
                .w_full()
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .child(div().text_size(px(13.)).child(title))
        };
        let reduced = player.is_some_and(|s| s.reduced);
        let shell = palette.elevation();
        let tray = PillSwitch::new("tray".into(), prefs.close_to_tray, &self.tray_focus)
            .label("关闭主窗口时留在托盘")
            .disabled(unavailable)
            .reduced_motion(reduced)
            .on_toggle(|panel: &mut Self, on, _, cx| panel.change(cx, |p| p.close_to_tray = on))
            .into_element(palette, metrics, cx);
        let keys = PillSwitch::new("keys".into(), prefs.hotkeys, &self.keys_focus)
            .label("启用全局快捷键")
            .disabled(unavailable)
            .reduced_motion(reduced)
            .on_toggle(|panel: &mut Self, on, _, cx| panel.change(cx, |p| p.hotkeys = on))
            .into_element(palette, metrics, cx);
        let mut content = div()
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
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .child(Icon::builtin(IconKind::MiniPlayer, 20., palette.accent).into_element())
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(20.))
                            .child("桌面与快捷键"),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(9.))
                    .p(px(13.))
                    .rounded(px(16.))
                    .border_1()
                    .border_color(gpui::rgba(shell.hairline))
                    .bg(rgb(palette.card))
                    .child(row("关闭主窗口时留在托盘").child(tray))
                    .child(div().w_full().h(px(1.)).bg(gpui::rgba(shell.hairline)))
                    .child(row("全局快捷键").child(keys)),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(rgb(palette.glass_text_muted()))
                    .child(if self.recording.is_some() {
                        "按下新组合键，Esc 取消，退格键清除。"
                    } else if prefs.hotkeys {
                        "点击按键组合即可修改，变更自动保存。"
                    } else {
                        "可先录入按键组合，开启全局快捷键后生效。"
                    }),
            );
        let mut group = div()
            .id("key-list")
            .w_full()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .rounded(px(16.))
            .bg(rgb(palette.card))
            .border_1()
            .border_color(gpui::rgba(shell.hairline))
            .px(px(13.))
            .py(px(5.));
        for (i, default) in win_shell::default_hotkeys().into_iter().enumerate() {
            let action = default.action;
            let key = prefs.bindings.iter().find(|b| b.action == action);
            let failed = failures.iter().find(|f| Some(&f.binding) == key);
            let now = self.recording == Some(action);
            let text = if now {
                "请按组合键".to_owned()
            } else {
                key.copied().map(label).unwrap_or_else(|| "未设置".into())
            };
            let button = Button::new(("key", i).into(), text)
                .variant(if now {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                })
                .pill()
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
                .into_element(palette, metrics)
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .py(px(5.))
                .px(px(12.));
            group = group.child(
                row(name(action))
                    .h(px(40.))
                    .when(i > 0, |r| {
                        r.border_t_1().border_color(gpui::rgba(shell.hairline))
                    })
                    .when(now, |r| r.text_color(rgb(palette.accent)))
                    .child(button),
            );
            if let Some(problem) = failed {
                group = group.child(
                    div()
                        .flex_none()
                        .text_size(px(11.))
                        .text_color(rgb(palette.error))
                        .child(problem.reason.clone()),
                );
            }
        }
        content = content.child(group);
        if let Some(hint) = self.hint.clone().or(warning) {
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
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.text_muted))
                        .child(if prefs.close_to_tray {
                            "右键托盘图标可完全退出"
                        } else {
                            "关闭主窗口将退出播放器"
                        }),
                )
                .child(
                    Button::new("reset".into(), "恢复默认快捷键")
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(|panel, _, _, cx| {
                            panel.change(cx, |p| p.bindings = win_shell::default_hotkeys())
                        }))
                        .into_element(palette, metrics),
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
