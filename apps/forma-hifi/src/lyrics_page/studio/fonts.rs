//! Register the display faces inside the player. Never install fonts globally.
use super::LyricStyle;
use gpui::{FontFallbacks, FontWeight, TextStyle, Window};
use std::{collections::BTreeMap, fmt::Write, sync::OnceLock};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LyricFont {
    #[default]
    Auto,
    Sans,
    Light,
    Round,
    Marker,
    Display,
}

impl LyricFont {
    pub(crate) const PICKS: [Self; 6] = [
        Self::Auto,
        Self::Marker,
        Self::Display,
        Self::Light,
        Self::Round,
        Self::Sans,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Auto => crate::i18n::text("随主题", "Auto"),
            Self::Sans => crate::i18n::text("黑体", "Sans"),
            Self::Light => crate::i18n::text("细黑", "Light"),
            Self::Round => crate::i18n::text("圆体", "Round"),
            Self::Marker => crate::i18n::text("漫黑", "Ink"),
            Self::Display => crate::i18n::text("黄油体", "Display"),
        }
    }
    fn id(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Sans => "sans",
            Self::Light => "light",
            Self::Round => "round",
            Self::Marker => "marker",
            Self::Display => "display",
        }
    }
    pub(crate) fn from_id(name: &str) -> Self {
        // Earlier presets using calligraphy and serif faces follow the
        // theme from now on. Keep the remaining per-scene settings intact.
        Self::PICKS
            .into_iter()
            .find(|v| v.id() == name)
            .unwrap_or_default()
    }
}

#[derive(Default)]
pub(crate) struct StageFonts(BTreeMap<&'static str, LyricFont>);

impl StageFonts {
    pub(crate) fn get(&self, style: LyricStyle) -> LyricFont {
        self.0.get(style.id()).copied().unwrap_or_default()
    }
    pub(crate) fn set(&mut self, style: LyricStyle, font: LyricFont) {
        if !style.is_kinetic() {
            return;
        }
        if font == LyricFont::Auto {
            self.0.remove(style.id());
        } else {
            self.0.insert(style.id(), font);
        }
    }
    pub(crate) fn read_setting(&mut self, key: &str, value: &str) {
        if let Some(id) = key.strip_prefix("lyric_font.") {
            if let Some(style) = LyricStyle::CURATED.into_iter().find(|s| s.id() == id) {
                self.set(style, LyricFont::from_id(value));
            }
        }
    }
    pub(crate) fn write_settings(&self, out: &mut String) {
        for (key, face) in &self.0 {
            let _ = writeln!(out, "lyric_font.{key}={}", face.id());
        }
    }
}

const GOWUN: &[&str] = &["Gowun Dodum"];
const MARCK: &[&str] = &["Marck Script"];
const CAVEAT: &[&str] = &["Caveat Brush"];
const MARKER: &[&str] = &["LXGW Marker Gothic", "霞鹜漫黑", "霞鶩漫黑"];
const SLEEVE: &[&str] = &["ZCOOL QingKe HuangYou", "站酷庆科黄油体"];

pub(super) const BUNDLED: [&'static [u8]; 5] = [
    include_bytes!("../../../resources/fonts/GowunDodum-Regular.ttf"),
    include_bytes!("../../../resources/fonts/MarckScript-Regular.ttf"),
    include_bytes!("../../../resources/fonts/CaveatBrush-Regular.ttf"),
    include_bytes!("../../../resources/fonts/ZCOOLQingKeHuangYou-Regular.ttf"),
    include_bytes!("../../../resources/fonts/LXGWMarkerGothic-Regular.ttf"),
];

const BUNDLED_NAMES: [&[&str]; BUNDLED.len()] = [GOWUN, MARCK, CAVEAT, SLEEVE, MARKER];

// DirectWrite may expose only the localized alias. Resolve it once after
// registering this face, leaving unrelated scripts out of the working set.
fn resolve_family(
    system: &gpui::TextSystem,
    candidates: &'static [&'static str],
) -> Option<&'static str> {
    static SYSTEM: OnceLock<Vec<String>> = OnceLock::new();
    static REGISTERED: [OnceLock<Option<&'static str>>; BUNDLED.len()] =
        [const { OnceLock::new() }; BUNDLED.len()];
    if let Some(index) = BUNDLED_NAMES.iter().position(|names| *names == candidates) {
        return *REGISTERED[index].get_or_init(|| {
            if let Err(error) = system.add_fonts(vec![std::borrow::Cow::Borrowed(BUNDLED[index])]) {
                eprintln!("Could not load lyric font: {error}");
            }
            installed_family(&system.all_font_names(), candidates)
        });
    }
    installed_family(SYSTEM.get_or_init(|| system.all_font_names()), candidates)
}

pub(crate) fn display_family(system: &gpui::TextSystem, style: LyricStyle) -> Option<&'static str> {
    let (candidates, _) = east_asian_face(style, LyricFont::Auto, true);
    resolve_family(system, candidates)
}

const SANS: &[&str] = &[
    "Noto Sans SC",
    "思源黑体 CN",
    "Source Han Sans SC",
    "Microsoft YaHei UI",
    "微软雅黑 UI",
    "Microsoft YaHei",
    "微软雅黑",
    "PingFang SC",
    "苹方-简",
    "Noto Sans CJK SC",
];
const JP_SANS: &[&str] = &[
    "Yu Gothic",
    "游ゴシック",
    "Hiragino Kaku Gothic ProN",
    "Noto Sans JP",
    "Noto Sans CJK JP",
    "Meiryo",
    "メイリオ",
];
const GOTHIC: &[&str] = &[
    "DengXian",
    "等线",
    "Hiragino Sans",
    "Hiragino Kaku Gothic ProN",
];
const ROUND: &[&str] = &[
    "YouYuan",
    "幼圆",
    "Hiragino Maru Gothic ProN",
    "Yuanti SC",
    "圆体-简",
    "STXihei",
    "华文细黑",
];
const JP_ROUND: &[&str] = &[
    "Hiragino Maru Gothic ProN",
    "ヒラギノ丸ゴ ProN",
    "Yu Gothic Light",
    "游ゴシック Light",
];

fn installed_family<'a>(families: &[String], list: &'a [&'a str]) -> Option<&'a str> {
    list.iter()
        .copied()
        .find(|s| families.binary_search_by(|n| n.as_str().cmp(s)).is_ok())
}

fn east_asian_face(
    style: LyricStyle,
    choice: LyricFont,
    hero: bool,
) -> (&'static [&'static str], FontWeight) {
    match choice {
        LyricFont::Auto => match style {
            LyricStyle::Cut if !hero => (GOTHIC, FontWeight::NORMAL),
            LyricStyle::Roma | LyricStyle::Cut | LyricStyle::Album => (SLEEVE, FontWeight::NORMAL),
            LyricStyle::Mad => (SANS, FontWeight::BLACK),
            LyricStyle::Coast
            | LyricStyle::Orbit
            | LyricStyle::Journal
            | LyricStyle::Scatter
            | LyricStyle::Monet
            | LyricStyle::Mirror => (MARKER, FontWeight::NORMAL),
            LyricStyle::Inversion if hero => (SANS, FontWeight::BOLD),
            LyricStyle::Inversion => (SANS, FontWeight::MEDIUM),
            LyricStyle::Strings => (ROUND, FontWeight::NORMAL),
            _ => (SANS, FontWeight::NORMAL),
        },
        LyricFont::Sans if hero => (SANS, FontWeight::BOLD),
        LyricFont::Sans => (SANS, FontWeight::MEDIUM),
        LyricFont::Light => (GOTHIC, FontWeight::LIGHT),
        LyricFont::Round => (ROUND, FontWeight::NORMAL),
        LyricFont::Marker => (MARKER, FontWeight::NORMAL),
        LyricFont::Display => (SLEEVE, FontWeight::NORMAL),
    }
}

// Inspect the complete lyric once. A line break must not change the
// language of either half. Keep script detection identical during fitting.
pub(super) fn probe(text: &str) -> gpui::SharedString {
    text.chars()
        .filter(|c| c.is_alphabetic())
        .take(192)
        .collect::<String>()
        .into()
}

pub(super) fn hangul(c: char) -> bool {
    matches!(c, '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}' | '\u{a960}'..='\u{a97f}' | '\u{ac00}'..='\u{d7ff}')
}

// Pick a family for the entire phrase before splitting it into words.
// Poster type has no kana. The multilingual gothic has the same weight
// across kana, traditional Chinese, Cyrillic and mixed-script phrases.
fn phrase_family(
    text: &str,
    style: LyricStyle,
    cjk: &'static [&'static str],
) -> &'static [&'static str] {
    if text.chars().any(hangul) {
        return GOWUN;
    }
    if text.chars().any(|c| matches!(c,'ぁ'..='ヿ'|'ｦ'..='ﾟ')) {
        return MARKER;
    }
    if text.chars().any(super::timing::cjk) {
        return cjk;
    }
    if style == LyricStyle::Journal {
        return MARKER;
    }
    if text.chars().any(|c| matches!(c, '\u{0400}'..='\u{052f}')) {
        return MARCK;
    }
    if text
        .chars()
        .all(|c| !c.is_alphabetic() || matches!(c, 'A'..='Z' | 'a'..='z' | 'À'..='ɏ' | 'Ḁ'..='ỿ'))
    {
        return if style == LyricStyle::Roma {
            MARCK
        } else {
            CAVEAT
        };
    }
    MARKER
}

pub(crate) fn specimen(
    window: &Window,
    style: LyricStyle,
    choice: LyricFont,
    line: &str,
) -> gpui::Font {
    typeface(window, style, choice, true, &probe(line), line.is_ascii()).font()
}

fn preferred_family(
    style: LyricStyle,
    choice: LyricFont,
    cjk: &'static [&'static str],
    probe: &str,
    latin: bool,
) -> &'static [&'static str] {
    let japanese = probe.chars().any(|c| matches!(c,'ぁ'..='ヿ'|'ｦ'..='ﾟ'));
    if choice == LyricFont::Auto
        && matches!(
            style,
            LyricStyle::Roma
                | LyricStyle::Coast
                | LyricStyle::Orbit
                | LyricStyle::Journal
                | LyricStyle::Monet
                | LyricStyle::Scatter
        ) {
        phrase_family(probe, style, cjk)
    } else if probe.chars().any(hangul) {
        GOWUN
    } else if japanese {
        if cjk == ROUND {
            JP_ROUND
        } else if cjk == MARKER || cjk == SLEEVE {
            MARKER
        } else {
            JP_SANS
        }
    } else if latin && choice == LyricFont::Auto {
        match style {
            LyricStyle::Album | LyricStyle::Cut => SLEEVE,
            LyricStyle::Mad => &["Arial Black", "Impact", "Segoe UI Black", "Segoe UI"],
            LyricStyle::Mirror => MARCK,
            LyricStyle::Strings => &["Century Gothic", "Avenir Next", "Segoe UI"],
            _ => &["DIN Next LT Pro", "Bahnschrift", "Helvetica Neue", "Arial"],
        }
    } else {
        cjk
    }
}

pub(crate) const SPECIMEN_LINES: [(&str, f32); 4] = [
    ("沿着海风，写一封信", 25.),
    ("風のゆくえ", 17.),
    ("A letter on the tide", 20.),
    ("바람의 편지", 16.),
];

/// Register only the faces used by the four-line settings specimen. DirectWrite
/// also builds Unicode fallback maps on first use. Prime those on a worker
/// using its own line cache and the app's shared font cache.
#[cfg(windows)]
pub(crate) fn prepare_specimen(style: LyricStyle, choice: LyricFont, cx: &gpui::App) {
    if !style.is_kinetic() {
        return;
    }
    let system = cx.text_system().clone();
    cx.background_executor()
        .spawn(async move {
            let text = gpui::WindowTextSystem::new(system);
            let fonts = SPECIMEN_LINES.map(|(line, _)| {
                resolve_face(
                    &text, TextStyle::default(), style, choice, true, &probe(line), line.is_ascii(),
                ).font()
            });
            // Adding a face invalidates the font ID cache. Resolve after
            // all four lines have registered their families.
            for face in fonts {
                text.resolve_font(&face);
            }
        })
        .detach();
}

pub(super) fn typeface(
    window: &Window,
    style: LyricStyle,
    choice: LyricFont,
    hero: bool,
    probe: &gpui::SharedString,
    latin: bool,
) -> TextStyle {
    resolve_face(window.text_system(), window.text_style(), style, choice, hero, probe, latin)
}

fn resolve_face(
    system: &gpui::WindowTextSystem,
    mut face: TextStyle,
    style: LyricStyle,
    choice: LyricFont,
    hero: bool,
    probe: &gpui::SharedString,
    latin: bool,
) -> TextStyle {
    let (cjk, weight) = east_asian_face(style, choice, hero);
    let preferred = preferred_family(style, choice, cjk, probe, latin);
    face.font_weight = weight;
    let mut stack = Vec::new();
    let mut covered = latin || probe.is_empty();
    let letters = (!covered).then(|| self::probe(probe));
    for candidates in [preferred, cjk, MARKER, JP_SANS, SANS, GOWUN] {
        // Once a run is covered, keep the system fallback stack for symbols,
        // but do not load a whole extra CJK font for a hypothetical fallback.
        if covered && !stack.is_empty() && BUNDLED_NAMES.contains(&candidates) {
            continue;
        }
        let Some(name) = resolve_family(system, candidates) else {
            continue;
        };
        if stack.contains(&name) {
            continue;
        }
        stack.push(name);
        if covered {
            continue;
        }
        let Some(probe) = &letters else {
            continue;
        };
        let covers = |name: &str| {
            let mut font = face.clone();
            font.font_family = name.to_owned().into();
            font.font_fallbacks = None;
            let line = system.shape_line(
                probe.clone(),
                gpui::px(32.),
                &[font.to_run(probe.len())],
                None,
            );
            // DirectWrite can give the same installed face different IDs
            // for a naked family and a family with a fallback stack. Check
            // consistency within the shaped run, independent of cache order.
            line.runs.first().is_some_and(|first| {
                line.runs
                    .iter()
                    .all(|r| r.font_id == first.font_id && r.glyphs.iter().all(|g| g.id.0 != 0))
            })
        };
        if covers(name) {
            stack.rotate_right(1);
            covered = true;
        }
    }
    if let Some((primary, rest)) = stack.split_first() {
        face.font_family = (*primary).into();
        face.font_fallbacks = (!rest.is_empty())
            .then(|| FontFallbacks::from_fonts(rest.iter().map(|s| s.to_string()).collect()));
    }
    face
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn art_scenes_preserve_the_typeface_throughout_a_phrase() {
        for style in LyricStyle::CURATED.into_iter().filter(|s| s.is_kinetic()) {
            let at = |hero| east_asian_face(style, LyricFont::Auto, hero);
            assert_eq!(at(true), at(false));
            assert!([MARKER, SLEEVE, SANS, GOTHIC, ROUND].contains(&at(true).0));
            for choice in LyricFont::PICKS
                .into_iter()
                .filter(|c| *c != LyricFont::Auto)
            {
                for hero in [false, true] {
                    assert_eq!(
                        east_asian_face(style, choice, hero),
                        east_asian_face(LyricStyle::Monet, choice, hero)
                    );
                }
            }
        }
    }
    #[test]
    fn display_faces_follow_the_whole_phrase() {
        for (line, coast, roma) in [
            ("回到海边", MARKER, SLEEVE),
            ("君と海へ", MARKER, MARKER),
            ("그대와 함께", GOWUN, GOWUN),
            ("海边 stay", MARKER, SLEEVE),
            ("déjà vu", CAVEAT, MARCK),
            ("Свет", MARCK, MARCK),
        ] {
            assert_eq!(
                phrase_family(&probe(line), LyricStyle::Coast, MARKER),
                coast
            );
            assert_eq!(phrase_family(&probe(line), LyricStyle::Roma, SLEEVE), roma)
        }
        assert_eq!(phrase_family("Line", LyricStyle::Journal, MARKER), MARKER)
    }
    #[test]
    fn film_fonts_are_selectable_and_portable() {
        for (style, face) in [
            (LyricStyle::Coast, LyricFont::Marker),
            (LyricStyle::Roma, LyricFont::Display),
        ] {
            assert_eq!(
                east_asian_face(style, LyricFont::Auto, true),
                east_asian_face(style, face, true)
            );
        }
        for face in LyricFont::PICKS {
            assert_eq!(LyricFont::from_id(face.id()), face)
        }
    }
    #[test]
    fn old_calligraphy_overrides_return_to_auto_without_resetting_other_themes() {
        let mut fonts = StageFonts::default();
        fonts.read_setting("lyric_font.mad", "sans");
        for old in ["kai", "song", "wenkai", "running", "brush"] {
            fonts.read_setting("lyric_font.coast", "display");
            fonts.read_setting("lyric_font.coast", old);
            assert_eq!(fonts.get(LyricStyle::Coast), LyricFont::Auto);
            assert_eq!(fonts.get(LyricStyle::Mad), LyricFont::Sans);
        }
        let mut encoded = String::new();
        fonts.write_settings(&mut encoded);
        assert_eq!(encoded, "lyric_font.mad=sans\n");
    }
    #[test]
    fn font_overrides_are_per_scene_and_round_trip_without_touching_ink() {
        let mut fonts = StageFonts::default();
        fonts.set(LyricStyle::Roma, LyricFont::Light);
        fonts.set(LyricStyle::Nebbia, LyricFont::Round);
        fonts.set(LyricStyle::Album, LyricFont::Marker);
        assert_eq!(fonts.get(LyricStyle::Monet), LyricFont::Auto);
        let mut encoded = String::new();
        fonts.write_settings(&mut encoded);
        assert_eq!(
            encoded,
            "lyric_font.album-color=marker\nlyric_font.roma=light\n"
        );
        let mut new = StageFonts::default();
        for line in encoded.lines() {
            let (k, v) = line.split_once('=').unwrap();
            new.read_setting(k, v);
        }
        new.read_setting("lyric_font.other", "sans");
        assert_eq!(new.get(LyricStyle::Monet), LyricFont::Auto);
        assert_eq!(new.get(LyricStyle::Album), LyricFont::Marker);
        assert_eq!(new.get(LyricStyle::Roma), LyricFont::Light);
        new.set(LyricStyle::Album, LyricFont::Auto);
        assert_eq!(new.get(LyricStyle::Album), LyricFont::Auto);
        assert_eq!(LyricFont::from_id("unsupported"), LyricFont::Auto);
    }
    #[test]
    fn localized_and_missing_families_follow_the_designed_order() {
        let mut local = vec!["霞鹜漫黑".into(), "等线".into(), "站酷庆科黄油体".into()];
        local.sort();
        assert_eq!(installed_family(&local, MARKER), Some("霞鹜漫黑"));
        assert_eq!(installed_family(&local, SLEEVE), Some("站酷庆科黄油体"));
        assert_eq!(installed_family(&local, SANS), None);
        assert_eq!(installed_family(&local, GOTHIC), Some("等线"));
    }
}
