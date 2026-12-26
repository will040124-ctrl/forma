//! Dispatch both halves of a real key gesture through the workspace and
//! settings controls. The host omits native title-bar and GPU-only layers.
use super::*;
use gpui::{Entity, EntityInputHandler, InputEvent, KeyUpEvent, Keystroke, Render, TestAppContext};

struct Workspace(Entity<AppState>);

impl Render for Workspace {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.0.update(cx, |s, cx| {
            div()
                .id("keyboard-root")
                .size_full()
                .track_focus(&s.immersive.stage_focus)
                .on_key_down(cx.listener(AppState::handle_main_key))
                .child(s.render_hub(w, cx))
                .children(s.navigation_menu(cx))
        })
    }
}

#[gpui::test]
fn workspace_settings_crossfeed(cx: &mut TestAppContext) {
    use forma_audio::{CrossfeedMode, DsdMode, DspConfig, ReplayGainMode};
    let dir = tempfile::tempdir().unwrap();
    let state = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
    let mut expected = DspConfig {
        replay_gain: ReplayGainMode::Album,
        rg_prevent_clipping: false,
        dsd_mode: DsdMode::PcmOnly,
        ..DspConfig::preset_harman()
    };
    state.update(cx, |s, cx| {
        assert!(s.netease.is_none() && crate::state::app_profile_dir().is_none());
        s.scan_rx = None;
        s.output_list_loading = true;
        s.preview_queue_store(dir.path());
        // An accidental Space shortcut would select this isolated fixture.
        let mut track = demo_track();
        track.path = dir.path().join("unused.flac");
        s.tracks.push(track);
        s.reduced = true;
        s.vw = 1240.;
        s.vh = 820.;
        s.set_dsp(expected.clone(), cx);
        s.open_canvas_page(3, cx);
        s.pick_preference(1, cx);
        for _ in 0..4 {
            s.hub_tick(1. / 60., cx);
        }
    });
    let win = cx.open_window(size(px(1240.), px(820.)), |_, _| Workspace(state.clone()));
    cx.run_until_parked();
    let toggle = state.update(cx, |s, cx| s.focus.get("hub.dsp.cf.toggle", cx));
    win.update(cx, |_, w, cx| toggle.focus(w, cx)).unwrap();
    let check = |cx: &mut TestAppContext, dsp: &DspConfig| {
        state.update(cx, |s, _| {
            assert_eq!(&s.dsp, dsp);
            assert!(s.hub_page_open && s.settings_section == 1);
            assert!(s.selected.is_none() && s.playback_generation == 0 && !s.snap.playing);
        });
    };
    let press = |cx: &mut TestAppContext, key: &'static str| {
        let before = state.update(cx, |s, _| s.dsp.clone());
        cx.simulate_keystrokes(win.into(), key);
        check(cx, &before);
        win.update(cx, |_, w, cx| {
            let up = KeyUpEvent {
                keystroke: Keystroke::parse(key).unwrap(),
            };
            w.dispatch_event(up.to_platform_input(), cx);
            w.refresh();
        })
        .unwrap();
        cx.run_until_parked();
    };

    press(cx, "enter");
    expected.crossfeed = CrossfeedMode::Default;
    check(cx, &expected);
    // The three choices precede the switch. Navigate to the middle key.
    for key in ["shift-tab", "shift-tab", "enter", "tab", "tab"] {
        press(cx, key);
    }
    expected.crossfeed = CrossfeedMode::CMoy;
    check(cx, &expected);
    for mode in [CrossfeedMode::Off, CrossfeedMode::CMoy] {
        win.update(cx, |_, w, _| assert!(toggle.is_focused(w)))
            .unwrap();
        press(cx, "space");
        expected.crossfeed = mode;
        check(cx, &expected);
    }

    // Hit the actual reset key in the fixed header above the scroll viewport.
    let bounds = state.update(cx, |s, _| s.settings_scroll().bounds());
    let position = point(bounds.right() - px(68.), bounds.top() - px(38.));
    win.update(cx, |_, w, cx| {
        let button = MouseButton::Left;
        let modifiers = Default::default();
        for event in [
            MouseMoveEvent {
                position,
                modifiers,
                pressed_button: None,
            }
            .to_platform_input(),
            MouseDownEvent {
                position,
                modifiers,
                button,
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            MouseUpEvent {
                position,
                modifiers,
                button,
                click_count: 1,
            }
            .to_platform_input(),
        ] {
            w.dispatch_event(event, cx);
        }
        w.refresh();
    })
    .unwrap();
    cx.run_until_parked();
    check(
        cx,
        &DspConfig {
            crossfeed: expected.crossfeed,
            replay_gain: expected.replay_gain,
            rg_prevent_clipping: expected.rg_prevent_clipping,
            dsd_mode: expected.dsd_mode,
            ..DspConfig::preset_flat()
        },
    );
}

#[gpui::test]
fn workspace_settings_keyboard(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let state = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
    state.update(cx, |s, cx| {
        // AppState uses NullSink in tests. Avoid starting device discovery.
        s.scan_rx = None;
        s.output_list_loading = true;
        s.reduced = true;
        s.vw = 1180.;
        s.vh = 760.;
        s.open_canvas_page(3, cx);
        s.pick_preference(2, cx);
        for _ in 0..4 {
            s.hub_tick(1. / 60., cx);
        }
    });
    let win = cx.open_window(size(px(1180.), px(760.)), |_, _| Workspace(state.clone()));
    cx.run_until_parked();
    win.update(cx, |_, w, cx| state.read(cx).hub_focus.clone().focus(w, cx))
        .unwrap();
    let release = |cx: &mut TestAppContext, key: &'static str| {
        win.update(cx, |_, w, cx| {
            let up = KeyUpEvent {
                keystroke: Keystroke::parse(key).unwrap(),
            };
            w.dispatch_event(up.to_platform_input(), cx);
            w.refresh();
        })
        .unwrap();
        cx.run_until_parked();
    };
    let press = |cx: &mut TestAppContext, key: &'static str| {
        cx.simulate_keystrokes(win.into(), key);
        release(cx, key);
    };
    let focused = |cx: &mut TestAppContext, id: &str| {
        win.update(cx, |_, w, cx| {
            state.update(cx, |s, cx| {
                assert!(s.focus.get(id, cx).is_focused(w), "expected focus on {id}");
            })
        })
        .unwrap();
    };

    press(cx, "tab");
    focused(cx, "prefs.nav");
    press(cx, "down");
    state.update(cx, |s, _| assert_eq!(s.settings_section, 3));
    press(cx, "up");
    state.update(cx, |s, _| assert_eq!(s.settings_section, 2));
    press(cx, "tab");
    focused(cx, "prefs.locale");
    press(cx, "shift-tab");
    focused(cx, "prefs.nav");
    for id in ["prefs.locale", "prefs.colors", "prefs.motion"] {
        press(cx, "tab");
        focused(cx, id);
    }
    for (key, before) in [("enter", true), ("space", false)] {
        cx.simulate_keystrokes(win.into(), key);
        state.update(cx, |s, _| {
            assert_eq!(s.reduced, before, "{key} fired on key-down")
        });
        release(cx, key);
        state.update(cx, |s, _| assert_eq!(s.reduced, !before));
        focused(cx, "prefs.motion");
    }

    press(cx, "alt-m");
    focused(cx, "library:menu");
    let cursor = state.update(cx, |s, _| s.library_nav.menu.unwrap());
    press(cx, "tab");
    focused(cx, "library:menu");
    state.update(cx, |s, _| assert_ne!(s.library_nav.menu, Some(cursor)));
    press(cx, "escape");
    focused(cx, "prefs.motion");

    // Modal state must never let the workspace take a Tab behind the scrim.
    state.update(cx, |s, _| s.login_open = true);
    press(cx, "shift-tab");
    focused(cx, "prefs.motion");
    state.update(cx, |s, cx| {
        s.login_open = false;
        s.downloads.scope.provider = Some("netease");
        s.pick_preference(6, cx);
    });
    win.update(cx, |_, w, _| w.refresh()).unwrap();
    cx.run_until_parked();
    win.update(cx, |_, w, cx| {
        let field = state.read(cx).download_search_input.clone().unwrap();
        field.read(cx).focus_handle(cx).focus(w, cx);
    })
    .unwrap();
    for key in ["enter", "g", "space", "f", "l", "backspace"] {
        press(cx, key);
        state.update(cx, |s, _| {
            assert!(s.hub_page_open && !s.immersive.sheet_open && !s.immersive.enabled);
        });
    }
    state.update(cx, |s, cx| {
        assert_eq!(
            s.download_search_input.as_ref().unwrap().read(cx).value(),
            "g f"
        );
    });
    press(cx, "escape");
    focused(cx, "downloads.view");

    // The file template has its own editor and cancellation route.
    let original = win
        .update(cx, |_, w, cx| {
            state.update(cx, |s, cx| {
                s.downloads.view = crate::downloads::View::Tasks;
                s.downloads.show_options = true;
                s.focus.get("downloads.template", cx).focus(w, cx);
                w.refresh();
                s.downloads.options.output.template.clone()
            })
        })
        .unwrap();
    cx.run_until_parked();
    for key in ["enter", "ctrl-a", "f", "space", "g"] {
        press(cx, key);
    }
    state.update(cx, |s, cx| {
        assert_eq!(
            s.download_template_input.as_ref().unwrap().read(cx).value(),
            "f g"
        );
    });
    press(cx, "escape");
    focused(cx, "downloads.template");
    state.update(cx, |s, _| {
        assert!(s.hub_page_open && s.download_template_input.is_none());
        assert_eq!(s.downloads.options.output.template, original);
    });

    // A marked candidate keeps focus until composition ends. Escape then
    // cancels just the draft, leaving the settings page open.
    cx.simulate_window_resize(win.into(), size(px(720.), px(480.)));
    win.update(cx, |_, w, cx| {
        state.update(cx, |s, cx| {
            s.vw = 720.;
            s.vh = 480.;
            s.hub_tick(1. / 60., cx);
            s.pick_preference(0, cx);
            s.focus.get("prefs.profile-edit", cx).focus(w, cx);
            w.refresh();
        })
    })
    .unwrap();
    cx.run_until_parked();
    press(cx, "enter");
    let name = state.update(cx, |s, _| s.profile_name_input.clone().unwrap());
    for key in ["ctrl-a", "f", "space", "g"] {
        press(cx, key);
    }
    win.update(cx, |_, w, cx| {
        name.update(cx, |field, cx| {
            assert_eq!(field.value(), "f g");
            field.replace_and_mark_text_in_range(None, "名", Some(1..1), w, cx);
        })
    })
    .unwrap();
    press(cx, "tab");
    win.update(cx, |_, w, cx| {
        name.update(cx, |field, cx| {
            assert!(field.focus_handle().is_focused(w) && field.is_composing());
            field.unmark_text(w, cx);
        })
    })
    .unwrap();
    press(cx, "tab");
    focused(cx, "prefs.profile-save");
    let scroll = state.update(cx, |s, _| s.settings_scroll().clone());
    let revealed = scroll.offset().y;
    assert!(
        revealed < px(0.),
        "Tab must reveal the offscreen Save action"
    );
    // A pointer wheel event without a preceding MouseMove leaves GPUI in
    // keyboard modality. The old focus must not pull the viewport back.
    win.update(cx, |_, w, cx| {
        let event = gpui::ScrollEvent {
            position: scroll.bounds().center(),
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(500.))),
            ..Default::default()
        };
        w.dispatch_event(event.to_platform_input(), cx);
        w.refresh();
    })
    .unwrap();
    cx.run_until_parked();
    let manual = scroll.offset().y;
    assert!(
        manual > revealed,
        "wheel must keep its offset after a repaint"
    );
    focused(cx, "prefs.profile-save");
    press(cx, "shift-tab");
    win.update(cx, |_, w, cx| {
        assert!(name.read(cx).focus_handle().is_focused(w))
    })
    .unwrap();
    assert!(
        scroll.offset().y < manual,
        "Shift+Tab must reveal the editor again"
    );
    press(cx, "escape");
    focused(cx, "prefs.profile-edit");
    press(cx, "escape");
    state.update(cx, |s, _| assert!(!s.hub_page_open));
    win.update(cx, |_, w, cx| {
        assert!(state.read(cx).hub_focus.is_focused(w))
    })
    .unwrap();

    // Once back on the canvas, the ordinary widget order takes over.
    state.update(cx, |s, cx| {
        for _ in 0..4 {
            s.hub_tick(1. / 60., cx);
        }
    });
    win.update(cx, |_, w, _| w.refresh()).unwrap();
    cx.run_until_parked();
    press(cx, "tab");
    let first = win.update(cx, |_, w, cx| w.focused(cx).unwrap()).unwrap();
    press(cx, "tab");
    win.update(cx, |_, w, _| assert!(!first.is_focused(w)))
        .unwrap();
    press(cx, "shift-tab");
    win.update(cx, |_, w, _| assert!(first.is_focused(w)))
        .unwrap();

    // Navigate to All Songs and type the player shortcut letters as text.
    for key in ["alt-m", "home", "down", "enter"] {
        press(cx, key);
    }
    state.update(cx, |s, cx| {
        for _ in 0..4 {
            s.hub_tick(1. / 60., cx);
        }
    });
    win.update(cx, |_, w, _| w.refresh()).unwrap();
    cx.run_until_parked();
    let search = state.update(cx, |s, _| s.song_search_input().unwrap().clone());
    press(cx, "ctrl-f");
    let field = win
        .update(cx, |_, w, cx| {
            let focus = search.read(cx).focus_handle(cx);
            assert!(focus.is_focused(w));
            focus
        })
        .unwrap();
    for key in ["g", "space", "f", "l", "backspace", "enter"] {
        press(cx, key);
        state.update(cx, |s, _| {
            assert!(s.hub_page_open && !s.immersive.sheet_open && !s.immersive.enabled);
        });
    }
    state.update(cx, |_, cx| assert_eq!(search.read(cx).value(), "g f"));
    press(cx, "tab");
    win.update(cx, |_, w, _| assert!(!field.is_focused(w)))
        .unwrap();
    press(cx, "shift-tab");
    win.update(cx, |_, w, _| assert!(field.is_focused(w)))
        .unwrap();
    press(cx, "escape");
    win.update(cx, |_, w, cx| {
        let s = state.read(cx);
        assert!(s.hub_page_open && s.hub_focus.is_focused(w));
    })
    .unwrap();
}

struct OverlayWorkspace(Entity<AppState>);

impl Render for OverlayWorkspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.0.update(cx, |s, cx| {
            div()
                .id("overlay-test")
                .size_full()
                .track_focus(&s.immersive.stage_focus)
                .on_key_down(cx.listener(AppState::handle_main_key))
                .child(div().id("covered").tab_index(0).track_focus(&s.hub_focus))
                .child(s.render_login(cx))
                .child(s.render_online_list(cx))
                .child(s.render_search(cx))
        })
    }
}

#[gpui::test]
fn workspace_modal_tab_stays_in_the_topmost_panel(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let state = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
    state.update(cx, |s, _| {
        s.scan_rx = None;
        s.output_list_loading = true;
        s.reduced = true;
        s.vw = 1040.;
        s.vh = 720.;
        // Mount two overlapping scopes directly. No login request or online search.
        s.search_open = true;
        s.search_mix.jump_to(1.);
        s.login_open = true;
        s.login_mix.jump_to(1.);
    });
    let win = cx.open_window(size(px(1040.), px(720.)), |_, _| {
        OverlayWorkspace(state.clone())
    });
    cx.run_until_parked();
    let any: gpui::AnyWindowHandle = win.into();
    let cycle = |key: &'static str, cx: &mut TestAppContext| {
        cx.simulate_keystrokes(any, key);
        any.update(cx, |_, w, cx| {
            w.dispatch_event(
                KeyUpEvent {
                    keystroke: Keystroke::parse(key).unwrap(),
                }
                .to_platform_input(),
                cx,
            );
            w.refresh();
        })
        .unwrap();
        cx.run_until_parked();
    };
    let active = |cx: &mut TestAppContext, panel: &str| {
        any.update(cx, |_, w, cx| {
            let focus = w.focused(cx).expect("a panel child should have focus");
            let scope = state.update(cx, |s, cx| s.focus.get(panel, cx));
            assert!(scope.contains(&focus, w), "focus escaped {panel}");
            assert_ne!(focus, scope, "container is not a keyboard target");
            focus
        })
        .unwrap()
    };
    any.update(cx, |_, w, cx| {
        state.update(cx, |s, cx| s.hub_focus.focus(w, cx))
    })
    .unwrap();
    for (name, close) in [
        ("hub.search.panel", "hub.search.close"),
        ("hub.login.panel", "hub.login.close"),
    ] {
        cycle("tab", cx);
        let first = active(cx, name);
        cycle("shift-tab", cx);
        let last = active(cx, name);
        assert_ne!(first, last);
        cycle("tab", cx);
        assert_eq!(active(cx, name), first);
        let mut visited_close = false;
        for _ in 0..12 {
            visited_close |= any
                .update(cx, |_, w, cx| {
                    state.update(cx, |s, cx| s.focus.get(close, cx).is_focused(w))
                })
                .unwrap();
            cycle("tab", cx);
            active(cx, name);
        }
        assert!(visited_close, "{close} must remain reachable");
        cycle("escape", cx);
        state.update(cx, |s, _| {
            assert!(!s.search_open);
            assert_eq!(s.login_open, name == "hub.search.panel");
            s.search_mix.jump_to(0.);
        });
        any.update(cx, |_, w, cx| {
            state.update(cx, |s, cx| s.hub_focus.focus(w, cx));
            w.refresh();
        })
        .unwrap();
        cx.run_until_parked();
    }
}

#[gpui::test]
fn workspace_closing_search_ignores_the_old_scope_keys(cx: &mut TestAppContext) {
    use crate::state::SearchScope;

    let dir = tempfile::tempdir().unwrap();
    let state = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
    state.update(cx, |s, _| {
        s.scan_rx = None;
        s.output_list_loading = true;
        s.vw = 1040.;
        s.vh = 720.;
        s.search_open = true;
        s.search_mix.jump_to(1.);
        s.search_scope = SearchScope::All;
    });
    let win = cx.open_window(size(px(1040.), px(720.)), |_, _| OverlayWorkspace(state.clone()));
    cx.run_until_parked();
    let any: gpui::AnyWindowHandle = win.into();
    for open in [false, true] {
        any.update(cx, |_, w, cx| {
            state.update(cx, |s, cx| {
                s.search_open = open;
                s.search_mix.jump_to(if open { 1. } else { 0.8 });
                s.focus.get("hub.search.scope", cx).focus(w, cx);
            });
            w.refresh();
        }).unwrap();
        cx.run_until_parked();
        cx.simulate_keystrokes(any, "right");
        cx.run_until_parked();
        state.update(cx, |s, _| {
            assert_eq!(s.search_scope == SearchScope::All, !open);
        });
    }
}

#[gpui::test]
fn workspace_history_filter_accepts_text_and_gives_tab_back(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let state = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
    let filter = state.update(cx, |s, cx| {
        s.scan_rx = None;
        s.output_list_loading = true;
        s.reduced = true;
        s.vw = 1040.;
        s.vh = 720.;
        s.open_canvas_page(0, cx);
        s.show_history(true, cx);
        for _ in 0..4 {
            s.hub_tick(1. / 60., cx);
        }
        s.history_search_input(cx).unwrap().clone()
    });
    let win = cx.open_window(size(px(1040.), px(720.)), |_, _| Workspace(state.clone()));
    let any: gpui::AnyWindowHandle = win.into();
    cx.run_until_parked();
    any.update(cx, |_, w, cx| {
        state.update(cx, |s, cx| s.hub_focus.focus(w, cx))
    })
    .unwrap();
    for key in ["ctrl-f", "g", "space", "f", "l", "backspace", "enter"] {
        cx.simulate_keystrokes(any, key);
        cx.run_until_parked();
    }
    let focus = any
        .update(cx, |_, w, cx| {
            let input = filter.read(cx);
            let handle = input.focus_handle(cx);
            assert!(handle.is_focused(w));
            assert_eq!(input.value(), "g f");
            assert!(!state.read(cx).snap.playing);
            handle
        })
        .unwrap();
    cx.simulate_keystrokes(any, "tab");
    any.update(cx, |_, w, _| assert!(!focus.is_focused(w)))
        .unwrap();
    cx.simulate_keystrokes(any, "shift-tab");
    any.update(cx, |_, w, _| assert!(focus.is_focused(w)))
        .unwrap();
    cx.simulate_keystrokes(any, "escape");
    any.update(cx, |_, w, cx| {
        assert!(state.read(cx).hub_focus.is_focused(w));
        assert!(state.read(cx).hub_page_open);
    })
    .unwrap();
}
