//! Single-track scene overrides share the atomic lyric record. Keep the
//! effective selection separate from the defaults written by save_settings.
use super::AppState;
use crate::{lyric_backdrop::StageBackdropMode, lyrics_page::LyricStyle};
use gpui::Context;
use serde::{Deserialize, Serialize};

mod matching;
pub(crate) use matching::AutoScene;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Intensity {
    Static,
    Gentle,
    #[default]
    Standard,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Performance {
    seed: Option<u64>,
    pub(crate) intensity: Intensity,
    pub(crate) version: u8,
}

impl Performance {
    pub(crate) fn arrangement(self, song: u64) -> u64 {
        // V1 keeps the original arrangement when the user first pins it.
        // Never use a playback generation, frame number or load time here.
        let seed = self.seed.unwrap_or(song);
        match self.version {
            2 => seed ^ 0x9e37_79b9_7f4a_7c15,
            _ => seed,
        }
    }

    pub(crate) fn reduced(self, system: bool) -> bool {
        system || self.intensity == Intensity::Static
    }

    pub(crate) fn amplitude(self, reduced: bool) -> f32 {
        if self.reduced(reduced) {
            0.
        } else if self.intensity == Intensity::Gentle {
            0.38
        } else {
            1.
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SavedScene {
    style: String,
    #[serde(default)]
    cover: bool,
    #[serde(flatten)]
    pub(crate) performance: Performance,
}

impl SavedScene {
    pub(crate) fn new(style: LyricStyle, backdrop: StageBackdropMode, song: u64) -> Self {
        Self {
            style: style.id().into(),
            cover: backdrop == StageBackdropMode::NebbiaCover,
            performance: Performance {
                seed: Some(song),
                version: 1,
                ..Default::default()
            },
        }
    }

    pub(crate) fn scene(&self) -> (LyricStyle, StageBackdropMode) {
        let style = LyricStyle::from_id(&self.style).current_scene();
        let backdrop = if self.cover && style == LyricStyle::Nebbia {
            StageBackdropMode::NebbiaCover
        } else {
            style.paired_backdrop()
        };
        (style, backdrop)
    }
}

pub(crate) struct TrackVisuals {
    global: (LyricStyle, StageBackdropMode),
    selected: Option<Performance>,
}

impl TrackVisuals {
    pub(crate) fn new(style: LyricStyle, backdrop: StageBackdropMode) -> Self {
        Self {
            global: (style, backdrop),
            selected: None,
        }
    }

    pub(crate) fn global_style(&self) -> LyricStyle {
        self.global.0
    }
    pub(crate) fn global_backdrop(&self) -> StageBackdropMode {
        self.global.1
    }
    pub(crate) fn pinned(&self) -> bool {
        self.selected.is_some()
    }
    pub(crate) fn active(&self) -> Performance {
        self.selected.unwrap_or_default()
    }

    fn resolve(&mut self, saved: Option<&SavedScene>) -> (LyricStyle, StageBackdropMode) {
        self.selected = saved.map(|scene| scene.performance);
        saved.map_or(self.global, SavedScene::scene)
    }
}

impl AppState {
    pub(crate) fn reduced_stage_motion(&self) -> bool {
        self.reduced
            || (self.lyric_style.has_performance() && self.track_visual.active().reduced(false))
    }

    /// Restoring a scene never changes the visible player face or opens a sheet.
    pub(crate) fn apply_track_visual(&mut self) {
        if !self.lyric_sources.local || self.selected.is_none() {
            self.auto_scene = AutoScene::new(self.auto_scene.enabled);
        } else {
            let pick = self
                .auto_scene
                .enabled
                .then(|| self.scene_suggestion())
                .flatten();
            self.auto_scene.begin(self.playback_generation, pick);
        }
        let saved = self.clips.scene_for(self.playback_generation)
            .or(self.lyric_sources.preferences.scene(self.visual_cue()));
        let base = self.track_visual.resolve(saved);
        let (style, backdrop) = self.auto_scene.resolve(base, saved.is_some());
        if self.lyric_style != style {
            self.lyric_browse = None;
            let active = self
                .lyric
                .as_ref()
                .and_then(|l| l.lyrics.active(self.lyric_time()))
                .unwrap_or(0);
            self.lyric_scroll_spring.jump_to(active as f32);
            if matches!(style, LyricStyle::Nebbia | LyricStyle::Doom) {
                crate::lyric_ink::strokes::warm_strokes();
            }
        }
        self.lyric_style = style;
        self.stage_backdrop_mode = backdrop;
    }

    pub(crate) fn choose_visual_style(
        &mut self,
        style: LyricStyle,
        cx: &mut Context<Self>,
    ) -> bool {
        let style = style.current_scene();
        let backdrop = if style == LyricStyle::Nebbia
            && self.stage_backdrop_mode == StageBackdropMode::NebbiaCover
        {
            StageBackdropMode::NebbiaCover
        } else {
            style.paired_backdrop()
        };
        self.choose_visual_scene(style, backdrop, cx)
    }

    pub(crate) fn choose_visual_scene(
        &mut self,
        style: LyricStyle,
        backdrop: StageBackdropMode,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.clips.scene_for(self.playback_generation).is_some() {
            let mut scene = SavedScene::new(style, backdrop, self.stage_song_id());
            scene.performance = self.track_visual.active();
            self.clips.preview_scene(self.playback_generation, scene);
            self.apply_track_visual();
            return true;
        }
        if self.track_visual.pinned() {
            let mut scene = SavedScene::new(style, backdrop, self.stage_song_id());
            scene.performance = self.track_visual.active();
            self.save_track_scene(Some(scene), cx)
        } else if self.lyric_sources.local
            && (self.auto_scene.enabled || self.auto_scene.previewing())
        {
            // Audition another scene without writing it over the global fallback.
            self.auto_scene.preview = Some((style, backdrop));
            self.apply_track_visual();
            true
        } else {
            self.auto_scene.preview = None;
            self.track_visual.global = (style, backdrop);
            self.apply_track_visual();
            true
        }
    }

    pub(crate) fn pin_track_scene(&mut self, cx: &mut Context<Self>) {
        if let Some(scene) = self.clips.scene_for(self.playback_generation).cloned() {
            self.save_track_scene(Some(scene), cx);
        } else if !self.track_visual.pinned() {
            let scene = SavedScene::new(
                self.lyric_style,
                self.stage_backdrop_mode,
                self.stage_song_id(),
            );
            self.save_track_scene(Some(scene), cx);
        }
    }

    pub(crate) fn set_performance(&mut self, performance: Performance, cx: &mut Context<Self>) {
        if let Some(mut scene) = self.clips.scene_for(self.playback_generation).cloned() {
            scene.performance = performance;
            self.clips.preview_scene(self.playback_generation, scene);
            self.apply_track_visual();
            cx.notify();
            return;
        }
        if self.track_visual.pinned() && self.track_visual.active() != performance {
            let mut scene = SavedScene::new(
                self.lyric_style,
                self.stage_backdrop_mode,
                self.stage_song_id(),
            );
            scene.performance = performance;
            self.save_track_scene(Some(scene), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_songs_restores_global_without_overwriting_the_pinned_version() {
        let mut state = TrackVisuals::new(LyricStyle::Nebbia, StageBackdropMode::NebbiaCover);
        let mut scene = SavedScene::new(LyricStyle::Mad, StageBackdropMode::Duotone, 123);
        assert_eq!(state.resolve(Some(&scene)).0, LyricStyle::Mad);
        assert_eq!(state.active().arrangement(124), 123);
        scene.performance.version = 2;
        let saved: SavedScene =
            serde_json::from_slice(&serde_json::to_vec(&scene).unwrap()).unwrap();
        state.resolve(Some(&saved));
        let alternate = state.active().arrangement(123);
        assert_ne!(alternate, 123);
        assert_eq!(state.global_style(), LyricStyle::Nebbia);
        assert_eq!(
            state.resolve(None),
            (LyricStyle::Nebbia, StageBackdropMode::NebbiaCover)
        );
        assert_eq!(state.active().arrangement(456), 456);
        state.resolve(Some(&saved));
        assert_eq!(state.active().arrangement(999), alternate);
    }

    #[test]
    fn typography_scenes_are_independent_track_choices_with_a_portable_fallback() {
        let global = (LyricStyle::Coast, StageBackdropMode::Coast);
        let mut state = TrackVisuals::new(global.0, global.1);
        for (id, style, backdrop) in [
            ("orbit", LyricStyle::Orbit, StageBackdropMode::Midnight),
            ("journal", LyricStyle::Journal, StageBackdropMode::Newsprint),
        ] {
            let scene = SavedScene::new(style, backdrop, 99);
            let saved: SavedScene =
                serde_json::from_slice(&serde_json::to_vec(&scene).unwrap()).unwrap();
            assert_eq!(saved.style, id);
            #[cfg(all(windows, feature = "cinema-preview"))]
            assert_eq!(state.resolve(Some(&saved)), (style, backdrop));
            #[cfg(not(all(windows, feature = "cinema-preview")))]
            assert_eq!(state.resolve(Some(&saved)), global);
            assert_eq!(state.resolve(None), global);
        }
    }

    #[test]
    fn system_reduced_motion_wins_over_every_track_setting() {
        let mut p = Performance::default();
        for intensity in [Intensity::Standard, Intensity::Gentle, Intensity::Static] {
            p.intensity = intensity;
            assert!(p.reduced(true));
            assert_eq!(p.amplitude(true), 0.);
        }
        assert!(p.reduced(false));
        p.intensity = Intensity::Gentle;
        assert!((0.01..1.).contains(&p.amplitude(false)));
    }
}
