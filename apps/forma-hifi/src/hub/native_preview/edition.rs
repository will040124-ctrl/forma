//! Deterministic offscreen checks. Uses a null sink and temporary local data.
use super::*;
use crate::catalog::fixture;
use crate::state::studio::Section;
use std::time::Duration;

fn songs() -> Vec<netease::OnlineSong> {
    [
        ("netease", "海岸公路", "岛屿来信", "六月放映室"),
        ("qq", "海岸公路", "岛屿来信", "六月放映室"),
        ("kugou", "海岸公路 (Live)", "岛屿来信", "在演出现场"),
        ("qq", "天晴之前", "一朵云", "四时"),
        ("kugou", "Slow Motion", "Kiri", "By the Lake"),
        ("bodian", "远方来电", "一朵云", "四时"),
        ("qishui", "ひかりの道", "水野 凪", "雨のあと"),
        ("netease", "风铃", "岛屿来信", "六月放映室"),
        ("qq", "One Summer Night", "Kiri", "By the Lake"),
        ("netease", "人行小径", "水野 凪", "路地"),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (platform, title, artist, album))| {
        let mut song = fixture(
            platform,
            &format!("{}", 101 + i),
            title,
            artist,
            if i < 2 { 232. } else { 172. + i as f64 * 7. },
        );
        song.album = album.into();
        song.album_id = Some(format!("{}", 345 + i));
        song
    })
    .collect()
}
pub(super) fn seed(s: &mut AppState, cx: &mut Context<AppState>) {
    s.tracks = (0..24)
        .map(|i| {
            let (album, artist, genre) = [
                ("云层以北", "南方车站", "独立流行"),
                ("春の記録", "佐藤 優", "原声"),
                ("Chamber No. 6", "Mara Ellis", "爵士"),
                ("溯光", "薄荷汽水", "电子"),
                ("夏天将至", "岛屿来信", "独立流行"),
                ("Let It Bloom", "Olive", "民谣"),
                ("日光航线", "立夏", "原声"),
                (
                    "마지막 날에 · Last Light of the Distant Summer",
                    "주연",
                    "摇滚",
                ),
            ][i / 3];
            let mut track = demo_track();
            track.path = PathBuf::from(format!("edition-{i}.flac"));
            track.album = album.into();
            track.artist = artist.into();
            track.genre = Some(genre.into());
            track.title = [
                "延迟日落",
                "去看海",
                "Passing By",
                "さざ波",
                "花の夜",
                "言葉の庭",
                "Unfold",
                "Blue Tile",
                "Tenderly",
                "光年",
                "乌托邦",
                "冬眠",
                "春天的尾巴",
                "写给夏天",
                "候鸟",
                "Sway",
                "Amethyst",
                "Once Again",
                "高空飞行",
                "写意",
                "暮色",
                "旧唱片",
                "山间来信",
                "入梦",
            ][i]
                .into();
            track.track_no = (i % 3 + 1) as u32;
            track
        })
        .collect();
    s.rebuild_local_shelves();
    s.selected = Some(12);
    let songs = songs();
    for id in ["kugou", "bodian", "qishui", "qq", "netease"] {
        s.sources.selection.select(id);
    }
    s.online_home = Some(crate::state::OnlineHome {
        daily: songs.clone(),
        ..Default::default()
    });
    let now = chrono::Local::now().timestamp() as u64;
    for n in 0..74 {
        let t = if n % 3 == 0 {
            QueueTrack::Online(songs[n % songs.len()].clone())
        } else {
            let song = &s.tracks[n % 17];
            QueueTrack::Local(song.path.clone(), None)
        };
        s.demo_history_row(
            t,
            now - ((74 - n) * 6714) as u64,
            Some(if n % 7 == 0 { 43. } else { 183. }),
            n % 7 != 0,
        );
    }
    for i in [1, 3, 6, 8] {
        s.toggle_saved_song(songs[i].clone(), cx);
    }
    for i in [2, 5, 7, 12] {
        s.toggle_local_favorite(i, cx);
    }
    s.sources
        .plugins
        .plugins
        .push(crate::source_plugins::Plugin {
            id: "a".into(),
            name: "本地解析样本".into(),
            detail: "网易云 / QQ 音乐".into(),
            enabled: true,
        });
}
pub(super) fn populate_search(s: &mut AppState, cx: &mut Context<AppState>) {
    s.open_search(cx);
    s.search_scope = crate::state::SearchScope::Online;
    s.search = "海岸公路".into();
    s.search_input
        .update(cx, |input, cx| input.set_query("海岸公路", cx));
    s.search_changed(cx);
    s.commit_search(cx);
    for id in s.results.providers.clone() {
        let page = songs()
            .into_iter()
            .filter(|song| song.provider == id)
            .collect();
        s.results.accept(
            id,
            ONLINE_QUALITIES.map(|(q, _)| q).to_vec(),
            Ok(page),
            &s.search,
        );
    }
    s.search_online = s.results.chosen();
    s.results.toggle(0);
    s.search_loading = false;
    s.version_mix.jump_to(1.);
    s.online_result_mix.jump_to(1.);
    s.search_mix.jump_to(1.);
    s.result_mix.jump_to(1.);
    assert_eq!(s.results.groups[0].versions.len(), 3);
}

#[test]
#[ignore = "offscreen Windows GPU product snapshots, run by itself"]
fn render_edition() {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::{
        Foundation::{HWND, RECT},
        UI::WindowsAndMessaging::*,
    };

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
        win.update(cx, |s, _, cx| {
            assert!(s.netease.is_none());
            s.engine = forma_audio::Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
            s.preview_queue_store(root.path());
            s.reduced = true;
            s.output_list_loading = true;
            s.scan_rx = None;
            seed(s, cx);
            s.toast = forma_ui::ToastState::new();
            cx.notify();
        })
        .unwrap();
        cx.spawn(async move |cx| {
            let _root = root;
            for (label, width, height) in [
                ("Home-wide", 2240, 1344),
                ("Home-small", 1040, 720),
                ("Home", 1600, 1000),
                ("Today", 1600, 1000),
                ("Favourites", 1600, 1000),
                ("Related", 1440, 900),
                ("Report", 1600, 1000),
                ("Today-small", 850, 620),
                ("Report-small", 850, 620),
                ("Library", 1600, 1000),
                ("Album", 1600, 1000),
                ("OnlineMap", 1600, 1000),
                ("Sources", 1600, 1000),
                ("Sources-small", 850, 620),
                ("Settings", 1600, 1000),
                ("Tuning", 1600, 1000),
                ("Look", 1600, 1000),
                ("Cinema", 1600, 1000),
                ("Storage", 1600, 1000),
                ("Tuning-small", 850, 620),
                ("Look-small", 850, 620),
                ("Cinema-small", 850, 620),
                ("Storage-small", 850, 620),
                ("Album-small", 850, 620),
                ("Search", 1600, 1000),
                ("Search-small", 850, 620),
            ] {
                // Hidden windows defer placement. Set the physical client
                // size before drawing so Windows DPI scaling is accounted for.
                let hwnd = any
                    .update(cx, |_, w, _| {
                        let raw = HasWindowHandle::window_handle(w).unwrap();
                        let RawWindowHandle::Win32(raw) = raw.as_raw() else {
                            unreachable!()
                        };
                        raw.hwnd.get()
                    })
                    .unwrap();
                let (mut outer, mut client) = (RECT::default(), RECT::default());
                // SAFETY: the hidden GPUI window is owned by this test and
                // remains alive on this thread for the whole capture loop.
                unsafe {
                    let native = HWND(hwnd as *mut _);
                    GetWindowRect(native, &mut outer).unwrap();
                    GetClientRect(native, &mut client).unwrap();
                    SetWindowPos(
                        native,
                        None,
                        0,
                        0,
                        width + outer.right - outer.left - client.right,
                        height + outer.bottom - outer.top - client.bottom,
                        SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                    )
                    .unwrap();
                }
                win.update(cx, |s, w, cx| {
                    w.bounds_changed(cx);
                    s.theme_light = width >= 1280;
                    if !label.starts_with("Search") {
                        s.close_search(cx);
                    }
                    match label {
                        "Home" | "Home-small" | "Home-wide" => {}
                        "Today" | "Today-small" => s.show_studio(Section::Today, cx),
                        "Favourites" => s.show_studio(Section::Saved, cx),
                        "Report" | "Report-small" => s.show_studio(Section::Report, cx),
                        "Related" => s.show_studio(Section::Related, cx),
                        "Library" | "Album" | "Album-small" => {
                            s.open_canvas_page(1, cx);
                            s.hub_lib_kind = LibKind::Albums;
                            if label.starts_with("Album") {
                                s.hub_album = Some(0);
                                s.hub_detail_closing = false;
                            }
                        }
                        "OnlineMap" => {
                            s.open_atlas(cx);
                            s.switch_atlas_layer(true, cx);
                        }
                        "Search" => populate_search(s, cx),
                        "Search-small" => {}
                        _ => {
                            s.hub_album = None;
                            s.open_canvas_page(3, cx);
                            s.settings_section = match label.trim_end_matches("-small") {
                                "Settings" => 0,
                                "Tuning" => 1,
                                "Look" => 2,
                                "Cinema" => {
                                    s.lyric_style = crate::lyrics_page::LyricStyle::Coast;
                                    3
                                }
                                "Storage" => 4,
                                "Sources" => {
                                    s.login_confirmed = true;
                                    s.sources.sync = crate::music_sources::SyncStatus::Complete(
                                        if label.ends_with("-small") {
                                            "歌单同步失败，保留上次的 12 张 · 部分推荐未更新"
                                        } else {
                                            "16:12 · 已同步 12 张歌单"
                                        }.into(),
                                    );
                                    5
                                }
                                _ => 5,
                            };
                        }
                    }
                    cx.notify();
                })
                .unwrap();
                for _ in 0..if label == "OnlineMap" { 16 } else { 5 } {
                    cx.background_executor()
                        .timer(Duration::from_millis(42))
                        .await;
                    win.update(cx, |s, _, cx| {
                        assert!(s.netease.is_none());
                        if label.starts_with("Search") {
                            s.search_error = None;
                            s.search_loading = false;
                        }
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
                }
                any.update(cx, |_, w, _| {
                    let img = w.render_to_image().unwrap();
                    println!(
                        "{label} {} × {} {:?}",
                        img.width(),
                        img.height(),
                        w.viewport_size()
                    );
                    if label == "Home-wide" {
                        // Windows may cap oversized hidden clients to the monitor.
                        assert!(img.width() > 0 && img.height() > 0);
                    } else {
                        assert_eq!((img.width(), img.height()), (width as u32, height as u32));
                    }
                    img.save(out.join(format!("{label}.png"))).unwrap();
                })
                .unwrap();
            }
            finish.set(true);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(done.get());
}
