use super::*;

#[test]
fn stable_transport_slots_and_hit_targets() {
    for view in 320..=3440 {
        for online in [false, true] {
            for available in [false, true] {
                let l = Layout::new(view as f32, online, available);
                assert_eq!(l.mini, available && !l.compact);
                if available && view >= 640 {
                    assert!(l.mini);
                }
                assert_eq!(l.download, online && !l.compact);
                let wing = (l.width - l.target * if l.wide { 5. } else { 3. }) * 0.5;
                let left = l.track
                    + if l.compact {
                        0.
                    } else if online {
                        2. * l.target
                    } else {
                        l.target
                    };
                let slots = if l.compact {
                    2.
                } else if l.mini {
                    6.
                } else {
                    5.
                };
                assert_eq!(l.after_meter + 1., slots);
                let right = l.meter + l.target * slots;
                assert!(left <= wing && right <= wing, "overlap at {view}");
                assert!(l.target >= 30. && l.meter >= 36.);
                assert!(l.track >= 98.);
                assert_eq!(l.lane + 2. * l.labels, l.width);
                assert_eq!(l.labels + l.lane * 0.5, l.width * 0.5);
            }
        }
    }
}

#[test]
fn seek_axis_stays_below_the_controls() {
    assert_eq!(ROW - KEYS, 32.);
    assert!(CENTER - KEYS * 0.5 >= DOCK_BOTTOM + 32.);
    assert!(LINE_CLEARANCE >= DOCK_BOTTOM + ROW);
}

#[gpui::test]
fn dock_relief_keeps_disabled_keys_inert_and_drag_out_cancels(cx: &mut gpui::TestAppContext) {
    use gpui::{Entity, MouseButton, Render, point};

    struct Transport(Entity<AppState>);
    impl Render for Transport {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.0.update(cx, |s, cx| {
                let mut keys = div().flex().items_start();
                for mark in [Mark::Shuffle, Mark::Previous, Mark::Repeat] {
                    keys = keys.child(s.dock_button(mark, ControlPalette::LIGHT, 30., cx));
                }
                keys.on_children_prepainted(|b, _, _| {
                    for (i, key) in b.iter().enumerate() {
                        assert_eq!(key.origin.x, px(30. * i as f32));
                        assert_eq!(key.size, gpui::size(px(30.), px(KEYS)));
                    }
                })
            })
        }
    }

    let root = tempfile::tempdir().unwrap();
    let state = cx.new(|cx| AppState::new(cx, root.path().into()));
    state.update(cx, |s, _| {
        s.reduced = true;
        s.shuffle = false;
        s.repeat = RepeatMode::Off;
        assert!(!s.can_step_playback(-1));
    });
    let (_, win) = cx.add_window_view(|_, _| Transport(state.clone()));
    win.update(|w, cx| {
        state.update(cx, |s, cx| {
            s.focus.get("dock-shuffle", cx).focus(w, cx);
            w.focus_next(cx);
            assert!(s.focus.get("dock-repeat", cx).is_focused(w));
        });
    });
    win.simulate_click(point(px(45.), px(20.)), Default::default());
    win.update(|_, cx| assert!(state.read(cx).immersive.dock.deadline.is_none()));
    let from = point(px(29.), px(20.));
    let to = point(px(61.), px(20.));
    win.simulate_mouse_down(from, MouseButton::Left, Default::default());
    win.simulate_mouse_move(to, MouseButton::Left, Default::default());
    win.simulate_mouse_up(to, MouseButton::Left, Default::default());
    win.update(|_, cx| {
        let s = state.read(cx);
        assert!(!s.shuffle && s.repeat == RepeatMode::Off);
    });
    win.simulate_click(from, Default::default());
    win.simulate_click(to, Default::default());
    win.update(|_, cx| {
        let s = state.read(cx);
        assert!(s.shuffle && s.repeat == RepeatMode::All);
    });
}

#[test]
fn buffering_reverses_without_hiding_or_disabling_the_scrubber() {
    let mut d = DockState {
        on_line: true,
        ..Default::default()
    };
    assert!(d.step(0.12, false, false, false, Activity::Buffering, false));
    let v = d.busy.velocity();
    assert!(v > 0. && d.busy.value() > 0. && d.busy.value() < 1.);
    assert_eq!(d.emphasis.value(), 1.);
    assert_eq!(d.loading.value(), 0.);
    d.step(0., false, false, false, Activity::Idle, false);
    assert_eq!(d.busy.velocity(), v);
    assert!(!d.step(0.4, false, false, false, Activity::Idle, false));
    assert_eq!(d.busy.value(), 0.);
    let phase = d.phase;
    assert!(!d.step(0.1, true, false, true, Activity::Buffering, false));
    assert_eq!(d.busy.value(), 1.);
    assert_eq!(d.loading.value(), 0.);
    assert_eq!(d.pressure.value(), 1.);
    assert_eq!(d.phase, phase);
}

#[test]
fn auto_line_locks_its_axis_until_mouse_up() {
    let mut d = DockState::default();
    d.step(0.13, false, true, false, Activity::Idle, false);
    let mid = d.shortening.value();
    assert!(mid > 0. && mid < 1.);
    d.step(0.16, false, false, true, Activity::Idle, false);
    assert_eq!(d.shortening.value(), mid);
    assert_eq!(d.pressure.value(), 1.);
    d.step(1., false, false, false, Activity::Idle, false);
    assert_eq!(d.shortening.value(), 0.);
    assert_eq!(d.pressure.value(), 0.);
}

#[test]
fn loading_and_search_are_independent_and_settle_without_continuous_frames() {
    let mut d = DockState::default();
    assert!(d.step(0.2, false, false, false, Activity::Loading, false));
    assert_eq!(d.loading.value(), 1.);
    assert_eq!(d.search.value(), 0.);
    let phase = d.phase;
    assert!(d.step(0.1, false, false, false, Activity::Loading, true));
    assert!(d.search.value() > 0. && d.phase > phase);
    let phase = d.phase;
    assert!(!d.step(0.2, true, false, false, Activity::Idle, true));
    assert_eq!(d.phase, phase);
    assert_eq!(d.loading.value(), 0.);
    assert_eq!(d.search.value(), 1.);
    assert!(!d.step(0.4, false, false, false, Activity::Idle, false));
    assert_eq!(d.search.value(), 0.);
}

#[test]
fn display_preferences_round_trip_and_migrate_old_modes() {
    for mode in DockDisplay::ALL {
        assert_eq!(DockDisplay::parse(mode.id()), mode);
    }
    assert_eq!(DockDisplay::parse("always"), DockDisplay::Fixed);
    assert_eq!(DockDisplay::parse("smart"), DockDisplay::Fixed);
    assert_eq!(DockDisplay::parse(""), DockDisplay::Fixed);
    assert_eq!(DockDisplay::parse("unrecognized"), DockDisplay::Fixed);
}

#[gpui::test]
fn repeated_play_page_reversals_do_not_resize_the_camera(cx: &mut gpui::TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, root.path().into()));
    app.update(cx, |s, cx| {
        s.vw = 1120.;
        s.vh = 660.;
        s.dock_display = DockDisplay::Fixed;
        s.hub_tick(0., cx);
        let size = s.space_size();
        for (page, frames) in [(true, 80), (false, 6), (true, 4), (false, 80), (true, 90)] {
            if page {
                s.goto_play_room(cx)
            } else {
                s.navigate_back(cx);
            }
            for _ in 0..frames {
                s.immersive
                    .dock
                    .step(1. / 120., false, false, false, Activity::Idle, false);
                s.hub_tick(1. / 120., cx);
                assert_eq!(s.hub_canvas.viewport, [size.0, size.1]);
                assert_eq!(s.space_size(), size);
            }
        }
        s.dock_display = DockDisplay::AutoLine;
        assert_eq!(s.hub_bottom_inset(), LINE_CLEARANCE);
    });
}

#[gpui::test]
fn stage_tools_can_reverse_independently(cx: &mut gpui::TestAppContext) {
    let library = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, library.path().to_owned()));
    app.update(cx, |state, _| {
        let stage = &mut state.immersive;
        stage.enabled = true;
        stage.idle = true;
        for _ in 0..5 {
            assert!(stage.tick(1. / 60., false));
        }
        let midway = stage.tools_fold.value();
        assert!(midway > 0. && midway < 1.);
        assert!(stage.wake());
        let velocity = stage.tools_fold.velocity();
        stage.tick(0., false);
        assert_eq!(stage.tools_fold.velocity(), velocity);
        for _ in 0..5 {
            stage.tick(1. / 60., false);
        }
        assert!(stage.tools_fold.value() < midway);
        for _ in 0..100 {
            stage.tick(1. / 60., false);
        }
        assert_eq!(stage.tools_fold.value(), 0.);
        assert!(!stage.tick(1. / 60., false));
        stage.idle = true;
        stage.tick(1. / 60., true);
        assert_eq!(stage.tools_fold.value(), 1.);
        stage.enabled = false;
        stage.tick(1. / 60., true);
        assert_eq!(stage.tools_fold.value(), 0.);
    });
}

/// Dispatch real GPUI events in an offscreen player with a virtual audio sink.
#[cfg(windows)]
#[test]
#[ignore = "run alone on Windows with FORMA_REEL_SAMPLE set to a local FLAC"]
fn dock_native_input() {
    use gpui::{
        MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, WindowOptions,
        point, size,
    };
    use std::cell::Cell;
    use std::path::PathBuf;
    use std::rc::Rc;
    let done = Rc::new(Cell::new(false));
    let passed = done.clone();
    let sample = PathBuf::from(std::env::var_os("FORMA_REEL_SAMPLE").unwrap());
    let track = forma_library::read_track(&sample).unwrap();
    gpui_platform::application().run(move |cx| {
        let tmp = tempfile::tempdir().unwrap();
        let win = cx
            .open_window(
                WindowOptions {
                    show: false,
                    focus: false,
                    titlebar: None,
                    ..Default::default()
                },
                |_, cx| cx.new(|cx| AppState::new(cx, tmp.path().into())),
            )
            .unwrap();
        crate::desktop::attach_preview(win, cx);
        assert!(crate::desktop::mini_available(cx));
        assert!(!crate::desktop::settings_available(cx));
        let any: gpui::AnyWindowHandle = win.into();
        win.update(cx, |s, w, cx| {
            w.resize(size(px(1120.), px(700.)));
            s.scan_rx = None;
            s.preview_queue_store(tmp.path());
            s.engine = forma_audio::Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
            s.reduced = true;
            let mut second = track.clone();
            second.path = tmp.path().join("second.flac");
            std::fs::copy(&track.path, &second.path).unwrap();
            second.title = "雨夜，驶向海岸线的末班电车 · Live at the City Hall".into();
            second.artist = "Forma & The Late Night Orchestra".into();
            second.album = "沿途".into();
            s.tracks = vec![track, second];
            s.rebuild_local_shelves();
            s.play_index_in(0, false, cx);
        })
        .unwrap();
        cx.spawn(async move |cx| {
            let _tmp = tmp;
            let draw = |cx: &mut gpui::AsyncApp, label: &str| {
                any.update(cx, |_, w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx);
                    if !label.is_empty()
                        && let Some(out) = std::env::var_os("FORMA_UI_FRAMES")
                    {
                        w.render_to_image()
                            .unwrap()
                            .save(PathBuf::from(out).join(format!("{label}.png")))
                            .unwrap();
                    }
                    w.viewport_size()
                })
                .unwrap()
            };
            let send = |cx: &mut gpui::AsyncApp, event| {
                any.update(cx, |_, w, cx| {
                    w.dispatch_event(event, cx);
                })
                .unwrap()
            };
            let move_to = |cx: &mut gpui::AsyncApp, position| {
                send(
                    cx,
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position,
                        pressed_button: None,
                        modifiers: Default::default(),
                    }),
                )
            };
            let press = |cx: &mut gpui::AsyncApp, position| {
                send(
                    cx,
                    PlatformInput::MouseDown(MouseDownEvent {
                        position,
                        button: MouseButton::Left,
                        click_count: 1,
                        first_mouse: false,
                        modifiers: Default::default(),
                    }),
                )
            };
            let release = |cx: &mut gpui::AsyncApp, position| {
                send(
                    cx,
                    PlatformInput::MouseUp(MouseUpEvent {
                        position,
                        button: MouseButton::Left,
                        click_count: 1,
                        modifiers: Default::default(),
                    }),
                )
            };
            cx.background_executor()
                .timer(Duration::from_millis(600))
                .await;
            let size_now = draw(cx, "core");
            let center = point(
                size_now.width / 2.,
                size_now.height - px(LINE_CLEARANCE + 24.),
            );
            let outside = point(center.x, px(100.));
            println!("viewport {size_now:?}, center {center:?}");
            win.update(cx, |s, _, _| {
                assert!(s.transport_duration() > 1.);
            })
            .unwrap();
            let l = Layout::new(size_now.width.into(), false, true);
            let mid = point(center.x, size_now.height - px(DOCK_BOTTOM + 16.));
            let controls = size_now.height - px(CENTER);
            let right = center.x + px(l.width * 0.5);
            let controls_button = point(right - px(l.target * 0.5), controls);
            let queue = point(right - px(l.target * 3.5), controls);
            let play = point(center.x, controls);
            let click = |cx: &mut gpui::AsyncApp, pos| {
                move_to(cx, pos);
                press(cx, pos);
                release(cx, pos);
                draw(cx, "");
            };
            // Sample intermediate native draws with motion enabled. Advance
            // the frame clock in fixed steps so PNG writes cannot skew timing.
            let frames = |cx: &mut gpui::AsyncApp, count: usize, name: &str| {
                for i in 0..count {
                    win.update(cx, |s, _, _| {
                        s.last = Instant::now() - Duration::from_micros(16_667);
                    })
                    .unwrap();
                    draw(cx, if i + 1 == count { name } else { "" });
                }
            };
            win.update(cx, |s, _, _| s.reduced = false).unwrap();
            win.update(cx, |s, _, _| s.online_buffering = true).unwrap();
            frames(cx, 7, "buffering-start");
            frames(cx, 11, "buffering");
            win.update(cx, |s, _, _| {
                assert_eq!(s.immersive.dock.busy.value(), 1.);
                assert_eq!(s.immersive.dock.loading.value(), 0.);
            })
            .unwrap();
            move_to(cx, mid);
            press(cx, mid);
            frames(cx, 8, "buffering-seek");
            win.update(cx, |s, _, _| {
                assert!(s.full_seek_preview.get().is_some());
                s.online_buffering = false;
            })
            .unwrap();
            release(cx, mid);
            move_to(cx, outside);
            frames(cx, 18, "recovered");
            win.update(cx, |s, _, _| assert_eq!(s.immersive.dock.busy.value(), 0.))
                .unwrap();
            click(cx, point(play.x + px(l.target), play.y));
            frames(cx, 5, "skip-motion");
            frames(cx, 34, "long-title");
            win.update(cx, |s, _, _| assert_eq!(s.selected, Some(1)))
                .unwrap();
            click(cx, point(play.x - px(l.target), play.y));
            frames(cx, 5, "previous-motion");
            win.update(cx, |s, _, _| {
                assert_eq!(s.selected, Some(0));
                s.reduced = true;
            })
            .unwrap();
            draw(cx, "");
            move_to(cx, mid);
            draw(cx, "inspect");
            win.update(cx, |s, _, _| {
                assert!(s.immersive.dock.on_line, "missing line hit area")
            })
            .unwrap();
            press(cx, mid);
            win.update(cx, |s, _, _| {
                let seek = s.full_seek_preview.get().expect("seek bar missed") as f64;
                assert!((seek / s.transport_duration() - 0.5).abs() < 0.01);
            })
            .unwrap();
            send(
                cx,
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: center,
                    pressed_button: Some(MouseButton::Left),
                    modifiers: Default::default(),
                }),
            );
            win.update(cx, |s, _, _| {
                assert!(s.seek_ui.inspector.point().unwrap().fine);
            })
            .unwrap();
            release(cx, center);
            move_to(cx, outside);
            draw(cx, "");
            let original = win.update(cx, |s, _, _| s.space_size()).unwrap();
            click(cx, controls_button);
            move_to(cx, outside);
            draw(cx, "controls");
            win.update(cx, |s, _, _| {
                assert!(s.immersive.sheet_open && s.immersive.sheet_tab == 2);
                assert_eq!(s.space_size(), original);
            })
            .unwrap();
            click(cx, queue);
            draw(cx, "queue");
            win.update(cx, |s, _, _| {
                assert!(
                    s.immersive.sheet_open && s.immersive.sheet_tab == 3,
                    "queue missed"
                )
            })
            .unwrap();
            click(cx, queue);
            win.update(cx, |s, _, _| {
                assert!(!s.immersive.sheet_open);
                assert_eq!(s.space_size(), original);
            })
            .unwrap();
            let volume = point(right - px(5. * l.target + l.meter * 0.5), controls);
            click(cx, volume);
            draw(cx, "volume");
            win.update(cx, |s, _, _| {
                assert!(s.immersive.dock.on_volume);
                assert!(
                    (s.snap.volume - 0.5).abs() < 0.05,
                    "volume slider missed {}",
                    s.snap.volume
                )
            })
            .unwrap();
            let mute = point(right - px(l.target * 5.5 + l.meter), controls);
            click(cx, mute);
            win.update(cx, |s, _, _| assert_eq!(s.snap.volume, 0.))
                .unwrap();
            click(cx, mute);
            win.update(cx, |s, _, _| assert!((s.snap.volume - 0.5).abs() < 0.05))
                .unwrap();
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            draw(cx, "");
            win.update(cx, |s, _, _| {
                assert!((s.engine.snapshot().volume - 0.5).abs() < 0.05)
            })
            .unwrap();
            win.update(cx, |s, _, _| s.online_buffering = true).unwrap();
            draw(cx, "");
            click(cx, play);
            cx.background_executor()
                .timer(Duration::from_millis(240))
                .await;
            draw(cx, "paused");
            win.update(cx, |s, _, _| {
                assert!(!s.snap.playing, "pause missed");
                assert!(s.full_seek_preview.get().is_none());
                assert_eq!(s.play_motion.button.value(), 0.);
            })
            .unwrap();
            click(cx, play);
            cx.background_executor()
                .timer(Duration::from_millis(240))
                .await;
            draw(cx, "");
            win.update(cx, |s, w, cx| {
                assert!(s.snap.playing, "play missed");
                s.set_immersive(true, w, cx);
            })
            .unwrap();
            move_to(cx, outside);
            draw(cx, "stage");
            // Hold Space across a redraw. Neither auto-repeat nor releasing
            // the key should activate a second control in the lyrics view.
            win.update(cx, |s, w, cx| {
                s.immersive.stage_focus.focus(w, cx);
                s.lyric_style = crate::lyrics_page::LyricStyle::Scroll;
                s.lyrics_view = true;
            }).unwrap();
            draw(cx, "classic-playing");
            let space = gpui::Keystroke::parse("space").unwrap();
            for is_held in [false, true, true] {
                send(cx, PlatformInput::KeyDown(gpui::KeyDownEvent {
                    keystroke: space.clone(), is_held, prefer_character_input: false,
                }));
                draw(cx, "");
                win.update(cx, |s, _, _| assert!(!s.engine.requested_playing())).unwrap();
            }
            send(cx, PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke: space.clone() }));
            draw(cx, "classic-paused");
            win.update(cx, |s, _, _| {
                assert!(s.lyrics_view && !s.snap.playing && !s.engine.requested_playing());
            }).unwrap();
            any.update(cx, |_, w, cx| w.dispatch_keystroke(space, cx)).unwrap();
            win.update(cx, |s, _, _| assert!(s.engine.requested_playing())).unwrap();
            win.update(cx, |s, w, cx| {
                assert_eq!(s.space_size(), original);
                s.tick_dock(Instant::now() + IDLE, 1., w, cx);
                assert_eq!(s.immersive.dock.shortening.value(), 1.);
                s.dock_display = DockDisplay::AutoLine;
                s.immersive.last_pointer = Instant::now() - IDLE;
                s.immersive.dock.deadline = Some(Instant::now() - IDLE);
            })
            .unwrap();
            draw(cx, "");
            draw(cx, "stage-line");
            win.update(cx, |s, _, _| {
                assert_eq!(s.immersive.dock.shortening.value(), 1.);
                assert_eq!(s.immersive.tools_fold.value(), 1.);
            })
            .unwrap();
            move_to(cx, mid);
            draw(cx, "");
            win.update(cx, |s, w, cx| {
                assert_eq!(s.immersive.dock.shortening.value(), 0.);
                s.set_immersive(false, w, cx);
                s.dock_display = DockDisplay::parse("always");
                w.resize(size(px(640.), px(420.)));
            })
            .unwrap();
            cx.background_executor()
                .timer(Duration::from_millis(220))
                .await;
            let small = draw(cx, "narrow");
            win.update(cx, |s, _, _| {
                assert_eq!(s.hub_bottom_inset(), LINE_CLEARANCE);
                assert_eq!(
                    s.space_size().0,
                    f32::from(small.width) - 2. * crate::hub::SPACE_INSET
                );
            })
            .unwrap();
            draw(cx, "");
            let small_play = point(small.width / 2., small.height - px(CENTER));
            let narrow = Layout::new(small.width.into(), false, true);
            let gear = point(
                small_play.x + px((narrow.width - narrow.target) * 0.5),
                small_play.y,
            );
            click(cx, gear);
            draw(cx, "narrow-controls");
            win.update(cx, |s, _, _| {
                assert!(s.immersive.sheet_open && s.immersive.sheet_tab == 2)
            })
            .unwrap();
            click(cx, gear);
            click(cx, small_play);
            move_to(cx, outside);
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            draw(cx, "small-paused");
            win.update(cx, |s, w, _| {
                assert!(!s.snap.playing, "inline pause missed");
                let bg = image::RgbaImage::from_pixel(96, 64, image::Rgba([116, 99, 88, 255]));
                s.backdrop_image = Some(std::sync::Arc::new(gpui::RenderImage::new(
                    smallvec::smallvec![image::Frame::new(bg)],
                )));
                w.resize(size(px(1280.), px(808.)));
            })
            .unwrap();
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            draw(cx, "paused-art");
            win.update(cx, |s, w, cx| {
                s.clear_backdrop(cx);
                s.toggle_play_in(false, cx);
                w.resize(size(px(640.), px(420.)));
            })
            .unwrap();
            cx.background_executor()
                .timer(Duration::from_millis(240))
                .await;
            draw(cx, "");
            click(cx, point(px(130.), px(18.)));
            draw(cx, "menu");
            win.update(cx, |s, _, cx| assert!(s.navigation_menu(cx).is_some()))
                .unwrap();
            click(cx, point(px(164.), px(114.)));
            draw(cx, "track");
            win.update(cx, |s, _, cx| {
                assert!(s.navigation_menu(cx).is_none());
                assert_eq!(s.hub_page_target, Some(1));
                assert_eq!(s.hub_bottom_inset(), LINE_CLEARANCE);
            })
            .unwrap();
            any.update(cx, |_, w, cx| {
                w.dispatch_keystroke(gpui::Keystroke::parse("alt-m").unwrap(), cx)
            })
            .unwrap();
            draw(cx, "");
            win.update(cx, |s, _, cx| assert!(s.navigation_menu(cx).is_some()))
                .unwrap();
            any.update(cx, |_, w, cx| {
                w.dispatch_keystroke(gpui::Keystroke::parse("escape").unwrap(), cx)
            })
            .unwrap();
            draw(cx, "");
            win.update(cx, |s, _, cx| assert!(s.navigation_menu(cx).is_none()))
                .unwrap();
            win.update(cx, |s, _, cx| {
                s.pending_online = Some(crate::catalog::fixture("qq", "1", "海风", "Forma", 187.));
                s.immersive.dock.phase = 1.9;
                cx.notify();
            })
            .unwrap();
            draw(cx, "loading");
            win.update(cx, |s, _, _| s.reduced = false).unwrap();
            frames(cx, 13, "loading-motion");
            win.update(cx, |s, _, cx| {
                s.reduced = true;
                assert_eq!(s.immersive.dock.loading.value(), 1.);
                s.pending_online = None;
                s.open_search(cx);
                s.search = "海风".into();
                s.search_input
                    .update(cx, |input, cx| input.set_query("海风", cx));
                s.commit_search(cx);
                s.search_loading = true;
                s.result_query = s.search.clone();
            })
            .unwrap();
            draw(cx, "search");
            win.update(cx, |s, _, _| s.reduced = false).unwrap();
            frames(cx, 14, "search-motion");
            // Allow the local search future to publish its result before
            // finishing the simulated platform request.
            for _ in 0..50 {
                if !win.update(cx, |s, _, _| s.local_search_pending()).unwrap() {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(10))
                    .await;
            }
            win.update(cx, |s, _, cx| {
                assert_eq!(s.immersive.dock.loading.value(), 0.);
                assert_eq!(s.immersive.dock.search.value(), 1.);
                s.search_loading = false;
                s.search_local = vec![0];
                s.local_result_mix.jump_to(1.);
                cx.notify();
            })
            .unwrap();
            frames(cx, 15, "search-finished");
            win.update(cx, |s, _, cx| {
                assert_eq!(s.immersive.dock.search.value(), 0.);
                s.close_search(cx);
            })
            .unwrap();
            // Exercise the real dock and download queue without contacting a provider.
            let (tx, requests) = std::sync::mpsc::channel();
            let (playback, _controls) = std::sync::mpsc::channel();
            let (_events, rx) = std::sync::mpsc::channel();
            win.update(cx, |s, _, cx| {
                s.reduced = true;
                s.netease = Some(crate::netease::Worker::fixture(tx, playback, rx));
                s.sources.selection.added = vec!["qq".into()];
                s.now_online = Some(crate::state::NowPlaying {
                    title: "天光 · 海风电车".into(),
                    artist: "Forma".into(),
                    provider: Some("qq".into()),
                    id: Some("dock123".into()),
                    preview: false,
                    path: PathBuf::new(),
                });
                cx.notify();
            })
            .unwrap();
            draw(cx, "");
            draw(cx, "download-narrow");
            let online = Layout::new(small.width.into(), true, true);
            let download = point(
                small_play.x + px(online.track + 1.5 * online.target - online.width / 2.),
                small_play.y,
            );
            click(cx, download);
            draw(cx, "download-queued");
            assert!(
                requests
                    .try_iter()
                    .any(|req| matches!(req, crate::netease::Req::Download(work)
                if work.spec.target.id() == "dock123" && work.spec.target.provider() == "qq"))
            );
            // The mini player must still be clickable at minimum width, next to
            // the control center, even in an audition without the desktop shell.
            let mini = point(gear.x - px(online.target), gear.y);
            click(cx, mini);
            draw(cx, "mini");
            win.update(cx, |_, w, cx| {
                assert!(crate::desktop::mini_open(cx));
                assert!(!crate::desktop::settings_available(cx));
                crate::desktop::toggle_mini(w, cx);
            })
            .unwrap();
            draw(cx, "");
            win.update(cx, |_, _, cx| assert!(!crate::desktop::mini_open(cx)))
                .unwrap();
            passed.set(true);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(done.get());
}
