//! Capture native animation frames without charging PNG encoding time to
//! the navigation springs. The same scene runs through the real D3D renderer.
use super::*;
use std::time::Duration;

#[test]
#[ignore = "native spatial sequence, run alone with FORMA_UI_FRAMES"]
fn render_spatial_sequence() {
    let dir = PathBuf::from(std::env::var_os("FORMA_UI_FRAMES").unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    let full = std::env::var_os("FORMA_FULL_MOTION").is_some();
    let done = Rc::new(Cell::new(false));
    let completed = done.clone();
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
        win.update(cx, |s, w, cx| {
            s.engine = forma_audio::Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
            assert!(s.netease.is_none());
            s.preview_queue_store(root.path());
            s.scan_rx = None;
            s.output_list_loading = true;
            s.reduced = true;
            s.capture_step = Some(1. / 60.);
            edition::seed(s, cx);
            s.toast = forma_ui::ToastState::new();
            let dpi = w.scale_factor();
            w.resize(size(px(1280. / dpi), px(800. / dpi)));
            cx.notify();
        })
        .unwrap();
        cx.spawn(async move |cx| {
            let _root = root;
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let draw = |cx: &mut gpui::AsyncApp, label: Option<String>| {
                any.update(cx, |_, w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx);
                    if let Some(name) = label {
                        let image = w.render_to_image().unwrap();
                        assert!(image.width() >= 780 && image.height() >= 480);
                        image.save(dir.join(format!("{name}.png"))).unwrap();
                    }
                })
                .unwrap();
            };
            for _ in 0..4 {
                draw(cx, None);
            }
            // Export a walkthrough with longer rests than the reversal stress case.
            // No accounts, output devices or network requests are involved.
            if std::env::var_os("FORMA_FEATURE_TOUR").is_some() {
                use super::super::library_nav::Destination;
                win.update(cx, |s, _, cx| {
                    s.now_online = Some(crate::state::NowPlaying {
                        title: "春天的尾巴".into(),
                        artist: "岛屿来信".into(),
                        provider: Some("qq".into()),
                        id: Some("tour123".into()),
                        preview: false,
                        path: PathBuf::new(),
                    });
                    cx.notify();
                })
                .unwrap();
                for n in 0..840 {
                    win.update(cx, |s, w, cx| {
                        s.reduced = false;
                        match n {
                            18 => s.toggle_like_current(cx),
                            58 => s.activate_canvas_card(1, cx),
                            170 => s.navigate_library(Destination::Songs, w, cx),
                            215..=279 => {
                                let t = (n - 215) as f32 / 64.;
                                let y = (9. * 54.) * t * t * (3. - 2. * t);
                                let handle = &s.library_nav.scroll.0.borrow().base_handle;
                                handle.set_offset(point(px(0.), -px(y).min(handle.max_offset().y)));
                            }
                            334 => {
                                s.pick_preference(1, cx);
                                s.open_canvas_page(3, cx);
                            }
                            446 => s.pick_preference(2, cx),
                            495 => {
                                s.surfaces
                                    .set(s.settings_surface, SurfaceMaterial::PrismLiquid);
                                cx.notify();
                            }
                            555 => {
                                s.theme_light = false;
                                cx.notify();
                            }
                            612 => s.pick_preference(3, cx),
                            712 => s.unfocus(cx),
                            _ => {}
                        }
                    })
                    .unwrap();
                    draw(cx, Some(format!("tour-{n:04}")));
                }
                win.update(cx, |s, _, _| {
                    assert!(s.page_owner().is_none() && s.page_exchange.is_none());
                    assert_eq!(s.settings_section, 3);
                    assert!(s.saved_song(Some("qq"), "tour123"));
                    assert!(!s.theme_light && s.netease.is_none());
                })
                .unwrap();
                completed.set(true);
                cx.update(|cx| cx.quit());
                return;
            }
            for n in 0..210 {
                win.update(cx, |s, _, cx| {
                    s.reduced = false;
                    match n {
                        12 | 87 => s.open_canvas_page(1, cx),
                        58 => s.open_canvas_page(0, cx),
                        95 => s.open_canvas_page(0, cx),
                        121 | 137 => s.unfocus(cx),
                        129 => s.open_canvas_page(0, cx),
                        _ => {}
                    }
                })
                .unwrap();
                let key = matches!(
                    n,
                    0 | 14 | 18 | 25 | 49 | 59 | 61 | 64 | 81 | 90 | 100 | 125 | 132 | 148 | 209
                );
                draw(cx, (key || full).then(|| format!("space-{n:03}")));
            }
            win.update(cx, |s, _, cx| {
                for _ in 0..90 {
                    s.hub_tick(1. / 60., cx);
                }
                assert!(s.page_owner().is_none() && !s.hub_returning && s.page_exchange.is_none());
                assert_eq!(s.selected, Some(12));
                s.reduced = true;
                s.theme_light = false;
            })
            .unwrap();
            for _ in 0..4 {
                draw(cx, None);
            }
            draw(cx, Some("space-dark".to_string()));
            for compact in [false, true] {
                let size_key = if compact { "small" } else { "wide" };
                if compact {
                    win.update(cx, |_, w, _| w.resize(size(px(640.), px(420.))))
                        .unwrap();
                    cx.background_executor()
                        .timer(Duration::from_millis(120))
                        .await;
                }
                for name in ["albums", "artists", "songs", "search"] {
                    win.update(cx, |s, _, cx| {
                        if name == "search" {
                            edition::populate_search(s, cx);
                        } else {
                            s.close_search(cx);
                            s.open_canvas_page(1, cx);
                            s.library_nav.songs = name == "songs";
                            s.collection_view = if name == "artists" {
                                CollectionView::Artists
                            } else {
                                CollectionView::Albums
                            };
                            s.reset_collection_filters(cx);
                        }
                        s.search_loading = false;
                        s.search_error = None;
                        for _ in 0..10 {
                            s.hub_tick(1. / 60., cx);
                        }
                    })
                    .unwrap();
                    for _ in 0..3 {
                        draw(cx, None);
                    }
                    draw(cx, Some(format!("{name}-{size_key}")));
                }
                // Compare a cold uncropped table with the visible-row version.
                // The hero, wrapped toolbar and fractional offsets affect clipping.
                win.update(cx, |s, _, cx| {
                    s.close_search(cx);
                    s.tracks = (0..150)
                        .map(|i| {
                            let mut track = demo_track();
                            track.path = _root.path().join(format!("test-{i}.flac"));
                            track.title = format!("海边来信 · 第 {} 首", i + 1);
                            track.artist = format!("Forma {}", i / 3);
                            track.album = format!("夜風 {}", i / 10);
                            track
                        })
                        .collect();
                    s.rebuild_local_shelves();
                    s.show_studio(crate::state::studio::Section::Today, cx);
                    for _ in 0..10 {
                        s.hub_tick(1. / 60., cx);
                    }
                })
                .unwrap();
                for _ in 0..4 {
                    draw(cx, None);
                }
                for (index, offset) in [0., 190.5, 691., 2400., 344.25].into_iter().enumerate() {
                    let frame = |cx: &mut gpui::AsyncApp, eager: bool| {
                        win.update(cx, |s, _, cx| {
                            s.studio.draw_all_rows = eager;
                            if eager {
                                super::super::sleeve::clear_prints(cx);
                                s.hub_recommendations_scroll
                                    .set_offset(point(px(0.), px(-offset)));
                            }
                        })
                        .unwrap();
                        draw(cx, None);
                        any.update(cx, |_, w, cx| {
                            w.refresh();
                            w.draw(cx).clear(cx);
                            w.render_to_image().unwrap()
                        })
                        .unwrap()
                    };
                    let full = frame(cx, true);
                    let limited = frame(cx, false);
                    let delta = full
                        .pixels()
                        .zip(limited.pixels())
                        .filter(|(a, b)| a != b)
                        .count();
                    let file = format!("today-{size_key}-{index}");
                    if index == 2 || delta > 0 {
                        limited.save(dir.join(format!("{file}.png"))).unwrap();
                    }
                    if delta > 0 {
                        full.save(dir.join(format!("{file}-reference.png")))
                            .unwrap();
                    }
                    println!("{file}: {delta} different pixels");
                    assert!(delta < 100, "{file} visible rows diverged");
                }
            }
            completed.set(true);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(done.get());
}
