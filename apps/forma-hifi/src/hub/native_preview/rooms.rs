//! Cross-panel check using the isolated local catalogue, including real
//! metadata, lyrics, cover decoding and keyboard dispatch. No desktop input.
use super::*;
use crate::lyric_sources::{LyricQuery, TrackKey};
use std::time::{Duration, Instant};

#[test]
#[ignore = "requires a Windows renderer and the v0.5 demo files"]
fn render_private_space() {
    let root = PathBuf::from(std::env::var_os("FORMA_ATLAS_DEMOS").unwrap());
    let out = PathBuf::from(std::env::var_os("FORMA_UI_FRAMES").unwrap());
    std::fs::create_dir_all(&out).unwrap();
    let done = Rc::new(Cell::new(false));
    let finish = done.clone();
    gpui_platform::application().run(move |cx| {
        let tmp = tempfile::tempdir().unwrap();
        let opts = WindowOptions {
            show: false,
            focus: false,
            titlebar: Some(gpui::TitlebarOptions {
                appears_transparent: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        let win = cx
            .open_window(opts, |_, cx| cx.new(|cx| AppState::new(cx, root.clone())))
            .unwrap();
        let any: gpui::AnyWindowHandle = win.into();
        win.update(cx, |s, w, cx| {
            w.resize(size(px(1160.), px(736.)));
            s.netease = None;
            s.reduced = true;
            s.engine = forma_audio::Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
            s.preview_queue_store(tmp.path());
            s.theme_light = true;
            s.hub_focus.focus(w, cx);
            let app = cx.entity();
            s.search_input.update(cx, |input, _| {
                input.bind_change(app, |this, text, _window, cx| {
                    this.search = text.to_string();
                    this.search_changed(cx);
                });
            });
        })
        .unwrap();
        cx.spawn(async move |cx| {
            let _tmp = tmp;
            let start = Instant::now();
            let paint = |cx: &mut gpui::AsyncApp| {
                any.update(cx, |_, w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx);
                })
                .unwrap();
            };
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
                paint(cx);
                if win
                    .update(cx, |s, _, cx| {
                        if s.scan_rx.is_some() {
                            return false;
                        }
                        if s.sonic.pending() == 0 && s.sonic.indices().is_empty() {
                            s.prepare_atlas(cx);
                        }
                        s.sonic.pending() == 0 && s.sonic.indices().len() == s.tracks.len()
                    })
                    .unwrap()
                {
                    break;
                }
                assert!(start.elapsed() < Duration::from_secs(45));
            }
            win.update(cx, |s, _, cx| {
                let i = s
                    .tracks
                    .iter()
                    .position(|t| t.path.ends_with("SeaWind.flac"))
                    .unwrap();
                s.selected = Some(i);
                let track = &s.tracks[i];
                let l =
                    crate::lyric_sources::import_file(&track.path.with_extension("ttml")).unwrap();
                s.lyric_sources.local = true;
                s.lyric_sources.key = Some(TrackKey::local(&track.path));
                s.lyric_sources.ready = true;
                s.lyric_sources.automatic = Some(l.lyrics);
                s.lyric_sources.query = Some(LyricQuery {
                    title: track.title.clone(),
                    artist: track.artist.clone(),
                    duration: track.duration,
                });
                s.update_lyric_stage();
                assert!(!s.lyric.as_ref().unwrap().lyrics.lines.is_empty());
                s.hub_focus_pending = true;
                cx.notify();
            })
            .unwrap();
            let key = |cx: &mut gpui::AsyncApp, k: &'static str| {
                any.update(cx, |_, w, cx| {
                    w.dispatch_keystroke(gpui::Keystroke::parse(k).unwrap(), cx);
                })
                .unwrap();
                paint(cx);
            };
            for (label, page) in [
                ("Home", None),
                ("Library", Some(1)),
                ("Recommendations", Some(RECOMMENDATIONS)),
                ("Queue", Some(0)),
                ("Player", Some(2)),
                ("Lyrics", None),
                ("Control", None),
                ("Clips", None),
                ("Clips-small", None),
                ("Clips-lines-small", None),
                ("Saved", None),
                ("Workshop", None),
                ("Workshop-small", None),
                ("Direction", None),
                ("Compare", None),
                ("Export", None),
                ("Commands", None),
                ("Output", Some(3)),
                ("DSP", None),
                ("Materials", None),
                ("Scenes", None),
                ("Sources", None),
                ("Output-small", None),
                ("DSP-small", None),
                ("Materials-small", None),
                ("Scenes-small", None),
                ("Sources-small", None),
                ("Library-small", Some(1)),
                ("Recommendations-small", Some(RECOMMENDATIONS)),
                ("Player-small", Some(2)),
                ("Clip-search", None),
            ] {
                let narrow = label.ends_with("-small");
                win.update(cx, |s, w, cx| {
                    let (width, height) = if narrow { (640., 440.) } else { (1160., 736.) };
                    w.resize(size(px(width), px(height)));
                    s.theme_light = !narrow;
                    if let Some(page) = page {
                        s.open_canvas_page(page, cx);
                    }
                    match label {
                        "Lyrics" => s.show_player_face(true, cx),
                        "Control" => s.toggle_scene_picker(w, cx),
                        "Clips" => s.open_editor(false, w, cx),
                        "Clips-lines-small" => s.preview_clip_lines(),
                        "Saved" => s.preview_clip(cx),
                        "Workshop" => {
                            s.open_editor(true, w, cx);
                            s.preview_workshop_tab(0);
                        }
                        "Direction" => s.preview_workshop_tab(1),
                        "Compare" => s.preview_workshop_tab(2),
                        "Export" => s.preview_workshop_tab(3),
                        "Output" => s.close_search(cx),
                        "Output-small" => s.settings_section = 0,
                        "DSP" | "DSP-small" => s.settings_section = 1,
                        "Materials" | "Materials-small" => s.settings_section = 2,
                        "Scenes" | "Scenes-small" => s.settings_section = 3,
                        "Sources" | "Sources-small" => s.settings_section = 4,
                        _ => {}
                    }
                    cx.notify();
                })
                .unwrap();
                if label == "Commands" {
                    key(cx, "escape");
                    win.update(cx, |s, _, _| {
                        assert!(!s.editor.open && !s.immersive.sheet_open)
                    })
                    .unwrap();
                    key(cx, "ctrl-k");
                }
                if label == "Clip-search" {
                    key(cx, "ctrl-k");
                    win.update(cx, |s, w, cx| {
                        assert!(s.search_open);
                        s.search_scope = crate::state::SearchScope::All;
                        s.search = "第二遍副歌".into();
                        s.search_changed(cx);
                        s.tick(w, cx);
                        assert_eq!(s.search_clips.len(), 1);
                        assert!(!s.search_loading);
                        s.search.clear();
                        s.search_scope = crate::state::SearchScope::Clips;
                        s.search_changed(cx);
                    })
                    .unwrap();
                }
                for _ in 0..4 {
                    win.update(cx, |s, _, cx| {
                        for _ in 0..25 {
                            s.hub_tick(1. / 60., cx);
                            s.immersive.tick(1. / 60., true);
                        }
                    })
                    .unwrap();
                    paint(cx);
                    cx.background_executor()
                        .timer(Duration::from_millis(32))
                        .await;
                }
                any.update(cx, |_, w, _| {
                    let img = w.render_to_image().unwrap();
                    println!("{label} {} × {}", img.width(), img.height());
                    img.save(out.join(format!("{label}.png"))).unwrap();
                })
                .unwrap();
            }
            win.update(cx, |s, _, _| {
                assert_eq!(s.search_clips.len(), 1);
                assert_eq!(s.search_clips[0].1, "第二遍副歌");
            })
            .unwrap();
            key(cx, "down");
            key(cx, "enter");
            win.update(cx, |s, _, _| assert!(!s.search_open && !s.editor.open))
                .unwrap();
            finish.set(true);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(done.get());
}
