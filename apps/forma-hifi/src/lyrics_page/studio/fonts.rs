//! Register the display faces inside the player. Never install fonts globally.
use super::LyricStyle;
use gpui::{FontFallbacks, FontWeight, TextStyle, Window};
use std::{collections::BTreeMap, fmt::Write, sync::OnceLock};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LyricFont {
    #[default]
    Auto,
    Sans,
    Song,
    Kai,
    Running,
}

impl LyricFont {
    pub(crate) const ALL: [Self; 5] =
        [Self::Auto, Self::Sans, Self::Song, Self::Kai, Self::Running];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Auto => "随主题",
            Self::Sans => "黑体",
            Self::Song => "宋体",
            Self::Kai => "楷体",
            Self::Running => "行楷",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Sans => "sans",
            Self::Song => "song",
            Self::Kai => "kai",
            Self::Running => "running",
        }
    }

    pub(crate) fn from_id(name: &str) -> Self {
        Self::ALL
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

const INSCRIPTION: &[&str] = &["ZCOOL XiaoWei", "站酷小薇体", "站酷小薇体 常规"];
const BRUSH: &[&str] = &["Ma Shan Zheng"];
const MARKER: &[&str] = &["LXGW Marker Gothic", "霞鹜漫黑", "霞鶩漫黑"];
const SLEEVE: &[&str] = &["ZCOOL QingKe HuangYou", "站酷庆科黄油体"];

fn families(system: &gpui::TextSystem) -> &'static [String] {
    static FAMILIES: OnceLock<Vec<String>> = OnceLock::new();
    FAMILIES.get_or_init(|| {
        let fonts: [&'static [u8]; 4] = [
            include_bytes!("../../../resources/fonts/ZCOOLXiaoWei-Regular.ttf"),
            include_bytes!("../../../resources/fonts/MaShanZheng-Regular.ttf"),
            include_bytes!("../../../resources/fonts/ZCOOLQingKeHuangYou-Regular.ttf"),
            include_bytes!("../../../resources/fonts/LXGWMarkerGothic-Regular.ttf"),
        ];
        if let Err(error) =
            system.add_fonts(fonts.into_iter().map(std::borrow::Cow::Borrowed).collect())
        {
            eprintln!("Could not load lyric fonts: {error}");
        }
        system.all_font_names()
    })
}

pub(crate) fn display_family(system: &gpui::TextSystem, style: LyricStyle) -> Option<&'static str> {
    let (candidates, _) = east_asian_face(style, LyricFont::Auto, true);
    installed_family(families(system), candidates)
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
const SONG: &[&str] = &[
    "Noto Serif SC",
    "思源宋体",
    "Source Han Serif SC",
    "STZhongsong",
    "华文中宋",
    "Songti SC",
    "宋体-简",
    "SimSun",
    "宋体",
    "Noto Serif CJK SC",
];
const KAI: &[&str] = &[
    "KaiTi",
    "楷体",
    "STKaiti",
    "华文楷体",
    "Kaiti SC",
    "楷体-简",
    "AR PL UKai CN",
];
const RUNNING: &[&str] = &[
    "STXingkai",
    "华文行楷",
    "Xingkai SC",
    "行楷-简",
    "STKaiti",
    "华文楷体",
    "KaiTi",
    "楷体",
    "Kaiti SC",
];
const JP_SERIF: &[&str] = &[
    "Yu Mincho",
    "游明朝",
    "Hiragino Mincho ProN",
    "Noto Serif JP",
    "Noto Serif CJK JP",
    "MS Mincho",
    "ＭＳ 明朝",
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
// The thin strokes in these faces carry the constellation lines through
// the text. Use the regular cut: a synthesized light is fragile at card size.
const FANGSONG: &[&str] = &[
    "STFangsong",
    "华文仿宋",
    "FangSong",
    "仿宋",
    "FangSong_GB2312",
    "STSong",
    "华文宋体",
    "Songti SC",
    "宋体-简",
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
            // The cut already enlarges the main phrase. Keep the counters
            // open and the smaller supporting type quieter than the headline.
            LyricStyle::Cut if hero => (SONG, FontWeight::SEMIBOLD),
            LyricStyle::Cut => (GOTHIC, FontWeight::NORMAL),
            LyricStyle::Roma => (INSCRIPTION, FontWeight::NORMAL),
            LyricStyle::Monet => (BRUSH, FontWeight::NORMAL),
            LyricStyle::Album => (SLEEVE, FontWeight::NORMAL),
            LyricStyle::Mad => (SANS, FontWeight::BLACK),
            LyricStyle::Coast => (MARKER, FontWeight::NORMAL),
            LyricStyle::Scatter => (FANGSONG, FontWeight::NORMAL),
            LyricStyle::Inversion if hero => (SANS, FontWeight::BOLD),
            LyricStyle::Inversion => (SANS, FontWeight::MEDIUM),
            LyricStyle::Mirror => (RUNNING, FontWeight::NORMAL),
            LyricStyle::Strings => (ROUND, FontWeight::NORMAL),
            _ => (SANS, FontWeight::NORMAL),
        },
        LyricFont::Sans if hero => (SANS, FontWeight::BOLD),
        LyricFont::Sans => (SANS, FontWeight::MEDIUM),
        LyricFont::Song if hero => (SONG, FontWeight::BOLD),
        LyricFont::Song => (SONG, FontWeight::NORMAL),
        LyricFont::Kai => (KAI, FontWeight::NORMAL),
        LyricFont::Running => (RUNNING, FontWeight::NORMAL),
    }
}

pub(super) fn typeface(
    window: &Window,
    style: LyricStyle,
    choice: LyricFont,
    hero: bool,
    probe: &gpui::SharedString,
    latin: bool,
) -> TextStyle {
    let families = families(window.text_system());
    let mut face = window.text_style();
    let japanese = probe.chars().any(|c| matches!(c, 'ぁ'..='ヿ'));
    let (cjk, mut weight) = east_asian_face(style, choice, hero);
    let mut preferred = cjk;
    let serif = cjk == SONG || cjk == FANGSONG || cjk == INSCRIPTION;
    let jp = if serif { JP_SERIF } else { JP_SANS };
    if latin && choice == LyricFont::Auto {
        preferred = match style {
            LyricStyle::Coast => MARKER,
            LyricStyle::Roma => &[
                "Trajan Pro",
                "Palatino Linotype",
                "Georgia",
                "Times New Roman",
            ],
            LyricStyle::Album => SLEEVE,
            LyricStyle::Mad => &["Arial Black", "Impact", "Segoe UI Black", "Segoe UI"],
            LyricStyle::Monet | LyricStyle::Mirror => {
                face.font_style = gpui::FontStyle::Italic;
                &[
                    "Garamond",
                    "Palatino Linotype",
                    "Georgia",
                    "Times New Roman",
                ]
            }
            LyricStyle::Scatter => &[
                "Garamond",
                "Baskerville Old Face",
                "Palatino Linotype",
                "Times New Roman",
            ],
            LyricStyle::Strings => &["Century Gothic", "Avenir Next", "Segoe UI"],
            LyricStyle::Cut if hero => {
                weight = FontWeight::NORMAL;
                &[
                    "Bodoni MT",
                    "Bodoni 72",
                    "Didot",
                    "Baskerville Old Face",
                    "Times New Roman",
                ]
            }
            _ => &["DIN Next LT Pro", "Bahnschrift", "Helvetica Neue", "Arial"],
        };
    } else if japanese && cjk == BRUSH {
        preferred = KAI;
    } else if japanese && cjk == SLEEVE {
        preferred = JP_SANS;
        weight = FontWeight::BOLD;
    } else if japanese && cjk == ROUND {
        preferred = JP_ROUND;
    } else if japanese && (serif || cjk == SANS || cjk == GOTHIC) {
        // Many simplified-Chinese display fonts omit kana. Use one Japanese
        // family for the entire sentence instead of changing weight mid-word.
        preferred = jp;
    } else if japanese && cjk == RUNNING {
        preferred = KAI;
    }
    // GPUI returns localized family names on Windows. Use an installed family
    // even when the system language differs from the language of the lyrics.
    let mut stack = Vec::new();
    let companion = if cjk == RUNNING || cjk == KAI || cjk == BRUSH {
        KAI
    } else if serif {
        SONG
    } else {
        SANS
    };
    for candidates in [preferred, cjk, companion, jp, SANS] {
        if let Some(name) = installed_family(families, candidates)
            && !stack.contains(&name)
        {
            stack.push(name);
        }
    }
    face.font_weight = weight;
    // Probe the entire East Asian run once per family and shot. A subset font
    // can be installed, yet contain only a few characters from a sentence.
    // Keep the first face that shapes the run without switching families.
    if !latin && !probe.is_empty() && stack.len() > 1 {
        let covers = |name: &str| {
            let mut font = face.clone();
            font.font_family = name.to_owned().into();
            font.font_fallbacks = None;
            let line = window.text_system().shape_line(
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
        if let Some(index) = stack.iter().position(|s| covers(s)) {
            stack[..=index].rotate_right(1);
        }
    }
    if let Some((primary, rest)) = stack.split_first() {
        face.font_family = (*primary).into();
        face.font_fallbacks = (!rest.is_empty())
            .then(|| FontFallbacks::from_fonts(rest.iter().map(|s| s.to_string()).collect()));
    }
    face
}

// These XiaoWei glyphs have reversed counters. DirectWrite fills their
// entire enclosure even though shaping reports a valid glyph id. Only switch
// the affected unit, and use the same face for measurement and rasterisation.
pub(super) fn unit_face<'a>(
    window: &Window,
    face: &'a TextStyle,
    part: &str,
) -> std::borrow::Cow<'a, TextStyle> {
    if part.contains(['圃', '圊', '圄', '回', '徊', '崮', '蛔', '痼'])
        && INSCRIPTION.contains(&face.font_family.as_ref())
        && let Some(song) = installed_family(families(window.text_system()), SONG)
    {
        let mut alternate = face.clone();
        alternate.font_family = song.into();
        return std::borrow::Cow::Owned(alternate);
    }
    std::borrow::Cow::Borrowed(face)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn art_scenes_preserve_the_typeface_throughout_a_phrase() {
        for style in LyricStyle::CURATED.into_iter().filter(|s| s.is_kinetic()) {
            let at = |hero| east_asian_face(style, LyricFont::Auto, hero);
            assert_eq!(at(true), at(false));
            for choice in [
                LyricFont::Sans,
                LyricFont::Song,
                LyricFont::Kai,
                LyricFont::Running,
            ] {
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
    fn coast_and_mad_keep_independent_typefaces() {
        let mut fonts = StageFonts::default();
        fonts.read_setting("lyric_font.coast", "kai");
        fonts.read_setting("lyric_font.mad", "song");
        assert_eq!(fonts.get(LyricStyle::Coast), LyricFont::Kai);
        assert_eq!(fonts.get(LyricStyle::Mad), LyricFont::Song);
        let mut encoded = String::new();
        fonts.write_settings(&mut encoded);
        assert!(encoded.contains("lyric_font.coast=kai"));
    }

    #[test]
    fn font_overrides_are_per_scene_and_round_trip_without_touching_ink() {
        let mut fonts = StageFonts::default();
        fonts.set(LyricStyle::Roma, LyricFont::Song);
        fonts.set(LyricStyle::Nebbia, LyricFont::Song);
        fonts.set(LyricStyle::Album, LyricFont::Kai);
        assert_eq!(fonts.get(LyricStyle::Monet), LyricFont::Auto);
        let mut encoded = String::new();
        fonts.write_settings(&mut encoded);
        assert_eq!(
            encoded,
            "lyric_font.album-color=kai\nlyric_font.roma=song\n"
        );
        let mut new = StageFonts::default();
        for line in encoded.lines() {
            let (k, v) = line.split_once('=').unwrap();
            new.read_setting(k, v);
        }
        new.read_setting("lyric_font.other", "song");
        new.read_setting("lyric_font.mirror", "song");
        assert_eq!(new.get(LyricStyle::Monet), LyricFont::Auto);
        assert_eq!(new.get(LyricStyle::Album), LyricFont::Kai);
        assert_eq!(new.get(LyricStyle::Roma), LyricFont::Song);
        new.set(LyricStyle::Album, LyricFont::Auto);
        assert_eq!(new.get(LyricStyle::Album), LyricFont::Auto);
        assert_eq!(LyricFont::from_id("unsupported"), LyricFont::Auto);
    }

    #[test]
    fn localized_and_missing_families_follow_the_designed_order() {
        let mut local = vec!["华文行楷".into(), "楷体".into(), "宋体".into()];
        local.sort();
        assert_eq!(installed_family(&local, RUNNING), Some("华文行楷"));
        assert_eq!(installed_family(&local, SONG), Some("宋体"));
        assert_eq!(installed_family(&local, SANS), None);
        assert_eq!(installed_family(&["KaiTi".into()], RUNNING), Some("KaiTi"));
        assert_eq!(
            installed_family(&["华文仿宋".into()], FANGSONG),
            Some("华文仿宋")
        );
        assert_eq!(installed_family(&["等线".into()], GOTHIC), Some("等线"));
    }
}
