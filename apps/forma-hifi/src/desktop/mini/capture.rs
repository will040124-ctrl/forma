//! Isolated native acceptance checks. Never show the test windows on the desktop.
use super::*;
use gpui::{WindowOptions, size};

thread_local! {
    static TICKS: std::cell::RefCell<[Vec<Instant>;2]> = Default::default();
    static DRAWS: Cell<u32> = const { Cell::new(0) };
}

pub(super) fn record_draw() {
    DRAWS.set(DRAWS.get() + 1);
}

fn cpu_time() -> Duration {
    use windows::Win32::{
        Foundation::FILETIME,
        System::Threading::{GetCurrentProcess, GetProcessTimes},
    };
    let mut start = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut user = FILETIME::default();
    let mut kernel = FILETIME::default();
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut start,
            &mut exit,
            &mut kernel,
            &mut user,
        )
        .unwrap();
    }
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    Duration::from_nanos((ticks(user) + ticks(kernel)) * 100)
}

pub(super) fn record_frame(returning: bool) {
    TICKS.with_borrow_mut(|v| v[usize::from(returning)].push(Instant::now()));
}

pub(in crate::desktop) fn capture(cx: &mut App, out: PathBuf) {
    let desk = cx.global::<Desktop>();
    let main = desk.main;
    let parent: gpui::AnyWindowHandle = main.into();
    let settings: gpui::AnyWindowHandle = desk.settings.unwrap().into();
    settings
        .update(cx, |_, w, _| {
            w.resize(size(px(preferences::W), px(preferences::H)))
        })
        .unwrap();
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(130))
            .await;
        main.update(cx, |_, w, cx| {
            w.bounds_changed(cx);
            toggle_mini(w, cx)
        })
        .unwrap();
        let original = crate::i18n::current();
        let mut languages = vec![original];
        if std::env::var("FORMA_UI_EXTENDED").as_deref() == Ok("1") {
            languages.extend(crate::i18n::Language::ALL.into_iter().filter(|l| *l != original));
        }
        for language in languages {
            language.apply();
            let prefix = if language == original { String::new() } else { format!("{}-", language.code()) };
            for (handle, name) in [
                (parent, "mini"),
                (settings, "keys"),
                (parent, "mini-material"),
            ] {
                if name != "keys" {
                    let view = cx.update(|cx| cx.global::<Desktop>().mini.as_ref().unwrap().view.clone());
                    view.update(cx, |m, cx| {
                        m.editing = name == "mini-material";
                        cx.notify();
                    });
                }
                handle
                    .update(cx, |_, w, cx| {
                        for _ in 0..3 {
                            w.refresh();
                            w.draw(cx).clear(cx);
                        }
                        let image = w.render_to_image().unwrap();
                        let image = if name == "keys" {
                            image
                        } else {
                            let r = win_shell::visible_region(w).expect("missing compact region");
                            image::imageops::crop_imm(
                                &image,
                                r.left as u32,
                                r.top as u32,
                                (r.right - r.left) as u32,
                                (r.bottom - r.top) as u32,
                            )
                            .to_image()
                        };
                        println!("{name}: {}x{}", image.width(), image.height());
                        image.save(out.join(format!("{prefix}{name}.png"))).unwrap();
                        if name != "keys" {
                            assert_eq!(image.width(), (W * w.scale_factor()).round() as u32);
                            assert_eq!(image.height(), (H * w.scale_factor()).round() as u32);
                        }
                    })
                    .unwrap();
            }
        }
        original.apply();
        main.update(cx, |_, w, cx| toggle_mini(w, cx)).unwrap();
        parent
            .update(cx, |_, w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            })
            .unwrap();
        for width in [640., 1080.] {
            parent
                .update(cx, |_, w, _| w.resize(size(px(width), px(640.))))
                .unwrap();
            cx.background_executor()
                .timer(Duration::from_millis(110))
                .await;
            parent
                .update(cx, |_, w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx);
                    w.render_to_image()
                        .unwrap()
                        .save(out.join(format!("dock-{width}.png")))
                        .unwrap();
                })
                .unwrap();
        }
        // Step the production transition independently of the native timing
        // probe. Capture the full transparent surface, not just the card.
        let original_focus = main.update(cx, |s, w, cx| {
            s.reduced = false;
            s.hub_focus.focus(w, cx);
            toggle_mini(w, cx);
            s.hub_focus.clone()
        })
        .unwrap();
        parent
            .update(cx, |_, w, cx| {
                let mut center_alpha = Vec::new();
                // This point stays inside the player throughout the entire flight.
                let dx = (88. * w.scale_factor()).round() as u32;
                let dy = (76. * w.scale_factor()).round() as u32;
                for i in 0..=17 {
                    if i > 0 {
                        let m = cx.global_mut::<Desktop>().mini.as_mut().unwrap();
                        m.phase = i as f32 / 17.;
                        m.last = Some(Instant::now());
                    }
                    w.refresh();
                    w.draw(cx).clear(cx);
                    let m = cx.global::<Desktop>().mini.as_ref().unwrap();
                    assert_eq!(m.view.read(cx).focus.is_focused(w), m.phase >= 1.,
                        "only the settled mini player may own keyboard focus");
                    let frame = w.render_to_image().unwrap();
                    let (width, height) = frame.dimensions();
                    let alpha = frame.get_pixel(width - dx, height - dy)[3];
                    center_alpha.push(alpha);
                    if i == 17 {
                        let r = win_shell::visible_region(w).unwrap();
                        assert!(r.left > 0 && r.top > 0);
                        assert!(frame.get_pixel(110, 95)[3] < 16);
                        let [l, t, r, b] =
                            [r.left, r.top, r.right - 1, r.bottom - 1].map(|v| v as u32);
                        for (x, y) in [(l, t), (r, t), (l, b), (r, b)] {
                            assert!(
                                frame.get_pixel(x, y)[3] < 16,
                                "opaque landing corner at {x},{y}"
                            );
                        }
                    }
                    if i == 8 {
                        println!(
                            "midpoint {}x{} corner alpha={}",
                            frame.width(),
                            frame.height(),
                            frame.get_pixel(0, 0)[3]
                        );
                    }
                    frame
                        .save(out.join(format!("contract-{i:02}.png")))
                        .unwrap();
                }
                assert!(restore_main(cx));
                for i in 0..=17 {
                    let m = cx.global_mut::<Desktop>().mini.as_mut().unwrap();
                    m.phase = 1. - i as f32 / 17.;
                    m.last = Some(Instant::now());
                    w.refresh();
                    w.draw(cx).clear(cx);
                    if let Some(m) = &cx.global::<Desktop>().mini {
                        assert!(!m.view.read(cx).focus.contains_focused(w, cx),
                            "outgoing mini controls must not accept a key-up");
                    }
                    let frame = w.render_to_image().unwrap();
                    frame.save(out.join(format!("restore-{i:02}.png"))).unwrap();
                    if i == 0 {
                        assert!(frame.get_pixel(0, 0)[3] < 16, "opaque first restore frame");
                    }
                    let (width, height) = frame.dimensions();
                    let alpha = frame.get_pixel(width - dx, height - dy)[3];
                    center_alpha.push(alpha);
                }
                assert!(original_focus.is_focused(w), "restore the launching workspace");
                println!("transition alpha {center_alpha:?}");
                let floor = center_alpha[0].min(center_alpha[17]).saturating_sub(8);
                assert!(
                    center_alpha.iter().all(|a| *a >= floor),
                    "unexpected hole between the two surfaces: {center_alpha:?}"
                );
            })
            .unwrap();
        settings.update(cx, |_, w, _| w.remove_window()).unwrap();
        cx.update(|cx| cx.quit());
    })
    .detach();
}

/// Exercise the real main window and Win32 maximize/restore while DWM keeps
/// it off the user's desktop. No image readback inside the timed transitions.
#[test]
#[ignore = "needs Windows, desktop composition and a dedicated process"]
fn profile_mini_flight() {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::{
        Foundation::{HWND, RECT},
        Graphics::Dwm::*,
        UI::WindowsAndMessaging::*,
    };
    let tmp = tempfile::tempdir().unwrap();
    let done = Rc::new(Cell::new(false));
    let passed = done.clone();
    let inactive = std::env::var_os("FORMA_MINI_INACTIVE").is_some();
    let windowed = inactive || std::env::var_os("FORMA_MINI_WINDOWED").is_some();
    let drag = std::env::var_os("FORMA_MINI_DRAG").is_some();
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
                |_, cx| cx.new(|cx| AppState::new(cx, tmp.path().to_owned())),
            )
            .unwrap();
        crate::desktop::attach(main, Err("test".into()), cx);
        let hwnd = main
            .update(cx, |s, w, _| {
                s.scan_rx = None;
                s.netease = None;
                s.engine = forma_audio::Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
                s.reduced = false;
                let RawWindowHandle::Win32(h) = HasWindowHandle::window_handle(w).unwrap().as_raw()
                else {
                    unreachable!()
                };
                let hwnd = HWND(h.hwnd.get() as *mut _);
                let cloak = 1_u32;
                unsafe {
                    DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, (&raw const cloak).cast(), 4).unwrap();
                    let _ = ShowWindow(hwnd, if inactive { SW_SHOWNOACTIVATE } else if windowed { SW_SHOWNORMAL } else { SW_MAXIMIZE });
                }
                hwnd
            })
            .unwrap();
        cx.spawn(async move |cx| {
            let _tmp = tmp;
            let rect = || {
                let mut r = RECT::default();
                unsafe {
                    GetWindowRect(hwnd, &mut r).unwrap();
                }
                [r.left, r.top, r.right, r.bottom]
            };
            let zoom = || unsafe { IsZoomed(hwnd).as_bool() };
            let sample = std::env::var_os("FORMA_REEL_SAMPLE");
            cx.background_executor()
                .timer(Duration::from_millis(240))
                .await;
            if let Some(file) = &sample {
                let track = forma_library::read_track(&PathBuf::from(file)).unwrap();
                main.update(cx, |s, _, cx| {
                    s.tracks = vec![track];
                    s.rebuild_local_shelves();
                    s.play_index_in(0, false, cx);
                })
                .unwrap();
                cx.background_executor()
                    .timer(Duration::from_millis(350))
                    .await;
            }
            let start = main
                .update(cx, |s, w, cx| {
                    println!(
                        "start zoom={} active={} bounds={:?}",
                        zoom(),
                        w.is_window_active(),
                        rect()
                    );
                    let initial = (
                        rect(),
                        zoom(),
                        s.engine.snapshot().position,
                        w.viewport_size(),
                    );
                    toggle_mini(w, cx);
                    initial
                })
                .unwrap();
            cx.background_executor()
                .timer(Duration::from_millis(580))
                .await;
            if std::env::var_os("FORMA_MINI_STEADY").is_some() {
                for (playing, seconds) in [(true, 6), (false, 2)] {
                    if !playing {
                        main.update(cx, |s, _, _| s.engine.command(forma_audio::Command::Pause)).unwrap();
                    }
                    cx.background_executor().timer(Duration::from_millis(450)).await;
                    let initial = main.update(cx, |s, _, _| s.engine.snapshot()).unwrap();
                    assert_eq!(initial.playing, playing);
                    DRAWS.set(0);
                    let started = Instant::now();
                    let before = cpu_time();
                    cx.background_executor().timer(Duration::from_secs(seconds)).await;
                    let cpu = cpu_time() - before;
                    let elapsed = started.elapsed();
                    let draws = DRAWS.get();
                    let last = main.update(cx, |s, _, _| s.engine.snapshot()).unwrap();
                    println!("steady playing={playing} seconds={:.3} draws={draws} cpu_ms={:.2} delta={:.3} underruns={} duration={:.2}",
                        elapsed.as_secs_f64(), cpu.as_secs_f64()*1e3, last.position-initial.position, last.underruns-initial.underruns, initial.duration);
                    assert_eq!(last.underruns,initial.underruns);
                    if playing {
                        // NullSink sleeps per block and accumulates OS scheduling latency.
                        // Verify sustained progress and underruns rather than wall-clock sync.
                        assert!(last.playing && last.position-initial.position > 5.0);
                        // The lane moves much faster on a short audio sample.
                        // The tighter budget applies to full tracks at 100–125% scale.
                        let scale = main.update(cx, |_, w, _| w.scale_factor()).unwrap();
                        let max_draws = if initial.duration >= 180. && scale <= 1.25 { 33 } else { 62 };
                        assert!(draws <= max_draws, "mini redraw budget exceeded");
                        assert!(draws > 4);
                    } else {
                        assert_eq!(last.position, initial.position);
                        assert!(draws <= 1, "paused mini should idle");
                    }
                }
                main.update(cx, |s, _, _| s.engine.command(forma_audio::Command::Resume)).unwrap();
                cx.background_executor().timer(Duration::from_millis(240)).await;
            }
            if drag {
                let [x, y, _, _] = rect();
                unsafe {
                    SetWindowPos(
                        hwnd,
                        None,
                        x - 315,
                        y - 168,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                    )
                    .unwrap();
                }
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
                let [left, top, _, _] = rect();
                assert_eq!((left, top), (x - 315, y - 168));
            }
            let mut nc = 0_u32;
            unsafe {
                DwmGetWindowAttribute(hwnd, DWMWA_NCRENDERING_ENABLED, (&raw mut nc).cast(), 4)
                    .unwrap();
            }
            let small = main
                .update(cx, |s, w, cx| {
                    let v = w.viewport_size();
                    println!("return active={}", w.is_window_active());
                    if inactive {
                        assert!(!w.is_window_active());
                    }
                    println!(
                        "mini zoom={} nc={nc} bounds={:?} viewport={v:?} position={}",
                        zoom(),
                        rect(),
                        s.engine.snapshot().position
                    );
                    let r = win_shell::visible_region(w).expect("missing compact region");
                    println!("native region {r:?}");
                    let valid = !zoom()
                        && nc == 0
                        && cx.windows().len() == 1
                        && v == start.3
                        && r.left > 0
                        && r.top > 0
                        && ((r.right - r.left) as f32 - W * w.scale_factor()).abs() <= 1.
                        && ((r.bottom - r.top) as f32 - H * w.scale_factor()).abs() <= 1.;
                    let view = cx.global::<Desktop>().mini.as_ref().unwrap().view.clone();
                    view.update(cx, |_, cx| {
                        restore_main(cx);
                    });
                    valid
                })
                .unwrap();
            cx.background_executor()
                .timer(Duration::from_millis(600))
                .await;
            let restored = main
                .update(cx, |s, w, cx| {
                    let audio = s.engine.snapshot();
                    println!(
                        "restored zoom={} bounds={:?} position={}",
                        zoom(),
                        rect(),
                        audio.position
                    );
                    !mini_open(cx)
                        && win_shell::visible_region(w).is_none()
                        && w.viewport_size() == start.3
                        && cx.windows().len() == 1
                        && rect() == start.0
                        && zoom() == start.1
                        && start.1 != windowed
                        && (sample.is_none() || (audio.playing && audio.position > start.2 + 0.75))
                })
                .unwrap();
            let animated = TICKS.with_borrow(|legs| {
                let mut ok = true;
                for (i, times) in legs.iter().enumerate() {
                    let mut dt = times
                        .windows(2)
                        .map(|t| (t[1] - t[0]).as_secs_f64() * 1000.)
                        .collect::<Vec<_>>();
                    dt.sort_by(f64::total_cmp);
                    if dt.len() < 3 {
                        println!("leg {i} missing frames");
                        ok = false;
                        continue;
                    }
                    println!(
                        "leg {i} frames={} elapsed={:.1}ms median={:.2}ms p95={:.2}ms max={:.2}ms",
                        times.len(),
                        dt.iter().sum::<f64>(),
                        dt[dt.len() / 2],
                        dt[(dt.len() * 95).div_ceil(100) - 1],
                        dt[dt.len() - 1]
                    );
                }
                ok
            });
            passed.set(small && restored && animated);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(done.get());
}
