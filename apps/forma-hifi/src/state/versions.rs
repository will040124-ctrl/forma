//! Non-destructive comparison of two library editions. Dedupe only nominates
//! possible matches. Routing ordinary plays requires explicit confirmation.
use super::*;
use book::{Book, Key, Relation};
use forma_library::Track;
use measurement::{Levels, WindowPair};
use std::path::Path;

mod book;
mod measurement;
#[cfg(test)]
mod tests;
mod view;

const MAX_OFFSET: i32 = 60_000;

#[derive(Default)]
pub(super) struct Versions {
    open: bool,
    book: Book,
    file: Option<PathBuf>,
    read_error: bool,
    write_error: bool,
    group: Option<usize>,
    chosen: [Option<Key>; 2],
    start: f64,
    dragging: Rc<Cell<bool>>,
    length: usize,
    active: Option<(u64, usize)>,
    measuring: Option<Arc<AtomicBool>>,
    levels: Option<Levels>,
    error: Option<&'static str>,
    scroll: gpui::UniformListScrollHandle,
    search: Option<Entity<SearchInput>>,
    filter_task: Option<gpui::Task<()>>,
    filtered: Option<Vec<usize>>,
}

const LENGTHS: [f64; 3] = [5., 12., 30.];

impl Versions {
    pub(super) fn load() -> Self {
        let file = app_profile_dir().map(|dir| dir.join("versions-v1.json"));
        let result = file.as_deref().map(Book::read).transpose();
        Self {
            file,
            read_error: result.is_err(),
            book: result.ok().flatten().unwrap_or_default(),
            length: 1,
            ..Default::default()
        }
    }

    fn save(&mut self) {
        if self.read_error {
            return;
        }
        if let Some(path) = &self.file {
            self.write_error = self.book.save(path).is_err();
        }
    }

    fn pair(&self) -> Option<[Key; 2]> {
        Some([self.chosen[0].clone()?, self.chosen[1].clone()?])
    }

    fn clear_measurement(&mut self) {
        if let Some(cancel) = self.measuring.take() {
            cancel.store(true, AtomicOrdering::Relaxed);
        }
        self.error = None;
        self.levels = None;
    }
}

impl AppState {
    pub(crate) fn versions_open(&self) -> bool {
        self.versions.open
    }

    pub(crate) fn open_versions(&mut self, cx: &mut Context<Self>) {
        if self.versions.open {
            return;
        }
        self.refresh_duplicates(cx);
        self.versions.search = None;
        self.versions.filtered = None;
        let selected = self.selected.and_then(|i| {
            self.library_mgr
                .duplicates
                .iter()
                .position(|g| g.items.iter().any(|v| v.track_index == i))
        });
        self.versions.open = true;
        if self.version_indices().is_some() {
            self.versions.group = self.library_mgr.duplicates.iter().position(|g| {
                self.versions
                    .chosen
                    .iter()
                    .flatten()
                    .all(|k| g.items.iter().any(|t| Some(t.track_index) == k.index(self)))
            });
        } else if self.library_mgr.duplicates.is_empty() {
            self.versions.group = None;
            self.versions.chosen = [
                self.current_track()
                    .or_else(|| self.tracks.first())
                    .map(Key::of),
                None,
            ];
        } else {
            self.open_version_group(selected.unwrap_or(0), cx);
        }
        cx.notify();
    }

    pub(crate) fn open_version_group(&mut self, group: usize, cx: &mut Context<Self>) {
        let Some(g) = self.library_mgr.duplicates.get(group) else {
            return;
        };
        let mut items = g
            .items
            .iter()
            .filter_map(|v| self.tracks.get(v.track_index).map(Key::of));
        let choices = [items.next(), items.next()];
        self.reset_comparison(cx);
        self.versions.open = true;
        self.versions.group = Some(group);
        self.versions.chosen = choices;
        self.versions.scroll = gpui::UniformListScrollHandle::new();
        self.versions.start = 0.;
        cx.notify();
    }

    pub(crate) fn close_versions(&mut self, cx: &mut Context<Self>) {
        self.reset_comparison(cx);
        self.versions.open = false;
        self.versions.search = None;
        self.versions.filter_task = None;
        self.versions.filtered = None;
        cx.notify();
    }

    pub(crate) fn relink_versions(&mut self, old: &Path, new: &Path) {
        if old == new {
            return;
        }
        if self.versions.book.relink(old, new) {
            self.versions.save();
        }
        for source in self.versions.chosen.iter_mut().flatten() {
            if source.path == old {
                source.path = new.to_path_buf();
            }
        }
        self.versions.clear_measurement();
    }

    pub(super) fn distinct_local_recordings(&self, a: usize, b: usize) -> bool {
        let (a, b) = (&self.tracks[a], &self.tracks[b]);
        // Different cuts of a single CUE image can share all the tags.
        (a.path == b.path && a.cue_start != b.cue_start)
            || self.versions.book.relation(&[Key::of(a), Key::of(b)]) == Relation::Different
    }

    pub(super) fn preferred_local_edition(&self, i: usize) -> bool {
        let key = Key::of(&self.tracks[i]);
        self.versions.book.suggested(&key) == Some(&key)
    }

    pub(super) fn preferred_version(&self, i: usize) -> usize {
        self.tracks
            .get(i)
            .and_then(|t| self.versions.book.suggested(&Key::of(t)))
            .filter(|k| k.path.is_file())
            .and_then(|k| k.index(self))
            .unwrap_or(i)
    }

    fn choose_side(&mut self, side: usize, i: usize, cx: &mut Context<Self>) {
        let Some(source) = self.tracks.get(i).map(Key::of) else {
            return;
        };
        if self.versions.chosen[side].as_ref() == Some(&source) {
            return;
        }
        self.reset_comparison(cx);
        if self.versions.chosen[1 - side].as_ref() == Some(&source) {
            self.versions.chosen.swap(0, 1);
        } else {
            self.versions.chosen[side] = Some(source);
        }
        self.versions.start = 0.;
        cx.notify();
    }

    fn version_indices(&self) -> Option<[usize; 2]> {
        let pair = self.versions.pair()?;
        let ids = [pair[0].index(self)?, pair[1].index(self)?];
        (ids[0] != ids[1]).then_some(ids)
    }

    fn version_window(&self) -> Option<WindowPair> {
        let v = &self.versions;
        let ids = self.version_indices()?;
        let durations = ids.map(|i| self.tracks[i].duration);
        WindowPair::new(
            durations,
            v.start,
            v.book.offset(&v.pair()?),
            LENGTHS[v.length],
        )
    }

    fn active_side(&self) -> Option<usize> {
        let (generation, side) = self.versions.active?;
        (generation == self.playback_generation && self.listening.b.is_some()).then_some(side)
    }

    // Leaving a preview must never resume a louder unprocessed track.
    fn pause_comparison(&mut self, cx: &mut Context<Self>) {
        if self.active_side().is_some() {
            // A switch can still be waiting on the decoder. Queue a paused
            // load unconditionally so a late play cannot revive this loop.
            let snap = self.engine.snapshot();
            if let Some(t) = self.current_track() {
                let position = if self.snapshot_matches_track(&snap) && snap.section_pass.is_some()
                {
                    snap.position
                } else {
                    self.listening.a.unwrap_or(0.)
                };
                self.engine.command(Command::LoadRangePaused {
                    path: t.path.clone(),
                    start: t.cue_start.unwrap_or_default(),
                    end: t.cue_end,
                    position,
                });
            } else {
                self.engine.command(Command::Stop);
            }
            self.listening.reset_marks();
            self.refresh_playback_successor();
            cx.notify();
        }
        self.versions.active = None;
    }

    fn reset_comparison(&mut self, cx: &mut Context<Self>) {
        self.pause_comparison(cx);
        self.versions.clear_measurement();
    }

    fn adjust_comparison(&mut self, change: Adjustment, cx: &mut Context<Self>) {
        let Some(keys) = self.versions.pair() else {
            return;
        };
        let offset = self.versions.book.offset(&keys);
        let start = self.version_window().map_or(0., |w| w.begins[0]);
        // Dragging previews a start time without opening many decoders.
        let side = self
            .active_side()
            .filter(|_| !matches!(change, Adjustment::Scrub(_)) && self.engine.snapshot().playing);
        let matching = self.versions.levels.is_some() || self.versions.measuring.is_some();
        match change {
            Adjustment::Offset(delta) => {
                self.versions
                    .book
                    .set_offset(&keys, delta.map_or(0, |d| offset + d));
                self.versions.save();
            }
            Adjustment::Move(delta) => self.versions.start = (start + delta).max(0.),
            Adjustment::Scrub(at) => self.versions.start = at.max(0.),
            Adjustment::Here => {
                let snap = self.engine.snapshot();
                if !self.snapshot_matches_track(&snap) {
                    return;
                }
                let Some(idx) = self
                    .version_indices()
                    .and_then(|ids| ids.iter().position(|i| Some(*i) == self.selected))
                else {
                    return;
                };
                self.versions.start =
                    (snap.position - if idx == 1 { offset as f64 / 1000. } else { 0. }).max(0.);
            }
            Adjustment::Length(i) => self.versions.length = i,
        }
        self.versions.clear_measurement();
        if let Some(w) = self.version_window() {
            self.versions.start = w.begins[0];
        }
        if matching || self.version_window().is_none() {
            self.pause_comparison(cx);
            if matching {
                self.measure_versions(cx);
            }
        } else if let Some(side) = side {
            self.audition_side(side, cx);
        } else {
            self.pause_comparison(cx);
        }
        cx.notify();
    }

    fn measure_versions(&mut self, cx: &mut Context<Self>) {
        let (Some(pair), Some(keys)) = (self.version_window(), self.versions.pair()) else {
            return;
        };
        self.reset_comparison(cx);
        let cancel = Arc::new(AtomicBool::new(false));
        let token = cancel.clone();
        self.versions.measuring = Some(cancel.clone());
        cx.spawn(async move |weak, cx| {
            // Coalesce slider and alignment changes before opening the files.
            cx.background_executor()
                .timer(Duration::from_millis(160))
                .await;
            if cancel.load(AtomicOrdering::Relaxed) {
                return;
            }
            let measured = cx
                .background_executor()
                .spawn(async move { measurement::measure(keys, pair, &cancel) })
                .await;
            let _ = weak.update(cx, |s, cx| {
                if !s
                    .versions
                    .measuring
                    .as_ref()
                    .is_some_and(|v| Arc::ptr_eq(v, &token))
                {
                    return;
                }
                s.versions.measuring = None;
                match measured {
                    Ok(levels) => s.versions.levels = Some(levels),
                    Err(msg) => s.versions.error = Some(msg),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn audition_side(&mut self, side: usize, cx: &mut Context<Self>) {
        if self.versions.measuring.is_some() {
            return;
        }
        if matches!(
            self.listening.stop,
            Some(listening_tools::StopAt::Track | listening_tools::StopAt::Album)
        ) {
            self.versions.error = Some(crate::i18n::text("请先取消播完停止，再循环试听", "Turn off the sleep timer before looping."));
            cx.notify();
            return;
        }
        let (Some(ids), Some(w)) = (self.version_indices(), self.version_window()) else {
            return;
        };
        let i = ids[side];
        if !self.tracks[i].path.is_file() {
            self.versions.error = Some(crate::i18n::text("找不到文件，请先修复路径", "File missing. Repair the path first."));
            cx.notify();
            return;
        }
        if self.selected != Some(i) || self.now_online.is_some() || self.pending_online.is_some() {
            if self.active_side().is_none() {
                self.materialize_tail();
                self.remember_departure();
            }
            self.select_local_track(i, cx);
        }
        let t = &self.tracks[i];
        let path = t.path.clone();
        let start = t.cue_start.unwrap_or_default();
        let end = t.cue_end;
        let a = w.begins[side];
        let b = a + w.duration;
        self.transport_wake.notify_one();
        self.advance_guard = true;
        self.local_requested_at = Some(Instant::now());
        self.engine
            .command(Command::SetTrackReplayGain(t.replay_gain()));
        let cmd = match self.versions.levels {
            None => Command::PlaySection {
                path,
                start,
                end,
                a,
                b,
                passes: 0,
            },
            Some(levels) => Command::CompareSection {
                path,
                start,
                end,
                a,
                b,
                gain_db: levels.db[side],
            },
        };
        self.listening.reset_marks();
        self.listening.a = Some(a);
        self.listening.b = Some(b);
        self.seek_intent = None;
        self.lyric_browse = None;
        self.full_seek_preview.set(None);
        self.playhead.jump_to(a as f32);
        self.engine.command(cmd);
        self.versions.active = Some((self.playback_generation, side));
        self.versions.error = None;
        self.refresh_playback_successor();
        cx.notify();
    }
}

enum Adjustment {
    Offset(Option<i32>),
    Move(f64),
    Scrub(f64),
    Here,
    Length(usize),
}
