//! Windows-only integration check and optional recording from this view's GPUI texture.
//! Mouse and keyboard events are private to this hidden window.
mod tour;

use super::*;
use gpui::{
    App, AsyncApp, Bounds, InputEvent, KeyUpEvent, Keystroke, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, WindowOptions, point, size,
};
use std::{
    io::Write,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

#[derive(Default, Clone)]
pub(super) struct HitMap(Rc<Cell<[Bounds<Pixels>; 14]>>);
impl HitMap {
    pub fn store(&self, row: Div, map: &[(usize, usize)]) -> Div {
        let hits = self.0.clone();
        let map = map.to_vec();
        row.on_children_prepainted(move |rects, _, _| {
            let mut next = hits.get();
            for &(i, j) in &map {
                next[j] = rects[i];
            }
            hits.set(next);
        })
    }
}

fn draw(w: &mut Window, cx: &mut App) {
    w.refresh();
    w.draw(cx).clear(cx);
}

fn encoder(out: &Path, width: u32, height: u32) -> Child {
    Command::new("ffmpeg").creation_flags(0x08000000)
        .args(["-hide_banner", "-v", "error", "-y", "-f", "rawvideo", "-framerate", "60",
            "-pixel_format", "rgba", "-video_size", &format!("{width}x{height}"), "-i", "pipe:0",
            "-vf", "crop=trunc(iw/2)*2:trunc(ih/2)*2:0:0,scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,setparams=range=tv:color_primaries=bt709:color_trc=bt709:colorspace=bt709",
            "-an", "-c:v", "libx264", "-threads", "4", "-crf", "13", "-preset", "fast", "-movflags", "+faststart"])
        .arg(out.join("controls.mp4")).stdin(Stdio::piped()).spawn().expect("ffmpeg on PATH")
}

#[derive(Clone, Copy)]
enum Move {
    Hover,
    Press,
    Drag,
    Release,
    Wait,
}

fn event(m: Move, position: Point<Pixels>, w: &mut Window, cx: &mut App) {
    let modifiers = Default::default();
    let button = MouseButton::Left;
    let e = match m {
        Move::Hover | Move::Drag => MouseMoveEvent {
            position,
            modifiers,
            pressed_button: matches!(m, Move::Drag).then_some(button),
        }
        .to_platform_input(),
        Move::Press => MouseDownEvent {
            button,
            position,
            modifiers,
            click_count: 1,
            first_mouse: false,
        }
        .to_platform_input(),
        Move::Release => MouseUpEvent {
            button,
            position,
            modifiers,
            click_count: 1,
        }
        .to_platform_input(),
        Move::Wait => return,
    };
    w.dispatch_event(e, cx);
}

#[test]
#[ignore = "dedicated hidden Windows window, set FORMA_UI_FRAMES and optionally FORMA_UI_BENCH_FILM"]
fn render_control_bench() {
    let out = PathBuf::from(std::env::var_os("FORMA_UI_FRAMES").expect("output directory"));
    std::fs::create_dir_all(&out).unwrap();
    let movie = std::env::var_os("FORMA_UI_BENCH_FILM").is_some();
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
            s.page = AUDIO;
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
            let key = |cx: &mut AsyncApp, name: &'static str| {
                any.update(cx, |_, w, cx| {
                    let keystroke = Keystroke::parse(name).unwrap();
                    w.dispatch_keystroke(keystroke.clone(), cx);
                    w.dispatch_event(KeyUpEvent { keystroke }.to_platform_input(), cx);
                    draw(w, cx);
                })
                .unwrap();
            };
            let sound = |cx: &mut AsyncApp| win.update(cx, |s, _, _| s.bench.sound).unwrap();
            let draw_frame = |cx: &mut AsyncApp| any.update(cx, |_, w, cx| draw(w, cx)).unwrap();
            let save = |cx: &mut AsyncApp, file: &str| {
                any.update(cx, |_, w, cx| {
                    draw(w, cx);
                    w.render_to_image().unwrap().save(out.join(file)).unwrap()
                })
                .unwrap();
            };
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            let corner = point(px(2.), px(2.));
            let (width, height) = any
                .update(cx, |_, w, cx| {
                    w.bounds_changed(cx);
                    draw(w, cx);
                    event(Move::Hover, corner, w, cx);
                    draw(w, cx);
                    w.render_to_image().unwrap().dimensions()
                })
                .unwrap();
            let hits = win.update(cx, |s, _, _| s.bench.hits.0.get()).unwrap();
            eprintln!("real surface {width} x {height}; bounds: {hits:?}");
            for r in hits {
                assert!(r.size.width > px(12.) && r.size.height > px(10.) && r.bottom() < px(820.));
            }
            save(cx, "controls-light.png");
            let center = |i: usize| hits[i].center();
            let drag = |i: usize, x: f32, y: f32| center(i) + point(px(x), px(y));
            let gain = drag(0, 0., -32.);
            let pan = drag(1, 0., 58.);
            let plus = point(hits[4].right() - px(16.), center(4).y);
            let a = point(
                hits[11].left() + px(12.) + (hits[11].size.width - px(40.)) * (24. / 180.),
                center(11).y,
            );
            let b = point(
                hits[11].right() - px(12.) - (hits[11].size.width - px(40.)) * (38. / 180.),
                center(11).y,
            );
            let a_to = a + point(px(177.), px(0.));
            let b_to = b - point(px(90.), px(0.));
            let exchange = point(hits[8].right() - px(40.), center(8).y);
            let dark = point(hits[13].right() - px(30.), center(13).y);
            let reduce = point(hits[12].right() - px(22.), center(12).y);
            let mut film = movie.then(|| encoder(&out, width, height));
            let mut cursor = corner;
            let mut frames = 0;
            let mut step = |cx: &mut AsyncApp, m: Move, at: Point<Pixels>, count: u32| {
                let count = if movie {
                    count
                } else if matches!(m, Move::Drag) {
                    5
                } else {
                    1
                };
                let from = cursor;
                for f in 1..=count {
                    let stamp = Instant::now();
                    let t = f as f32 / count as f32;
                    let pos = from + (at - from) * (t * t * (3. - 2. * t));
                    any.update(cx, |_, w, cx| {
                        if f == 1 || matches!(m, Move::Hover | Move::Drag) {
                            event(m, pos, w, cx);
                        }
                        draw(w, cx);
                        if let Some(film) = &mut film {
                            let pic = w.render_to_image().unwrap();
                            assert_eq!(pic.dimensions(), (width, height));
                            film.stdin
                                .as_mut()
                                .unwrap()
                                .write_all(pic.as_raw())
                                .unwrap();
                        }
                    })
                    .unwrap();
                    frames += 1;
                    if movie {
                        std::thread::sleep(
                            Duration::from_nanos(16_666_667).saturating_sub(stamp.elapsed()),
                        );
                    }
                }
                cursor = at;
            };
            use Move::*;
            step(cx, Wait, corner, 32);
            step(cx, Hover, center(0), 18);
            step(cx, Press, center(0), 12);
            step(cx, Drag, gain, 40);
            step(cx, Release, gain, 18);
            let g = sound(cx).values[0];
            assert!(g > 0. && g < 12., "gain {g}");
            step(cx, Hover, plus, 16);
            step(cx, Press, plus, 10);
            assert_eq!(sound(cx).values[0], g);
            step(cx, Release, plus, 21);
            assert_eq!(sound(cx).values[0], g + 0.5);
            step(cx, Hover, center(1), 19);
            step(cx, Press, center(1), 9);
            step(cx, Drag, pan, 40);
            step(cx, Release, pan, 18);
            assert!(sound(cx).values[1] < 0.);
            step(cx, Hover, a, 16);
            step(cx, Press, a, 8);
            step(cx, Drag, a_to, 43);
            step(cx, Release, a_to, 15);
            assert!(sound(cx).range[0] > 40. && sound(cx).range[1] == 142.);
            step(cx, Hover, b, 16);
            step(cx, Press, b, 10);
            step(cx, Drag, b_to, 30);
            step(cx, Release, b_to, 12);
            assert!(sound(cx).range[1] < 142.);
            step(cx, Hover, exchange, 20);
            step(cx, Press, exchange, 11);
            step(cx, Release, exchange, 31);
            assert_eq!(sound(cx).mode, 2);
            save(cx, "controls-adjusted.png");
            for muted in [true, false] {
                step(cx, Hover, center(9), 10);
                step(cx, Press, center(9), 10);
                step(cx, Release, center(9), 38);
                assert_eq!(sound(cx).muted, muted);
            }
            step(cx, Hover, dark, 14);
            step(cx, Press, dark, 12);
            step(cx, Release, dark, 25);
            win.update(cx, |s, _, _| assert!(!s.light)).unwrap();
            step(cx, Hover, center(10), 18);
            step(cx, Press, center(10), 12);
            step(cx, Release, center(10), 27);
            step(cx, Hover, corner, 32);
            step(cx, Wait, corner, 20);
            assert_eq!(sound(cx), audio::Sound::default());
            drop(step);
            if let Some(mut child) = film {
                drop(child.stdin.take());
                assert!(child.wait().unwrap().success());
                eprintln!("recorded {frames} frames");
            }
            // Stills skip ramp frames. Settle the motor and peak indicators
            // before comparing the pointer to the final digital readout.
            win.update(cx, |s, _, cx| {
                s.reduced = true;
                s.apply_reduced(cx);
            })
            .unwrap();
            draw_frame(cx);
            win.update(cx, |s, _, cx| {
                s.reduced = false;
                s.apply_reduced(cx);
            })
            .unwrap();
            save(cx, "controls-dark.png");
            let click = |cx: &mut AsyncApp, position| {
                for m in [Hover, Press, Release] {
                    any.update(cx, |_, w, cx| {
                        event(m, position, w, cx);
                        draw(w, cx);
                    })
                    .unwrap();
                }
            };
            click(cx, reduce);
            win.update(cx, |s, w, cx| {
                assert!(s.reduced);
                s.bank.get("bench.step", cx).focus(w, cx);
            })
            .unwrap();
            key(cx, "up");
            assert_eq!(sound(cx).values[0], 0.5);
            key(cx, "end");
            assert_eq!(sound(cx).values[0], 12.);
            key(cx, "home");
            assert_eq!(sound(cx).values[0], -24.);
            win.update(cx, |s, w, cx| s.bank.get("bench.start", cx).focus(w, cx))
                .unwrap();
            key(cx, "end");
            assert_eq!(sound(cx).range, [141., 142.]);
            key(cx, "tab");
            key(cx, "end");
            assert_eq!(sound(cx).range, [141., 180.]);
            key(cx, "home");
            assert_eq!(sound(cx).range, [141., 142.]);
            win.update(cx, |s, w, cx| {
                s.light = true;
                s.apply_palette(cx);
                s.bank.get("bench.nav", cx).focus(w, cx);
            })
            .unwrap();
            draw_frame(cx);
            for (i, (page, _, _)) in PANE.into_iter().enumerate().skip(1) {
                key(cx, "down");
                win.update(cx, |s, _, _| assert_eq!(s.page, page, "destination {i}"))
                    .unwrap();
                save(cx, &format!("page-{page}.png"));
            }
            key(cx, "enter");
            win.update(cx, |s, w, cx| {
                assert_eq!(s.page, AUDIO, "return from material lab");
                s.open_bench(5, w, cx);
            })
            .unwrap();
            draw_frame(cx);
            for i in 0..5 {
                let id = format!("overlay.trigger.{i}");
                win.update(cx, |s, w, cx| s.bank.get(&id, cx).focus(w, cx))
                    .unwrap();
                draw_frame(cx);
                key(cx, "enter");
                draw_frame(cx);
                win.update(cx, |s, _, cx| {
                    assert!(
                        s.overlay.states[i].read(cx).is_visible(),
                        "open overlay {i}"
                    )
                })
                .unwrap();
                save(cx, &format!("overlay-{i}.png"));
                key(cx, "escape");
                for _ in 0..3 {
                    draw_frame(cx);
                }
                win.update(cx, |s, w, cx| {
                    assert!(
                        !s.overlay.states[i].read(cx).is_visible(),
                        "close overlay {i}"
                    );
                    assert!(s.bank.get(&id, cx).is_focused(w), "return focus to {id}");
                })
                .unwrap();
            }
            win.update(cx, |s, w, cx| s.activate_overlay(3, w, cx))
                .unwrap();
            draw_frame(cx);
            for k in ["d", "a", "r", "k"] {
                key(cx, k);
            }
            win.update(cx, |s, _, cx| {
                assert_eq!(s.overlay.search.read(cx).value(), "dark")
            })
            .unwrap();
            save(cx, "overlay-filter.png");
            key(cx, "enter");
            draw_frame(cx);
            win.update(cx, |s, w, cx| {
                assert!(!s.light && s.bank.get("overlay.trigger.3", cx).is_focused(w));
                s.open_bench(TRANSPORT, w, cx);
            })
            .unwrap();
            draw_frame(cx);
            win.update(cx, |s, w, cx| s.bank.get("bench.play.1", cx).focus(w, cx))
                .unwrap();
            draw_frame(cx);
            key(cx, "space");
            win.update(cx, |s, _, _| assert!(s.bench.transport.playing))
                .unwrap();
            cx.background_executor()
                .timer(Duration::from_millis(110))
                .await;
            draw_frame(cx);
            key(cx, "space");
            win.update(cx, |s, w, cx| {
                let t = &s.bench.transport;
                assert!(!t.playing && t.seconds > 42.);
                s.bank.get("bench.play.2", cx).focus(w, cx);
            })
            .unwrap();
            draw_frame(cx);
            key(cx, "enter");
            win.update(cx, |s, w, cx| {
                assert_eq!(s.bench.transport.song, 1);
                s.bank.get("bench.ruler", cx).focus(w, cx);
            })
            .unwrap();
            draw_frame(cx);
            key(cx, "end");
            key(cx, "left");
            win.update(cx, |s, w, cx| {
                assert_eq!(s.bench.transport.seconds, 215.);
                s.bank.get("bench.preset.2", cx).focus(w, cx);
            })
            .unwrap();
            draw_frame(cx);
            key(cx, "down");
            win.update(cx, |s, w, cx| {
                assert!(s.bank.get("bench.preset.5", cx).is_focused(w))
            })
            .unwrap();
            win.update(cx, |s, w, cx| s.bank.get("bench.level", cx).focus(w, cx))
                .unwrap();
            draw_frame(cx);
            key(cx, "end");
            key(cx, "left");
            win.update(cx, |s, w, cx| {
                assert!((s.bench.transport.volume - 0.99).abs() < 0.001);
                s.bank.get("bench.speaker", cx).focus(w, cx);
            })
            .unwrap();
            draw_frame(cx);
            key(cx, "space");
            win.update(cx, |s, _, _| assert_eq!(s.bench.transport.volume, 0.))
                .unwrap();
            draw_frame(cx);
            key(cx, "enter");
            win.update(cx, |s, _, _| {
                assert!((s.bench.transport.volume - 0.99).abs() < 0.001)
            })
            .unwrap();
            draw_frame(cx);
            save(cx, "playback-dark.png");
            win.update(cx, |s, w, cx| {
                s.open_bench(AUDIO, w, cx);
                s.light = true;
                s.apply_palette(cx);
                s.bench.sound = audio::Sound::default();
                s.nav_focus.focus(w, cx);
                w.resize(size(px(960.), px(640.)));
            })
            .unwrap();
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            any.update(cx, |_, w, cx| {
                w.bounds_changed(cx);
                draw(w, cx);
            })
            .unwrap();
            save(cx, "controls-compact.png");
            win.update(cx, |s, _, _| {
                let bounds = s.bench.hits.0.get();
                for pair in bounds[..4].windows(2) {
                    assert!(pair[0].right() <= pair[1].left());
                }
                assert!(bounds[11].right() < px(960.));
            })
            .unwrap();
            for (page, _, _) in PANE.into_iter().skip(1) {
                win.update(cx, |s, w, cx| s.open_bench(page, w, cx))
                    .unwrap();
                draw_frame(cx);
                save(cx, &format!("compact-{page}.png"));
            }
            finish.set(true);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(done.get());
}
