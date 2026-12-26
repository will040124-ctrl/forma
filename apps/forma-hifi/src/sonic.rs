//! Shared, local-only audio summaries for the atlas, radio and scene picker.
mod cache;
mod features;
mod classifier;
use crate::state::AppState;
pub(crate) use features::Profile;
use gpui::Context;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Clone)]
struct Source {
    path: PathBuf,
    start: f64,
    seconds: f64,
}

impl From<&forma_library::Track> for Source {
    fn from(track: &forma_library::Track) -> Self {
        Self {
            path: track.path.clone(),
            start: track.cue_start.unwrap_or_default(),
            seconds: track.duration,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Neighbor {
    pub index: usize,
    pub score: f32,
    pub reason: &'static str,
}

struct Job {
    index: usize,
    stop: Arc<AtomicBool>,
}

#[derive(Default)]
pub(crate) struct Index {
    profiles: HashMap<usize, Profile>,
    ready: Vec<usize>,
    queue: VecDeque<usize>,
    failed: HashSet<usize>,
    running: Option<Job>,
    paused: bool,
    revision: u64,
    catalog_stop: Arc<AtomicBool>,
    urgent: Option<usize>,
    played: Option<(u64, usize)>,
    map_cursor: usize,
    styles: classifier::Catalog,
}

impl Drop for Index {
    fn drop(&mut self) {
        self.catalog_stop.store(true, Ordering::Relaxed);
        self.cancel();
    }
}
impl Index {
    pub(crate) fn profile(&self, i: usize) -> Option<Profile> {
        self.profiles.get(&i).copied()
    }
    pub(crate) fn indices(&self) -> &[usize] {
        &self.ready
    }
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }
    pub(crate) fn busy(&self) -> bool {
        self.running.is_some()
    }
    pub(crate) fn paused(&self) -> bool {
        self.paused
    }
    pub(crate) fn pending(&self) -> usize {
        self.queue.len() + usize::from(self.busy())
    }
    pub(crate) fn is_failed(&self, i: usize) -> bool {
        self.failed.contains(&i)
    }
    pub(crate) fn failed(&self) -> usize {
        self.failed.len()
    }
    pub(crate) fn unseen(&self, i: usize) -> bool {
        !self.profiles.contains_key(&i)
            && !self.failed.contains(&i)
            && !self.queue.contains(&i)
            && self.running.as_ref().is_none_or(|j| j.index != i)
    }
    pub(crate) fn insert_profile(&mut self, i: usize, p: Profile) {
        self.failed.remove(&i);
        if self.profiles.insert(i, p).is_none() {
            self.ready.push(i);
        }
        self.revision = self.revision.wrapping_add(1);
    }
    pub(crate) fn neighbors(&self, seed: usize, limit: usize) -> Vec<Neighbor> {
        let Some(p) = self.profile(seed) else {
            return Vec::new();
        };
        if limit == 0 {
            return Vec::new();
        }
        let mut out: Vec<_> = self
            .profiles
            .iter()
            .filter_map(|(&i, &other)| {
                (i != seed).then(|| Neighbor {
                    index: i,
                    score: p.similarity(other),
                    reason: p.reason(other),
                })
            })
            .collect();
        let rank =
            |a: &Neighbor, b: &Neighbor| b.score.total_cmp(&a.score).then(a.index.cmp(&b.index));
        if out.len() > limit {
            out.select_nth_unstable_by(limit, rank);
            out.truncate(limit);
        }
        out.sort_unstable_by(rank);
        out
    }
    fn cancel(&mut self) -> Option<usize> {
        let job = self.running.take()?;
        job.stop.store(true, Ordering::Relaxed);
        Some(job.index)
    }
    fn enqueue(&mut self, i: usize) {
        if self.queue.len() < 256
            && !self.profiles.contains_key(&i)
            && self.running.as_ref().is_none_or(|j| j.index != i)
            && !self.queue.contains(&i)
        {
            self.failed.remove(&i);
            self.queue.push_back(i);
        }
    }
    // The director can promote a queued job, even when discovery is paused.
    fn prioritize(&mut self, index: usize) {
        let replaced = self.urgent.replace(index);
        if self.running.as_ref().is_some_and(|j| j.index != index)
            && let Some(i) = self.cancel()
            && replaced != Some(i)
            && !self.profiles.contains_key(&i)
        {
            self.queue.push_front(i);
        }
        self.queue.retain(|i| *i != index);
    }
    fn next(&mut self) -> Option<(usize, bool, Arc<AtomicBool>)> {
        if self.running.is_some() {
            return None;
        }
        let full = self.urgent.is_some();
        let index = if let Some(i) = self.urgent {
            i
        } else {
            if self.paused {
                return None;
            }
            loop {
                let i = self.queue.pop_front()?;
                if !self.profiles.contains_key(&i) {
                    break i;
                }
            }
        };
        let stop = Arc::new(AtomicBool::new(false));
        self.running = Some(Job {
            index,
            stop: stop.clone(),
        });
        Some((index, full, stop))
    }
    fn active(&self, stop: &Arc<AtomicBool>) -> bool {
        self.running
            .as_ref()
            .is_some_and(|job| Arc::ptr_eq(&job.stop, stop))
    }
}

impl AppState {
    pub(crate) fn reset_sonic_catalog(&mut self) {
        let paused = self.sonic.paused;
        let revision = self.sonic.revision.wrapping_add(1);
        self.sonic = Index::default();
        self.sonic.paused = paused;
        self.sonic.revision = revision;
        self.atlas.reset_library();
        // A running job addresses the old index, not necessarily the same CUE slice.
        if self.analysis.ready.is_none() {
            self.analysis = Default::default();
        }
    }

    pub(crate) fn warm_sonic_catalog(&mut self, cx: &mut Context<Self>) {
        let Some(root) = cache::root() else { return };
        let dir = root.join("sonic-v1");
        let token = self.sonic.catalog_stop.clone();
        let cancel = token.clone();
        let sources: Vec<_> = self.tracks.iter().map(Source::from).collect();
        let task = cx.background_executor().spawn(async move {
            // Check only summaries already present. Never decode a library on import.
            let mut found = Vec::new();
            // Listing the cache once avoids a failed open per unplayed track
            // on very large collections.
            let mut saved: HashSet<_> = std::fs::read_dir(&dir)
                .into_iter()
                .flatten()
                .flatten()
                .take_while(|_| !cancel.load(Ordering::Relaxed))
                .map(|item| item.file_name())
                .collect();
            if !saved.is_empty() {
                for (i, source) in sources.into_iter().enumerate() {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let path = source.file(&dir);
                    if path.file_name().is_some_and(|name| saved.remove(name))
                        && let Some(profile) = source.load_path(&path)
                    {
                        found.push((i, profile));
                    }
                    if saved.is_empty() {
                        break;
                    }
                }
            }
            found
        });
        cx.spawn(async move |weak, cx| {
            let found = task.await;
            if found.is_empty() {
                return;
            }
            let _ = weak.update(cx, |s, cx| {
                if !Arc::ptr_eq(&token, &s.sonic.catalog_stop) {
                    return;
                }
                for (i, p) in found {
                    if s.sonic.profile(i).is_none() {
                        s.sonic.insert_profile(i, p);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn prepare_atlas(&mut self, cx: &mut Context<Self>) {
        self.classify_library(cx);
        let stats = self.listening_stats();
        let mut recent: Vec<_> = stats
            .iter()
            .enumerate()
            .filter(|(_, s)| s.last > 0)
            .map(|(i, s)| (std::cmp::Reverse(s.last), i))
            .collect();
        recent.sort_unstable();
        let total = self.tracks.len();
        let mut songs = Vec::new();
        let seed = self.selected.filter(|i| *i < total);
        // Sample across the library, rather than drawing just the first album.
        let candidates = seed
            .into_iter()
            .chain(recent.iter().take(12).map(|v| v.1))
            .chain((0..total.min(24)).map(|i| i * total / total.min(24)))
            .chain(0..total);
        for i in candidates {
            if songs.len() + self.sonic.ready.len() >= 24 && Some(i) != seed {
                break;
            }
            if self.sonic.unseen(i) && !songs.contains(&i) {
                songs.push(i);
            }
        }
        self.analyze_tracks(&songs, cx);
    }
    pub(crate) fn analyze_tracks(&mut self, indices: &[usize], cx: &mut Context<Self>) {
        for &i in indices.iter().take(64) {
            if i < self.tracks.len() {
                self.sonic.enqueue(i);
            }
        }
        self.process_sonic(cx);
        cx.notify();
    }
    pub(crate) fn set_analysis_paused(&mut self, paused: bool, cx: &mut Context<Self>) {
        self.sonic.paused = paused;
        if paused { self.sonic.stop_classifier(); } else { self.classify_library(cx); }
        if paused
            && self.sonic.urgent.is_none()
            && let Some(i) = self.sonic.cancel()
        {
            self.sonic.queue.push_front(i);
        }
        self.process_sonic(cx);
        cx.notify();
    }
    pub(crate) fn index_playing(&mut self, cx: &mut Context<Self>) {
        let Some(index) = self.selected else { return };
        let key = (self.playback_generation, index);
        if self.sonic.played == Some(key)
            || self.now_online.is_some()
            || self.pending_online.is_some()
            || !self.snap.playing
            || !self.snapshot_matches_track(&self.snap)
        {
            return;
        }
        self.sonic.played = Some(key);
        if self.sonic.queue.len() < 256 && self.sonic.unseen(index) {
            self.sonic.queue.push_front(index);
            self.process_sonic(cx);
        }
    }
    pub(crate) fn request_rhythm(&mut self, index: usize, cx: &mut Context<Self>) {
        self.sonic.prioritize(index);
        self.process_sonic(cx);
    }
    fn process_sonic(&mut self, cx: &mut Context<Self>) {
        // Continue with one recording at a time only while the full map
        // is open. An explicit selection or lyric request jumps ahead.
        if self.atlas.local_visible() && !self.sonic.busy() && !self.sonic.paused()
            && self.sonic.queue.is_empty() && self.sonic.urgent.is_none() {
            while self.sonic.map_cursor < self.tracks.len() {
                let i = self.sonic.map_cursor;
                self.sonic.map_cursor += 1;
                if self.sonic.unseen(i) {
                    self.sonic.enqueue(i);
                    break;
                }
            }
        }
        let Some((index, full, stop)) = self.sonic.next() else {
            return;
        };
        let source = Source::from(&self.tracks[index]);
        let token = stop.clone();
        let task = cx
            .background_executor()
            .spawn(async move { source.analyze(cache::root().as_deref(), full, &stop) });
        cx.spawn(async move |weak, cx| {
            let (profile, map) = task.await;
            let _ = weak.update(cx, |s, cx| {
                if !s.sonic.active(&token) {
                    return;
                }
                s.sonic.running = None;
                if let Some(p) = profile {
                    let replacing = s.sonic.profile(index).is_some();
                    s.sonic.insert_profile(index, p);
                    if replacing {
                        s.atlas_profile_changed(index);
                    }
                } else if s.sonic.profile(index).is_none() {
                    s.sonic.failed.insert(index);
                    s.sonic.revision = s.sonic.revision.wrapping_add(1);
                }
                if s.sonic.urgent == Some(index) {
                    // A summary-only cache hit promoted in flight still needs its detail.
                    if full || map.is_some() || profile.is_none() {
                        s.sonic.urgent = None;
                        if let Some(map) = map {
                            s.accept_rhythm(index, Arc::new(map), cx);
                        }
                    }
                }
                s.process_sonic(cx);
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbors_mark_identical_audio_and_break_ties_by_index() {
        let mut index = Index::default();
        let seed = Profile {
            energy: 0.65,
            recording: 42,
            ..Default::default()
        };
        for i in [8, 7, 4, 3, 6, 5] {
            let recording = if i == 4 || i == 6 { 42 } else { 0 };
            index.insert_profile(i, Profile { recording, ..seed });
        }
        let list = index.neighbors(4, 3);
        assert_eq!(list.iter().map(|n| n.index).collect::<Vec<_>>(), [3, 5, 6]);
        assert_eq!(list[2].reason, "录音一致");
        assert!(
            list.iter()
                .all(|n| n.score.is_finite() && !n.reason.is_empty())
        );
        assert!(index.neighbors(4, 0).is_empty());
        assert!(index.neighbors(99, 3).is_empty());
    }

    #[test]
    fn soundtrack_promotes_current_work_and_rejects_stale_results() {
        let mut index = Index::default();
        index.enqueue(7);
        index.enqueue(7);
        index.enqueue(8);
        assert_eq!(index.pending(), 2);
        let (_, full, token) = index.next().unwrap();
        assert!(!full);
        index.prioritize(7);
        assert!(index.next().is_none());
        assert!(index.active(&token));
        index.prioritize(8);
        assert!(token.load(Ordering::Relaxed));
        assert!(!index.active(&token));
        let (i, full, fresh) = index.next().unwrap();
        assert_eq!(i, 8);
        assert!(full && index.active(&fresh));
        assert_eq!(index.pending(), 1);
        drop(index);
        assert!(fresh.load(Ordering::Relaxed));
    }

    #[test]
    fn paused_discovery_yields_to_rhythm_and_failed_tracks_require_retry() {
        let mut index = Index::default();
        index.enqueue(5);
        let (_, _, token) = index.next().unwrap();
        index.prioritize(7);
        assert!(!index.active(&token));
        index.paused = true;
        let (i, full, _) = index.next().unwrap();
        assert_eq!(i, 7);
        assert!(full);
        index.cancel();
        index.urgent = None;
        assert!(index.next().is_none());
        index.paused = false;
        assert_eq!(index.next().unwrap().0, 5);
        index.cancel();
        index.failed.insert(5);
        assert!(!index.unseen(5));
        index.enqueue(5);
        assert_eq!(index.failed(), 0);
        assert_eq!(index.next().unwrap().0, 5);
    }
}
