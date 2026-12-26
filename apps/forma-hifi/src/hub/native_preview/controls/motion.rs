//! Run alone with FORMA_UI_FRAMES set to the output directory. Set
//! FORMA_UI_DARK=1 to start and finish in the dark theme. FORMA_UI_TOUR=1
//! exercises the navigation popover, settings sidebar and control centre.
use super::*;
use forma_audio::ReplayGainMode;
use gpui::{InputEvent, MouseButton, MouseMoveEvent, MouseUpEvent};
use std::{
    io::Write,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    sync::mpsc::{TrySendError, sync_channel},
    thread,
    time::Instant,
};

pub(super) const FPS: usize = 60;
const FRAMES: usize = FPS * 13;

#[derive(Debug, Clone, Copy)]
enum Change {
    Preset(&'static str),
    Equalizer(bool),
    Crossfeed(bool),
    PreventClipping(bool),
    Gain(ReplayGainMode),
    Reset,
    Menu,
    Section(usize),
    Centre(Option<usize>),
    Quality(usize),
    Light(bool),
}

// Pointer-down time in milliseconds and logical points on the 1240 × 820
// canvas. Approach, hold and move away on separate rendered frames.
fn script(light: bool, tour: bool) -> [(u64, f32, f32, Change); 15] {
    use Change::*;
    if tour {
        return [
            (500, 131., 19., Menu),
            (1490, 447., 199., Section(0)),
            (2530, 142., 307., Section(2)),
            (3390, 142., 345., Section(3)),
            (4240, 142., 232., Section(1)),
            (5080, 1206., 766., Centre(Some(2))),
            (6030, 944., 133., Centre(Some(1))),
            (6890, 1176., 133., Centre(Some(4))),
            (7840, 1018., 178., Quality(1)),
            (8410, 1148., 178., Quality(2)),
            (8740, 1018., 178., Quality(1)),
            (9070, 888., 178., Quality(0)),
            (9990, 1198., 85., Centre(None)),
            (11000, 1097., 331., Crossfeed(true)),
            (11880, 1097., 331., Crossfeed(false)),
        ];
    }
    [
        (620, 871., 189., Preset("暖声")),
        (1420, 976., 189., Preset("人声")),
        (2220, 1081., 189., Preset("Harman")),
        (3050, 976., 260., Gain(ReplayGainMode::Track)),
        (3700, 1081., 260., Gain(ReplayGainMode::Album)),
        (4400, 1097., 331., Crossfeed(true)),
        (5300, 1097., 331., Crossfeed(false)),
        (6050, 1097., 402., PreventClipping(false)),
        (6750, 1097., 402., PreventClipping(true)),
        (7450, 419., 485., Equalizer(false)),
        (8150, 419., 485., Equalizer(true)),
        (8870, 1087., 115., Reset),
        (9850, 142., 307., Section(2)),
        (10700, if light { 650. } else { 571. }, 307., Light(!light)),
        (11800, if light { 571. } else { 650. }, 307., Light(light)),
    ]
}

fn curve_at_target(s: &AppState) -> bool {
    assert_eq!(s.eq_visual_gains.len(), 10);
    assert_eq!(s.eq_visual_gains.len(), s.dsp.bands.len());
    s.eq_visual_gains
        .iter()
        .zip(&s.dsp.bands)
        .all(|(motion, band)| (motion.value() - band.gain_db).abs() < 0.01)
        && (s.eq_visual_preamp.value() - s.dsp.preamp_db).abs() < 0.01
}

impl Change {
    fn check(self, s: &AppState) {
        match self {
            Self::Preset(name) => {
                assert!(s.dsp.peq_enabled);
                assert_eq!(s.dsp.peq_preset_name, name);
            }
            Self::Equalizer(on) => assert_eq!(s.dsp.peq_enabled, on),
            Self::Crossfeed(on) => {
                assert_eq!(s.dsp.crossfeed != forma_audio::CrossfeedMode::Off, on)
            }
            Self::PreventClipping(on) => assert_eq!(s.dsp.rg_prevent_clipping, on),
            Self::Gain(mode) => assert_eq!(s.dsp.replay_gain, mode),
            Self::Reset => assert!(
                !s.dsp.peq_enabled
                    && s.dsp.preamp_db == 0.
                    && s.dsp.bands.iter().all(|b| b.gain_db == 0.)
            ),
            Self::Menu => assert!(s.library_nav.menu.is_some()),
            Self::Section(index) => {
                assert!(s.library_nav.menu.is_none() && s.hub_page_open);
                assert_eq!(s.settings_section, index);
            }
            Self::Centre(tab) => {
                assert_eq!(s.immersive.sheet_open.then_some(s.immersive.sheet_tab), tab)
            }
            Self::Quality(index) => {
                assert!(s.immersive.sheet_open && s.immersive.sheet_tab == 4);
                assert_eq!(s.immersive.quality_subtab, index);
            }
            Self::Light(light) => assert_eq!(s.theme_light, light),
        }
        if matches!(self, Self::Preset(_) | Self::Reset) {
            assert!(
                !curve_at_target(s),
                "{self:?} snapped to the target on release"
            );
        }
    }
}

// The renderer timestamps each sample. A missing slot holds the previous
// image instead of stretching the whole video when a readback runs late.
pub(super) fn encode(
    path: PathBuf,
    first: image::RgbaImage,
    rx: std::sync::mpsc::Receiver<(usize, Vec<u8>)>,
    frames: usize,
) {
    let dimensions = format!("{}x{}", first.width(), first.height());
    let mut child = Command::new("ffmpeg")
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "rawvideo",
            "-framerate",
            &FPS.to_string(),
            "-pix_fmt",
            "rgba",
            "-s",
            &dimensions,
            "-i",
            "pipe:0",
            "-an",
            "-c:v",
            "libx264",
            "-preset",
            "fast",
            "-crf",
            "13",
            "-threads",
            "4",
            // At 125% scale the last scanline is odd. Preserve native pixels.
            "-vf",
            concat!(
                "crop=trunc(iw/2)*2:trunc(ih/2)*2:0:0,",
                "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,",
                "setparams=range=tv:color_primaries=bt709:color_trc=bt709:colorspace=bt709"
            ),
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .expect("ffmpeg on PATH");
    let mut pipe = child.stdin.take().unwrap();
    let mut last = first.into_raw();
    let mut start = 0;
    for (end, image) in rx.into_iter().chain([(frames, Vec::new())]) {
        for _ in start..end {
            pipe.write_all(&last).unwrap();
        }
        start = end;
        last = image;
    }
    drop(pipe);
    assert!(child.wait().unwrap().success());
}

#[test]
#[ignore = "hidden Windows renderer and ffmpeg, dedicated process"]
fn render_ceramic_motion() {
    let out = PathBuf::from(std::env::var_os("FORMA_UI_FRAMES").unwrap());
    std::fs::create_dir_all(&out).unwrap();
    let light = std::env::var("FORMA_UI_DARK").as_deref() != Ok("1");
    let tour = std::env::var("FORMA_UI_TOUR").as_deref() == Ok("1");
    let path = out.join(if tour {
        if light {
            "menus-light.mp4"
        } else {
            "menus-dark.mp4"
        }
    } else if light {
        "ceramic-light.mp4"
    } else {
        "ceramic-dark.mp4"
    });
    let done = Rc::new(Cell::new(false));
    let finish = done.clone();
    let additions = Rc::new(Cell::new(Vec::new()));
    let record = additions.clone();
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
            // AppState::new already uses NullSink and no provider in tests.
            assert!(s.netease.is_none());
            s.scan_rx = None;
            s.output_list_loading = true;
            s.preview_queue_store(root.path());
            Language::Chinese.apply();
            edition::seed(s, cx);
            s.toast = forma_ui::ToastState::new();
            s.theme_light = light;
            s.reduced = true;
            s.preview_controls(w, cx);
            assert!(s.hub_page_open && s.settings_section == 1);
            w.resize(size(px(1240.), px(820.)));
        })
        .unwrap();
        cx.spawn(async move |cx| {
            let _root = root;
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            any.update(cx, |_, w, cx| w.bounds_changed(cx)).unwrap();
            win.update(cx, |s, _, cx| {
                for _ in 0..36 {
                    s.hub_tick(1. / 60., cx);
                }
                // AppState::render advances hub and EQ once per draw using
                // Instant::now(). Leave the fixed-frame override disabled.
                s.capture_step = None;
                s.reduced = false;
            })
            .unwrap();
            // The left gutter stays blank on both settings pages.
            let rest = point(px(18.), px(410.));
            let first = any
                .update(cx, |_, w, cx| {
                    w.dispatch_event(
                        MouseMoveEvent {
                            position: rest,
                            pressed_button: None,
                            modifiers: Default::default(),
                        }
                        .to_platform_input(),
                        cx,
                    );
                    for _ in 0..4 {
                        w.refresh();
                        w.draw(cx).clear(cx);
                    }
                    let size = w.viewport_size();
                    assert!(
                        (size.width - px(1240.)).abs() < px(1.)
                            && (size.height - px(820.)).abs() < px(1.)
                    );
                    w.render_to_image().unwrap()
                })
                .unwrap();
            // Opening the multilingual font specimen must not register
            // faces in the middle of an input frame.
            let before = tour.then(|| cx.update(|cx| cx.text_system().all_font_names()));

            let dimensions = first.dimensions();
            let (tx, rx) = sync_channel(10);
            let encoder = thread::spawn(move || encode(path, first, rx, FRAMES));
            let taps = script(light, tour);
            let mut times = Vec::with_capacity(FRAMES);
            let mut stage = 0;
            let mut position = rest;
            let (mut next, mut samples) = (1, 1);
            let clock = Instant::now();
            while next < FRAMES {
                let due = Duration::from_secs_f64(next as f64 / FPS as f64);
                if let Some(delay) = due.checked_sub(clock.elapsed()) {
                    cx.background_executor().timer(delay).await;
                }
                let now = clock.elapsed();
                let slot = ((now.as_secs_f64() * FPS as f64) as usize).clamp(next, FRAMES - 1);
                let mut pressed = None;
                let mut released = None;
                let frame = any
                    .update(cx, |_, w, cx| {
                        while let Some(&(time, x, y, change)) = taps.get(stage / 4) {
                            let step = stage % 4;
                            let schedule = if tour {
                                [time - 100, time, time + 100, time + 200]
                            } else {
                                [time - 150, time, time + 120, time + 340]
                            };
                            if now.as_millis() < schedule[step] as u128 {
                                break;
                            }
                            let button = MouseButton::Left;
                            let modifiers = Default::default();
                            let input = match step {
                                1 => MouseDownEvent {
                                    button,
                                    position,
                                    modifiers,
                                    click_count: 1,
                                    first_mouse: false,
                                }
                                .to_platform_input(),
                                2 => MouseUpEvent {
                                    button,
                                    position,
                                    modifiers,
                                    click_count: 1,
                                }
                                .to_platform_input(),
                                _ => {
                                    position = if step == 0 { point(px(x), px(y)) } else { rest };
                                    MouseMoveEvent {
                                        position,
                                        pressed_button: None,
                                        modifiers,
                                    }
                                    .to_platform_input()
                                }
                            };
                            w.dispatch_event(input, cx);
                            if step == 1 {
                                pressed = Some(change);
                            } else if step == 2 {
                                println!("{time} ms {change:?} at {position:?}");
                                released = Some(change);
                            }
                            stage += 1;
                        }
                        let input = clock.elapsed();
                        w.refresh();
                        w.draw(cx).clear(cx);
                        let drawn = clock.elapsed();
                        let image = w.render_to_image().unwrap();
                        let read = clock.elapsed();
                        if released.is_some() || read - now > Duration::from_millis(16) {
                            println!("frame {now:?} input {:?}, draw {:?}, readback {:?}", input-now, drawn-input, read-drawn);
                        }
                        image
                    })
                    .unwrap();
                // The previous curve must finish moving before the next press.
                if let Some(change) = pressed {
                    win.update(cx, |s, _, _| {
                        assert!(curve_at_target(s), "EQ still moving before {change:?}");
                    })
                    .unwrap();
                }
                if let Some(change) = released {
                    win.update(cx, |s, _, _| change.check(s)).unwrap();
                }
                assert_eq!(frame.dimensions(), dimensions);
                times.push((clock.elapsed() - now, now));
                match tx.try_send((slot, frame.into_raw())) {
                    Ok(()) => samples += 1,
                    Err(TrySendError::Full(_)) => (),
                    Err(TrySendError::Disconnected(_)) => panic!("ffmpeg stopped"),
                }
                next = slot + 1;
            }
            drop(tx);
            times.sort_unstable();
            let p95 = times[times.len() * 95 / 100].0;
            let (worst, at) = times.last().unwrap();
            println!(
                "{dimensions:?} {samples}/{FRAMES} frames, draw + readback p95 {p95:?}, longest {worst:?} at {at:?}, capture {:?}",
                clock.elapsed()
            );
            encoder.join().unwrap();
            assert_eq!(stage, taps.len() * 4);
            if let Some(before) = before {
                let after = cx.update(|cx| cx.text_system().all_font_names());
                record.set(after.into_iter().filter(|f| !before.contains(f)).collect());
            }
            win.update(cx, |s, _, _| assert!(s.netease.is_none()))
                .unwrap();
            finish.set(true);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(done.get());
    let added = additions.take();
    assert!(
        added.is_empty(),
        "fonts first loaded during menu motion: {added:?}"
    );
}
