//! Deterministic paused transport checks using a hidden native GPUI window.
use super::*;
use crate::lyric_ink::Reveal;
use std::{cell::Cell, rc::Rc, time::Duration};

// Capture final hit targets after layout, including scroll clips. Keep the
// native click probe independent of the font, DPI and surrounding rows.
thread_local! {
    static KEYS: [Rc<Cell<Bounds<gpui::Pixels>>>; Reveal::ALL.len()] = Default::default();
}

pub(crate) fn track(chip: Chip, mode: Reveal) -> Chip {
    KEYS.with(|keys| chip.track_bounds(&keys[mode as usize]))
}

#[test]
#[ignore = "Windows native graphics, FORMA_REEL_SAMPLE and FORMA_UI_FRAMES required"]
fn writing_native_matrix() {
    let output = PathBuf::from(std::env::var_os("FORMA_UI_FRAMES").unwrap());
    let sample = PathBuf::from(std::env::var_os("FORMA_REEL_SAMPLE").unwrap());
    let track = forma_library::read_track(&sample).unwrap();
    let done = Rc::new(Cell::new(false));
    let success = done.clone();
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
            s.scan_rx = None;
            s.preview_queue_store(root.path());
            s.tracks = vec![track];
            s.selected = Some(0);
            s.rebuild_local_shelves();
            s.reduced = false;
            s.show_translation = true;
            s.show_romanization = true;
            s.output_list_loading = true;
            s.select_stage_scene(LyricStyle::Doom, cx);
            s.set_immersive(true, w, cx);
            s.engine.command(forma_audio::Command::LoadPaused {
                path: sample,
                position: 4.398,
            });
            w.resize(size(px(1180.), px(720.)));
        })
        .unwrap();
        cx.spawn(async move |cx| {
            let _root = root;
            cx.background_executor()
                .timer(Duration::from_millis(540))
                .await;
            win.update(cx, |s, _, cx| {
                s.lyric = Some(LyricStage::new(crate::lyrics_page::from_parsed(
                    folia_lyrics::parse_file(
                        "ttml",
                        include_str!("../../../../../tools/cinema65/Lines.ttml"),
                        "",
                    ),
                )));
                s.lyrics_pending = false;
                s.lyric_sources.ready = true;
                s.lyric_sources.local = true;
                s.snap = s.engine.snapshot();
                assert!((s.lyric_time() - 4.398).abs() < 0.01);
                cx.notify();
            })
            .unwrap();
            let draw = |cx: &mut gpui::AsyncApp, label: Option<&str>| {
                win.update(cx, |s, w, cx| {
                    s.stage_backdrop.poll_worker(std::time::Instant::now(), w);
                    s.stage_backdrop.step_transition(1. / 60., s.reduced, w);
                    s.hub_tick(1. / 60., cx);
                    s.immersive.wake();
                    s.immersive.tick(1. / 60., s.reduced);
                    s.lyrics_mix.step(1. / 60.);
                    w.refresh();
                })
                .unwrap();
                any.update(cx, |_, w, cx| {
                    w.draw(cx).clear(cx);
                    let image = w.render_to_image().unwrap();
                    if let Some(name) = label {
                        println!("{name}: {}x{}", image.width(), image.height());
                        image.save(output.join(format!("{name}.png"))).unwrap();
                    }
                    image
                })
                .unwrap()
            };
            let click = |cx: &mut gpui::AsyncApp, mode: Reveal| {
                use gpui::{InputEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent};
                any.update(cx, |_, w, cx| {
                    let bounds = KEYS.with(|keys| keys[mode as usize].take());
                    assert!(
                        bounds.size.width > px(14.) && bounds.size.height > px(14.),
                        "hidden {mode:?}: {bounds:?}"
                    );
                    let position = bounds.center();
                    let button = MouseButton::Left;
                    w.dispatch_event(
                        MouseMoveEvent {
                            position,
                            pressed_button: None,
                            modifiers: Default::default(),
                        }
                        .to_platform_input(),
                        cx,
                    );
                    w.dispatch_event(
                        MouseDownEvent {
                            position,
                            button,
                            modifiers: Default::default(),
                            first_mouse: false,
                            click_count: 1,
                        }
                        .to_platform_input(),
                        cx,
                    );
                    w.dispatch_event(
                        MouseUpEvent {
                            position,
                            button,
                            modifiers: Default::default(),
                            click_count: 1,
                        }
                        .to_platform_input(),
                        cx,
                    );
                })
                .unwrap();
            };
            let mut verified = true;
            for style in [LyricStyle::Doom, LyricStyle::Nebbia] {
                win.update(cx, |s, w, cx| {
                    s.select_stage_scene(style, cx);
                    w.resize(size(px(1180.), px(720.)));
                    s.lyric_sources.preferences.source_mut().offset_ms = 0;
                    s.reduced = false;
                })
                .unwrap();
                cx.background_executor()
                    .timer(Duration::from_millis(420))
                    .await;
                let mut baseline = None;
                win.update(cx, |s, _, _| {
                    s.immersive.wake();
                    s.immersive.tick(1. / 60., true);
                    s.lyrics_mix.jump_to(1.);
                })
                .unwrap();
                for mode in [
                    Reveal::Auto,
                    Reveal::Word,
                    Reveal::Character,
                    Reveal::Stroke,
                    Reveal::Line,
                    Reveal::Auto,
                ] {
                    win.update(cx, |s, _, cx| {
                        s.writing.set(style, mode);
                        cx.notify();
                    })
                    .unwrap();
                    for _ in 0..5 {
                        draw(cx, None);
                        cx.background_executor()
                            .timer(Duration::from_millis(26))
                            .await;
                    }
                    win.update(cx, |s, _, _| {
                        assert!((s.lyric_time() - 4.398).abs() < 0.01);
                        assert_eq!(s.lyric_style, style);
                        let painted = s.stage_backdrop.ink_coverage(
                            s.lyric.as_ref().unwrap(),
                            s.lyric_time(),
                            style == LyricStyle::Nebbia,
                        );
                        assert!(
                            painted.lead && painted.answers[0],
                            "{style:?} {mode:?}: {painted:?}"
                        );
                    })
                    .unwrap();
                    let name = if baseline.is_some() && mode == Reveal::Auto {
                        "restored"
                    } else {
                        mode.id()
                    };
                    let image = draw(cx, Some(&format!("{}-{name}", style.id())));
                    if let Some(original) = &baseline {
                        let changed = count_ink_changes(original, &image, 0.14, 0.80);
                        if style == LyricStyle::Doom && mode == Reveal::Character {
                            let completed = count_ink_changes(original, &image, 0.22, 0.44);
                            println!("completed line changed {completed} pixels");
                            verified &= completed == 0;
                        }
                        println!("{style:?} {mode:?} changed {changed} pixels");
                        if mode == Reveal::Line {
                            assert!(changed > 120, "stationary lyrics never updated");
                        }
                        if mode == Reveal::Auto {
                            verified &= changed < 250;
                        }
                    } else {
                        baseline = Some(image);
                    }
                }
                win.update(cx, |s, w, cx| s.toggle_scene_picker(w, cx))
                    .unwrap();
                cx.background_executor()
                    .timer(Duration::from_millis(520))
                    .await;
                win.update(cx, |s, _, _| {
                    for _ in 0..90 {
                        s.immersive.tick(1. / 60., false);
                    }
                })
                .unwrap();
                for _ in 0..8 {
                    draw(cx, None);
                    cx.background_executor()
                        .timer(Duration::from_millis(55))
                        .await;
                }
                draw(cx, Some(&format!("{}-controls", style.id())));
                for choice in [
                    Reveal::Stroke,
                    Reveal::Character,
                    Reveal::Line,
                    Reveal::Auto,
                    Reveal::Word,
                ] {
                    click(cx, choice);
                    draw(cx, None);
                    let clicked = win.update(cx, |s, _, _| s.writing.get(style)).unwrap();
                    println!("picker {style:?} chose {clicked:?}");
                    assert_eq!(clicked, choice);
                }
                win.update(cx, |s, w, cx| {
                    s.close_control_center(cx);
                    s.writing.set(style, Reveal::Auto);
                    w.resize(size(px(640.), px(420.)));
                    s.lyric_sources.preferences.source_mut().offset_ms = -1542;
                    cx.notify();
                })
                .unwrap();
                cx.background_executor()
                    .timer(Duration::from_millis(520))
                    .await;
                for _ in 0..4 {
                    draw(cx, None);
                    cx.background_executor()
                        .timer(Duration::from_millis(28))
                        .await;
                }
                draw(cx, Some(&format!("{}-small", style.id())));
                win.update(cx, |s, w, cx| s.toggle_scene_picker(w, cx))
                    .unwrap();
                cx.background_executor()
                    .timer(Duration::from_millis(530))
                    .await;
                win.update(cx, |s, _, _| {
                    for _ in 0..90 {
                        s.immersive.tick(1. / 60., false);
                    }
                })
                .unwrap();
                for _ in 0..8 {
                    draw(cx, None);
                    cx.background_executor()
                        .timer(Duration::from_millis(55))
                        .await;
                }
                draw(cx, Some(&format!("{}-compact-controls", style.id())));
                win.update(cx, |s, _, cx| {
                    s.close_control_center(cx);
                    s.reduced = true;
                    cx.notify();
                })
                .unwrap();
                cx.background_executor()
                    .timer(Duration::from_millis(220))
                    .await;
                draw(cx, Some(&format!("{}-reduced", style.id())));
            }
            win.update(cx, |s, w, cx| {
                w.resize(size(px(1180.), px(720.)));
                s.reduced = false;
                s.set_immersive(false, w, cx);
                s.select_stage_scene(LyricStyle::Doom, cx);
                s.open_canvas_page(3, cx);
                s.settings_section = 3;
            })
            .unwrap();
            cx.background_executor()
                .timer(Duration::from_millis(720))
                .await;
            for _ in 0..6 {
                win.update(cx, |s, _, cx| {
                    for _ in 0..25 {
                        s.hub_tick(1. / 60., cx);
                        s.immersive.tick(1. / 60., false);
                    }
                })
                .unwrap();
                draw(cx, None);
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
            }
            draw(cx, Some("preferences"));
            click(cx, Reveal::Character);
            let prefs = win.update(cx, |s, _, _| s.writing).unwrap();
            println!("preference click {prefs:?}");
            verified &= prefs.wall == Reveal::Character && prefs.glass == Reveal::Auto;
            success.set(verified);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(done.get());
}

fn count_ink_changes(a: &image::RgbaImage, b: &image::RgbaImage, top: f32, bottom: f32) -> usize {
    assert_eq!(a.dimensions(), b.dimensions());
    let (w, h) = a.dimensions();
    ((h as f32 * top) as u32..(h as f32 * bottom) as u32)
        .flat_map(|y| (w / 12..w * 11 / 12).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            a.get_pixel(x, y)
                .0
                .iter()
                .zip(b.get_pixel(x, y).0)
                .take(3)
                .any(|(&left, right)| left.abs_diff(right) > 12)
        })
        .count()
}
