//! FORMA_UI_PANELS=1 runs the desktop reading surfaces in isolation. The
//! transparent render target contains only our pixels, never the desktop.
use super::*;
use gpui::{
    AsyncApp, InputEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ScrollDelta,
    ScrollEvent, WindowHandle,
};
use std::time::Instant;

pub(super) async fn render(
    win: WindowHandle<AppState>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    let any: gpui::AnyWindowHandle = win.into();
    // Expose the same mini-player shortcut as the desktop build without
    // installing a shell hook or registering a tray icon.
    cx.update(|cx| crate::desktop::attach_preview(win, cx));
    win.update(cx, |s, _, cx| {
        s.desktop_backdrop = true;
        s.backdrop_image = None;
        s.surfaces
            .set(SurfaceTarget::Settings, SurfaceMaterial::CeramicMatte);
        s.surfaces
            .set(SurfaceTarget::Library, SurfaceMaterial::DichroicOpal);
        s.show_translation = true;
        s.show_romanization = true;
        s.word_reveal = true;
        for track in &mut s.tracks {
            track.spec.sample_rate = 44_100;
            track.spec.codec = "flac".into();
        }
        // A library rebuild invalidates the previous generation's analysis.
        s.rebuild_local_shelves();
        for i in 0..s.tracks.len() {
            s.sonic.insert_profile(
                i,
                crate::sonic::Profile {
                    recording: i as u64 + 1,
                    bpm: 74. + (i * 17 % 96) as f32,
                    energy: (i * 7 % 13) as f32 / 13.,
                    brightness: (i * 5 % 11) as f32 / 11.,
                    bass: (i * 11 % 17) as f32 / 17.,
                    attacks: (i * 19 % 23) as f32 / 23.,
                    ..Default::default()
                },
            );
        }
        s.reset_collection_filters(cx);
        assert!(s.surface_backdrop(false).is_none());
    })
    .unwrap();
    for (language, light, width, height) in [
        (Language::Chinese, true, 1540., 1024.),
        (Language::Chinese, false, 1240., 820.),
        (Language::English, true, 900., 710.),
        (Language::Japanese, false, 720., 590.),
        (Language::German, true, 640., 480.),
    ] {
        let prefix = format!("{}-{width}", language.code());
        win.update(cx, |s, w, cx| {
            language.apply();
            w.resize(size(px(width), px(height)));
            s.theme_light = light;
            s.open_canvas_page(1, cx);
            s.hub_lib_kind = LibKind::Albums;
            s.rate_filter = Some(96_000);
            s.trigger_collection_reveal();
            assert_eq!(
                s.shelf_projection(CollectionView::Albums, true, cx).total,
                0
            );
            cx.notify();
        })
        .unwrap();
        cx.background_executor()
            .timer(Duration::from_millis(130))
            .await;
        any.update(cx, |_, w, cx| w.bounds_changed(cx)).unwrap();
        draw(cx, &format!("{prefix}-filtered"));
        win.update(cx, |s, _, cx| {
            s.reset_collection_filters(cx);
            assert!(s.shelf_projection(CollectionView::Albums, true, cx).total > 0);
        })
        .unwrap();
        draw(cx, &format!("{prefix}-library"));
        win.update(cx, |s, _, cx| {
            assert_eq!(s.sonic.indices().len(), s.tracks.len());
            assert_eq!(s.sonic.failed(), 0);
            s.open_atlas(cx);
        })
        .unwrap();
        let started = Instant::now();
        loop {
            any.update(cx, |_, w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            })
            .unwrap();
            if win.update(cx, |s, _, _| s.atlas_paper_ready()).unwrap() {
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(10));
            cx.background_executor()
                .timer(Duration::from_millis(40))
                .await;
        }
        draw(cx, &format!("{prefix}-map"));
        win.update(cx, |s, w, cx| {
            s.close_atlas(cx);
            s.lyric_style = crate::lyrics_page::LyricStyle::Scroll;
            s.lyric_sources.key = Some(crate::lyric_sources::TrackKey::local(
                &s.tracks[s.selected.unwrap()].path,
            ));
            s.adjust_volume(0.2 - s.snap.volume, cx);
            s.open_listening_tools(w, cx);
            s.immersive.tick(1. / 60., true);
        })
        .unwrap();
        draw(cx, &format!("{prefix}-controls"));
        let scroll = win
            .update(cx, |s, _, _| s.immersive.center_scroll().clone())
            .unwrap();
        let overflow = scroll.max_offset().y;
        if width <= 720. {
            assert!(overflow > px(100.));
        }
        if overflow > px(1.) {
            let wheel = |cx: &mut AsyncApp, delta: f32| {
                any.update(cx, |_, w, cx| {
                    let bounds = scroll.bounds();
                    // Use the outside gutter, clear of value-changing controls.
                    let position = point(bounds.left() + px(1.), bounds.center().y);
                    w.dispatch_event(
                        ScrollEvent {
                            position,
                            delta: ScrollDelta::Pixels(point(px(0.), px(delta))),
                            ..Default::default()
                        }
                        .to_platform_input(),
                        cx,
                    );
                    w.refresh();
                    w.draw(cx).clear(cx);
                })
                .unwrap();
            };
            wheel(cx, -1800.);
            draw(cx, &format!("{prefix}-controls-lower"));
            assert!((scroll.offset().y + overflow).abs() <= px(1.), "{prefix}");
            // Activate and restore the last row using the same pointer
            // events as the user, without opening a real profile.
            for expected in [!light, light] {
                any.update(cx, |_, w, cx| {
                    let bounds = scroll.bounds();
                    let position = point(bounds.right() - px(16.), bounds.bottom() - px(17.));
                    let modifiers = Default::default();
                    let button = MouseButton::Left;
                    w.dispatch_event(
                        MouseMoveEvent {
                            position,
                            pressed_button: None,
                            modifiers,
                        }
                        .to_platform_input(),
                        cx,
                    );
                    w.dispatch_event(
                        MouseDownEvent {
                            position,
                            button,
                            modifiers,
                            click_count: 1,
                            first_mouse: false,
                        }
                        .to_platform_input(),
                        cx,
                    );
                    w.dispatch_event(
                        MouseUpEvent {
                            position,
                            button,
                            modifiers,
                            click_count: 1,
                        }
                        .to_platform_input(),
                        cx,
                    );
                    w.refresh();
                    w.draw(cx).clear(cx);
                })
                .unwrap();
                win.update(cx, |s, _, _| {
                    assert_eq!(s.theme_light, expected, "{prefix}")
                })
                .unwrap();
            }
            wheel(cx, 1800.);
            assert_eq!(scroll.offset().y, px(0.));
        }
        win.update(cx, |s, w, cx| {
            s.close_control_center(cx);
            s.immersive.tick(1. / 60., true);
            s.hub_focus.focus(w, cx);
        })
        .unwrap();
    }
    Language::Chinese.apply();
}
