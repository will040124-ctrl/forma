//! Cross-panel check using the isolated local catalogue, including real
//! metadata, lyrics, cover decoding and keyboard dispatch. No desktop input.
use super::*;
use crate::lyric_sources::{LyricQuery, TrackKey};
use std::time::{Duration, Instant};

#[test]
#[ignore = "Windows GPUI, isolated FLAC and in-memory output"]
fn render_output_options() {
    let out = PathBuf::from(std::env::var_os("FORMA_UI_FRAMES").unwrap());
    let sample = PathBuf::from(std::env::var_os("FORMA_REEL_SAMPLE").unwrap());
    let done = Rc::new(Cell::new(false));
    let finish = done.clone();
    gpui_platform::application().run(move |cx| {
        let root = tempfile::tempdir().unwrap();
        assert!(crate::state::app_profile_dir().is_none());
        let win = cx.open_window(WindowOptions {
            show: false, focus: false, titlebar: None, ..Default::default()
        }, |_, cx| cx.new(|cx| AppState::new(cx, root.path().to_owned()))).unwrap();
        let any: gpui::AnyWindowHandle = win.into();
        win.update(cx, |s, _, cx| {
            s.engine = forma_audio::Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
            s.preview_queue_store(root.path());
            s.scan_rx = None;
            s.tracks = vec![forma_library::read_track(&sample).unwrap()];
            s.selected = Some(0);
            s.rebuild_local_shelves();
            s.reduced = true;
            s.output_list_loading = true;
            s.open_canvas_page(3, cx);
            s.output_list_loading = false;
            s.settings_section = 0;
            s.output_list = Some(forma_audio::OutputDeviceList {
                devices: vec![forma_audio::OutputDevice {id: "usb".into(), name: "USB DAC".into()}],
                default_id: Some("usb".into()),
            });
            s.engine.command(forma_audio::Command::LoadPaused { path: sample, position: 1.234 });
        }).unwrap();
        cx.spawn(async move |cx| {
            let _root = root;
            for (label, width, height, strict) in [
                ("shared", 1120., 700., false), ("shared-narrow", 640., 420., false),
                ("strict-narrow", 640., 420., true), ("strict", 1120., 700., true),
                ("strict-wide", 1480., 800., true),
            ] {
                win.update(cx, |s, w, cx| {
                    w.resize(size(px(width), px(height)));
                    s.theme_light = width > 700.;
                    s.audio_output.mode = if strict { forma_audio::OutputMode::Exclusive } else { forma_audio::OutputMode::Shared };
                    s.audio_output.strict_exclusive = strict;
                    s.audio_output.app_resample = true;
                    s.engine.configure_output(s.audio_output.clone());
                    if strict { s.engine.command(forma_audio::Command::Resume); }
                    cx.notify();
                }).unwrap();
                cx.background_executor().timer(Duration::from_millis(550)).await;
                any.update(cx, |_, w, cx| {
                    for _ in 0..4 {
                        w.refresh();
                        w.draw(cx).clear(cx);
                    }
                    w.render_to_image().unwrap().save(out.join(format!("{label}.png"))).unwrap();
                }).unwrap();
                win.update(cx, |s, _, _| {
                    let state = s.engine.snapshot();
                    assert!(!state.playing && !state.output_open);
                    assert_eq!(state.position, 1.234);
                    assert_eq!(state.output_error.as_deref(), strict.then_some(forma_audio::sink::STRICT_OUTPUT_ERROR));
                }).unwrap();
            }
            // Exercise the same focus handle on either side of the old
            // sidebar breakpoint. A real key must never seek the song here.
            for (width, height, reduced) in [(1480., 800., false), (640., 420., true)] {
                win.update(cx, |s, w, cx| {
                    w.resize(size(px(width), px(height)));
                    s.reduced = reduced;
                    s.focus.get("prefs.nav", cx).focus(w, cx);
                }).unwrap();
                cx.background_executor().timer(Duration::from_millis(170)).await;
                any.update(cx, |_, w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx);
                }).unwrap();
                let y = win.update(cx, |s, _, _| {
                    let scroll = s.settings_scroll();
                    let y = (-scroll.max_offset().y).max(px(-78.));
                    scroll.set_offset(point(px(0.), y));
                    y
                }).unwrap();
                for (key, expected) in [
                    ("right", 1), ("right", 2), ("right", 3), ("right", 4),
                    ("right", 5), ("right", 6), ("left", 5), ("end", 6),
                    ("home", 0), ("end", 6), ("right", 0),
                ] {
                    any.update(cx, |_, w, cx| {
                        w.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx);
                        w.refresh();
                        w.draw(cx).clear(cx);
                    }).unwrap();
                    win.update(cx, |s, w, cx| {
                        assert_eq!(s.settings_section, expected, "{key} at {width}");
                        assert!(s.focus.get("prefs.nav", cx).is_focused(w));
                        assert_eq!(s.engine.snapshot().position, 1.234);
                        if expected == 0 {
                            assert_eq!(s.settings_scroll().offset().y, y);
                        }
                    }).unwrap();
                }
                win.update(cx, |s, w, cx| {
                    s.pick_preference(1, cx);
                    s.set_dsp(forma_audio::DspConfig::preset_flat(), cx);
                    s.focus.get("hub.dsp.fader.4", cx).focus(w, cx);
                }).unwrap();
                // A hidden window has no compositor clock. Draw the first
                // changed frame before measuring the indicator's travel.
                for _ in 0..if reduced { 1 } else { 24 } {
                    any.update(cx, |_, w, cx| {
                        w.refresh();
                        w.draw(cx).clear(cx);
                    }).unwrap();
                    cx.background_executor().timer(Duration::from_millis(16)).await;
                }
                any.update(cx, |_, w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx);
                    w.render_to_image().unwrap().save(out.join(format!("eq-{width}.png"))).unwrap();
                }).unwrap();
                for (key, gain) in [
                    ("up", 0.5), ("shift-up", 2.5), ("right", 3.), ("left", 2.5),
                    ("end", 12.), ("up", 12.), ("home", -12.), ("down", -12.), ("0", 0.),
                ] {
                    any.update(cx, |_, w, cx| {
                        w.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx);
                        w.refresh();
                        w.draw(cx).clear(cx);
                    }).unwrap();
                    win.update(cx, |s, w, cx| {
                        assert_eq!(s.dsp.bands[4].gain_db, gain, "{key} at {width}");
                        assert_eq!(s.eq_visual_gains[4].value(), gain);
                        assert!(s.focus.get("hub.dsp.fader.4", cx).is_focused(w));
                        assert_eq!(s.settings_section, 1);
                        assert_eq!(s.engine.snapshot().position, 1.234);
                    }).unwrap();
                }
                win.update(cx, |s, _, cx| s.pick_preference(2, cx)).unwrap();
                let capture = |cx: &mut gpui::AsyncApp, label: &str| {
                    any.update(cx, |_, w, cx| {
                        w.refresh();
                        w.draw(cx).clear(cx);
                        let image = w.render_to_image().unwrap();
                        image.save(out.join(format!("prefs-{label}-{width}.png"))).unwrap();
                        image
                    }).unwrap()
                };
                let first = capture(cx, "enter");
                cx.background_executor().timer(Duration::from_millis(340)).await;
                let settled = capture(cx, "appearance");
                if !reduced && !cx.update(|cx| cx.reduce_motion()) {
                    // Measure the settings body, excluding nav, clock and transport.
                    let delta = first.rows().zip(settled.rows()).skip(200).take(380)
                        .flat_map(|(a,b)| a.zip(b)).filter(|(a,b)| a != b).count();
                    assert!(delta > 500, "settings section did not animate");
                }
                win.update(cx, |s, _, cx| {
                    let target = s.settings_surface;
                    let mat = crate::surface_preferences::MATERIALS.into_iter().find(|m| *m != s.surfaces.get(target)).unwrap();
                    s.surfaces.set(target, mat);
                    cx.notify();
                }).unwrap();
                capture(cx, "select");
                cx.background_executor().timer(Duration::from_millis(85)).await;
                capture(cx, "material");
                win.update(cx, |s, _, cx| s.pick_preference(0, cx)).unwrap();
            }
            finish.set(true);
            cx.update(|cx| cx.quit());
        }).detach();
    });
    assert!(done.get());
}

/// Standalone native settings capture. Run with FORMA_UI_FRAMES in its
/// own filtered test process. No catalogue, platform login or LX file needed.
#[test]
#[ignore = "requires the Windows renderer and FORMA_UI_FRAMES"]
fn render_music_sources() {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::{
        Foundation::{HWND, RECT},
        UI::WindowsAndMessaging::*,
    };

    let out = PathBuf::from(std::env::var_os("FORMA_UI_FRAMES").unwrap());
    std::fs::create_dir_all(&out).unwrap();
    let done = Rc::new(Cell::new(false));
    let finish = done.clone();
    gpui_platform::application().run(move |cx| {
        let root = tempfile::tempdir().unwrap();
        assert!(crate::state::app_profile_dir().is_none());
        let win = cx
            .open_window(
                WindowOptions {
                    show: false,
                    focus: false,
                    titlebar: None,
                    ..Default::default()
                },
                |_, cx| cx.new(|cx| AppState::new(cx, root.path().to_owned())),
            )
            .unwrap();
        let any: gpui::AnyWindowHandle = win.into();
        win.update(cx, |s, _, cx| {
            assert!(s.netease.is_none());
            s.engine = forma_audio::Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
            s.preview_queue_store(root.path());
            s.reduced = true;
            s.output_list_loading = true;
            s.open_canvas_page(3, cx);
            s.output_list_loading = false;
            s.settings_section = 5;
            cx.notify();
        })
        .unwrap();
        cx.spawn(async move |cx| {
            let _root = root;
            for (label, width, height, multiple) in [
                ("MusicSources", 1920, 1080, false),
                ("MusicSources-added", 1920, 1080, true),
                ("MusicSources-small", 840, 600, false),
                ("MusicSources-added-small", 840, 600, true),
            ] {
                // Hidden windows defer placement. Set the physical client
                // size before drawing so Windows DPI scaling is accounted for.
                let hwnd = any
                    .update(cx, |_, w, _| {
                        let raw = HasWindowHandle::window_handle(w).unwrap();
                        let RawWindowHandle::Win32(raw) = raw.as_raw() else {
                            unreachable!()
                        };
                        raw.hwnd.get()
                    })
                    .unwrap();
                let (mut outer, mut client) = (RECT::default(), RECT::default());
                // SAFETY: the hidden GPUI window is owned by this test and
                // remains alive on this thread for the whole capture loop.
                unsafe {
                    let native = HWND(hwnd as *mut _);
                    GetWindowRect(native, &mut outer).unwrap();
                    GetClientRect(native, &mut client).unwrap();
                    SetWindowPos(
                        native,
                        None,
                        0,
                        0,
                        width + outer.right - outer.left - client.right,
                        height + outer.bottom - outer.top - client.bottom,
                        SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                    )
                    .unwrap();
                }
                win.update(cx, |s, w, cx| {
                    w.bounds_changed(cx);
                    s.theme_light = width >= 1280;
                    // Populate only in-memory display state. User-facing
                    // activation handlers would request a real QR session.
                    s.sources = Default::default();
                    if multiple {
                        for id in ["kugou", "bodian", "qishui", "qq"] {
                            assert!(s.sources.selection.select(id));
                        }
                        s.sources
                            .plugins
                            .plugins
                            .push(crate::source_plugins::Plugin {
                                id: "offline-fixture".into(),
                                name: "本地试听".into(),
                                enabled: false,
                                detail: "1.0 · 网易云 / QQ 音乐".into(),
                            });
                    }
                    s.login_status = format!("{} · 未登录", s.sources.name());
                    cx.notify();
                })
                .unwrap();
                for _ in 0..5 {
                    cx.background_executor()
                        .timer(Duration::from_millis(42))
                        .await;
                    win.update(cx, |s, _, cx| {
                        assert!(s.netease.is_none());
                        assert_eq!(s.settings_section, 5);
                        for _ in 0..24 {
                            s.hub_tick(1. / 60., cx);
                        }
                    })
                    .unwrap();
                    any.update(cx, |_, w, cx| {
                        w.refresh();
                        w.draw(cx).clear(cx);
                    })
                    .unwrap();
                }
                any.update(cx, |_, w, _| {
                    let img = w.render_to_image().unwrap();
                    println!(
                        "{label} {} × {} {:?}",
                        img.width(),
                        img.height(),
                        w.viewport_size()
                    );
                    assert_eq!((img.width(), img.height()), (width as u32, height as u32));
                    img.save(out.join(format!("{label}.png"))).unwrap();
                })
                .unwrap();
            }
            finish.set(true);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(done.get());
}

#[test]
#[ignore = "requires a Windows renderer and the v0.5 demo files"]
fn render_private_space() {
    let root = PathBuf::from(std::env::var_os("FORMA_ATLAS_DEMOS").unwrap());
    let out = PathBuf::from(std::env::var_os("FORMA_UI_FRAMES").unwrap());
    std::fs::create_dir_all(&out).unwrap();
    let done = Rc::new(Cell::new(false));
    let finish = done.clone();
    gpui_platform::application().run(move |cx| {
        let tmp = tempfile::tempdir().unwrap();
        let opts = WindowOptions {
            show: false,
            focus: false,
            titlebar: Some(gpui::TitlebarOptions {
                appears_transparent: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        let win = cx
            .open_window(opts, |_, cx| cx.new(|cx| AppState::new(cx, root.clone())))
            .unwrap();
        let any: gpui::AnyWindowHandle = win.into();
        win.update(cx, |s, w, cx| {
            w.resize(size(px(1160.), px(736.)));
            s.netease = None;
            s.reduced = true;
            s.engine = forma_audio::Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
            s.preview_queue_store(tmp.path());
            s.theme_light = true;
            s.hub_focus.focus(w, cx);
            let app = cx.entity();
            s.search_input.update(cx, |input, _| {
                input.bind_change(app, |this, text, _window, cx| {
                    this.search = text.to_string();
                    this.search_changed(cx);
                });
            });
        })
        .unwrap();
        cx.spawn(async move |cx| {
            let _tmp = tmp;
            let start = Instant::now();
            let paint = |cx: &mut gpui::AsyncApp| {
                any.update(cx, |_, w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx);
                })
                .unwrap();
            };
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
                paint(cx);
                if win
                    .update(cx, |s, _, cx| {
                        if s.scan_rx.is_some() {
                            return false;
                        }
                        if s.sonic.pending() == 0 && s.sonic.indices().is_empty() {
                            s.prepare_atlas(cx);
                        }
                        s.sonic.pending() == 0 && s.sonic.indices().len() == s.tracks.len()
                    })
                    .unwrap()
                {
                    break;
                }
                assert!(start.elapsed() < Duration::from_secs(45));
            }
            win.update(cx, |s, _, cx| {
                let i = s
                    .tracks
                    .iter()
                    .position(|t| t.path.ends_with("SeaWind.flac"))
                    .unwrap();
                s.selected = Some(i);
                let track = &s.tracks[i];
                let l =
                    crate::lyric_sources::import_file(&track.path.with_extension("ttml")).unwrap();
                s.lyric_sources.local = true;
                s.lyric_sources.key = Some(TrackKey::local(&track.path));
                s.lyric_sources.ready = true;
                s.lyric_sources.automatic = Some(l.lyrics);
                s.lyric_sources.query = Some(LyricQuery {
                    title: track.title.clone(),
                    artist: track.artist.clone(),
                    duration: track.duration,
                });
                s.update_lyric_stage();
                assert!(!s.lyric.as_ref().unwrap().lyrics.lines.is_empty());
                s.hub_focus_pending = true;
                cx.notify();
            })
            .unwrap();
            let key = |cx: &mut gpui::AsyncApp, k: &'static str| {
                any.update(cx, |_, w, cx| {
                    w.dispatch_keystroke(gpui::Keystroke::parse(k).unwrap(), cx);
                })
                .unwrap();
                paint(cx);
            };
            for (label, page) in [
                ("Home", None),
                ("Library", Some(1)),
                ("Recommendations", Some(RECOMMENDATIONS)),
                ("Queue", Some(0)),
                ("Player", Some(2)),
                ("Lyrics", None),
                ("Control", None),
                ("Clips", None),
                ("Clips-small", None),
                ("Clips-lines-small", None),
                ("Saved", None),
                ("Workshop", None),
                ("Workshop-small", None),
                ("Direction", None),
                ("Compare", None),
                ("Export", None),
                ("Commands", None),
                ("Output", Some(3)),
                ("DSP", None),
                ("Materials", None),
                ("Scenes", None),
                ("Sources", None),
                ("Output-small", None),
                ("DSP-small", None),
                ("Materials-small", None),
                ("Scenes-small", None),
                ("Sources-small", None),
                ("Library-small", Some(1)),
                ("Recommendations-small", Some(RECOMMENDATIONS)),
                ("Player-small", Some(2)),
                ("Clip-search", None),
            ] {
                let narrow = label.ends_with("-small");
                win.update(cx, |s, w, cx| {
                    let (width, height) = if narrow { (640., 440.) } else { (1160., 736.) };
                    w.resize(size(px(width), px(height)));
                    s.theme_light = !narrow;
                    if let Some(page) = page {
                        s.open_canvas_page(page, cx);
                    }
                    match label {
                        "Lyrics" => s.show_player_face(true, cx),
                        "Control" => s.toggle_scene_picker(w, cx),
                        "Clips" => s.open_editor(false, w, cx),
                        "Clips-lines-small" => s.preview_clip_lines(),
                        "Saved" => s.preview_clip(cx),
                        "Workshop" => {
                            s.open_editor(true, w, cx);
                            s.preview_workshop_tab(0);
                        }
                        "Direction" => s.preview_workshop_tab(1),
                        "Compare" => s.preview_workshop_tab(2),
                        "Export" => s.preview_workshop_tab(3),
                        "Output" => s.close_search(cx),
                        "Output-small" => s.settings_section = 0,
                        "DSP" | "DSP-small" => s.settings_section = 1,
                        "Materials" | "Materials-small" => s.settings_section = 2,
                        "Scenes" | "Scenes-small" => s.settings_section = 3,
                        "Sources" | "Sources-small" => s.settings_section = 4,
                        _ => {}
                    }
                    cx.notify();
                })
                .unwrap();
                if label == "Commands" {
                    key(cx, "escape");
                    win.update(cx, |s, _, _| {
                        assert!(!s.editor.open && !s.immersive.sheet_open)
                    })
                    .unwrap();
                    key(cx, "ctrl-k");
                }
                if label == "Clip-search" {
                    key(cx, "ctrl-k");
                    win.update(cx, |s, w, cx| {
                        assert!(s.search_open);
                        s.search_scope = crate::state::SearchScope::All;
                        s.search = "第二遍副歌".into();
                        s.search_changed(cx);
                        let _ = s.tick(w, cx);
                        assert_eq!(s.search_clips.len(), 1);
                        assert!(!s.search_loading);
                        s.search.clear();
                        s.search_scope = crate::state::SearchScope::Clips;
                        s.search_changed(cx);
                    })
                    .unwrap();
                }
                for _ in 0..4 {
                    win.update(cx, |s, _, cx| {
                        for _ in 0..25 {
                            s.hub_tick(1. / 60., cx);
                            s.immersive.tick(1. / 60., true);
                        }
                    })
                    .unwrap();
                    paint(cx);
                    cx.background_executor()
                        .timer(Duration::from_millis(32))
                        .await;
                }
                any.update(cx, |_, w, _| {
                    let img = w.render_to_image().unwrap();
                    println!("{label} {} × {}", img.width(), img.height());
                    img.save(out.join(format!("{label}.png"))).unwrap();
                })
                .unwrap();
            }
            win.update(cx, |s, _, _| {
                assert_eq!(s.search_clips.len(), 1);
                assert_eq!(s.search_clips[0].1, "第二遍副歌");
            })
            .unwrap();
            key(cx, "down");
            key(cx, "enter");
            win.update(cx, |s, _, _| assert!(!s.search_open && !s.editor.open))
                .unwrap();
            finish.set(true);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(done.get());
}

/// A separate process keeps the native renderer isolated. Only copy known
/// fixtures to the scratch library. All playback goes to a null sink and
/// neither system device discovery nor the online worker is used.
#[test]
#[ignore = "requires a Windows renderer and the v0.5 demo files"]
fn render_hifi_workspace() {
    use crate::library_mgr::LibraryToolsTab;
    let demos = PathBuf::from(std::env::var_os("FORMA_ATLAS_DEMOS").unwrap());
    let out = PathBuf::from(std::env::var_os("FORMA_UI_FRAMES").unwrap());
    std::fs::create_dir_all(&out).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("试听曲库");
    std::fs::create_dir_all(&root).unwrap();
    for name in ["SeaWind", "FirstLight", "Break", "Roma", "Express"] {
        let file = format!("{name}.flac");
        std::fs::copy(demos.join(&file), root.join(&file)).unwrap();
    }
    // Include a second path for one recording so the A/B workflow opens on
    // a genuine duplicate candidate rather than the no-matches placeholder.
    std::fs::copy(root.join("SeaWind.flac"), root.join("SeaWind-B.flac")).unwrap();
    let done = Rc::new(Cell::new(false));
    let finish = done.clone();
    gpui_platform::application().run(move |cx| {
        let opts = WindowOptions {
            show: false,
            focus: false,
            titlebar: Some(gpui::TitlebarOptions {
                appears_transparent: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        let win = cx
            .open_window(opts, |_, cx| cx.new(|cx| AppState::new(cx, root.clone())))
            .unwrap();
        let any: gpui::AnyWindowHandle = win.into();
        win.update(cx, |s, w, cx| {
            w.resize(size(px(1160.), px(800.)));
            s.netease = None;
            s.reduced = true;
            s.engine = forma_audio::Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
            s.preview_queue_store(tmp.path());
            s.hub_focus.focus(w, cx);
            s.theme_light = true;
            s.output_list = Some(forma_audio::OutputDeviceList {
                devices: vec![
                    forma_audio::OutputDevice {
                        id: "test:speakers".into(),
                        name: "扬声器 (Realtek High Definition Audio)".into(),
                    },
                    forma_audio::OutputDevice {
                        id: "test:usb".into(),
                        name: "USB DAC".into(),
                    },
                ],
                default_id: Some("test:speakers".into()),
            });
            s.select_output_device(Some("test:usb".into()), cx);
            s.select_device_profile(1, cx);
            s.rename_device_profile("开放式耳机", cx);
            s.set_dsp(
                forma_audio::DspConfig {
                    crossfeed: forma_audio::CrossfeedMode::Default,
                    replay_gain: forma_audio::ReplayGainMode::Album,
                    ..forma_audio::DspConfig::preset_harman()
                },
                cx,
            );
            s.select_device_profile(2, cx);
            s.select_device_profile(1, cx);
            assert_eq!(s.active_device_profile(), "开放式耳机");
            assert_eq!(s.dsp.peq_preset_name, "Harman");
            s.toast = forma_ui::ToastState::new();
        })
        .unwrap();
        cx.spawn(async move |cx| {
            let _tmp = tmp;
            let start = Instant::now();
            let paint = |cx: &mut gpui::AsyncApp| {
                any.update(cx, |_, w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx);
                })
                .unwrap();
            };
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
                paint(cx);
                if win.update(cx, |s, _, _| s.scan_rx.is_none()).unwrap() {
                    break;
                }
                assert!(start.elapsed() < Duration::from_secs(30));
            }
            win.update(cx, |s, _, cx| {
                assert_eq!(s.tracks.len(), 6);
                s.selected = Some(
                    s.tracks
                        .iter()
                        .position(|t| t.path.ends_with("SeaWind.flac"))
                        .unwrap(),
                );
                s.refresh_duplicates(cx);
                assert!(!s.library_mgr.duplicates.is_empty());
            })
            .unwrap();
            for narrow in [false, true] {
                let (width, height) = if narrow { (660., 540.) } else { (1160., 800.) };
                for label in [
                    "Tuning",
                    "Profiles",
                    "Manager",
                    "Tag-editor",
                    "Duplicates",
                    "Versions",
                    "Albums",
                    "Album-editor",
                    "Maintenance",
                ] {
                    win.update(cx, |s, w, cx| {
                        assert!(!s.has_library_modal_open());
                        w.resize(size(px(width), px(height)));
                        s.theme_light = !narrow;
                        if matches!(label, "Profiles" | "Tuning") {
                            // Do not enumerate the user's real WASAPI endpoints.
                            s.output_list_loading = true;
                            s.open_canvas_page(3, cx);
                            s.output_list_loading = false;
                            if label == "Profiles" && narrow {
                                s.show_device_profiles(cx);
                            } else {
                                s.settings_section = usize::from(label == "Tuning");
                                s.settings_scroll().set_offset(Default::default());
                            }
                        } else {
                            s.open_canvas_page(1, cx);
                            match label {
                                "Manager" => s.open_library_tools(LibraryToolsTab::Folders, cx),
                                "Tag-editor" => s.open_tag_editor_for_track(s.selected.unwrap(), cx),
                                "Duplicates" => {
                                    s.open_library_tools(LibraryToolsTab::Duplicates, cx)
                                }
                                "Versions" => s.open_versions(cx),
                                "Albums" => s.open_album_info(cx),
                                "Album-editor" => s.edit_album_info(s.selected.unwrap(), cx),
                                "Maintenance" => s.open_maintenance(cx),
                                _ => unreachable!(),
                            }
                            assert!(s.has_library_modal_open(), "{label} did not open");
                        }
                        cx.notify();
                    })
                    .unwrap();
                    for pass in 0..4 {
                        win.update(cx, |s, _, cx| {
                            for _ in 0..25 {
                                s.hub_tick(1. / 60., cx);
                                s.immersive.tick(1. / 60., true);
                            }
                            if narrow && label == "Profiles" && pass == 3 {
                                let offset = f32::from(s.settings_scroll().offset().y);
                                let max = f32::from(s.settings_scroll().max_offset().y);
                                assert!(max < 1. || offset < -1., "profile card still offscreen: {offset}/{max}");
                            }
                        })
                        .unwrap();
                        paint(cx);
                        cx.background_executor()
                            .timer(Duration::from_millis(36))
                            .await;
                    }
                    any.update(cx, |_, w, _| {
                        let img = w.render_to_image().unwrap();
                        let suffix = if narrow { "-small" } else { "" };
                        println!("{label}{suffix} {} × {}", img.width(), img.height());
                        assert!(img.width() >= 480 && img.height() >= 320);
                        img.save(out.join(format!("HiFi-{label}{suffix}.png")))
                            .unwrap();
                    })
                    .unwrap();
                    win.update(cx, |s, _, cx| {
                        if s.has_library_modal_open() {
                            assert!(s.close_library_modals(cx));
                            assert!(!s.has_library_modal_open());
                        }
                    })
                    .unwrap();
                }
            }
            finish.set(true);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(done.get());
}
