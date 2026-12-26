//! Opt-in Windows capture. All events go to the hidden GPUI window, and
//! only its own rendered texture is read back.
use super::*;
use gpui::{
    App, AsyncApp, InputEvent, KeyUpEvent, Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, WindowOptions, point, size,
};
use std::{path::PathBuf, time::Duration};

fn draw(w: &mut Window, cx: &mut App) {
    w.refresh();
    w.draw(cx).clear(cx);
}

fn move_to(w: &mut Window, cx: &mut App, position: Point<Pixels>) {
    w.dispatch_event(
        MouseMoveEvent {
            position,
            modifiers: Default::default(),
            pressed_button: None,
        }
        .to_platform_input(),
        cx,
    );
    draw(w, cx);
}

#[test]
#[ignore = "hidden Windows renderer, dedicated process, set FORMA_UI_FRAMES"]
fn render_selector_lab() {
    let out = PathBuf::from(std::env::var_os("FORMA_UI_FRAMES").expect("output directory"));
    std::fs::create_dir_all(&out).unwrap();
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
            s.page = 1;
            s.reduced = true;
            s.nav_focus.focus(w, cx);
            w.resize(size(px(1320.), px(1040.)));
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
            let focused = |cx: &mut AsyncApp, id: &str| {
                win.update(cx, |s, w, cx| {
                    assert!(s.bank.get(id, cx).is_focused(w), "expected focus on {id}");
                })
                .unwrap();
            };
            let selected = |cx: &mut AsyncApp| win.update(cx, |s, _, _| s.controls.sidebar).unwrap();
            let capture = |cx: &mut AsyncApp| {
                any.update(cx, |_, w, _| w.render_to_image().unwrap()).unwrap()
            };
            cx.background_executor().timer(Duration::from_millis(150)).await;
            let scale = any.update(cx, |_, w, cx| {
                w.bounds_changed(cx);
                draw(w, cx);
                move_to(w, cx, point(px(2.), px(2.)));
                w.scale_factor()
            }).unwrap();
            let rect = win.update(cx, |s, _, _| s.controls.sidebar_bounds.get()).unwrap();
            assert!(rect.size.width > px(140.) && rect.size.height > px(160.));
            let physical = |n: Pixels| (f32::from(n) * scale).round() as u32;
            let dark = capture(cx);
            dark.save(out.join("showcase-selector-dark-1320.png")).unwrap();
            assert_eq!(selected(cx), 0);

            // Locate each real keyboard ring against the unselected, blank
            // right side of the row. No replicated offsets for the headings.
            let mut rows = [px(0.); SIDEBAR.len()];
            let x = physical(rect.right() - px(24.));
            for (index, y) in rows.iter_mut().enumerate() {
                key(cx, if index == 0 { "tab" } else { "down" });
                focused(cx, "ctl.sidebar");
                assert_eq!(selected(cx), index);
                let frame = capture(cx);
                let mut edge = (physical(rect.top())..physical(rect.bottom())).filter(|&y| {
                    dark.get_pixel(x, y)[1].abs_diff(frame.get_pixel(x, y)[1]) > 6
                });
                let top = edge.next().expect("missing top edge of keyboard focus");
                let bottom = edge.next_back().expect("missing bottom edge of keyboard focus");
                let height = (bottom - top) as f32 / scale;
                assert!((32.0..44.0).contains(&height), "row {index} height {height}");
                *y = px((top + bottom + 1) as f32 / (2. * scale));
            }
            assert!(rows[0] - rect.top() > px(32.), "missing first heading");
            assert!((rows[1] - rows[0] - px(38.)).abs() < px(2.));
            assert!(rows[2] - rows[1] > px(58.), "missing second heading");
            assert!((rows[3] - rows[2] - px(38.)).abs() < px(2.));
            key(cx, "home");
            assert_eq!(selected(cx), 0);
            key(cx, "up");
            assert_eq!(selected(cx), 3);
            key(cx, "down");
            assert_eq!(selected(cx), 0);
            key(cx, "tab");
            focused(cx, "ctl.light");
            key(cx, "tab");
            focused(cx, "ctl.reduced");
            for expected in [false, true] {
                key(cx, "space");
                win.update(cx, |s, _, _| assert_eq!(s.reduced, expected)).unwrap();
            }

            let click = |cx: &mut AsyncApp, position: Point<Pixels>, expected: usize| {
                let before = selected(cx);
                let button = MouseButton::Left;
                let modifiers = Default::default();
                any.update(cx, |_, w, cx| {
                    move_to(w, cx, position);
                    w.dispatch_event(
                        MouseDownEvent { button, position, modifiers, click_count: 1, first_mouse: false }
                            .to_platform_input(),
                        cx,
                    );
                    draw(w, cx);
                }).unwrap();
                assert_eq!(selected(cx), before, "selection committed on press");
                any.update(cx, |_, w, cx| {
                    w.dispatch_event(
                        MouseUpEvent { button, position, modifiers, click_count: 1 }.to_platform_input(),
                        cx,
                    );
                    draw(w, cx);
                }).unwrap();
                assert_eq!(selected(cx), expected, "click at {position:?}");
            };
            // Both headings are inert. The blank right edge, channel and
            // printed label are all part of the same row target.
            click(cx, point(rect.left() + px(40.), rect.top() + px(10.)), 0);
            click(cx, point(rect.left() + px(40.), (rows[1] + rows[2]) * 0.5), 0);
            click(cx, point(rect.right() - px(8.), rows[3]), 3);
            let moved = capture(cx);
            // Reduced motion must relocate the cap on the first release
            // frame. Only the old and new seats should change in the slot.
            for (i, y) in rows.into_iter().enumerate() {
                let changed = (physical(y - px(8.))..physical(y + px(8.))).any(|y| {
                    (physical(rect.left() + px(2.))..physical(rect.left() + px(17.))).any(|x| {
                        dark.get_pixel(x, y)[1].abs_diff(moved.get_pixel(x, y)[1]) > 6
                    })
                });
                assert_eq!(changed, i == 0 || i == 3, "unexpected cap at row {i}");
            }
            click(cx, point(rect.left() + px(7.), rows[1]), 1);
            click(cx, point(rect.left() + px(62.), rows[2]), 2);
            focused(cx, "ctl.sidebar");
            key(cx, "end");
            assert_eq!(selected(cx), 3);
            key(cx, "up");
            assert_eq!(selected(cx), 2);
            key(cx, "tab");
            focused(cx, "ctl.light");
            key(cx, "space");
            win.update(cx, |s, w, cx| {
                assert!(s.light && s.reduced);
                assert_eq!(s.controls.sidebar, 2);
                assert_eq!(s.controls.tab, 0);
                s.nav_focus.focus(w, cx);
            }).unwrap();
            any.update(cx, |_, w, cx| move_to(w, cx, point(px(2.), px(2.)))).unwrap();
            capture(cx).save(out.join("showcase-selector-light-1320.png")).unwrap();
            finish.set(true);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(done.get());
}
