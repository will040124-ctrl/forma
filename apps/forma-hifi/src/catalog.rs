//! A platform ID identifies one release. Titles/credits identify candidates
//! for the version menu only. Automatic playback uses a much stricter test.
use crate::i18n::text as tr;
use crate::netease::{OnlineSong, Quality};
use std::collections::{HashMap, HashSet, VecDeque};

pub(crate) type Identity = (String, String);

pub(crate) fn identity(s: &OnlineSong) -> Identity {
    (s.provider.clone(), s.id.clone())
}

pub(crate) fn normalize(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .filter(|c| c.is_alphanumeric())
        .collect()
}

fn credits(s: &str) -> String {
    let mut names = s
        .split(['、', '/', '／', '&', '＆', ';', '；', '|'])
        .map(normalize)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    names.sort_unstable();
    names.dedup();
    names.join("/")
}

// Only strip known arrangement qualifiers at the very end. A parenthetical
// title, translation or featured artist can be important to the song itself.
fn arrangement(s: &str) -> bool {
    let t = normalize(s);
    matches!(
        t.as_str(),
        "live"
            | "remix"
            | "demo"
            | "acoustic"
            | "instrumental"
            | "伴奏"
            | "现场"
            | "现场版"
            | "原版"
            | "演唱会版"
            | "完整版"
            | "钢琴版"
            | "和声伴奏"
            | "纯音乐"
            | "原唱"
            | "伴奏版"
            | "不插电"
            | "remastered"
            | "radioedit"
            | "albumversion"
            | "singleversion"
            | "unplugged"
            | "原声版"
            | "清唱版"
            | "录音室版"
    ) || [
        "remix",
        "live版",
        "remaster",
        "remastered",
        "演唱会现场",
        "演唱会live",
        "acousticversion",
    ]
    .iter()
    .any(|suffix| t.ends_with(suffix))
        || t.starts_with("liveat")
        || t.starts_with("livein")
}
fn base_title(text: &str) -> &str {
    let mut value = text.trim();
    while let Some((begin, c)) = value
        .char_indices()
        .rev()
        .find(|(_, c)| matches!(c, '(' | '（' | '[' | '【'))
    {
        if !value.ends_with([')', '）', ']', '】']) || begin == 0 {
            break;
        }
        let Some(suffix) = value[begin + c.len_utf8()..].chars().next_back() else {
            break;
        };
        let end = value.len() - suffix.len_utf8();
        if !arrangement(&value[begin + c.len_utf8()..end]) {
            break;
        }
        value = value[..begin].trim_end();
    }
    for sep in [" - ", " – ", " — "] {
        if let Some((title, suffix)) = value.rsplit_once(sep)
            && !title.is_empty()
            && arrangement(suffix)
        {
            return title.trim_end();
        }
    }
    value
}
pub(crate) fn family(title: &str, artist: &str) -> Option<Identity> {
    recording_key(base_title(title), artist)
}
// Retain arrangement qualifiers for automatic choices. The broader family
// above is only for presenting related versions together.
pub(crate) fn recording_key(title: &str, artist: &str) -> Option<Identity> {
    let title = normalize(title);
    let artist = credits(artist);
    if title.is_empty()
        || artist.split('/').any(|name| {
            matches!(
                name,
                "" | "variousartists"
                    | "未知"
                    | "未知艺术家"
                    | "未知艺人"
                    | "未知歌手"
                    | "群星"
                    | "unknown"
                    | "unknownartist"
            )
        })
    {
        return None;
    }
    Some((title, artist))
}
pub(crate) fn matching_duration(a: f64, b: f64) -> bool {
    a.is_finite()
        && b.is_finite()
        && a > 0.
        && b > 0.
        && (a - b).abs() <= 2.0_f64.min(a.min(b) * 0.035)
}
pub(crate) fn same_recording(a: &OnlineSong, b: &OnlineSong) -> bool {
    matching_duration(a.duration, b.duration)
        && recording_key(&a.title, &a.artist)
            .is_some_and(|key| Some(key) == recording_key(&b.title, &b.artist))
}
pub(crate) fn short(id: &str) -> &'static str {
    crate::music_sources::find(id).map_or(tr("在线", "Online"), |p| p.display_short())
}
pub(crate) fn quality_name(q: Quality) -> &'static str {
    match q {
        Quality::Hires => "Hi-Res",
        Quality::Lossless => tr("无损", "Lossless"),
        Quality::Ultra => tr("极高", "Ultra"),
        Quality::High => tr("高", "High"),
        Quality::Standard => tr("标准", "Standard"),
    }
}
#[derive(Default)]
pub(crate) struct Group {
    pub versions: Vec<OnlineSong>,
    pub picked: usize,
}
impl Group {
    pub fn chosen(&self) -> &OnlineSong {
        &self.versions[self.picked]
    }
}
#[derive(Default)]
pub(crate) struct Results {
    pub groups: Vec<Group>,
    pub expanded: Option<usize>,
    pub single: Option<String>,
    pub providers: Vec<String>,
    pub failed: Vec<(String, String)>,
    pub responded: usize,
    pub levels: HashMap<String, Vec<Quality>>,
    pages: HashMap<String, Vec<OnlineSong>>,
    // Don't move an open result when a slower platform arrives.
    pub pinned: bool,
}

impl Results {
    pub fn clear(&mut self) {
        let single = self.single.take();
        *self = Self {
            single,
            ..Self::default()
        };
    }
    #[cfg(test)]
    pub fn accept(
        &mut self,
        provider: String,
        levels: Vec<Quality>,
        result: Result<Vec<OnlineSong>, String>,
        query: &str,
    ) -> bool {
        self.accept_with_splits(provider, levels, result, query, |_| false)
    }
    pub fn accept_with_splits(
        &mut self,
        provider: String,
        levels: Vec<Quality>,
        result: Result<Vec<OnlineSong>, String>,
        query: &str,
        split: impl Fn(&OnlineSong) -> bool,
    ) -> bool {
        if !self.providers.contains(&provider) || self.pages.contains_key(&provider) {
            return false;
        }
        self.levels.insert(provider.clone(), levels);
        self.responded += 1;
        let page = match result {
            Ok(songs) => songs,
            Err(message) => {
                self.failed.push((provider.clone(), message));
                Vec::new()
            }
        };
        self.pages.insert(provider, page);
        self.regroup(query, split);
        true
    }
    pub fn regroup(&mut self, query: &str, split: impl Fn(&OnlineSong) -> bool) {
        let needle = normalize(query);
        let mut all = Vec::new();
        let mut seen = HashSet::new();
        for (priority, id) in self.providers.iter().enumerate() {
            let Some(page) = self.pages.get(id) else {
                continue;
            };
            for (rank, s) in page.iter().enumerate() {
                if &s.provider != id || s.id.trim().is_empty() || !seen.insert(identity(s)) {
                    continue;
                }
                let name = normalize(&s.title);
                let credit = normalize(&s.artist);
                let relevance = if name == needle
                    || name.clone() + &credit == needle
                    || credit.clone() + &name == needle
                {
                    0
                } else if name.contains(&needle)
                    || credit == needle
                    || (!credit.is_empty() && needle.contains(&credit) && needle.contains(&name))
                {
                    1
                } else {
                    2
                };
                all.push(((relevance, rank, priority), s));
            }
        }
        all.sort_by_key(|item| item.0);
        let mut groups = if self.pinned {
            std::mem::take(&mut self.groups)
        } else {
            Vec::new()
        };
        let mut assigned = HashSet::new();
        let mut lookup: HashMap<Identity, usize> = HashMap::new();
        for (i, g) in groups.iter().enumerate() {
            let s = g.chosen();
            if !split(s)
                && let Some(key) = family(&s.title, &s.artist)
            {
                lookup.insert(key, i);
            }
            assigned.extend(g.versions.iter().map(identity));
        }
        for (_, s) in all {
            if !assigned.insert(identity(s)) {
                continue;
            }
            let index = if !split(s)
                && let Some(key) = family(&s.title, &s.artist)
            {
                *lookup.entry(key).or_insert(groups.len())
            } else {
                groups.len()
            };
            if index == groups.len() {
                groups.push(Group::default());
            }
            groups[index].versions.push(s.clone());
        }
        self.groups = groups;
    }
    pub fn apply_preferences(&mut self, preferred: impl Fn(&OnlineSong) -> bool) {
        // Once the user is interacting with these rows, late responses can
        // add versions but must not change what a click or Enter would play.
        if self.pinned {
            return;
        }
        for group in &mut self.groups {
            if group.versions.len() < 2 {
                continue;
            }
            let default = &group.versions[0];
            group.picked = group
                .versions
                .iter()
                .enumerate()
                .filter(|(i, song)| *i == 0 || same_recording(default, song))
                .min_by_key(|(_, song)| {
                    (
                        !preferred(song),
                        self.providers
                            .iter()
                            .position(|id| id == &song.provider)
                            .unwrap_or(usize::MAX),
                    )
                })
                .map_or(0, |(i, _)| i);
        }
    }
    pub fn failure(&self, provider: &str) -> Option<&str> {
        self.failed
            .iter()
            .find(|(id, _)| id == provider)
            .map(|(_, m)| m.as_str())
    }
    pub fn issue_summary(&self) -> Option<String> {
        let (_, first) = self.failed.first()?;
        let names = self
            .providers
            .iter()
            .filter(|p| self.failure(p).is_some())
            .map(|id| short(id))
            .collect::<Vec<_>>();
        let reason = if self.failed.iter().all(|(_, e)| e == first) {
            first.as_str()
        } else {
            tr("连接异常", "Connection error")
        };
        Some(format!("{} · {reason}", names.join(tr("、", ", "))))
    }
    pub fn toggle(&mut self, index: usize) {
        if index < self.groups.len() {
            self.expanded = (self.expanded != Some(index)).then_some(index);
            self.pinned = true;
        }
    }
    pub fn select(&mut self, index: usize, version: usize) -> Option<OnlineSong> {
        let group = self.groups.get_mut(index)?;
        let song = group.versions.get(version)?.clone();
        group.picked = version;
        self.pinned = true;
        Some(song)
    }
    pub fn chosen(&self) -> Vec<OnlineSong> {
        self.groups.iter().map(|g| g.chosen().clone()).collect()
    }
    pub fn finished(&self) -> bool {
        self.responded >= self.providers.len()
    }
}

// Keep a small working set across the search overlay, queue and player.
// No service credentials or playback URLs enter this cache.
#[derive(Default)]
pub(crate) struct KnownSongs {
    songs: VecDeque<OnlineSong>,
}
impl KnownSongs {
    pub fn observe<'a>(&mut self, songs: impl IntoIterator<Item = &'a OnlineSong>) {
        for song in songs {
            if let Some(i) = self
                .songs
                .iter()
                .position(|s| s.provider == song.provider && s.id == song.id)
            {
                self.songs.remove(i);
            }
            self.songs.push_front(song.clone());
        }
        self.songs.truncate(480);
    }
    pub fn versions(&self, seed: &OnlineSong, providers: &[String]) -> Vec<OnlineSong> {
        let key = family(&seed.title, &seed.artist);
        let mut versions = vec![seed.clone()];
        if key.is_none() {
            return versions;
        }
        for p in providers {
            versions.extend(
                self.songs
                    .iter()
                    .filter(|s| {
                        &s.provider == p
                            && (s.provider != seed.provider || s.id != seed.id)
                            && family(&s.title, &s.artist) == key
                    })
                    .take(8)
                    .cloned(),
            );
        }
        versions
    }
}

#[cfg(test)]
pub(crate) fn fixture(
    provider: &str,
    id: &str,
    title: &str,
    artist: &str,
    duration: f64,
) -> OnlineSong {
    OnlineSong {
        provider: provider.into(),
        id: id.into(),
        title: title.into(),
        artist: artist.into(),
        album: "夏夜".into(),
        album_id: None,
        duration,
        cover_url: None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn priority_can_override_page_rank_but_never_rejoins_a_split_version() {
        let mut r = Results {
            providers: vec!["qq".into(), "netease".into(), "kugou".into()],
            ..Default::default()
        };
        let song = |p| fixture(p, "1", "星火", "山", 200.);
        assert!(r.accept("netease".into(), vec![], Ok(vec![song("netease")]), "星火"));
        let other = fixture("qq", "2", "另一首", "山", 180.);
        assert!(r.accept("qq".into(), vec![], Ok(vec![other, song("qq")]), "星火"));
        r.apply_preferences(|_| false);
        assert_eq!(r.chosen()[0].provider, "qq");
        let split = |s: &OnlineSong| s.provider == "qq";
        r.regroup("星火", split);
        assert_eq!(r.groups.len(), 3);
        r.toggle(1);
        assert!(r.accept_with_splits(
            "kugou".into(),
            vec![],
            Ok(vec![song("kugou")]),
            "星火",
            split
        ));
        assert_eq!(r.groups[1].versions.len(), 1);
        assert_eq!(r.groups[0].versions.len(), 2);
        r.pinned = false;
        r.regroup("星火", |_| false);
        assert_eq!(r.groups[0].versions.len(), 3);
    }
    #[test]
    fn merging_does_not_imply_safe_substitution() {
        let a = fixture("qq", "1", "星火", "海 / 山", 228.);
        let mut b = fixture("kugou", "1", "星 火", "山、海", 228.45);
        assert!(same_recording(&a, &b));
        for title in [
            "星火 (Live)",
            "星火（伴奏）",
            "星火 (Acoustic)",
            "星火 - Demo",
            "星火【2026 Remastered】",
        ] {
            b.title = title.into();
            assert_eq!(family(&a.title, &a.artist), family(&b.title, &b.artist));
            assert!(!same_recording(&a, &b));
        }
        assert_ne!(family("星火 (日语版)", "山"), family("星火", "山"));
        b.title = a.title.clone();
        b.artist = "其他人".into();
        assert!(!same_recording(&a, &b));
        b.artist = a.artist.clone();
        for t in [0., f64::NAN, 230.1] {
            b.duration = t;
            assert!(!same_recording(&a, &b));
        }
        assert_eq!(family("雾", "未知艺术家"), None);
        assert_eq!(family("()", ""), None);
    }
    #[test]
    fn recording_keys_keep_arrangements_and_require_known_credits_and_duration() {
        assert_eq!(
            recording_key("星 火 (LIVE)", "山 / 海 / 山"),
            recording_key("星火（Live）", "海、山")
        );
        assert_ne!(
            recording_key("星火 (Live)", "山"),
            recording_key("星火", "山")
        );
        for credit in [
            "",
            " / ",
            "未知艺术家",
            "未知歌手",
            "群星",
            "Unknown Artist",
        ] {
            assert_eq!(recording_key("星火", credit), None);
        }
        assert_eq!(recording_key("…", "山"), None);
        assert!(matching_duration(200., 202.));
        assert!(!matching_duration(202.01, 200.));
        assert!(matching_duration(20., 20.69));
        assert!(!matching_duration(20.71, 20.));
        for invalid in [0., -1., f64::INFINITY, f64::NAN] {
            assert!(!matching_duration(invalid, invalid));
        }
    }
    #[test]
    fn preference_requires_an_actual_matching_release_in_either_response_order() {
        for order in [["qq", "netease"], ["netease", "qq"]] {
            let mut r = Results {
                providers: vec!["qq".into(), "netease".into()],
                ..Default::default()
            };
            for provider in order {
                let mut songs = vec![fixture(provider, "1", "星火", "山", 200.)];
                if provider == "netease" {
                    songs.push(fixture(provider, "2", "星 火", "山", 201.));
                }
                assert!(r.accept(provider.into(), vec![], Ok(songs), "星火"));
                r.apply_preferences(|s| s.provider == "netease" && s.id == "2");
                assert_eq!(r.groups.len(), 1);
                let chosen = r.groups[0].chosen();
                if r.finished() || provider == "netease" {
                    assert_eq!(
                        (chosen.provider.as_str(), chosen.id.as_str()),
                        ("netease", "2")
                    );
                } else {
                    assert_eq!(chosen.provider, "qq");
                }
            }
        }
    }
    #[test]
    fn preference_cannot_turn_a_studio_recording_into_another_arrangement() {
        let mut r = Results {
            providers: vec!["qq".into(), "netease".into()],
            ..Default::default()
        };
        let studio = fixture("qq", "1", "星火", "山", 200.);
        let others = vec![
            fixture("netease", "1", "星火 (Live)", "山", 200.),
            fixture("netease", "2", "星火（伴奏）", "山", 200.),
            fixture("netease", "3", "星火", "山", 203.),
            fixture("netease", "4", "星火", "山", 0.),
        ];
        assert!(r.accept("qq".into(), vec![], Ok(vec![studio]), "星火"));
        assert!(r.accept("netease".into(), vec![], Ok(others), "星火"));
        assert_eq!(r.groups[0].versions.len(), 5);
        r.apply_preferences(|s| s.provider == "netease");
        assert_eq!(r.groups[0].chosen().provider, "qq");
    }
    #[test]
    fn late_preference_respects_expansion_and_temporary_selection() {
        let mut r = Results {
            providers: vec!["qq".into(), "netease".into(), "kugou".into()],
            ..Default::default()
        };
        let songs = vec![
            fixture("qq", "1", "星火", "山", 200.),
            fixture("qq", "2", "星火", "山", 201.),
        ];
        assert!(r.accept("qq".into(), vec![], Ok(songs), "星火"));
        r.toggle(0);
        let preferred = fixture("netease", "1", "星火", "山", 200.);
        assert!(r.accept("netease".into(), vec![], Ok(vec![preferred]), "星火"));
        r.apply_preferences(|s| s.provider == "netease");
        assert_eq!(r.groups[0].picked, 0);
        assert_eq!(r.groups[0].versions.len(), 3);
        assert_eq!(r.select(0, 1).unwrap().id, "2");
        r.toggle(0);
        assert!(r.accept("kugou".into(), vec![], Ok(vec![]), "星火"));
        r.apply_preferences(|s| s.provider == "netease");
        assert_eq!(r.groups[0].chosen().id, "2");
    }
    #[test]
    fn slow_results_merge_without_retargeting_an_expanded_row() {
        let mut r = Results {
            providers: vec!["qq".into(), "netease".into(), "kugou".into()],
            ..Default::default()
        };
        let a = fixture("netease", "1", "第一首", "山", 215.);
        let b = fixture("qq", "1", "第一首 (Live)", "山", 260.);
        let c = fixture("qq", "2", "第二首", "山", 240.);
        let mut wrong = a.clone();
        wrong.provider = "qishui".into();
        assert!(r.accept(
            "netease".into(),
            vec![],
            Ok(vec![a.clone(), wrong, a]),
            "第二首"
        ));
        assert_eq!(r.groups.len(), 1);
        r.toggle(0);
        assert!(r.accept("qq".into(), vec![], Ok(vec![c, b]), "第二首"));
        assert_eq!(r.groups.len(), 2);
        assert_eq!(r.groups[0].versions.len(), 2);
        assert_eq!(r.chosen()[0].provider, "netease");
        assert_eq!(r.select(0, 1).unwrap().provider, "qq");
        assert!(r.accept("kugou".into(), vec![], Err("error".into()), "第二首"));
        assert!(!r.accept("qq".into(), vec![], Ok(vec![]), "第二首"));
        assert!(r.finished());
        assert_eq!(r.failure("kugou"), Some("error"));
        assert_eq!(r.issue_summary().unwrap(), "酷狗 · error");
        assert_eq!(r.chosen()[0].title, "第一首 (Live)");
    }
}
