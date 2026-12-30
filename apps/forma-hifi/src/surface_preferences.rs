use crate::i18n::text as tr;
use std::fmt::Write;

use forma_ui::{AetherPreset, SurfaceMaterial, SurfaceMaterialConfig};

/// The HiFi catalogue is shared by full-size, compact and keyboard pickers.
/// The UI toolkit still supports fluted glass in unrelated applications.
pub(crate) const MATERIALS: [SurfaceMaterial; 5] = SurfaceMaterial::CHOICES;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) enum SurfaceTarget {
    Queue,
    Library,
    #[default]
    Playback,
    Settings,
    Recommendations,
    Search,
    Dock,
    Canvas,
    Mini,
    Navigation,
}

impl SurfaceTarget {
    pub(crate) const CARDS: [Self; 6] = [
        Self::Queue,
        Self::Library,
        Self::Playback,
        Self::Settings,
        Self::Recommendations,
        Self::Search,
    ];
    pub(crate) const ALL: [Self; 10] = [
        Self::Queue,
        Self::Library,
        Self::Playback,
        Self::Settings,
        Self::Recommendations,
        Self::Search,
        Self::Dock,
        Self::Canvas,
        Self::Mini,
        Self::Navigation,
    ];

    fn key(self) -> &'static str {
        match self {
            Self::Queue => "material.queue",
            Self::Library => "material.library",
            Self::Playback => "material",
            Self::Settings => "material.settings",
            Self::Recommendations => "material.recommendations",
            Self::Search => "material.search",
            Self::Dock => "material.dock",
            Self::Canvas => "material.canvas",
            Self::Mini => "material.mini",
            Self::Navigation => "material.navigation",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Queue => tr("聆听序列", "Queue"),
            Self::Library => tr("音乐收藏", "Collection"),
            Self::Playback => tr("播放卡", "Now playing"),
            Self::Settings => tr("设置卡", "Settings"),
            Self::Recommendations => tr("每日推荐", "Daily picks"),
            Self::Search => tr("搜索卡", "Search"),
            Self::Dock => tr("底部播放栏", "Player bar"),
            Self::Canvas => tr("画布背景", "Background"),
            Self::Mini => tr("迷你卡片", "Mini cards"),
            Self::Navigation => tr("前往菜单", "Go to menu"),
        }
    }

    fn default_material(self) -> SurfaceMaterial {
        use SurfaceMaterial::*;
        match self {
            Self::Queue | Self::Library | Self::Navigation | Self::Settings => CeramicMatte,
            Self::Playback => AtmosphericSmoke,
            Self::Recommendations => DichroicOpal,
            Self::Search => DewFrost,
            Self::Dock => PrismLiquid,
            Self::Canvas => AtmosphericSmoke,
            Self::Mini => DewFrost,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GlassControl {
    Opacity,
    Refraction,
    Highlights,
}

impl GlassControl {
    pub(crate) const ALL: [Self; 3] = [Self::Opacity, Self::Refraction, Self::Highlights];

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Opacity => "opacity",
            Self::Refraction => "refraction",
            Self::Highlights => "highlights",
        }
    }

    pub(crate) fn max(self) -> u8 {
        if self == Self::Opacity { 100 } else { 200 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GlassTuning {
    // None follows the physical finish when the user changes materials.
    opacity: Option<u8>,
    refraction: u8,
    highlights: u8,
}

impl Default for GlassTuning {
    fn default() -> Self {
        Self { opacity: None, refraction: 100, highlights: 100 }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct SurfacePreferences {
    materials: [SurfaceMaterial; SurfaceTarget::ALL.len()],
    tuning: [GlassTuning; SurfaceTarget::ALL.len()],
    pub(crate) desktop_blur: bool,
    pub(crate) mini_opacity: u8,
    pub(crate) mini_optics: u8,
}

impl Default for SurfacePreferences {
    fn default() -> Self {
        Self {
            materials: SurfaceTarget::ALL.map(SurfaceTarget::default_material),
            tuning: [GlassTuning::default(); SurfaceTarget::ALL.len()],
            desktop_blur: true,
            mini_opacity: 92,
            mini_optics: 85,
        }
    }
}

impl SurfacePreferences {
    fn default_opacity(target: SurfaceTarget, material: SurfaceMaterial) -> u8 {
        use SurfaceMaterial::*;
        // A layer covering the entire window must not double the card's tint.
        let (canvas, card) = match material {
            PrismLiquid => (3, 22),
            DichroicOpal | FlutedRibbed => (5, 26),
            AtmosphericSmoke => (10, 36),
            DewFrost => (14, 46),
            CeramicMatte => return 100,
        };
        match target {
            SurfaceTarget::Canvas => canvas,
            SurfaceTarget::Navigation => card + 27,
            _ => card,
        }
    }

    pub(crate) fn level(self, target: SurfaceTarget, control: GlassControl) -> u8 {
        let t = self.tuning[target as usize];
        match (target, control) {
            (SurfaceTarget::Mini, GlassControl::Opacity) => self.mini_opacity,
            (SurfaceTarget::Mini, GlassControl::Highlights) => self.mini_optics,
            (_, GlassControl::Opacity) => t.opacity.unwrap_or_else(|| Self::default_opacity(target, self.get(target))),
            (_, GlassControl::Refraction) => t.refraction,
            (_, GlassControl::Highlights) => t.highlights,
        }
    }

    pub(crate) fn set_level(&mut self, target: SurfaceTarget, control: GlassControl, value: u8) {
        let t = &mut self.tuning[target as usize];
        let value = value.min(control.max());
        match (target, control) {
            (SurfaceTarget::Mini, GlassControl::Opacity) => self.mini_opacity = value,
            (SurfaceTarget::Mini, GlassControl::Highlights) => self.mini_optics = value.min(180),
            (_, GlassControl::Opacity) => t.opacity = Some(value),
            (_, GlassControl::Refraction) => t.refraction = value,
            (_, GlassControl::Highlights) => t.highlights = value,
        }
    }

    pub(crate) fn is_tuned(self, target: SurfaceTarget) -> bool {
        if target == SurfaceTarget::Mini {
            let defaults = Self::default();
            return self.mini_opacity != defaults.mini_opacity || self.mini_optics != defaults.mini_optics;
        }
        self.tuning[target as usize] != GlassTuning::default()
    }

    pub(crate) fn reset_levels(&mut self, target: SurfaceTarget) {
        self.tuning[target as usize] = GlassTuning::default();
        if target == SurfaceTarget::Mini {
            let defaults = Self::default();
            self.mini_opacity = defaults.mini_opacity;
            self.mini_optics = defaults.mini_optics;
        }
    }

    /// Copy the visible values, leaving ceramic, canvas, menus and the mini
    /// player's separate settings alone. Never change the destination finish.
    pub(crate) fn match_cards(&mut self, source: SurfaceTarget) -> bool {
        if !SurfaceTarget::CARDS.contains(&source) || self.get(source) == SurfaceMaterial::CeramicMatte {
            return false;
        }
        let mut changed = false;
        for target in SurfaceTarget::CARDS {
            if target == source || self.get(target) == SurfaceMaterial::CeramicMatte {
                continue;
            }
            for control in GlassControl::ALL {
                let level = self.level(source, control);
                if self.level(target, control) != level {
                    self.set_level(target, control, level);
                    changed = true;
                }
            }
        }
        changed
    }

    fn lens(self, target: SurfaceTarget, reduced: bool, overlay: bool) -> SurfaceMaterialConfig {
        let t = self.tuning[target as usize];
        let mut opacity = self.level(target, GlassControl::Opacity);
        if overlay && t.opacity.is_none() && target != SurfaceTarget::Navigation {
            opacity = (opacity + 32).min(90);
        }
        SurfaceMaterialConfig::new(self.get(target))
            .with_reduced_motion(reduced)
            .with_liquid_glass(
                opacity as f32 / 100.,
                self.level(target, GlassControl::Refraction) as f32 / 100.,
                self.level(target, GlassControl::Highlights) as f32 / 100.,
            )
    }

    pub(crate) fn card(self, target: SurfaceTarget, reduced: bool, reveal: f32) -> SurfaceMaterialConfig {
        let material = self.get(target);
        if material != SurfaceMaterial::CeramicMatte {
            // Keep transmission constant during the opening animation.
            return self.lens(target, reduced, false);
        }
        let base = SurfaceMaterialConfig::new(material).with_reduced_motion(reduced);
        let rest = match target {
            SurfaceTarget::Playback => return base,
            SurfaceTarget::Queue | SurfaceTarget::Library => 0.92,
            SurfaceTarget::Recommendations => 0.76,
            _ => 1.,
        };
        base.with_readability(rest + (1. - rest) * reveal.clamp(0., 1.))
    }

    pub(crate) fn canvas(self, desktop: bool, reduced: bool) -> SurfaceMaterialConfig {
        let material = self.get(SurfaceTarget::Canvas);
        if material == SurfaceMaterial::CeramicMatte {
            return SurfaceMaterialConfig::new(material)
                .with_reduced_motion(reduced)
                .with_opacity_scale(if desktop { 0.45 } else { 0.56 });
        }
        // A flat background has no moving lens or rim of its own.
        self.lens(SurfaceTarget::Canvas, true, false).without_shadow()
    }

    pub(crate) fn sheet(self, target: SurfaceTarget, reduced: bool) -> SurfaceMaterialConfig {
        let material = self.get(target);
        if material == SurfaceMaterial::CeramicMatte {
            SurfaceMaterialConfig::new(material)
                .with_reduced_motion(reduced)
                .with_readability(1.)
                .with_body_opacity(0.96)
                .with_optics_intensity(0.74)
        } else {
            self.lens(target, reduced, true)
        }
    }

    pub(crate) fn get(self, target: SurfaceTarget) -> SurfaceMaterial {
        self.materials[target as usize]
    }

    pub(crate) fn set(&mut self, target: SurfaceTarget, material: SurfaceMaterial) {
        // Also normalise old settings and reset/import paths. Never persist a
        // value with no corresponding keyboard stop in either picker.
        self.materials[target as usize] = match material {
            SurfaceMaterial::FlutedRibbed => SurfaceMaterial::DichroicOpal,
            other => other,
        };
    }

    pub(crate) fn read_setting(&mut self, key: &str, value: &str) {
        match key {
            "material.desktop_blur" => {
                self.desktop_blur = value != "0";
                return;
            }
            "material.mini.opacity" | "material.mini.optics" => {
                if let Ok(v) = value.parse::<u8>() {
                    if key.ends_with(".opacity") {
                        self.mini_opacity = v.min(100);
                    } else {
                        self.mini_optics = v.min(180);
                    }
                }
                return;
            }
            _ => {}
        }
        if let Some((base, name)) = key.rsplit_once('.')
            && let Some(control) = GlassControl::ALL.into_iter().find(|c| c.key() == name)
            && let Some(target) = SurfaceTarget::ALL.into_iter().find(|t| t.key() == base)
        {
            if let Ok(v) = value.parse::<u8>() {
                self.set_level(target, control, v);
            }
            return;
        }
        let Some(target) = SurfaceTarget::ALL
            .into_iter()
            .find(|target| target.key() == key)
        else {
            return;
        };
        let material = SurfaceMaterial::from_id(value).or_else(|| {
            if target != SurfaceTarget::Playback {
                return None;
            }
            AetherPreset::all()
                .into_iter()
                .find(|preset| preset.label() == value)
                .map(|preset| match preset {
                    AetherPreset::Clear => SurfaceMaterial::PrismLiquid,
                    AetherPreset::Nebula => SurfaceMaterial::DewFrost,
                    AetherPreset::Void => SurfaceMaterial::AtmosphericSmoke,
                    AetherPreset::Lumen => SurfaceMaterial::DichroicOpal,
                    AetherPreset::Orbit => SurfaceMaterial::DichroicOpal,
                })
        });
        if let Some(material) = material {
            self.set(target, material);
        }
    }

    pub(crate) fn write_settings(self, text: &mut String) {
        writeln!(text, "material.desktop_blur={}", u8::from(self.desktop_blur)).unwrap();
        writeln!(text, "material.mini.opacity={}", self.mini_opacity).unwrap();
        writeln!(text, "material.mini.optics={}", self.mini_optics).unwrap();
        for target in SurfaceTarget::ALL {
            writeln!(text, "{}={}", target.key(), self.get(target).id()).unwrap();
            if target == SurfaceTarget::Mini || !self.is_tuned(target) {
                continue;
            }
            for control in GlassControl::ALL {
                if control != GlassControl::Opacity || self.tuning[target as usize].opacity.is_some() {
                    writeln!(text, "{}.{}={}", target.key(), control.key(), self.level(target, control)).unwrap();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_keeps_its_transmission_on_cards_and_sheets() {
        let mut prefs = SurfacePreferences::default();
        for light in [true, false] {
            let alpha = |c: SurfaceMaterialConfig| c.unbacked_content_alpha(c.resolve(light).body_alpha);
            for material in MATERIALS {
                prefs.set(SurfaceTarget::Canvas, material);
                let canvas = alpha(prefs.canvas(true, false));
                for target in SurfaceTarget::CARDS {
                    prefs.set(target, material);
                    let rest = prefs.card(target, false, 0.);
                    let opened = prefs.card(target, true, 1.);
                    let sheet = prefs.sheet(target, true);
                    if material == SurfaceMaterial::CeramicMatte {
                        assert!(alpha(rest) >= 0.96 && alpha(sheet) >= 0.96);
                        continue;
                    }
                    let combined = alpha(rest) + (1. - alpha(rest)) * canvas;
                    assert!(combined < 0.55);
                    assert_eq!(alpha(rest), alpha(opened));
                    assert!(alpha(rest) < alpha(sheet));
                    assert!(sheet.reduced_motion);
                    for level in [0, 1, 27, 100] {
                        prefs.set_level(target, GlassControl::Opacity, level);
                        let expected = level as f32 / 100.;
                        for surface in [prefs.card(target, true, 0.), prefs.sheet(target, false)] {
                            assert_eq!(alpha(surface), expected);
                            assert_eq!(surface.resolve(light).backdrop_tint_alpha, expected);
                        }
                    }
                    prefs.reset_levels(target);
                }
            }
        }
    }

    #[test]
    fn glass_controls_round_trip_and_match_only_glass_cards() {
        use GlassControl::*;
        use SurfaceMaterial::*;
        use SurfaceTarget::*;
        let mut p = SurfacePreferences::default();
        p.read_setting("material.library.opacity", "7");
        p.read_setting("material.library", "prism-liquid");
        p.read_setting("material.library.refraction", "252");
        p.read_setting("material.library.highlights", "56");
        p.read_setting("material.canvas.opacity", "0");
        p.read_setting("material.mini.opacity", "55");
        p.read_setting("material.mini.optics", "142");
        assert_eq!(p.level(Library, Refraction), 200);
        assert!(p.match_cards(Library));
        assert!(!p.match_cards(Library));
        assert_eq!(p.level(Playback, Highlights), 56);
        assert_eq!(p.level(Recommendations, Opacity), 7);
        assert_eq!(p.get(Recommendations), DichroicOpal);
        assert_eq!(p.get(Queue), CeramicMatte);
        assert!(!p.is_tuned(Queue));
        assert!(!p.is_tuned(Navigation));
        assert_eq!(p.level(Canvas, Opacity), 0);
        assert_eq!(p.level(Mini, Highlights), 142);
        let mut data = String::new();
        p.write_settings(&mut data);
        let mut saved = SurfacePreferences::default();
        for (k, v) in data.lines().filter_map(|s| s.split_once('=')) {
            saved.read_setting(k, v);
        }
        assert_eq!(p.tuning, saved.tuning);
        assert_eq!((saved.mini_opacity, saved.mini_optics), (55, 142));
        saved.reset_levels(Library);
        assert_eq!(saved.level(Library, Opacity), 22);
        assert_eq!(saved.get(Library), PrismLiquid);
        assert_eq!(saved.level(Playback, Opacity), 7);
    }

    #[test]
    fn retired_finish_maps_to_opal_without_changing_other_areas() {
        let mut prefs = SurfacePreferences::default();
        assert!(!MATERIALS.contains(&SurfaceMaterial::FlutedRibbed));
        assert_eq!(
            SurfaceTarget::Recommendations.default_material(),
            SurfaceMaterial::DichroicOpal
        );
        assert!(
            SurfaceTarget::ALL
                .iter()
                .all(|t| MATERIALS.contains(&t.default_material()))
        );
        let mut keys = String::new();
        for target in SurfaceTarget::ALL {
            prefs.read_setting(target.key(), "fluted-ribbed");
            assert_eq!(prefs.get(target), SurfaceMaterial::DichroicOpal);
            prefs.read_setting(target.key(), "ceramic-matte");
            prefs.read_setting(target.key(), "unknown-future-finish");
            assert_eq!(prefs.get(target), SurfaceMaterial::CeramicMatte);
        }
        prefs.read_setting("material", "Aether Orbit");
        prefs.read_setting("material.mini", "fluted-ribbed");
        prefs.write_settings(&mut keys);
        assert_eq!(keys.matches("dichroic-opal").count(), 2);
        assert!(!keys.contains("fluted-ribbed"));
    }

    #[test]
    fn each_surface_round_trips_and_legacy_playback_only_changes_playback() {
        let mut prefs = SurfacePreferences::default();
        prefs.read_setting("material", "Aether Orbit");
        assert_eq!(
            prefs.get(SurfaceTarget::Playback),
            SurfaceMaterial::DichroicOpal
        );
        for target in SurfaceTarget::ALL {
            if target != SurfaceTarget::Playback {
                assert_eq!(prefs.get(target), target.default_material());
            }
        }
        for (index, target) in SurfaceTarget::ALL.into_iter().enumerate() {
            prefs.set(target, MATERIALS[index % MATERIALS.len()]);
        }
        prefs.mini_opacity = 76;
        prefs.mini_optics = 122;
        let mut text = String::new();
        prefs.write_settings(&mut text);
        let mut loaded = SurfacePreferences::default();
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            loaded.read_setting(key, value);
        }
        loaded.read_setting("material.dock", "invalid");
        assert_eq!(loaded.materials, prefs.materials);
        assert_eq!((loaded.mini_opacity, loaded.mini_optics), (76, 122));
        loaded.read_setting("material.mini.opacity", "0");
        assert_eq!(loaded.mini_opacity, 0);
    }
}
