//! Explicitly opt in from a dedicated Windows test process with
//! FORMA_UI_FRAMES set to a directory. Never present or sample the desktop.
use super::*;
use gpui::{
    App, AsyncApp, Bounds, InputEvent, KeyUpEvent, Keystroke, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, WindowOptions, size,
};
use std::{path::PathBuf, time::Duration};

#[derive(Default)]
pub(super) struct HitMap(Rc<Cell<[Bounds<Pixels>; FINISHES.len()]>>);

impl HitMap {
    pub(super) fn measure(&self, row: Div) -> Div {
        let hits = self.0.clone();
        row.on_children_prepainted(move |rects, _, _| hits.set(rects.try_into().unwrap()))
    }
}

fn draw(w: &mut Window, cx: &mut App) {
    w.refresh();
    w.draw(cx).clear(cx);
}

#[test]
#[ignore = "hidden Windows renderer, dedicated process, set FORMA_UI_FRAMES"]
fn render_material_lab() {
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
            s.page = crate::MATERIAL_PAGE;
            s.reduced = true;
            s.nav_focus.focus(w, cx);
            w.resize(size(px(960.), px(640.)));
            cx.notify();
        })
        .unwrap();

        cx.spawn(async move |cx| {
            let capture = |cx: &mut AsyncApp, file: &str| {
                any.update(cx, |_, w, cx| {
                    draw(w, cx);
                    draw(w, cx);
                    let frame = w.render_to_image().unwrap();
                    frame.save(out.join(file)).unwrap();
                    frame
                })
                .unwrap()
            };
            let key = |cx: &mut AsyncApp, name: &'static str| {
                any.update(cx, |_, w, cx| {
                    draw(w, cx);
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
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            // Resynchronising bounds also resets the mouse to its physical
            // desktop location. Only do that following a real resize, never
            // in the middle of a synthetic pointer gesture.
            any.update(cx, |_, w, cx| w.bounds_changed(cx)).unwrap();
            let idle = capture(cx, "showcase-dark-960.png");
            let rects = win
                .update(cx, |s, _, _| {
                    assert_eq!(s.material.selected_family, SurfaceMaterial::DichroicOpal);
                    s.material.hits.0.get()
                })
                .unwrap();
            assert!(
                rects
                    .iter()
                    .all(|r| r.size.width > px(120.) && r.size.height > px(90.))
            );
            assert!(
                rects
                    .windows(2)
                    .all(|pair| pair[0].right() < pair[1].left())
            );
            for (index, family) in FINISHES.into_iter().enumerate() {
                let before = win
                    .update(cx, |s, _, _| s.material.selected_family)
                    .unwrap();
                let mut position = rects[index].center();
                if family == SurfaceMaterial::DichroicOpal {
                    position.y = rects[index].bottom() - px(13.); // include caption
                }
                let button = MouseButton::Left;
                let modifiers = Default::default();
                any.update(cx, |_, w, cx| {
                    w.dispatch_event(
                        MouseMoveEvent {
                            position,
                            modifiers,
                            pressed_button: None,
                        }
                        .to_platform_input(),
                        cx,
                    );
                    draw(w, cx);
                    w.dispatch_event(
                        MouseDownEvent {
                            button,
                            position,
                            modifiers,
                            click_count: 1,
                            first_mouse: false,
                        }
                        .to_platform_input(),
                        cx,
                    );
                    draw(w, cx);
                })
                .unwrap();
                win.update(cx, |s, _, _| assert_eq!(s.material.selected_family, before))
                    .unwrap();
                if index == 0 {
                    let down = capture(cx, "showcase-pressed.png");
                    let scale = win.update(cx, |_, w, _| w.scale_factor()).unwrap();
                    let x = (f32::from(position.x) * scale) as u32;
                    let y = (f32::from(rects[0].top()) * scale) as u32;
                    // Upper rim must actually darken, even in reduced motion.
                    // Include the antialiased edge and exclude the caption.
                    let shade = (y..y + (8. * scale).ceil() as u32)
                        .map(|row| {
                            let before = idle.get_pixel(x, row)[1];
                            before.saturating_sub(down.get_pixel(x, row)[1])
                        })
                        .max()
                        .unwrap();
                    assert!(shade > 5, "no pressed rim, channel difference {shade}");
                }
                any.update(cx, |_, w, cx| {
                    w.dispatch_event(
                        MouseUpEvent {
                            button,
                            position,
                            modifiers,
                            click_count: 1,
                        }
                        .to_platform_input(),
                        cx,
                    );
                    draw(w, cx);
                })
                .unwrap();
                win.update(cx, |s, _, _| assert_eq!(s.material.selected_family, family))
                    .unwrap();
            }

            // Traverse the real focus chain instead of calling any handlers directly.
            key(cx, "right");
            focused(cx, &Choice::Finish.id(0));
            key(cx, "shift-tab");
            focused(cx, "shell.theme");
            key(cx, "home");
            key(cx, "tab");
            focused(cx, &Choice::Finish.id(0));
            key(cx, "tab");
            focused(cx, "mat.reset");
            key(cx, "tab");
            focused(cx, "lab:opacity");
            key(cx, "home");
            key(cx, "tab");
            focused(cx, "lab:optics");
            key(cx, "end");
            win.update(cx, |s, _, _| {
                assert!(s.light);
                assert_eq!(s.material.opacity_scale, 0.4);
                assert_eq!(s.material.optics_intensity, 2.);
            })
            .unwrap();
            key(cx, "shift-tab");
            key(cx, "shift-tab");
            key(cx, "enter");
            for _ in 0..3 {
                key(cx, "tab");
            }
            focused(cx, &Choice::Background.id(1));
            key(cx, "end");
            win.update(cx, |s, _, _| assert!(s.transparent_applied))
                .unwrap();
            key(cx, "home");
            key(cx, "tab");
            focused(cx, "lab:motion");
            key(cx, "space");
            win.update(cx, |s, _, _| {
                assert!(!s.reduced && !s.transparent_applied);
                assert_eq!(s.material.background, 0);
                assert_eq!(
                    (s.material.opacity_scale, s.material.optics_intensity),
                    (1., 1.)
                );
            })
            .unwrap();
            key(cx, "space");
            key(cx, "tab");
            focused(cx, "lab:prev");
            key(cx, "enter");
            key(cx, "tab");
            focused(cx, "lab:play");
            key(cx, "space");
            win.update(cx, |s, _, _| {
                assert_eq!(s.material.selected_family, *FINISHES.last().unwrap());
                assert!(s.material.carousel.is_some());
            })
            .unwrap();
            key(cx, "space");
            key(cx, "tab");
            focused(cx, "lab:next");
            key(cx, "enter");
            key(cx, "tab");
            focused(cx, "lab:interval");
            key(cx, "right");
            win.update(cx, |s, w, cx| {
                assert_eq!(s.material.interval, 6.);
                assert!(s.material.carousel.is_none());
                assert_eq!(s.material.selected_family, FINISHES[0]);
                s.nav_focus.focus(w, cx);
                w.resize(size(px(1320.), px(860.)));
            })
            .unwrap();
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            any.update(cx, |_, w, cx| w.bounds_changed(cx)).unwrap();
            capture(cx, "showcase-light-1320.png");

            // Let the shortest interval elapse once. A manual sample choice
            // must both change the surface and cancel the repeating task.
            key(cx, "shift-tab");
            focused(cx, "lab:interval");
            key(cx, "home");
            key(cx, "shift-tab");
            key(cx, "shift-tab");
            focused(cx, "lab:play");
            key(cx, "enter");
            for _ in 0..40 {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                if win.update(cx, |s, _, _| s.material.index() != 0).unwrap() {
                    break;
                }
            }
            win.update(cx, |s, w, cx| {
                assert_eq!(s.material.selected_family, FINISHES[1]);
                s.bank.get(Choice::Finish.id(1), cx).focus(w, cx);
            })
            .unwrap();
            key(cx, "right");
            win.update(cx, |s, _, _| {
                assert_eq!(s.material.selected_family, FINISHES[2]);
                assert!(s.material.carousel.is_none());
            })
            .unwrap();
            finish.set(true);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(done.get());
}
