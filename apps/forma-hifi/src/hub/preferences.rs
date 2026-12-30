//! The settings card and its full page share one navigation model.
//! Render only the active section. Listing a library or changing materials
//! shouldn't allocate EQ controls and meter paths on every frame.
use super::*;
use crate::i18n::text as tr;
use forma_ui::ControlFeedback;
use gpui::{AnimationExt, SpringAnimation, SpringConfig, SpringPlayback};

mod downloads;
mod materials;
mod profiles;
mod scenes;
mod sources;

const SECTIONS: [(&str, &str); 7] = [
    ("输出", "音频输出"),
    ("调音", "声音调校"),
    ("外观", "外观材质"),
    ("演出", "演出歌词"),
    ("曲库", "曲库管理"),
    ("音源", "音乐源"),
    ("下载", "下载中心"),
];

// Printed symbols stay put. A single porcelain selector runs to their left.
// The entire 38dp row stays available to the pointer.
const SECTION_ICONS: [IconKind; SECTIONS.len()] = [
    IconKind::VolumeHigh,
    IconKind::Sliders,
    IconKind::Appearance,
    IconKind::Lyrics,
    IconKind::Disc,
    IconKind::Compass,
    IconKind::Download,
];

// Short labels keep the same seven keyboard targets in narrow cards.
const SECTION_NAMES_EN: [(&str, &str, &str); SECTIONS.len()] = [
    ("Out", "Audio", "Audio output"),
    ("EQ", "Tuning", "Tuning"),
    ("UI", "Look", "Appearance"),
    ("Text", "Lyrics", "Lyrics"),
    ("Lib", "Library", "Library"),
    ("Web", "Online", "Sources"),
    ("DL", "Files", "Downloads"),
];

fn section_label(
    lang: crate::i18n::Language,
    index: usize,
    sidebar: bool,
    compact: bool,
) -> &'static str {
    let (short, full) = SECTIONS[index];
    let (tiny_en, short_en, full_en) = SECTION_NAMES_EN[index];
    if sidebar {
        crate::i18n::text_for(lang, full, full_en)
    } else {
        crate::i18n::text_for(lang, short, if compact { tiny_en } else { short_en })
    }
}

fn section_headings(lang: crate::i18n::Language) -> Vec<(usize, String)> {
    use crate::i18n::Language;
    let labels = match lang {
        Language::Chinese => ["播放", "界面", "音乐"],
        Language::English => ["Playback", "Interface", "Music"],
        Language::Japanese => ["再生", "表示", "音楽"],
        Language::German => ["Wiedergabe", "Oberfläche", "Musik"],
    };
    [0, 2, 4].into_iter().zip(labels.map(String::from)).collect()
}

pub(crate) type SettingsScrolls = [gpui::ScrollHandle; SECTIONS.len()];

// Mount once inside the selected section's stable scroll id. Repaints from
// meters, artwork and downloads must never restart the entrance.
fn entrance(id: &'static str, body: gpui::Div, reduced: bool) -> AnyElement {
    let playback = if reduced {
        SpringPlayback::Completed
    } else {
        SpringPlayback::Running
    };
    body.with_spring(
        id,
        SpringAnimation::new(SpringConfig::new(460., 43., 1.))
            .to(1.)
            .from(0.)
            .playback(playback),
        |el, t| el.opacity(0.76 + 0.24 * t.clamp(0., 1.)),
    )
    .into_any_element()
}

// Only the selection layer fades. Its bounds, the label, and the hit target
// stay fixed even when a second selection interrupts the first.
fn choice_mark(layer: gpui::Div, selected: bool, reduced: bool) -> AnyElement {
    let playback = if reduced {
        SpringPlayback::Completed
    } else {
        SpringPlayback::Running
    };
    layer
        .with_spring(
            "choice-mark",
            SpringAnimation::new(SpringConfig::new(620., 48., 1.))
                .to(if selected { 1. } else { 0. })
                .playback(playback),
            |el, t| el.opacity(t.clamp(0., 1.)),
        )
        .into_any_element()
}

const COLUMN_GAP: f32 = 14.;
const GROUP_INSET: f32 = 16.;
// Short Chinese labels fit a narrower column. Keep Western and Japanese
// controls together on one line until there is room for a second column.
fn two_columns(width: f32) -> bool {
    width >= if crate::i18n::wide() { 748. } else { 624. }
}

fn card_width(width: f32) -> f32 {
    if two_columns(width) {
        (width - COLUMN_GAP) * 0.5
    } else {
        width
    }
}

// Leave enough space beside a 74 px switch for the longest source and
// desktop captions. Stacked pages keep their original compact controls.
fn large_switches(width: f32) -> bool {
    two_columns(width) && card_width(width) >= if crate::i18n::wide() { 380. } else { 308. }
}

fn scene_key_height(viewport: f32, rows: usize, compact_labels: bool) -> f32 {
    // Narrow cells can wrap a translated label. Keep both lines legible
    // there, even when that means scrolling the picker.
    if compact_labels || rows == 0 {
        return 42.;
    }
    // On short panes the heading and note take 61 px with 6 px gaps.
    // Leave another 8 px for the bottom edge, then allow 3 px per seam.
    let room = viewport - 69. - 3. * (rows - 1) as f32;
    (room / rows as f32).floor().clamp(30., 42.)
}

struct ColumnKeys<'a> {
    window: &'a Window,
    available: f32,
    palette: ControlPalette,
    metrics: ControlMetrics,
    reduced: bool,
}

impl<'a> ColumnKeys<'a> {
    fn new(
        width: f32,
        inset: f32,
        window: &'a Window,
        palette: ControlPalette,
        metrics: ControlMetrics,
        reduced: bool,
    ) -> Self {
        Self {
            window,
            available: if two_columns(width) {
                card_width(width) - inset * 2.
            } else {
                0.
            },
            palette,
            metrics,
            reduced,
        }
    }

    fn render<const N: usize>(
        &self,
        id: &'static str,
        label: &'static str,
        choices: Vec<Chip>,
        labels: [&'static str; N],
    ) -> gpui::Stateful<gpui::Div> {
        debug_assert_eq!(choices.len(), N);
        let count = N.max(1) as f32;
        let pitch = (self.available / count).floor().min(118.);
        let keys = ChipGroup::new(id.into(), label, choices)
            .selection(ChipSelection::Single)
            .segmented(true)
            .compact(true);
        // Match the semibold advance reserved by Travel::stable_label.
        // Use GPUI's cached lines so a new translation or fallback font
        // cannot cause the last key to wrap when the selection changes.
        let mut style = self.window.text_style();
        style.font_weight = FontWeight::SEMIBOLD;
        let advances = |size| {
            labels.map(|text| {
                let run = style.to_run(text.len());
                let line = self.window.text_system().layout_line(text, px(size), &[run], None);
                f32::from(line.width).ceil()
            })
        };
        // Fixed keys reserve 6 px per side and a 1 px focus ring.
        let fits = |widths: &[f32]| widths.iter().all(|w| w + 14. <= pitch);
        let mut fixed = false;
        let keys = if self.available == 0. {
            keys
        } else if pitch >= 64. && fits(&advances(14.)) {
            fixed = true;
            keys.key_size(pitch, 40.)
        } else {
            let widths = advances(13.);
            if fits(&widths) {
                fixed = true;
                keys.key_size(pitch, 36.)
            } else {
                // Long, uneven labels can still fit at body size with the
                // standard 11 px insets and a key sized to each caption.
                keys.compact(widths.iter().sum::<f32>() + 24. * count > self.available)
            }
        };
        keys.into_animated_element(self.palette, self.metrics, self.reduced)
            .when(fixed, |d| d.flex_none().w(px(pitch * count)))
            .max_w_full()
            .self_start()
    }
}

fn column() -> gpui::Div {
    div().min_w_0().flex().flex_col().gap(px(COLUMN_GAP))
}

fn pair(width: f32, a: impl IntoElement, b: impl IntoElement) -> AnyElement {
    if two_columns(width) {
        let w = card_width(width);
        div()
            .w_full()
            .flex()
            .items_start()
            .gap(px(COLUMN_GAP))
            .child(column().w(px(w)).child(a))
            .child(column().w(px(w)).child(b))
            .into_any_element()
    } else {
        column().w_full().child(a).child(b).into_any_element()
    }
}

// Ordinary sections share the settings shell. Keep labels, keys, captions
// and grids on a common inset even when two columns stack into one.
fn group(p: ControlPalette, icon: IconKind, title: &'static str) -> gpui::Div {
    div()
        .w_full()
        .min_w_0()
        .flex_none()
        .px(px(GROUP_INSET))
        .py(px(9.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .min_w_0()
                .min_h(px(22.))
                .flex()
                .gap(px(7.))
                .items_center()
                .child(Icon::builtin(icon, 15., p.accent)
                    .alpha(0.84)
                    .relief(forma_ui::ReliefMotion::default(), p)
                    .into_element())
                .child(
                    div()
                        .min_w_0()
                        .text_size(px(13.5))
                        .line_height(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text).opacity(0.92))
                        .child(title),
                ),
        )
}

fn note(p: ControlPalette, label: impl Into<String>) -> gpui::Div {
    div()
        .min_w_0()
        .text_size(px(12.))
        .line_height(px(18.))
        .text_color(rgb(p.glass_text_muted()).opacity(0.82))
        .child(label.into())
}

fn item(p: ControlPalette, label: &'static str, control: impl IntoElement) -> gpui::Div {
    div()
        .w_full()
        .min_w_0()
        .min_h(px(30.))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(13.))
                .line_height(px(19.))
                .text_color(rgb(p.text))
                .child(label),
        )
        .child(control)
}

fn actions() -> gpui::Div {
    div()
        .min_w_0()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.))
}

fn separator(p: ControlPalette) -> gpui::Div {
    div()
        .w_full()
        .h(px(1.))
        .flex_none()
        .bg(rgba(p.elevation().hairline))
}

// Both the 34dp profile keys and the 32–35dp area keys use 13dp type.
// Measure the heaviest legend once so a selection cannot reflow its bank.
fn key_legend_width<'a>(window: &Window, names: impl IntoIterator<Item = &'a str>) -> f32 {
    let mut style = window.text_style();
    style.font_weight = FontWeight::SEMIBOLD;
    names.into_iter().fold(0_f32, |max, name| {
        let run = style.to_run(name.len());
        let line = window.text_system().layout_line(name, px(13.), &[run], None);
        max.max(f32::from(line.width).ceil())
    })
}

// One keyboard stop per choice group. Arrow movement follows the actual
// grid after reflow, with Home and End spanning every row.
#[derive(Clone, Copy)]
struct ChoiceGrid {
    prefix: &'static str,
    count: usize,
    columns: usize,
    active: usize,
    tab_stop: usize,
    centered_rows: bool,
}

impl ChoiceGrid {
    fn new(prefix: &'static str, count: usize, columns: usize, active: usize) -> Self {
        Self {
            prefix,
            count,
            columns,
            active,
            tab_stop: if active < count { active } else { 0 },
            centered_rows: false,
        }
    }

    fn centered_rows(mut self) -> Self {
        self.centered_rows = true;
        self
    }

    fn on_page(mut self, rows: std::ops::Range<usize>) -> Self {
        if !rows.contains(&self.active) {
            self.tab_stop = rows.start;
        }
        self
    }

    fn next(self, index: usize, key: &str) -> Option<usize> {
        if index >= self.count || self.columns == 0 {
            return None;
        }
        let last = self.count - 1;
        Some(match key {
            "home" => 0,
            "end" => last,
            "left" => {
                if index == 0 {
                    last
                } else {
                    index - 1
                }
            }
            "right" => (index + 1) % self.count,
            "up" | "down" if self.centered_rows => {
                // Map relative column centers between rows. In a centered
                // 3 + 2 layout the rightmost swatches remain neighbours.
                let row = index / self.columns;
                let rows = self.count.div_ceil(self.columns);
                let to = (row + if key == "up" { rows - 1 } else { 1 }) % rows;
                let from_len = (self.count - row * self.columns).min(self.columns);
                let to_len = (self.count - to * self.columns).min(self.columns);
                let col = (2 * (index % self.columns) + 1) * to_len / (2 * from_len);
                to * self.columns + col
            }
            "up" => index
                .checked_sub(self.columns)
                .unwrap_or_else(|| index + (last - index) / self.columns * self.columns),
            "down" => {
                if index + self.columns < self.count {
                    index + self.columns
                } else {
                    index % self.columns
                }
            }
            "enter" | "space" => index,
            _ => return None,
        })
    }

    fn cell(
        self,
        state: &AppState,
        index: usize,
        id: ElementId,
        title: impl Into<String>,
        cx: &mut Context<AppState>,
        choose: impl Fn(&mut AppState, usize, &mut Context<AppState>) + Clone + 'static,
    ) -> gpui::Stateful<gpui::Div> {
        let p = state.palette();
        let title: String = title.into();
        let click = choose.clone();
        let selected = self.active == index;
        // With track_focus GPUI takes the tab stop from the explicit handle.
        let focus = state
            .focus
            .get(format!("{}.{}", self.prefix, index), cx)
            .tab_stop(index == self.tab_stop);
        div()
            .id(id)
            .role(gpui::Role::RadioButton)
            .aria_label(title)
            .aria_toggled(if selected {
                gpui::Toggled::True
            } else {
                gpui::Toggled::False
            })
            .track_focus(&focus)
            .min_w_0()
            .relative()
            .flex()
            .items_center()
            .block_mouse_except_scroll()
            .cursor_pointer()
            .rounded(px(RadiusScale::CONTROL))
            .border_1()
            .border_color(rgba(0))
            .focus_visible(move |s| s.border_color(rgb(p.focus_ring)))
            .on_mouse_down(MouseButton::Left, move |_, w, cx| focus.focus(w, cx))
            .on_click(cx.listener(move |s, _, _, cx| click(s, index, cx)))
            .capture_key_down(cx.listener(move |s, event: &KeyDownEvent, w, cx| {
                let key = &event.keystroke;
                if key.modifiers.control
                    || key.modifiers.alt
                    || key.modifiers.platform
                    || key.modifiers.shift
                {
                    return;
                }
                if let Some(next) = self.next(index, &key.key) {
                    cx.stop_propagation();
                    // Capture before GPUI arms the corresponding key-up
                    // click, so Enter and Space apply the choice once.
                    w.prevent_default();
                    if !event.is_held {
                        choose(s, next, cx);
                        s.focus
                            .get(format!("{}.{}", self.prefix, next), cx)
                            .focus(w, cx);
                    }
                }
            }))
    }
}

#[cfg(test)]
mod interaction_tests {
    use super::*;

    #[test]
    fn short_scene_picker_fits_five_rows_without_squeezing_wrapped_labels() {
        assert_eq!(scene_key_height(232., 5, false), 30.);
        assert_eq!(scene_key_height(232., 5, true), 42.);
        assert_eq!(scene_key_height(232., 4, false), 38.);
        assert_eq!(scene_key_height(350., 5, false), 42.);
        assert_eq!(scene_key_height(170., 5, false), 30.);
    }

    #[test]
    fn every_locale_keeps_seven_distinct_targets_at_both_breakpoints() {
        for lang in crate::i18n::Language::ALL {
            let headings = section_headings(lang);
            assert_eq!(headings.iter().map(|(i, _)| *i).collect::<Vec<_>>(), [0, 2, 4]);
            assert!(headings.iter().all(|(_, title)| !title.is_empty()));
            for (sidebar, compact) in [(true, false), (false, false), (false, true)] {
                let labels = (0..SECTIONS.len())
                    .map(|i| section_label(lang, i, sidebar, compact))
                    .collect::<std::collections::HashSet<_>>();
                assert_eq!(labels.len(), SECTIONS.len());
                assert!(!labels.contains(""));
            }
        }
    }

    #[test]
    fn choice_navigation_handles_short_rows_and_off_page_selections() {
        let grid = ChoiceGrid::new("areas", 9, 2, 7);
        assert_eq!(grid.next(1, "up"), Some(7));
        assert_eq!(grid.next(7, "down"), Some(1));
        assert_eq!(grid.next(6, "down"), Some(8));
        assert_eq!(grid.next(8, "right"), Some(0));
        assert_eq!(grid.next(0, "left"), Some(8));
        assert_eq!(grid.next(8, "home"), Some(0));
        assert_eq!(grid.next(0, "end"), Some(8));
        assert_eq!(grid.next(0, "escape"), None);
        assert_eq!(grid.on_page(4..8).tab_stop, 7);
        assert_eq!(grid.on_page(8..9).tab_stop, 8);
        assert_eq!(grid.on_page(8..9).active, 7);
    }

    #[gpui::test]
    fn preset_reversal_preserves_velocity_and_direct_eq_input_takes_over(
        cx: &mut gpui::TestAppContext,
    ) {
        let root = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, root.path().into()));
        app.update(cx, |s, cx| {
            s.reduced = false;
            let mut dsp = s.dsp.clone();
            dsp.bands[0].gain_db = 9.;
            dsp.preamp_db = -9.;
            s.set_dsp(dsp.clone(), cx);
            s.eq_visual_gains[0].step(0.04);
            s.eq_visual_preamp.step(0.04);
            let before = (s.eq_visual_gains[0], s.eq_visual_preamp);
            assert!(before.0.velocity() > 0. && before.1.velocity() < 0.);
            dsp.bands[0].gain_db = -5.;
            dsp.preamp_db = 1.;
            s.set_dsp(dsp.clone(), cx);
            assert_eq!(s.eq_visual_gains[0].value(), before.0.value());
            assert_eq!(s.eq_visual_gains[0].velocity(), before.0.velocity());
            assert_eq!(s.eq_visual_preamp.velocity(), before.1.velocity());
            s.set_eq_band_gain(0, -5., cx);
            s.set_eq_preamp(1., cx);
            assert_eq!(s.eq_visual_gains[0].value(), -5.);
            assert_eq!(s.eq_visual_preamp.value(), 1.);
            assert_eq!(s.eq_visual_preamp.velocity(), 0.);
            s.set_eq_band_gain(0, f32::NAN, cx);
            s.set_eq_preamp(f32::INFINITY, cx);
            assert_eq!(s.dsp.bands[0].gain_db, -5.);
            assert_eq!(s.dsp.preamp_db, 1.);
            s.reduced = true;
            s.set_dsp(forma_audio::DspConfig::preset_harman(), cx);
            assert!(s.eq_visual_gains.iter().all(|mv| mv.is_settled()));
            assert!(s.eq_visual_preamp.is_settled());
        });
    }

    #[gpui::test]
    fn preamp_on_a_flat_profile_enables_the_gain_it_displays(cx: &mut gpui::TestAppContext) {
        let root = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, root.path().into()));
        app.update(cx, |s, cx| {
            s.set_dsp(forma_audio::DspConfig::preset_flat(), cx);
            s.set_eq_preamp(-4.25, cx);
            assert_eq!(s.dsp.preamp_db, -4.5);
            assert!(s.dsp.is_active(Default::default()));
            assert_eq!(s.dsp.peq_preset_name, "自定义");
            assert_eq!(s.eq_visual_preamp.value(), s.dsp.preamp_db);
            s.reset_eq_bands(cx);
            assert!(!s.dsp.is_active(Default::default()));
        });
    }

    #[gpui::test]
    fn switching_sections_cancels_dsp_drag_but_keeps_name_draft(cx: &mut gpui::TestAppContext) {
        let root = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, root.path().into()));
        app.update(cx, |s, cx| {
            let p = s.palette();
            let draft = cx.new(|cx| {
                let mut field =
                    forma_ui::TextInput::new("prefs:profile-name".into(), "档案名", p, cx);
                field.set_value("监听 A", cx);
                field
            });
            s.profile_name_input = Some(draft.clone());
            s.pick_preference(1, cx);
            s.eq_band_drag.set(Some(4));
            s.preamp_drag.set(true);
            s.pick_preference(2, cx);
            assert_eq!(s.eq_band_drag.get(), None);
            assert!(!s.preamp_drag.get());
            s.pick_preference(0, cx);
            assert_eq!(s.profile_name_input.as_ref(), Some(&draft));
            assert_eq!(draft.read(cx).value(), "监听 A");
        });
    }

    #[gpui::test]
    fn every_settings_section_retains_its_scroll_and_leaves_transport_untouched(
        cx: &mut gpui::TestAppContext,
    ) {
        let root = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, root.path().into()));
        app.update(cx, |s, cx| {
            s.snap.position = 73.5;
            let selected = s.selected;
            for i in 0..SECTIONS.len() {
                s.pick_preference(i, cx);
                assert_eq!(s.settings_scroll().offset().y, px(0.));
                s.settings_scroll()
                    .set_offset(gpui::point(px(0.), px(-10. - i as f32 * 30.)));
            }
            for (n, i) in [0, 2, 6, 3, 4, 1, 5, 6, 6, 0].into_iter().enumerate() {
                s.reduced = n % 2 == 0;
                s.pick_preference(i, cx);
                assert_eq!(s.settings_section, i);
                assert_eq!(s.settings_scroll().offset().y, px(-10. - i as f32 * 30.));
                assert_eq!(s.snap.position, 73.5);
                assert_eq!(s.selected, selected);
            }
            s.pick_preference(SECTIONS.len(), cx);
            assert_eq!(s.settings_section, 0);
        });
    }
}

impl AppState {
    pub(crate) fn settings_scroll(&self) -> &gpui::ScrollHandle {
        &self.settings_scrolls[self.settings_section.min(SECTIONS.len() - 1)]
    }

    fn pref_row(&self, key: &str, cx: &mut Context<Self>) -> gpui::Div {
        self.settings_focus_row("hub", key, cx).flex().flex_col()
    }

    pub(in crate::hub) fn pick_preference(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= SECTIONS.len() || self.settings_section == index {
            return;
        }
        // Do not drop a device-name draft when browsing another category.
        // Its owner clears the input when the actual profile changes.
        self.reveal_device_profiles = false;
        self.cancel_eq_drag();
        for drag in &self.glass_drags {
            drag.set(false);
        }
        self.settings_section = index;
        cx.notify();
    }

    // Commands inside a section disappear after activation. Hand focus to
    // the persistent navigation so the next arrow or Tab has a live target.
    fn open_preference(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.pick_preference(index, cx);
        self.focus.get("prefs.nav", cx).focus(w, cx);
    }

    pub(super) fn settings_nav(&mut self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        self.section_tabs(width, false, cx)
    }

    pub(super) fn settings_sidebar(&mut self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        self.section_tabs(width, true, cx)
    }

    pub(super) fn settings_title(&self) -> &'static str {
        let index = self.settings_section.min(SECTIONS.len() - 1);
        section_label(crate::i18n::current(), index, true, false)
    }

    fn section_tabs(&self, width: f32, sidebar: bool, cx: &mut Context<Self>) -> AnyElement {
        let language = crate::i18n::current();
        let labels = (0..SECTIONS.len())
            .map(|index| section_label(language, index, sidebar, width < 612.).to_owned())
            .collect();
        let nav = Tabs::new(
            "prefs:nav".into(),
            labels,
            self.settings_section,
            &self.focus.get("prefs.nav", cx),
            |s: &mut Self, i, _, cx| {
                s.pick_preference(i, cx);
            },
        )
        .reduced_motion(self.reduced);
        let nav = if sidebar {
            nav.porcelain_selector()
                .leading(SECTION_ICONS.into_iter()
                    .map(|kind| Some(TabLeading::Icon(IconSource::builtin(kind))))
                    .collect())
                .section_headings(section_headings(language))
        } else {
            nav.variant(TabsVariant::Navigation).show_marker(false)
        };
        let mut metrics = self.metrics();
        if !sidebar && width < 365. {
            metrics.body_size = 11.5;
        }
        div()
            .w(px(width))
            .flex_none()
            .child(
                nav.into_element(self.palette(), metrics, cx)
                    .aria_label(tr("设置", "Settings")),
            )
            .into_any_element()
    }

    pub(super) fn render_settings_body(
        &mut self,
        width: f32,
        height: f32,
        p: ControlPalette,
        metrics: ControlMetrics,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let index = self.settings_section;
        let page = match index {
            1 => column()
                .w_full()
                .child(self.render_dsp_controls("hub", width, cx))
                .child(self.pref_row("tuning", cx).child(self.device_tuning_header(p, metrics, cx)))
                .into_any_element(),
            2 => self.appearance_preferences(width, height, p, metrics, window, cx),
            3 => self.scene_preferences(width, height, p, metrics, window, cx),
            4 => self.library_preferences(width, p, metrics, window, cx),
            5 => self.source_preferences(width, p, metrics, window, cx),
            6 => self.download_preferences(width, p, metrics, cx),
            _ => {
                let out = Button::new("prefs:details".into(), tr("输出详情", "Output details"))
                    .leading_icon(IconSource::builtin(IconKind::WaveScan), 14.)
                    .variant(ButtonVariant::Tinted)
                    .focus(&self.focus.get("hub.tool.out", cx))
                    .on_click(cx.listener(|s, _, _, cx| {
                        let trigger = s.focus.get("hub.tool.out", cx);
                        s.dialog_focus_pending = true;
                        s.overlay.update(cx, |o, cx| o.open(&trigger, cx));
                        cx.notify();
                    }))
                    .into_animated_element(p, metrics, self.reduced);
                let output = column()
                    .w_full()
                    .child(self.render_output_settings("hub", width, out, cx))
                    .child(
                        note(p, if self.audio_output.requires_exclusive() {
                            tr("仅按原采样率和足够的位深打开独占设备。条件不满足时暂停。音量和调音设置保持不变。", "Exclusive playback requires the original sample rate and enough bit depth. Playback pauses if either is unavailable. Volume and tuning stay unchanged.")
                        } else if self.audio_output.mode == forma_audio::OutputMode::Exclusive {
                            tr("PCM 独占失败时会尝试共享输出。DoP 直通中断且无法恢复独占时，播放会暂停。", "PCM falls back to shared mode if exclusive access fails. DoP pauses if exclusive access cannot be restored.")
                        } else if self.audio_output.app_resample {
                            tr("采样率不同时，Forma 优先用 Sinc 转换到系统混音格式。声道或格式不兼容时由 Windows 转换。", "Forma uses sinc resampling to match the Windows mix rate. Windows handles incompatible channel layouts or formats.")
                        } else {
                            tr("允许其他应用同时播放。Windows 按系统混音格式输出。", "Other apps can play audio at the same time. Windows uses the system mix format.")
                        })
                        .px(px(16.)),
                    );
                let primary = column()
                    .w_full()
                    .child(output)
                    .child(self.device_profile_controls(width, p, metrics, window, cx))
                    .when(std::mem::take(&mut self.reveal_device_profiles), |col| {
                        // Measure output and profiles in the same layout. This
                        // also works when no display-link callback is scheduled.
                        let scroll = self.settings_scroll().clone();
                        col.on_children_prepainted(move |cards, w, cx| {
                            let [output, profiles] = cards.as_slice() else {
                                return;
                            };
                            let delta = profiles.origin.y - output.origin.y;
                            let scroll = scroll.clone();
                            w.defer(cx, move |w, _| {
                                let y = delta.min(scroll.max_offset().y).max(px(0.));
                                scroll.set_offset(gpui::point(px(0.), -y));
                                w.refresh();
                            });
                        })
                    });
                let selected = self
                    .selected
                    .filter(|_| self.now_online.is_none() && self.pending_online.is_none())
                    .and_then(|i| self.tracks.get(i).map(|t| (i, t)));
                let detail = column()
                    .w_full()
                    .when_some(selected, |d, (i, t)| {
                        d.child(
                            group(p, IconKind::Disc, tr("所选曲目", "Selected track")).child(
                                div()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .gap(px(12.))
                                    .child(self.shelf_sleeve(self.cover_of(i), Some(i), 54.))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .gap(px(4.))
                                            .child(
                                                div()
                                                    .truncate()
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_size(px(15.))
                                                    .text_color(rgb(p.text))
                                                    .child(t.title.clone()),
                                            )
                                            .child(
                                                note(
                                                    p,
                                                    format!(
                                                        "{} · {} · {}",
                                                        t.artist,
                                                        t.spec.codec.to_ascii_uppercase(),
                                                        source_resolution(&t.spec)
                                                    ),
                                                )
                                                .truncate(),
                                            ),
                                    ),
                            ),
                        )
                    })
                    .child(self.render_signal_path(None))
                    .child(self.output_explanation());
                column().w_full().child(primary).child(detail).into_any_element()
            }
        };
        let content = entrance(
            "prefs:section-in",
            div().w_full().pb(px(16.)).child(page),
            self.reduced,
        );
        div()
            .id(ElementId::named_usize("hub:settings:scroll", index))
            .relative()
            .size_full()
            .overflow_y_scroll()
            .track_scroll(self.settings_scroll())
            .child(content)
            .into_any_element()
    }

    fn appearance_preferences(
        &mut self,
        width: f32,
        height: f32,
        p: ControlPalette,
        m: ControlMetrics,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Only anticipate the other finish when the switch is on screen.
        forma_gpui::prepare_porcelain(!self.theme_light, cx);
        // Autonyms remain recognisable even in an unfamiliar interface.
        let local_width = card_width(width);
        let compact_locale = local_width < 300.;
        let row_width = (local_width - GROUP_INSET * 2.).min(460.);
        let theme_width = if local_width < 350. { 134. } else { 162. };
        // Keep the language and theme rows at their existing heights so a
        // theme change never moves either target under the pointer.
        let appearance_keys = |tabs: Tabs<Self>, span: f32, count: usize, height: f32| {
            let tabs = tabs.variant(TabsVariant::Segmented).reduced_motion(self.reduced);
            if two_columns(width) {
                tabs.key_size((span - 2.) / count as f32, height)
            } else {
                tabs
            }
        };
        let languages = crate::i18n::Language::ALL;
        let locale = Tabs::new(
            "prefs:locale".into(),
            languages
                .iter()
                .map(|lang| {
                    if compact_locale {
                        lang.short_name()
                    } else {
                        lang.native_name()
                    }
                    .to_owned()
                })
                .collect(),
            languages
                .iter()
                .position(|&lang| lang == crate::i18n::current())
                .unwrap_or(0),
            &self.focus.get("prefs.locale", cx),
            move |s: &mut Self, index, _, cx| {
                if let Some(&lang) = languages.get(index) {
                    s.set_ui_language(lang, cx);
                }
            },
        );
        let locale = appearance_keys(locale, row_width, languages.len(), 35.).into_element(p, m, cx);
        let language = group(p, IconKind::Language, tr("界面语言 / Language", "Language"))
            .child(locale.max_w(px(460.)))
            .when(compact_locale, |panel| {
                panel.child(note(p, crate::i18n::current().native_name()))
            });
        let theme = Tabs::new(
            "prefs:colors".into(),
            vec![tr("暖白", "Light").into(), tr("深色", "Dark").into()],
            usize::from(!self.theme_light),
            &self.focus.get("prefs.colors", cx),
            |s: &mut Self, i, _, cx| {
                if s.theme_light != (i == 0) {
                    s.theme_light = i == 0;
                    s.save_settings();
                    cx.refresh_windows();
                    cx.notify();
                }
            },
        );
        let theme = appearance_keys(theme, theme_width, 2, 35.).into_element(p, m, cx);
        let motion = PillSwitch::new(
            "prefs:motion".into(),
            self.reduced,
            &self.focus.get("prefs.motion", cx),
        )
        .label(tr("减少动效", "Reduce motion"))
        .large(large_switches(width))
        .reduced_motion(self.reduced)
        .on_toggle(|s: &mut Self, on, _, cx| {
            s.reduced = on;
            s.save_settings();
            // The desktop controls use the same preference but render in
            // separate windows and may otherwise keep an active transition.
            cx.refresh_windows();
            cx.notify()
        })
        .into_element(p, m, cx);
        let theme = item(
            p,
            tr("界面主题", "Theme"),
            div().w(px(theme_width)).flex_none().child(theme),
        );
        let motion = item(p, tr("减少动效", "Reduce motion"), motion);
        let mut color = group(p, IconKind::Appearance, tr("主题与动效", "Theme and motion"));
        if local_width >= if crate::i18n::wide() { 548. } else { 460. } {
            color = color.child(
                div()
                    .w_full()
                    .flex()
                    .gap(px(22.))
                    .items_center()
                    .child(div().flex_1().min_w_0().child(theme))
                    .child(
                        div()
                            .w(px(if crate::i18n::wide() { 190. } else { 142. }))
                            .child(motion),
                    ),
            );
        } else {
            color = color.child(theme).child(motion);
        }
        let name = self
            .backdrop_error
            .clone()
            .or_else(|| {
                self.backdrop_path.as_deref().map(|path| {
                    let mut label = path
                        .file_name()
                        .unwrap_or(path.as_os_str())
                        .to_string_lossy()
                        .into_owned();
                    if let Some(image) = &self.backdrop_image {
                        let size = image.size(0);
                        label.push_str(&format!(" · {} × {}", size.width.0, size.height.0));
                        if image.frame_count() > 1 {
                            label.push_str(tr(" · 动图", " · Animated"));
                        }
                    }
                    label
                })
            })
            .unwrap_or_else(|| tr("默认背景", "Default background").to_owned());
        // A two-line player bar note should still leave both document links
        // visible at desktop height. Keep language and theme targets fixed.
        let lower_group = |icon, title| {
            group(p, icon, title).when(two_columns(width), |d| d.py(px(5.)).gap(px(8.)))
        };
        let mut background = lower_group(IconKind::Image, tr("画布背景", "Background"))
            .child(note(
                p,
                if self.desktop_backdrop {
                    tr("透出 Windows 桌面", "Windows desktop").to_owned()
                } else {
                    name
                },
            ))
            .child(self.pref_row("background", cx).child(
                actions()
                    .child(
                        Button::new(
                            "prefs:wallpaper".into(),
                            if cfg!(windows) {
                                tr("选择图片或 MP4", "Choose image or MP4")
                            } else {
                                tr("选择图片或动图", "Choose image or GIF")
                            },
                        )
                        .variant(ButtonVariant::Elevated)
                        .leading_icon(IconSource::builtin(IconKind::Image), 14.)
                        .on_click(cx.listener(|s, _, window, cx| s.pick_backdrop(window, cx)))
                        .into_animated_element(p, m, self.reduced),
                    )
                    .child(
                        Button::new("prefs:reset-wallpaper".into(), tr("恢复默认", "Reset"))
                            .variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(|s, _, _, cx| s.clear_backdrop(cx)))
                            .into_animated_element(p, m, self.reduced),
                    ),
            ));
        #[cfg(windows)]
        {
            let desktop_label = tr("透出桌面", "Show desktop through window");
            let blur_label = tr("桌面模糊", "Blur desktop");
            let side_by_side = row_width >= 2. * key_legend_width(window, [desktop_label, blur_label]) + 204.;
            let desktop = self.pref_row("backdrop", cx).child(item(
                p,
                desktop_label,
                PillSwitch::new(
                    "prefs:desktop".into(),
                    self.desktop_backdrop,
                    &self.focus.get("prefs.desktop", cx),
                )
                .label(desktop_label)
                .large(large_switches(width))
                .reduced_motion(self.reduced)
                .on_toggle(|s: &mut Self, _, _, cx| s.toggle_desktop_backdrop(cx))
                .into_element(p, m, cx),
            ));
            let blur = self.pref_row("desktop-blur", cx).child(item(
                p,
                blur_label,
                PillSwitch::new(
                    "prefs:desktop-blur".into(),
                    self.surfaces.desktop_blur,
                    &self.focus.get("prefs.desktop-blur", cx),
                )
                .label(blur_label)
                .disabled(!self.desktop_backdrop)
                .large(large_switches(width))
                .reduced_motion(self.reduced)
                .on_toggle(|s: &mut Self, on, _, cx| {
                    s.surfaces.desktop_blur = on;
                    s.save_settings();
                    cx.notify();
                })
                .into_element(p, m, cx),
            )).when(!self.desktop_backdrop, |d| d.opacity(0.58));
            if side_by_side {
                background = background.child(
                    div().flex().w_full().items_center().gap(px(28.))
                        .child(div().min_w_0().flex_1().child(desktop))
                        .child(div().min_w_0().flex_1().child(blur)),
                );
            } else {
                background = background.child(desktop).child(blur);
            }
            if self
                .backdrop_path
                .as_deref()
                .is_some_and(crate::video_backdrop::is_video)
            {
                background = background.child(self.pref_row("video", cx).child(item(
                    p,
                    tr("视频省资源模式", "Save power during video playback"),
                    PillSwitch::new(
                        "prefs:video".into(),
                        self.video_backdrop_save_resources,
                        &self.focus.get("prefs.video", cx),
                    )
                    .label(tr("视频省资源模式", "Save power during video playback"))
                    .large(large_switches(width))
                    .reduced_motion(self.reduced)
                    .on_toggle(|s: &mut Self, on, _, cx| {
                        s.video_backdrop_save_resources = on;
                        s.save_settings();
                        cx.notify();
                    })
                    .into_element(p, m, cx),
                )));
            }
        }
        let display = crate::immersive::DockDisplay::ALL;
        let dock = Tabs::new(
            "prefs:dock".into(),
            display.map(|mode| mode.label().to_owned()).to_vec(),
            display
                .iter()
                .position(|mode| *mode == self.dock_display)
                .unwrap_or(0),
            &self.focus.get("prefs.dock", cx),
            move |s: &mut Self, index, _, cx| {
                s.set_dock_display(display[index]);
                s.save_settings();
                cx.notify();
            },
        );
        let dock = appearance_keys(dock, row_width, display.len(), 40.).into_element(p, m, cx);
        let mut left = column()
            .gap(px(8.))
            .child(self.pref_row("language", cx).child(language))
            .child(self.pref_row("color", cx).child(color))
            .child(self.pref_row("dock", cx).child(
                lower_group(IconKind::MiniPlayer, tr("底部播放栏", "Player bar"))
                    .child(dock.max_w(px(460.)))
                    .child(note(p, self.dock_display.description())),
            ))
            .child(background);
        #[cfg(windows)]
        if crate::desktop::settings_available(cx) {
            left = left.child(self.pref_row("desktop", cx).child(
                lower_group(
                    IconKind::MiniPlayer,
                    tr("桌面与快捷键", "Desktop and shortcuts"),
                )
                .child(
                    actions()
                        .child(
                            Button::new(
                                "prefs:hotkeys".into(),
                                tr("托盘与全局快捷键", "Tray and hotkeys"),
                            )
                            .variant(ButtonVariant::Secondary)
                            .on_click(|_, _, cx| crate::desktop::open_settings(cx))
                            .into_animated_element(p, m, self.reduced),
                        )
                        .child(
                            Button::new(
                                "prefs:mini".into(),
                                if crate::desktop::mini_open(cx) {
                                    tr("关闭迷你播放器", "Close mini player")
                                } else {
                                    tr("迷你播放器", "Mini player")
                                },
                            )
                            .variant(ButtonVariant::Ghost)
                            .on_click(
                                cx.listener(|_, _, win, cx| crate::desktop::toggle_mini(win, cx)),
                            )
                            .into_animated_element(p, m, self.reduced),
                        ),
                ),
            ));
        }
        let target = self.settings_surface;
        let title = tr("分区材质", "Materials by area");
        let surfaces = self.material_targets(local_width, height, p, window, cx);

        let selected = self.surfaces.get(target);
        let defaults = crate::surface_preferences::SurfacePreferences::default();
        let reset = Button::new("prefs:material-reset".into(), tr("恢复默认", "Reset"))
            .leading_icon(IconSource::builtin(IconKind::Refresh), 13.)
            .variant(ButtonVariant::Ghost)
            .disabled(selected == defaults.get(target) && !self.surfaces.is_tuned(target))
            .on_click(cx.listener(move |s, _, _, cx| {
                s.surfaces.set(target, defaults.get(target));
                s.surfaces.reset_levels(target);
                s.save_settings();
                cx.notify();
            }))
            .into_animated_element(p, m, self.reduced)
            .aria_label(tr("恢复此处默认", "Reset this area"))
            .flex_none()
            .px(px(9.))
            .py(px(5.))
            .text_size(px(12.));
        let material = group(p, IconKind::Layers, title)
            .gap(px(7.))
            .child(surfaces)
            .child(self.pref_row("reset", cx).child(item(p, target.label(), reset)))
            .child(self.material_samples(local_width, height, p, window, cx))
            .child(self.material_controls(local_width, p, m, window, cx));
        let document = |id: &'static str, label: &'static str, guide: bool| {
            Button::new(id.into(), label)
                .variant(ButtonVariant::Ghost)
                .trailing_icon(IconSource::builtin(IconKind::External))
                .on_click(cx.listener(move |s, _, _, cx| s.open_player_document(guide, cx)))
                .into_animated_element(p, m, self.reduced)
                .px(px(8.)).py(px(6.)).text_size(px(12.))
        };
        let footer = actions()
            .w_full()
            .items_center()
            .justify_between()
            .px(px(GROUP_INSET))
            .child(note(p, concat!("Forma HiFi   ", env!("CARGO_PKG_VERSION"))))
            .child(actions()
                .child(document("prefs:guide", tr("使用说明", "User guide"), true))
                .child(document("prefs:licenses", tr("第三方声明", "Third-party notices"), false)));
        column().w_full()
            .when(two_columns(width), |d| d.gap(px(8.)))
            .child(pair(width, left, material))
            .child(self.pref_row("documents", cx).child(footer))
            .into_any_element()
    }

    pub(in crate::hub) fn open_player_document(&mut self, guide: bool, cx: &mut Context<Self>) {
        use crate::i18n::Language;
        let name = if guide {
            match crate::i18n::current() {
                Language::Chinese => "使用说明.txt",
                Language::English => "Guide.en.txt",
                Language::Japanese => "Guide.ja.txt",
                Language::German => "Guide.de.txt",
            }
        } else {
            "NOTICE.txt"
        };
        let path = std::env::current_exe().ok().and_then(|exe| {
            let dir = exe.parent()?;
            let file = dir.join(name);
            if file.is_file() {
                return Some(file);
            }
            let fallback = dir.join(if guide { "使用说明.txt" } else { "NOTICE.md" });
            fallback.is_file().then_some(fallback)
        });
        if let Some(path) = path {
            cx.open_with_system(&path);
        } else {
            self.show_toast(tr("未找到随附文档，请完整解压播放器", "Document missing. Extract the complete player archive."), self.palette().error, cx);
        }
    }

    fn scene_preferences(
        &mut self,
        width: f32,
        height: f32,
        p: ControlPalette,
        m: ControlMetrics,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut scenes = group(p, IconKind::Scene, tr("演出场景", "Lyric scenes"));
        let pinned = self.track_visual.pinned();
        let local_auto = self.auto_scene.enabled && self.lyric_sources.local;
        let scope = if self.clips.scene_for(self.playback_generation).is_some() {
            tr(
                "当前为片段演出，切换场景只影响这次播放。",
                "This clip uses a saved scene. Changes apply to this playback only.",
            )
        } else if pinned {
            tr(
                "仅修改当前歌曲的演出。",
                "Changes apply to this track only.",
            )
        } else if local_auto || self.auto_scene.previewing() {
            tr(
                "自动匹配已接管本次播放，手选场景可临时预览。",
                "Auto match picked this scene. Choose another to preview it temporarily.",
            )
        } else {
            tr("选择场景作为默认演出。", "Choose a default scene.")
        };
        scenes = scenes.child(note(p, scope));
        let generation = self.playback_generation;
        let card = card_width(width);
        let min_scene = if crate::i18n::wide() { 155. } else { 125. };
        let scene_columns = (((card - 26.) / (min_scene + 6.)).floor() as usize).clamp(1, 2);
        let compact_scene = (card - 26.) < scene_columns as f32 * 192.;
        let styles = crate::lyrics_page::LyricStyle::CURATED;
        let key_height = scene_key_height(height, styles.len().div_ceil(scene_columns), compact_scene);
        if key_height < 42. {
            scenes = scenes.gap(px(6.));
        }
        let grid = ChoiceGrid::new(
            "prefs.scene",
            styles.len(),
            scene_columns,
            styles
                .iter()
                .position(|&style| style == self.lyric_style.current_scene())
                .unwrap_or(styles.len()),
        );
        let mut keys = forma_ui::KeyMatrix::new(scene_columns, key_height)
            .frameless(true)
            .reduced_motion(self.reduced);
        for (index, style) in styles.into_iter().enumerate() {
            let selected = grid.active == index;
            let control = grid.cell(
                self,
                index,
                format!("prefs:scene:{}", style.id()).into(),
                style.scene_label_zh(),
                cx,
                move |s, next, cx| {
                    if generation == s.playback_generation {
                        s.select_stage_scene(crate::lyrics_page::LyricStyle::CURATED[next], cx);
                    }
                },
            );
            let legend = |motion| div()
                .w_full()
                .min_w_0()
                .flex()
                .items_center()
                .px(px(4.))
                .gap(px(if compact_scene { 5. } else { 8. }))
                .child(
                    div()
                        .size(px((key_height - 8.).min(28.)))
                        .flex_none()
                        .child(crate::immersive::scene_sample(
                            style, true, if selected { p.accent } else { p.text_muted }, p, motion,
                        )),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(if compact_scene { 12. } else { 13. }))
                        .line_height(px(17.))
                        .child(style.name_zh()),
                );
            keys = keys.key_with_relief(control, selected, legend);
        }
        let picker = keys
            .into_element_with_rows(p, |line, row| {
                self.pref_row(&format!("scenes-{line}"), cx).child(row)
            })
            .id("prefs:scenes")
            .role(gpui::Role::RadioGroup)
            .aria_label(tr("演出场景", "Lyric scenes"));
        scenes = scenes.child(picker);
        let matching = group(p, IconKind::WaveScan, tr("自动演出", "Auto match"))
            .child(item(
                p,
                tr("根据歌曲匹配场景", "Match scenes to tracks"),
                PillSwitch::new(
                    "prefs:auto".into(),
                    self.auto_scene.enabled,
                    &self.focus.get("prefs.auto", cx),
                )
                .label(tr("自动演出匹配", "Automatically match scenes"))
                .large(large_switches(width))
                .reduced_motion(self.reduced)
                .on_toggle(|s: &mut Self, value, _, cx| s.set_auto_scene(value, cx))
                .into_element(p, m, cx),
            ))
            .child(note(
                p,
                crate::ui_format!(
                    "单曲设置优先。没有匹配结果时使用「{}」。",
                    "Track settings take priority. If there’s no match, Forma uses {}.",
                    self.track_visual.global_style().name_zh()
                ),
            ))
            .when_some(self.auto_scene.matched.filter(|_| !pinned), |d, pick| {
                d.child(note(
                    p,
                    crate::ui_format!(
                        "本次推荐 · {} · {}",
                        "Suggested · {} · {}",
                        pick.style.name_zh(),
                        pick.reason()
                    ),
                ))
            });
        let desktop = group(p, IconKind::Lyrics, tr("桌面歌词", "Desktop lyrics"))
            .child(item(
                p,
                tr("独立显示", "Show in a separate window"),
                PillSwitch::new(
                    "prefs:lyrics".into(),
                    self.desktop_lyrics.is_some(),
                    &self.focus.get("prefs.lyrics", cx),
                )
                .label(tr("桌面歌词", "Desktop lyrics"))
                .large(large_switches(width))
                .reduced_motion(self.reduced)
                .on_toggle(|s: &mut Self, _, window, cx| s.toggle_desktop_lyrics(window, cx))
                .into_element(p, m, cx),
            ))
            .when(self.desktop_lyrics.is_some(), |d| {
                d.child(item(
                    p,
                    tr("锁定并穿透鼠标", "Lock and allow clicks through"),
                    PillSwitch::new(
                        "prefs:lock".into(),
                        self.desktop_lyrics_locked,
                        &self.focus.get("prefs.lock", cx),
                    )
                    .label(tr("锁定桌面歌词", "Lock desktop lyrics"))
                    .large(large_switches(width))
                    .reduced_motion(self.reduced)
                    .on_toggle(|s: &mut Self, on, _, cx| s.set_desktop_lyrics_locked(on, cx))
                    .into_element(p, m, cx),
                ))
            })
            .when(self.desktop_lyrics_error, |d| {
                d.child(
                    note(
                        p,
                        tr(
                            "无法打开桌面歌词，请重试。",
                            "Couldn’t open desktop lyrics. Try again.",
                        ),
                    )
                    .text_color(rgb(p.error)),
                )
            });
        let mut display = group(p, IconKind::Tag, tr("歌词显示", "Lyric display"));
        for (id, title, value) in [
            (
                "prefs:translation",
                tr("译文", "Translation"),
                self.show_translation,
            ),
            (
                "prefs:romanization",
                tr("罗马音", "Romanization"),
                self.show_romanization,
            ),
            (
                "prefs:word",
                tr("逐字高亮", "Highlight each character"),
                self.word_reveal,
            ),
        ] {
            if id == "prefs:word" && self.lyric_style.is_writing() {
                continue;
            }
            let control = PillSwitch::new(id.into(), value, &self.focus.get(id, cx))
                .label(title)
                .large(large_switches(width))
                .reduced_motion(self.reduced)
                .on_toggle(move |s: &mut Self, on, _, cx| {
                    match id {
                        "prefs:translation" => s.show_translation = on,
                        "prefs:romanization" => s.show_romanization = on,
                        _ => s.word_reveal = on,
                    }
                    s.save_settings();
                    cx.notify();
                })
                .into_element(p, m, cx);
            display = display.child(self.pref_row(id, cx).child(item(p, title, control)));
        }
        let keys = ColumnKeys::new(width, GROUP_INSET, window, p, m, self.reduced);
        if self.lyric_style.is_writing() {
            let style = self.lyric_style;
            let help = if self.reduced {
                tr(
                    "已启用减少动态效果，恢复动效后使用此选择",
                    "Turn off Reduce motion to use this setting.",
                )
            } else if style == crate::lyrics_page::LyricStyle::Doom {
                tr(
                    "跟随主题时，中文保留手写笔迹，英文按词刻入墙面",
                    "By default, Chinese stays handwritten and English is etched into the wall word by word.",
                )
            } else {
                tr(
                    "跟随主题时，笔迹沿着歌声在玻璃上逐笔显现",
                    "By default, lyrics appear on the glass stroke by stroke, in time with the vocals.",
                )
            };
            display = display
                .child(note(
                    p,
                    crate::ui_format!("{} · 显字方式", "{} · Lyric reveal", style.name_zh()),
                ))
                .child(self.pref_row("reveal", cx).child(keys.render(
                    "prefs:ink",
                    tr("显字方式", "Lyric reveal"),
                    self.writing_choices(cx),
                    crate::lyric_ink::Reveal::ALL.map(|option| option.label()),
                )))
                .child(note(p, help));
        }
        let mut right = column().child(display).child(self.pref_row("desktop", cx).child(desktop));
        let style = self.lyric_style;
        if style.is_kinetic() {
            use crate::lyrics_page::{LyricFont, specimen};
            let chosen = self.lyric_fonts.get(style);
            let mut face = group(p, IconKind::Lyrics, tr("主题字体", "Theme font")).child(note(
                p,
                crate::ui_format!(
                    "{}  ·  {}，仅用于这个主题",
                    "{}  ·  {} for this theme only",
                    style.name_zh(),
                    chosen.label()
                ),
            ));
            let mut sample = div()
                .w_full()
                .py(px(11.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .items_center()
                .overflow_hidden();
            for ((line, size), color) in crate::lyrics_page::SPECIMEN_LINES
                .into_iter()
                .zip([p.text, p.accent, p.text, p.text_muted])
            {
                sample = sample.child(
                    div()
                        .max_w_full()
                        .truncate()
                        .font(specimen(window, style, chosen, line))
                        .text_size(px(size))
                        .line_height(px(size + 6.))
                        .text_color(rgb(color))
                        .child(line),
                );
            }
            face = face.child(sample);
            let choices = LyricFont::PICKS.map(|choice| {
                Chip::new(
                    choice.label(),
                    choice == chosen,
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.lyric_fonts.set(style, choice);
                        this.save_settings();
                        cx.notify();
                    }),
                )
            });
            face = face.child(self.pref_row("font", cx).child(keys.render(
                "prefs:theme-font",
                tr("当前主题的歌词字体", "Lyric font for this theme"),
                Vec::from(choices),
                LyricFont::PICKS.map(|choice| choice.label()),
            )));
            right = right.child(face);
        }
        let engine = self.theme_engine_preferences(width, p, m, window, cx);
        let selection = column().child(scenes)
            .child(self.pref_row("matching", cx).child(matching));
        let mut body = column().w_full();
        if two_columns(width) {
            body = body.child(pair(width, selection, right)).child(engine);
        } else {
            body = body.child(selection).child(engine).child(right);
        }
        body.into_any_element()
    }

    fn streaming_quality_keys(
        &self,
        id: &'static str,
        width: f32,
        p: ControlPalette,
        m: ControlMetrics,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let qualities = online_qualities();
        let choices = qualities.map(|(quality, label)| {
            Chip::new(
                label,
                self.online_quality == quality,
                cx.listener(move |s, _: &ClickEvent, _, cx| {
                    s.online_quality = quality;
                    s.save_settings();
                    cx.notify();
                }),
            )
        });
        ColumnKeys::new(width, GROUP_INSET, window, p, m, self.reduced).render(
            id,
            tr("在线音质", "Streaming quality"),
            Vec::from(choices),
            qualities.map(|(_, label)| label),
        )
    }

    fn library_preferences(
        &mut self,
        width: f32,
        p: ControlPalette,
        m: ControlMetrics,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let compact = !crate::i18n::wide() && card_width(width) < 380.;
        let pick_label = tr(if compact { "选择目录" } else { "选择文件夹" }, "Add folder");
        let pick = Button::new("prefs:pick".into(), pick_label)
            .leading_icon(IconSource::builtin(IconKind::FolderPlus), 14.)
            .variant(ButtonVariant::Secondary)
            .focus(&self.focus.get("hub.tool.pick", cx))
            .on_click(cx.listener(|s, _, w, cx| s.pick_library_folder(w, cx)))
            .into_animated_element(p, m, self.reduced)
            .when(compact, |b| b.px(px(6.)).text_size(px(12.)));
        let rescan = Button::new(
            "prefs:rescan".into(),
            if self.scan_rx.is_some() {
                tr("正在扫描", "Scanning")
            } else {
                tr("重新扫描", "Rescan")
            },
        )
        .leading_icon(IconSource::builtin(IconKind::Refresh), 14.)
        .variant(ButtonVariant::Ghost)
        .disabled(self.scan_rx.is_some())
        .focus(&self.focus.get("hub.tool.rescan", cx))
        .on_click(cx.listener(|s, _, _, cx| s.rescan_library(cx)))
        .into_animated_element(p, m, self.reduced)
        .when(compact, |b| b.px(px(6.)).text_size(px(12.)));
        let manage_label = tr("曲库管理与体检", "Manage library");
        let manage = Button::new(
            "prefs:manage".into(),
            if compact { tr("曲库管理", "Manage library") } else { manage_label },
        )
        .leading_icon(IconSource::builtin(IconKind::Sliders), 14.)
        .variant(ButtonVariant::Elevated)
        .focus(&self.focus.get("hub.tool.manage", cx))
        .on_click(cx.listener(|s, _, _, cx| {
            s.open_library_tools(crate::library_mgr::LibraryToolsTab::Folders, cx)
        }))
        .into_animated_element(p, m, self.reduced)
        .aria_label(manage_label)
        .aria_description(self.library_dir.display().to_string())
        .when(compact, |b| b.px(px(8.)).text_size(px(12.)));
        let mut figures = div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(8.))
            .py(px(3.));
        for (label, value) in [
            (tr("歌曲", "Tracks"), self.tracks.len()),
            (tr("专辑", "Albums"), self.album_shelf.len()),
            (
                "Hi-Res",
                self.tracks.iter().filter(|t| t.is_hires()).count(),
            ),
            (
                "DSD",
                self.tracks
                    .iter()
                    .filter(|t| t.spec.codec.starts_with("DSD"))
                    .count(),
            ),
        ] {
            figures = figures.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .items_start()
                    .child(
                        div()
                            .max_w_full()
                            .truncate()
                            .text_size(px(if card_width(width) < 380. { 16. } else { 19. }))
                            .text_color(rgb(p.text))
                            .font_weight(FontWeight::MEDIUM)
                            .child(value.to_string()),
                    )
                    .child(note(p, label)),
            );
        }
        let library = group(p, IconKind::Folder, tr("本地曲库", "Local library"))
            .child(figures)
            .child(note(
                p,
                crate::ui_format!(
                    "{} 个目录 · {}",
                    "Folders · {} · {}",
                    self.library_dirs.len(),
                    self.library_dir.display()
                ),
            ).truncate().text_ellipsis_middle())
            .child(self.pref_row("library", cx).child(actions().child(manage).child(pick).child(rescan)))
            .child(note(
                p,
                "FLAC · WAV · DSF / DFF · CUE · ALAC · MP3 · AAC · Opus · NCM",
            ).text_size(px(11.5)));
        let ready = self.sonic.indices().len();
        let paused = self.sonic.paused();
        let pending = self.sonic.pending();
        let failed = self.sonic.failed();
        let status = if paused {
            tr("已暂停", "Paused").to_owned()
        } else if pending > 0 {
            crate::ui_format!("待处理 {pending} 首", "Pending · {pending}")
        } else if self.tracks.len() == ready {
            tr("已完成", "Complete").to_owned()
        } else {
            tr("打开地图继续分析", "Open Music Map to resume analysis").to_owned()
        };
        let analysis = group(p, IconKind::WaveScan, tr("声音分析", "Audio analysis"))
            .child(item(
                p,
                tr("已分析", "Analyzed"),
                note(
                    p,
                    crate::ui_format!("{ready} / {} 首", "{ready} / {}", self.tracks.len()),
                ),
            ))
            .child(
                div()
                    .w_full()
                    .h(px(5.))
                    .rounded_full()
                    .bg(rgba(p.elevation().well_bg))
                    .child(
                        div()
                            .h_full()
                            .rounded_full()
                            .bg(rgb(p.accent))
                            .w(gpui::relative(
                                (ready as f32 / self.tracks.len().max(1) as f32).min(1.),
                            )),
                    ),
            )
            .child(note(
                p,
                if failed > 0 {
                    crate::ui_format!(
                        "{status} · {failed} 首分析失败",
                        "{status} · Failed · {failed}"
                    )
                } else {
                    status
                },
            ))
            .child(
                actions()
                    .child(
                        Button::new("prefs:atlas".into(), tr("音乐地图", "Music Map"))
                            .leading_icon(IconSource::builtin(IconKind::MusicMap), 15.)
                            .variant(ButtonVariant::Tinted)
                            .on_click(cx.listener(|s, _, _, cx| s.open_atlas(cx)))
                            .into_animated_element(p, m, self.reduced),
                    )
                    .when(paused || pending > 0, |d| {
                        d.child(
                            Button::new(
                                "prefs:pause".into(),
                                if paused {
                                    tr("恢复分析", "Resume analysis")
                                } else {
                                    tr("暂停分析", "Pause analysis")
                                },
                            )
                            .variant(ButtonVariant::Secondary)
                            .on_click(
                                cx.listener(move |s, _, _, cx| s.set_analysis_paused(!paused, cx)),
                            )
                            .into_animated_element(p, m, self.reduced),
                        )
                    }),
            );
        let account = group(p, IconKind::Disc, tr("在线音乐", "Streaming")).child(item(
            p,
            self.sources.name(),
            Button::new("prefs:login".into(), tr("管理音乐源", "Manage sources"))
                .variant(ButtonVariant::Ghost)
                .focus(&self.focus.get("hub.tool.login", cx))
                .on_click(cx.listener(|s, _, w, cx| s.open_preference(5, w, cx)))
                .into_animated_element(p, m, self.reduced),
        ));
        let account = account
            .child(item(
                p,
                tr("离线音乐", "Offline music"),
                Button::new("prefs:downloads".into(), tr("下载中心", "Downloads"))
                    .leading_icon(IconSource::builtin(IconKind::Download), 14.)
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(|s, _, w, cx| s.open_preference(6, w, cx)))
                    .into_animated_element(p, m, self.reduced),
            ))
            .child(note(p, tr("在线音质", "Streaming quality")))
            .child(self.streaming_quality_keys("prefs:quality", width, p, m, window, cx));
        let history = group(p, IconKind::Queue, tr("听歌历史", "Listening history"))
            .child(item(
                p,
                tr("记录播放历史", "Save listening history"),
                PillSwitch::new(
                    "prefs:history".into(),
                    !self.history_paused(),
                    &self.focus.get("prefs.history", cx),
                )
                .label(tr("记录播放历史", "Save listening history"))
                .large(large_switches(width))
                .reduced_motion(self.reduced)
                .on_toggle(|s: &mut Self, on, _, cx| {
                    if s.history_paused() == on {
                        s.toggle_history(cx);
                    }
                })
                .into_element(p, m, cx),
            ))
            .child(note(
                p,
                tr("本地和在线歌曲的播放记录保存在本机。暂停后保留已有历史。", "History for local and streamed tracks stays on this device. Pausing keeps existing entries."),
            ));
        pair(
            width,
            column().child(library).child(self.pref_row("history", cx).child(history)),
            column().child(self.pref_row("analysis", cx).child(analysis))
                .child(self.pref_row("account", cx).child(account)),
        )
    }
}
