//! Drive the catalogue's actual focus targets, instead of animating stills.
//! Keep the scripted actions identical in the short validation and the recording.
use super::*;
use gpui::{ScrollDelta, ScrollEvent};

#[test]
#[ignore = "dedicated Windows process, set FORMA_UI_FRAMES, optionally FORMA_UI_BENCH_FILM"]
fn render_catalogue_tour() {
    let out = PathBuf::from(std::env::var_os("FORMA_UI_FRAMES").expect("output directory"));
    std::fs::create_dir_all(&out).unwrap();
    let film = std::env::var_os("FORMA_UI_BENCH_FILM").is_some();
    let done = Rc::new(Cell::new(false));
    let finish = done.clone();
    gpui_platform::application().run(move |cx| {
        let win = cx
            .open_window(
                WindowOptions {
                    show: false,
                    focus: false,
                    titlebar: None,
                    ..Default::default()
                },
                |_, cx| cx.new(Showcase::new),
            )
            .unwrap();
        let any: gpui::AnyWindowHandle = win.into();
        win.update(cx, |s, w, cx| {
            s.bench.enabled = true;
            s.page = TRANSPORT;
            s.light = true;
            s.reduced = false;
            s.apply_palette(cx);
            s.apply_reduced(cx);
            s.nav_focus.focus(w, cx);
            w.resize(size(px(1240.), px(820.)));
            cx.notify();
        })
        .unwrap();
        cx.spawn(async move |cx| {
            cx.background_executor()
                .timer(Duration::from_millis(140))
                .await;
            let (width, height) = any
                .update(cx, |_, w, cx| {
                    w.bounds_changed(cx);
                    draw(w, cx);
                    event(Move::Hover, point(px(2.), px(2.)), w, cx);
                    draw(w, cx);
                    w.render_to_image().unwrap().dimensions()
                })
                .unwrap();
            let mut video = film.then(|| encoder(&out, width, height));
            let mut frames = 0;
            let mut hold = |cx: &mut AsyncApp, n: usize| {
                let n = if film { n } else { n.clamp(1, 7) };
                for _ in 0..n {
                    let start = Instant::now();
                    any.update(cx, |_, w, cx| {
                        draw(w, cx);
                        if let Some(video) = &mut video {
                            let frame = w.render_to_image().unwrap();
                            video
                                .stdin
                                .as_mut()
                                .unwrap()
                                .write_all(frame.as_raw())
                                .unwrap();
                        }
                    })
                    .unwrap();
                    frames += 1;
                    // Springs advance in wall time even if this run skips encoding.
                    let interval = if film {
                        Duration::from_nanos(16_666_667)
                    } else {
                        Duration::from_millis(22)
                    };
                    std::thread::sleep(interval.saturating_sub(start.elapsed()));
                }
            };
            let save = |cx: &mut AsyncApp, name: &str| {
                any.update(cx, |_, w, cx| {
                    draw(w, cx);
                    w.render_to_image()
                        .unwrap()
                        .save(out.join(format!("{name}.png")))
                        .unwrap();
                })
                .unwrap();
            };
            let key = |cx: &mut AsyncApp, name: &'static str| {
                any.update(cx, |_, w, cx| {
                    let keystroke = Keystroke::parse(name).unwrap();
                    w.dispatch_keystroke(keystroke.clone(), cx);
                    w.dispatch_event(KeyUpEvent { keystroke }.to_platform_input(), cx);
                    draw(w, cx);
                })
                .unwrap();
            };
            let focus = |cx: &mut AsyncApp, id: &str| {
                win.update(cx, |s, w, cx| s.bank.get(id, cx).focus(w, cx))
                    .unwrap();
                any.update(cx, |_, w, cx| draw(w, cx)).unwrap();
            };
            let navigate = |cx: &mut AsyncApp, page: usize| {
                focus(cx, "bench.nav");
                key(cx, "down");
                win.update(cx, |s, _, _| assert_eq!(s.page, page, "navigate to {page}"))
                    .unwrap();
            };
            hold(cx, 28);
            focus(cx, "bench.play.1");
            key(cx, "space");
            hold(cx, 54);
            win.update(cx, |s, _, _| assert!(s.bench.transport.playing))
                .unwrap();
            key(cx, "space");
            hold(cx, 18);
            focus(cx, "bench.play.2");
            key(cx, "enter");
            hold(cx, 25);
            focus(cx, "bench.preset.2");
            for name in ["left", "down", "right"] {
                key(cx, name);
                hold(cx, 21);
            }
            win.update(cx, |s, w, cx| {
                assert!(s.bank.get("bench.preset.5", cx).is_focused(w));
                assert_eq!(s.bench.transport.song, 1);
            })
            .unwrap();
            save(cx, "01-playback");
            navigate(cx, 1);
            hold(cx, 27);
            focus(cx, "ctl.run");
            key(cx, "space");
            hold(cx, 17);
            focus(cx, "ctl.toggle");
            key(cx, "space");
            hold(cx, 25);
            focus(cx, "ctl.check");
            key(cx, "space");
            hold(cx, 23);
            focus(cx, "ctl.radio");
            key(cx, "right");
            hold(cx, 24);
            win.update(cx, |s, _, _| {
                assert_eq!(
                    (
                        s.controls.clicks,
                        s.controls.checked,
                        s.controls.enabled,
                        s.controls.density
                    ),
                    (1, true, false, 2)
                );
            })
            .unwrap();
            save(cx, "02-selection");
            for _ in 0..18 {
                any.update(cx, |_, w, cx| {
                    w.dispatch_event(
                        ScrollEvent {
                            position: point(px(773.), px(648.)),
                            delta: ScrollDelta::Pixels(point(px(0.), px(-20.))),
                            ..Default::default()
                        }
                        .to_platform_input(),
                        cx,
                    );
                })
                .unwrap();
                hold(cx, 1);
            }
            hold(cx, 15);
            focus(cx, "ctl.select");
            key(cx, "enter");
            hold(cx, 24);
            win.update(cx, |s, _, _| assert!(s.controls.select_open))
                .unwrap();
            key(cx, "down");
            hold(cx, 18);
            save(cx, "03-dropdown");
            win.update(cx, |s, _, _| {
                assert!(s.controls.select_open);
                assert_eq!(s.controls.target, Some(0));
                assert_eq!(s.controls.select_highlight, Some(1));
            })
            .unwrap();
            key(cx, "enter");
            hold(cx, 24);
            key(cx, "space");
            hold(cx, 13);
            key(cx, "end");
            hold(cx, 18);
            key(cx, "escape");
            hold(cx, 16);
            win.update(cx, |s, w, cx| {
                assert!(!s.controls.select_open);
                assert_eq!(s.controls.target, Some(1));
                assert!(s.controls.select_highlight.is_none());
                s.controls.input.read(cx).focus_handle().focus(w, cx);
            })
            .unwrap();
            hold(cx, 9);
            for k in ["f", "o", "r", "m", "a"] {
                key(cx, k);
                hold(cx, 6);
            }
            win.update(cx, |s, _, cx| {
                assert_eq!(s.controls.input.read(cx).value(), "forma")
            })
            .unwrap();
            save(cx, "04-input");
            hold(cx, 16);
            focus(cx, "ctl.select");
            key(cx, "enter");
            key(cx, "down");
            hold(cx, 20);
            navigate(cx, 4);
            win.update(cx, |s, _, _| {
                assert!(!s.controls.select_open);
                assert!(s.controls.select_highlight.is_none());
                assert_eq!(s.controls.target, Some(1));
            })
            .unwrap();
            hold(cx, 25);
            for id in ["data.list", "data.table", "data.tree"] {
                focus(cx, id);
                for _ in 0..2 {
                    key(cx, "down");
                    hold(cx, 15);
                }
            }
            win.update(cx, |s, _, _| {
                assert_eq!(s.data.list_selected, Some(2));
                assert_eq!(s.data.table_selected, Some(2));
                assert_ne!(s.data.tree_selected, Some(0));
            })
            .unwrap();
            save(cx, "05-data");
            navigate(cx, 5);
            hold(cx, 24);
            for (i, name) in [
                (0, "06-dialog"),
                (1, "06-popover"),
                (2, "07-menu"),
                (3, "08-search"),
                (4, "09-floating"),
            ] {
                focus(cx, &format!("overlay.trigger.{i}"));
                key(cx, "enter");
                hold(cx, 32);
                win.update(cx, |s, _, cx| {
                    assert!(s.overlay.states[i].read(cx).is_visible())
                })
                .unwrap();
                if i == 3 {
                    for k in ["d", "a", "r", "k"] {
                        key(cx, k);
                        hold(cx, 5);
                    }
                }
                if i == 2 {
                    key(cx, "down");
                    hold(cx, 12);
                }
                save(cx, name);
                key(cx, if i == 3 { "enter" } else { "escape" });
                hold(cx, 35);
                // Wait for the exit spring and its real focus-return callback.
                for _ in 0..60 {
                    let visible = win
                        .update(cx, |s, _, cx| s.overlay.states[i].read(cx).is_visible())
                        .unwrap();
                    if !visible {
                        break;
                    }
                    hold(cx, 1);
                }
                win.update(cx, |s, w, cx| {
                    assert!(
                        !s.overlay.states[i].read(cx).is_visible(),
                        "overlay {i} still up"
                    );
                    assert!(
                        s.bank.get(format!("overlay.trigger.{i}"), cx).is_focused(w),
                        "lost focus {i}"
                    );
                })
                .unwrap();
            }
            win.update(cx, |s, _, _| assert!(!s.light)).unwrap();
            navigate(cx, 3);
            hold(cx, 24);
            focus(cx, "st.more");
            key(cx, "enter");
            hold(cx, 32);
            focus(cx, "st.toast.show");
            key(cx, "enter");
            hold(cx, 32);
            win.update(cx, |s, _, _| assert!(s.feedback.toast.is_visible()))
                .unwrap();
            save(cx, "10-feedback");
            hold(cx, 10);
            navigate(cx, 2);
            hold(cx, 23);
            focus(cx, "ico.inbutton");
            key(cx, "space");
            hold(cx, 24);
            navigate(cx, 8);
            hold(cx, 21);
            focus(cx, "mo.right");
            key(cx, "enter");
            hold(cx, 41);
            win.update(cx, |s, _, _| assert_eq!(s.motion.spring.target, 1.))
                .unwrap();
            focus(cx, "mo.left");
            key(cx, "enter");
            hold(cx, 37);
            save(cx, "11-spring");
            navigate(cx, 0);
            hold(cx, 34);
            navigate(cx, 6);
            hold(cx, 36);
            navigate(cx, MATERIAL_PAGE);
            hold(cx, 49);
            save(cx, "12-lab");
            key(cx, "enter");
            hold(cx, 38);
            win.update(cx, |s, _, _| assert_eq!(s.page, AUDIO)).unwrap();
            drop(hold);
            if let Some(mut child) = video {
                drop(child.stdin.take());
                assert!(child.wait().unwrap().success());
                std::fs::rename(out.join("controls.mp4"), out.join("catalogue.mp4")).unwrap();
                eprintln!("recorded {frames} frames");
            }
            // The overview contains a spatial card and an explicit Enter
            // button. Check both routes beyond the recorded tour.
            for via_button in [false, true] {
                win.update(cx, |s, w, cx| s.open_bench(0, w, cx)).unwrap();
                any.update(cx, |_, w, cx| draw(w, cx)).unwrap();
                focus(cx, "bench.theme");
                key(cx, "tab");
                key(cx, "end");
                key(cx, "left");
                win.update(cx, |s, _, _| assert_eq!(s.overview.selected, Some(7)))
                    .unwrap();
                if via_button {
                    focus(cx, "overview.enter");
                }
                key(cx, "enter");
                any.update(cx, |_, w, cx| draw(w, cx)).unwrap();
                win.update(cx, |s, w, cx| {
                    assert_eq!(s.page, MATERIAL_PAGE);
                    assert!(s.bank.get("mat.return", cx).is_focused(w));
                })
                .unwrap();
                key(cx, "enter");
                win.update(cx, |s, w, cx| {
                    assert_eq!(s.page, AUDIO);
                    assert!(s.bank.get("bench.nav", cx).is_focused(w));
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
