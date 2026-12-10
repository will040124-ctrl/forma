use std::fmt::Write;

use forma_ui::{AetherPreset, SurfaceMaterial};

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
}

impl SurfaceTarget {
    pub(crate) const CARDS: [Self; 6] = [
        Self::Queue, Self::Library, Self::Playback, Self::Settings, Self::Recommendations, Self::Search,
    ];
    pub(crate) const ALL: [Self; 8] = [
        Self::Queue, Self::Library, Self::Playback, Self::Settings, Self::Recommendations, Self::Search, Self::Dock, Self::Canvas,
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
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Queue => "聆听序列",
            Self::Library => "音乐收藏",
            Self::Playback => "播放卡",
            Self::Settings => "设置卡",
            Self::Recommendations => "每日推荐",
            Self::Search => "搜索卡",
            Self::Dock => "底部播放栏",
            Self::Canvas => "画布背景",
        }
    }

    fn default_material(self) -> SurfaceMaterial {
        use SurfaceMaterial::*;
        match self {
            Self::Queue | Self::Library => CeramicMatte,
            Self::Playback => AtmosphericSmoke,
            Self::Settings => DichroicOpal,
            Self::Recommendations => FlutedRibbed,
            Self::Search => DewFrost,
            Self::Dock => PrismLiquid,
            Self::Canvas => AtmosphericSmoke,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct SurfacePreferences([SurfaceMaterial; SurfaceTarget::ALL.len()]);

impl Default for SurfacePreferences {
    fn default() -> Self {
        Self(SurfaceTarget::ALL.map(SurfaceTarget::default_material))
    }
}

impl SurfacePreferences {
    pub(crate) fn get(self, target: SurfaceTarget) -> SurfaceMaterial {
        self.0[target as usize]
    }

    pub(crate) fn set(&mut self, target: SurfaceTarget, material: SurfaceMaterial) {
        self.0[target as usize] = material;
    }

    pub(crate) fn read_setting(&mut self, key: &str, value: &str) {
        let Some(target) = SurfaceTarget::ALL.into_iter().find(|target| target.key() == key) else {
            return;
        };
        let material = SurfaceMaterial::from_id(value).or_else(|| {
            if target != SurfaceTarget::Playback {
                return None;
            }
            AetherPreset::all().into_iter().find(|preset| preset.label() == value).map(|preset| {
                match preset {
                    AetherPreset::Clear => SurfaceMaterial::PrismLiquid,
                    AetherPreset::Nebula => SurfaceMaterial::DewFrost,
                    AetherPreset::Void => SurfaceMaterial::AtmosphericSmoke,
                    AetherPreset::Lumen => SurfaceMaterial::DichroicOpal,
                    AetherPreset::Orbit => SurfaceMaterial::FlutedRibbed,
                }
            })
        });
        if let Some(material) = material {
            self.set(target, material);
        }
    }

    pub(crate) fn write_settings(self, text: &mut String) {
        for target in SurfaceTarget::ALL {
            writeln!(text, "{}={}", target.key(), self.get(target).id()).unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_surface_round_trips_and_legacy_playback_only_changes_playback() {
        let mut prefs = SurfacePreferences::default();
        prefs.read_setting("material", "Aether Orbit");
        assert_eq!(prefs.get(SurfaceTarget::Playback), SurfaceMaterial::FlutedRibbed);
        for target in SurfaceTarget::ALL {
            if target != SurfaceTarget::Playback {
                assert_eq!(prefs.get(target), target.default_material());
            }
        }
        for (index, target) in SurfaceTarget::ALL.into_iter().enumerate() {
            prefs.set(target, SurfaceMaterial::ALL[index % SurfaceMaterial::ALL.len()]);
        }
        let mut text = String::new();
        prefs.write_settings(&mut text);
        let mut loaded = SurfacePreferences::default();
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            loaded.read_setting(key, value);
        }
        loaded.read_setting("material.dock", "invalid");
        assert_eq!(loaded.0, prefs.0);
    }
}
