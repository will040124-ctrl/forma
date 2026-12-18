//! The online layer is an immutable listening snapshot. Its indices belong
//! only to this snapshot, never to the file library or the audio analyser.
use super::*;
use crate::catalog::{identity, normalize, short};
use crate::netease::OnlineSong;
use std::collections::{BTreeMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Cloud {
    pub songs: Vec<OnlineSong>,
    pub origins: Vec<&'static str>,
    pub covers: Vec<Option<usize>>,
}
pub(super) struct Label<'a> {
    pub title: &'a String,
    pub artist: &'a String,
    pub album: &'a String,
}
fn digest(song: &OnlineSong) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    ("forma-online", identity(song)).hash(&mut h);
    h.finish().max(1)
}

impl Cloud {
    pub(super) fn world(&self) -> World {
        // Repeated artists have their own islands. Singleton artists keep
        // the provenance of their tracks. This is not an acoustic analysis.
        if self.songs.is_empty() {
            return World::default();
        }
        let mut counts = BTreeMap::<String, usize>::new();
        for song in &self.songs {
            let artist = normalize(&song.artist);
            if !artist.is_empty() {
                *counts.entry(artist).or_default() += 1;
            }
        }
        let mut leaders = counts
            .into_iter()
            .filter(|(_, n)| *n >= 2)
            .collect::<Vec<_>>();
        leaders.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        leaders.truncate(3);
        let mut zones = BTreeMap::<(usize, String), Vec<usize>>::new();
        for (i, song) in self.songs.iter().enumerate() {
            let artist = normalize(&song.artist);
            let key = if let Some(rank) = leaders.iter().position(|(name, _)| *name == artist) {
                (rank, artist)
            } else {
                (4, self.origins[i].to_string())
            };
            zones.entry(key).or_default().push(i);
        }
        let slots = world::anchors(zones.len());
        let mut map = World {
            count: self.songs.len(),
            points: vec![None; self.songs.len()],
            ..Default::default()
        };
        for (k, ((rank, key), mut members)) in zones.into_iter().enumerate() {
            members.sort_by_cached_key(|&i| {
                let s = &self.songs[i];
                (
                    normalize(&s.artist),
                    normalize(&s.album),
                    normalize(&s.title),
                    identity(s),
                )
            });
            let name = if rank == 4 {
                key
            } else {
                self.songs[members[0]].artist.chars().take(12).collect()
            };
            let center = slots[k];
            let span = match slots.len() {
                1 => 0.32,
                2 => 0.206,
                3 => 0.15,
                4 => 0.13,
                5 => 0.116,
                6 => 0.102,
                _ => 0.089,
            };
            let axes = [span, (span * 1.7f32).min(0.33)];
            // Neighbouring artists and albums occupy neighbouring sites. Each
            // ring touches the previous one. No pseudo tempo is assigned.
            let cols = (members.len() as f32).sqrt().ceil() as usize;
            for (j, &id) in members.iter().enumerate() {
                let r = j / cols;
                let band = (members.len() - r * cols).min(cols);
                let radius = if members.len() == 1 {
                    0.
                } else {
                    0.76 * ((r * cols) as f32 + band as f32 * 0.45).sqrt()
                        / (members.len() as f32).sqrt()
                };
                let a = (j % cols) as f32 / band as f32 * std::f32::consts::TAU
                    + k as f32 * 0.72
                    + r as f32 * 0.28;
                map.points[id] = Some((
                    k,
                    [
                        center[0] + axes[0] * radius * a.cos(),
                        center[1] + axes[1] * radius * a.sin(),
                    ],
                ));
            }
            let anchors = members
                .iter()
                .take(32)
                .map(|&i| digest(&self.songs[i]))
                .collect();
            let sources = members
                .iter()
                .map(|&i| self.songs[i].provider.as_str())
                .collect::<BTreeSet<_>>();
            map.regions.push(world::Region {
                center,
                axes,
                name,
                anchors,
                members,
                bpm: None,
                color: [0, 1, 2, 3, 4, 2, 0, 1][k % 8],
                genre: Some(if sources.len() == 1 {
                    short(sources.into_iter().next().unwrap()).to_owned()
                } else {
                    format!("{} 个平台", sources.len())
                }),
            });
        }
        map
    }
    pub(super) fn matches(&self, q: &str) -> Vec<usize> {
        let terms = q
            .split_whitespace()
            .map(normalize)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>();
        self.songs
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                let text = normalize(&format!(
                    "{} {} {} {} {}",
                    s.title,
                    s.artist,
                    s.album,
                    short(&s.provider),
                    self.origins[i]
                ));
                (!terms.is_empty() && terms.iter().all(|word| text.contains(word))).then_some(i)
            })
            .collect()
    }
}
impl AppState {
    pub(super) fn online_points(&self) -> Cloud {
        let mut cloud = Cloud::default();
        let mut seen = HashSet::new();
        let mut albums = BTreeMap::new();
        for (i, t) in self.tracks.iter().enumerate() {
            if !t.album.is_empty() && t.cover.is_some() {
                albums.insert((&t.artist, &t.album), i);
            }
        }
        let mut push = |s: &OnlineSong, label: &'static str| {
            if !self.sources.selection.added.contains(&s.provider)
                || s.id.is_empty()
                || !seen.insert(identity(s))
            {
                return;
            }
            cloud
                .covers
                .push(albums.get(&(&s.artist, &s.album)).copied());
            cloud.songs.push(s.clone());
            cloud.origins.push(label);
        };
        for s in self.saved_online() {
            push(s, "我的收藏");
        }
        if let Some(s) = self.current_online_song() {
            push(&s, "聆听足迹");
        }
        for (_, t) in self.listening_log() {
            if let QueueTrack::Online(s) = t {
                push(s, "聆听足迹");
            }
        }
        for s in self.online_songs.iter().chain(&self.online_queue) {
            push(s, "歌单选曲");
        }
        for s in self.studio.feed().iter().chain(
            self.online_home
                .iter()
                .flat_map(|h| h.daily.iter().chain(&h.fm)),
        ) {
            push(s, "今日推荐");
        }
        cloud
    }
    pub(in crate::hub) fn switch_atlas_layer(&mut self, online: bool, cx: &mut Context<Self>) {
        let snapshot = online.then(|| self.online_points());
        if snapshot.as_ref().is_some_and(|s| s.songs.is_empty()) {
            self.show_toast(
                "先收藏或播放在线歌曲，也可以在今日推荐获取曲目",
                self.palette().text_muted,
                cx,
            );
            return;
        }
        self.atlas.reset_library();
        self.atlas.cloud = snapshot.map(Arc::new);
        if let Some(cloud) = &self.atlas.cloud {
            self.known.observe(&cloud.songs);
        } else {
            self.prepare_atlas(cx);
        }
        self.hub_focus_pending = true;
        cx.notify();
    }
    pub(super) fn atlas_count(&self) -> usize {
        self.atlas
            .cloud
            .as_ref()
            .map_or(self.tracks.len(), |c| c.songs.len())
    }
    pub(super) fn atlas_label(&self, i: usize) -> Option<Label<'_>> {
        if let Some(c) = &self.atlas.cloud {
            let t = c.songs.get(i)?;
            Some(Label {
                title: &t.title,
                artist: &t.artist,
                album: &t.album,
            })
        } else {
            let t = self.tracks.get(i)?;
            Some(Label {
                title: &t.title,
                artist: &t.artist,
                album: &t.album,
            })
        }
    }
    pub(super) fn atlas_cover(&self, i: usize) -> Option<Arc<gpui::RenderImage>> {
        if let Some(c) = &self.atlas.cloud {
            let song = c.songs.get(i)?;
            if self.now_online.as_ref().is_some_and(|s| {
                s.provider.as_ref() == Some(&song.provider) && s.id.as_ref() == Some(&song.id)
            }) {
                if let Some(art) = self.online_covers.get("now") {
                    return Some(art.clone());
                }
            }
            if let Some(&Some(idx)) = c.covers.get(i) {
                if let Some(art) = self.cover_of(idx) {
                    return Some(art);
                }
            }
            return self.song_thumbnail(song, i < 80);
        }
        self.cover_of(i)
    }
    pub(super) fn same_sleeve(&self, i: usize, j: usize) -> bool {
        if self.atlas.cloud.is_none() && self.tracks[i].path == self.tracks[j].path {
            return true;
        }
        matches!((self.atlas_label(i),self.atlas_label(j)),(Some(a),Some(b))if !a.album.is_empty()&&a.album==b.album&&a.artist==b.artist)
    }
    pub(super) fn online_route(&self, ids: &[usize]) -> Vec<OnlineSong> {
        let Some(cloud) = &self.atlas.cloud else {
            return Vec::new();
        };
        ids.iter()
            .filter_map(|&i| cloud.songs.get(i).cloned())
            .collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::fixture;
    #[test]
    fn metadata_only_regions_preserve_every_platform_id_and_do_not_invent_tempo() {
        for n in [1, 2, 8, 17, 310] {
            let mut cloud = Cloud::default();
            for i in 0..n {
                let artist = if i % 3 == 0 { "山海" } else { "春" };
                cloud.songs.push(fixture(
                    if i % 2 == 0 { "qq" } else { "netease" },
                    &i.to_string(),
                    "风",
                    artist,
                    162.,
                ));
                cloud.origins.push("我的收藏");
            }
            let world = cloud.world();
            assert_eq!(world.points.len(), n);
            assert!(world.points.iter().all(|p| p.is_some()));
            assert!(world.regions.iter().all(|r| r.bpm.is_none()));
            assert_eq!(
                cloud.matches("山海 QQ"),
                (0..n).step_by(6).collect::<Vec<_>>()
            );
            assert_eq!(world, cloud.world());
        }
    }
}
