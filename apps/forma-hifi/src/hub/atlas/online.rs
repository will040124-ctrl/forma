//! The online layer is an immutable listening snapshot. Its indices belong
//! only to this snapshot, never to the file library or the audio analyser.
use super::*;
use crate::catalog::{identity, normalize};
use crate::netease::OnlineSong;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

mod metadata;
mod regions;

#[derive(Default)]
pub(super) struct Cloud {
    pub songs: Vec<OnlineSong>,
    pub origins: Vec<&'static str>,
    pub covers: Vec<Option<usize>>,
    tags: tags::Index,
    // Only the leading category marks may create a district. Notes,
    // decades and cached sound descriptors remain searchable per song.
    categories: Vec<usize>,
    search: Vec<String>,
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
    pub(super) fn tags(&self) -> &tags::Index {
        &self.tags
    }
    pub(super) fn labels(&self, song: usize, limit: usize) -> String {
        self.tags().labels(song, limit)
    }
    pub(super) fn tagged_count(&self) -> usize {
        self.tags.rows.len().saturating_sub(self.tags.untagged)
    }

    pub(super) fn world(&self) -> World {
        if self.songs.is_empty() {
            return World::default();
        }
        let zones = self.zones();
        let slots = world::anchors(zones.len());
        let mut map = World {
            count: self.songs.len(),
            points: vec![None; self.songs.len()],
            ..Default::default()
        };
        for (k, zone) in zones.into_iter().enumerate() {
            let mut members = zone.members;
            members.sort_by_cached_key(|&i| {
                let s = &self.songs[i];
                (
                    normalize(&s.artist),
                    normalize(&s.album),
                    normalize(&s.title),
                    identity(s),
                )
            });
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
                name: zone.title,
                default_en: zone.en,
                anchors,
                members,
                bpm: None,
                color: zone.color.unwrap_or([0, 1, 2, 3, 4, 2, 0, 1][k % 8]),
                source_count: (sources.len() > 1).then_some(sources.len()),
                genre: (sources.len() == 1).then(|| sources.into_iter().next().unwrap().to_owned()),
            });
        }
        map
    }
}
impl AppState {
    fn online_entries<'a>(
        &'a self,
        current: Option<&'a OnlineSong>,
    ) -> impl Iterator<Item = (&'a OnlineSong, &'static str)> + 'a {
        let history = self.listening_log().filter_map(|(_, track)| match track {
            QueueTrack::Online(s) => Some(s),
            _ => None,
        });
        let daily = self
            .online_home
            .iter()
            .flat_map(|h| h.daily.iter().chain(&h.fm));
        self.saved_online()
            .iter()
            .map(|s| (s, "我的收藏"))
            .chain(current.into_iter().chain(history).map(|s| (s, "聆听足迹")))
            .chain(
                self.online_songs
                    .iter()
                    .chain(&self.online_queue)
                    .map(|s| (s, "歌单选曲")),
            )
            .chain(
                self.studio
                    .feed()
                    .iter()
                    .chain(daily)
                    .map(|s| (s, "今日推荐")),
            )
            .filter(move |(s, _)| {
                !s.id.trim().is_empty() && self.sources.selection.added.contains(&s.provider)
            })
    }

    pub(super) fn has_online_points(&self) -> bool {
        let current = self.current_online_song();
        self.online_entries(current.as_ref()).next().is_some()
    }

    pub(super) fn online_points(&self) -> Cloud {
        let mut cloud = Cloud::default();
        let mut seen = HashMap::new();
        let current = self.current_online_song();
        for (s, label) in self.online_entries(current.as_ref()) {
            let i = *seen.entry(identity(s)).or_insert(cloud.songs.len());
            if i < cloud.songs.len() {
                metadata::complete(&mut cloud.songs[i], s);
                continue;
            }
            cloud.songs.push(s.clone());
            cloud.origins.push(label);
        }
        self.index_online_points(&mut cloud);
        cloud
    }
    pub(in crate::hub) fn switch_atlas_layer(&mut self, online: bool, cx: &mut Context<Self>) {
        // Reversing to a parked surface preserves its song identities and
        // camera. Use Refresh to request a new online listening snapshot.
        let snapshot = online.then(|| {
            self.atlas
                .layers
                .other
                .as_ref()
                .and_then(|a| a.cloud.clone())
                .unwrap_or_else(|| Arc::new(self.online_points()))
        });
        if snapshot.as_ref().is_some_and(|s| s.songs.is_empty()) {
            self.show_toast(
                t(
                    "先收藏或播放在线歌曲，也可以在今日推荐获取曲目",
                    "Like or play a song online, or get tracks from Daily picks",
                ),
                self.palette().text_muted,
                cx,
            );
            return;
        }
        self.atlas.switch_layer(snapshot, self.reduced);
        if let Some(cloud) = &self.atlas.cloud {
            self.sonic.stop_classifier();
            self.known.observe(&cloud.songs);
        } else {
            self.prepare_tag_map();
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
        self.layer_label(&self.atlas, i)
    }
    pub(super) fn layer_label<'a>(&'a self, atlas: &'a Atlas, i: usize) -> Option<Label<'a>> {
        if let Some(c) = &atlas.cloud {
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
        self.layer_cover(&self.atlas, i)
    }
    pub(super) fn layer_cover(&self, atlas: &Atlas, i: usize) -> Option<Arc<gpui::RenderImage>> {
        if let Some(c) = &atlas.cloud {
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
            return self.song_thumbnail(song, i < 80 && std::ptr::eq(atlas, &self.atlas));
        }
        self.cover_of(i)
    }
    pub(super) fn layer_same_sleeve(&self, atlas: &Atlas, i: usize, j: usize) -> bool {
        if atlas.cloud.is_none()
            && self
                .tracks
                .get(i)
                .zip(self.tracks.get(j))
                .is_some_and(|(a, b)| a.path == b.path)
        {
            return true;
        }
        matches!((self.layer_label(atlas, i),self.layer_label(atlas, j)),(Some(a),Some(b))if !a.album.is_empty()&&a.album==b.album&&a.artist==b.artist)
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
