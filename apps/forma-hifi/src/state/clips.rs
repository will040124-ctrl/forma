//! Local passages save CUE-relative boundaries and optional staging, without
//! changing the recording, lyric sources, or the user's saved song settings.
use super::*;
use crate::lyrics_page::LoadedLyrics;
use forma_library::Track;
use forma_ui::TextInput;
use listening_tools::StopAt;
use store::{Clip, Collection, Source};
use track_visual::SavedScene;

mod store;
#[cfg(all(test, windows))]
mod tests;
mod view;
mod wave;

const MIN_SPAN: f64 = 0.25;

fn stamp(t: f64) -> String {
    let n = (t * 100.).round() as u64;
    format!("{:02}:{:02}.{:02}", n / 6000, n / 100 % 60, n % 100)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Delete,
    Relink,
}

#[derive(Clone, Copy)]
enum Listen {
    Start,
    Lead,
    Loop,
}

struct Draft {
    source: Source,
    editing: Option<usize>,
    a: f64,
    b: f64,
    name: Entity<TextInput>,
    note: Entity<TextInput>,
    scene: Option<SavedScene>,
    first_line: Option<usize>,
    markers: Vec<(usize, f64, f64)>,
    scroll: gpui::UniformListScrollHandle,
    show_text: bool,
    wave: wave::Wave,
}

impl Draft {
    fn set_range(&mut self, a: f64, b: f64) {
        let end = self.source.duration;
        self.a = a.min(b).clamp(0., end - MIN_SPAN);
        self.b = a.max(b).clamp((self.a + MIN_SPAN).min(end), end);
        self.first_line = None;
    }
    fn move_edge(&mut self, right: bool, t: f64) {
        if right {
            self.b = t.clamp(
                (self.a + MIN_SPAN).min(self.source.duration),
                self.source.duration,
            );
        } else {
            self.a = t.clamp(0., (self.b - MIN_SPAN).max(0.));
        }
        self.first_line = None;
    }
    fn pick_line(&mut self, lyrics: &LoadedLyrics, row: usize, offset: f64) {
        let anchor = self.first_line.take();
        let Some((a, b)) = line_range(lyrics, anchor.unwrap_or(row), row, offset) else {
            return;
        };
        self.set_range(a, b);
        // A single click selects one line. A second click extends either way.
        if anchor.is_none() {
            self.first_line = Some(row);
        }
    }
    fn snapshot(&self, cx: &Context<AppState>) -> Clip {
        let name = self.name.read(cx).value().trim();
        let note = self.note.read(cx).value().trim();
        let title = if name.is_empty() {
            format!("{} · {}", self.source.title, stamp(self.a))
        } else {
            name.to_owned()
        };
        Clip {
            source: self.source.clone(),
            a: self.a,
            b: self.b,
            name: title,
            note: note.into(),
            scene: self.scene.clone(),
            envelope: self.wave.envelope(),
        }
    }
}

fn line_range(lyrics: &LoadedLyrics, from: usize, to: usize, offset: f64) -> Option<(f64, f64)> {
    let first = lyrics.lines.get(from.min(to))?;
    let last = lyrics.lines.get(from.max(to))?;
    let a = first.start + offset;
    let b = last.end.max(last.start + MIN_SPAN) + offset;
    (a.is_finite() && b.is_finite()).then_some((a, b))
}

pub(crate) struct Clips {
    db: Collection,
    draft: Option<Draft>,
    selected: usize,
    library: bool,
    pending: Option<Action>,
    active_scene: Option<(u64, SavedScene)>,
    list: gpui::UniformListScrollHandle,
    status: Option<String>,
}

impl Default for Clips {
    fn default() -> Self {
        Self {
            db: Collection::open(app_profile_dir().map(|d| d.join("clips-v1.json"))),
            draft: None,
            selected: 0,
            library: false,
            pending: None,
            active_scene: None,
            list: Default::default(),
            status: None,
        }
    }
}

impl Clips {
    pub(super) fn relink_file(&mut self, old: &std::path::Path, candidates: &[&Track]) -> Result<(), String> {
        if self.db.read_failed { return Err(crate::i18n::text("无法读取片段收藏，请先检查收藏文件", "Can’t read saved clips. Check the collection file.").into()); }
        if !self.db.items.iter().any(|clip| maintenance::same_path(&clip.source.path, old)) {
            return Ok(());
        }
        let mut items = self.db.items.clone();
        for clip in &mut items {
            if !maintenance::same_path(&clip.source.path, old) { continue; }
            let Some(track) = candidates.iter().copied().find(|track|
                cue_matches(track.cue_start, clip.source.cue_start)
                    && cue_matches(track.cue_end, clip.source.cue_end)
                    && clip.b <= track.duration) else {
                return Err(crate::ui_format!("片段「{}」与新文件的分段或时长不符", "“{}” has different cue points or duration in the new file.", clip.name));
            };
            clip.source = Source::read(track).map_err(|e| e.to_string())?;
        }
        self.db.commit(items).map_err(|e| e.to_string())?;
        if self.draft.as_ref().is_some_and(|d| maintenance::same_path(&d.source.path, old)) {
            self.draft = None;
        }
        self.pending = None;
        Ok(())
    }

    fn reveal_marker(&mut self, index: usize) {
        self.select(index);
        self.library = true;
        self.list
            .scroll_to_item_strict(index, gpui::ScrollStrategy::Center);
    }
    pub(crate) fn scene_for(&self, generation: u64) -> Option<&SavedScene> {
        self.active_scene
            .as_ref()
            .filter(|s| s.0 == generation)
            .map(|s| &s.1)
    }
    pub(crate) fn preview_scene(&mut self, generation: u64, scene: SavedScene) {
        self.active_scene = Some((generation, scene));
    }
    pub(crate) fn clear_scene(&mut self) -> bool {
        self.active_scene.take().is_some()
    }
    fn select(&mut self, index: usize) {
        self.selected = index;
        self.pending = None;
        self.status = None;
    }
}

impl AppState {
    pub(crate) fn begin_clips(&mut self, cx: &mut Context<Self>) {
        self.clips.pending = None;
        self.clips.status = None;
        self.clips.draft = None;
        self.new_clip_draft(None, cx);
        self.clips.library = self.clips.draft.is_none();
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn preview_clip_lines(&mut self) {
        let lyrics = self.lyric.as_ref().unwrap().lyrics.clone();
        let offset = -self.lyric_time_for_position(0.);
        let draft = self.clips.draft.as_mut().unwrap();
        draft.show_text = true;
        assert!(lyrics.lines.len() > 2);
        draft.pick_line(&lyrics, 1, offset);
        draft.pick_line(&lyrics, 2, offset);
        draft
            .scroll
            .scroll_to_item_strict(1, gpui::ScrollStrategy::Center);
        assert!(draft.b > draft.a);
    }

    #[cfg(test)]
    pub(crate) fn preview_clip(&mut self, cx: &mut Context<Self>) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preview.json");
        self.clips.db = Collection::open(Some(path.clone()));
        let scene = self.live_scene();
        let draft = self
            .clips
            .draft
            .as_mut()
            .expect("select a local recording before begin_clips");
        draft
            .name
            .update(cx, |input, cx| input.set_value("第二遍副歌", cx));
        draft
            .note
            .update(cx, |input, cx| input.set_value("重听这段旋律", cx));
        draft.scene = Some(scene);
        draft.set_range(draft.source.duration * 0.44, draft.source.duration * 0.62);
        self.save_clip(cx);
        self.clips.db = Collection::open(Some(path));
        assert!(self.clips.library && self.clip_hits("第二遍副歌").len() == 1);
    }

    pub(crate) fn clip_hits(&self, query: &str) -> Vec<(usize, String, String)> {
        let q = query.trim().to_lowercase();
        self.clips
            .db
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.matches(&q))
            .take(32)
            .map(|(i, item)| (i, item.name.clone(), item.summary()))
            .collect()
    }

    pub(crate) fn play_clip(&mut self, index: usize, cx: &mut Context<Self>) {
        self.listen_saved(index, Listen::Start, cx);
    }

    fn local_source(&self) -> Option<Source> {
        if self.pending_online.is_some() || self.now_online.is_some() {
            return None;
        }
        Source::read(self.current_track()?).ok()
    }

    fn live_scene(&self) -> SavedScene {
        let mut scene = SavedScene::new(
            self.lyric_style,
            self.stage_backdrop_mode,
            self.stage_song_id(),
        );
        if self.track_visual.pinned() {
            scene.performance = self.track_visual.active();
        }
        scene
    }

    fn new_clip_draft(&mut self, editing: Option<usize>, cx: &mut Context<Self>) {
        let Some(source) = self.local_source() else {
            self.clips.status = Some(crate::i18n::text("请先播放一首可定位的本地歌曲", "Play a local track that supports seeking.").into());
            return;
        };
        self.draft_for_source(source, editing, cx);
    }

    // Editing another song should be silent. Its waveform remains available,
    // while timed lines are only shown after an explicit audition.
    fn draft_for_source(&mut self, source: Source, editing: Option<usize>, cx: &mut Context<Self>) {
        let palette = self.palette();
        let mut field = |id: &'static str, hint: &'static str, value: &str| {
            cx.new(|cx| {
                let mut editor = TextInput::new(id.into(), hint, palette, cx);
                if !value.is_empty() {
                    editor.set_value(value, cx);
                }
                editor
            })
        };
        let saved = editing.and_then(|i| self.clips.db.items.get(i));
        let name = field(
            "clip:name",
            crate::i18n::text("给这段音乐起个名字", "Name your clip"),
            saved.map_or("", |s| &s.name),
        );
        let note = field("clip:note", crate::i18n::text("备注（可选）", "Notes (optional)"), saved.map_or("", |s| &s.note));
        let duration = source.duration;
        let mut a = self
            .listening
            .a
            .unwrap_or_else(|| self.stage_position().unwrap_or_default());
        let mut b = self.listening.b.unwrap_or(a + 12.);
        let mut scene = None;
        if let Some(s) = saved {
            a = s.a;
            b = s.b;
            scene = s.scene.clone();
        } else if self.listening.a.is_none() {
            if let Some(lyrics) = self.lyric.as_ref().map(|l| &l.lyrics)
                && let Some(row) = lyrics.active(self.lyric_time_for_position(a))
                && let Some((start, end)) =
                    line_range(lyrics, row, row, -self.lyric_time_for_position(0.))
                && a < end
            {
                a = start;
                b = end;
            } else if a + MIN_SPAN > duration {
                a = (duration - 12.).max(0.);
                b = duration;
            }
        }
        let scroll = gpui::UniformListScrollHandle::new();
        if self.current_track().is_some_and(|t| source.identifies(t))
            && let Some(row) = self
                .lyric
                .as_ref()
                .and_then(|l| l.lyrics.active(self.lyric_time_for_position(a)))
        {
            scroll.scroll_to_item_strict(row, gpui::ScrollStrategy::Center);
        }
        let wave = wave::Wave::load(&source, cx);
        let markers = self
            .clips
            .db
            .items
            .iter()
            .enumerate()
            .filter(|(_, c)| c.source == source)
            .map(|(idx, c)| (idx, c.a, c.b))
            .collect();
        let mut draft = Draft {
            markers,
            source,
            editing,
            a,
            b,
            name,
            note,
            scene,
            first_line: None,
            scroll,
            show_text: false,
            wave,
        };
        draft.set_range(a, b);
        self.clips.draft = Some(draft);
        self.clips.library = false;
        self.clips.pending = None;
        self.clips.status = None;
        cx.notify();
    }

    fn clip_for_track(&self, clip: &Clip) -> Option<usize> {
        let i = self.find_local_track(&clip.source.path, clip.source.cue_start)?;
        clip.source.current(self.tracks.get(i)?).then_some(i)
    }

    fn listen_saved(&mut self, index: usize, mode: Listen, cx: &mut Context<Self>) -> bool {
        let Some(clip) = self.clips.db.items.get(index).cloned() else {
            return false;
        };
        self.clips.select(index);
        self.play_passage(clip, mode, cx)
    }

    fn play_passage(&mut self, clip: Clip, mode: Listen, cx: &mut Context<Self>) -> bool {
        let Some(i) = self.clip_for_track(&clip) else {
            let msg = crate::i18n::text("音源缺失或版本已变，请在片段收藏里重新关联", "Source changed or missing. Relink it in Saved clips.");
            self.clips.status = Some(msg.into());
            self.show_toast(msg, self.palette().text_muted, cx);
            return false;
        };
        let looping = matches!(mode, Listen::Loop);
        if looping && matches!(self.listening.stop, Some(StopAt::Track | StopAt::Album)) {
            self.clips.status = Some(crate::i18n::text("请先取消播完停止", "Turn off the sleep timer first.").into());
            cx.notify();
            return false;
        }
        let a = if matches!(mode, Listen::Lead) {
            (clip.a - 2.).max(0.)
        } else {
            clip.a
        };
        let same =
            self.selected == Some(i) && self.now_online.is_none() && self.pending_online.is_none();
        if !same {
            // Preserve both the scoped manual queue and implicit album/online successors.
            self.materialize_tail();
            self.remember_departure();
            self.select_local_track(i, cx);
        }
        self.listening.reset_marks();
        if looping {
            self.listening.a = Some(a);
            self.listening.b = Some(clip.b);
        }
        self.transport_wake.notify_one();
        self.advance_guard = true;
        self.local_requested_at = Some(Instant::now());
        self.engine
            .command(Command::SetTrackReplayGain(self.tracks[i].replay_gain()));
        // One pass starts sample-aligned at A and continues beyond B. Zero
        // passes loops indefinitely, using the same command as the A–B tool.
        self.engine.command(Command::PlaySection {
            path: clip.source.path,
            start: clip.source.cue_start.unwrap_or(0.),
            end: clip.source.cue_end,
            a,
            b: clip.b,
            passes: if looping { 0 } else { 1 },
        });
        self.seek_intent = None;
        self.lyric_browse = None;
        self.full_seek_preview.set(None);
        self.playhead.jump_to(a as f32);
        self.clips.active_scene = clip.scene.map(|scene| (self.playback_generation, scene));
        self.apply_track_visual();
        self.refresh_playback_successor();
        self.clips.status = None;
        cx.notify();
        true
    }

    fn save_clip(&mut self, cx: &mut Context<Self>) {
        let Some(d) = &self.clips.draft else {
            return;
        };
        let clip = d.snapshot(cx);
        if self.clip_for_track(&clip).is_none() {
            self.clips.status = Some(crate::i18n::text("音源已变化，请重新选取片段", "The source changed. Select the clip again.").into());
            cx.notify();
            return;
        }
        let mut next = self.clips.db.items.clone();
        if let Some(i) = d.editing.filter(|&i| i < next.len()) {
            next.remove(i);
        }
        next.insert(0, clip);
        if self.clips.db.commit(next).is_err() {
            self.clips.status = Some(crate::i18n::text("无法写入片段收藏，已保留草稿", "Couldn’t save the clip. Your draft is safe.").into());
        } else {
            self.clips.select(0);
            self.clips.list = Default::default();
            self.clips.library = true;
            self.clips.draft = None;
        }
        cx.notify();
    }

    fn clip_action(&mut self, action: Action, cx: &mut Context<Self>) {
        let i = self.clips.selected;
        if i >= self.clips.db.items.len() {
            return;
        }
        if self.clips.pending != Some(action) {
            self.clips.pending = Some(action);
            self.clips.status = None;
        } else {
            match action {
                Action::Delete => {
                    let mut next = self.clips.db.items.clone();
                    next.remove(i);
                    if self.clips.db.commit(next).is_ok() {
                        self.clips
                            .select(i.min(self.clips.db.items.len().saturating_sub(1)));
                        self.clips.draft = None;
                    } else {
                        self.clips.status = Some(crate::i18n::text("移除失败，原片段仍在", "Couldn’t remove the clip. It was kept.").into());
                    }
                }
                Action::Relink => {
                    // Relinking opens a draft; the old entry survives until
                    // the user reviews both timestamps and explicitly saves.
                    self.new_clip_draft(Some(i), cx);
                }
            }
        }
        cx.notify();
    }
}
