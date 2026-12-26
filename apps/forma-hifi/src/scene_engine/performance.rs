//! Connect an immutable scene to a bounded summary of the current song.
//! Only the background executor analyzes text and the existing offline rhythm
//! map. A partial result or an old transport generation never enters a frame.
use super::{AppState, Context, SceneEngine, StageBackdropMode, Theme, tr};
use crate::{
    lyrics_page::{LoadedLine, LoadedLyrics},
    music_map::MusicMap,
};
use forma_scene::{
    Frame,
    director::{Cuts, Evidence, Line, Part, Plan},
};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    sync::{Arc, Weak},
};

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mode {
    Original,
    #[default]
    Follow,
    Dramatic,
}

impl Mode {
    pub(crate) const ALL: [Self; 3] = [Self::Original, Self::Follow, Self::Dramatic];
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Follow => "follow",
            Self::Dramatic => "dramatic",
        }
    }
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Original => tr("原时间线", "Original"),
            Self::Follow => tr("跟随歌曲", "Follow song"),
            Self::Dramatic => tr("强对比", "Dramatic"),
        }
    }
    pub(super) fn factor(self) -> f32 {
        match self {
            Self::Original => 0.,
            Self::Follow => 0.68,
            Self::Dramatic => 1.,
        }
    }
}

pub(crate) fn title(part: Part) -> &'static str {
    match part {
        Part::Intro => tr("前奏", "Intro"),
        Part::Verse => tr("主歌", "Verse"),
        Part::Chorus => tr("副歌", "Chorus"),
        Part::Break => tr("间奏", "Interlude"),
        Part::Peak => tr("高潮", "Climax"),
        Part::Outro => tr("尾奏", "Outro"),
    }
}

pub(crate) fn evidence(source: Evidence) -> &'static str {
    match source {
        Evidence::Authored => tr("歌词标记", "Lyric marker"),
        Evidence::Energy => tr("声音能量", "Audio energy"),
        Evidence::Reprise => tr("重复乐句", "Repeated lines"),
        Evidence::Instrumental => tr("人声间隙", "Vocal gap"),
        Evidence::Timing => tr("时间推断", "Timing estimate"),
    }
}
fn part(line: &LoadedLine) -> Option<Part> {
    let s = line.song_part.as_deref().unwrap_or("").trim();
    let s = s
        .trim_end_matches(|c: char| c.is_ascii_digit() || c.is_whitespace())
        .to_ascii_lowercase();
    match s.as_str() {
        "verse" | "verse a" | "verse b" | "pre-chorus" | "prechorus" | "主歌" | "aメロ"
        | "bメロ" | "strophe" => Some(Part::Verse),
        "chorus" | "hook" | "refrain" | "副歌" | "サビ" => Some(Part::Chorus),
        "bridge" | "interlude" | "instrumental" | "solo" | "间奏" | "橋段" | "间奏曲" | "間奏"
        | "zwischenspiel" => Some(Part::Break),
        "outro" | "ending" | "coda" | "尾奏" | "尾声" | "後奏" | "nachspiel" => {
            Some(Part::Outro)
        }
        "intro" | "opening" | "前奏" | "vorspiel" => Some(Part::Intro),
        "climax" | "peak" | "drop" | "高潮" | "大サビ" => Some(Part::Peak),
        _ => line.is_chorus.then_some(Part::Chorus),
    }
}
fn signature(text: &str) -> u64 {
    let mut hash = DefaultHasher::new();
    let mut count = 0;
    for ch in text.chars().filter(|ch| ch.is_alphanumeric()).take(240) {
        for c in ch.to_lowercase() {
            c.hash(&mut hash);
        }
        count += 1;
    }
    if count < 2 { 0 } else { hash.finish() }
}
fn analyse(length: f64, lyrics: Option<Arc<LoadedLyrics>>, audio: Option<Arc<MusicMap>>) -> Plan {
    let mut lines = Vec::new();
    if let Some(song) = lyrics {
        for line in song.lines.iter().take(16384) {
            let text = line.text.trim();
            if text.is_empty() || text == folia_core::INTERLUDE_TEXT {
                continue;
            }
            let end = line.words.last().map_or(line.end, |w| w.1);
            // Some LRC files set each line's end to the next line's start,
            // including a long instrumental break. Prefer a supplied word end.
            let end = if end > line.start && end.is_finite() {
                if !song.word_timed || line.words.is_empty() {
                    end.min(line.start + (text.chars().count() as f64 * 0.26 + 2.4).clamp(4.5, 15.))
                } else {
                    end
                }
            } else {
                line.start + 2.
            };
            lines.push(Line {
                start: line.start,
                end,
                signature: signature(text),
                part: part(line),
            });
        }
    }
    let mut levels = Vec::new();
    if let Some(map) = audio {
        let seconds = map.duration().min(length).min(1200.).ceil() as usize;
        levels.reserve(seconds);
        for i in 0..seconds {
            let mut level = 0.;
            for j in 0..8 {
                let m = map.sample(i as f64 + (j as f64 + 0.5) * 0.125);
                level += (0.82 * m.energy + 0.18 * m.accent) * (1. - m.quiet * 0.8);
            }
            levels.push(level * 0.125);
        }
    }
    Plan::analyse(length, lines, levels)
}

#[derive(Default)]
pub(super) struct Cached {
    key: Option<(u64, u64, u64)>,
    lyrics: Weak<LoadedLyrics>,
    audio: Weak<MusicMap>,
    pending: u64,
    pub(super) data: Option<Arc<Plan>>,
    theme: Weak<Theme>,
    cuts: Cuts,
}
impl AppState {
    pub(crate) fn update_scene_plan(&mut self, song: u64, cx: &mut Context<Self>) {
        let has_view = self.scenes.studio.is_some()
            || matches!(
                self.stage_backdrop_mode,
                StageBackdropMode::Relief | StageBackdropMode::NebbiaNight
            );
        if !has_view
            || (self.scenes.studio.is_none()
                && (self.reduced_stage_motion() || self.scenes.prefs.director == Mode::Original))
        {
            if self.scenes.cache.key.is_some_and(|(last, generation, _)| {
                last != song || generation != self.playback_generation
            }) {
                self.scenes.cache.reset();
            }
            return;
        }
        let length = self.transport_duration();
        let length = if length.is_finite() && length > 0. {
            length
        } else {
            240.
        };
        let key = (
            song,
            self.playback_generation,
            (length * 10.).round() as u64,
        );
        let lyrics = self.lyric.as_ref().map(|s| &s.lyrics);
        let audio = self.analysis.ready.as_ref().or_else(|| {
            if self.scenes.editing() {
                self.analysis.preview.as_ref()
            } else {
                None
            }
        });
        let cache = &mut self.scenes.cache;
        let l = lyrics.map(Arc::downgrade).unwrap_or_default();
        let a = audio.map(Arc::downgrade).unwrap_or_default();
        if cache.key == Some(key) && cache.lyrics.ptr_eq(&l) && cache.audio.ptr_eq(&a) {
            return;
        }
        if cache.key != Some(key) || !cache.lyrics.ptr_eq(&l) {
            cache.data = None;
            cache.theme = Weak::new();
            cache.cuts = Cuts::default();
        }
        cache.key = Some(key);
        cache.lyrics = l;
        cache.audio = a;
        cache.pending = cache.pending.wrapping_add(1);
        if lyrics.is_none() && audio.is_none() {
            cache.data = None;
            return;
        }
        let tag = cache.pending;
        let lyrics = lyrics.cloned();
        let audio = audio.cloned();
        let work = cx
            .background_executor()
            .spawn(async move { analyse(length, lyrics, audio) });
        cx.spawn(async move |this, cx| {
            let plan = work.await;
            let _ = this.update(cx, |state, cx| {
                let cached = &mut state.scenes.cache;
                if cached.pending != tag
                    || cached.key != Some(key)
                    || state.playback_generation != key.1
                {
                    return;
                }
                cached.data = plan.has_cues().then(|| Arc::new(plan));
                cached.theme = Weak::new();
                cached.cuts = Cuts::default();
                cx.notify();
            });
        })
        .detach();
    }
}

impl Cached {
    fn reset(&mut self) {
        *self = Self {
            pending: self.pending.wrapping_add(1),
            ..Self::default()
        };
    }
}

pub(super) fn perform(
    theme: Option<&Theme>,
    plan: &Plan,
    cuts: &Cuts,
    mode: Mode,
    position: f64,
    length: f64,
) -> Frame {
    let length = if length.is_finite() && length > 0. {
        length
    } else {
        plan.duration
    };
    let policy = theme.map(Theme::direction).unwrap_or_default();
    let amount = mode.factor() * policy.strength;
    let at = if policy.sync && amount > 0. {
        cuts.remap(position)
    } else {
        position
    };
    let mut frame = theme.map_or_else(Frame::default, |t| t.sample(at, length, false));
    frame.mix[3] = position.clamp(0., 604800.) as f32;
    plan.sample(position, amount).apply(frame)
}
impl SceneEngine {
    pub(crate) fn direction_label(&self, position: f64) -> String {
        if self.prefs.director == Mode::Original {
            return tr("按主题原时间线播放", "Use the original theme timeline").into();
        }
        if let Some(plan) = self.cache.data.as_deref() {
            let s = plan.sections[plan.at(position)];
            format!("{} · {}", title(s.part), evidence(s.evidence))
        } else {
            tr(
                "缺少段落信息时沿用主题时间线",
                "Use the original timeline when there are no cues",
            )
            .into()
        }
    }

    pub(crate) fn performance(
        &mut self,
        mode: StageBackdropMode,
        position: f64,
        duration: f64,
        reduced: bool,
    ) -> Option<Frame> {
        if reduced
            || self.prefs.director == Mode::Original
            || !matches!(
                mode,
                StageBackdropMode::Relief | StageBackdropMode::NebbiaNight
            )
        {
            return None;
        }
        let plan = self.cache.data.as_ref()?;
        let theme = self.active[usize::from(mode == StageBackdropMode::NebbiaNight)].as_ref();
        if theme.is_some_and(|v| v.direction().strength <= 0.) {
            return None;
        }
        if let Some(t) = theme {
            if self.cache.theme.as_ptr() != Arc::as_ptr(t) {
                self.cache.cuts = plan.cuts(t);
                self.cache.theme = Arc::downgrade(t);
            }
        } else if !self.cache.theme.ptr_eq(&Weak::new()) {
            self.cache.theme = Weak::new();
            self.cache.cuts = Cuts::default();
        }
        let fallback = (mode == StageBackdropMode::Relief).then(super::wall);
        let theme = theme.map(Arc::as_ref).or(fallback);
        Some(perform(
            theme,
            plan,
            &self.cache.cuts,
            self.prefs.director,
            position,
            duration,
        ))
    }
}
