//! Native offscreen input, including cancellation and the transition from
//! a held control to a retained selection. Never open a physical audio sink.
mod faders;
mod steady;

use super::*;
use crate::state::RepeatMode;
use gpui::{InputEvent, PlatformInput};
use motion::FPS;
use std::{sync::mpsc::sync_channel, thread, time::Instant};

#[derive(Clone, Copy, Debug)]
enum Gesture {
    Move(f32, f32),
    Glide(f32, f32),
    Down,
    Up,
}

fn sequence() -> Vec<(usize, Gesture, &'static str)> {
    use Gesture::*;
    // Logical centres in the standard 1240 x 820 view. Captions and
    // shadows can move without moving any of these input coordinates.
    let gutter = Move(22., 411.);
    vec![
        (28, gutter, "00-rest"),
        (19, Move(139., 232.), "01-rail-hover"),
        (18, Down, "02-rail-down"),
        (22, Up, "03-rail-up"),
        (24, gutter, "04-rail-latched"),
        (16, Move(139., 307.), "05-rail-return"),
        (16, Down, "06-rail-held"),
        (28, Up, "07-rail-home"),
        (17, Move(664., 766.), "08-next-hover"),
        (18, Down, "09-next-down"),
        (14, Move(670., 712.), "10-next-drag"),
        (15, Up, "11-next-cancel"),
        (15, Move(620., 766.), "12-play-hover"),
        (14, Down, "13-play-down"),
        (32, Up, "14-playing"),
        (16, Move(664., 766.), ""),
        (12, Down, ""),
        (32, Up, "15-next"),
        (14, Move(576., 766.), "16-prev-hover"),
        (15, Down, "17-prev-held"),
        (27, Up, "18-prev"),
        (17, Move(620., 766.), ""),
        (13, Down, "19-pause-held"),
        (26, Up, "20-paused"),
        (18, Move(532., 766.), "21-shuffle-hover"),
        (16, Down, "22-shuffle-down"),
        (17, Up, "23-shuffle-up"),
        (22, gutter, "24-shuffle-latched"),
        (13, Move(532., 766.), ""),
        (10, Down, ""),
        (20, Up, "25-shuffle-off"),
        (13, Move(708., 766.), ""),
        (14, Down, "26-repeat-held"),
        (25, Up, "27-repeat"),
        (16, Move(266., 766.), "28-like-hover"),
        (13, Down, "29-like-held"),
        (28, Up, "30-like-on"),
        (18, Move(878., 766.), "31-mute-hover"),
        (12, Down, "32-mute-held"),
        (24, Up, "33-muted"),
        (12, Down, ""),
        (22, Up, "34-unmuted"),
        (16, Move(1074., 766.), "35-queue-hover"),
        (13, Down, "36-queue-down"),
        (31, Up, "37-queue-open"),
        (13, Down, ""),
        (32, Up, "38-queue-close"),
        (20, gutter, "39-settled"),
    ]
}

/// Visit every setting, interrupt one long crossing, then drag off a label
/// before releasing it. The current page must stay unchanged on cancellation.
fn selector_sequence() -> Vec<(usize, Gesture, &'static str)> {
    use Gesture::*;
    let gutter = Move(22., 411.);
    let row = |i: usize| Move(139., [194., 232., 307., 345., 420., 458., 496.][i]);
    vec![
        (30, gutter, "00-rest"),
        (10, row(1), ""),
        (9, Down, "02-rail-down"),
        (34, Up, "selector-1"),
        (9, row(0), ""),
        (8, Down, "press-0"),
        (33, Up, "selector-0"),
        (9, row(3), ""),
        (9, Down, "press-3"),
        (35, Up, "selector-3"),
        (9, row(4), ""),
        (8, Down, "press-4"),
        (34, Up, "selector-4"),
        (9, row(5), ""),
        (8, Down, "press-5"),
        (34, Up, "selector-5"),
        (9, row(6), ""),
        (8, Down, "press-6"),
        (34, Up, "selector-6"),
        (9, row(0), ""),
        (7, Down, ""),
        (4, Up, "transit-0"),
        (2, row(4), ""),
        (3, Down, ""),
        (30, Up, "reversed-4"),
        (9, row(2), ""),
        (8, Down, ""),
        (10, gutter, ""),
        (21, Up, "cancelled-4"),
        (10, row(2), ""),
        (10, Down, "press-2"),
        (40, Up, "selector-2"),
        (15, Down, "reselect-2"),
        (21, Up, ""),
        (22, gutter, "settled-2"),
        // The same vertical channel accepts direct input. Hold the old
        // page until release, including when crossing another section.
        (12, Move(95., 307.), ""),
        (12, Down, "grip-2"),
        (36, Glide(95., 420.), "drag-4"),
        (27, Up, "dropped-4"),
        (11, Down, ""),
        (22, Glide(95., 246.), ""),
        (10, Glide(49., 246.), ""),
        (32, Up, "outside-4"),
        (10, Move(95., 307.), ""),
        (8, Down, ""),
        (40, Up, "channel-2"),
    ]
}

fn validate(label: &str, s: &AppState) {
    faders::validate(label, s);
    assert!(s.netease.is_none() && s.online_queue.is_empty());
    assert!(s.hub_page_open, "{label}: settings unexpectedly closed");
    assert_eq!(s.hub_page_target, Some(3), "{label}: left settings");
    assert_eq!(s.tracks.len(), 3, "{label}: silent library changed");
    if let Some((prefix, i)) = label.rsplit_once('-')
        && matches!(
            prefix,
            "selector" | "transit" | "reversed" | "cancelled" | "reselect" | "settled" | "grip" | "dropped" | "outside" | "channel"
        )
    {
        assert_eq!(s.settings_section, i.parse::<usize>().unwrap(), "{label}");
    }
    match label {
        "press-0" => assert_eq!(s.settings_section, 1),
        "press-3" => assert_eq!(s.settings_section, 0),
        "press-4" => assert_eq!(s.settings_section, 3),
        "press-5" | "press-2" => assert_eq!(s.settings_section, 4),
        "press-6" => assert_eq!(s.settings_section, 5),
        "00-rest" | "02-rail-down" | "07-rail-home" | "drag-4" => assert_eq!(s.settings_section, 2),
        "03-rail-up" | "04-rail-latched" | "06-rail-held" => assert_eq!(s.settings_section, 1),
        "11-next-cancel" | "20-paused" => {
            assert!(!s.snap.playing);
            assert_eq!(s.selected, Some(1));
        }
        "14-playing" | "18-prev" => {
            assert!(s.snap.playing);
            assert_eq!(s.selected, Some(1));
        }
        "15-next" => assert_eq!(s.selected, Some(2)),
        "22-shuffle-down" | "25-shuffle-off" => assert!(!s.shuffle),
        "23-shuffle-up" | "24-shuffle-latched" => assert!(s.shuffle),
        "27-repeat" => assert!(s.repeat == RepeatMode::All),
        "29-like-held" => assert!(!s.is_local_track_favorite(1)),
        "30-like-on" => assert!(s.is_local_track_favorite(1)),
        "33-muted" => assert!(s.snap.volume <= 0.001),
        "34-unmuted" => assert!(s.snap.volume > 0.001),
        "37-queue-open" => assert!(s.immersive.sheet_open && s.immersive.sheet_tab == 3),
        "38-queue-close" | "39-settled" => assert!(!s.immersive.sheet_open),
        _ => {}
    }
}

#[test]
#[ignore = "Windows offscreen player. Set FORMA_UI_FRAMES, optionally FORMA_UI_RELIEF_STILLS"]
fn render_frameless_motion() {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::{
        Foundation::{HWND, RECT},
        UI::{
            Input::KeyboardAndMouse::{EnableWindow, IsWindowEnabled},
            WindowsAndMessaging::*,
        },
    };
    let out = PathBuf::from(std::env::var_os("FORMA_UI_FRAMES").unwrap());
    let light = std::env::var("FORMA_UI_DARK").as_deref() != Ok("1");
    let stills = std::env::var("FORMA_UI_RELIEF_STILLS").as_deref() == Ok("1");
    let reduced = std::env::var("FORMA_UI_RELIEF_REDUCED").as_deref() == Ok("1");
    let rail = std::env::var("FORMA_UI_SELECTOR").as_deref() == Ok("1");
    let faders = std::env::var("FORMA_UI_FADERS").as_deref() == Ok("1");
    let playing = std::env::var("FORMA_UI_STEADY").as_deref() == Ok("1");
    assert!(usize::from(faders) + usize::from(rail) + usize::from(playing) <= 1);
    let name = match (faders, rail, light) {
        (true, _, true) => "faders-light",
        (true, _, false) => "faders-dark",
        (_, true, true) => "selector-light",
        (_, true, false) => "selector-dark",
        (_, false, true) if playing => "steady-light",
        (_, false, false) if playing => "steady-dark",
        (_, false, true) => "relief-light",
        (_, false, false) => "relief-dark",
    };
    std::fs::create_dir_all(&out).unwrap();
    let done = Rc::new(Cell::new(false));
    let finish = done.clone();
    let samples = Rc::new(Cell::new(None));
    let captured_samples = samples.clone();
    gpui_platform::application().run(move |cx| {
        let root = tempfile::tempdir().unwrap();
        let library = root.path().join("empty-library");
        std::fs::create_dir(&library).unwrap();
        assert!(crate::state::app_profile_dir().is_none());
        let win = cx.open_window(
            WindowOptions { show: false, focus: false, titlebar: None, ..Default::default() },
            |_, cx| cx.new(|cx| AppState::new_silent_review(cx, library)),
        ).unwrap();
        crate::desktop::attach_preview(win, cx);
        let any: gpui::AnyWindowHandle = win.into();
        win.update(cx, |s, w, cx| {
            s.preview_queue_store(root.path());
            s.reduced = true;
            s.output_list_loading = true;
            Language::Chinese.apply();
            let neutral = std::env::var("FORMA_UI_RELIEF_COLOUR").as_deref() != Ok("1");
            s.prepare_preview(light, neutral, w, cx);
            s.preview_relief_tracks(&root.path().join("controls"), cx).unwrap();
            s.repeat = RepeatMode::Off;
            s.shuffle = false;
            s.toast = forma_ui::ToastState::new();
            s.hub_focus.focus(w, cx);
            validate("before resize", s);
        }).unwrap();
        cx.spawn(async move |cx| {
            let _root = root;
            let (handle, scale) = any.update(cx, |_, w, _| {
                let RawWindowHandle::Win32(handle) =
                    HasWindowHandle::window_handle(w).unwrap().as_raw()
                else { unreachable!() };
                (handle.hwnd.get(), w.scale_factor())
            }).unwrap();
            // SAFETY: this hidden test window is owned by the main thread.
            // Only the script sends input via dispatch_event. Native keyboard
            // and mouse activity on the desktop must not affect the capture.
            unsafe {
                let hwnd = HWND(handle as *mut _);
                let _ = EnableWindow(hwnd, false);
                assert!(!IsWindowEnabled(hwnd).as_bool());
                let (mut outer, mut client) = (RECT::default(), RECT::default());
                GetWindowRect(hwnd, &mut outer).unwrap();
                GetClientRect(hwnd, &mut client).unwrap();
                SetWindowPos(
                    hwnd, None, 0, 0,
                    (1240. * scale).round() as i32 + outer.right - outer.left - client.right,
                    (820. * scale).round() as i32 + outer.bottom - outer.top - client.bottom,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                ).unwrap();
            }
            cx.background_executor().timer(Duration::from_millis(390)).await;
            any.update(cx, |_, w, cx| w.bounds_changed(cx)).unwrap();
            win.update(cx, |s, _, cx| {
                validate("after resize", s);
                for _ in 0..36 { s.hub_tick(1. / 60., cx); }
                validate("after settle", s);
                s.capture_step = None;
                s.reduced = reduced;
            }).unwrap();
            let first = any.update(cx, |_, w, cx| {
                for _ in 0..4 { w.refresh(); w.draw(cx).clear(cx); }
                w.render_to_image().unwrap()
            }).unwrap();
            win.update(cx, |s, _, _| validate("after first draw", s)).unwrap();
            let mut watch = playing.then(|| steady::Readback::new(&out, light));
            let script = if playing {
                win.update(cx, |s, _, cx| s.toggle_play_in(false, cx)).unwrap();
                vec![(FPS * 6, Gesture::Move(22., 411.), "steady")]
            } else if faders { faders::sequence() } else if rail { selector_sequence() } else { sequence() };
            let count = script.iter().map(|g| g.0).sum::<usize>();
            let dimensions = first.dimensions();
            let (tx, rx) = sync_channel(8);
            let encoder = (!stills).then(|| {
                let path = out.join(format!("{name}.mp4"));
                thread::spawn(move || motion::encode(path, first, rx, count))
            });
            let mut captured = 0;
            let mut position = point(px(0.), px(0.));
            let mut held = false;
            let mut start = 0;
            let mut times = Vec::new();
            for (duration, action, label) in script {
                let modifiers = Default::default();
                let button = MouseButton::Left;
                let initial = position;
                let input: PlatformInput = match action {
                    Gesture::Glide(_, _) => {
                        assert!(held);
                        MouseMoveEvent { position, pressed_button: Some(button), modifiers }.to_platform_input()
                    }
                    Gesture::Move(x,y) => {
                        position = point(px(x), px(y));
                        MouseMoveEvent { position, pressed_button: held.then_some(button), modifiers }.to_platform_input()
                    }
                    Gesture::Down => {
                        assert!(!held);
                        held = true;
                        MouseDownEvent { button, position, modifiers, click_count: 1, first_mouse: false }.to_platform_input()
                    }
                    Gesture::Up => {
                        assert!(held);
                        held = false;
                        MouseUpEvent { button, position, modifiers, click_count: 1 }.to_platform_input()
                    }
                };
                println!("frame {start}/{count} {action:?} {label}");
                any.update(cx, |_, w, cx| { w.dispatch_event(input, cx); }).unwrap();
                let clock = Instant::now();
                let mut next = 0;
                while next < duration {
                    let due = Duration::from_secs_f64(next as f64 / FPS as f64);
                    if let Some(wait) = due.checked_sub(clock.elapsed()) {
                        cx.background_executor().timer(wait).await;
                    }
                    let now = Instant::now();
                    let slot = ((clock.elapsed().as_secs_f64()*FPS as f64) as usize).clamp(next,duration-1);
                    let last = slot+1 == duration;
                    let image = any.update(cx, |_, w, cx| {
                        if let Gesture::Glide(x, y) = action {
                            let t = (slot + 1) as f32 / duration as f32;
                            let mix = t * t * (3. - 2. * t);
                            position = initial + (point(px(x), px(y)) - initial) * mix;
                            let event = MouseMoveEvent { position, pressed_button: Some(button), modifiers };
                            w.dispatch_event(event.to_platform_input(), cx);
                        }
                        w.refresh();
                        w.draw(cx).clear(cx);
                        (playing || !stills || last && !label.is_empty()).then(|| w.render_to_image().unwrap())
                    }).unwrap();
                    times.push(now.elapsed());
                    if let Some(frame) = image {
                        assert_eq!(dimensions, frame.dimensions());
                        if let Some(watch) = &mut watch {
                            win.update(cx, |s, _, _| watch.sample(slot, s, &frame)).unwrap();
                        }
                        if stills {
                            if !playing || last {
                                frame.save(out.join(format!("{name}-{label}.png"))).unwrap();
                            }
                        } else {
                            tx.send((start+slot, frame.into_raw())).unwrap();
                            captured += 1;
                        }
                    }
                    if last { win.update(cx, |s, _, _| validate(label, s)).unwrap(); }
                    next = slot+1;
                }
                start += duration;
            }
            assert!(!held);
            drop(tx);
            if let Some(job) = encoder {
                job.join().unwrap();
                times.sort();
                println!("{dimensions:?} {captured}/{count} native frames, draw + readback p95 {:?}, max {:?}",
                         times[times.len()*95/100], times.last().unwrap());
            }
            captured_samples.set(watch);
            finish.set(true);
            cx.update(|cx| cx.quit());
        }).detach();
    });
    assert!(done.get());
    if playing {
        samples.take().expect("missing steady playback samples").verify();
    }
}
