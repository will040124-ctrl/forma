//! Drive only the hidden preview window. The recording uses a deterministic
//! lyric/play clock, with real mouse events for the two toolbar pages.
use super::*;
use gpui::{
    AsyncApp, InputEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, WindowHandle,
};

pub(super) async fn render(
    dir: &std::path::Path,
    view: WindowHandle<DesktopLyrics>,
    cx: &mut AsyncApp,
) {
    let any: gpui::AnyWindowHandle = view.into();
    let t0 = Instant::now();
    let mut second = line(0., "A quiet tide carries the last light home");
    second.translation = Some("潮水把最后一缕光带回了家".to_owned());
    let mut third = line(5., "The windows turn gold, one by one");
    third.translation = Some("窗子一扇一扇，染上了金色".to_owned());
    let phases = [
        (
            "day",
            Preview {
                time: 0.,
                theme: DesktopLyricsTheme::ClassicWhite,
                dark_ink: true,
                show_controls: false,
                ..Preview::default()
            },
        ),
        (
            "night",
            Preview {
                time: 0.,
                theme: DesktopLyricsTheme::WarmGold,
                show_controls: false,
                stage: stage(vec![second, third]),
                ..Preview::default()
            },
        ),
    ];
    for (name, scene) in phases {
        let folder = dir.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        view.update(cx, |v, _, cx| {
            v.preview = Some(scene);
            v.tools.adjusting = false;
            v.tools.reveal = Default::default();
            v.play_glyph = Default::default();
            cx.notify();
        })
        .unwrap();
        let button = MouseButton::Left;
        let modifiers = Default::default();
        for frame in 0..480 {
            let clock = t0 + Duration::from_secs_f64(frame as f64 / 60.);
            let paused = (88..124).contains(&frame);
            let elapsed = (frame - (frame - 88_i32).clamp(0, 36)) as f64 / 60.;
            view.update(cx, |v, _, cx| {
                let p = v.preview.as_mut().unwrap();
                p.clock = Some(clock);
                p.playing = !paused;
                p.time = elapsed;
                p.show_controls = (42..270).contains(&frame) || (374..427).contains(&frame);
                p.locked = (345..434).contains(&frame);
                cx.notify();
            })
            .unwrap();
            // Chinese default-size layout. These are local window coordinates.
            let (x, phase) = match frame {
                57 => (225., 0),
                80 | 116 => (225., 1),
                88 | 124 => (225., 2),
                145 => (406., 0),
                154 => (406., 1),
                162 => (406., 2),
                188 => (193., 0),
                218 => (193., 1),
                226 => (193., 2),
                249 => (15., 0),
                _ => (0., -1),
            };
            if phase >= 0 {
                let position = point(px(x), px(20.));
                let input = match phase {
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
                    _ => MouseMoveEvent {
                        position,
                        pressed_button: None,
                        modifiers,
                    }
                    .to_platform_input(),
                };
                any.update(cx, |_, w, cx| {
                    w.dispatch_event(input, cx);
                })
                .unwrap();
            }
            let img = any
                .update(cx, |_, w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx);
                    w.render_to_image().unwrap()
                })
                .unwrap();
            if matches!(frame, 168 | 232) {
                view.update(cx, |v, _, _| {
                    assert_eq!(v.tools.adjusting, frame == 168, "adjust at {frame}")
                })
                .unwrap();
            }
            if frame % 120 == 0 {
                println!("{name}: {frame}/480");
            }
            img.save(folder.join(format!("frame-{frame:04}.png")))
                .unwrap();
            // Let the async event loop service the press/release animations.
            if phase != -1 || frame % 24 == 0 {
                cx.background_executor()
                    .timer(Duration::from_millis(1))
                    .await;
            }
        }
    }
}

/// Send only the hidden test window a monitor transition. This exercises
/// layout, DirectWrite and the real D3D surface without changing system DPI.
#[cfg(windows)]
pub(super) async fn check_scales(
    dir: &std::path::Path,
    view: WindowHandle<DesktopLyrics>,
    cx: &mut AsyncApp,
) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::{
        Foundation::{HWND, LPARAM, RECT, WPARAM},
        UI::WindowsAndMessaging::{GetWindowRect, SendMessageW, WM_DPICHANGED},
    };
    let any: gpui::AnyWindowHandle = view.into();
    let hwnd = any
        .update(cx, |_, w, _| {
            let RawWindowHandle::Win32(handle) =
                HasWindowHandle::window_handle(w).unwrap().as_raw()
            else {
                unreachable!();
            };
            HWND(handle.hwnd.get() as *mut _)
        })
        .unwrap();
    for percent in [100, 125, 150, 175, 200] {
        let scale = percent as f32 / 100.;
        let dpi = (96. * scale) as usize;
        let mut rect = RECT::default();
        // SAFETY: this process owns the window on this thread. Both calls
        // are synchronous, and the suggested bounds live until return.
        unsafe {
            GetWindowRect(hwnd, &mut rect).unwrap();
            SendMessageW(
                hwnd,
                WM_DPICHANGED,
                Some(WPARAM(dpi | (dpi << 16))),
                Some(LPARAM((&raw const rect) as isize)),
            );
        }
        for small in [true, false] {
            let (width, height) = if small {
                (MIN_WIDTH, MIN_HEIGHT)
            } else {
                (DEFAULT_WIDTH, DEFAULT_HEIGHT)
            };
            view.update(cx, |v, w, cx| {
                v.preview = Some(if small { compact() } else { translated() });
                v.tools.adjusting = small;
                w.resize(size(px(width), px(height)));
                cx.notify();
            })
            .unwrap();
            cx.background_executor()
                .timer(Duration::from_millis(60))
                .await;
            let image = any
                .update(cx, |_, w, cx| {
                    w.bounds_changed(cx);
                    assert_eq!(w.scale_factor(), scale);
                    for _ in 0..2 {
                        w.refresh();
                        w.draw(cx).clear(cx);
                    }
                    w.render_to_image().unwrap()
                })
                .unwrap();
            let (sw, sh) = image.dimensions();
            let name = format!("dpi-{percent}-{width}");
            println!("{name} {sw}x{sh}");
            assert!(
                (sw as f32 - width * scale).abs() <= 1. && (sh as f32 - height * scale).abs() <= 1.,
                "{name}"
            );
            // A hover must leave the space around the controls transparent.
            // Neither edge of any line may touch the window boundary.
            let mut ink = [0; 2];
            for (x, y, pixel) in image.enumerate_pixels().filter(|(_, _, p)| p[3] > 20) {
                assert!(
                    x >= 2 && x < sw - 2 && y >= 1 && y < sh - 1,
                    "{name} {x},{y} {pixel:?}"
                );
                ink[usize::from(y as f32 >= layout::CHROME * scale)] += 1;
            }
            assert!(
                ink[0] > 200 && ink[1] > 200 && ink[0] + ink[1] < sw * sh / 2,
                "{name} {ink:?}"
            );
            image.save(dir.join(format!("{name}.png"))).unwrap();
        }
    }
}
