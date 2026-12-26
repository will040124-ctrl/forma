//! Opt-in integration capture. Run filtered to this test on Windows with
//! FORMA_UI_FRAMES set to an output directory. Never opens user music.
use super::*;
use forma_ui::SurfaceMaterial;
mod audition;
pub(crate) mod writing;
mod performance;
mod spatial;
mod atlas_preview;
mod rooms;
mod edition;
mod recordings;
mod downloads;
mod controls;
mod coverage;
use crate::lyrics_page::{LoadedLine, LoadedLyrics, LyricStage, LyricStyle};
use gpui::{Bounds, WindowBounds, WindowOptions, point, size};

pub(crate) fn demo_track() -> forma_library::Track {
    forma_library::Track {
        path: PathBuf::from("fixture.flac"),
        title: "风把整座城市吹亮".into(),
        artist: "Forma".into(),
        album: "夜風".into(),
        online_album_id: None,
        album_artist: None,
        published: None,
        track_no: 1,
        disc_no: 1,
        genre: None,
        cue_start: None,
        cue_end: None,
        rg_track_gain: None,
        rg_track_peak: None,
        rg_album_gain: None,
        rg_album_peak: None,
        dr: None,
        duration: 188.,
        spec: forma_audio::AudioSpec {
            sample_rate: 96_000,
            channels: 2,
            bit_depth: 24,
            codec: "FLAC".into(),
        },
        lossless: true,
        cover: None,
    }
}

#[test]
#[ignore = "needs a Windows GPU and a dedicated process"]
fn render_player_shell() {
    let tmp = tempfile::tempdir().unwrap();
    let out = std::env::var_os("FORMA_UI_FRAMES")
        .map(PathBuf::from)
        .unwrap_or_else(|| tmp.path().to_owned());
    std::fs::create_dir_all(&out).unwrap();
    gpui_platform::application().run(move |cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(0.), px(0.)),
                size: size(px(1180.), px(720.)),
            })),
            titlebar: Some(gpui::TitlebarOptions {
                appears_transparent: true,
                ..Default::default()
            }),
            show: false,
            focus: false,
            ..Default::default()
        };
        let window = cx
            .open_window(options, |_, cx| {
                cx.new(|cx| AppState::new(cx, tmp.path().to_owned()))
            })
            .unwrap();
        let any: gpui::AnyWindowHandle = window.into();
        let draw = |cx: &mut gpui::App, label: &str| {
            // Advance the spatial transitions deterministically. The backdrop
            // worker may complete after layout, so drain it before reading back.
            for frame in 0..80 {
                let ready = window
                    .update(cx, |s, win, cx| {
                        s.hub_tick(1. / 60., cx);
                        s.immersive.tick(1. / 60., s.reduced);
                        s.lyrics_mix.step(1. / 60.);
                        s.stage_backdrop.poll_worker(std::time::Instant::now(), win);
                        s.stage_backdrop.step_transition(1. / 60., s.reduced, win);
                        win.refresh();
                        !s.stage_backdrop.has_inflight_work()
                    })
                    .unwrap();
                if !ready || frame == 0 || frame % 12 == 0 {
                    any.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
                }
            }
            if matches!(label, "monet" | "roma" | "album-color") {
                let start = std::time::Instant::now();
                loop {
                    let pending = window
                        .update(cx, |s, w, _| {
                            s.stage_backdrop.poll_worker(std::time::Instant::now(), w);
                            s.stage_backdrop.step_transition(1. / 60., false, w);
                            w.refresh();
                            s.stage_backdrop.has_inflight_work()
                        })
                        .unwrap();
                    any.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
                    if !pending {
                        break;
                    }
                    assert!(
                        start.elapsed() < std::time::Duration::from_secs(8),
                        "No stage texture for {label}"
                    );
                    std::thread::sleep(std::time::Duration::from_millis(6));
                }
            }
            if label == "handwriting" || label == "handwriting-restored" {
                let start = std::time::Instant::now();
                loop {
                    let ready = window
                        .update(cx, |s, w, _| {
                            s.stage_backdrop.poll_worker(std::time::Instant::now(), w);
                            s.stage_backdrop.step_transition(1. / 60., false, w);
                            s.stage_backdrop
                                .ink_coverage(s.lyric.as_ref().unwrap(), s.lyric_time(), true).lead
                                && s.stage_backdrop.frame().is_some()
                        })
                        .unwrap();
                    if ready {
                        break;
                    }
                    assert!(
                        start.elapsed() < std::time::Duration::from_secs(8),
                        "No current Nebbia GPU frame"
                    );
                    std::thread::sleep(std::time::Duration::from_millis(8));
                    any.update(cx, |_, w, cx| {
                        w.refresh();
                        w.draw(cx).clear(cx);
                        // A hidden test window builds a scene without presenting it.
                        // Execute the D3D passes and poll the delayed glass feed.
                        w.render_to_image().unwrap();
                    })
                    .unwrap();
                }
                println!(
                    "handwriting first frame after an additional {:?}",
                    start.elapsed()
                );
            }
            let img = any
                .update(cx, |_, w, cx| {
                    w.draw(cx).clear(cx);
                    w.render_to_image().unwrap()
                })
                .unwrap();
            assert!(img.width() >= 640 && img.height() >= 380);
            println!("{} {}x{}", label, img.width(), img.height());
            img.save(out.join(format!("{label}.png"))).unwrap();
        };
        window
            .update(cx, |s, _, _| {
                crate::lyric_ink::strokes::warm_strokes();
                s.scan_rx = None;
                s.preview_queue_store(tmp.path());
                s.tracks = vec![demo_track()];
                s.selected = Some(0);
                s.rebuild_local_shelves();
                s.lyric = Some(LyricStage::new(LoadedLyrics {
                    word_timed: false,
                    lines: vec![LoadedLine {
                        start: -2.25,
                        end: 0.94,
                        text: "风把整座城市吹亮".into(),
                        translation: Some("風が街を照らす".into()),
                        ..Default::default()
                    }],
                }));
                s.reduced = true;
            })
            .unwrap();
        any.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
        window
            .update(cx, |s, _, cx| s.open_canvas_page(1, cx))
            .unwrap();
        draw(cx, "collection");
        window.update(cx, |s, win, cx| {
            s.open_listening_tools(win, cx);
        }).unwrap();
        draw(cx, "listening");
        window.update(cx, |s, _, cx| {
            use crate::state::listening_tools::StopAt;
            s.set_stop_at(Some(StopAt::Deadline(std::time::Instant::now() + std::time::Duration::from_secs(1800))), cx);
        }).unwrap();
        draw(cx, "timer");
        window.update(cx, |s, _, cx| s.set_stop_at(None, cx)).unwrap();
        window.update(cx, |s, _, cx| {
            s.close_control_center(cx);
            s.collection_view = CollectionView::SmartPlaylists;
            cx.notify();
        }).unwrap();
        draw(cx, "smart");
        window.update(cx, |s, _, cx| {
            s.collection_view = CollectionView::Albums;
            s.queue_track(QueueTrack::Local(s.tracks[0].path.clone(), None), crate::state::QueuePlacement::Next, cx);
            s.open_canvas_page(0, cx);
        }).unwrap();
        draw(cx, "pending");
        window.update(cx, |s, _, cx| {
            s.show_history(true, cx);
            s.open_canvas_page(0, cx);
        }).unwrap();
        draw(cx, "history");
        window.update(cx, |s, _, cx| {
            s.show_history(false, cx);
            s.open_canvas_page(1, cx);
        }).unwrap();
        window
            .update(cx, |s, _, cx| {
                assert!(s.tracks[0].spec.codec == "FLAC");
                s.theme_light = false;
                s.quality_filter = QualityFilter::HiRes;
                s.codec_filter = Some("FLAC".to_owned());
                s.rate_filter = Some(96_000);
                cx.notify();
            })
            .unwrap();
        draw(cx, "collection-dark");
        window
            .update(cx, |s, _, cx| {
                s.theme_light = true;
                s.select_stage_scene(LyricStyle::Monet, cx);
                s.show_player_face(true, cx);
            })
            .unwrap();
        draw(cx, "card");
        window.update(cx, |s, _, cx| s.select_stage_scene(LyricStyle::Doom, cx)).unwrap();
        draw(cx, "doom-card-start");
        window.update(cx, |s, _, cx| {
            assert!(s.stage_backdrop.relief_ready());
            cx.notify();
        }).unwrap();
        draw(cx, "doom-card");
        window.update(cx, |s, _, cx| s.select_stage_scene(LyricStyle::Monet, cx)).unwrap();
        draw(cx, "card-restored");
        window.update(cx, |s, _, _| assert!(!s.stage_backdrop.relief_ready())).unwrap();
        window.update(cx, |s, win, cx| {
            s.show_player_face(false, cx);
            s.set_immersive(true, win, cx);
            s.toggle_scene_picker(win, cx);
            s.choose_lyric_scene(LyricStyle::Mad, win, cx);
            assert!(s.lyrics_view && s.immersive.enabled && !s.immersive.sheet_open);
            s.set_immersive(false, win, cx);
            assert!(!s.lyrics_view && !s.immersive.sheet_open);
            s.choose_lyric_scene(LyricStyle::Monet, win, cx);
            assert!(s.player_showing_lyrics());
        }).unwrap();
        window
            .update(cx, |s, w, cx| s.toggle_scene_picker(w, cx))
            .unwrap();
        draw(cx, "picker-light");
        window
            .update(cx, |s, w, cx| s.toggle_scene_picker(w, cx))
            .unwrap();
        window
            .update(cx, |s, win, cx| {
                s.select_stage_scene(LyricStyle::Album, cx);
                s.set_immersive(true, win, cx);
                s.toggle_scene_picker(win, cx);
            })
            .unwrap();
        draw(cx, "picker");
        window.update(cx, |s, _, cx| {
            s.lyric_sources.key = Some(crate::lyric_sources::TrackKey::local(&s.tracks[0].path));
            s.lyric_sources.ready = true;
            s.lyric_sources.local = true;
            s.lyric_sources.preferences.choose_scene(None, Some(crate::state::track_visual::SavedScene::new(
                s.lyric_style, s.stage_backdrop_mode, s.stage_song_id())));
            s.apply_track_visual();
            cx.notify();
        }).unwrap();
        draw(cx, "pinned");
        window.update(cx, |s, _, _| {
            s.lyric_sources.preferences.choose_scene(None, None);
            s.apply_track_visual();
        }).unwrap();
        window
            .update(cx, |s, win, cx| {
                s.toggle_scene_picker(win, cx);
                s.reduced = false;
                s.select_stage_scene(LyricStyle::Monet, cx);
            })
            .unwrap();
        draw(cx, "stage");
        for scene in [LyricStyle::Roma, LyricStyle::Monet, LyricStyle::Album, LyricStyle::Mad] {
            window
                .update(cx, |s, _, cx| s.select_stage_scene(scene, cx))
                .unwrap();
            draw(cx, scene.id());
        }
        window.update(cx, |s, w, cx| {
            s.reduced = true;
            s.lyric_sources.key = Some(crate::lyric_sources::TrackKey::local(&s.tracks[0].path));
            s.toggle_scene_picker(w, cx);
        }).unwrap();
        draw(cx, "mad-elements");
        window.update(cx, |s, _, cx| s.select_stage_scene(LyricStyle::Coast, cx)).unwrap();
        draw(cx, "coast-picker");
        window.update(cx, |s, w, cx| {
            s.toggle_scene_picker(w, cx);
            s.reduced = false;
        }).unwrap();
        window
            .update(cx, |s, _, cx| {
                s.lyric = None;
                s.lyrics_pending = false;
                assert!(s.instrumental_active());
                cx.notify();
            })
            .unwrap();
        draw(cx, "instrumental");
        window
            .update(cx, |s, _, cx| {
                s.lyric = Some(LyricStage::new(LoadedLyrics {
                    lines: vec![LoadedLine {
                        start: -4.8,
                        end: 0.02,
                        text: "FM 打开收音机".into(),
                        ..Default::default()
                    }],
                    word_timed: false,
                }));
                s.select_stage_scene(LyricStyle::Nebbia, cx);
                assert!(
                    !s.stage_backdrop
                        .ink_coverage(s.lyric.as_ref().unwrap(), s.lyric_time(), true).lead
                );
            })
            .unwrap();
        any.update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            let first = w.render_to_image().unwrap();
            first.save(out.join("first-ink.png")).unwrap();
            let pixel = first.get_pixel(first.width() / 10, first.height() / 10);
            assert!(
                pixel.0[..3].iter().all(|&v| v < 160),
                "Light paper leaked under the white Nebbia toolbar: {pixel:?}"
            );
        })
        .unwrap();
        draw(cx, "handwriting");
        window.update(cx, |s, w, _| {
            s.set_backdrop_visibility(false, w);
            w.refresh();
        }).unwrap();
        any.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
        window.update(cx, |s, w, _| {
            s.stage_backdrop.poll_worker(std::time::Instant::now(), w);
            assert!(s.stage_backdrop.frame().is_none());
            assert!(s.stage_backdrop.render_cached_layer(px(0.)).is_none());
            s.set_backdrop_visibility(true, w);
            w.refresh();
        }).unwrap();
        draw(cx, "handwriting-restored");
        #[cfg(windows)]
        window.update(cx, |s, _, _| {
            let direct = std::env::var_os("FORMA_RAIN_READBACK").is_none()
                && std::env::var_os("FORMA_CPU_MATERIAL").is_none();
            assert_eq!(s.stage_backdrop.presented_native_rain(), direct);
            assert!(s.stage_backdrop.frame().is_some(), "missing glass feed");
        }).unwrap();
        window
            .update(cx, |s, w, _| s.stage_backdrop.clear(w))
            .unwrap();
        cx.quit();
    });
}

#[cfg(windows)]
#[test]
#[ignore = "needs Windows and a dedicated process"]
fn render_desktop_controls() {
    let tmp = tempfile::tempdir().unwrap();
    let out = std::env::var_os("FORMA_UI_FRAMES")
        .map(PathBuf::from)
        .unwrap_or_else(|| tmp.path().to_owned());
    std::fs::create_dir_all(&out).unwrap();
    gpui_platform::application().run(move |cx| {
        let main = cx.open_window(WindowOptions {
            show: false, focus: false, ..Default::default()
        }, |_, cx| cx.new(|cx| AppState::new(cx, tmp.path().to_owned()))).unwrap();
        let crate::win_shell::WinShellStartup::Primary(mut shell) =
            crate::win_shell::WinShell::start(false).unwrap()
        else { panic!("expected an isolated shell") };
        let mut events = shell.take_events().unwrap();
        assert!(matches!(crate::win_shell::WinShell::start(false).unwrap(),
            crate::win_shell::WinShellStartup::ActivatedExisting));
        assert!(matches!(events.try_recv(), Ok(crate::win_shell::ShellEvent::ShowMain)));
        crate::desktop::attach(main, Ok(shell), cx);
        main.update(cx, |s, win, cx| {
            s.scan_rx = None;
            s.tracks = vec![demo_track()];
            s.selected = Some(0);
            s.reduced = true;
            // Hidden windows start with a 1x1 swapchain until their first WM_SIZE.
            win.resize(size(px(1080.), px(640.)));
            crate::desktop::open_settings(cx);
        }).unwrap();
        crate::desktop::capture_surfaces(cx, out);
    });
}

#[test]
#[ignore = "needs Windows, a dedicated process and a native GPUI renderer"]
fn mini_reuses_main_window() {
    let dir = tempfile::tempdir().unwrap();
    let passed = std::rc::Rc::new(std::cell::Cell::new(false));
    let done = passed.clone();
    gpui_platform::application().run(move |cx| {
        let main = cx
            .open_window(
                WindowOptions {
                    show: false,
                    focus: false,
                    window_min_size: Some(size(px(640.), px(420.))),
                    titlebar: Some(gpui::TitlebarOptions {
                        appears_transparent: true,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                |_, cx| cx.new(|cx| AppState::new(cx, dir.path().to_owned())),
            )
            .unwrap();
        crate::desktop::attach(main, Err("test".into()), cx);
        let initial = main
            .update(cx, |s, w, cx| {
                s.scan_rx = None;
                s.netease = None;
                s.reduced = true;
                s.open_canvas_page(1, cx);
                let before = w.viewport_size();
                crate::desktop::toggle_mini(w, cx);
                before
            })
            .unwrap();
        cx.spawn(async move |cx| {
            let _dir = dir;
            let any: gpui::AnyWindowHandle = main.into();
            for compact in [true, false] {
                for _ in 0..5 {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(20))
                        .await;
                    any.update(cx, |_, w, cx| {
                        w.refresh();
                        w.draw(cx).clear(cx)
                    })
                    .unwrap();
                }
                let (count, viewport) = main
                    .update(cx, |s, w, cx| {
                        println!(
                            "compact={compact} windows={} viewport={:?}",
                            cx.windows().len(),
                            w.viewport_size()
                        );
                        assert_eq!(s.hub_page_target, Some(1));
                        assert_eq!(w.viewport_size(), initial, "render surface changed during handoff");
                        let region = crate::win_shell::visible_region(w);
                        assert_eq!(region.is_some(), compact);
                        let visible = region.map(|r| size(
                            px((r.right-r.left) as f32 / w.scale_factor()),
                            px((r.bottom-r.top) as f32 / w.scale_factor()),
                        )).unwrap_or(initial);
                        (cx.windows().len(), visible)
                    })
                    .unwrap();
                assert_eq!(count, 1, "the main window should become the mini player");
                let expected = if compact {
                    size(px(384.), px(150.))
                } else {
                    initial
                };
                assert!(
                    (f32::from(viewport.width - expected.width)).abs() <= 1.
                        && (f32::from(viewport.height - expected.height)).abs() <= 1.
                );
                if compact {
                    main.update(cx, |_, w, cx| crate::desktop::toggle_mini(w, cx))
                        .unwrap();
                }
            }
            done.set(true);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(passed.get());
}
