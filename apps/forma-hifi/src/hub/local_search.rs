//! Ctrl+K local index. Keep filesystem access out of keystrokes and rendering.
use std::collections::{BTreeMap, HashSet};
use std::ffi::OsString;
#[cfg(test)]
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use forma_library::Track;
use gpui::Context;
use pinyin::ToPinyin;

use crate::lyric_sources::{Sidecar, TrackKey, read_sidecar};
use crate::lyrics_page::LoadedLyrics;
use crate::state::AppState;

const SONG_LIMIT: usize = 48;
const LYRIC_LIMIT: usize = 12;
const MAX_FILE: u64 = 512 * 1024;
const MAX_INDEX: usize = 64 * 1024 * 1024;

pub(crate) struct LyricHit {
    pub text: String,
    pub seconds: Option<f64>,
}

struct Metadata {
    text: String,
    title_end: usize,
    aliases: String,
}

impl Metadata {
    fn new(title: &str, artist: &str, album: &str) -> Self {
        let mut text = title.to_lowercase();
        let title_end = text.len();
        for field in [artist, album] {
            text.push(' ');
            text.push_str(&field.to_lowercase());
        }
        let mut aliases = String::new();
        if !text.is_ascii() {
            let mut initials = String::new();
            for ch in text.chars() {
                if let Some(py) = ch.to_pinyin() {
                    aliases.push_str(py.plain());
                    initials.push(py.plain().as_bytes()[0] as char);
                } else {
                    aliases.push(ch);
                    initials.push(ch);
                }
            }
            aliases.push(' ');
            aliases.push_str(&initials);
        }
        Self {
            text,
            title_end,
            aliases,
        }
    }

    fn rank(&self, query: &str, terms: &[&str]) -> Option<usize> {
        let title = &self.text[..self.title_end];
        if title == query {
            return Some(0);
        }
        if title.starts_with(query) {
            return Some(1);
        }
        if title.contains(query) {
            return Some(2);
        }
        let mut rank = 3;
        for &term in terms {
            if !self.text.contains(term) {
                if !self.aliases.contains(term) {
                    return None;
                }
                rank = 4;
            }
        }
        Some(rank)
    }
}

// Store contiguous text per song. A miss costs a single substring scan,
// without touching each line or allocating a lowercase copy on every key.
struct SongLyrics {
    track: usize,
    original: String,
    folded: String,
    times: Vec<Option<f64>>,
}

// Index the words that can actually be read, including independent backing
// parts. All variants of one phrase seek to the same onset, once.
fn searchable(lyrics: &LoadedLyrics) -> impl Iterator<Item = (&str, f64)> {
    fn parts<'a>(
        text: &'a str,
        translation: Option<&'a str>,
        romanization: Option<&'a str>,
        time: f64,
    ) -> impl Iterator<Item = (&'a str, f64)> {
        let fields = [Some(text), translation, romanization];
        fields
            .into_iter()
            .enumerate()
            .filter_map(move |(i, field)| {
                let s = field?.trim();
                (!s.is_empty()
                    && s != folia_core::INTERLUDE_TEXT
                    && !fields[..i].iter().flatten().any(|p| p.trim() == s))
                .then_some((s, time))
            })
    }
    lyrics.lines.iter().flat_map(|line| {
        parts(
            &line.text,
            line.translation.as_deref(),
            line.romanization.as_deref(),
            line.start,
        )
        .chain(line.background_vocals.iter().flat_map(|v| {
            parts(
                &v.text,
                v.translation.as_deref(),
                v.romanization.as_deref(),
                v.start,
            )
        }))
    })
}

impl SongLyrics {
    fn from_copy(track: usize, lyrics: Option<&LoadedLyrics>, offset_ms: i32) -> Self {
        let mut song = Self {
            track,
            original: String::new(),
            folded: String::new(),
            times: vec![],
        };
        let offset = f64::from(offset_ms) / 1000.0;
        if let Some(copy) = lyrics {
            for (text, start) in searchable(copy).take(2048) {
                song.push(text, Some((start + offset).max(0.)));
            }
        }
        song.folded = song.original.to_lowercase();
        song
    }

    fn index_size(&self) -> usize {
        self.original.capacity()
            + self.folded.capacity()
            + self.times.capacity() * size_of::<Option<f64>>()
            + size_of::<SongLyrics>()
    }

    fn push(&mut self, text: &str, seconds: Option<f64>) {
        let text = text.trim();
        if text.is_empty() || text.len() > 2048 || self.times.len() >= 2048 {
            return;
        }
        self.original.extend(
            text.chars()
                .map(|c| if matches!(c, '\r' | '\n') { ' ' } else { c }),
        );
        self.original.push('\n');
        self.times.push(seconds);
    }

    fn matches<'a>(
        &'a self,
        terms: &'a [&'a str],
        limit: usize,
    ) -> impl Iterator<Item = LyricHit> + 'a {
        self.folded
            .lines()
            .zip(self.original.lines())
            .zip(self.times.iter())
            .filter(move |((line, _), _)| terms.iter().all(|&term| line.contains(term)))
            .take(limit)
            .map(|((_, text), &seconds)| LyricHit {
                text: text.to_owned(),
                seconds,
            })
    }
}

#[derive(Clone, Default)]
pub(crate) struct SearchIndex {
    songs: Arc<[Metadata]>,
    lyrics: Arc<OnceLock<Vec<SongLyrics>>>,
    // Snapshot edits separately so a pending scan cannot overwrite a save.
    edits: Arc<BTreeMap<usize, Arc<SongLyrics>>>,
}

impl SearchIndex {
    pub(crate) fn new(tracks: &[Track]) -> Self {
        let songs = tracks
            .iter()
            .map(|t| Metadata::new(&t.title, &t.artist, &t.album))
            .collect();
        let index = Self {
            songs,
            ..Self::default()
        };
        if !tracks.is_empty() {
            let files: Vec<_> = tracks
                .iter()
                .enumerate()
                .map(|(track, t)| Segment {
                    track,
                    cue: t.cue_start,
                    path: t.path.clone(),
                    start: t.cue_start.unwrap_or(0.0),
                    end: t.cue_end.or_else(|| {
                        (t.duration > 0.0).then(|| t.cue_start.unwrap_or(0.0) + t.duration)
                    }),
                })
                .collect();
            let target = Arc::downgrade(&index.lyrics);
            if std::thread::Builder::new()
                .name("forma-lyric-index".into())
                .spawn(move || {
                    // Rescans can quickly replace a partial catalog. Serialize disk
                    // work and release stale catalogs between files.
                    static WORKER: Mutex<()> = Mutex::new(());
                    let _guard = WORKER.lock().unwrap_or_else(|e| e.into_inner());
                    let result =
                        std::panic::catch_unwind(|| build(files, &target)).unwrap_or_default();
                    if let Some(live) = target.upgrade() {
                        let _ = live.set(result);
                    }
                })
                .is_err()
            {
                let _ = index.lyrics.set(Vec::new());
            }
        }
        index
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.songs.is_empty()
    }
    pub(crate) fn pending(&self) -> bool {
        !self.is_empty() && self.lyrics.get().is_none()
    }

    // The atlas uses virtualized rows. Return every matching track once,
    // independent of the command palette's result cap and lyric matches.
    pub(crate) fn atlas_matches(&self, query: &str) -> Vec<usize> {
        let terms: Vec<_> = query.split_whitespace().collect();
        if terms.is_empty() {
            return Vec::new();
        }
        let mut ranks: [Vec<usize>; 5] = std::array::from_fn(|_| Vec::new());
        for (index, song) in self.songs.iter().enumerate() {
            if let Some(rank) = song.rank(query, &terms) {
                ranks[rank].push(index);
            }
        }
        ranks.into_iter().flatten().collect()
    }

    pub(crate) fn update_lyrics(
        &mut self,
        track: usize,
        lyrics: Option<&LoadedLyrics>,
        offset_ms: i32,
    ) {
        if track < self.songs.len() {
            let edit = SongLyrics::from_copy(track, lyrics, offset_ms);
            Arc::make_mut(&mut self.edits).insert(track, Arc::new(edit));
        }
    }

    pub(crate) fn query(
        &self,
        query: &str,
        cancelled: &AtomicBool,
    ) -> (Vec<usize>, Vec<Option<LyricHit>>) {
        let terms: Vec<_> = query.split_whitespace().collect();
        if terms.is_empty() {
            return Default::default();
        }
        let mut ranks: [Vec<usize>; 5] = std::array::from_fn(|_| Vec::new());
        for (index, song) in self.songs.iter().enumerate() {
            if index % 128 == 0 && cancelled.load(Ordering::Relaxed) {
                return Default::default();
            }
            if let Some(rank) = song.rank(query, &terms)
                && ranks[rank].len() < SONG_LIMIT
            {
                ranks[rank].push(index);
                if ranks[0].len() == SONG_LIMIT {
                    break;
                }
            }
        }
        let mut songs: Vec<_> = ranks.into_iter().flatten().take(SONG_LIMIT).collect();
        let mut hits: Vec<_> = std::iter::repeat_with(|| None).take(songs.len()).collect();
        {
            let edited = self.edits.values().map(Arc::as_ref);
            let base = self
                .lyrics
                .get()
                .into_iter()
                .flatten()
                .filter(|s| !self.edits.contains_key(&s.track));
            let mut remaining = LYRIC_LIMIT;
            let longest = *terms.iter().max_by_key(|t| t.len()).unwrap();
            for song in edited.chain(base) {
                if cancelled.load(Ordering::Relaxed) {
                    return Default::default();
                }
                if !song.folded.contains(longest) {
                    continue;
                }
                for hit in song.matches(&terms, remaining.min(3)) {
                    songs.push(song.track);
                    hits.push(Some(hit));
                    remaining -= 1;
                }
                if remaining == 0 {
                    break;
                }
            }
        }
        (songs, hits)
    }
}

impl AppState {
    pub(crate) fn watch_lyric_index(&self, generation: u64, cx: &mut Context<Self>) {
        if !self.search_index.pending() {
            return;
        }
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let pending = this.update(cx, |state, cx| {
                    if !state.search_open || state.search_generation != generation {
                        return false;
                    }
                    if state.search_index.pending() {
                        return true;
                    }
                    state.refresh_local_search(cx);
                    false
                });
                if !matches!(pending, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }
}

struct Segment {
    track: usize,
    cue: Option<f64>,
    path: PathBuf,
    start: f64,
    end: Option<f64>,
}

impl Segment {
    fn relative(&self, time: f64, offset: f64) -> Option<f64> {
        if !time.is_finite() || time < self.start || self.end.is_some_and(|end| time >= end) {
            return None;
        }
        let relative = (time - self.start + offset).max(0.0);
        self.end
            .is_none_or(|end| relative < end - self.start)
            .then_some(relative)
    }
}

// One directory listing instead of probing each extension per track. If listing
// is unavailable or too large, fall back to individual probes.
fn sidecar_stems(dir: &Path) -> Option<HashSet<OsString>> {
    let mut stems = HashSet::new();
    for item in std::fs::read_dir(dir).ok()? {
        let path = item.ok()?.path();
        if let Some(ext) = path.extension().and_then(|s| s.to_str())
            && (ext.eq_ignore_ascii_case("txt")
                || forma_library::lyrics::SIDECARS
                    .iter()
                    .any(|e| ext.eq_ignore_ascii_case(e)))
        {
            let mut stem = path.file_stem()?.to_os_string();
            #[cfg(windows)]
            stem.make_ascii_lowercase();
            stems.insert(stem);
            if stems.len() > 32768 {
                return None;
            }
        }
    }
    Some(stems)
}

fn sidecar(path: &Path) -> Option<Sidecar> {
    read_sidecar(path, MAX_FILE).or_else(|| {
        forma_library::lyrics::read_text(&path.with_extension("txt"), MAX_FILE)
            .ok()
            .map(Sidecar::Plain)
    })
}

fn load_lines(path: &Path, stems: Option<&HashSet<OsString>>) -> Vec<(String, Option<f64>)> {
    if let (Some(stems), Some(stem)) = (stems, path.file_stem()) {
        #[cfg(windows)]
        let stem = stem.to_ascii_lowercase();
        if !stems.contains(std::ffi::OsStr::new(&stem)) {
            return Default::default();
        }
    }
    match sidecar(path) {
        Some(Sidecar::Timed(lyrics)) => searchable(&lyrics)
            .map(|(text, start)| (text.to_owned(), Some(start)))
            .collect(),
        Some(Sidecar::Plain(text)) => {
            // Plain TXT files remain searchable without invented timestamps.
            let parsed = folia_lyrics::parse_file("txt", &text, "");
            if parsed.lines.is_empty() {
                text.lines()
                    .take(2048)
                    .map(|s| (s.to_owned(), None))
                    .collect()
            } else {
                parsed
                    .lines
                    .into_iter()
                    .map(|l| (l.text, Some(l.start)))
                    .collect()
            }
        }
        None => vec![],
    }
}

fn build(mut files: Vec<Segment>, target: &Weak<OnceLock<Vec<SongLyrics>>>) -> Vec<SongLyrics> {
    if target.strong_count() == 0 {
        return vec![];
    }
    files.sort_unstable_by(|a, b| {
        a.path
            .parent()
            .cmp(&b.path.parent())
            .then_with(|| a.path.cmp(&b.path))
    });
    let may_have_prefs = std::env::var_os("APPDATA")
        .is_some_and(|root| PathBuf::from(root).join("forma-hifi/lyrics").is_dir());
    let mut directory = None;
    let mut stems = None;
    let mut result = Vec::new();
    let mut bytes = 0;
    for group in files.chunk_by(|a, b| a.path == b.path) {
        if target.strong_count() == 0 || bytes >= MAX_INDEX {
            break;
        }
        let path = &group[0].path;
        if directory != path.parent() {
            directory = path.parent();
            stems = directory.and_then(sidecar_stems);
        }
        let mut prefs = may_have_prefs
            .then(|| TrackKey::local(path).load().ok())
            .flatten()
            .unwrap_or_default();
        // Sidecars are on the disc clock, workshop copies on the track clock.
        let shared = OnceLock::new();
        for file in group {
            if target.strong_count() == 0 || bytes >= MAX_INDEX {
                break;
            }
            prefs.active_cue = file.cue;
            let offset_ms = prefs.source().offset_ms;
            if let Some(copy) = prefs.selected() {
                // User-selected lyrics are already on the subtrack clock.
                let song = SongLyrics::from_copy(file.track, Some(&copy.lyrics), offset_ms);
                bytes += song.index_size();
                result.push(song);
                continue;
            }
            let offset = f64::from(offset_ms) / 1000.;
            let lines = shared.get_or_init(|| load_lines(path, stems.as_ref()));
            let mut song = SongLyrics {
                track: file.track,
                original: String::new(),
                folded: String::new(),
                times: vec![],
            };
            for (text, start) in lines {
                match start {
                    Some(t) => {
                        if let Some(relative) = file.relative(*t, offset) {
                            song.push(text, Some(relative));
                        }
                    }
                    None if file.start == 0.0 => song.push(text, None),
                    None => {}
                }
            }
            if song.times.is_empty() {
                continue;
            }
            song.folded = song.original.to_lowercase();
            bytes += song.index_size();
            result.push(song);
        }
    }
    result.sort_unstable_by_key(|s| s.track);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_outranks_initials_and_permits_mixed_terms() {
        let index = SearchIndex {
            songs: vec![
                Metadata::new("爱我别走", "张震岳", "秘密基地"),
                Metadata::new("ZZY", "Another Artist", ""),
                Metadata::new("demo", "小明", "张震岳"),
            ]
            .into(),
            ..Default::default()
        };
        let run = |q| index.query(q, &AtomicBool::new(false)).0;
        assert_eq!(run("zzy"), [1, 0, 2]);
        assert_eq!(run("zhangzhenyue"), [0, 2]);
        assert_eq!(run("爱我 zzy"), [0]);
        assert_eq!(run("zhang zhen yue 秘密"), [0]);
        assert_eq!(run("张震岳"), [0, 2]);
        assert!(index.query("zzy", &AtomicBool::new(true)).0.is_empty());
    }

    #[test]
    fn atlas_tracks_are_ranked_uncapped_and_exclude_lyric_only_hits() {
        let mut songs: Vec<_> = (0..SONG_LIMIT + 3)
            .map(|_| Metadata::new("海风电车", "张震岳", "夏日"))
            .collect();
        let literal = songs.len();
        songs.push(Metadata::new("HFDC", "another artist", ""));
        songs.push(Metadata::new("unrelated", "", ""));
        let index = SearchIndex {
            songs: songs.into(),
            ..Default::default()
        };
        let mut lyrics = SongLyrics {
            track: literal + 1,
            original: String::new(),
            folded: "hfdc\n".into(),
            times: vec![],
        };
        lyrics.push("HFDC", Some(1.0));
        assert!(index.lyrics.set(vec![lyrics]).is_ok());
        assert_eq!(
            index.atlas_matches("hfdc"),
            [vec![literal], (0..literal).collect()].concat()
        );
        assert_eq!(
            index.atlas_matches("haifengdianche zzy 夏日").len(),
            literal
        );
        assert!(index.atlas_matches("   ").is_empty());
        assert!(
            index
                .query("hfdc", &AtomicBool::new(false))
                .0
                .contains(&(literal + 1))
        );
    }

    fn segment(track: usize, path: &Path, start: f64, end: f64) -> Segment {
        Segment {
            track,
            path: path.to_owned(),
            cue: Some(start),
            start,
            end: Some(end),
        }
    }

    fn index_files(files: Vec<Segment>) -> SearchIndex {
        let index = SearchIndex {
            songs: files
                .iter()
                .map(|_| Metadata::new("song", "", ""))
                .collect(),
            ..Default::default()
        };
        let lines = build(files, &Arc::downgrade(&index.lyrics));
        assert!(index.lyrics.set(lines).is_ok());
        index
    }

    #[test]
    fn cue_boundaries_keep_relative_times_and_original_case() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("record.flac");
        std::fs::write(path.with_extension("lrc"),"[00:12.00]Moon before\n[00:30.00]Moon at boundary\n[00:42.50]Moon again\n[01:00.00]Moon outside").unwrap();
        let second = segment(1, &path, 30., 60.);
        assert_eq!(second.relative(44., 0.5), Some(14.5));
        let index = index_files(vec![second, segment(0, &path, 0., 30.)]);
        let (tracks, hits) = index.query("moon", &AtomicBool::new(false));
        assert_eq!(tracks, [0, 1, 1]);
        let lines: Vec<_> = hits
            .iter()
            .flatten()
            .map(|h| (h.text.as_str(), h.seconds))
            .collect();
        assert_eq!(
            lines,
            [
                ("Moon before", Some(12.)),
                ("Moon at boundary", Some(0.)),
                ("Moon again", Some(12.5))
            ]
        );
    }

    #[test]
    fn saved_lyrics_replace_old_results_and_keep_cue_relative_timing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("record.flac");
        std::fs::write(path.with_extension("lrc"), "[00:05.00]old\n[00:45.00]old").unwrap();
        let mut index = index_files(vec![
            segment(0, &path, 0., 30.),
            segment(1, &path, 30., 60.),
        ]);
        let edit = crate::lyrics_page::from_parsed(folia_lyrics::parse_file(
            "lrc",
            "[00:03.00]corrected",
            "",
        ));
        let running = AtomicBool::new(false);
        index.update_lyrics(1, Some(&edit), 250);
        assert_eq!(index.query("old", &running).0, [0]);
        let (tracks, hits) = index.query("corrected", &running);
        assert_eq!(tracks, [1]);
        assert_eq!(hits[0].as_ref().unwrap().seconds, Some(3.25));
    }

    #[test]
    fn plain_text_has_no_synthetic_time_and_queries_never_reread_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("song.mp3");
        std::fs::write(path.with_extension("txt"), "蓝色的海\n白色的云").unwrap();
        let first = index_files(vec![segment(0, &path, 0., 60.)]);
        std::fs::write(path.with_extension("txt"), "另一个版本").unwrap();
        let second = index_files(vec![segment(0, &path, 0., 60.)]);
        let (tracks, hits) = first.query("蓝色", &AtomicBool::new(false));
        assert_eq!(tracks, [0]);
        assert_eq!(hits[0].as_ref().unwrap().seconds, None);
        assert!(
            first
                .query("蓝色 白色", &AtomicBool::new(false))
                .0
                .is_empty()
        );
        assert!(second.query("蓝色", &AtomicBool::new(false)).0.is_empty());
        assert_eq!(second.query("版本", &AtomicBool::new(false)).0, [0]);
    }

    #[test]
    fn oversized_sidecars_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("song.mp3");
        File::create(path.with_extension("txt"))
            .unwrap()
            .set_len(MAX_FILE + 1)
            .unwrap();
        assert!(sidecar(&path).is_none());
    }
}
