//! Modular 12-column-inspired snap layout, semantic workspace presets, and
//! persisted user customization for the Spatial Hub canvas.

use crate::i18n::text as phrase;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use super::{ENTITY_COUNT, RECOMMENDATIONS, SEARCH};

/// Card names used in edit mode and hidden-card restore chips.
pub fn card_labels() -> [&'static str; ENTITY_COUNT] {
    let english = ["Queue", "Library", "Now playing", "Audio", "Featured", "Quick search"];
    std::array::from_fn(|index| phrase(CARD_LABELS[index], english[index]))
}

pub const CARD_LABELS: [&str; ENTITY_COUNT] = [
    "播放队列",
    "本地音乐库",
    "正在播放",
    "音频设置",
    "精选推荐",
    "快捷搜索",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum WorkspacePreset {
    #[default]
    Listening,
    Studio,
    Focus,
}

impl WorkspacePreset {
    pub const ALL: [Self; 3] = [Self::Listening, Self::Studio, Self::Focus];

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Listening => phrase("听歌桌", "Listen"),
            Self::Studio => phrase("仪表台", "Studio"),
            Self::Focus => phrase("极简", "Focus"),
        }
    }

    pub fn shortcut_hint(self) -> &'static str {
        match self {
            Self::Listening => "Ctrl+1",
            Self::Studio => "Ctrl+2",
            Self::Focus => "Ctrl+3",
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::Listening => 0,
            Self::Studio => 1,
            Self::Focus => 2,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum CardSize {
    Compact,
    #[default]
    Standard,
    Wide,
}

impl CardSize {
    pub fn next(self) -> Self {
        match self {
            Self::Compact => Self::Standard,
            Self::Standard => Self::Wide,
            Self::Wide => Self::Compact,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Compact => phrase("紧凑", "Compact"),
            Self::Standard => phrase("标准", "Standard"),
            Self::Wide => phrase("宽幅", "Wide"),
        }
    }

    pub fn weight(self) -> f32 {
        match self {
            Self::Compact => 0.84,
            Self::Standard => 1.0,
            Self::Wide => 1.24,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PresetGrid {
    /// Column/slot permutation for the 6 canonical entities:
    /// slot 0=Queue, 1=Library, 2=Player, 3=Settings, 4=Recommendations, 5=Search.
    pub slot_of_entity: [usize; ENTITY_COUNT],
    pub visible: [bool; ENTITY_COUNT],
    pub size: [CardSize; ENTITY_COUNT],
}

impl PresetGrid {
    pub fn default_for(preset: WorkspacePreset) -> Self {
        let slot_of_entity = [0, 1, 2, 3, 4, 5];
        let mut size = [CardSize::Standard; ENTITY_COUNT];
        let visible = match preset {
            WorkspacePreset::Listening => [true, true, true, true, true, true],
            WorkspacePreset::Studio => {
                size[2] = CardSize::Wide;
                size[0] = CardSize::Standard;
                size[3] = CardSize::Wide;
                [true, true, true, true, false, true]
            }
            WorkspacePreset::Focus => {
                size[2] = CardSize::Wide;
                [true, false, true, true, false, true]
            }
        };
        Self {
            slot_of_entity,
            visible,
            size,
        }
    }

    pub fn swap_entities(&mut self, a: usize, b: usize) {
        if a < ENTITY_COUNT && b < ENTITY_COUNT && a != b {
            self.slot_of_entity.swap(a, b);
        }
    }

    pub fn toggle_visible(&mut self, entity: usize) {
        // Keep Player (2) always visible so the user never loses playback controls.
        if entity < ENTITY_COUNT && entity != 2 {
            self.visible[entity] = !self.visible[entity];
        }
    }

    pub fn cycle_size(&mut self, entity: usize) {
        if entity < ENTITY_COUNT {
            self.size[entity] = self.size[entity].next();
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorkspaceLayoutConfig {
    pub active: WorkspacePreset,
    pub presets: [PresetGrid; 3],
}

impl Default for WorkspaceLayoutConfig {
    fn default() -> Self {
        Self {
            active: WorkspacePreset::Listening,
            presets: [
                PresetGrid::default_for(WorkspacePreset::Listening),
                PresetGrid::default_for(WorkspacePreset::Studio),
                PresetGrid::default_for(WorkspacePreset::Focus),
            ],
        }
    }
}

impl WorkspaceLayoutConfig {
    fn path() -> Option<PathBuf> {
        if cfg!(test) { return None; }
        std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("APPDATA"))
            .map(|dir| PathBuf::from(dir).join("forma-hifi").join("workspace-layout.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::path() else {
            return Self::default();
        };
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        let mut cfg = serde_json::from_str::<Self>(&raw).unwrap_or_default();
        for preset in WorkspacePreset::ALL {
            let grid = cfg.grid_mut(preset);
            let mut slots = grid.slot_of_entity;
            slots.sort_unstable();
            if slots != [0, 1, 2, 3, 4, 5] || !grid.visible[2] {
                *grid = PresetGrid::default_for(preset);
            }
        }
        cfg
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else { return };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }

    pub fn grid(&self, preset: WorkspacePreset) -> &PresetGrid {
        &self.presets[preset.index()]
    }

    pub fn grid_mut(&mut self, preset: WorkspacePreset) -> &mut PresetGrid {
        &mut self.presets[preset.index()]
    }

    pub fn reset_preset(&mut self, preset: WorkspacePreset) {
        self.presets[preset.index()] = PresetGrid::default_for(preset);
        self.save();
    }
}

pub(crate) struct HubLayout {
    pub width: f32,
    pub height: f32,
    pub cards: [[f32; 4]; ENTITY_COUNT],
    pub visible: [bool; ENTITY_COUNT],
}

impl HubLayout {
    pub fn card_center(&self, index: usize) -> [f32; 2] {
        let [x, y, width, height] = self.cards[index];
        [x + width * 0.5, y + height * 0.5]
    }

    pub fn for_viewport(viewport: [f32; 2]) -> Self {
        let default_cfg = WorkspaceLayoutConfig::default();
        Self::for_viewport_with(viewport, WorkspacePreset::Listening, &default_cfg)
    }

    pub fn for_viewport_with(
        [width, height]: [f32; 2],
        preset: WorkspacePreset,
        config: &WorkspaceLayoutConfig,
    ) -> Self {
        let grid = config.grid(preset);
        let ratio = width / height.max(1.0);
        let base = if ratio < 1.24 || (width < 880.0 && ratio < 1.85) {
            Self::compact_slots(preset, grid)
        } else {
            Self::desktop_slots([width, height], preset, grid)
        };

        // Map canonical slot rects onto entities via user's slot permutation so
        // dragging/swapping cards swaps their exact world rectangles cleanly.
        let mut cards = [[0.0; 4]; ENTITY_COUNT];
        for entity in 0..ENTITY_COUNT {
            let slot = grid.slot_of_entity[entity].min(ENTITY_COUNT - 1);
            cards[entity] = base.cards[slot];
        }
        Self {
            width: base.width,
            height: base.height,
            cards,
            visible: grid.visible,
        }
    }

    fn desktop_slots(
        [width, height]: [f32; 2],
        preset: WorkspacePreset,
        grid: &PresetGrid,
    ) -> Self {
        let ratio = width / height.max(1.0);
        let height = (height / 1.12).max(520.0);
        let width = height * ratio.min(2.65);
        let gap = 16.0;
        let top = -height * 0.5;
        let bottom = -top;
        let bar = 58.0;

        // Determine column visibility based on which entities are visible.
        let show_left = grid.visible[1] || grid.visible[SEARCH];
        let show_right = grid.visible[0] || grid.visible[RECOMMENDATIONS] || grid.visible[3];

        let left_w_weight = match preset {
            WorkspacePreset::Listening => 0.285 * grid.size[1].weight(),
            WorkspacePreset::Studio => 0.24 * grid.size[1].weight(),
            WorkspacePreset::Focus => 0.22 * grid.size[1].weight(),
        };
        let player_w_weight = match preset {
            WorkspacePreset::Listening => 0.465 * grid.size[2].weight(),
            WorkspacePreset::Studio => 0.50 * grid.size[2].weight(),
            WorkspacePreset::Focus => 0.62 * grid.size[2].weight(),
        };
        let right_w_weight = match preset {
            WorkspacePreset::Listening => 0.250 * grid.size[0].weight(),
            WorkspacePreset::Studio => 0.260 * grid.size[0].weight(),
            WorkspacePreset::Focus => 0.340 * grid.size[0].weight(),
        };

        let mut total_w = player_w_weight;
        let mut gap_count = 0.0;
        if show_left {
            total_w += left_w_weight;
            gap_count += 1.0;
        }
        if show_right {
            total_w += right_w_weight;
            gap_count += 1.0;
        }
        let columns = (width - gap_count * gap).max(320.0);
        let library = if show_left {
            columns * (left_w_weight / total_w)
        } else {
            0.0
        };
        let player = columns * (player_w_weight / total_w);
        let side = if show_right {
            (columns - library - player).max(160.0)
        } else {
            0.0
        };

        let left = -width * 0.5;
        let middle = if show_left { left + library + gap } else { left };
        let right = middle + player + gap;

        // Right column vertical split adapts cleanly when Recommendations or Settings are hidden.
        let settings_h = if grid.visible[3] {
            if preset == WorkspacePreset::Studio { 88.0 } else { bar }
        } else {
            0.0
        };
        let settings_top = bottom - settings_h;
        let right_above_settings = (height - settings_h - if grid.visible[3] { gap } else { 0.0 }).max(180.0);
        let (rec_rect, queue_rect) = if grid.visible[RECOMMENDATIONS] && grid.visible[0] {
            let rec_h = (right_above_settings * 0.42).clamp(150.0, right_above_settings * 0.46);
            let q_h = (right_above_settings - rec_h - gap).max(120.0);
            (
                [right, top, side, rec_h],
                [right, top + rec_h + gap, side, q_h],
            )
        } else if grid.visible[0] {
            (
                [right, top, side, 0.0],
                [right, top, side, right_above_settings],
            )
        } else {
            (
                [right, top, side, right_above_settings],
                [right, top, side, 0.0],
            )
        };

        // Left column: if Search is visible without Library (Focus preset), place Search cleanly at top of right or left.
        let (search_rect, library_rect) = if grid.visible[1] && grid.visible[SEARCH] {
            (
                [left, top, library, bar],
                [left, top + bar + gap, library, height - bar - gap],
            )
        } else if grid.visible[1] {
            ([left, top, library, 0.0], [left, top, library, height])
        } else if grid.visible[SEARCH] && show_right {
            // Focus mode: tuck Search above Queue on the right column when Library is hidden!
            let q_top = top + bar + gap;
            let q_h = (right_above_settings - bar - gap).max(120.0);
            let _ = q_top;
            let _ = q_h;
            (
                [left, top, library.max(220.0), bar],
                [left, top + bar + gap, library.max(220.0), 0.0],
            )
        } else {
            ([left, top, library, bar], [left, top + bar + gap, library, 0.0])
        };

        // In Focus mode (Library hidden, Search visible), avoid empty left column by
        // placing Search at the top of the right column and giving Player + Right full width!
        if !grid.visible[1] && grid.visible[SEARCH] && show_right {
            let focus_cols = (width - gap).max(320.0);
            let focus_player = focus_cols * 0.64;
            let focus_side = focus_cols - focus_player;
            let f_left = -width * 0.5;
            let f_right = f_left + focus_player + gap;
            let f_settings_h = if grid.visible[3] { bar } else { 0.0 };
            let f_settings_top = bottom - f_settings_h;
            let f_queue_top = top + bar + gap;
            let f_queue_h = (height - bar - f_settings_h - gap * if grid.visible[3] { 2.0 } else { 1.0 }).max(140.0);
            return Self {
                width,
                height,
                cards: [
                    [f_right, f_queue_top, focus_side, f_queue_h],
                    [f_left, top, 0.0, 0.0],
                    [f_left, top, focus_player, height],
                    [f_right, f_settings_top, focus_side, f_settings_h],
                    [f_right, top, 0.0, 0.0],
                    [f_right, top, focus_side, bar],
                ],
                visible: grid.visible,
            };
        }

        Self {
            width,
            height,
            cards: [
                queue_rect,
                library_rect,
                [middle, top, player, height],
                [right, settings_top, side, settings_h],
                rec_rect,
                search_rect,
            ],
            visible: grid.visible,
        }
    }

    fn compact_slots(preset: WorkspacePreset, grid: &PresetGrid) -> Self {
        let player = 378.0;
        let side = 326.0;
        let gap = 14.0;
        let bar = 56.0;
        let library = 330.0;
        let recommendations = 146.0;
        let queue = 112.0;
        let width = player + gap + side;
        let height = library + recommendations + bar + 2.0 * gap;
        let left = -width * 0.5;
        let right = left + player + gap;
        let top = -height * 0.5;
        let bottom = -top;
        if preset == WorkspacePreset::Focus {
            let wide = 446.0;
            let narrow = width - wide - gap;
            let x = left + wide + gap;
            return Self {
                width, height,
                cards: [
                    [x, top + bar + gap, narrow, height - 2.0 * (bar + gap)],
                    [left, top, 0.0, 0.0],
                    [left, top, wide, height],
                    [x, bottom - bar, narrow, bar],
                    [x, top, 0.0, 0.0],
                    [x, top, narrow, bar],
                ],
                visible: grid.visible,
            };
        }
        if preset == WorkspacePreset::Studio {
            let upper = height - bar - gap;
            return Self {
                width, height,
                cards: [
                    [right, bottom - bar - gap - queue, side, queue],
                    [right, top, side, upper - gap - queue],
                    [left, top, player, upper],
                    [right, bottom - bar, side, bar],
                    [right, top, 0.0, 0.0],
                    [left, bottom - bar, player, bar],
                ],
                visible: grid.visible,
            };
        }
        Self {
            width,
            height,
            cards: [
                [left, bottom - queue, player, queue],
                [right, top, side, library],
                [left, top + bar + gap, player, height - bar - queue - 2.0 * gap],
                [right, bottom - bar, side, bar],
                [right, top + library + gap, side, recommendations],
                [left, top, player, bar],
            ],
            visible: grid.visible,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_cards_clear_each_other_at_every_breakpoint() {
        let config = WorkspaceLayoutConfig::default();
        for viewport in [[608., 252.], [740., 720.], [900., 620.], [1200., 600.], [1920., 1080.]] {
            for preset in WorkspacePreset::ALL {
                let layout = HubLayout::for_viewport_with(viewport, preset, &config);
                for (i, &[x, y, w, h]) in layout.cards.iter().enumerate() {
                    if !layout.visible[i] { continue; }
                    assert!(w > 0.0 && h > 0.0);
                    for (j, &[a, b, c, d]) in layout.cards.iter().enumerate().take(i) {
                        if layout.visible[j] {
                            assert!(x+w <= a || a+c <= x || y+h <= b || b+d <= y, "{preset:?} {i} {j}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn all_three_workspace_presets_produce_valid_non_empty_player_rects() {
        let cfg = WorkspaceLayoutConfig::default();
        for preset in WorkspacePreset::ALL {
            let layout = HubLayout::for_viewport_with([1600.0, 900.0], preset, &cfg);
            assert!(layout.visible[2], "{preset:?} must always show player");
            assert!(layout.cards[2][2] > 300.0 && layout.cards[2][3] > 300.0);
        }
    }

    #[test]
    fn swap_entities_permutes_world_rects() {
        let mut cfg = WorkspaceLayoutConfig::default();
        let before = HubLayout::for_viewport_with([1600.0, 900.0], WorkspacePreset::Listening, &cfg);
        cfg.grid_mut(WorkspacePreset::Listening).swap_entities(0, 1);
        let after = HubLayout::for_viewport_with([1600.0, 900.0], WorkspacePreset::Listening, &cfg);
        assert_eq!(after.cards[0], before.cards[1]);
        assert_eq!(after.cards[1], before.cards[0]);
    }
}
