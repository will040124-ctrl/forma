//! Opt-in native motion review. Set FORMA_UI_FRAMES to an output directory.
//! FORMA_UI_CHOICE_STILLS=1 runs the same gestures and writes only PNGs.
//! FORMA_UI_CHOICE_BACKDROP=checker or desktop exercises a dense synthetic
//! image or the no-sample path. Neither reads pixels outside the application.
//! FORMA_UI_DARK=1 uses the dark theme. Run in a dedicated test process.
use super::*;
use crate::surface_preferences::MATERIALS;
use gpui::{App, AsyncApp, InputEvent, KeyUpEvent, Keystroke, Pixels, Point, WindowHandle};
use motion::FPS;
use std::{sync::mpsc::sync_channel, thread, time::Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Choice {
    Area(SurfaceTarget),
    Sample(usize),
}

impl Choice {
    fn id(self) -> String {
        match self {
            Self::Area(area) => {
                let index = SurfaceTarget::ALL
                    .into_iter()
                    .filter(|&t| t != SurfaceTarget::Dock)
                    .position(|t| t == area)
                    .unwrap();
                format!("prefs.target.{index}")
            }
            Self::Sample(i) => format!("prefs.material.{i}"),
        }
    }
}

fn key(w: &mut Window, cx: &mut App, name: &'static str) {
    let keystroke = Keystroke::parse(name).unwrap();
    w.dispatch_keystroke(keystroke.clone(), cx);
    w.dispatch_event(KeyUpEvent { keystroke }.to_platform_input(), cx);
}

fn draw(w: &mut Window, cx: &mut App) {
    w.refresh();
    w.draw(cx).clear(cx);
}

// Hidden native windows have no screen reader to populate an accessibility
// tree. Probe by focus ID instead. ChoiceGrid adds a border only for keyboard
// focus, so the newly painted quad gives us the actual logical hit rectangle.
fn locate(
    win: WindowHandle<AppState>,
    cx: &mut AsyncApp,
    cells: &[Choice],
) -> Vec<(Choice, Point<Pixels>)> {
    let any: gpui::AnyWindowHandle = win.into();
    any.update(cx, |_, w, cx| key(w, cx, "tab")).unwrap();
    let quads = |cx: &mut AsyncApp, cell: Option<Choice>| {
        win.update(cx, |s, w, cx| match cell {
            None => s.hub_focus.focus(w, cx),
            Some(c) => s.focus.get(c.id(), cx).focus(w, cx),
        })
        .unwrap();
        any.update(cx, |_, w, cx| {
            draw(w, cx);
            assert!(w.last_input_was_keyboard());
            w.debug_quad_bounds()
        })
        .unwrap()
    };
    let baseline = quads(cx, None);
    let viewport = win
        .update(cx, |s, _, _| s.settings_scroll().bounds())
        .unwrap();
    let mut hits = Vec::new();
    for &cell in cells {
        let mut added = quads(cx, Some(cell));
        // Preserve duplicate rectangles: a key face can share its ring's bounds.
        for old in &baseline {
            if let Some(i) = added.iter().position(|b| b == old) {
                added.swap_remove(i);
            }
        }
        let mut rings = added.iter().filter(|b| {
            b.size.width > px(40.) && b.size.height > px(20.) && viewport.contains(&b.center())
        });
        let ring = rings.next().unwrap_or_else(|| {
            panic!(
                "no focus ring for {} in {viewport:?}, new quads {added:?}",
                cell.id()
            )
        });
        assert!(
            rings.all(|r| r == ring),
            "ambiguous {}: {added:?}",
            cell.id()
        );
        // Aim at the caption for the opal sample. Its 18 dp text line sits
        // directly above the 3 dp cell inset. Remaining samples are hit on
        // their material, so both parts of a single button are exercised.
        let mut center = ring.center();
        if cell == Choice::Sample(3) {
            center.y = ring.bottom() - px(12.);
        }
        assert!(
            !hits.iter().any(|&(_, p)| p == center),
            "overlap at {center:?}"
        );
        println!("{} {cell:?} {ring:?} -> {center:?}", cell.id());
        hits.push((cell, center));
    }
    hits
}

#[derive(Clone, Copy, Debug)]
enum Action {
    Hover(Choice),
    Press,
    Release,
    Leave,
    Right(usize),
    Tuning,
    Menu,
}

fn script() -> Vec<(usize, Action, &'static str)> {
    use Action::*;
    use Choice::*;
    use SurfaceTarget::*;
    // Each phase must reach at least one draw even if GPU readback is slow.
    vec![
        (37, Leave, "00-appearance"),
        (12, Hover(Area(Settings)), ""),
        (12, Press, ""),
        (28, Release, "01-settings"),
        (19, Hover(Sample(3)), "02-opal-hover"),
        (18, Press, "03-opal-held"),
        (20, Release, "04-opal-release"),
        (34, Leave, "05-opal-latched"),
        (34, Right(4), "06-ceramic"),
        (34, Right(0), "07-smoke"),
        (34, Right(1), "08-prism"),
        (34, Right(2), "09-frost"),
        (41, Right(3), "10-opal-again"),
        (12, Hover(Sample(4)), ""),
        (16, Press, "11-before-drag"),
        (15, Leave, "12-drag-out"),
        (26, Release, "13-cancelled"),
        (10, Hover(Area(Navigation)), ""),
        (11, Press, ""),
        (27, Release, "14-navigation"),
        (13, Hover(Sample(3)), ""),
        (12, Press, ""),
        (27, Release, "15-navigation-opal"),
        (12, Hover(Area(Settings)), ""),
        (11, Press, ""),
        (21, Release, ""),
        (35, Leave, "16-settings-retained"),
        (85, Tuning, "17-tuning"),
        (87, Menu, "18-go-to"),
    ]
}

fn pointer(w: &mut Window, cx: &mut App, action: Action, position: Point<Pixels>, held: bool) {
    use Action::*;
    let modifiers = Default::default();
    let button = MouseButton::Left;
    let input = match action {
        Hover(_) | Leave => MouseMoveEvent {
            position,
            modifiers,
            pressed_button: held.then_some(button),
        }
        .to_platform_input(),
        Press => MouseDownEvent {
            button,
            position,
            modifiers,
            click_count: 1,
            first_mouse: false,
        }
        .to_platform_input(),
        Release => MouseUpEvent {
            button,
            position,
            modifiers,
            click_count: 1,
        }
        .to_platform_input(),
        _ => unreachable!(),
    };
    w.dispatch_event(input, cx);
}

#[test]
#[ignore = "hidden Windows renderer, dedicated process, ffmpeg unless stills-only"]
fn render_iridescent_choices() {
    use Action::*;
    use Choice::*;
    use SurfaceTarget::{Navigation, Queue, Settings};
    let out = PathBuf::from(std::env::var_os("FORMA_UI_FRAMES").unwrap());
    let light = std::env::var("FORMA_UI_DARK").as_deref() != Ok("1");
    let stills = std::env::var("FORMA_UI_CHOICE_STILLS").as_deref() == Ok("1");
    let backdrop = std::env::var("FORMA_UI_CHOICE_BACKDROP").unwrap_or_default();
    let desktop = backdrop == "desktop";
    let base = if light {
        "choices-light"
    } else {
        "choices-dark"
    };
    std::fs::create_dir_all(&out).unwrap();
    assert_eq!(MATERIALS[3], SurfaceMaterial::DichroicOpal);
    let done = Rc::new(Cell::new(false));
    let finish = done.clone();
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
            assert!(s.netease.is_none());
            s.scan_rx = None;
            s.output_list_loading = true;
            s.preview_queue_store(root.path());
            Language::Chinese.apply();
            edition::seed(s, cx);
            s.toast = forma_ui::ToastState::new();
            s.reduced = true;
            s.preview_materials(light, w, cx);
            assert_eq!(s.settings_surface, Settings);
            assert_eq!(s.surfaces.get(Settings), SurfaceMaterial::DichroicOpal);
            match backdrop.as_str() {
                "" => {}
                "desktop" => {
                    s.desktop_backdrop = true;
                    s.backdrop_image = None;
                }
                "checker" => {
                    let image = image::RgbaImage::from_fn(1240, 820, |x, y| {
                        let c = if (x / 7 + y / 7) % 2 == 0 { 255 } else { 0 };
                        image::Rgba([c, c, c, 255])
                    });
                    s.backdrop_image = Some(
                        crate::visual::rgba_vec_to_render_image(image.into_raw(), 1240, 820)
                            .unwrap(),
                    );
                }
                _ => panic!("unexpected choice test backdrop: {backdrop}"),
            }
            // Start the motion review one step earlier than the interactive
            // preview, so both selection changes are visible in the recording.
            s.surfaces.set(Settings, SurfaceMaterial::PrismLiquid);
            s.surfaces.set(Navigation, SurfaceMaterial::CeramicMatte);
            s.settings_surface = Queue;
            s.settings_scroll().set_offset(Default::default());
            s.hub_focus.focus(w, cx);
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
                s.capture_step = None;
            })
            .unwrap();
            let rest = point(px(18.), px(410.));
            any.update(cx, |_, w, cx| {
                pointer(w, cx, Leave, rest, false);
                for _ in 0..4 {
                    draw(w, cx);
                }
                if stills {
                    let frame = w.render_to_image().unwrap();
                    frame.save(out.join(format!("{base}-probe.png"))).unwrap();
                    if desktop {
                        // D3D readback is premultiplied. Composite a blank spot
                        // next to the caption over the opposite desktop colour.
                        let at = |y: f32| {
                            let s = w.scale_factor();
                            frame.get_pixel((260. * s) as u32, (y * s) as u32).0
                        };
                        let [r, g, b, a] = at(19.);
                        let exposed = at(65.)[3];
                        let palette = if light {
                            ControlPalette::LIGHT
                        } else {
                            ControlPalette::DARK
                        };
                        let backing = if light { 0 } else { 255 - a };
                        let fill = [r, g, b].into_iter().fold(0u32, |rgb, c| {
                            rgb << 8 | u32::from(c.saturating_add(backing))
                        });
                        let ratio = forma_ui::contrast_ratio(palette.glass_text_muted(), fill);
                        println!("caption alpha {a}, unbacked gap {exposed}, contrast {ratio}");
                        assert!(ratio >= 4.5, "caption contrast {ratio}");
                        assert!(a >= 200 && exposed < 170, "caption and gap {a}/{exposed}");
                    }
                }
            })
            .unwrap();
            let cells = [
                Area(Settings),
                Area(Navigation),
                Sample(0),
                Sample(1),
                Sample(2),
                Sample(3),
                Sample(4),
            ];
            let hits = locate(win, cx, &cells);
            let mut expected = win
                .update(cx, |s, w, cx| {
                    assert_eq!(
                        s.surface_backdrop(false).is_none(),
                        desktop,
                        "wallpaper feed"
                    );
                    s.hub_focus.focus(w, cx);
                    s.reduced = false;
                    s.surfaces
                })
                .unwrap();
            let first = any
                .update(cx, |_, w, cx| {
                    pointer(w, cx, Leave, rest, false);
                    draw(w, cx);
                    w.render_to_image().unwrap()
                })
                .unwrap();
            let gestures = script();
            let frames: usize = gestures.iter().map(|g| g.0).sum();
            let dimensions = first.dimensions();
            let (tx, rx) = sync_channel(8);
            let encoder = (!stills).then(|| {
                let path = out.join(format!("{base}.mp4"));
                thread::spawn(move || motion::encode(path, first, rx, frames))
            });
            let mut start = 0;
            let mut area = Queue;
            let mut section = 2;
            let mut hover = None;
            let mut held = false;
            let mut samples = 0;
            for (duration, action, name) in gestures {
                println!("frame {start}/{frames}: {action:?} {name}");
                if matches!(action, Tuning) {
                    win.update(cx, |s, w, cx| s.focus.get("prefs.nav", cx).focus(w, cx))
                        .unwrap();
                    any.update(cx, |_, w, cx| draw(w, cx)).unwrap();
                }
                let mut focus = None;
                match action {
                    Hover(c) => hover = Some(c),
                    Leave => hover = None,
                    Press => {
                        assert!(!held);
                        held = true;
                        focus = Some(hover.unwrap().id());
                    }
                    Release => {
                        assert!(held);
                        held = false;
                        match hover {
                            Some(Area(t)) => area = t,
                            Some(Sample(i)) => expected.set(area, MATERIALS[i]),
                            None => {} // drag-out cancels
                        }
                    }
                    Right(i) => {
                        expected.set(area, MATERIALS[i]);
                        focus = Some(Sample(i).id());
                    }
                    Tuning => section = 1,
                    Menu => focus = Some("library:menu".to_owned()),
                }
                let position = hover
                    .map(|c| hits.iter().find(|h| h.0 == c).unwrap().1)
                    .unwrap_or(rest);
                any.update(cx, |_, w, cx| {
                    match action {
                        Right(_) => key(w, cx, "right"),
                        Tuning => key(w, cx, "up"),
                        Menu => key(w, cx, "alt-m"),
                        _ => pointer(w, cx, action, position, held),
                    }
                    draw(w, cx);
                })
                .unwrap();
                // Hold a separate clock for each gesture. A slow frame may
                // shorten a pose but can never swallow a down/up pair.
                let clock = Instant::now();
                let mut next = 0;
                while next < duration {
                    let due = Duration::from_secs_f64(next as f64 / FPS as f64);
                    if let Some(delay) = due.checked_sub(clock.elapsed()) {
                        cx.background_executor().timer(delay).await;
                    }
                    let slot = ((clock.elapsed().as_secs_f64() * FPS as f64) as usize)
                        .clamp(next, duration - 1);
                    let last = slot == duration - 1;
                    let frame = any
                        .update(cx, |_, w, cx| {
                            draw(w, cx);
                            (!stills || last && !name.is_empty())
                                .then(|| w.render_to_image().unwrap())
                        })
                        .unwrap();
                    if next == 0 || last {
                        win.update(cx, |s, w, cx| {
                            assert!(s.hub_page_open && s.netease.is_none());
                            assert_eq!(s.settings_section, section);
                            assert_eq!(s.library_nav.menu.is_some(), matches!(action, Menu));
                            assert_eq!(s.settings_surface, area, "{action:?}");
                            for t in SurfaceTarget::ALL {
                                assert_eq!(
                                    s.surfaces.get(t),
                                    expected.get(t),
                                    "{t:?} after {action:?}"
                                );
                            }
                            if let Some(id) = &focus {
                                assert!(
                                    s.focus.get(id.as_str(), cx).is_focused(w),
                                    "expected focus on {id}"
                                );
                            }
                        })
                        .unwrap();
                    }
                    if let Some(frame) = frame {
                        assert_eq!(frame.dimensions(), dimensions);
                        if stills {
                            frame.save(out.join(format!("{base}-{name}.png"))).unwrap();
                        } else {
                            tx.send((start + slot, frame.into_raw())).unwrap();
                            samples += 1;
                        }
                    }
                    // Feedback caps a time step at 50 ms. Keep drawing during
                    // stills too, omitting only the intermediate GPU readbacks.
                    next = slot + 1;
                }
                start += duration;
            }
            drop(tx);
            if let Some(task) = encoder {
                task.join().unwrap();
                println!("{dimensions:?} {samples}/{frames} native frames");
            }
            assert!(!held);
            assert_eq!(expected.get(Settings), SurfaceMaterial::DichroicOpal);
            assert_eq!(expected.get(Navigation), SurfaceMaterial::DichroicOpal);
            finish.set(true);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(done.get());
}
