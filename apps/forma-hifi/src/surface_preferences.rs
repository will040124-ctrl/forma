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

#[derive(Clone, Copy)]
pub(crate) struct SurfacePreferences {
    materials: [SurfaceMaterial; SurfaceTarget::ALL.len()],
    pub(crate) mini_opacity: u8,
    pub(crate) mini_optics: u8,
}

impl Default for SurfacePreferences {
    fn default() -> Self {
        Self {
            materials: SurfaceTarget::ALL.map(SurfaceTarget::default_material),
            mini_opacity: 92,
            mini_optics: 85,
        }
    }
}

impl SurfacePreferences {
    /// Use the caller's actual region even for temporary overlays. Keep the
    /// same lighting on the page and its menus without a second body fill.
    pub(crate) fn sheet(self, target: SurfaceTarget, reduced: bool) -> SurfaceMaterialConfig {
        SurfaceMaterialConfig::new(self.get(target))
            .with_reduced_motion(reduced)
            .with_readability(1.)
            .with_body_opacity(0.96)
            .with_optics_intensity(0.74)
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
            "material.mini.opacity" | "material.mini.optics" => {
                if let Ok(v) = value.parse::<u8>() {
                    if key.ends_with(".opacity") {
                        self.mini_opacity = v.clamp(55, 98);
                    } else {
                        self.mini_optics = v.min(180);
                    }
                }
                return;
            }
            _ => {}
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
        writeln!(text, "material.mini.opacity={}", self.mini_opacity).unwrap();
        writeln!(text, "material.mini.optics={}", self.mini_optics).unwrap();
        for target in SurfaceTarget::ALL {
            writeln!(text, "{}={}", target.key(), self.get(target).id()).unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(loaded.mini_opacity, 55);
    }
}
