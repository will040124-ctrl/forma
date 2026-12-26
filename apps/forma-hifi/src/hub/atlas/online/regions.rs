//! Repeated, well-defined categories get districts. Everything else keeps
//! its own artist or listening provenance, including the tail of rare tags.
use super::*;
use std::cmp::Reverse;

pub(super) fn origin_en(origin: &str) -> Option<&'static str> {
    match origin {
        "我的收藏" => Some("Favorites"),
        "聆听足迹" => Some("History"),
        "歌单选曲" => Some("Playlists"),
        "今日推荐" => Some("Daily picks"),
        "在线" => Some("Online"),
        _ => None,
    }
}

pub(super) struct Zone {
    pub(super) title: String,
    pub(super) en: Option<&'static str>,
    pub(super) color: Option<usize>,
    pub(super) members: Vec<usize>,
}

const MAX_REGIONS: usize = 8;

impl Cloud {
    pub(super) fn zones(&self) -> Vec<Zone> {
        let mut groups = BTreeMap::<usize, Vec<usize>>::new();
        let mut other = Vec::new();
        for i in 0..self.songs.len() {
            // One recording can have several searchable tags. Prefer an
            // established, repeated category to a one-off personal label.
            let category = self
                .tags
                .row(i)
                .iter()
                .take(self.categories.get(i).copied().unwrap_or(0))
                .find(|mark| self.tags.tags[mark.id].count >= 2);
            if let Some(mark) = category {
                groups.entry(mark.id).or_default().push(i);
            } else {
                other.push(i);
            }
        }
        let mut ranked = groups.into_iter().collect::<Vec<_>>();
        ranked.sort_by_key(|(id, members)| (Reverse(members.len()), &self.tags.tags[*id].key));
        let mut origins = other
            .iter()
            .map(|&i| self.origins[i])
            .collect::<BTreeSet<_>>();
        // Reserve room for the actual origins left over, rather than always
        // reserving four slots or assigning rare tracks to an unrelated tag.
        while ranked.last().is_some_and(|(_, members)| {
            members.len() < 2 || ranked.len() + origins.len() > MAX_REGIONS
        }) {
            let (_, members) = ranked.pop().unwrap();
            origins.extend(members.iter().map(|&i| self.origins[i]));
            other.extend(members);
        }
        let mut zones = ranked
            .into_iter()
            .map(|(id, members)| {
                let tag = &self.tags.tags[id];
                Zone {
                    title: tag.title.clone(),
                    en: tag.en,
                    color: Some(tag.color),
                    members,
                }
            })
            .collect::<Vec<_>>();
        let artist_slots = MAX_REGIONS
            .saturating_sub(zones.len() + origins.len())
            .min(3);
        let mut artists = BTreeMap::<String, Vec<usize>>::new();
        let mut remaining = BTreeMap::<&'static str, Vec<usize>>::new();
        for i in other {
            let s = &self.songs[i];
            if artist_slots > 0
                && let Some((_, artist)) = crate::catalog::recording_key(&s.title, &s.artist)
            {
                artists.entry(artist).or_default().push(i);
            } else {
                remaining.entry(self.origins[i]).or_default().push(i);
            }
        }
        let mut artists = artists.into_values().collect::<Vec<_>>();
        artists.sort_by_key(|members| Reverse(members.len()));
        for (rank, members) in artists.into_iter().enumerate() {
            if rank < artist_slots && members.len() >= 2 {
                let name = members
                    .iter()
                    .map(|&i| self.songs[i].artist.as_str())
                    .min()
                    .unwrap();
                zones.push(Zone {
                    title: name.chars().take(12).collect(),
                    en: None,
                    color: None,
                    members,
                });
            } else {
                for i in members {
                    remaining.entry(self.origins[i]).or_default().push(i);
                }
            }
        }
        // Collapse only singleton sources. Each source stays searchable,
        // and repeated origins still have their original district.
        let mut remaining = remaining.into_iter().collect::<Vec<_>>();
        remaining.sort_by_key(|(_, members)| Reverse(members.len()));
        let mut tail = Vec::new();
        let merge = remaining
            .iter()
            .filter(|(_, members)| members.len() == 1)
            .count()
            > 1;
        let reserve = usize::from(merge || zones.len() + remaining.len() > MAX_REGIONS);
        for (origin, members) in remaining {
            if (merge && members.len() == 1) || zones.len() >= MAX_REGIONS - reserve {
                tail.extend(members);
            } else {
                zones.push(Zone {
                    title: origin.into(),
                    en: origin_en(origin),
                    color: None,
                    members,
                });
            }
        }
        if !tail.is_empty() {
            zones.push(Zone {
                title: "在线".into(),
                en: Some("Online"),
                color: None,
                members: tail,
            });
        }
        debug_assert!(zones.len() <= MAX_REGIONS);
        zones
    }
}
