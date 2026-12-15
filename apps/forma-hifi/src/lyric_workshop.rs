//! The editable lyric is an isolated copy. A track change freezes the session,
//! including delayed picker replies. Only Save replaces a playback override.
use crate::{
    lyric_sources::{SavedLyrics, TrackKey},
    lyrics_page::{LoadedLine, LoadedLyrics, LyricStyle},
    music_map::MadElement,
    state::{
        AppState,
        track_visual::{Intensity, SavedScene},
    },
};
use gpui::{Context, ScrollStrategy, UniformListScrollHandle};
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, sync::Arc};

mod exchange;
mod panel;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Framing {
    Wide,
    Close,
    Left,
    Right,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Tab {
    Compare,
    #[default]
    Timing,
    Direct,
    Export,
}

#[derive(Clone)]
struct Draft {
    lyrics: Arc<LoadedLyrics>,
    scene: SavedScene,
    element: MadElement,
    edit_scene: bool,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            lyrics: Arc::new(LoadedLyrics {
                lines: vec![],
                word_timed: false,
            }),
            scene: SavedScene::new(LyricStyle::Scroll, LyricStyle::Scroll.paired_backdrop(), 0),
            edit_scene: false,
            element: MadElement::Auto,
        }
    }
}

enum Undo {
    Line(usize, LoadedLine, bool),
    Whole(Draft, usize),
}

#[derive(Default)]
pub(crate) struct Workshop {
    key: Option<TrackKey>,
    cue: Option<f64>,
    title: String,
    draft: Draft,
    reference: Option<SavedLyrics>,
    imported: Option<SavedLyrics>,
    tab: Tab,
    selected: usize,
    glyph: Option<usize>,
    scroll: UniformListScrollHandle,
    undo: VecDeque<Undo>,
    trimmed_undo: bool,
    dirty: bool,
    message: String,
    serial: u64,
}

impl Workshop {
    fn lines(&self) -> &[LoadedLine] {
        &self.draft.lyrics.lines
    }

    // Folia inserts a synthetic six-dot rest in instrumental gaps. Starting
    // on its placeholder would offer six punctuation marks to retime.
    fn select_sung(&mut self, time: f64) {
        let index = self.draft.lyrics.active(time).unwrap_or(0);
        let selected = self
            .lines()
            .iter()
            .enumerate()
            .skip(index)
            .find(|(_, l)| l.text != folia_core::INTERLUDE_TEXT)
            .map_or(index, |(i, _)| i);
        self.select(selected);
    }

    fn select(&mut self, i: usize) {
        self.selected = i.min(self.lines().len().saturating_sub(1));
        self.glyph = None;
        self.scroll
            .scroll_to_item(self.selected, ScrollStrategy::Nearest);
    }

    fn record(&mut self, action: Undo) {
        if self.undo.len() >= 48 {
            self.undo.pop_front();
            self.trimmed_undo = true;
        }
        self.undo.push_back(action);
        self.dirty = true;
        self.message.clear();
    }

    fn remember_draft(&mut self) {
        self.record(Undo::Whole(self.draft.clone(), self.selected));
    }

    fn undo(&mut self) {
        let Some(action) = self.undo.pop_back() else {
            return;
        };
        match action {
            Undo::Line(i, line, timed) => {
                let draft = Arc::make_mut(&mut self.draft.lyrics);
                draft.lines[i] = line;
                draft.word_timed = timed;
                self.select(i);
            }
            Undo::Whole(old, i) => {
                self.draft = old;
                self.select(i);
            }
        }
        self.dirty = self.trimmed_undo || !self.undo.is_empty();
        self.message = "已撤销".into();
    }

    fn edit_line(&mut self, op: impl FnOnce(&mut LoadedLine)) {
        let i = self.selected;
        let Some(before) = self.lines().get(i).cloned() else {
            return;
        };
        self.record(Undo::Line(i, before, self.draft.lyrics.word_timed));
        op(&mut Arc::make_mut(&mut self.draft.lyrics).lines[i]);
    }

    fn nudge(&mut self, delta: f64) {
        let i = self.selected;
        let Some(line) = self.lines().get(i) else {
            return;
        };
        if !delta.is_finite() {
            return;
        }
        if let Some(index) = self.glyph {
            let mut words = glyph_clock(line);
            if index >= words.len() {
                return;
            }
            let lower = if index == 0 {
                line.start
            } else {
                words[index - 1].0 + 0.001
            };
            let upper = words[index].1 - 0.001;
            if upper < lower {
                return;
            }
            let t = (words[index].0 + delta).clamp(lower, upper);
            if (t - words[index].0).abs() < 0.0001 {
                self.message = "已到相邻字的边界".into();
                return;
            }
            if index > 0 {
                let adjacent = (words[index - 1].1 - words[index].0).abs() < 0.002;
                if adjacent || words[index - 1].1 > t {
                    words[index - 1].1 = t;
                }
            }
            words[index].0 = t;
            self.edit_line(|l| l.words = words);
            Arc::make_mut(&mut self.draft.lyrics).word_timed = true;
        } else {
            let prev = if i == 0 {
                0.
            } else {
                self.lines()[i - 1].start + 0.001
            };
            let next = self
                .lines()
                .get(i + 1)
                .map_or(f64::INFINITY, |l| l.start - 0.001);
            let earliest = line
                .background_vocals
                .iter()
                .map(|v| v.start)
                .chain(line.words.iter().chain(&line.background).map(|w| w.0))
                .fold(line.start, f64::min);
            let lo = (prev - line.start).max(-earliest);
            let hi = next - line.start;
            if hi < lo {
                return;
            }
            let shift = delta.clamp(lo, hi);
            if shift.abs() < 0.0001 {
                self.message = "已到相邻行的边界".into();
                return;
            }
            self.edit_line(|line| line.shift_time(shift, f64::INFINITY));
        }
    }

    fn target(&self) -> Option<f64> {
        let line = self.lines().get(self.selected)?;
        Some(
            self.glyph
                .and_then(|j| glyph_clock(line).get(j).map(|g| g.0))
                .unwrap_or(line.start),
        )
    }
}

fn glyph_clock(line: &LoadedLine) -> Vec<(f64, f64, String)> {
    let timeline = folia_lyrics::grapheme_timeline(&line.timed());
    folia_lyrics::graphemes(&line.text)
        .into_iter()
        .zip(timeline)
        .map(|(r, t)| (t.start, t.end, line.text[r].to_string()))
        .collect()
}

impl AppState {
    #[cfg(test)]
    pub(crate) fn preview_workshop_tab(&mut self, tab: usize) {
        self.workshop.tab = match tab {
            1 => Tab::Direct,
            2 => Tab::Compare,
            3 => Tab::Export,
            _ => Tab::Timing,
        };
    }

    fn workshop_matches(&self) -> bool {
        self.lyric_sources.ready
            && self.workshop.key.is_some()
            && self.lyric_sources.key == self.workshop.key
            && self.visual_cue() == self.workshop.cue
    }

    pub(crate) fn begin_workshop(&mut self, cx: &mut Context<Self>) {
        if !self.workshop.dirty {
            self.load_workshop();
        }
        cx.notify();
    }

    fn load_workshop(&mut self) {
        let s = &self.lyric_sources;
        let mut a = Workshop {
            serial: self.workshop.serial.wrapping_add(1),
            ..Default::default()
        };
        if s.ready
            && let Some(key) = &s.key
        {
            a.key = Some(key.clone());
            a.cue = self.visual_cue();
            a.title = s
                .query
                .as_ref()
                .map(|q| q.title.clone())
                .unwrap_or_default();
            let saved = s.preferences.scene(a.cue).cloned().unwrap_or_else(|| {
                SavedScene::new(
                    self.lyric_style,
                    self.stage_backdrop_mode,
                    self.stage_song_id(),
                )
            });
            a.draft.scene = saved;
            a.draft.element = self.mad_choice();
            if let Some(lyrics) = s.current_lyrics() {
                a.draft.lyrics = lyrics;
                a.select_sung(self.lyric_time());
            } else {
                a.tab = Tab::Compare;
            }
            a.reference = s
                .preview
                .clone()
                .or_else(|| s.preferences.imported.clone())
                .or_else(|| s.preferences.online.clone())
                .or_else(|| {
                    s.automatic.clone().map(|lyrics| SavedLyrics {
                        label: "自动匹配".into(),
                        lyrics,
                    })
                });
        }
        self.workshop = a;
    }

    fn commit_workshop(&mut self, cx: &mut Context<Self>) {
        if !self.workshop_matches() || self.lyric_sources.load_failed {
            self.workshop.message = "来源已变更，无法写入".into();
            return;
        }
        let current = &self.workshop.draft;
        let mut next = self.lyric_sources.preferences.clone();
        let cue = self.visual_cue();
        next.active_cue = cue;
        let changed_lyrics = !current.lyrics.lines.is_empty()
            && !self
                .lyric_sources
                .current_lyrics()
                .is_some_and(|src| Arc::ptr_eq(&src, &current.lyrics));
        if changed_lyrics {
            next.set_workshop(Some(SavedLyrics {
                label: "工作室校准版".into(),
                lyrics: current.lyrics.clone(),
            }));
        }
        let scene = current.edit_scene;
        if scene {
            next.choose_scene(cue, Some(current.scene.clone()));
            next.choose_mad_element(cue, current.element);
        }
        if self.save_lyric_preferences(next, cx) {
            if scene {
                self.clips.clear_scene();
                self.apply_track_visual();
            }
            self.update_lyric_stage();
            self.workshop.dirty = false;
            self.workshop.draft.edit_scene = false;
            self.workshop.undo.clear();
            self.workshop.trimmed_undo = false;
            self.workshop.message = "已应用到本曲，原文件保留".into();
        } else {
            self.workshop.message = "保存失败，已保留当前草稿".into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyric_sources::LyricPreferences;

    pub(super) fn sample() -> LoadedLyrics {
        crate::lyrics_page::load(&forma_library::LyricSource{
            extension:"ttml".into(),
            content:r#"<tt xmlns:ttm="http://www.w3.org/ns/ttml#metadata"><body>
                <div song-part="Chorus">
                <p begin="1s" end="3s" ttm:agent="v1"><span begin="1s" end="2s">风</span><span begin="2s" end="3s">起</span><span ttm:role="x-translation">Rise &amp; soar</span><span ttm:role="x-bg" begin="1.2s" end="3s" ttm:agent="v2">回响</span></p>
                <p begin="5s" end="8s">á夜空</p>
                </div></body></tt>"#.into(),translation:String::new(),
        })
    }

    #[test]
    fn timing_undo_preserves_independent_voices_and_graphemes() {
        let mut w = Workshop::default();
        let original = Arc::new(sample());
        w.draft.lyrics = original.clone();
        w.nudge(0.1);
        let line = &w.lines()[0];
        assert!((line.start - 1.1).abs() < 1e-6);
        assert!((line.background_vocals[0].start - 1.3).abs() < 1e-6);
        assert_eq!(original.lines[0].start, 1.);
        w.glyph = Some(1);
        w.nudge(-0.05);
        assert!((w.lines()[0].words[1].0 - 2.05).abs() < 1e-6);
        assert_eq!(w.lines()[0].words[0].1, w.lines()[0].words[1].0);
        w.undo();
        w.undo();
        assert_eq!(w.lines()[0].words, original.lines[0].words);
        assert_eq!(
            w.lines()[0].background_vocals,
            original.lines[0].background_vocals
        );
        assert_eq!(glyph_clock(&w.lines()[1]).len(), 3);
        assert!(!w.dirty);
    }

    #[test]
    fn cue_edits_survive_restart_and_can_revert_without_erasing_the_copy() {
        let mut original = LyricPreferences::default();
        let mut source = sample();
        source.lines[0].framing = Some(Framing::Left);
        original.active_cue = Some(0.);
        original.set_workshop(Some(SavedLyrics {
            label: "edit".into(),
            lyrics: Arc::new(source),
        }));
        let mut loaded: LyricPreferences =
            serde_json::from_slice(&serde_json::to_vec(&original).unwrap()).unwrap();
        assert!(loaded.selected().is_none());
        loaded.active_cue = Some(12.);
        assert!(loaded.selected().is_none());
        loaded.active_cue = Some(0.);
        assert_eq!(
            loaded.selected().unwrap().lyrics.lines[0].framing,
            Some(Framing::Left)
        );
        loaded.set_workshop(None);
        assert!(loaded.selected().is_none());
        assert!(loaded.workshop_copy().is_some());
    }
}
