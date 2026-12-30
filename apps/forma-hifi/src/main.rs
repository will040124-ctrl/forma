//! forma: local lossless + NetEase online player on the Forma UI library.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod desktop;
#[cfg(windows)]
mod win_shell;
mod desktop_lyrics;
mod hub;
mod i18n;
mod immersive;
mod library_mgr;
mod local_artwork;
mod lyric_backdrop;
mod lyric_sources;
mod lyric_workshop;
mod lyrics_page;
#[cfg(target_os = "windows")]
mod media_controls;
mod music_map;
mod sonic;
mod lyric_ink;
mod nebbia_ink;
mod netease;
mod music_sources;
mod catalog;
mod source_plugins;
mod downloads;
mod offline;
mod online_audio;
mod playback_motion;
mod seek_preview;
mod scene_engine;
mod state;
mod surface_preferences;
mod timing;
#[cfg(target_os = "windows")]
mod video_backdrop;
mod visual;
#[cfg(target_os = "windows")]
mod window_chrome;

use std::path::PathBuf;

use gpui::{
    Bounds, TitlebarOptions, WindowBounds, WindowOptions, point, prelude::*, px, size,
};
use state::AppState;

#[cfg(windows)]
fn audition_style(args: &[String]) -> lyrics_page::LyricStyle {
    use lyrics_page::LyricStyle;

    args.windows(2)
        .find(|pair| pair[0] == "--preview-style")
        .and_then(|pair| {
            // Nebbia writes directly onto the rainy glass, outside the reel renderer.
            LyricStyle::CURATED.into_iter().find(|style| {
                style.id() == pair[1] && (style.has_performance() || matches!(style, LyricStyle::Nebbia | LyricStyle::Doom))
            })
        })
        .unwrap_or(LyricStyle::Monet)
}

fn main() {
    let started = std::time::Instant::now();
    let args: Vec<String> = std::env::args().collect();
    // An opt-in audition uses the normal player, audio engine and sidecar
    // lookup. Isolate its library, output settings and last-session file.
    #[cfg(windows)]
    let preview_style = audition_style(&args);
    #[cfg(windows)]
    let atlas_preview = args.iter().any(|a| a == "--preview-atlas");
    // The desktop-only demo is available only with an isolated, validated
    // preview clip. A normal library session must keep its main window.
    #[cfg(windows)]
    let caption_preview = !atlas_preview && args.iter().any(|a| a == "--preview-lyrics")
        && args.iter().any(|a| a == "--caption-only");
    #[cfg(not(windows))]
    let caption_preview = false;
    let relief_preview = args.iter().any(|a| a == "--preview-relief");
    let material_preview = relief_preview || args.iter().any(|a| a == "--preview-materials");
    let controls_preview = cfg!(windows)
        && (material_preview || args.iter().any(|a| a == "--preview-controls"))
        && !args.iter().any(|a| matches!(a.as_str(), "--preview-lyrics" | "--preview-atlas"));
    #[cfg(windows)]
    let space_preview = !atlas_preview && !controls_preview && !args.iter().any(|a| a == "--preview-lyrics")
        && args.iter().any(|a| a == "--preview-space");
    #[cfg(not(windows))]
    let space_preview = false;
    #[cfg(windows)]
    if space_preview {
        let Some(base) = std::env::var_os("LOCALAPPDATA").filter(|p| !p.is_empty()) else {
            return;
        };
        let profile = PathBuf::from(base).join("Forma-v06-preview");
        if std::fs::create_dir_all(&profile).is_err() {
            return;
        }
        // SAFETY: process-local overrides before GPUI, shell and audio threads start.
        unsafe {
            std::env::set_var("APPDATA", &profile);
            std::env::set_var("LOCALAPPDATA", &profile);
        }
    }
    #[cfg(windows)]
    let (preview, isolated_profile) = if atlas_preview || controls_preview {
        let prefix = if controls_preview { "forma-controls-" } else { "forma-atlas-" };
        let Ok(profile) = tempfile::Builder::new().prefix(prefix).tempdir() else {
            return;
        };
        // Isolated audition. Never read or write the normal player profile.
        unsafe {
            std::env::set_var("APPDATA", profile.path());
            std::env::set_var("LOCALAPPDATA", profile.path());
        }
        (None, Some(profile))
    } else if let Some(i) = args.iter().position(|arg| arg == "--preview-lyrics") {
        use windows::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MessageBoxW};
        use windows::core::w;
        let track = args.get(i + 1)
            .and_then(|file| std::path::absolute(file).ok())
            .and_then(|path| forma_library::read_track(&path).ok());
        let profile = tempfile::Builder::new().prefix("forma-preview-").tempdir();
        let (Some(track), Ok(profile)) = (track, profile) else {
            // A missing or unreadable clip must never resume the normal library.
            unsafe {
                let _ = MessageBoxW(
                    None,
                    w!("无法启动试听。请确认音频文件可读取，并检查临时目录是否可写。"),
                    w!("Forma · 歌词试听"),
                    MB_ICONWARNING,
                );
            }
            return;
        };
        // SAFETY: Windows only, before creating GPUI, workers or audio threads.
        // These are process-local and kept alive for the entire app lifetime.
        unsafe {
            std::env::set_var("APPDATA", profile.path());
            std::env::set_var("LOCALAPPDATA", profile.path());
        }
        if !caption_preview && preview_style == lyrics_page::LyricStyle::Monet {
            lyrics_page::warm_monet_preview();
        }
        (Some(track), Some(profile))
    } else {
        (None, None)
    };
    // Auditions run in an isolated profile and never take the regular
    // player's tray, keyboard shortcuts or activation endpoint.
    #[cfg(windows)]
    let audition = isolated_profile.is_some();
    #[cfg(windows)]
    let relief_directory = isolated_profile.as_ref()
        .filter(|_| controls_preview && relief_preview)
        .map(|profile| profile.path().join("controls"));
    #[cfg(windows)]
    let service = if !audition && !args.iter().any(|s| s == "--capture-desktop-lyrics") {
        match win_shell::WinShell::start(space_preview) {
            Ok(win_shell::WinShellStartup::ActivatedExisting) => return,
            Ok(win_shell::WinShellStartup::Primary(shell)) => Some(Ok(shell)),
            Err(message) => Some(Err(message)),
        }
    } else {
        None
    };
    let dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("forma-hifi")
        .join("music");
    #[cfg(debug_assertions)]
    let capture_dir = args
        .windows(2)
        .find(|pair| pair[0] == "--capture-desktop-lyrics")
        .map(|pair| PathBuf::from(&pair[1]));
    let open_desktop_lyrics = args.iter().any(|a| a == "--desktop-lyrics");
    let timing_path = args.windows(2)
        .find(|pair| pair[0] == "--timing")
        .map(|pair| PathBuf::from(&pair[1]));
    let mut library_dirs: Vec<PathBuf> = Vec::new();
    if controls_preview {
        // Preview controls against an empty library, even with --library.
        library_dirs.push(dir.clone());
    } else if let Some(i) = args.iter().position(|a| a == "--library") {
        if let Some(v) = args.get(i + 1) {
            library_dirs.push(PathBuf::from(v));
        }
    } else {
        #[cfg(windows)]
        if (atlas_preview || space_preview && state::saved_library_dirs().is_empty())
            && let Some(path) = std::env::current_exe().ok().and_then(|p| p.parent().map(|dir| dir.join("试听曲库")))
        {
            library_dirs.push(path);
        }
        if library_dirs.is_empty() {
            library_dirs = state::saved_library_dirs();
        }
    }
    if library_dirs.is_empty() {
        library_dirs.push(dir);
    }
    // Keep track paths absolute so persisted sessions stay valid across launches.
    let library_dirs: Vec<PathBuf> = library_dirs
        .into_iter()
        .map(|d| {
            if d.is_absolute() {
                d
            } else {
                std::env::current_dir()
                    .map(|cwd| cwd.join(&d))
                    .unwrap_or(d)
            }
        })
        .collect();
    gpui_platform::application().run(move |cx| {
        #[cfg(windows)]
        if !caption_preview && preview.is_some() {
            // Keep DirectWrite registration outside the first animated frame.
            lyrics_page::display_family(cx.text_system(), preview_style);
        }
        #[cfg(debug_assertions)]
        if let Some(dir) = capture_dir {
            desktop_lyrics::run_capture_mode(dir, cx);
            return;
        }
        let restore = Bounds {
            origin: point(px(24.0), px(8.0)),
            size: size(px(1200.0), px(760.0)),
        };
        let entity = cx.open_window(
            WindowOptions {
                show: !caption_preview,
                focus: !caption_preview,
                window_bounds: Some(if caption_preview {
                    WindowBounds::Windowed(restore)
                } else {
                    WindowBounds::Maximized(restore)
                }),
                window_min_size: Some(size(px(640.0), px(420.0))),
                titlebar: Some(TitlebarOptions {
                    title: Some(if controls_preview && relief_preview {
                        "Forma · 按键体验"
                    } else if controls_preview && material_preview {
                        "Forma · 虹彩材质预览"
                    } else if controls_preview {
                        "Forma · 陶瓷控件预览"
                    } else if space_preview {
                        concat!("Forma · v", env!("CARGO_PKG_VERSION"), " 试听")
                    } else {
                        "forma"
                    }.into()),
                    appears_transparent: cfg!(target_os = "windows"),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |_, cx| cx.new(|cx| {
                let mut state = if controls_preview && relief_preview {
                    AppState::new_silent_review(cx, library_dirs[0].clone())
                } else {
                    AppState::new_with_dirs(cx, library_dirs.clone())
                };
                if let Some(path) = timing_path {
                    state.enable_timing(timing::Timing::open(path, started));
                }
                state
            }),
        )
        .expect("open forma window");
        #[cfg(windows)]
        if let Some(service) = service {
            desktop::attach(entity, service, cx);
        } else if audition {
            desktop::attach_preview(entity, cx);
        }
        cx.on_window_closed(move |cx, closed| {
            if caption_preview {
                // The hidden audio owner has no tray or way to be reopened.
                // Closing the caption must also stop its isolated transport.
                cx.quit();
            } else if closed == entity.window_id() {
                for handle in cx.windows() {
                    if let Some(lyrics) = handle.downcast::<desktop_lyrics::DesktopLyrics>() {
                        let _ = lyrics.update(cx, |_, window, cx| desktop_lyrics::remember_position(window, cx));
                    }
                }
                cx.quit();
            } else {
                let _ = entity.update(cx, |state, _, cx| {
                    if state.desktop_lyrics.is_some_and(|handle| handle.window_id() == closed) {
                        state.desktop_lyrics = None;
                        state.desktop_lyrics_locked = false;
                        cx.notify();
                    }
                });
            }
        }).detach();
        let _ = entity.update(cx, |s, window, cx| {
            s.timing_event("window_open");
            s.hub_focus.focus(window, cx);
            cx.on_focus_lost(window, |_, w, cx| {
                #[cfg(windows)]
                if crate::desktop::mini_open(cx) { return; }
                // A focused key can be removed when an operation finishes
                // or a dependent setting closes. Keep Tab in its own panel.
                if let Some(parent) = w.focus_lost_restore_target(cx) {
                    parent.focus(w, cx);
                }
            }).detach();
            if open_desktop_lyrics || caption_preview {
                s.toggle_desktop_lyrics(window, cx);
                if caption_preview {
                    // The popup is opened in a deferred callback. Do not keep
                    // an invisible process running if that open failed.
                    cx.defer_in(window, |s, _, cx| {
                        if s.desktop_lyrics.is_none() {
                            cx.quit();
                        }
                    });
                }
            }
            #[cfg(target_os = "windows")]
            if !controls_preview && !caption_preview {
                let owner_mc = cx.weak_entity();
                window.on_next_frame(move |window, cx| {
                    let _ = owner_mc.update(cx, |state, cx| {
                        if state.media_controls.is_none() {
                            state.media_controls = media_controls::attach(window, cx);
                        }
                    });
                });
            }
            let owner = cx.weak_entity();
            window.observe_window_visibility(move |visibility, window, cx| {
                let _ = owner.update(cx, |state, cx| {
                    state.reset_visual_clock();
                    state.set_backdrop_visibility(visibility.is_visible(), window);
                    #[cfg(target_os = "windows")]
                    state.update_video_backdrop(window, cx);
                    #[cfg(not(target_os = "windows"))]
                    let _ = cx;
                });
                if visibility.is_visible() {
                    window.refresh();
                }
            }).detach();
            let owner = cx.weak_entity();
            window.on_window_should_close(cx, move |window, cx| {
                #[cfg(windows)]
                if desktop::mini::restore_main(cx) || desktop::hide_on_close(window, cx) {
                    return false;
                }
                if let Some(owner) = owner.upgrade() {
                    owner.update(cx, |state, _| {
                        state.stage_backdrop.clear(window);
                        state.wallpaper_backdrop.clear(window);
                        state.flush_last_session();
                        state.flush_settings();
                    });
                }
                true
            });
            let app = cx.entity();
            #[cfg(windows)]
            if controls_preview {
                if material_preview {
                    if let Some(directory) = &relief_directory {
                        s.prepare_preview(true, true, window, cx);
                        if let Err(error) = s.preview_relief_tracks(directory, cx) {
                            eprintln!("Could not prepare silent preview clips: {error}");
                        }
                    } else {
                        s.preview_materials(true, window, cx);
                    }
                } else {
                    s.preview_controls(window, cx);
                }
            }
            #[cfg(windows)]
            if atlas_preview {
                s.set_auto_scene(true, cx);
                s.open_atlas(cx);
            }
            #[cfg(windows)]
            if let Some(track) = preview {
                if caption_preview {
                    s.load_audition_track(track, window, cx);
                    s.play_index_in(0, false, cx);
                } else {
                    s.select_stage_scene(preview_style, cx);
                    s.preview_lyrics(track, window, cx);
                }
            }
            s.search_input.update(cx, |input, _| {
                input.bind_change(app, |this, text, _window, cx| {
                    this.search = text.to_string();
                    this.search_changed(cx);
                });
            });
        });
    });
}

#[cfg(all(windows, test))]
#[test]
fn nebbia_audition_uses_rainy_night_and_preserves_existing_previews() {
    use lyric_backdrop::StageBackdropMode;
    use lyrics_page::LyricStyle;

    let parse = |id: &str| audition_style(&["--preview-style".into(), id.into()]);
    let relief = parse("doom");
    assert_eq!(relief.id(), "doom");
    assert_eq!(relief.paired_backdrop().id(), "relief");
    assert!(relief.hides_side_cover() && !relief.is_scrolling());
    let rain = parse("nebbia");
    assert_eq!(rain, LyricStyle::Nebbia);
    assert_eq!(rain.paired_backdrop(), StageBackdropMode::NebbiaNight);
    for style in LyricStyle::CURATED.into_iter().filter(|s| s.has_performance()) {
        assert_eq!(parse(style.id()), style);
    }
    assert_eq!(parse("scroll"), LyricStyle::Monet);
    assert_eq!(parse("unknown"), LyricStyle::Monet);
    assert_eq!(audition_style(&[]), LyricStyle::Monet);
}
