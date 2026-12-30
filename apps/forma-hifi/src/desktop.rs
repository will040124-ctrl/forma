//! Bridge between the native command queue and the GPUI foreground thread.
//! The main window owns playback even while it is in the notification area.
pub(crate) mod mini;
mod preferences;

use crate::state::AppState;
use crate::win_shell::{self, HotkeyBinding, HotkeyFailure, ShellAction, ShellEvent, WinShell};
use gpui::{App, Context, Global, Window, WindowHandle, prelude::*};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
struct Preferences {
    close_to_tray: bool,
    hotkeys: bool,
    bindings: Vec<HotkeyBinding>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            close_to_tray: false,
            hotkeys: false,
            bindings: win_shell::default_hotkeys(),
        }
    }
}

fn file() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    Some(
        PathBuf::from(std::env::var_os("APPDATA")?)
            .join("forma-hifi")
            .join("desktop.json"),
    )
}

struct Desktop {
    main: WindowHandle<AppState>,
    mini: Option<mini::Mode>,
    settings_enabled: bool,
    settings: Option<WindowHandle<preferences::Panel>>,
    shell: Option<WinShell>,
    prefs: Preferences,
    failures: Vec<HotkeyFailure>,
    warning: Option<String>,
}
impl Global for Desktop {}

impl Desktop {
    fn window_only(main: WindowHandle<AppState>) -> Self {
        Self {
            main,
            mini: None,
            settings_enabled: false,
            settings: None,
            shell: None,
            prefs: Preferences::default(),
            failures: Vec::new(),
            warning: None,
        }
    }

    fn apply_keys(&mut self) {
        self.failures.clear();
        let Some(shell) = &self.shell else { return };
        let keys = if self.prefs.hotkeys {
            self.prefs.bindings.clone()
        } else {
            Vec::new()
        };
        if !shell.set_hotkeys(keys) {
            self.warning = Some(crate::i18n::text("快捷键服务不可用，请重启播放器", "Shortcuts unavailable. Restart Forma.").into());
        }
    }

    fn save(&mut self) {
        let write = || -> std::io::Result<()> {
            let Some(path) = file() else { return Ok(()) };
            let dir = path.parent().unwrap();
            std::fs::create_dir_all(dir)?;
            let tmp = tempfile::NamedTempFile::new_in(dir)?;
            serde_json::to_writer(tmp.as_file(), &self.prefs)?;
            tmp.persist(path)?;
            Ok(())
        };
        if write().is_err() {
            self.warning = Some(crate::i18n::text("桌面设置写入失败，本次更改仅在当前会话生效", "Can’t save desktop settings. Changes apply to this session only.").into());
        } else if self.shell.is_some() {
            self.warning = None;
        }
    }
}

// Auditions can shrink their own window without registering any desktop services.
pub(crate) fn attach_preview(main: WindowHandle<AppState>, cx: &mut App) {
    cx.set_global(Desktop::window_only(main));
}

pub(crate) fn attach(main: WindowHandle<AppState>, shell: Result<WinShell, String>, cx: &mut App) {
    let prefs = file()
        .and_then(|file| std::fs::read(file).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let mut desk = Desktop {
        settings_enabled: true,
        prefs,
        warning: shell.as_ref().err().cloned(),
        shell: shell.ok(),
        ..Desktop::window_only(main)
    };
    let mut events = desk.shell.as_mut().and_then(WinShell::take_events);
    if let Some(service) = &desk.shell {
        service.set_tray_enabled(!cfg!(test));
        desk.apply_keys();
    }
    cx.set_global(desk);
    cx.on_window_closed(move |cx, id| {
        let Some(desktop) = cx.try_global::<Desktop>() else {
            return;
        };
        if desktop
            .settings
            .is_some_and(|handle| handle.window_id() == id)
        {
            let desktop = cx.global_mut::<Desktop>();
            desktop.settings = None;
            desktop.apply_keys();
        }
    })
    .detach();

    if let Some(mut events) = events.take() {
        cx.spawn(async move |cx| {
            while let Some(event) = events.recv().await {
                let quitting = matches!(event, ShellEvent::Quit);
                if main
                    .update(cx, |state, window, cx| match event {
                        ShellEvent::ShowMain => {
                            win_shell::show_main(window);
                            mini::restore_main(cx);
                        }
                        ShellEvent::HideMain => {
                            if tray_ready(cx) {
                                win_shell::hide_main(window);
                            }
                        }
                        ShellEvent::Quit => {
                            state.flush_last_session();
                            state.flush_settings();
                            window.remove_window();
                        }
                        ShellEvent::TrayAvailability(available) => {
                            if !available && !win_shell::is_main_visible(window) {
                                win_shell::show_main(window);
                            }
                            cx.global_mut::<Desktop>().warning = (!available)
                                .then(|| crate::i18n::text("系统托盘不可用，关闭窗口将退出播放器", "Tray unavailable. Closing the window will quit Forma.").to_string());
                        }
                        ShellEvent::HotkeyResults(errors) => {
                            if !errors.is_empty() {
                                state.show_toast(
                                    crate::i18n::text("部分全局快捷键不可用，请在桌面设置中检查", "Some global shortcuts are unavailable. Check Desktop settings."),
                                    state.palette().error,
                                    cx,
                                );
                            }
                            cx.global_mut::<Desktop>().failures = errors;
                        }
                        ShellEvent::Action(action) => run(action, state, window, cx),
                    })
                    .is_err()
                    || quitting
                {
                    return;
                }
            }
            // The native thread must never strand a hidden player.
            let _ = main.update(cx, |_, window, cx| {
                if !win_shell::is_main_visible(window) {
                    win_shell::show_main(window);
                }
                cx.global_mut::<Desktop>().shell = None;
            });
        })
        .detach();
    }
}

fn tray_ready(cx: &App) -> bool {
    cx.try_global::<Desktop>()
        .and_then(|d| d.shell.as_ref())
        .is_some_and(WinShell::tray_available)
}

pub(crate) fn hide_on_close(window: &Window, cx: &App) -> bool {
    tray_ready(cx) && cx.global::<Desktop>().prefs.close_to_tray && win_shell::hide_main(window)
}

fn run(action: ShellAction, state: &mut AppState, window: &mut Window, cx: &mut Context<AppState>) {
    use ShellAction::*;
    if !matches!(action, TogglePlayback) {
        state.refresh_transport_snapshot();
    }
    match action {
        TogglePlayback => state.toggle_play_in(false, cx),
        Previous if state.can_step_playback(-1) => state.step_playback(-1, cx),
        Next if state.can_step_playback(1) => state.step_playback(1, cx),
        Previous | Next => {}
        VolumeUp => state.adjust_volume(0.04, cx),
        VolumeDown => state.adjust_volume(-0.04, cx),
        ToggleFavorite => state.toggle_like_current(cx),
        ToggleLyrics => state.toggle_desktop_lyrics(window, cx),
        ToggleMiniPlayer => toggle_mini(window, cx),
    }
}

pub(crate) fn settings_available(cx: &App) -> bool {
    cx.try_global::<Desktop>().is_some_and(|d| d.settings_enabled)
}
pub(crate) fn mini_available(cx: &App) -> bool {
    cx.try_global::<Desktop>().is_some()
}
pub(crate) fn mini_open(cx: &App) -> bool {
    cx.try_global::<Desktop>().is_some_and(|d| d.mini.is_some())
}
pub(crate) use mini::toggle_mini;
pub(crate) use preferences::open_settings;

#[cfg(test)]
pub(crate) fn capture_surfaces(cx: &mut App, out: PathBuf) {
    mini::capture::capture(cx, out);
}
