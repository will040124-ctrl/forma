//! Language for built-in labels. Callers own their content and titles.
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ControlLanguage {
    #[default]
    Chinese,
    English,
    Japanese,
    German,
}

static CURRENT: AtomicU8 = AtomicU8::new(ControlLanguage::Chinese as u8);

impl ControlLanguage {
    pub const ALL: [Self; 4] = [Self::Chinese, Self::English, Self::Japanese, Self::German];

    /// Absent settings use Default (Simplified Chinese). An explicitly
    /// unsupported tag falls back to English, as do untranslated labels.
    pub fn parse(id: &str) -> Self {
        let code = id.trim().split(['-', '_']).next().unwrap_or_default();
        if code.eq_ignore_ascii_case("zh") {
            Self::Chinese
        } else if code.eq_ignore_ascii_case("ja") {
            Self::Japanese
        } else if code.eq_ignore_ascii_case("de") {
            Self::German
        } else {
            Self::English
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::Chinese => "zh-CN",
            Self::English => "en",
            Self::Japanese => "ja",
            Self::German => "de",
        }
    }

    pub const fn native_name(self) -> &'static str {
        match self {
            Self::Chinese => "简体中文",
            Self::English => "English",
            Self::Japanese => "日本語",
            Self::German => "Deutsch",
        }
    }

    pub const fn short_name(self) -> &'static str {
        match self {
            Self::Chinese => "中",
            Self::English => "EN",
            Self::Japanese => "日",
            Self::German => "DE",
        }
    }

    /// Change labels for new frames. Refresh open windows after applying.
    pub fn apply(self) {
        CURRENT.store(self as u8, Ordering::Relaxed);
    }
}

#[inline]
pub fn control_language() -> ControlLanguage {
    ControlLanguage::ALL[CURRENT.load(Ordering::Relaxed) as usize]
}

#[inline]
pub fn controls_in_english() -> bool {
    control_language() == ControlLanguage::English
}

#[inline]
pub fn control_text(zh: &'static str, en: &'static str) -> &'static str {
    let lang = control_language();
    match lang {
        ControlLanguage::Chinese => return zh,
        ControlLanguage::English => return en,
        _ => {}
    }
    let (ja, de) = match en {
        "Invalid input" => ("入力内容に誤りがあります", "Ungültige Eingabe"),
        "Command palette" => ("コマンドパレット", "Befehlspalette"),
        "Action failed" => ("操作に失敗しました", "Aktion fehlgeschlagen"),
        "Menu" => ("メニュー", "Menü"),
        "List" => ("リスト", "Liste"),
        "Progress" => ("進行状況", "Fortschritt"),
        "Unknown total" => ("合計不明", "Gesamtwert unbekannt"),
        "Choose one" => ("1つ選択", "Eine Option wählen"),
        "Invalid selection" => ("選択が無効です", "Ungültige Auswahl"),
        "Select" => ("選択", "Auswählen"),
        "Vertical slider" => ("縦スライダー", "Vertikaler Regler"),
        "Slider" => ("スライダー", "Regler"),
        "Invalid value" => ("値が無効です", "Ungültiger Wert"),
        "Previous " => ("前の", "Zurück · "),
        "Next " => ("次の", "Weiter · "),
        ", " => ("、", ", "),
        "Tabs" => ("タブ", "Registerkarten"),
        "Playback position" => ("再生位置", "Wiedergabeposition"),
        "s" => ("秒", "s"),
        "Toggle" => ("切り替え", "Umschalten"),
        _ => return en,
    };
    if lang == ControlLanguage::Japanese { ja } else { de }
}

#[cfg(test)]
mod tests {
    use super::ControlLanguage as Lang;

    #[test]
    fn locale_codes_are_stable_and_distinct() {
        for (i, lang) in Lang::ALL.into_iter().enumerate() {
            assert_eq!(lang as usize, i);
            assert_eq!(Lang::parse(lang.code()), lang);
        }
        assert_eq!(Lang::default(), Lang::Chinese);
        assert_eq!(Lang::parse("zh-Hans"), Lang::Chinese);
        assert_eq!(Lang::parse(" JA_jp "), Lang::Japanese);
        assert_eq!(Lang::parse("de-CH"), Lang::German);
        assert_eq!(Lang::parse("unknown"), Lang::English);
    }
}
