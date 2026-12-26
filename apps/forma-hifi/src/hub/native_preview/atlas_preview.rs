//! Opt-in end-to-end preview. No user settings, physical output or network.
use super::*;
use std::time::{Duration, Instant};

#[test]
#[ignore = "needs Windows, native renderer and the v0.5 demo library"]
fn render_sonic_atlas() {
    let out = PathBuf::from(std::env::var_os("FORMA_UI_FRAMES").unwrap());
    let queue_tmp = tempfile::tempdir().unwrap();
    let demos = PathBuf::from(std::env::var_os("FORMA_ATLAS_DEMOS").unwrap());
    std::fs::create_dir_all(&out).unwrap();
    // The portable collection also has a quieter version in a subfolder.
    // Count the fixtures independently of the production catalog scanner.
    fn flacs(dir: &std::path::Path) -> usize {
        std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                if entry.file_type().unwrap().is_dir() {
                    flacs(&entry.path())
                } else {
                    usize::from(
                        entry
                            .path()
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("flac")),
                    )
                }
            })
            .sum()
    }
    let count = flacs(&demos);
    assert!(count >= 4);
    let done = Rc::new(Cell::new(false));
    let completed = done.clone();
    gpui_platform::application().run(move |cx| {
        let main = cx
            .open_window(
                WindowOptions {
                    show: false,
                    focus: false,
                    titlebar: Some(gpui::TitlebarOptions {
                        appears_transparent: true,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                |_, cx| cx.new(|cx| AppState::new(cx, demos)),
            )
            .unwrap();
        let any: gpui::AnyWindowHandle = main.into();
        main.update(cx, |s, w, cx| {
            w.resize(size(px(1152.), px(720.)));
            s.engine = forma_audio::Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
            s.netease = None;
            s.preview_queue_store(queue_tmp.path());
            s.reduced = true;
            s.set_auto_scene(true, cx);
            s.open_atlas(cx);
            s.set_analysis_paused(true, cx);
        })
        .unwrap();
        cx.spawn(async move |cx| {
            let _queue_tmp = queue_tmp;
            let started = Instant::now();
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(60))
                    .await;
                let ready = main
                    .update(cx, |s, w, cx| {
                        if s.scan_rx.is_some() {
                            w.refresh();
                            return false;
                        }
                        if s.sonic.paused() {
                            assert!(!s.sonic.busy() && s.sonic.pending() > 0);
                            s.set_analysis_paused(false, cx);
                        }
                        s.sonic.pending() == 0
                    })
                    .unwrap();
                any.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
                if ready {
                    break;
                }
                assert!(
                    started.elapsed() < Duration::from_secs(70),
                    "analysis did not settle"
                );
            }
            let selected = main
                .update(cx, |s, _, cx| {
                    println!(
                        "analyzed {} of {count} in {:?}, {} failed",
                        s.sonic.indices().len(),
                        started.elapsed(),
                        s.sonic.failed()
                    );
                    assert_eq!(s.sonic.indices().len(), count);
                    assert!(s.atlas.open);
                    for (i, track) in s.tracks.iter().enumerate() {
                        let p = s.sonic.profile(i).unwrap();
                        println!(
                            "{} {:.0} bpm energy={:.2} activity={:.2} bass={:.2} treble={:.2}",
                            track.title, p.bpm, p.energy, p.attacks, p.bass, p.brightness
                        );
                    }
                    let index = |path: &str| {
                        s.tracks
                            .iter()
                            .position(|t| t.path.ends_with(path))
                            .unwrap()
                    };
                    let seed = index("SeaWind.flac");
                    let duplicate = index("FirstLight.flac");
                    let id = s.sonic.profile(seed).unwrap().recording;
                    assert_ne!(id, 0);
                    assert_eq!(s.sonic.profile(duplicate).unwrap().recording, id);
                    assert!(s.selected.is_none());
                    s.theme_light = true;
                    cx.notify();
                    seed
                })
                .unwrap();
            for (name, width, height) in [
                ("Atlas", 1152., 720.),
                ("Atlas-compact", 640., 440.),
                ("District", 1152., 720.),
                ("District-list", 1152., 720.),
                ("District-compact", 640., 440.),
                ("Radio", 1152., 720.),
                ("Auto-scene", 1152., 720.),
                ("Radio-queue", 1152., 720.),
                ("Atlas-dense", 1152., 720.),
                ("Atlas-dense-small", 640., 420.),
                ("Atlas-20k", 1152., 720.),
                ("District-20k", 1152., 720.),
            ] {
                main.update(cx, |s, w, cx| {
                    w.resize(size(px(width), px(height)));
                    match name {
                        "District" | "District-20k" => {
                            s.test_atlas_zoom(cx);
                        }
                        "District-list" => {
                            crate::hub::atlas::input_test::show_list(s);
                        }
                        "Atlas-20k" => {
                            let sample = s.tracks[0].clone();
                            let mut p = s.sonic.profile(0).unwrap();
                            for i in s.tracks.len()..20_000 {
                                let mut item = sample.clone();
                                item.title = format!("测试 {i}");
                                s.tracks.push(item);
                                p.recording = i as u64;
                                p.energy = (i % 61) as f32 / 61.;
                                p.brightness = (i % 13) as f32 / 13.;
                                p.attacks = (i % 31) as f32 / 31.;
                                p.bpm = 65. + (i % 110) as f32;
                                s.sonic.insert_profile(i, p);
                            }
                            s.open_atlas(cx);
                        }
                        "Radio" => {
                            s.open_atlas(cx);
                            s.theme_light = false;
                            s.radio_from_track(selected, cx);
                            assert!(s.radio_active());
                            // Count unique recordings, including alternate masters.
                            let recordings: std::collections::HashSet<_> = (0..count)
                                .map(|i| s.sonic.profile(i).unwrap().recording)
                                .collect();
                            assert!(!recordings.contains(&0));
                            assert_eq!(s.manual_queue.len() + 1, recordings.len());
                            assert!(s.auto_scene.matched.is_some());
                        }
                        "Auto-scene" => {
                            assert!(s.scene_suggestion().is_some());
                            s.toggle_scene_picker(w, cx);
                        }
                        "Radio-queue" => {
                            s.close_control_center(cx);
                            s.open_canvas_page(0, cx);
                            assert!(s.radio_active());
                            assert_eq!(s.radio_reason(selected), Some("电台起点"));
                        }
                        "Atlas-dense" => {
                            s.restore_radio(cx);
                            assert!(!s.radio_active() && s.selected.is_none());
                            // Stress layout with deliberately near-identical embeddings.
                            // Keep the real library and the first five captures untouched.
                            let sample = s.tracks[0].clone();
                            let mut profile = s.sonic.profile(0).unwrap();
                            for i in count..49 {
                                let mut item = sample.clone();
                                item.title = format!("测试 {i} · Moonlight & 海の音");
                                s.tracks.push(item);
                                profile.recording = i as u64;
                                profile.attacks = (i % 7) as f32 / 7.;
                                profile.energy = (i % 19) as f32 / 19.;
                                s.sonic.insert_profile(i, profile);
                            }
                            s.open_atlas(cx);
                        }
                        _ => {}
                    }
                })
                .unwrap();
                cx.background_executor()
                    .timer(Duration::from_millis(190))
                    .await;
                // A hidden window has no automatic compositor ticks. Trigger its
                // first draw and wait for the actual material, including after a theme change.
                any.update(cx, |_, w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx)
                })
                .unwrap();
                let start = Instant::now();
                while !main.update(cx, |s, _, _| s.atlas_paper_ready()).unwrap() {
                    assert!(start.elapsed() < Duration::from_secs(5));
                    cx.background_executor()
                        .timer(Duration::from_millis(20))
                        .await;
                }
                for _ in 0..4 {
                    if name == "Atlas" {
                        cx.background_executor()
                            .timer(Duration::from_millis(55))
                            .await;
                    }
                    main.update(cx, |s, w, cx| {
                        for _ in 0..25 {
                            s.hub_tick(1. / 60., cx);
                            s.immersive.tick(1. / 60., true);
                        }
                        w.refresh();
                    })
                    .unwrap();
                    any.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
                }
                any.update(cx, |_, w, _| {
                    let image = w.render_to_image().unwrap();
                    println!("{name}: {}x{}", image.width(), image.height());
                    image.save(out.join(format!("{name}.png"))).unwrap();
                })
                .unwrap();
                if matches!(
                    name,
                    "Atlas"
                        | "Radio"
                        | "Atlas-dense"
                        | "Atlas-dense-small"
                        | "Atlas-20k"
                        | "District-20k"
                ) {
                    any.update(cx, |_, w, cx| {
                        let mut elapsed = [0_f64; 90];
                        for t in &mut elapsed {
                            let started = Instant::now();
                            w.refresh();
                            w.draw(cx).clear(cx);
                            *t = started.elapsed().as_secs_f64() * 1000.;
                        }
                        elapsed.sort_by(f64::total_cmp);
                        println!(
                            "{name} CPU layout & draw n=90 P50={:.3} ms P95={:.3} ms",
                            elapsed[44], elapsed[85]
                        );
                    })
                    .unwrap();
                }
                if name == "Atlas" {
                    crate::hub::atlas::input_test::exercise(main, cx);
                    crate::hub::atlas::input_test::search_and_return(main, cx, &out);
                    crate::hub::atlas::input_test::motion_sequence(main, cx, &out);
                }
            }
            completed.set(true);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(done.get());
}
