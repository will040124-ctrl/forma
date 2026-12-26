//! Native GPUI capture of the task queue and the offline catalog. Run in a
//! separate process with FORMA_UI_FRAMES set, without a connected music account.
use super::*;
use crate::catalog::fixture;
use crate::downloads::{Action, Completion, Manager, Progress, Spec, Target, View};
use crate::netease::Quality;
use std::time::Duration;

fn seed(s: &mut AppState, root: &std::path::Path, cx: &mut Context<AppState>) {
    let mut tasks = vec![];
    for (i, (provider, track, artist)) in [
        ("netease", "潮汐来信", "海岸公路"),
        ("qq", "山间来客", "八月工作室"),
        (
            "kugou",
            "飞往海边的最后一班列车 · 现场录音与弦乐特别版",
            "风与岛屿",
        ),
        ("bodian", "过境", "遥远公园"),
        ("qishui", "蓝调时刻", "陈树"),
        ("netease", "漫长的夏天", "归途乐团"),
        ("qq", "晚风吹过玻璃窗", "十九号"),
    ]
    .into_iter()
    .enumerate()
    {
        let song = fixture(provider, &(100 + i).to_string(), track, artist, 4.);
        s.sources.selection.select(provider);
        if i < 3 {
            let dir = netease::download_root(root, provider, "单曲");
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join(format!("{artist} - {track}.wav"));
            forma_audio::decode::tests_support::write_wav(&path, 44100, 4.);
            // All three tracks share the same test album. Embed its tracked
            // cover so the capture works outside a developer checkout.
            let cover = include_bytes!("../../../../../docs/assets/hifi/cover-3.png");
            forma_library::embed_track_metadata(
                &path,
                Some(track),
                Some(artist),
                Some("夜色列车"),
                Some(cover),
            )
            .unwrap();
            if i < 2 {
                crate::offline::write_receipt(&path, provider, &song.id, Quality::Lossless)
                    .unwrap();
            }
            if i == 0 {
                s.toggle_saved_song(song.clone(), cx);
            }
        }
        let target = if i == 1 || i == 4 {
            Target::Album {
                provider: provider.into(),
                id: song.id.clone(),
                title: track.into(),
                artist: artist.into(),
            }
        } else {
            Target::Single(song)
        };
        tasks.push(Spec {
            target,
            root: root.to_owned(),
            quality: Quality::Lossless,
        });
    }
    s.tracks = forma_library::scan_catalog(root);
    s.rebuild_local_shelves();
    assert_eq!(s.offline.items.len(), 3);
    assert_eq!(s.studio_selection().saved.len(), 1);
    s.downloads.add(tasks).unwrap();
    let done = s.downloads.start().unwrap();
    s.downloads
        .finish(
            done.run,
            Ok(Completion {
                count: 1,
                bytes: s.offline.items[0].bytes,
                quality: Some(Quality::Lossless),
                ..Default::default()
            }),
        )
        .unwrap();
    let album = s.downloads.start().unwrap();
    s.downloads
        .finish(
            album.run,
            Ok(Completion {
                count: 8,
                previews: 1,
                failed: 1,
                bytes: 42000000,
                ..Default::default()
            }),
        )
        .unwrap();
    let failed = s.downloads.start().unwrap();
    s.downloads
        .finish(failed.run, Err("连接超时，请检查网络后重试".into()))
        .unwrap();
    s.downloads
        .control(s.downloads.tasks[3].id, Action::Pause)
        .unwrap();
    s.downloads.tasks[3].saved = Some(crate::downloads::checkpoint::Saved {
        bytes: 12_582_912,
        total: 33_260_032,
        quality: Quality::High,
        part: 1,
        parts: 1,
    });
    let now = s.downloads.start().unwrap();
    s.downloads.update(
        now.run,
        Progress {
            part: 4,
            album_estimate: None,
            parts: 12,
            track: "穿过松林".into(),
            label: "续传中".into(),
            rate: Some(1_345_100),
            received: 21_343_521,
            total: Some(33_260_032),
            quality: Some(Quality::Lossless),
        },
    );
    s.toast = forma_ui::ToastState::new();
}

#[test]
#[ignore = "offscreen Windows GPU checks, run by itself"]
fn render_download_center() {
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
                |_, cx| cx.new(|cx| AppState::new(cx, root.path().to_path_buf())),
            )
            .unwrap();
        let any: gpui::AnyWindowHandle = win.into();
        win.update(cx, |s, w, cx| {
            s.engine = forma_audio::Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
            s.preview_queue_store(root.path());
            s.reduced = true;
            s.output_list_loading = true;
            s.scan_rx = None;
            s.execute_palette_command(command_palette::CommandId::Downloads, w, cx);
            assert!(s.hub_page_open && s.settings_section == 6);
        })
        .unwrap();
        cx.spawn(async move |cx| {
            for (label, width, height, view, light) in [
                ("Empty", 1024., 650., View::Tasks, true),
                ("Tasks", 1200., 840., View::Tasks, true),
                ("Options", 1200., 840., View::Tasks, true),
                ("Compact", 650., 740., View::Tasks, false),
                ("Attention", 1100., 718., View::Attention, false),
                ("Attention-small", 640., 680., View::Attention, true),
                ("Local", 1170., 780., View::Local, true),
                ("Local-small", 640., 664., View::Local, false),
                ("Favorites", 1024., 642., View::Local, true),
                ("Narrow", 474., 526., View::Tasks, true),
                ("Minimum", 640., 420., View::Tasks, false),
            ] {
                win.update(cx, |s, w, cx| {
                    w.resize(size(px(width), px(height)));
                    if label == "Tasks" {
                        seed(s, root.path(), cx);
                    }
                    s.theme_light = light;
                    s.downloads.view = view;
                    s.downloads.show_options = label == "Options";
                    s.downloads.filter = if label == "Favorites" {
                        crate::downloads::Filter::Favorites
                    } else {
                        crate::downloads::Filter::All
                    };
                    if label == "Favorites" {
                        assert_eq!(s.offline_entries().len(), 1);
                    }

                    s.settings_scroll().set_offset(Default::default());
                    cx.notify();
                })
                .unwrap();
                for _ in 0..6 {
                    cx.background_executor()
                        .timer(Duration::from_millis(38))
                        .await;
                    win.update(cx, |s, _, cx| {
                        for _ in 0..24 {
                            s.hub_tick(1. / 60., cx);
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
                    let image = w.render_to_image().unwrap();
                    println!(
                        "{label} {} × {} {:?}",
                        image.width(),
                        image.height(),
                        w.viewport_size()
                    );
                    assert!(image.width() >= 430 && image.height() >= 320);
                    image
                        .save(out.join(format!("Downloads-{label}.png")))
                        .unwrap();
                })
                .unwrap();
            }
            win.update(cx, |s, _, _| {
                assert_eq!(s.downloads.tasks.len(), 7);
                assert!(s.netease.is_none());
                s.downloads = Manager::default();
            })
            .unwrap();
            finish.set(true);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(done.get());
}
