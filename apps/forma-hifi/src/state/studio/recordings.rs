//! Favorites remain independent. Build one row per recording for this view
//! and for queue snapshots without rewriting the underlying likes.
use super::*;
use crate::catalog::{matching_duration, recording_key};

/// The song list only needs a stable index into one of the two libraries.
/// Its cache stamp changes whenever either library changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum RecordingIndex {
    File(usize),
    Stream(usize),
}

impl AppState {
    pub(crate) fn is_split_version(&self, track: &QueueTrack) -> bool {
        self.preferred_versions.split(track)
    }

    pub(crate) fn toggle_recording_split(&mut self, track: &QueueTrack, cx: &mut Context<Self>) {
        let Ok(split) = self.preferred_versions.toggle_split(track) else {
            self.show_toast(t("拆分设置未能保存，原设置已保留", "Couldn’t save the split. Previous grouping kept."), self.palette().error, cx);
            return;
        };
        self.studio.favorites_changed();
        if !self.results.groups.is_empty() {
            self.results.pinned = false;
            self.results.expanded = None;
            self.results.regroup(&self.result_query, |s| {
                self.preferred_versions.split_online(s)
            });
            self.apply_search_preferences();
            self.search_online = self.results.chosen();
            if matches!(self.search_selected, Some(SearchSelection::Online(_))) {
                self.search_selected = None;
            }
        }
        self.show_toast(
            if split {
                t("已拆分为独立录音", "Saved as a separate recording")
            } else {
                t("已恢复自动归组", "Automatic grouping restored")
            },
            self.palette().accent,
            cx,
        );
    }
    pub(crate) fn is_preferred_version(&self, track: &QueueTrack) -> bool {
        self.preferred_versions.is_preferred(track)
    }

    pub(crate) fn toggle_preferred_version(&mut self, track: QueueTrack, cx: &mut Context<Self>) {
        let Some(pick) = self.pick(&track) else {
            self.show_toast(t("曲目已不在曲库中", "This track is no longer in your library"), self.palette().text_muted, cx);
            return;
        };
        match self
            .preferred_versions
            .toggle(&track, &pick.title, &pick.artist, pick.duration)
        {
            Ok(enabled) => {
                self.studio.refresh();
                let message = if enabled {
                    t("已设为首选版本", "Preferred version set")
                } else {
                    t("已恢复自动选择", "Automatic selection restored")
                };
                self.show_toast(message, self.palette().accent, cx);
            }
            Err(_) => self.show_toast(t("首选版本未能保存，原设置已保留", "Couldn’t save your preferred version. Previous choice kept."), self.palette().error, cx),
        }
    }

    pub(crate) fn apply_search_preferences(&mut self) {
        let prefs = &self.preferred_versions;
        self.results
            .apply_preferences(|song| prefs.is_preferred_online(song));
    }

    fn version_rank(&self, pick: &Pick) -> u8 {
        if !pick.available {
            4
        } else if self.is_preferred_version(&pick.track) {
            0
        } else if let Some(i) = pick.local {
            if self.preferred_local_edition(i) {
                1
            } else {
                2
            }
        } else if matches!(&pick.track, QueueTrack::Online(song) if self.offline_for_play(song).is_some())
        {
            2
        } else {
            3
        }
    }

    pub(super) fn saved_recordings(&self) -> (Vec<Pick>, HashMap<usize, Vec<Pick>>) {
        // Preserve the existing online/local interleave. Reuse the resolved
        // indices so a CUE collection needs just one pass over the library.
        let local = self.resolved_favorite_indices();
        let online = self.saved_online();
        let picks = (0..local.len().max(online.len())).flat_map(|i| {
            [
                online.get(i).map(Pick::from_online),
                local.get(i).map(|&j| Pick::from_local(j, &self.tracks[j])),
            ]
            .into_iter()
            .flatten()
        });
        self.group_recordings(picks)
    }

    fn prepare_pick(&self, mut pick: Pick) -> Pick {
        if let QueueTrack::Online(song) = &pick.track {
            let downloaded = self.linked_download(song).is_some();
            pick.available = downloaded || self.sources.selection.added.contains(&song.provider);
            if downloaded {
                pick.reason = if pick.album.is_empty() {
                    t("已下载", "Downloaded").into()
                } else {
                    crate::ui_format!("已下载 · {}", "Downloaded · {}", pick.album)
                };
            } else if !pick.available {
                pick.reason = t("未添加此音源", "Source unavailable").into();
            }
        }
        pick
    }

    fn recording_rank(&self, item: &Pick) -> (u8, usize) {
        (
            self.version_rank(item),
            self.sources.selection.priority(item.provider()),
        )
    }

    pub(crate) fn group_recordings(
        &self,
        picks: impl IntoIterator<Item = Pick>,
    ) -> (Vec<Pick>, HashMap<usize, Vec<Pick>>) {
        self.group_rows(
            picks.into_iter().map(|pick| self.prepare_pick(pick)),
            |p| recording_key(&p.title, &p.artist).filter(|_| !self.is_split_version(&p.track)),
            |p| (p.duration, p.local),
            |p| self.recording_rank(p),
        )
    }

    pub(crate) fn choose_indexed_recordings(
        &self,
        rows: Vec<RecordingIndex>,
    ) -> Vec<RecordingIndex> {
        use RecordingIndex::{File, Stream};
        let online = self.saved_online();
        self.group_rows(
            rows,
            |&row| match row {
                File(i) => {
                    let t = &self.tracks[i];
                    recording_key(&t.title, &t.artist)
                        .filter(|_| !self.preferred_versions.split_local(t))
                }
                Stream(i) => {
                    let t = &online[i];
                    recording_key(&t.title, &t.artist)
                        .filter(|_| !self.preferred_versions.split_online(t))
                }
            },
            |&row| match row {
                File(i) => (self.tracks[i].duration, Some(i)),
                Stream(i) => (online[i].duration, None),
            },
            // Materialize metadata only for actual ties, using the same policy
            // as the album and favorites views, including offline availability.
            |&row| {
                let pick = match row {
                    File(i) => Pick::from_local(i, &self.tracks[i]),
                    Stream(i) => self.prepare_pick(Pick::from_online(&online[i])),
                };
                self.recording_rank(&pick)
            },
        )
        .0
    }

    fn group_rows<T: Clone>(
        &self,
        items: impl IntoIterator<Item = T>,
        key: impl Fn(&T) -> Option<Key>,
        details: impl Fn(&T) -> (f64, Option<usize>),
        rank: impl Fn(&T) -> (u8, usize),
    ) -> (Vec<T>, HashMap<usize, Vec<T>>) {
        let items = items.into_iter();
        let size = items.size_hint().0;
        let mut rows: Vec<T> = Vec::with_capacity(size);
        let mut versions: HashMap<usize, Vec<T>> = HashMap::new();
        let mut by_title: HashMap<Key, smallvec::SmallVec<[usize; 1]>> =
            HashMap::with_capacity(size);
        for pick in items {
            let (duration, local) = details(&pick);
            let Some(key) = key(&pick).filter(|_| duration.is_finite() && duration > 0.) else {
                rows.push(pick);
                continue;
            };
            let groups = by_title.entry(key).or_default();
            let found = groups.iter().copied().find(|&i| {
                // Check every member. A chain of 2-second differences must
                // never turn a short cut into an extended one.
                let members = versions
                    .get(&i)
                    .map_or(std::slice::from_ref(&rows[i]), Vec::as_slice);
                members.iter().all(|other| {
                    let (other_duration, other_local) = details(other);
                    matching_duration(other_duration, duration)
                        && !other_local
                            .zip(local)
                            .is_some_and(|(a, b)| self.distinct_local_recordings(a, b))
                })
            });
            if let Some(i) = found {
                versions
                    .entry(i)
                    .or_insert_with(|| vec![rows[i].clone()])
                    .push(pick);
            } else {
                groups.push(rows.len());
                rows.push(pick);
            }
        }
        // Prefer a usable source. Keep the original order of both the groups
        // and their member lists when the user changes their preference.
        for (&i, members) in &versions {
            if let Some(best) = members.iter().min_by_key(|item| rank(item)) {
                rows[i] = best.clone();
            }
        }
        (rows, versions)
    }
}

impl Selection {
    pub fn saved_version_count(&self) -> usize {
        self.saved.len()
            + self
                .saved_versions
                .values()
                .map(|v| v.len() - 1)
                .sum::<usize>()
    }

    pub fn queue_from_version(&self, index: usize, version: usize) -> Vec<QueueTrack> {
        let Some(first) = self
            .saved_versions
            .get(&index)
            .and_then(|v| v.get(version))
            .filter(|p| p.available)
        else {
            return vec![];
        };
        std::iter::once(first.track.clone())
            .chain(
                self.saved
                    .iter()
                    .skip(index + 1)
                    .filter(|p| p.available)
                    .map(|p| p.track.clone()),
            )
            .collect()
    }
}
