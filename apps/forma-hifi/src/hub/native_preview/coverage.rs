//! Native pages outside the main showcase routes. Run only this ignored test
//! in a fresh process with FORMA_UI_FRAMES pointing to a review directory.
use super::*;
use crate::{i18n::Language, library_mgr::LibraryToolsTab, state::studio::Section};
use gpui::{AsyncApp, InputEvent, KeyUpEvent, Keystroke, WindowHandle};
use std::{
    path::Path,
    time::{Duration, Instant},
};

fn seed(s: &mut AppState, dir: &Path) {
    assert!(s.netease.is_none());
    s.preview_queue_store(dir);
    s.scan_rx = None;
    s.reduced = true;
    // Suppress endpoint enumeration even when entering the output page.
    s.output_list_loading = true;
    s.output_list = Some(forma_audio::OutputDeviceList {
        devices: vec![forma_audio::OutputDevice {
            id: "review".into(),
            name: "Forma USB Audio".into(),
        }],
        default_id: Some("review".into()),
    });

    let records = [
        ("新月车站", "山岚", ["天色将明", "七公里", "恋歌"]),
        (
            "The Long Way Home",
            "Lena Rain",
            ["New Light", "Night Walk", "City Lines"],
        ),
        ("麦の季節", "南空", ["六月", "夕立", "帰り道"]),
        (
            "In der Ferne",
            "Ufer",
            ["Lichtung", "Über den Dächern", "Weit draußen"],
        ),
    ];
    let mut daily = Vec::new();
    for (album, artist, titles) in records {
        for (i, title) in titles.into_iter().enumerate() {
            let mut track = demo_track();
            track.path = dir.join(album).join(format!("{}.flac", i + 1));
            track.album = album.into();
            track.artist = artist.into();
            track.title = title.into();
            track.track_no = (i + 1) as u32;
            daily.push(crate::catalog::fixture(
                "netease",
                &format!("review-{}", daily.len()),
                title,
                artist,
                track.duration,
            ));
            s.tracks.push(track);
        }
    }
    assert_eq!(s.tracks.len(), 12);
    s.selected = Some(0);
    s.rebuild_local_shelves();
    for (index, name) in ["写给旅途", "Studio sessions", "Am frühen Morgen"]
        .into_iter()
        .enumerate()
    {
        let id = s.playlist_store.create_playlist(name);
        for track in s.tracks.iter().skip(index).step_by(3) {
            assert!(
                s.playlist_store
                    .add_track(&id, forma_library::TrackKey::from_track(track))
            );
        }
        s.playlist_store
            .toggle_favorite(forma_library::TrackKey::from_track(&s.tracks[index]));
    }
    s.online_home = Some(crate::state::OnlineHome {
        lists: vec![netease::OnlineList {
            name: "Daily picks".into(),
            count: Some(daily.len() as u32),
            kind: netease::ListKind::Daily,
            cover_key: "review".into(),
            cover_url: None,
        }],
        daily,
        ..Default::default()
    });
    s.toast = forma_ui::ToastState::new();
}

struct Review {
    win: WindowHandle<AppState>,
    out: PathBuf,
    prefix: String,
}

// Studio's worker is private. Probe its presented image rather than the rest
// of the window, which already has text while the preview is a solid fill.
// Both aspect ratios keep this grid inside the scene, away from the corners.
fn textured_tiles(frame: &image::RgbaImage, narrow: bool) -> usize {
    let mut ranges = [(u8::MAX, 0u8); 12];
    for y in 0..24 {
        for x in 0..32 {
            let u = (60 + x * if narrow { 880 } else { 540 } / 32) * frame.width() / 1000;
            let v = (235 + y * 280 / 24) * frame.height() / 1000;
            let [r, g, b, _] = frame.get_pixel(u, v).0;
            let luma = ((u16::from(r) + 2 * u16::from(g) + u16::from(b)) / 4) as u8;
            let range = &mut ranges[(y / 8 * 4 + x / 8) as usize];
            range.0 = range.0.min(luma);
            range.1 = range.1.max(luma);
        }
    }
    ranges.into_iter().filter(|(lo, hi)| hi - lo >= 12).count()
}

// Exclude the live preview, tab strip and focus ring. Those can all change
// without the requested inspector actually coming into view.
fn inspector_changed(a: &image::RgbaImage, b: &image::RgbaImage, narrow: bool) -> bool {
    let (w, h) = a.dimensions();
    assert_eq!(b.dimensions(), (w, h));
    let (left, top) = if narrow { (4, 54) } else { (69, 29) };
    let mut changed = 0;
    let mut samples = 0;
    for y in (h * top / 100..h * 93 / 100).step_by(4) {
        for x in (w * left / 100..w * 96 / 100).step_by(4) {
            let p = a.get_pixel(x, y);
            let q = b.get_pixel(x, y);
            samples += 1;
            if (0..3).any(|i| p[i].abs_diff(q[i]) > 16) {
                changed += 1;
            }
        }
    }
    changed * 100 > samples
}

impl Review {
    fn readback(&self, cx: &mut AsyncApp) -> image::RgbaImage {
        self.win
            .update(cx, |s, _, cx| {
                assert!(s.netease.is_none() && !s.snap.playing);
                if !s.scenes.editing() {
                    for _ in 0..36 {
                        s.hub_tick(1. / 60., cx);
                    }
                }
            })
            .unwrap();
        let any: gpui::AnyWindowHandle = self.win.into();
        any.update(cx, |_, w, cx| {
            for _ in 0..3 {
                w.refresh();
                w.draw(cx).clear(cx);
            }
            w.render_to_image().unwrap()
        })
        .unwrap()
    }

    fn save(&self, name: &str, pixels: &image::RgbaImage) {
        let file = format!("extra-{}-{name}.png", self.prefix);
        assert!(pixels.width() > 500 && pixels.height() > 360, "{file}");
        assert!(
            pixels
                .pixels()
                .step_by(193)
                .any(|p| p != pixels.get_pixel(0, 0)),
            "blank: {file}"
        );
        pixels.save(self.out.join(&file)).unwrap();
        println!("{file}  {} × {}", pixels.width(), pixels.height());
    }

    fn capture(&self, cx: &mut AsyncApp, name: &str) -> image::RgbaImage {
        let frame = self.readback(cx);
        self.save(name, &frame);
        frame
    }

    async fn studio_preview(
        &self,
        cx: &mut AsyncApp,
        material: &str,
        narrow: bool,
    ) -> image::RgbaImage {
        let start = Instant::now();
        let mut ready = false;
        loop {
            let frame = self.readback(cx);
            let tiles = textured_tiles(&frame, narrow);
            if tiles >= 8 && ready {
                println!(
                    "{} {material} ready after {:?} ({tiles}/12 tiles)",
                    self.prefix,
                    start.elapsed()
                );
                return frame;
            }
            ready = tiles >= 8;
            assert!(
                start.elapsed() < Duration::from_secs(12),
                "{} {material} preview timed out ({tiles}/12 tiles)",
                self.prefix
            );
            cx.background_executor()
                .timer(Duration::from_millis(40))
                .await;
        }
    }

    fn library(&self, cx: &mut AsyncApp) {
        for (view, label, slot) in [
            (CollectionView::Artists, "artist", 0),
            (CollectionView::Folders, "folder", 0),
            (CollectionView::LocalPlaylists, "playlist", 1),
        ] {
            self.win
                .update(cx, |s, _, cx| {
                    s.open_canvas_page(1, cx);
                    s.library_nav.songs = false;
                    s.collection_view = view;
                    s.reset_collection_filters(cx);
                    let shelf = s.shelf_projection(view, false, cx);
                    assert!(!shelf.items[slot].indices.is_empty());
                })
                .unwrap();
            if view != CollectionView::Artists {
                self.capture(cx, &format!("{label}-shelf"));
            }
            self.win
                .update(cx, |s, _, cx| {
                    s.hub_album = Some(slot);
                    s.hub_playlist = None;
                    s.hub_detail_closing = false;
                    s.album_tools = view == CollectionView::LocalPlaylists;
                    cx.notify();
                })
                .unwrap();
            self.capture(cx, &format!("{label}-tracks"));
            self.win
                .update(cx, |s, _, _| {
                    assert!(s.pl_mix.value() > 0.95, "{label}");
                    s.album_tools = false;
                })
                .unwrap();
        }
        for label in [
            "loudness",
            "metadata",
            "batch-tags",
            "add-to-playlist",
            "new-playlist",
            "rename-playlist",
            "delete-confirmation",
        ] {
            self.win
                .update(cx, |s, _, cx| {
                    assert!(!s.has_library_modal_open());
                    match label {
                        "loudness" => s.open_library_tools(LibraryToolsTab::Loudness, cx),
                        "metadata" => s.open_library_tools(LibraryToolsTab::Metadata, cx),
                        "batch-tags" => s.open_tag_editor_for_album(vec![0, 1, 2], cx),
                        "add-to-playlist" => s.open_playlist_picker(0, cx),
                        "new-playlist" => s.open_create_playlist_dialog(Some(0), cx),
                        "rename-playlist" => {
                            let pl = &s.playlist_store.playlists[0];
                            let (id, name) = (pl.id.clone(), pl.name.clone());
                            s.open_rename_playlist_dialog(id, &name, cx);
                        }
                        "delete-confirmation" => s.request_delete_tracks(
                            vec![0],
                            phrase("删除本地曲目", "Delete local track"),
                            cx,
                        ),
                        _ => unreachable!(),
                    }
                    assert!(s.has_library_modal_open(), "{label}");
                })
                .unwrap();
            self.capture(cx, label);
            self.win
                .update(cx, |s, _, cx| {
                    assert!(s.close_library_modals(cx));
                    assert!(!s.has_library_modal_open());
                    assert_eq!(s.tracks.len(), 12);
                    assert_eq!(s.playlist_store.playlists.len(), 3);
                })
                .unwrap();
        }
    }

    fn lists_and_account(&self, cx: &mut AsyncApp) {
        self.win
            .update(cx, |s, _, cx| {
                s.hub_album = None;
                s.show_studio(Section::Lists, cx);
            })
            .unwrap();
        self.capture(cx, "lists");
        self.win
            .update(cx, |s, _, cx| {
                // A daily list uses the seeded songs. It has no playlist URL.
                s.select_recommendation(0, cx);
                assert_eq!(s.hub_playlist, Some(0));
                assert_eq!(s.online_songs.len(), 12);
            })
            .unwrap();
        self.capture(cx, "daily-tracks");
        self.win
            .update(cx, |s, _, cx| {
                assert!(s.pl_mix.value() > 0.95);
                s.hub_playlist = None;
                s.online_open = true;
                s.online_sel = Some(1);
                s.online_status = crate::i18n::tracks(s.online_songs.len());
                cx.notify();
            })
            .unwrap();
        self.capture(cx, "online-list");

        // Mount the actual logged-out states without calling open_login:
        // no QR generation, authentication, credentials, cookies or service.
        let selection = self
            .win
            .update(cx, |s, _, cx| {
                s.online_open = false;
                s.login_open = true;
                s.login_mix.jump_to(1.);
                s.login_status = phrase("未登录", "Signed out").into();
                assert!(!s.login_confirmed && s.login_qr.is_none());
                cx.notify();
                s.sources.selection.clone()
            })
            .unwrap();
        self.capture(cx, "login");
        self.win
            .update(cx, |s, _, cx| {
                s.sources.selection.added.clear();
                s.sources.selection.active.clear();
                cx.notify();
            })
            .unwrap();
        self.capture(cx, "add-source");
        self.win
            .update(cx, |s, _, cx| {
                s.sources.selection = selection;
                s.close_login(cx);
                s.login_mix.jump_to(0.);
                assert!(!s.login_open && s.netease.is_none());
            })
            .unwrap();
    }

    fn output_and_player(&self, cx: &mut AsyncApp) {
        self.win
            .update(cx, |s, _, cx| {
                s.open_canvas_page(3, cx);
                s.settings_section = 0;
                let trigger = s.focus.get("hub.tool.out", cx);
                s.dialog_focus_pending = true;
                s.overlay.update(cx, |o, cx| o.open(&trigger, cx));
                cx.notify();
            })
            .unwrap();
        self.capture(cx, "output-details");
        let overflow = self
            .win
            .update(cx, |s, w, _| {
                let scroll = &s.output_detail_scroll;
                let body = scroll.bounds();
                assert!(
                    body.top() >= px(s.content_top + 46.),
                    "header clipped: {body:?}"
                );
                assert!(
                    body.bottom() + px(60.) <= w.viewport_size().height,
                    "footer clipped: {body:?}"
                );
                assert_eq!(scroll.offset().y, px(0.));
                scroll.max_offset().y
            })
            .unwrap();
        if overflow > px(1.) {
            self.press(cx, "end");
            self.capture(cx, "output-details-lower");
            self.win
                .update(cx, |s, _, _| {
                    assert!((s.output_detail_scroll.offset().y + overflow).abs() <= px(1.));
                })
                .unwrap();
            self.press(cx, "home");
            self.readback(cx);
            self.win
                .update(cx, |s, _, _| {
                    assert_eq!(s.output_detail_scroll.offset().y, px(0.));
                })
                .unwrap();
        }
        self.win
            .update(cx, |s, w, cx| {
                assert!(s.overlay.read(cx).progress() > 0.95);
                s.overlay.update(cx, |o, cx| {
                    o.close(cx);
                    o.tick(w, cx);
                });
                assert!(!s.overlay.read(cx).is_visible());
                s.open_listening_tools(w, cx);
            })
            .unwrap();
        for (tab, label) in [(0, "center-cover"), (3, "center-queue")] {
            self.win
                .update(cx, |s, _, cx| {
                    s.immersive.sheet_tab = tab;
                    s.immersive.tick(1. / 60., true);
                    assert!(s.immersive.sheet_open);
                    cx.notify();
                })
                .unwrap();
            self.capture(cx, label);
        }
        self.win
            .update(cx, |s, w, cx| {
                s.close_control_center(cx);
                s.immersive.tick(1. / 60., true);
                s.hub_focus.focus(w, cx);
            })
            .unwrap();
    }

    fn press(&self, cx: &mut AsyncApp, name: &'static str) {
        let any: gpui::AnyWindowHandle = self.win.into();
        any.update(cx, |_, w, cx| {
            let keystroke = Keystroke::parse(name).unwrap();
            w.dispatch_keystroke(keystroke.clone(), cx);
            w.dispatch_event(KeyUpEvent { keystroke }.to_platform_input(), cx);
        })
        .unwrap();
    }

    async fn studio(&self, cx: &mut AsyncApp, narrow: bool) {
        let any: gpui::AnyWindowHandle = self.win.into();
        let key = |cx: &mut AsyncApp, name: &'static str| self.press(cx, name);
        let scroll = |cx: &mut AsyncApp, delta: f32| {
            any.update(cx, |_, w, cx| {
                // Aim at the label gutter, never the value-changing sliders.
                let position = if narrow {
                    point(px(32.), px(198.))
                } else {
                    point(w.viewport_size().width * 0.71, px(355.))
                };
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
        let lower_fields = |cx: &mut AsyncApp, title: &str, before: &image::RgbaImage| {
            scroll(cx, -1400.);
            let after = self.readback(cx);
            assert!(
                inspector_changed(before, &after, narrow),
                "scroll did not reveal more fields: {title}"
            );
            self.save(&format!("{title}-lower"), &after);
            scroll(cx, 1400.);
            if narrow {
                scroll(cx, -356.);
            }
        };
        for (glass, material) in [(false, "wall"), (true, "mist")] {
            self.win
                .update(cx, |s, w, cx| {
                    assert!(!s.scenes.busy());
                    s.open_theme_studio(glass, w, cx);
                    assert!(s.scenes.editing());
                })
                .unwrap();
            let mut previous = self.studio_preview(cx, material, narrow).await;
            let light = format!("studio-{material}-light");
            if narrow {
                self.save(&format!("studio-{material}-preview"), &previous);
                // The inspector follows the timeline below 960 dp.
                scroll(cx, -356.);
                previous = self.readback(cx);
            }
            self.save(&light, &previous);
            if narrow {
                lower_fields(cx, &light, &previous);
            }
            self.win
                .update(cx, |s, w, cx| {
                    let tabs = s.focus.get("studio:tabs", cx);
                    tabs.focus(w, cx);
                    assert!(tabs.is_focused(w));
                })
                .unwrap();
            for page in ["camera", "surface", "cuts"] {
                key(cx, "right");
                let title = format!("studio-{material}-{page}");
                let current = self.readback(cx);
                assert!(
                    inspector_changed(&previous, &current, narrow),
                    "studio tabs did not update: {material}/{page}"
                );
                self.save(&title, &current);
                if (narrow && page == "camera") || (page == "surface" && (narrow || !glass)) {
                    lower_fields(cx, &title, &current);
                }
                previous = current;
            }
            if glass {
                // Exercise the actual draft, without writing or applying a theme.
                self.win
                    .update(cx, |s, w, cx| {
                        s.focus.get("theme:strength", cx).focus(w, cx);
                    })
                    .unwrap();
                key(cx, "left");
                let edited = self.readback(cx);
                assert!(edited != previous, "response slider did not move");
            }
            key(cx, "escape");
            if glass {
                self.win
                    .update(cx, |s, _, _| assert!(s.scenes.editing()))
                    .unwrap();
                let confirm = self.capture(cx, "studio-unsaved");
                assert!(inspector_changed(&previous, &confirm, narrow));
                // The dialog owns Tab. Check both stops before sending Enter,
                // so a focus regression can never activate Save.
                for target in ["studio:confirm:keep", "studio:confirm:discard"] {
                    key(cx, "tab");
                    self.win
                        .update(cx, |s, w, cx| {
                            assert!(s.focus.get(target, cx).is_focused(w), "expected {target}");
                        })
                        .unwrap();
                }
                key(cx, "enter");
            }
            self.win
                .update(cx, |s, _, _| assert!(!s.scenes.editing()))
                .unwrap();
            any.update(cx, |_, w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            })
            .unwrap();
        }
    }
}

#[test]
#[ignore = "offscreen Windows renderer, dedicated process, set FORMA_UI_FRAMES"]
fn render_extra_surfaces() {
    assert!(crate::state::app_profile_dir().is_none());
    let out = PathBuf::from(std::env::var_os("FORMA_UI_FRAMES").expect("set FORMA_UI_FRAMES"));
    std::fs::create_dir_all(&out).unwrap();
    let done = Rc::new(Cell::new(false));
    let finish = done.clone();
    gpui_platform::application().run(move |cx| {
        let root = tempfile::tempdir().unwrap();
        let win = cx
            .open_window(
                WindowOptions {
                    show: false,
                    focus: false,
                    titlebar: None,
                    ..Default::default()
                },
                |_, cx| cx.new(|cx| AppState::new_silent_review(cx, root.path().to_owned())),
            )
            .unwrap();
        win.update(cx, |s, _, _| seed(s, root.path())).unwrap();
        let any: gpui::AnyWindowHandle = win.into();
        cx.spawn(async move |cx| {
            let _root = root;
            for (language, light, width, height) in [
                (Language::Chinese, true, 1240., 820.),
                (Language::German, false, 640., 480.),
            ] {
                win.update(cx, |s, w, cx| {
                    language.apply();
                    s.theme_light = light;
                    s.hub_focus.focus(w, cx);
                    w.resize(size(px(width), px(height)));
                    cx.notify();
                })
                .unwrap();
                cx.background_executor()
                    .timer(Duration::from_millis(130))
                    .await;
                any.update(cx, |_, w, cx| {
                    w.bounds_changed(cx);
                    w.refresh();
                    w.draw(cx).clear(cx);
                })
                .unwrap();
                let review = Review {
                    win,
                    out: out.clone(),
                    prefix: format!("{}-{width}", language.code()),
                };
                review.library(cx);
                review.lists_and_account(cx);
                review.output_and_player(cx);
                review.studio(cx, width < 960.).await;
            }
            Language::Chinese.apply();
            finish.set(true);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(done.get(), "capture did not finish");
}
