//! Opt-in, isolated native material review. FORMA_UI_FRAMES is the output
//! directory. Set FORMA_UI_GLASS_ALL=1 for all five finishes in every scene.
use super::*;
use crate::surface_preferences::MATERIALS;
use gpui::{AsyncApp, InputEvent, KeyUpEvent, Keystroke, WindowHandle};

const WIDTH: u32 = 1240;
const HEIGHT: u32 = 820;

// A soft dusk sky with a sloping horizon and overlapping bands of light.
// The fine streaks cross several edges, so both refraction and over-blurring
// are easy to spot. The second exposure moves the light, never the controls.
fn landscape(light: bool, reverse: bool) -> image::RgbaImage {
    let sky = if light {
        [113., 175., 203.]
    } else {
        [17., 34., 57.]
    };
    let haze = if light {
        [249., 198., 157.]
    } else {
        [103., 67., 91.]
    };
    let water = if light {
        [48., 113., 132.]
    } else {
        [9., 33., 51.]
    };
    image::RgbaImage::from_fn(WIDTH, HEIGHT, |x, y| {
        let u = x as f32 / WIDTH as f32;
        let u = if reverse { 1. - u } else { u };
        let v = y as f32 / HEIGHT as f32;
        let horizon = 0.62 + 0.08 * (u * 7.0 + 0.6).sin() - u * 0.11;
        let dusk = (v / horizon).clamp(0., 1.);
        let sea = ((v - horizon + 0.04) * 4.4).clamp(0., 1.);
        let sea = sea * sea * (3. - 2. * sea);
        let d = u + 0.66 * v + 0.055 * (9. * v).sin();
        let band = |x: f32, width: f32| (-((d - x) / width).powi(2)).exp();
        let amber = band(0.56, 0.18) * 0.67 + band(0.73, 0.022) * 0.55 + band(1.27, 0.042);
        let jade = band(1.03, 0.16) * 0.74 + band(0.32, 0.03) + band(1.21, 0.013);
        let beam = 24. * (band(0.52, 0.009) + band(0.91, 0.015) + band(1.43, 0.02));
        let channel = |i: usize| {
            let air = sky[i] * (1. - dusk) + haze[i] * dusk;
            let c = air * (1. - sea)
                + water[i] * sea
                + beam
                + amber * [84., 41., 15.][i]
                + jade * [-22., 58., 61.][i];
            c.clamp(0., 255.) as u8
        };
        image::Rgba([channel(0), channel(1), channel(2), 255])
    })
}

fn set_wallpaper(
    s: &mut AppState,
    w: &mut Window,
    cx: &mut Context<AppState>,
    bg: image::RgbaImage,
) {
    // Explicitly invalidate the throttled video feed before another exposure.
    s.wallpaper_backdrop.clear(w);
    let next = crate::visual::rgba_vec_to_render_image(bg.into_raw(), WIDTH, HEIGHT).unwrap();
    if let Some(previous) = s.backdrop_image.replace(next) {
        cx.drop_image(previous, Some(w));
    }
    cx.notify();
}

fn key(win: WindowHandle<AppState>, cx: &mut AsyncApp, name: &'static str) {
    let any: gpui::AnyWindowHandle = win.into();
    any.update(cx, |_, w, cx| {
        let keystroke = Keystroke::parse(name).unwrap();
        w.dispatch_keystroke(keystroke.clone(), cx);
        w.dispatch_event(KeyUpEvent { keystroke }.to_platform_input(), cx);
    })
    .unwrap();
}

fn frame(win: WindowHandle<AppState>, cx: &mut AsyncApp) -> image::RgbaImage {
    win.update(cx, |s, _, cx| {
        for _ in 0..40 {
            s.hub_tick(1. / 60., cx);
        }
        s.immersive.tick(1. / 60., true);
    })
    .unwrap();
    let any: gpui::AnyWindowHandle = win.into();
    let image = any
        .update(cx, |_, w, cx| {
            for _ in 0..3 {
                w.refresh();
                w.draw(cx).clear(cx);
            }
            w.render_to_image().unwrap()
        })
        .unwrap();
    win.update(cx, |s, _, _| {
        assert!(s.netease.is_none());
        assert_eq!(s.surface_backdrop(false).is_some(), s.backdrop_image.is_some());
    })
    .unwrap();
    assert!(image.width() >= 640 && image.height() >= 480);
    image
}

// A sampled wallpaper is already composited into the material. Also exercise
// the transparent window with no sample, where the exported alpha is what
// Windows actually receives. Never capture the user's desktop.
fn desktop_workspace(
    win: WindowHandle<AppState>,
    cx: &mut AsyncApp,
) -> (image::RgbaImage, bool) {
    let (prefs, wallpaper) = win.update(cx, |s, w, cx| {
        let prefs = s.surfaces;
        for t in SurfaceTarget::CARDS.into_iter().chain([SurfaceTarget::Canvas]) {
            let material = match t {
                SurfaceTarget::Playback | SurfaceTarget::Recommendations | SurfaceTarget::Canvas
                    => SurfaceMaterial::DichroicOpal,
                _ => SurfaceMaterial::PrismLiquid,
            };
            s.surfaces.set(t, material);
        }
        s.desktop_backdrop = true;
        s.wallpaper_backdrop.clear(w);
        cx.notify();
        (prefs, s.backdrop_image.take())
    }).unwrap();
    let image = frame(win, cx);
    let ok = win.update(cx, |s, w, cx| {
        let dpi = w.scale_factor();
        let mut ok = true;
        for (index, target) in SurfaceTarget::CARDS.into_iter().enumerate() {
            let [x, y, width, height] = s.visual_card_rect(index);
            let mut coverage = Vec::new();
            // Inset from the bevel and use a low percentile to ignore opaque
            // cover art, type, keys and icons without accepting a clear rim.
            for row in 1..20 {
                for col in 1..20 {
                    let u = x + SPACE_INSET + width * col as f32 / 20.;
                    let v = y + SPACE_INSET + s.content_top + height * row as f32 / 20.;
                    if let Some(pixel) = image.get_pixel_checked((u * dpi) as u32, (v * dpi) as u32) {
                        coverage.push(pixel[3]);
                    }
                }
            }
            coverage.sort_unstable();
            let alpha = coverage[coverage.len() / 10];
            println!("desktop {target:?} p10 alpha {alpha}/255");
            // Check the *composited* coverage of both glass layers. Matching
            // another opaque card is not evidence of desktop transmission.
            ok &= (32..=115).contains(&alpha);
        }
        s.surfaces = prefs;
        s.desktop_backdrop = false;
        s.backdrop_image = wallpaper;
        cx.notify();
        ok
    }).unwrap();
    (image, ok)
}

// Optional real pointer sweep through the settings sliders. Read the
// physical track from its focus ring, so no screenshot coordinates or
// writes to a personal profile are needed.
fn record_controls(
    win: WindowHandle<AppState>,
    cx: &mut AsyncApp,
    out: &std::path::Path,
    theme: &str,
) {
    use crate::surface_preferences::GlassControl::{self, *};
    use gpui::{MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent};
    let any: gpui::AnyWindowHandle = win.into();
    let target = SurfaceTarget::Settings;
    let saved = win.update(cx, |s, _, _| s.surfaces).unwrap();
    key(win, cx, "tab");
    let bounds = |cx: &mut AsyncApp, control: Option<GlassControl>| {
        win.update(cx, |s, w, cx| match control {
            None => s.hub_focus.focus(w, cx),
            Some(c) => s.focus.get(format!("prefs.glass.{}", c.key()), cx).focus(w, cx),
        }).unwrap();
        any.update(cx, |_, w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
            w.debug_quad_bounds()
        }).unwrap()
    };
    let base = bounds(cx, None);
    let tracks = GlassControl::ALL.map(|control| {
        let mut added = bounds(cx, Some(control));
        for old in &base {
            if let Some(i) = added.iter().position(|b| b == old) {
                added.swap_remove(i);
            }
        }
        let track = added.iter().find(|b| {
            b.size.width > px(120.) && b.size.height > px(20.) && b.size.height < px(50.)
        }).unwrap_or_else(|| panic!("missing {control:?} slider: {added:?}"));
        println!("{control:?} track {track:?}");
        *track
    });
    bounds(cx, None);
    let first = frame(win, cx);
    let path = out.join(format!("glass-{theme}-controls.mp4"));
    let (tx, rx) = std::sync::mpsc::sync_channel(3);
    let script = [(Opacity, 88u8, 72), (Opacity, 12, 88), (Highlights, 175, 50),
                  (Refraction, 185, 50), (Opacity, 25, 35)];
    let count = 32 + script.iter().map(|m| m.2 + 24).sum::<usize>() + 24;
    let task = std::thread::spawn(move || motion::encode(path, first, rx, count));
    let mut slot = 32;
    for (control, stop, duration) in script {
        let track = tracks[control as usize];
        let start = win.update(cx, |s, _, _| s.surfaces.level(target, control)).unwrap();
        let point_at = |level: f32| {
            let width = f32::from(track.size.width) - 22.;
            gpui::point(track.left() + px(11. + width * level / control.max() as f32), track.center().y)
        };
        let press = point_at(start as f32);
        let button = MouseButton::Left;
        let modifiers = Default::default();
        any.update(cx, |_, w, cx| {
            w.dispatch_event(MouseMoveEvent { position: press, modifiers, pressed_button: None }.to_platform_input(), cx);
            w.refresh();
            w.draw(cx).clear(cx);
            w.dispatch_event(MouseDownEvent {
                button, position: press, modifiers, click_count: 1, first_mouse: false,
            }.to_platform_input(), cx);
        }).unwrap();
        for i in 0..=duration {
            let phase = i as f32 / duration as f32;
            let ease = phase * phase * (3. - 2. * phase);
            let position = point_at(start as f32 + ease * (stop as f32 - start as f32));
            let image = any.update(cx, |_, w, cx| {
                w.dispatch_event(MouseMoveEvent { position, modifiers, pressed_button: Some(button) }.to_platform_input(), cx);
                if i == duration {
                    w.dispatch_event(MouseUpEvent { position, modifiers, button, click_count: 1 }.to_platform_input(), cx);
                }
                w.refresh();
                w.draw(cx).clear(cx);
                w.render_to_image().unwrap()
            }).unwrap();
            if i == duration {
                win.update(cx, |s, _, _| {
                    let got = s.surfaces.level(target, control);
                    println!("{control:?} {start} -> {got}, expected {stop}");
                    assert!(got.abs_diff(stop) <= 2);
                    assert!(!s.glass_drags[control as usize].get());
                    assert!(!s.surfaces.is_tuned(SurfaceTarget::Library));
                }).unwrap();
                if matches!(control, Opacity) {
                    image.save(out.join(format!("glass-{theme}-opacity-{stop}.png"))).unwrap();
                }
            }
            tx.send((slot + i, image.into_raw())).unwrap();
        }
        slot += duration + 24;
    }
    drop(tx);
    task.join().unwrap();
    win.update(cx, |s, w, cx| {
        s.surfaces = saved;
        s.hub_focus.focus(w, cx);
        cx.notify();
    }).unwrap();
}

// Probe the settings body, excluding exposed wallpaper and the moving rim.
// A frozen texture or an opaque replacement fails independently of exact
// shader colours, DPI, antialiasing and font rasterisation.
fn transmission(
    win: WindowHandle<AppState>,
    cx: &mut AsyncApp,
    a: &image::RgbaImage,
    b: &image::RgbaImage,
) -> bool {
    assert_eq!(a.dimensions(), b.dimensions());
    let (rect, dpi) = win
        .update(cx, |s, w, _| {
            (s.settings_scroll().bounds(), w.scale_factor())
        })
        .unwrap();
    let physical = |x: gpui::Pixels| (f32::from(x) * dpi).round() as u32;
    let x0 = physical(rect.left() + px(12.));
    let y0 = physical(rect.top() + px(12.));
    let x1 = physical(rect.right() - px(12.)).min(a.width());
    let y1 = physical(rect.bottom() - px(12.)).min(a.height());
    let mut changed = 0;
    let mut samples = 0;
    for y in (y0..y1).step_by(9) {
        for x in (x0..x1).step_by(9) {
            let c = a.get_pixel(x, y);
            let d = b.get_pixel(x, y);
            samples += 1;
            if (0..3).any(|i| c[i].abs_diff(d[i]) > 1) {
                changed += 1;
            }
        }
    }
    println!("settings {rect:?} at {dpi}x, light response {changed}/{samples}");
    samples > 200 && changed * 20 > samples
}

#[test]
#[ignore = "hidden Windows renderer, dedicated process"]
fn render_glass_workspaces() {
    let out = PathBuf::from(std::env::var_os("FORMA_UI_FRAMES").unwrap());
    std::fs::create_dir_all(&out).unwrap();
    let all = std::env::var("FORMA_UI_GLASS_ALL").as_deref() == Ok("1");
    let done = Rc::new(Cell::new(false));
    let finish = done.clone();
    let passed = Rc::new(Cell::new(0));
    let responses = passed.clone();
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
            for light in [true, false] {
                forma_gpui::prepare_porcelain(light, cx);
            }
            s.scan_rx = None;
            s.output_list_loading = true;
            s.preview_queue_store(root.path());
            Language::Chinese.apply();
            edition::seed(s, cx);
            s.toast = forma_ui::ToastState::new();
            s.reduced = true;
            s.desktop_backdrop = false;
            w.resize(size(px(WIDTH as f32), px(HEIGHT as f32)));
        })
        .unwrap();
        cx.spawn(async move |cx| {
            let _root = root;
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            any.update(cx, |_, w, cx| w.bounds_changed(cx)).unwrap();

            for (light, theme) in [(true, "light"), (false, "dark")] {
                let bg = landscape(light, false);
                bg.save(out.join(format!("glass-{theme}-background.png")))
                    .unwrap();
                win.update(cx, |s, w, cx| {
                    s.preview_materials(light, w, cx);
                    assert_eq!(
                        s.surfaces.get(SurfaceTarget::Settings),
                        SurfaceMaterial::DichroicOpal
                    );
                    set_wallpaper(s, w, cx, bg.clone());
                    s.settings_scroll().set_offset(Default::default());
                    s.hub_focus.focus(w, cx);
                })
                .unwrap();
                for mat in MATERIALS {
                    if !all && mat != SurfaceMaterial::DichroicOpal {
                        continue;
                    }
                    let save = |label: &str, image: &image::RgbaImage| {
                        let name = format!("glass-{theme}-{}-{label}.png", mat.id());
                        println!("{name} {:?}", image.dimensions());
                        image.save(out.join(name)).unwrap();
                    };
                    win.update(cx, |s, w, cx| {
                        for target in SurfaceTarget::ALL {
                            if target != SurfaceTarget::Canvas {
                                s.surfaces.set(target, mat);
                            }
                        }
                        s.open_canvas_page(3, cx);
                        s.pick_preference(2, cx);
                        s.hub_focus.focus(w, cx);
                        cx.notify();
                    })
                    .unwrap();
                    let settings = frame(win, cx);
                    save("settings", &settings);
                    win.update(cx, |s, _, _| {
                        assert!(s.hub_page_open && s.hub_page_target == Some(3));
                        assert_eq!(s.settings_section, 2);
                        assert_eq!(s.settings_surface, SurfaceTarget::Settings);
                        assert_eq!(s.surfaces.get(SurfaceTarget::Settings), mat);
                    })
                    .unwrap();
                    if mat == SurfaceMaterial::DichroicOpal {
                        if std::env::var_os("FORMA_GLASS_SWEEP").is_some() {
                            record_controls(win, cx, &out, theme);
                        }
                        let reversed = landscape(light, true);
                        win.update(cx, |s, w, cx| set_wallpaper(s, w, cx, reversed))
                            .unwrap();
                        let second = frame(win, cx);
                        save("settings-mirror", &second);
                        // Collect the remaining scenes even on an opaque regression.
                        if transmission(win, cx, &settings, &second) {
                            responses.set(responses.get() + 1);
                        }
                        let wallpaper = win.update(cx, |s, w, cx| {
                            s.desktop_backdrop = true;
                            s.wallpaper_backdrop.clear(w);
                            cx.notify();
                            s.backdrop_image.take()
                        }).unwrap();
                        save("desktop-settings", &frame(win, cx));
                        win.update(cx, |s, w, cx| {
                            s.desktop_backdrop = false;
                            s.backdrop_image = wallpaper;
                            set_wallpaper(s, w, cx, bg.clone());
                        }).unwrap();
                    }

                    key(win, cx, "alt-m");
                    save("menu", &frame(win, cx));
                    win.update(cx, |s, _, _| assert!(s.library_nav.menu.is_some()))
                        .unwrap();
                    key(win, cx, "alt-m");
                    win.update(cx, |s, _, cx| {
                        assert!(s.library_nav.menu.is_none());
                        assert!(s.navigate_back(cx));
                    })
                    .unwrap();
                    save("workspace", &frame(win, cx));
                    if mat == SurfaceMaterial::DichroicOpal {
                        win.update(cx, |s, _, cx| {
                            s.desktop_backdrop = true;
                            cx.notify();
                        }).unwrap();
                        let mixed = frame(win, cx);
                        save("desktop-wallpaper", &mixed);
                        // The body still exposes the desktop behind a wallpaper.
                        // Probe the wide empty strip above the centre cover.
                        let point = (mixed.width() / 2, mixed.height() / 7);
                        let alpha = mixed.get_pixel(point.0, point.1)[3];
                        println!("desktop + wallpaper alpha {alpha}/255");
                        assert!(alpha > 150 && alpha < 226, "second opaque wallpaper: {alpha}");
                        let (desktop, transparent) = desktop_workspace(win, cx);
                        save("desktop", &desktop);
                        if transparent {
                            responses.set(responses.get() + 1);
                        }
                    }

                    win.update(cx, |s, w, cx| {
                        assert!(!s.hub_page_open && !s.search_open && !s.immersive.sheet_open);
                        s.open_listening_tools(w, cx);
                    })
                    .unwrap();
                    save("center", &frame(win, cx));
                    win.update(cx, |s, w, cx| {
                        assert!(s.immersive.sheet_open && s.immersive.sheet_tab == 2);
                        s.close_control_center(cx);
                        s.immersive.tick(1. / 60., true);
                        s.hub_focus.focus(w, cx);
                        // No provider, no network. Complete the seeded search and
                        // cancel its debounce before yielding to the event loop.
                        edition::populate_search(s, cx);
                    })
                    .unwrap();
                    // Mount the real editor before dispatching navigation.
                    // The current row and its expanded recording are distinct.
                    any.update(cx, |_, w, cx| {
                        w.refresh();
                        w.draw(cx).clear(cx);
                    })
                    .unwrap();
                    key(win, cx, "down");
                    save("search", &frame(win, cx));
                    win.update(cx, |s, w, cx| {
                        assert!(s.search_open && !s.search_online.is_empty());
                        assert!(s.search_input.read(cx).focus_handle(cx).is_focused(w));
                        assert!(matches!(
                            s.search_selected,
                            Some(crate::state::SearchSelection::Online(0))
                        ));
                        assert!(!s.immersive.sheet_open && !s.search_loading);
                        s.close_search(cx);
                        s.search_mix.jump_to(0.);
                        s.hub_focus.focus(w, cx);
                    })
                    .unwrap();
                }
                win.update(cx, |s, w, cx| {
                    s.wallpaper_backdrop.clear(w);
                    if let Some(bg) = s.backdrop_image.take() {
                        cx.drop_image(bg, Some(w));
                    }
                })
                .unwrap();
            }
            finish.set(true);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(done.get());
    assert_eq!(
        passed.get(),
        4,
        "missing wallpaper or transparent desktop transmission in one or both themes"
    );
}
