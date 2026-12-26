//! Only display strings go through this catalog. Track metadata, lyrics,
//! custom map names, language-independent IDs and paths stay untouched.
use crate::state::AppState;
pub(crate) use forma_ui::{ControlLanguage as Language, control_language as current, controls_in_english as english};
use gpui::Context;
use std::collections::HashMap;
use std::sync::LazyLock;

const LABELS: &str = include_str!("../resources/i18n/interface.tsv");
type Labels = HashMap<(&'static str, &'static str), [&'static str; 2]>;

static TRANSLATIONS: LazyLock<Labels> = LazyLock::new(|| {
    LABELS.lines().filter_map(|line| {
        if line.is_empty() || line.starts_with('#') {
            return None;
        }
        let mut fields = line.split('\t');
        let en = fields.next()?;
        let ja = fields.next().unwrap_or("");
        let de = fields.next().unwrap_or("");
        let context = fields.next().unwrap_or("");
        Some(((en, context), [ja, de]))
    }).collect()
});

/// Long labels and English fallbacks need more horizontal space than the
/// short Chinese controls. Never use this predicate to persist the locale.
#[inline]
pub(crate) fn wide() -> bool {
    current() != Language::Chinese
}

#[inline]
pub(crate) fn text(zh: &'static str, en: &'static str) -> &'static str {
    text_for(current(), zh, en)
}

pub(crate) fn text_for(lang: Language, zh: &'static str, en: &'static str) -> &'static str {
    let index = match lang {
        Language::Chinese => return zh,
        Language::English => return en,
        Language::Japanese => 0,
        Language::German => 1,
    };
    TRANSLATIONS.get(&(en, zh)).or_else(|| TRANSLATIONS.get(&(en, "")))
        .map(|labels| labels[index])
        .filter(|label| !label.trim().is_empty())
        .unwrap_or(en)
}

// Each branch expands to a checked Rust format! with the original args.
// Evaluate only the active branch, even for side-effecting expressions.
#[macro_export]
macro_rules! ui_format {
    ($zh:literal, $en:tt $(, $($args:tt)*)?) => {
        match $crate::i18n::current() {
            $crate::i18n::Language::Chinese => format!($zh $(, $($args)*)?),
            $crate::i18n::Language::English => format!($en $(, $($args)*)?),
            $crate::i18n::Language::Japanese => forma_i18n_macros::translated_format!(ja, $en $(, $($args)*)?),
            $crate::i18n::Language::German => forma_i18n_macros::translated_format!(de, $en $(, $($args)*)?),
        }
    };
}

pub(crate) fn tracks(n: usize) -> String {
    units(n, "首", "track")
}

pub(crate) fn search_hint() -> &'static str {
    text(
        "歌曲、歌手、歌词或收藏片段",
        "Songs, artists, lyrics or clips",
    )
}

pub(crate) fn service_hint() -> &'static str {
    text(
        "登录音乐源后查看在线歌单",
        "Sign in to a music service to see your playlists.",
    )
}

pub(crate) fn signed_out() -> &'static str {
    text("未登录", "Signed out")
}

pub(crate) fn units(n: usize, zh: &str, en: &str) -> String {
    let plural = |singular, plural| if n == 1 { singular } else { plural };
    match (current(), en) {
        (Language::Chinese, _) => format!("{n} {zh}"),
        (Language::Japanese, "track") => format!("{n}曲"),
        (Language::Japanese, "album") => format!("{n}枚のアルバム"),
        (Language::Japanese, "artist") => format!("アーティスト {n}組"),
        (Language::Japanese, "region") => format!("{n}エリア"),
        (Language::German, "track") => format!("{n} Titel"),
        (Language::German, "album") => format!("{n} {}", plural("Album", "Alben")),
        (Language::German, "artist") => format!("{n} Künstler"),
        (Language::German, "region") => format!("{n} {}", plural("Region", "Regionen")),
        _ => format!("{n} {en}{}", plural("", "s")),
    }
}

pub(crate) fn month_weekday(month: u32, weekday: u32) -> String {
    let d = weekday.min(6) as usize;
    let m = month.clamp(1, 12) as usize - 1;
    match current() {
        Language::Chinese => format!("{month} 月   ·   周{}", ["一","二","三","四","五","六","日"][d]),
        Language::Japanese => format!("{month}月   ·   {}曜", ["月","火","水","木","金","土","日"][d]),
        Language::English => format!("{}   ·   {}",
            ["Jan","Feb","Mar","Apr","May","Jun","Jul","Aug","Sep","Oct","Nov","Dec"][m],
            ["Mon","Tue","Wed","Thu","Fri","Sat","Sun"][d]),
        Language::German => format!("{}   ·   {}",
            ["Jan.","Feb.","März","Apr.","Mai","Juni","Juli","Aug.","Sept.","Okt.","Nov.","Dez."][m],
            ["Mo.","Di.","Mi.","Do.","Fr.","Sa.","So."][d]),
    }
}

// Keep the control-center shortcut reversible even when the user's
// preferred interface is Japanese or German. Explicit choices reset it.
std::thread_local! {
    static RETURN_LANGUAGE: std::cell::Cell<Language> = const { std::cell::Cell::new(Language::Chinese) };
}

pub(crate) fn quick_target() -> Language {
    if english() { RETURN_LANGUAGE.get() } else { Language::English }
}

impl AppState {
    pub(crate) fn toggle_ui_language(&mut self, cx: &mut Context<Self>) {
        let previous = current();
        let next = quick_target();
        self.set_ui_language(next, cx);
        if next == Language::English {
            RETURN_LANGUAGE.set(previous);
        }
    }

    pub(crate) fn set_ui_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        let old_target = RETURN_LANGUAGE.replace(Language::Chinese);
        if lang == current() {
            if old_target != Language::Chinese {
                cx.refresh_windows();
                cx.notify();
            }
            return;
        }
        let idle = self.online_status == service_hint();
        let logged_out = self.login_status == signed_out();
        lang.apply();
        if idle {
            self.online_status = service_hint().into();
        }
        if logged_out {
            self.login_status = signed_out().into();
        }
        self.search_input
            .update(cx, |input, cx| input.set_placeholder(search_hint(), cx));
        self.save_settings();
        cx.refresh_windows();
        cx.notify();
    }
}

pub(crate) fn material_name(material: forma_ui::SurfaceMaterial) -> &'static str {
    use forma_ui::SurfaceMaterial;
    text(
        material.name_zh(),
        match material {
            SurfaceMaterial::AtmosphericSmoke => "Smoke",
            SurfaceMaterial::PrismLiquid => "Liquid prism",
            SurfaceMaterial::FlutedRibbed => "Fluted",
            SurfaceMaterial::DewFrost => "Frost",
            SurfaceMaterial::DichroicOpal => "Iridescent",
            SurfaceMaterial::CeramicMatte => "Matte ceramic",
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_has_unique_keys_and_english_fallbacks() {
        let mut seen = std::collections::HashSet::new();
        for line in LABELS.lines().filter(|s| !s.is_empty() && !s.starts_with('#')) {
            let fields = line.split('\t').collect::<Vec<_>>();
            assert!((3..=4).contains(&fields.len()), "{line}");
            let context = fields.get(3).copied().unwrap_or_default();
            assert!(seen.insert((fields[0], context)), "duplicate key {line}");
        }
        assert_eq!(text_for(Language::German, "设置", "Settings"), "Einstellungen");
        assert_eq!(text_for(Language::Japanese, "歌词", "Lyrics"), "歌詞");
        assert_eq!(text_for(Language::German, "关闭", "Close"), "Schließen");
        assert_eq!(text_for(Language::German, "近景", "Close"), "Nah");
        for lang in [Language::Japanese, Language::German] {
            assert_eq!(text_for(lang, "未收录", "Unlisted label"), "Unlisted label");
        }
    }

    #[test]
    fn templates_interpolate_original_data_and_preserve_precision() {
        let title = "夢 · Play {NAME}";
        let val = 4.236f32;
        assert_eq!(forma_i18n_macros::translated_format!(ja, "Play {title}"), "夢 · Play {NAME} を再生");
        assert!(forma_i18n_macros::translated_format!(de, "Preamp adjusted to {val:+.1} dB").contains("+4.2"));
        assert_eq!(forma_i18n_macros::translated_format!(de, "Unknown template {}", title), format!("Unknown template {title}"));
    }
}
