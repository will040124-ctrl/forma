//! Isolated Windows review of the same controls in settings and the floating
//! menus. Run this test alone with FORMA_UI_FRAMES pointing to an empty folder.
//! FORMA_UI_EXTENDED=1 adds compact and wide windows plus populated DSP rows.
use super::*;
use crate::i18n::Language;
use std::time::Duration;

mod choices;
mod glass;
mod keyboard;
mod material;
mod motion;
mod panels;
mod relief;

#[test]
#[ignore = "offscreen Windows renderer, dedicated process"]
fn render_menu_controls() {
    let out = PathBuf::from(std::env::var_os("FORMA_UI_FRAMES").unwrap());
    let extended = std::env::var("FORMA_UI_EXTENDED").as_deref() == Ok("1");
    let panels_only = std::env::var("FORMA_UI_PANELS").as_deref() == Ok("1");
    std::fs::create_dir_all(&out).unwrap();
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
                    window_background: if panels_only {
                        gpui::WindowBackgroundAppearance::Transparent
                    } else {
                        Default::default()
                    },
                    ..Default::default()
                },
                |_, cx| cx.new(|cx| AppState::new(cx, root.path().to_owned())),
            )
            .unwrap();
        let any: gpui::AnyWindowHandle = win.into();
        win.update(cx, |s, w, cx| {
            assert!(s.netease.is_none());
            s.engine = forma_audio::Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
            s.preview_queue_store(root.path());
            s.scan_rx = None;
            s.reduced = true;
            s.output_list_loading = true;
            edition::seed(s, cx);
            s.toast = forma_ui::ToastState::new();
            s.open_canvas_page(3, cx);
            s.output_list = Some(forma_audio::OutputDeviceList {
                devices: vec![
                    forma_audio::OutputDevice {
                        id: "speakers".into(),
                        name: "Realtek Audio".into(),
                    },
                    forma_audio::OutputDevice {
                        id: "headphones".into(),
                        name: "USB Audio DAC".into(),
                    },
                ],
                default_id: Some("speakers".into()),
            });
            s.output_list_loading = false;
            s.hub_focus.focus(w, cx);
        })
        .unwrap();
        cx.spawn(async move |cx| {
            let _root = root;
            let draw = |cx: &mut gpui::AsyncApp, name: &str| {
                win.update(cx, |s, _, cx| {
                    for _ in 0..36 {
                        s.hub_tick(1. / 60., cx);
                    }
                    assert!(s.netease.is_none());
                })
                .unwrap();
                any.update(cx, |_, w, cx| {
                    for _ in 0..3 {
                        w.refresh();
                        w.draw(cx).clear(cx);
                    }
                    let image = w.render_to_image().unwrap();
                    println!(
                        "{name}: {} × {} {:?}",
                        image.width(),
                        image.height(),
                        w.viewport_size()
                    );
                    assert!(image.width() > 500 && image.height() > 360);
                    image.save(out.join(format!("{name}.png"))).unwrap();
                })
                .unwrap();
            };
            if panels_only {
                panels::render(win, cx, draw).await;
                finish.set(true);
                cx.update(|cx| cx.quit());
                return;
            }
            let mut layouts = vec![
                (Language::Chinese, true, 1240., 820.),
                (Language::Chinese, false, 960., 706.),
                (Language::German, false, 640., 480.),
                (Language::English, true, 900., 710.),
                (Language::Japanese, true, 720., 590.),
            ];
            if extended {
                layouts.extend([
                    (Language::Chinese, true, 640., 480.),
                    (Language::German, true, 1240., 820.),
                    (Language::Japanese, false, 1240., 820.),
                ]);
            }
            for (language, light, width, height) in layouts {
                let prefix = format!("{}-{width}", language.code());
                win.update(cx, |s, w, cx| {
                    language.apply();
                    w.resize(size(px(width), px(height)));
                    s.theme_light = light;
                    cx.notify();
                })
                .unwrap();
                cx.background_executor()
                    .timer(Duration::from_millis(130))
                    .await;
                any.update(cx, |_, w, cx| w.bounds_changed(cx)).unwrap();
                for (index, name) in [
                    "output",
                    "tuning",
                    "look",
                    "lyrics",
                    "library",
                    "sources",
                    "downloads",
                ]
                .iter()
                .enumerate()
                {
                    win.update(cx, |s, _, cx| {
                        s.pick_preference(index, cx);
                        s.settings_scroll().set_offset(Default::default());
                    })
                    .unwrap();
                    draw(cx, &format!("{prefix}-{name}"));
                    if extended && index == 2 {
                        // At the minimum width the material picker is below the
                        // fold. Exercise the bottom of the real scroll view too.
                        let previous = win
                            .update(cx, |s, _, cx| {
                                let saved = (s.settings_surface, s.surfaces);
                                s.settings_surface = SurfaceTarget::Settings;
                                s.surfaces.set(SurfaceTarget::Settings, SurfaceMaterial::DichroicOpal);
                                let scroll = s.settings_scroll();
                                scroll.set_offset(point(px(0.), -scroll.max_offset().y));
                                cx.notify();
                                saved
                            })
                            .unwrap();
                        draw(cx, &format!("{prefix}-look-materials"));
                        win.update(cx, |s, _, cx| {
                            (s.settings_surface, s.surfaces) = previous;
                            s.settings_scroll().set_offset(Default::default());
                            cx.notify();
                        })
                        .unwrap();
                    }
                    if index == 1 {
                        let original = win
                            .update(cx, |s, _, cx| {
                                let dsp = s.dsp.clone();
                                s.set_dsp(forma_audio::DspConfig::preset_harman(), cx);
                                dsp
                            })
                            .unwrap();
                        draw(cx, &format!("{prefix}-tuning-active"));
                        if extended {
                            let saved = win.update(cx, |s, _, cx| {
                                let mut dsp = s.dsp.clone();
                                let last = s.last_crossfeed;
                                dsp.crossfeed = forma_audio::CrossfeedMode::CMoy;
                                dsp.replay_gain = forma_audio::ReplayGainMode::Track;
                                s.set_dsp(dsp, cx);
                                let selected = s.selected.expect("edition track");
                                let track = &s.tracks[selected];
                                (last, selected, track.rg_track_gain, track.rg_album_gain)
                            }).unwrap();
                            draw(cx, &format!("{prefix}-tuning-crossfeed"));
                            win.update(cx, |s, _, cx| {
                                let mut dsp = s.dsp.clone();
                                dsp.peq_preset_name = "AutoEQ • Sennheiser HD 800 S — Over-Ear 2018".into();
                                let track = &mut s.tracks[saved.1];
                                if matches!(language, Language::Japanese | Language::English) {
                                    dsp.replay_gain = forma_audio::ReplayGainMode::Album;
                                    track.rg_album_gain = Some(-10.8);
                                    track.rg_track_gain = None;
                                } else {
                                    track.rg_track_gain = Some(-12.4);
                                }
                                s.set_dsp(dsp, cx);
                            }).unwrap();
                            draw(cx, &format!("{prefix}-tuning-custom"));
                            if height <= 590. {
                                // In compact layouts the crossfeed and ReplayGain
                                // rows are below the equalizer and preamp.
                                win.update(cx, |s, _, _| {
                                    let y = if language == Language::German { -411. } else { -350. };
                                    s.settings_scroll().set_offset(point(px(0.), px(y)));
                                }).unwrap();
                                draw(cx, &format!("{prefix}-tuning-processing"));
                            }
                            win.update(cx, |s, _, cx| {
                                let (last, selected, track, album) = saved;
                                s.tracks[selected].rg_track_gain = track;
                                s.tracks[selected].rg_album_gain = album;
                                s.settings_scroll().set_offset(Default::default());
                                s.set_dsp(original, cx);
                                s.last_crossfeed = last;
                            }).unwrap();
                        } else {
                            win.update(cx, |s, _, cx| s.set_dsp(original, cx)).unwrap();
                        }
                    }
                }
                win.update(cx, |s, w, cx| {
                    s.library_nav.menu = Some(10);
                    s.focus.get("library:menu", cx).focus(w, cx);
                    cx.notify();
                })
                .unwrap();
                draw(cx, &format!("{prefix}-menu"));
                win.update(cx, |s, w, cx| {
                    s.library_nav.menu = None;
                    s.open_listening_tools(w, cx);
                })
                .unwrap();
                for tab in [2, 1, 4] {
                    win.update(cx, |s, _, cx| {
                        s.immersive.sheet_tab = tab;
                        s.immersive.tick(1. / 60., true);
                        cx.notify();
                    })
                    .unwrap();
                    draw(cx, &format!("{prefix}-center-{tab}"));
                }
                win.update(cx, |s, w, cx| {
                    s.close_control_center(cx);
                    s.immersive.tick(1. / 60., true);
                    s.hub_focus.focus(w, cx);
                })
                .unwrap();
            }
            Language::Chinese.apply();
            finish.set(true);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(done.get());
}
