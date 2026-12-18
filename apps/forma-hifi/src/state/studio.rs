//! Device-side listening preferences and editorial mix. No service sees
//! listening history, file paths or saved lists. Discovery fetches catalog data.
use super::*;
use crate::catalog::{identity, normalize, same_recording, short};
use crate::netease::{
    OnlineSong,
    discover::{Page, Purpose},
};
use chrono::{Datelike, Local, Timelike};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

mod report;
pub(crate) use report::Report;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Default, Debug, Eq, PartialEq)]
pub(crate) enum Section {
    #[default]
    Today,
    Saved,
    Related,
    Report,
    Lists,
}
#[derive(Default)]
pub(crate) struct Studio {
    pub section: Section,
    pub period: usize,
    pub round: usize,
    pub limit: usize,
    pub message: String,
    pub pending: Option<Purpose>,
    serial: u64,
    start_guard: u64,
    daily: Vec<OnlineSong>,
    related: Vec<OnlineSong>,
    revision: u64,
    cache: Option<(Stamp, Arc<Selection>)>,
}
impl Studio {
    pub(super) fn reset_sources(&mut self) {
        *self = Self {
            section: self.section,
            period: self.period,
            serial: self.serial.wrapping_add(1),
            ..Default::default()
        };
    }
    pub fn feed(&self) -> &[OnlineSong] {
        &self.daily
    }
    fn refresh(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.cache = None;
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Stamp {
    revision: u64,
    library: u64,
    listening: u64,
    local: usize,
    online: usize,
    tracks: usize,
    period: usize,
    minute: i64,
    day: i32,
    seed: Option<u64>,
    home: (usize, usize),
}
#[derive(Default)]
pub(crate) struct Selection {
    pub today: Vec<Pick>,
    pub saved: Vec<Pick>,
    pub related: Vec<Pick>,
    pub seed: Option<Pick>,
    pub report: Report,
}

impl Selection {
    pub fn rows(&self, section: Section) -> &[Pick] {
        match section {
            Section::Saved => &self.saved,
            Section::Related => &self.related,
            Section::Report => &self.report.top,
            _ => &self.today,
        }
    }
    pub fn queue(&self, section: Section, start: usize) -> Vec<QueueTrack> {
        self.rows(section)
            .iter()
            .skip(start)
            .map(|p| p.track.clone())
            .collect()
    }
}

#[derive(Clone)]
pub(crate) struct Pick {
    pub track: QueueTrack,
    pub local: Option<usize>,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
    pub genre: String,
    pub reason: String,
}

type Key = (String, String);
fn key(title: &str, artist: &str) -> Key {
    (normalize(title), normalize(artist))
}
fn hash<T: Hash>(v: T) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

impl Pick {
    fn from_online(s: &OnlineSong) -> Self {
        Self {
            title: s.title.clone(),
            artist: s.artist.clone(),
            album: s.album.clone(),
            duration: s.duration,
            genre: String::new(),
            track: QueueTrack::Online(s.clone()),
            local: None,
            reason: String::new(),
        }
    }
    fn from_local(i: usize, t: &forma_library::Track) -> Self {
        Self {
            title: t.title.clone(),
            artist: t.artist.clone(),
            album: t.album.clone(),
            duration: t.duration,
            genre: t.genre.clone().unwrap_or_default(),
            track: QueueTrack::Local(t.path.clone(), t.cue_start),
            local: Some(i),
            reason: String::new(),
        }
    }
    pub fn provider(&self) -> &str {
        match &self.track {
            QueueTrack::Local(..) => "local",
            QueueTrack::Online(s) => &s.provider,
        }
    }
    fn key(&self) -> Key {
        key(&self.title, &self.artist)
    }
}

#[derive(Default)]
struct Taste {
    // Scores are bounded. An album on repeat must not fill the entire list.
    artists: HashMap<String, i32>,
    genres: HashMap<String, i32>,
    played: HashSet<Key>,
    recent: HashSet<Key>,
    saved: HashSet<Key>,
}
impl Taste {
    fn credit(&mut self, k: Key, genre: &str, weight: i32) {
        if !k.1.is_empty() {
            *self.artists.entry(k.1).or_default() += weight;
        }
        if !genre.is_empty() {
            *self.genres.entry(normalize(genre)).or_default() += weight;
        }
    }
    fn read(state: &AppState) -> Self {
        let mut taste = Self::default();
        for (n, (row, track)) in state.listening_log().enumerate() {
            let k = key(&row.title, &row.artist);
            if n < 12 {
                taste.recent.insert(k.clone());
            }
            taste.played.insert(k.clone());
            let heard = row.heard.unwrap_or(0.);
            let w = if row.complete {
                6
            } else if heard >= 60. {
                4
            } else if heard >= 20. {
                2
            } else {
                0
            };
            if w == 0 || n >= 300 {
                continue;
            }
            let genre = if let QueueTrack::Local(path, cue) = track {
                state
                    .find_local_track(path, *cue)
                    .and_then(|i| state.tracks[i].genre.as_deref())
                    .unwrap_or("")
            } else {
                ""
            };
            taste.credit(k, genre, if n < 60 { w } else { (w + 1) / 2 });
        }
        for p in state
            .mixed_collection()
            .iter()
            .filter_map(|q| state.pick(q))
        {
            let k = p.key();
            taste.saved.insert(k.clone());
            taste.credit(k, &p.genre, 5);
        }
        taste
    }
    fn score(&self, k: &Key, genre: &str, rotation: u64) -> (i32, &'static str) {
        let artist = self.artists.get(&k.1).copied().unwrap_or_default().min(18);
        let style = self
            .genres
            .get(&normalize(genre))
            .copied()
            .unwrap_or_default()
            .min(10);
        let unseen = !self.played.contains(k);
        let liked = self.saved.contains(k);
        let penalty = if self.recent.contains(k) { 95 } else { 0 };
        let score = artist * 3
            + style * 2
            + if liked { 9 } else { 0 }
            + if unseen { 18 } else { 0 }
            + (hash((k, rotation)) % 36) as i32
            - penalty;
        let why = if liked {
            "收藏回访"
        } else if artist > 0 {
            "常听歌手"
        } else if style > 0 {
            "偏爱曲风"
        } else if unseen {
            "换换口味"
        } else {
            "再听一遍"
        };
        (score, why)
    }
}

fn order(mut ranked: Vec<(i32, Pick)>, limit: usize) -> Vec<Pick> {
    // Take the best of each source, then favour variety without enforcing quotas.
    ranked.sort_by_key(|e| std::cmp::Reverse(e.0));
    let mut seen = HashSet::new();
    let mut per = HashMap::<String, usize>::new();
    ranked.retain(|(_, s)| {
        let count = per.entry(s.provider().to_owned()).or_default();
        if *count >= 80 || !seen.insert(s.key()) {
            return false;
        }
        *count += 1;
        true
    });
    let mut artists = HashMap::<String, i32>::new();
    let mut sources = HashMap::<String, i32>::new();
    let mut last = String::new();
    let mut output = Vec::new();
    while output.len() < limit && !ranked.is_empty() {
        let ix = ranked
            .iter()
            .enumerate()
            .max_by_key(|(n, (score, p))| {
                let artist = normalize(&p.artist);
                let tax = if !artist.is_empty() {
                    artists.get(&artist).copied().unwrap_or(0) * 32
                } else {
                    0
                };
                let platform = sources.get(p.provider()).copied().unwrap_or(0) * 9;
                (
                    *score - tax - platform - if p.provider() == last { 18 } else { 0 },
                    std::cmp::Reverse(*n),
                )
            })
            .unwrap()
            .0;
        let p = ranked.remove(ix).1;
        *artists.entry(normalize(&p.artist)).or_default() += 1;
        last = p.provider().to_owned();
        *sources.entry(last.clone()).or_default() += 1;
        output.push(p);
    }
    output
}

impl AppState {
    pub(crate) fn pick(&self, track: &QueueTrack) -> Option<Pick> {
        match track {
            QueueTrack::Online(song) => Some(Pick::from_online(song)),
            QueueTrack::Local(path, cue) => self
                .find_local_track(path, *cue)
                .map(|i| Pick::from_local(i, &self.tracks[i])),
        }
    }
    fn studio_seed(&self) -> Option<Pick> {
        self.current_queue_track()
            .as_ref()
            .and_then(|t| self.pick(t))
            .or_else(|| self.listening_log().find_map(|(_, track)| self.pick(track)))
            .or_else(|| self.saved_online().first().map(Pick::from_online))
            .or_else(|| self.tracks.first().map(|t| Pick::from_local(0, t)))
    }
    fn platform_pool(&self) -> impl Iterator<Item = &OnlineSong> {
        self.studio
            .daily
            .iter()
            .chain(
                self.online_home
                    .iter()
                    .flat_map(|home| home.daily.iter().chain(&home.fm)),
            )
            .chain(self.saved_online())
            .chain(
                self.listening_log()
                    .filter_map(|(_, track)| {
                        if let QueueTrack::Online(s) = track {
                            Some(s)
                        } else {
                            None
                        }
                    })
                    .take(120),
            )
    }
    fn make_picks(&self, taste: &Taste, day: u64, seed: Option<&Pick>) -> (Vec<Pick>, Vec<Pick>) {
        let taste_seed = seed.map(Pick::key);
        let affinity = |k: &Key, album: &str, genre: &str| {
            let (s, chosen) = (seed?, taste_seed.as_ref()?);
            if k == chosen {
                return None;
            }
            let same_artist = !k.1.is_empty() && k.1 == chosen.1;
            let same_album = !s.album.is_empty() && s.album == album;
            if same_album && same_artist {
                Some((98, "同一专辑"))
            } else if same_artist {
                Some((78, "同一歌手"))
            } else if !s.genre.is_empty() && s.genre == genre {
                Some((52, "相同曲风"))
            } else if same_album {
                Some((34, "同名专辑"))
            } else {
                None
            }
        };
        // Keep the ranking compact. A title, album, path and CUE start are
        // copied only for the shortlist, never for an entire large library.
        let mut local = Vec::with_capacity(self.tracks.len());
        let mut matches = Vec::new();
        for (i, t) in self.tracks.iter().enumerate() {
            let k = key(&t.title, &t.artist);
            if k.0.is_empty() {
                continue;
            }
            let genre = t.genre.as_deref().unwrap_or("");
            let (points, reason) = taste.score(&k, genre, day);
            local.push((points, i, reason));
            if let Some((bonus, why)) = affinity(&k, &t.album, genre) {
                matches.push((bonus + points / 4, i, why));
            }
        }
        let shortlist = |mut entries: Vec<(i32, usize, &'static str)>| {
            entries.sort_unstable_by_key(|&(score, i, _)| (std::cmp::Reverse(score), i));
            let mut seen = HashSet::new();
            entries
                .into_iter()
                .filter_map(|(score, i, reason)| {
                    let t = &self.tracks[i];
                    if !seen.insert(key(&t.title, &t.artist)) {
                        return None;
                    }
                    let mut p = Pick::from_local(i, t);
                    p.reason = reason.to_owned();
                    Some((score, p))
                })
                .take(128)
                .collect::<Vec<_>>()
        };
        let mut today = shortlist(local);
        let mut related = shortlist(matches);
        let mut score = |song: &OnlineSong, for_today: bool| {
            let k = key(&song.title, &song.artist);
            if k.0.is_empty() {
                return;
            }
            let (points, reason) = taste.score(&k, "", day);
            if let Some((bonus, why)) = affinity(&k, &song.album, "") {
                let mut p = Pick::from_online(song);
                p.reason = why.into();
                related.push((bonus + points / 4, p));
            }
            if for_today {
                let mut p = Pick::from_online(song);
                p.reason = if reason == "换换口味" {
                    "平台推荐".into()
                } else {
                    reason.into()
                };
                today.push((points, p));
            }
        };
        let added = &self.sources.selection.added;
        for s in self.platform_pool().filter(|s| added.contains(&s.provider)) {
            score(s, true);
        }
        for s in self.studio.related.iter().chain(&self.online_songs) {
            score(s, false);
        }
        if let Some(i) = seed.and_then(|p| p.local) {
            for (idx, why) in self.sound_picks(i) {
                let mut p = Pick::from_local(idx, &self.tracks[idx]);
                p.reason = why.into();
                related.push((115, p));
            }
        }
        (order(today, 24), order(related, 24))
    }
    pub(crate) fn studio_selection(&mut self) -> Arc<Selection> {
        let now = Local::now();
        let seed = self.studio_seed();
        let stamp = Stamp {
            revision: self.studio.revision,
            library: self.album_info_revision(),
            listening: self.listening_revision(),
            local: self.playlist_store.favorites.len(),
            online: self.saved_online().len(),
            tracks: self.tracks.len(),
            period: self.studio.period,
            minute: now.timestamp() / 60,
            day: now.date_naive().num_days_from_ce(),
            seed: seed.as_ref().map(|p| hash(p.key())),
            home: (
                self.online_home.as_ref().map_or(0, |h| h.daily.len()),
                self.online_songs.len(),
            ),
        };
        if let Some((key, selection)) = &self.studio.cache
            && *key == stamp
        {
            return selection.clone();
        }
        let taste = Taste::read(self);
        let (today, related) = self.make_picks(&taste, stamp.day as u64, seed.as_ref());
        let saved = self
            .mixed_collection()
            .iter()
            .filter_map(|t| self.pick(t))
            .collect();
        let selection = Arc::new(Selection {
            today,
            related,
            saved,
            seed,
            report: Report::build(self, now),
        });
        self.studio.cache = Some((stamp, selection.clone()));
        selection
    }
    fn rank_station(&self, songs: &[OnlineSong], tail: bool) -> Vec<OnlineSong> {
        let taste = Taste::read(self);
        let mut recent = Vec::new();
        if tail {
            for queued in self
                .itinerary
                .previous
                .iter()
                .chain(self.manual_queue.iter().map(|q| &q.track))
            {
                if let QueueTrack::Online(song) = queued {
                    recent.push(song);
                }
            }
        }
        if let Some(current) = self.online_queue.get(self.online_queue_pos) {
            recent.push(current);
        }
        let ids = recent.iter().map(|s| identity(s)).collect::<HashSet<_>>();
        let mut pool = Vec::new();
        for song in songs {
            if !self.sources.selection.added.contains(&song.provider)
                || ids.contains(&identity(song))
                || recent.iter().any(|s| same_recording(s, song))
            {
                continue;
            }
            let p = Pick::from_online(song);
            let (score, _) = taste.score(&p.key(), "", self.studio.round as u64);
            pool.push((score, p));
        }
        order(pool, 12)
            .into_iter()
            .filter_map(|p| match p.track {
                QueueTrack::Online(s) => Some(s),
                _ => None,
            })
            .collect()
    }
    pub(crate) fn fetch_discovery(&mut self, mode: Purpose, cx: &mut Context<Self>) {
        let providers = self.sources.selection.providers();
        if providers.is_empty() {
            self.show_toast("请在设置中添加音乐源", self.palette().text_muted, cx);
            return;
        }
        let studio = &mut self.studio;
        studio.serial = studio.serial.wrapping_add(1);
        studio.start_guard = self.playback_generation;
        if matches!(&mode, Purpose::Related(_)) {
            studio.related.clear();
            studio.refresh();
        }
        studio.pending = Some(mode.clone());
        studio.message = String::new();
        let req = netease::Req::Discover {
            serial: studio.serial,
            mode,
            providers,
            round: studio.round,
        };
        studio.round = studio.round.wrapping_add(1);
        if !self
            .netease
            .as_ref()
            .is_some_and(|w| w.tx.send(req).is_ok())
        {
            studio.pending = None;
            studio.message = "推荐服务暂不可用".into();
        }
        cx.notify();
    }
    pub(crate) fn cancel_discovery(&mut self, cx: &mut Context<Self>) {
        self.studio.serial = self.studio.serial.wrapping_add(1);
        self.studio.pending = None;
        cx.notify();
    }
    pub(super) fn deliver_discovery(
        &mut self,
        serial: u64,
        mode: Purpose,
        page: Page,
        cx: &mut Context<Self>,
    ) {
        if mode == Purpose::Tail {
            if !self.expecting_mixed(serial) {
                return;
            }
            self.known.observe(&page.songs);
            let batch = self.rank_station(&page.songs, true);
            self.accept_fm_batch(serial, Ok(batch), cx);
            return;
        }
        if serial != self.studio.serial || self.studio.pending.as_ref() != Some(&mode) {
            return;
        }
        self.studio.pending = None;
        self.known.observe(&page.songs);
        self.studio.message = if page.songs.is_empty() {
            "本次没有返回新歌，可尝试登录或切换平台".into()
        } else if !page.missing.is_empty() {
            format!(
                "{} 暂无结果，已合并其余平台",
                page.missing
                    .iter()
                    .map(|id| short(id))
                    .collect::<Vec<_>>()
                    .join("、")
            )
        } else {
            format!("已获取 {} 首候选歌曲", page.songs.len())
        };
        if !page.editorial.is_empty() {
            self.studio.message.push_str(" · 含主题选曲");
        }
        if let Purpose::Related(artist) = &mode {
            if self.studio_seed().is_some_and(|p| &p.artist == artist) {
                self.studio.related = page.songs;
            } else {
                self.studio.message = "正在聆听的歌手已改变，请重新查找".into();
            }
        } else if !page.songs.is_empty() {
            self.studio.daily = page.songs;
        }
        self.studio.refresh();
        if mode == Purpose::Start {
            if self.studio.start_guard != self.playback_generation {
                self.studio.message = "当前歌曲已改变，已取消启动漫游".into();
            } else {
                let songs = self.rank_station(&self.studio.daily, false);
                if songs.is_empty() {
                    self.studio.message = "尚未找到其他可播放歌曲，试试登录后再漫游".into();
                } else {
                    self.begin_station(songs, 0, false, true, cx);
                    self.studio.message = if page.editorial.is_empty() {
                        "混合漫游已开启 · 自动续播"
                    } else {
                        "混合漫游 · 含公开曲库主题选曲"
                    }
                    .into();
                }
            }
        }
        cx.notify();
    }
}
