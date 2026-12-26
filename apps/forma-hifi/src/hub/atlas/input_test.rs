//! Native window integration checks. Events traverse GPUI's actual hitboxes.
use super::*;
use gpui::{AsyncApp, Modifiers, PlatformInput, WindowHandle, point};

pub(in crate::hub) fn exercise(main: WindowHandle<AppState>, cx: &mut AsyncApp) {
    let any: gpui::AnyWindowHandle = main.into();
    let (origin, dims, center, songs, song, where_is) = main
        .update(cx, |s, _, _| {
            let a = &s.atlas;
            let m = &a.sheet.as_ref().unwrap().world;
            assert_eq!(a.route().len(), m.count);
            let r = m.regions.iter().max_by_key(|r| r.members.len()).unwrap();
            let song = r.members[0];
            if !a.software {
                assert!(
                    a.gpu.draws.get() > 0 && !a.gpu.failed.get(),
                    "DirectX atlas did not draw"
                );
            }
            (
                a.origin.get(),
                a.dimensions.get(),
                r.center,
                r.members.clone(),
                song,
                m.locate(song).unwrap().1,
            )
        })
        .unwrap();
    let pos = |xy: Pt| point(px(origin[0] + xy[0]), px(origin[1] + xy[1]));
    let send = |cx: &mut AsyncApp, event| {
        any.update(cx, |_, w, cx| {
            w.dispatch_event(event, cx);
            w.refresh();
            w.draw(cx).clear(cx);
        })
        .unwrap();
    };
    let drag = |cx: &mut AsyncApp, from: Pt, to: Pt, shift: bool| {
        let modifiers = Modifiers {
            shift,
            ..Default::default()
        };
        send(
            cx,
            PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Left,
                position: pos(from),
                modifiers,
                click_count: 1,
                first_mouse: false,
            }),
        );
        send(
            cx,
            PlatformInput::MouseMove(MouseMoveEvent {
                position: pos(to),
                pressed_button: Some(MouseButton::Left),
                modifiers,
            }),
        );
        send(
            cx,
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position: pos(to),
                modifiers,
                click_count: 1,
            }),
        );
    };
    let start = View::default().pixel(center, dims);
    let rename = |cx: &mut AsyncApp| {
        send(
            cx,
            PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Right,
                position: pos(start),
                modifiers: Default::default(),
                click_count: 1,
                first_mouse: false,
            }),
        );
        send(
            cx,
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Right,
                position: pos(start),
                modifiers: Default::default(),
                click_count: 1,
            }),
        );
    };
    rename(cx);
    let k = main
        .update(cx, |s, w, cx| {
            let edit = s.atlas.naming.as_ref().expect("right-click a district");
            assert!(edit.input.read(cx).focus_handle().is_focused(w));
            edit.input.update(cx, |i, cx| i.set_value("海风来信", cx));
            edit.index
        })
        .unwrap();
    any.update(cx, |_, w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
        if let Some(dir) = std::env::var_os("FORMA_UI_FRAMES") {
            w.render_to_image()
                .unwrap()
                .save(std::path::PathBuf::from(dir).join("Atlas-naming.png"))
                .unwrap();
        }
        w.dispatch_keystroke(gpui::Keystroke::parse("enter").unwrap(), cx);
        w.draw(cx).clear(cx);
    })
    .unwrap();
    main.update(cx, |s, _, _| {
        assert!(!s.naming_district());
        assert_eq!(
            s.atlas
                .names
                .title(&s.atlas.sheet.as_ref().unwrap().world.regions[k]),
            "海风来信"
        );
        assert!(s.atlas.choice.is_empty() && s.selected.is_none());
    })
    .unwrap();
    rename(cx);
    any.update(cx, |_, w, cx| {
        w.dispatch_keystroke(gpui::Keystroke::parse("escape").unwrap(), cx);
        w.draw(cx).clear(cx);
    })
    .unwrap();
    main.update(cx, |s, w, cx| {
        assert!(!s.naming_district() && s.atlas.open);
        s.name_district(k, w, cx);
        s.finish_naming(true, true, w, cx);
        let r = &s.atlas.sheet.as_ref().unwrap().world.regions[k];
        assert_eq!(s.atlas.names.title(r), r.name);
    })
    .unwrap();
    println!("native input: rename, save, cancel and reset passed");
    drag(cx, start, start, false);
    let v = main
        .update(cx, |s, _, _| {
            assert_eq!(
                s.atlas.route(),
                songs,
                "clicking land should scope the route"
            );
            assert!(s.atlas.view.zoom > 1.52);
            s.atlas.view
        })
        .unwrap();
    let pin = v.pixel(where_is, dims);
    send(
        cx,
        PlatformInput::Scroll(ScrollEvent {
            position: pos(pin),
            delta: ScrollDelta::Lines(point(0., 1.)),
            modifiers: Default::default(),
            touch_phase: Default::default(),
            source: Default::default(),
        }),
    );
    let zoomed = main.update(cx, |s, _, _| s.atlas.view).unwrap();
    assert!(zoomed.zoom > v.zoom);
    let hit = zoomed.pixel(where_is, dims);
    assert!(
        (hit[0] - pin[0]).abs() < 0.1 && (hit[1] - pin[1]).abs() < 0.1,
        "cursor lost its anchor"
    );
    let moved = [hit[0] - 23., hit[1] + 9.];
    drag(cx, hit, moved, false);
    let p = main
        .update(cx, |s, _, _| {
            assert_ne!(s.atlas.view.center, zoomed.center);
            assert!(s.selected.is_none());
            s.atlas.view.pixel(where_is, dims)
        })
        .unwrap();
    drag(cx, [p[0] + 14., p[1] + 14.], [p[0] - 14., p[1] - 14.], true);
    main.update(cx, |s, _, _| assert_eq!(s.atlas.choice, [song]))
        .unwrap();
    drag(cx, p, p, false);
    main.update(cx, |s, _, cx| {
        assert_eq!(s.selected, Some(song));
        assert!(s.is_map_preview(song) && s.manual_queue.is_empty());
        assert_eq!(s.atlas.view.pixel(where_is, dims), p);
        s.restore_radio(cx);
        assert!(s.selected.is_none());
    })
    .unwrap();
    let [x, y, w, h] = chart::locator(dims, zoomed.zoom).unwrap();
    drag(
        cx,
        [x + 0.25 * w, y + 0.4 * h],
        [x + 0.7 * w, y + 0.5 * h],
        false,
    );
    main.update(cx, |s, _, cx| {
        assert!(
            (s.atlas.view.center[0] - 0.7).abs() < 0.001
                && (s.atlas.view.center[1] - 0.5).abs() < 0.001
        );
        assert_eq!(s.atlas.view.zoom, zoomed.zoom);
        s.atlas.overview();
        s.atlas.view = View::new([0.5; 2], 1.3);
        s.toast = forma_ui::ToastState::new();
        cx.notify();
    })
    .unwrap();
    let outward = || {
        PlatformInput::Scroll(ScrollEvent {
            position: pos([dims[0] * 0.5, dims[1] * 0.5]),
            delta: ScrollDelta::Lines(point(0., -3.)),
            ..Default::default()
        })
    };
    send(cx, outward());
    main.update(cx, |s, _, _| {
        assert!(s.atlas.open && s.hub_page_open);
        assert_eq!(s.atlas.view, View::default());
    })
    .unwrap();
    send(cx, outward());
    main.update(cx, |s, _, cx| {
        assert!(!s.atlas.open && !s.hub_page_open);
        for _ in 0..24 {
            s.hub_tick(1. / 60., cx);
        }
        assert!(s.page_owner().is_none());
        s.open_atlas(cx);
        for _ in 0..24 {
            s.hub_tick(1. / 60., cx);
        }
    })
    .unwrap();
    any.update(cx, |_, w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
    })
    .unwrap();
    println!(
        "native input: region, wheel anchor, pan, shift selection, pin preview, queue restore, minimap drag, wheel back to home passed"
    );
}

pub(in crate::hub) fn show_list(s: &mut AppState) {
    s.atlas.catalog = true;
    s.atlas.choice = s.atlas.route().into_iter().take(1).collect();
}

pub(in crate::hub) fn search_and_return(
    main: WindowHandle<AppState>,
    cx: &mut AsyncApp,
    out: &std::path::Path,
) {
    let any: gpui::AnyWindowHandle = main.into();
    let key = |cx: &mut AsyncApp, text: &'static str| {
        any.update(cx, |_, w, cx| {
            w.dispatch_keystroke(gpui::Keystroke::parse(text).unwrap(), cx);
            w.refresh();
            w.draw(cx).clear(cx);
        })
        .unwrap();
    };
    main.update(cx, |s, w, cx| {
        s.hub_focus.focus(w, cx);
    })
    .unwrap();
    key(cx, "ctrl-f");
    main.update(cx, |s, w, cx| {
        assert!(
            s.atlas.catalog && s.atlas_search_editing(w, cx),
            "Ctrl+F must focus the drawer"
        );
    })
    .unwrap();
    for letter in ["f", "o", "r", "m", "a"] {
        key(cx, letter);
    }
    for _ in 0..10 {
        key(cx, "down");
    }
    key(cx, "up");
    main.update(cx, |s, _, _| {
        assert_eq!(
            s.atlas.search.target(),
            Some(s.atlas_search_hits().unwrap()[9])
        );
        assert!(s.selected.is_none());
    })
    .unwrap();
    key(cx, "escape");
    main.update(cx, |s, w, cx| {
        assert!(s.atlas_search_editing(w, cx) && s.atlas_search_hits().is_none());
    })
    .unwrap();
    for letter in ["h", "f", "d", "c"] {
        key(cx, letter);
    }
    let result = main
        .update(cx, |s, _, _| {
            let hits = s
                .atlas_search_hits()
                .expect("query was not sent to the atlas");
            assert!(!s.immersive.enabled && !s.immersive.sheet_open);
            // The map exposes each matching file, including quieter masters
            // from the nested demo folder. Only radio deduplicates the queue.
            let expected = s
                .tracks
                .iter()
                .enumerate()
                .filter_map(|(i, t)| t.title.contains("海风电车").then_some(i))
                .collect::<std::collections::HashSet<_>>();
            assert!(!expected.is_empty());
            assert_eq!(hits.len(), expected.len());
            assert_eq!(
                hits.iter()
                    .copied()
                    .collect::<std::collections::HashSet<_>>(),
                expected
            );
            hits[0]
        })
        .unwrap();
    any.update(cx, |_, w, _| {
        w.render_to_image()
            .unwrap()
            .save(out.join("Atlas-search.png"))
            .unwrap()
    })
    .unwrap();
    key(cx, "enter");
    main.update(cx, |s, _, _| {
        assert_eq!(s.atlas.choice, vec![result]);
        assert!(!s.atlas.catalog && s.selected.is_none() && s.atlas.view.zoom > 1.52);
    })
    .unwrap();
    key(cx, "alt-left");
    main.update(cx, |s, _, _| assert_eq!(s.atlas.view, View::default()))
        .unwrap();
    key(cx, "alt-right");
    main.update(cx, |s, _, cx| {
        assert!(s.atlas.view.zoom > 1.52);
        s.atlas.overview();
        cx.notify();
    })
    .unwrap();
    println!(
        "native input: Ctrl-F, arrow navigation, Escape refocus, pinyin hfdc, Enter without playback, Alt-left/right passed"
    );
}

/// Sample the actual renderer with a fixed clock so image encoding time
/// cannot alter the camera trajectory or spring timings.
pub(in crate::hub) fn motion_sequence(
    main: WindowHandle<AppState>,
    cx: &mut AsyncApp,
    out: &std::path::Path,
) {
    let any: gpui::AnyWindowHandle = main.into();
    let capture = std::env::var_os("FORMA_ATLAS_MOTION").is_some();
    let dir = out.join("motion");
    if capture {
        std::fs::create_dir_all(&dir).unwrap();
    }
    let (region, song) = main
        .update(cx, |s, _, _| {
            s.reduced = false;
            let (k, r) = s
                .atlas
                .sheet
                .as_ref()
                .unwrap()
                .world
                .regions
                .iter()
                .enumerate()
                .max_by_key(|(_, r)| r.members.len())
                .unwrap();
            (k, r.members[0])
        })
        .unwrap();
    let mut flight = None;
    let mut between = false;
    for frame in 0..270 {
        main.update(cx, |s, _, cx| {
            let a = &mut s.atlas;
            match frame {
                16 => a.over = Some(region),
                48 => a.enter_region(region),
                92 => a.hover = Some(song),
                124 => {
                    a.hover = None;
                    a.catalog = true;
                }
                152 => a.toggle(song),
                184 => a.catalog = false,
                214 => {
                    a.choice.clear();
                    a.fly(View::default());
                }
                _ => {}
            }
            if let Some(f) = a.flight.take() {
                flight = Some((frame, f));
            }
            if let Some((start, f)) = flight {
                a.view = f.at_seconds((frame - start) as f32 / 60.);
            }
            a.tick(1. / 60., false);
            between |= a.view.zoom > 1.02 && a.view.zoom < 1.95;
            match frame {
                38 => assert!(a.motion.hover()[region] > 0.85),
                92 => assert!(between && a.view.zoom >= 2.1),
                119 => assert!(a.motion.lift(song) > 0.85),
                128 => assert!((0.001..0.999).contains(&a.motion.drawer.value())),
                175 => assert!(a.motion.drawer.value() > 0.99),
                266 => assert_eq!(a.view, View::default()),
                _ => {}
            }
            cx.notify();
        })
        .unwrap();
        if capture || frame % 4 == 0 {
            any.update(cx, |_, w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
                if capture {
                    w.render_to_image()
                        .unwrap()
                        .save(dir.join(format!("{frame:03}.png")))
                        .unwrap();
                }
            })
            .unwrap();
        }
    }
    main.update(cx, |s, _, cx| {
        s.reduced = true;
        s.atlas.overview();
        s.atlas.tick(1. / 60., true);
        cx.notify();
    })
    .unwrap();
    println!("native motion: hover, zoom, pin lift, drawer and return passed");
}
