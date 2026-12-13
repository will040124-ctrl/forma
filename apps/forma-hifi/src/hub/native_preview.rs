//! Opt-in integration capture. Run filtered to this test on Windows with
//! FORMA_UI_FRAMES set to an output directory. Never opens user music.
use super::*;
mod audition;
use crate::lyrics_page::{LoadedLine, LoadedLyrics, LyricStage, LyricStyle};
use gpui::{Bounds, WindowBounds, WindowOptions, point, size};

fn demo_track() -> forma_library::Track {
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
            if label == "handwriting" {
                let start = std::time::Instant::now();
                loop {
                    let ready = window
                        .update(cx, |s, w, _| {
                            s.stage_backdrop.poll_worker(std::time::Instant::now(), w);
                            s.stage_backdrop.step_transition(1. / 60., false, w);
                            s.stage_backdrop
                                .ink_ready(&s.lyric.as_ref().unwrap().lyrics, s.lyric_time())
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
                        w.draw(cx).clear(cx)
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
                crate::nebbia_ink::warm_strokes();
                s.scan_rx = None;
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
                        .ink_ready(&s.lyric.as_ref().unwrap().lyrics, s.lyric_time())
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
        window
            .update(cx, |s, w, _| s.stage_backdrop.clear(w))
            .unwrap();
        cx.quit();
    });
}
