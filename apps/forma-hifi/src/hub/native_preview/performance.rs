//! Run in a dedicated process with --ignored --nocapture. Uses generated
//! metadata and no audio device. Layout excludes GPU submission and readback.
use super::*;
use std::time::{Duration, Instant};

#[test]
#[ignore = "native Windows GPUI performance probe"]
fn profile_library_frames() {
    let tmp = tempfile::tempdir().unwrap();
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let completed = done.clone();
    gpui_platform::application().run(move |cx| {
        let handle = cx
            .open_window(
                WindowOptions {
                    show: false,
                    focus: false,
                    titlebar: None,
                    ..Default::default()
                },
                |_, cx| cx.new(|cx| AppState::new(cx, tmp.path().to_owned())),
            )
            .unwrap();
        let any: gpui::AnyWindowHandle = handle.into();
        handle
            .update(cx, |s, win, _| {
                let scale = win.scale_factor();
                win.resize(size(px(1920. / scale), px(1080. / scale)));
                s.scan_rx = None;
                s.preview_queue_store(tmp.path());
                s.engine = forma_audio::Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
                s.netease = None;
                s.reduced = true;
                s.tracks = (0..20_000)
                    .map(|i| {
                        let mut track = demo_track();
                        track.path = tmp.path().join(format!("{}/{}.flac", i / 10, i));
                        track.track_no = i % 10 + 1;
                        track.title = format!("第 {i} 首");
                        track.album = format!("夜風 {}", i / 10);
                        track.artist = format!("Forma {}", i / 50);
                        track.lossless = i % 3 != 0;
                        if !track.lossless {
                            track.spec.codec = "AAC".into();
                        }
                        track
                    })
                    .collect();
                s.selected = Some(0);
                s.rebuild_local_shelves();
                println!("{} tracks, {} albums", s.tracks.len(), s.album_shelf.len());
            })
            .unwrap();
        cx.spawn(async move |cx| {
            let _tmp = tmp;
            cx.background_executor()
                .timer(Duration::from_millis(1200))
                .await;
            let before = handle.update(cx, |s, _, _| s.transport_polls).unwrap();
            let started = Instant::now();
            cx.background_executor().timer(Duration::from_secs(4)).await;
            let polls = handle.update(cx, |s, _, _| s.transport_polls).unwrap() - before;
            println!(
                "idle transport polls {polls} in {:.3}s",
                started.elapsed().as_secs_f64()
            );
            for (name, page, view, filter) in [
                ("home", None, CollectionView::Albums, QualityFilter::All),
                (
                    "albums",
                    Some(1),
                    CollectionView::Albums,
                    QualityFilter::All,
                ),
                (
                    "filtered",
                    Some(1),
                    CollectionView::Albums,
                    QualityFilter::Lossless,
                ),
                (
                    "smart",
                    Some(1),
                    CollectionView::SmartPlaylists,
                    QualityFilter::All,
                ),
                (
                    "today",
                    Some(RECOMMENDATIONS),
                    CollectionView::Albums,
                    QualityFilter::All,
                ),
                ("songs", Some(1), CollectionView::Albums, QualityFilter::All),
                ("queue", Some(0), CollectionView::Albums, QualityFilter::All),
            ] {
                handle
                    .update(cx, |s, _, cx| {
                        if let Some(index) = page {
                            s.open_canvas_page(index, cx);
                        }
                        s.library_nav.songs = name == "songs";
                        s.collection_view = view;
                        s.quality_filter = filter;
                        for _ in 0..80 {
                            s.hub_tick(1. / 60., cx);
                        }
                    })
                    .unwrap();
                let mut times = Vec::new();
                any.update(cx, |_, win, cx| {
                    for i in 0..150 {
                        let start = Instant::now();
                        win.refresh();
                        win.draw(cx).clear(cx);
                        if i >= 30 {
                            times.push(start.elapsed().as_secs_f64() * 1000.);
                        }
                        if i == 29 {
                            let img = win.render_to_image().unwrap();
                            println!("{name} {}x{}", img.width(), img.height());
                            if let Some(dir) = std::env::var_os("FORMA_UI_FRAMES") {
                                std::fs::create_dir_all(&dir).unwrap();
                                img.save(PathBuf::from(dir).join(format!("20k-{name}.png")))
                                    .unwrap();
                            }
                        }
                    }
                })
                .unwrap();
                if std::env::var_os("FORMA_PROFILE_GPU").is_some() {
                    any.update(cx, |_, win, _| {
                        println!("{name} GPUI quads={}", win.painted_quads().len());
                        // End-to-end submission + blocking staging copy. This deliberately
                        // includes readback. It is not the frame rate of a visible window.
                        let mut readback = Vec::with_capacity(24);
                        for i in 0..27 {
                            let start = Instant::now();
                            let image = win.render_to_image().unwrap();
                            if i >= 3 { readback.push(start.elapsed().as_secs_f64() * 1000.); }
                            std::hint::black_box(image);
                        }
                        readback.sort_by(f64::total_cmp);
                        println!("{name} GPU+readback n=24 P50={:.3}ms P95={:.3}ms", readback[11], readback[22]);
                    }).unwrap();
                }
                times.sort_by(f64::total_cmp);
                println!(
                    "{name} CPU layout n={} P50={:.3}ms P95={:.3}ms P99={:.3}ms",
                    times.len(),
                    times[59],
                    times[113],
                    times[118]
                );
            }
            if let Some(dir) = std::env::var_os("FORMA_UI_FRAMES") {
                handle
                    .update(cx, |s, win, cx| {
                        s.theme_light = false;
                        for (t, label) in s.tracks.iter_mut().zip([
                            "风把整座城市吹亮",
                            "First Light",
                            "海風の帰り道",
                            "午后的慢板",
                            "夜行列车 · Last Train to the Coast",
                            "薄明",
                            "After the Rain",
                        ]) {
                            t.title = label.into();
                        }
                        for i in 10..=12 {
                            s.queue_track(
                                QueueTrack::Local(s.tracks[i].path.clone(), None),
                                crate::state::QueuePlacement::Tail,
                                cx,
                            );
                        }
                        for _ in 0..240 {
                            s.toast.tick(1. / 60.);
                        }
                        win.resize(size(px(640.), px(560.)));
                    })
                    .unwrap();
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                for (history, name) in [(false, "narrow"), (true, "history-narrow")] {
                    handle
                        .update(cx, |s, _, cx| {
                            s.show_history(history, cx);
                            s.hub_tick(1. / 60., cx);
                        })
                        .unwrap();
                    any.update(cx, |_, win, cx| {
                        for _ in 0..3 {
                            win.refresh();
                            win.draw(cx).clear(cx);
                        }
                        win.render_to_image()
                            .unwrap()
                            .save(PathBuf::from(&dir).join(format!("{name}.png")))
                            .unwrap();
                    })
                    .unwrap();
                }
            }
            completed.store(true, std::sync::atomic::Ordering::Release);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(done.load(std::sync::atomic::Ordering::Acquire));
}

#[gpui::test]
fn shelf_cache_follows_filters_and_catalogue_changes(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
    app.update(cx, |s, cx| {
        s.scan_rx = None;
        s.tracks = vec![demo_track()];
        s.rebuild_local_shelves();
        let full = s.shelf_projection(CollectionView::Albums, false, cx);
        assert_eq!(full.total, 1);
        assert!(Rc::ptr_eq(
            &full,
            &s.shelf_projection(CollectionView::Albums, false, cx)
        ));
        s.codec_filter = Some("AAC".into());
        assert_eq!(
            s.shelf_projection(CollectionView::Albums, true, cx).total,
            0
        );
        assert_eq!(
            s.shelf_projection(CollectionView::Albums, false, cx).total,
            1
        );
        s.tracks[0].album = "新专辑".into();
        s.rebuild_local_shelves();
        let updated = s.shelf_projection(CollectionView::Albums, false, cx);
        assert_eq!(updated.items[0].title, "新专辑");
        assert!(!Rc::ptr_eq(&full, &updated));
        assert_eq!(
            s.shelf_projection(CollectionView::Artists, false, cx).items[0].title,
            "Forma"
        );
    });
}
