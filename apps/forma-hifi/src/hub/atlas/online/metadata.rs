//! Resolve recording evidence once when an online snapshot is taken.
//! Matching uses the in-memory catalog and the existing local tag index.
use super::*;
use crate::catalog::{matching_duration, recording_key};

// A favorite can contain a sparse record while history has the album.
// Never replace the first occurrence, its provider ID or its origin.
pub(super) fn complete(first: &mut OnlineSong, next: &OnlineSong) {
    let conflicts = |a: &str, b: &str| {
        !a.trim().is_empty() && !b.trim().is_empty() && a != b && normalize(a) != normalize(b)
    };
    if first.provider != next.provider
        || first.id != next.id
        || conflicts(&first.title, &next.title)
        || conflicts(&first.artist, &next.artist)
        || conflicts(&first.album, &next.album)
        || first
            .album_id
            .as_ref()
            .zip(next.album_id.as_ref())
            .is_some_and(|(a, b)| a != b)
        || first.duration > 0.
            && next.duration > 0.
            && !matching_duration(first.duration, next.duration)
    {
        return;
    }
    for (to, from) in [
        (&mut first.title, &next.title),
        (&mut first.artist, &next.artist),
        (&mut first.album, &next.album),
    ] {
        if to.trim().is_empty() && !from.trim().is_empty() {
            to.clone_from(from);
        }
    }
    if first.album_id.is_none() {
        first.album_id.clone_from(&next.album_id);
    }
    if first.duration == 0. && next.duration.is_finite() && next.duration > 0. {
        first.duration = next.duration;
    }
}

type Release = ((String, String), String);

fn release(title: &str, artist: &str, album: &str) -> Option<Release> {
    let album = normalize(album);
    if matches!(
        album.as_str(),
        "" | "unknown"
            | "unknownalbum"
            | "未知"
            | "未知专辑"
            | "未命名专辑"
            | "不明なアルバム"
            | "unbekanntesalbum"
    ) {
        return None;
    }
    // Keep Live, Remix, acoustic, etc. in the key. A version-menu family
    // deliberately ignores these qualifiers and cannot be used here.
    let key = recording_key(title, artist)?;
    if key
        .1
        .split('/')
        .any(|credit| matches!(credit, "不明なアーティスト" | "unbekannterkünstler"))
    {
        return None;
    }
    Some((key, album))
}

#[derive(Default, Clone, Copy)]
enum Match {
    #[default]
    None,
    Linked(usize),
    Unique(usize),
    Ambiguous,
}

impl Match {
    fn candidate(&mut self, i: usize) {
        *self = match *self {
            Self::None => Self::Unique(i),
            Self::Linked(_) => *self,
            Self::Unique(_) | Self::Ambiguous => Self::Ambiguous,
        };
    }

    fn index(self) -> Option<usize> {
        match self {
            Self::Linked(i) | Self::Unique(i) => Some(i),
            Self::None | Self::Ambiguous => None,
        }
    }
}

impl AppState {
    pub(super) fn index_online_points(&self, cloud: &mut Cloud) {
        if cloud.songs.is_empty() {
            return;
        }
        let mut matches = vec![Match::None; cloud.songs.len()];
        let mut wanted = HashMap::<Release, Vec<usize>>::new();
        for (i, s) in cloud.songs.iter().enumerate() {
            if let Some(index) = self.linked_download(s) {
                // The managed-copy index is keyed by provider AND platform ID.
                // An implausible duration must not fall back to a namesake.
                if self.tracks.get(index).is_some_and(|track| {
                    s.duration.is_finite()
                        && track.duration.is_finite()
                        && s.duration >= 0.
                        && track.duration >= 0.
                        && (s.duration == 0.
                            || track.duration == 0.
                            || matching_duration(s.duration, track.duration))
                }) {
                    matches[i] = Match::Linked(index);
                }
            } else if !self.tracks.is_empty()
                && s.duration > 0.
                && s.duration.is_finite()
                && let Some(key) = release(&s.title, &s.artist, &s.album)
                && !self.is_split_version(&QueueTrack::Online(s.clone()))
            {
                wanted.entry(key).or_default().push(i);
            }
        }
        let mut albums = HashMap::new();
        let wanted_titles: HashSet<_> = wanted
            .keys()
            .map(|((title, _), _)| title.as_str())
            .collect();
        for (i, track) in self.tracks.iter().enumerate() {
            if !track.album.is_empty() && track.cover.is_some() {
                albums.insert((&track.artist, &track.album), i);
            }
            // An album cover match is independent of a recording match.
            // Never infer identity from an album-credit pair or a file name.
            if wanted.is_empty()
                || track.duration <= 0.
                || !track.duration.is_finite()
                || !wanted_titles.contains(normalize(&track.title).as_str())
            {
                continue;
            }
            let Some(key) = release(&track.title, &track.artist, &track.album) else {
                continue;
            };
            let Some(candidates) = wanted.get(&key) else {
                continue;
            };
            if self.offline.item_at(i).is_some()
                || self.is_split_version(&QueueTrack::Local(track.path.clone(), track.cue_start))
            {
                continue;
            }
            for &song in candidates {
                let s = &cloud.songs[song];
                if matching_duration(s.duration, track.duration)
                    && track.online_album_id.as_deref().is_none_or(|album_id| {
                        s.album_id.as_deref().is_some_and(|id| {
                            crate::netease::local_album_id(&s.provider, id) == album_id
                        })
                    })
                {
                    matches[song].candidate(i);
                }
            }
        }
        let local = matches
            .iter()
            .any(|m| m.index().is_some())
            .then(|| self.atlas_tags());
        for (i, s) in cloud.songs.iter().enumerate() {
            let direct = matches[i]
                .index()
                .filter(|&j| self.tracks[j].cover.is_some());
            cloud
                .covers
                .push(direct.or_else(|| albums.get(&(&s.artist, &s.album)).copied()));
        }
        cloud.index_rows(&matches, local.as_deref());
    }
}

fn search_text(song: &OnlineSong, origin: &'static str) -> String {
    let adapter = crate::music_sources::find(&song.provider);
    let mut text = normalize(&format!(
        "{} {} {} {} {} {} {}",
        song.title,
        song.artist,
        song.album,
        song.provider,
        origin,
        adapter.map_or("", |a| a.name),
        adapter.map_or("", |a| a.display_short())
    ));
    if let Some(en) = regions::origin_en(origin) {
        use crate::i18n::Language::*;
        for language in [English, Japanese, German] {
            text.push_str(&normalize(crate::i18n::text_for(language, origin, en)));
        }
    }
    text
}

impl Cloud {
    fn index_rows(&mut self, matches: &[Match], local: Option<&tags::Index>) {
        self.search.reserve(self.songs.len());
        self.categories.reserve(self.songs.len());
        for (i, song) in self.songs.iter().enumerate() {
            let mut names = Vec::new();
            let mut extras = Vec::new();
            let mut has_genre = false;
            if let Some((local, index)) = local.zip(matches.get(i).and_then(|m| m.index())) {
                // Local row IDs and translated strings belong to that library.
                // Re-intern canonical spellings with the corrected genre first.
                let row = local.row(index);
                let primary = local.primary(index);
                for mark in row
                    .iter()
                    .filter(|m| Some(m.id) == primary)
                    .chain(row.iter().filter(|m| Some(m.id) != primary))
                {
                    let tag = &local.tags[mark.id];
                    let value = tag
                        .en
                        .map(str::to_owned)
                        .unwrap_or_else(|| tag.title.clone());
                    if matches!(mark.source, tags::Source::Acoustic | tags::Source::Decade)
                        || mark.source == tags::Source::Personal && tag.en.is_none()
                    {
                        extras.push(value);
                    } else {
                        has_genre |= tag.en.is_some_and(tags::is_genre)
                            || tag.en.is_none()
                                && matches!(mark.source, tags::Source::Album | tags::Source::File);
                        names.push(value);
                    }
                }
            }
            names.extend(
                tags::metadata_tags(&song.title, &song.album)
                    .into_iter()
                    .filter(|name| !has_genre || !tags::is_genre(name)),
            );
            let boundary = names.len();
            names.extend(extras);
            self.tags.push_inferred(&names);
            let row = self.tags.row(i);
            let end = names
                .get(boundary)
                .and_then(|label| self.tags.id(label))
                .and_then(|first_extra| row.iter().position(|m| m.id == first_extra))
                .unwrap_or(row.len());
            self.categories.push(end);
            self.search.push(search_text(song, self.origins[i]));
        }
        self.tags.finish();
    }

    pub(in crate::hub::atlas) fn matches(&self, q: &str) -> Vec<usize> {
        let q = q.trim();
        if let Some(name) = q.strip_prefix('#') {
            let name = name.trim();
            if name.is_empty() {
                return Vec::new();
            }
            let normalized = normalize(name);
            let untagged = matches!(
                normalized.as_str(),
                "未标注" | "untagged" | "タグなし" | "ohnetags"
            );
            if untagged {
                return self
                    .tags
                    .rows
                    .iter()
                    .enumerate()
                    .filter_map(|(i, row)| row.is_empty().then_some(i))
                    .collect();
            }
            let exact = self.tags.id(name);
            let hits = self
                .tags
                .tags
                .iter()
                .enumerate()
                .map(|(id, tag)| {
                    if let Some(exact) = exact {
                        return id == exact;
                    }
                    !normalized.is_empty()
                        && (normalize(&tag.key).contains(&normalized)
                            || normalize(&tag.title).contains(&normalized)
                            || normalize(tag.label()).contains(&normalized))
                })
                .collect::<Vec<_>>();
            return self
                .tags
                .rows
                .iter()
                .enumerate()
                .filter_map(|(i, row)| row.iter().any(|m| hits[m.id]).then_some(i))
                .collect();
        }
        let terms = q
            .split_whitespace()
            .map(normalize)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>();
        if terms.is_empty() {
            return Vec::new();
        }
        self.songs
            .iter()
            .enumerate()
            .filter_map(|(i, song)| {
                let fallback;
                let text = if let Some(key) = self.search.get(i) {
                    key
                } else {
                    fallback = search_text(song, self.origins[i]);
                    &fallback
                };
                terms.iter().all(|word| text.contains(word)).then_some(i)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::fixture;

    fn snapshot(n: usize) -> Cloud {
        let mut cloud = Cloud::default();
        for i in 0..n {
            let mut song = fixture(
                if i % 2 == 0 { "qq" } else { "netease" },
                &i.to_string(),
                &format!("T{i}"),
                &format!("A{i}"),
                150.,
            );
            song.album = "B0".into();
            cloud.songs.push(song);
            cloud
                .origins
                .push(["我的收藏", "聆听足迹", "歌单选曲", "今日推荐"][i % 4]);
        }
        cloud
    }

    #[test]
    fn sparse_metadata_only_fills_from_the_same_platform_release() {
        let mut first = fixture("qq", "01", "T", "A", 0.);
        first.album.clear();
        let mut next = fixture("netease", "01", "T", "A", 120.);
        next.album = "B Original Soundtrack".into();
        complete(&mut first, &next);
        assert!(first.album.is_empty());
        next.provider = "qq".into();
        next.title = "T (Live)".into();
        complete(&mut first, &next);
        assert!(first.album.is_empty());
        next.title = "T".into();
        complete(&mut first, &next);
        assert_eq!(first.album, next.album);
        assert_eq!(first.duration, 120.);
        assert_eq!(identity(&first), ("qq".into(), "01".into()));
    }

    #[test]
    fn recording_candidates_keep_version_album_credits_duration_and_ambiguity() {
        let a = release("T0", "A0 / A1", "B0");
        assert!(a.is_some());
        assert_eq!(a, release("t0", "a1 & a0", "b0"));
        assert_ne!(a, release("T0 (Live)", "A0 / A1", "B0"));
        assert_ne!(a, release("T0", "A0", "B0"));
        assert_ne!(a, release("T0", "A0 / A1", "B1"));
        assert!(release("T0", "Unknown Artist", "B0").is_none());
        assert!(release("T0", "A0", "").is_none());
        assert!(!matching_duration(0., 0.));
        assert!(!matching_duration(120., 124.));
        let mut candidate = Match::None;
        candidate.candidate(4);
        assert_eq!(candidate.index(), Some(4));
        candidate.candidate(9);
        assert_eq!(candidate.index(), None);
        let mut linked = Match::Linked(4);
        linked.candidate(9);
        assert_eq!(linked.index(), Some(4));
    }

    #[test]
    fn search_distinguishes_verified_tags_from_words_in_credits_and_keeps_aliases() {
        let mut cloud = snapshot(4);
        cloud.songs[0].title = "T0 (Live)".into();
        cloud.songs[0].album = "B0 Original Soundtrack".into();
        cloud.songs[1].artist = "Jazz".into();
        cloud.songs[2].title = "T2 (Rock Version)".into();
        let mut local = tags::Index::default();
        local.push(&["Q1".into()], Some("Jazz"), None);
        local.finish();
        cloud.index_rows(
            &[
                Match::None,
                Match::Ambiguous,
                Match::Unique(0),
                Match::Linked(0),
            ],
            Some(&local),
        );
        assert_eq!(cloud.tagged_count(), 3);
        assert_eq!(cloud.matches("#Soundtrack"), [0]);
        assert_eq!(cloud.matches("#Live"), [0]);
        assert_eq!(cloud.matches("Jazz"), [1]);
        for name in ["#Jazz", "#爵士", "#ジャズ", "#Q1"] {
            assert_eq!(cloud.matches(name), [2, 3]);
        }
        assert!(cloud.matches("#Rock").is_empty());
        assert_eq!(cloud.matches("#Ohne Tags"), [1]);
        assert_eq!(cloud.matches("T2 qq"), [2]);
        assert_eq!(cloud.matches("Favoriten"), [0]);
        assert!(cloud.matches("#").is_empty());
        assert!(!cloud.labels(0, 1).contains('·'));
        assert!(cloud.labels(100, 2).is_empty());
        let world = cloud.world();
        let jazz = world
            .regions
            .iter()
            .find(|r| r.default_en == Some("Jazz"))
            .unwrap();
        assert_eq!(jazz.members, [2, 3]);
    }

    #[test]
    fn a_sparse_tag_and_free_notes_do_not_replace_artist_or_source_districts() {
        let mut cloud = snapshot(6);
        cloud.songs[0].title = "T0 (Piano Version)".into();
        for song in &mut cloud.songs[0..3] {
            song.artist = "Z0".into();
        }
        let mut local = tags::Index::default();
        local.push(&["Q1".into()], None, None);
        local.finish();
        cloud.index_rows(&[Match::Linked(0); 6], Some(&local));
        assert_eq!(cloud.matches("#Q1").len(), 6);
        assert_eq!(cloud.matches("#Piano"), [0]);
        let world = cloud.world();
        assert_eq!(world.regions.len(), 2);
        assert!(
            world
                .regions
                .iter()
                .any(|r| r.name == "Z0" && r.members.len() == 3)
        );
        assert!(world.regions.iter().all(|r| r.members.len() >= 2));
    }

    #[test]
    fn many_categories_fit_native_slots_and_preserve_platform_indices() {
        let categories = [
            "Jazz",
            "Rock",
            "Folk",
            "Pop",
            "City Pop",
            "Hip-Hop",
            "Metal",
            "Indie",
            "Blues",
            "Dance",
            "Electronic",
            "Soul",
        ];
        let mut cloud = snapshot(categories.len() * 3);
        let mut local = tags::Index::default();
        let mut matches = Vec::new();
        for (i, category) in categories.iter().enumerate() {
            local.push(&[], Some(category), None);
            matches.extend([Match::Unique(i); 3]);
        }
        local.finish();
        let before = cloud.songs.iter().map(identity).collect::<Vec<_>>();
        cloud.index_rows(&matches, Some(&local));
        let world = cloud.world();
        assert!((2..=8).contains(&world.regions.len()));
        assert_eq!(cloud.matches("#Pop"), [9, 10, 11]);
        assert_eq!(cloud.matches("#City Pop"), [12, 13, 14]);
        let mut seen = vec![false; before.len()];
        for (i, region) in world.regions.iter().enumerate() {
            assert!(region.bpm.is_none());
            for &id in &region.members {
                assert!(!std::mem::replace(&mut seen[id], true));
                assert_eq!(world.points[id].unwrap().0, i);
                assert_eq!(identity(&cloud.songs[id]), before[id]);
            }
        }
        assert!(seen.iter().all(|v| *v));
        assert_eq!(world, cloud.world());
    }
}
