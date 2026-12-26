//! Offline end-to-end check of one preferred recording in Saved and Search.
use super::*;
use crate::catalog::fixture;
use crate::state::studio::Section;
use std::sync::mpsc;
use std::time::Duration;

const QUERY: &str = "海岸公路";

fn seed(s: &mut AppState, path: PathBuf, cx: &mut Context<AppState>) {
    let mut local = demo_track();
    local.path = path;
    local.title = QUERY.into();
    local.artist = "岛屿来信".into();
    local.album = "夏夜".into();
    local.duration = 232.;
    s.tracks = vec![local];
    s.rebuild_local_shelves();
    s.selected = Some(0);
    s.toggle_local_favorite(0, cx);
    for provider in ["kugou", "qq", "netease"] {
        s.sources.selection.select(provider);
    }
    s.sources.selection.combined_search = true;
    // NetEase is both the active source and the most recent save. Only the
    // recording preference should make QQ the default in either view.
    let qq = fixture("qq", "102", QUERY, "岛屿来信", 232.5);
    let mut live = fixture("kugou", "103", "海岸公路 (Live)", "岛屿来信", 265.);
    live.album = "夏日现场".into();
    for song in [
        fixture("qq", "105", "天晴之前", "一朵云", 189.),
        fixture("netease", "104", "风铃", "岛屿来信", 193.),
        live,
        qq.clone(),
        fixture("netease", "101", QUERY, "岛屿来信", 232.),
    ] {
        s.toggle_saved_song(song, cx);
    }
    s.toggle_preferred_version(QueueTrack::Online(qq), cx);
    s.show_studio(Section::Saved, cx);
    s.studio.expanded_saved = Some(0);
    let queue = s.studio_selection().queue(Section::Saved, 0);
    assert_eq!(queue.len(), 4);
    assert!(
        matches!(&queue[0], QueueTrack::Online(song) if song.provider == "qq" && song.id == "102")
    );
    assert!(matches!(&queue[1], QueueTrack::Online(song) if song.title == "海岸公路 (Live)"));
}

fn reply(
    request: netease::Req,
    songs: &[netease::OnlineSong],
    events: &mpsc::Sender<netease::Evt>,
) {
    let netease::Req::Search {
        providers,
        generation,
        query,
    } = request
    else {
        return;
    };
    assert_eq!(query, QUERY);
    for provider in providers {
        let page = songs
            .iter()
            .filter(|song| song.provider == provider && song.title.contains(QUERY))
            .cloned()
            .collect();
        events
            .send(netease::Evt::Search {
                provider,
                generation,
                levels: ONLINE_QUALITIES.map(|(q, _)| q).to_vec(),
                results: Ok(page),
            })
            .unwrap();
    }
}

#[test]
#[ignore = "offscreen Windows GPU recording checks, run by itself"]
fn render_recording_preferences() {
    let out = PathBuf::from(std::env::var_os("FORMA_UI_FRAMES").unwrap());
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
                    ..Default::default()
                },
                |_, cx| cx.new(|cx| AppState::new(cx, root.path().to_owned())),
            )
            .unwrap();
        let any: gpui::AnyWindowHandle = win.into();
        let (tx, requests) = mpsc::channel();
        let (playback, controls) = mpsc::channel();
        let (events, rx) = mpsc::channel();
        let songs = win
            .update(cx, |s, _, cx| {
                assert!(s.netease.is_none());
                s.engine = forma_audio::Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
                s.preview_queue_store(root.path());
                s.reduced = true;
                s.output_list_loading = true;
                s.scan_rx = None;
                seed(s, root.path().join("coast.flac"), cx);
                s.toast = forma_ui::ToastState::new();
                s.netease = Some(netease::Worker::fixture(tx, playback, rx));
                s.saved_online().to_vec()
            })
            .unwrap();
        cx.spawn(async move |cx| {
            let _root = root;
            let samples = std::env::var_os("FORMA_RECORDING_SAMPLES").map(PathBuf::from);
            let mut shots = vec![
                ("Saved", 1160., 800.),
                ("Saved-small", 660., 720.),
                ("Songs", 1440., 900.),
                ("Songs-small", 660., 720.),
                ("Manager", 1220., 840.),
                ("Manager-small", 660., 720.),
                ("Search", 1160., 800.),
                ("Search-small", 660., 720.),
            ];
            if samples.is_some() {
                shots.extend([("Library", 780., 730.), ("Local", 780., 730.)]);
            }
            for (label, width, height) in shots {
                win.update(cx, |s, w, cx| {
                    w.resize(size(px(width), px(height)));
                    s.theme_light = width > 800.;
                    if label.starts_with("Songs") {
                        s.navigate_library(crate::hub::library_nav::Destination::Songs, w, cx);
                    }
                    if label == "Library" {
                        let dir = samples.as_ref().unwrap();
                        s.toggle_local_favorite(0, cx);
                        for song in s.saved_online().to_vec() {
                            s.toggle_saved_song(song, cx);
                        }
                        s.tracks = ["SeaWind.flac", "版本试听/SeaWind-6dB.flac"]
                            .map(|path| forma_library::read_track(&dir.join(path)).unwrap())
                            .into();
                        s.rebuild_local_shelves();
                        s.search_scope = crate::state::SearchScope::Local;
                        s.search = "海风电车".into();
                        s.search_input
                            .update(cx, |input, cx| input.set_query("海风电车", cx));
                        s.search_changed(cx);
                        s.commit_search(cx);
                        s.toast = forma_ui::ToastState::new();
                    }
                    if label == "Local" {
                        assert_eq!(s.search_local.len(), 2);
                        s.close_search(cx);
                        s.search_mix.jump_to(0.);
                        for i in s.search_local.clone() {
                            s.toggle_local_favorite(i, cx);
                        }
                        s.show_studio(Section::Saved, cx);
                        let page = s.studio_selection();
                        assert_eq!(page.saved.len(), 1);
                        assert_eq!(page.saved_version_count(), 2);
                        let next = page.saved_versions[&0]
                            .iter()
                            .find(|v| v.local == Some(1))
                            .unwrap();
                        s.toggle_preferred_version(next.track.clone(), cx);
                        s.studio.expanded_saved = Some(0);
                        let chosen = s.studio_selection();
                        assert_eq!(chosen.saved[0].local, Some(1));
                        assert!(matches!(chosen.queue(Section::Saved, 0).as_slice(),
                            [QueueTrack::Local(path, None)] if path.ends_with("SeaWind-6dB.flac")));
                        s.save_collection_playlist(chosen.queue(Section::Saved, 0), cx);
                    }
                    if label == "Manager" {
                        s.open_playlist_manager(cx);
                        assert!(s.playlist_manager.is_some());
                    }
                    if label == "Search" {
                        s.playlist_manager = None;
                        s.open_search(cx);
                        s.search_scope = crate::state::SearchScope::Online;
                        s.search = QUERY.into();
                        s.search_input
                            .update(cx, |input, cx| input.set_query(QUERY, cx));
                        s.search_changed(cx);
                        s.commit_search(cx);
                    }
                    cx.notify();
                })
                .unwrap();
                if label == "Search" {
                    // Exercise the real debounce and response handler without
                    // starting a network worker or setting the chosen row here.
                    for _ in 0..100 {
                        cx.background_executor()
                            .timer(Duration::from_millis(30))
                            .await;
                        for request in requests.try_iter() {
                            reply(request, &songs, &events);
                        }
                        if win
                            .update(cx, |s, _, _| {
                                !s.search_loading && !s.search_online.is_empty()
                            })
                            .unwrap()
                        {
                            break;
                        }
                    }
                    win.update(cx, |s, _, cx| {
                        assert!(s.search_error.is_none(), "{:?}", s.search_error);
                        assert!(s.results.finished());
                        assert!(!s.search_loading && !s.search_online.is_empty());
                        assert_eq!(s.results.groups[0].versions.len(), 3);
                        assert_eq!(s.search_online[0].provider, "qq");
                        assert_eq!(s.search_online[0].id, "102");
                        s.results.toggle(0);
                        s.version_mix.jump_to(1.);
                        s.online_result_mix.jump_to(1.);
                        s.search_mix.jump_to(1.);
                        s.result_mix.jump_to(1.);
                        cx.notify();
                    })
                    .unwrap();
                }
                if label == "Library" {
                    // Let the lyric index finish its asynchronous refresh before capture.
                    for _ in 0..50 {
                        cx.background_executor()
                            .timer(Duration::from_millis(30))
                            .await;
                        if win
                            .update(cx, |s, _, _| {
                                !s.local_search_pending()
                                    && !s.search_index.pending()
                                    && s.search_local.len() == 2
                            })
                            .unwrap()
                        {
                            break;
                        }
                    }
                }
                for _ in 0..5 {
                    cx.background_executor()
                        .timer(Duration::from_millis(42))
                        .await;
                    win.update(cx, |s, _, cx| {
                        for _ in 0..24 {
                            s.hub_tick(1. / 60., cx);
                        }
                        if label == "Local" {
                            s.toast = forma_ui::ToastState::new();
                        }
                    })
                    .unwrap();
                    any.update(cx, |_, w, cx| {
                        w.bounds_changed(cx);
                        w.refresh();
                        w.draw(cx).clear(cx);
                    })
                    .unwrap();
                }
                any.update(cx, |_, w, _| {
                    let img = w.render_to_image().unwrap();
                    println!(
                        "{label} {} × {} {:?}",
                        img.width(),
                        img.height(),
                        w.viewport_size()
                    );
                    assert!(img.width() >= 480 && img.height() >= 320);
                    assert_eq!(w.viewport_size().width < px(800.), width < 800., "{label}");
                    img.save(out.join(format!("Recordings-{label}.png")))
                        .unwrap();
                })
                .unwrap();
            }
            if samples.is_some() {
                let saved = std::fs::read(_root.path().join("saved-queues-v1.json")).unwrap();
                let data: serde_json::Value = serde_json::from_slice(&saved).unwrap();
                let tracks = data[0]["tracks"].as_array().unwrap();
                assert_eq!(tracks.len(), 1);
                assert!(
                    tracks[0]["Local"][0]
                        .as_str()
                        .unwrap()
                        .ends_with("SeaWind-6dB.flac")
                );
            }
            assert!(
                controls
                    .try_iter()
                    .all(|c| matches!(c, netease::PlaybackControl::Cancel))
            );
            finish.set(true);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(done.get());
}
