//! Local scene suggestions. A play snapshots even a cache miss, so a late
//! result can inform the picker without cutting to a different scene.
use super::{AppState, LyricStyle, StageBackdropMode};
use crate::sonic::Profile;
use gpui::Context;

type Scene = (LyricStyle, StageBackdropMode);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Suggestion {
    pub(crate) style: LyricStyle,
    reason: (&'static str, &'static str),
    backdrop: StageBackdropMode,
}

impl Suggestion {
    pub(crate) fn reason(self) -> &'static str {
        crate::i18n::text(self.reason.0, self.reason.1)
    }

    fn scene(self) -> Scene {
        (self.style, self.backdrop)
    }
}

fn suggest(p: Profile, palette: Option<[u32; 3]>, global: Scene) -> Option<Suggestion> {
    use LyricStyle::*;
    let signals = [p.energy, p.attacks, p.pulse, p.dynamics, p.quiet];
    if !signals.iter().all(|x| (0.0..=1.0).contains(x))
        || !p.bpm.is_finite()
        || p.bpm < 0.0
        || p.quiet > 0.95
        || p.energy.max(p.attacks).max(p.pulse) < 0.025
    {
        return None;
    }
    let vivid = palette.is_some_and(|colors| {
        colors.into_iter().any(|c| {
            let [_, r, g, b] = c.to_be_bytes();
            r.max(g).max(b) - r.min(g).min(b) >= 90
        })
    });
    let cool = palette.is_some_and(|[c, _, _]| {
        let [_, r, g, b] = c.to_be_bytes();
        i16::from(b) - i16::from(r) >= 26 && b >= g
    });
    // Strong audio cues take precedence. Cover colors and the listener's
    // default break ties in the middle range, never substitute for audio.
    let (style, reason) = if p.attacks >= 0.60 && p.energy >= 0.62 {
        (Mad, ("起音密集，能量高", "Strong attacks and high energy"))
    } else if p.pulse >= 0.72 && p.bpm >= 104.0 {
        (Coast, ("节拍清晰，速度轻快", "Clear, brisk pulse"))
    } else if p.attacks < 0.28 && p.energy < 0.40 {
        if cool {
            (Nebbia, ("起音稀疏，封面偏冷", "Sparse attacks and cool artwork"))
        } else if matches!(global.0, Scroll | Nebbia) {
            (global.0, ("声音轻缓，沿用偏好", "Gentle sound, using your preference"))
        } else {
            (Monet, ("起音稀疏，声音轻缓", "Soft and spacious"))
        }
    } else if p.dynamics >= 0.50 {
        (Roma, ("段落能量起伏明显", "Strong dynamic contrasts"))
    } else if vivid {
        (Album, ("起伏适中，封面色彩鲜明", "Moderate dynamics and vivid artwork"))
    } else if cool && p.pulse >= 0.45 {
        (Coast, ("节拍稳定，封面偏冷", "Steady pulse and cool artwork"))
    } else if p.quiet >= 0.20 {
        (Monet, ("停顿多，适合留白", "Frequent pauses"))
    } else {
        (global.0, ("起伏平稳，沿用偏好", "Even dynamics, using your preference"))
    };
    let backdrop = if style == global.0 {
        global.1
    } else {
        style.paired_backdrop()
    };
    Some(Suggestion {
        style,
        reason,
        backdrop,
    })
}

#[derive(Default)]
pub(crate) struct AutoScene {
    pub(crate) enabled: bool,
    generation: Option<u64>,
    pub(crate) matched: Option<Suggestion>,
    pub(super) preview: Option<Scene>,
}

impl AutoScene {
    pub(crate) fn new(enabled: bool) -> Self {
        Self {
            enabled,
            ..Default::default()
        }
    }

    pub(super) fn begin(&mut self, generation: u64, pick: Option<Suggestion>) {
        if self.generation == Some(generation) {
            return;
        }
        self.generation = Some(generation);
        self.matched = if self.enabled { pick } else { None };
        self.preview = None;
    }

    pub(crate) fn previewing(&self) -> bool {
        self.preview.is_some()
    }

    pub(super) fn resolve(&mut self, base: Scene, pinned: bool) -> Scene {
        if pinned {
            self.preview = None;
            return base;
        }
        self.preview
            .or_else(|| self.matched.map(Suggestion::scene))
            .unwrap_or(base)
    }
}

impl AppState {
    pub(crate) fn scene_suggestion(&self) -> Option<Suggestion> {
        if !self.lyric_sources.local {
            return None;
        }
        let i = self.selected?;
        let profile = self.sonic.profile(i)?;
        suggest(
            profile,
            self.cached_scene_palette(i),
            self.track_visual.global,
        )
    }

    pub(crate) fn set_auto_scene(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.auto_scene = AutoScene::new(enabled);
        self.apply_track_visual();
        self.save_settings();
        cx.notify();
    }

    pub(crate) fn toggle_scene_preview(&mut self, cx: &mut Context<Self>) {
        if self.track_visual.pinned() {
            return;
        }
        self.auto_scene.preview = if self.auto_scene.previewing() {
            None
        } else {
            self.scene_suggestion().map(Suggestion::scene)
        };
        self.apply_track_visual();
        self.set_lyrics_view(true, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use LyricStyle::*;

    const GLOBAL: Scene = (Nebbia, StageBackdropMode::NebbiaCover);

    fn energetic() -> Profile {
        Profile {
            energy: 0.8,
            attacks: 0.75,
            ..Profile::default()
        }
    }

    #[test]
    fn missing_or_unreliable_signals_never_pick_a_scene_from_color_alone() {
        for p in [
            Profile::default(),
            Profile {
                energy: f32::NAN,
                ..energetic()
            },
            Profile {
                quiet: 0.99,
                ..energetic()
            },
        ] {
            assert_eq!(suggest(p, Some([0x2255ff; 3]), GLOBAL), None);
        }
    }

    #[test]
    fn color_breaks_ties_but_never_overrides_strong_audio() {
        let vivid = Some([0xdc421a; 3]);
        let mid = Profile {
            energy: 0.45,
            attacks: 0.32,
            ..Profile::default()
        };
        assert_eq!(suggest(mid, None, GLOBAL).unwrap().scene(), GLOBAL);
        assert_eq!(suggest(mid, vivid, GLOBAL).unwrap().style, Album);
        assert_eq!(suggest(energetic(), vivid, GLOBAL).unwrap().style, Mad);
        let pulse = Profile {
            pulse: 0.8,
            bpm: 120.,
            ..mid
        };
        assert_eq!(suggest(pulse, vivid, GLOBAL).unwrap().style, Coast);
        assert_eq!(
            suggest(
                Profile {
                    dynamics: 0.6,
                    ..mid
                },
                None,
                GLOBAL
            )
            .unwrap()
            .style,
            Roma
        );
        let soft = Profile {
            energy: 0.25,
            ..Profile::default()
        };
        let base = (Mad, Mad.paired_backdrop());
        assert_eq!(suggest(soft, None, base).unwrap().style, Monet);
        assert_eq!(
            suggest(soft, Some([0x3344cc; 3]), base).unwrap().style,
            Nebbia
        );
    }

    #[test]
    fn late_analysis_waits_for_replay_and_pinned_scenes_win_over_preview() {
        let mut auto = AutoScene::new(true);
        let pick = suggest(energetic(), None, GLOBAL);
        auto.begin(1, None);
        auto.begin(1, pick);
        assert_eq!(auto.resolve(GLOBAL, false), GLOBAL);
        auto.begin(2, pick);
        assert_eq!(auto.resolve(GLOBAL, false).0, Mad);
        auto.preview = Some((Monet, Monet.paired_backdrop()));
        assert_eq!(auto.resolve(GLOBAL, false).0, Monet);
        let pinned = (Roma, Roma.paired_backdrop());
        assert_eq!(auto.resolve(pinned, true), pinned);
        assert_eq!(auto.resolve(GLOBAL, false).0, Mad);
        auto.preview = Some(pinned);
        auto.begin(3, None);
        assert_eq!(auto.resolve(GLOBAL, false), GLOBAL);
        let mut disabled = AutoScene::default();
        disabled.begin(3, pick);
        assert_eq!(disabled.resolve(GLOBAL, false), GLOBAL);
    }
}
