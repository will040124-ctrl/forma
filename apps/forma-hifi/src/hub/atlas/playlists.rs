//! Save one local map result at a time. A dialog may outlive a library scan,
//! so keep paths and CUE starts, never transient map or library indices.
use super::*;
use crate::state::saved_queues::Playlist;
use forma_library::TrackKey;
use gpui::{PromptButton, PromptLevel};
use std::collections::HashSet;

struct Snapshot {
    source: &'static str,
    name: String,
    songs: Vec<(PathBuf, Option<f64>)>,
}

fn short_name(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() > 42 {
        format!("{}…", text.chars().take(41).collect::<String>().trim_end())
    } else {
        text
    }
}

fn unique_name(base: &str, taken: &HashSet<String>) -> String {
    let mut name = base.to_owned();
    let mut number = 2;
    while taken.contains(&name.to_lowercase()) {
        name = crate::ui_format!("{base}（{number}）", "{base} ({number})");
        number += 1;
    }
    name
}

fn tag_title(filters: &filters::Filters) -> String {
    filters
        .selected
        .iter()
        .map(|key| {
            if key.is_empty() {
                return t("未标注", "Untagged");
            }
            filters
                .index
                .as_ref()
                .and_then(|index| index.tags.get(index.id(key)?))
                .map_or(key.as_str(), |tag| tag.label())
        })
        .collect::<Vec<_>>()
        .join(if filters.any { " / " } else { " + " })
}

impl AppState {
    pub(super) fn atlas_can_save_playlist(&self) -> bool {
        let a = &self.atlas;
        a.cloud.is_none()
            && (a
                .recommendations
                .as_ref()
                .is_some_and(|p| !p.songs.is_empty())
                || !a.choice.is_empty()
                || a.filters.scope.as_ref().is_some_and(|s| !s.is_empty())
                || a.region().is_some())
    }

    pub(super) fn atlas_save_button(&self, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let available = self.atlas_can_save_playlist();
        if available {
            self.can_save_collection(cx);
        }
        let button = Button::new("atlas:save-playlist".into(), t("生成歌单", "Save playlist"))
            .variant(if available {
                ButtonVariant::Tinted
            } else {
                ButtonVariant::Ghost
            });
        let button = if compact {
            button
                .with_icon(IconSource::builtin(IconKind::Playlist), 15.)
                .square(true)
        } else {
            button
        };
        button
            .on_click(cx.listener(|s, _, window, cx| {
                cx.stop_propagation();
                s.ask_atlas_playlist(window, cx);
            }))
            .into_animated_element(self.palette(), self.metrics(), self.reduced)
            .flex_none()
            .w(px(if compact { 30. } else { 108. }))
            .h(px(29.))
            .px(px(0.))
            .py_0()
            .text_size(px(12.))
            .whitespace_nowrap()
            .into_any_element()
    }

    fn atlas_snapshots(&self) -> Vec<Snapshot> {
        let a = &self.atlas;
        let mut options = Vec::new();
        if a.cloud.is_some() {
            return options;
        }
        let mut add = |source: &'static str, label: &str, indices: &[usize]| {
            let mut seen = HashSet::new();
            let mut songs = Vec::new();
            for &i in indices {
                let Some(track) = self.tracks.get(i) else {
                    continue;
                };
                if track.path.as_os_str().is_empty() {
                    continue;
                }
                // Match the map tag identity. A whole file and CUE start 0 are distinct.
                let key = TrackKey::from_track(track);
                if seen.insert((key.path, key.cue_start.map(|v| (v * 1000.).round() as i64))) {
                    songs.push((track.path.clone(), track.cue_start));
                }
            }
            if songs.is_empty() {
                return;
            }
            let name = if label.is_empty() {
                let first = indices
                    .iter()
                    .find_map(|&i| self.tracks.get(i))
                    .map_or("", |track| track.title.trim());
                if first.is_empty() {
                    source.to_owned()
                } else {
                    format!("{source} · {first}")
                }
            } else {
                label.to_owned()
            };
            options.push(Snapshot {
                source,
                name: short_name(&name),
                songs,
            });
        };
        if let Some(panel) = &a.recommendations {
            add(t("推荐", "Picks"), "", &panel.songs);
        }
        add(t("选区", "Selection"), "", &a.choice);
        if let Some(region) = a
            .region()
            .and_then(|k| a.sheet.as_ref()?.world.regions.get(k))
        {
            add(t("片区", "Region"), a.names.title(region), &region.members);
        }
        if let Some(scope) = &a.filters.scope {
            // Includes tagged songs whose acoustic analysis has not run yet.
            add(t("标签", "Tags"), &tag_title(&a.filters), scope);
        }
        options
    }

    fn atlas_playlist_names(&self) -> HashSet<String> {
        self.saved_playlists()
            .0
            .iter()
            .map(|p| &p.name)
            .chain(self.playlist_store.playlists.iter().map(|p| &p.name))
            .map(|name| name.trim().to_lowercase())
            .collect()
    }

    fn atlas_saved_result(&self, snapshot: &Snapshot) -> Option<String> {
        let songs = &snapshot.songs;
        let existing = self
            .saved_playlists()
            .0
            .iter()
            .find(|p| {
                p.rules.is_none()
                    && p.tracks.len() == songs.len()
                    && p.tracks
                        .iter()
                        .zip(songs)
                        .all(|(q, (path, start))| match q {
                            QueueTrack::Local(file, cue) => {
                                cue == start
                                    && (file == path
                                        || TrackKey::new(file, *cue) == TrackKey::new(path, *start))
                            }
                            QueueTrack::Online(_) => false,
                        })
            })
            .map(|p| &p.name)
            .or_else(|| {
                self.playlist_store
                    .playlists
                    .iter()
                    .find(|p| {
                        p.tracks.len() == songs.len()
                            && p.tracks
                                .iter()
                                .zip(songs)
                                .all(|(key, (path, start))| *key == TrackKey::new(path, *start))
                    })
                    .map(|p| &p.name)
            });
        existing.map(|name| {
            crate::ui_format!(
                "已保存为「{name}」，未重复创建",
                "Already saved as “{name}”"
            )
        })
    }

    fn ask_atlas_playlist(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options = self.atlas_snapshots();
        if options.is_empty() {
            self.show_toast(
                t(
                    "请先进入本地片区、筛选标签、框选歌曲或打开推荐",
                    "Open a local region, filter by tag, select tracks or open Picks first.",
                ),
                self.palette().text_muted,
                cx,
            );
            return;
        }
        let mut detail = String::new();
        let mut actions = Vec::new();
        let mut pending = Vec::new();
        let single = options.len() == 1;
        let taken = self.atlas_playlist_names();
        for item in options {
            let count = crate::i18n::tracks(item.songs.len());
            if let Some(saved) = self.atlas_saved_result(&item) {
                if single {
                    self.show_toast(saved, self.palette().accent, cx);
                    return;
                }
                detail.push_str(&format!("{}  ·  {count}  ·  {saved}\n", item.source));
                continue;
            }
            let name = unique_name(&item.name, &taken);
            detail.push_str(&format!("{}  ·  {count}  ·  {name}\n", item.source));
            actions.push(if single {
                PromptButton::ok(t("保存", "Save"))
            } else {
                PromptButton::new(item.source)
            });
            pending.push(item);
        }
        let heading = if pending.is_empty() {
            actions.push(PromptButton::cancel(t("关闭", "Close")));
            t("我的歌单", "My playlists")
        } else {
            actions.push(PromptButton::cancel(t("取消", "Cancel")));
            detail.push('\n');
            detail.push_str(t(
                "仅保存一份静态歌单。结果变化后可重新生成，原歌单会保留。",
                "Saves one static playlist. Save again after the results change to keep both versions.",
            ));
            t("保存到「我的歌单」？", "Save to My playlists?")
        };
        let answer = window.prompt(PromptLevel::Info, heading, Some(&detail), &actions, cx);
        cx.spawn(async move |weak, cx| {
            let Ok(index) = answer.await else { return };
            let Some(snapshot) = pending.into_iter().nth(index) else {
                return;
            };
            let _ = weak.update(cx, |s, cx| s.save_atlas_playlist(snapshot, cx));
        })
        .detach();
    }

    fn save_atlas_playlist(&mut self, snapshot: Snapshot, cx: &mut Context<Self>) {
        if !self.can_save_collection(cx) {
            self.show_toast(
                t(
                    "暂时无法保存歌单，请稍后重试",
                    "Can’t save playlists right now. Try again shortly.",
                ),
                self.palette().text_muted,
                cx,
            );
            return;
        }
        // Recheck after confirmation. A second click or an import may have won the race.
        if let Some(saved) = self.atlas_saved_result(&snapshot) {
            self.show_toast(saved, self.palette().accent, cx);
            return;
        }
        let Snapshot {
            source,
            name: base,
            songs,
        } = snapshot;
        let name = unique_name(&base, &self.atlas_playlist_names());
        let count = crate::i18n::tracks(songs.len());
        let feedback = crate::ui_format!(
            "已存入我的歌单 · {name} · {count}",
            "Saved to My playlists · {name} · {count}"
        );
        let playlist = Playlist {
            name,
            folder: t("音乐地图", "Music Map").to_owned(),
            description: format!("{} · {source}", t("静态歌单", "Static playlist")),
            tracks: songs
                .into_iter()
                .map(|(path, cue)| QueueTrack::Local(path, cue))
                .collect(),
            ..Default::default()
        };
        self.store_playlist_with_message(None, Some(playlist), feedback, cx);
    }
}
