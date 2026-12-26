//! Reading aids shared by the window and the concrete wall. Each voice owns
//! its own fallback, so a missing syllable cannot duplicate the other singer.
use super::{
    AnyElement, FontWeight, LoadedLine, LyricDisplay, LyricStage, LyricStyle, div, px, rgb,
};
use crate::lyric_ink::{Coverage, Responses};
use gpui::prelude::*;
use smallvec::SmallVec;

type Phrases<'a> = SmallVec<[&'a str; 3]>;

#[derive(Default)]
struct Readings<'a> {
    plain: Phrases<'a>,
    translation: Phrases<'a>,
    roman: Phrases<'a>,
}

impl<'a> Readings<'a> {
    fn add(&mut self, line: &'a LoadedLine, painted: bool, translation: bool, roman: bool) {
        let text = line.text.trim();
        if text.is_empty() || text == folia_core::INTERLUDE_TEXT {
            return;
        }
        if !painted && !self.plain.contains(&text) {
            self.plain.push(text);
        }
        let extra = |v: &'a str| !v.is_empty() && v != text;
        if translation
            && let Some(t) = line
                .translation
                .as_deref()
                .map(str::trim)
                .filter(|s| extra(s))
            && !self.translation.contains(&t)
        {
            self.translation.push(t);
        }
        if roman
            && let Some(r) = line
                .romanization
                .as_deref()
                .map(str::trim)
                .filter(|s| extra(s))
            && !self.translation.contains(&r)
            && !self.roman.contains(&r)
        {
            self.roman.push(r);
        }
    }
}

impl LyricStage {
    pub(crate) fn responses(&self) -> &Responses {
        self.responses.get_or_init(|| Responses::new(&self.lyrics))
    }

    fn readings(&self, time: f64, ink: Coverage, translation: bool, roman: bool) -> Readings<'_> {
        let mut out = Readings::default();
        if let Some(i) = self.lyrics.active(time) {
            let lead = &self.lyrics.lines[i];
            if time < lead.end {
                out.add(lead, ink.lead, translation, roman);
            }
        }
        let parts = self.responses();
        for (slot, i) in parts.visible(time, 0.).into_iter().enumerate() {
            out.add(&parts.lines[i], ink.answers[slot], translation, roman);
        }
        out
    }

    pub(super) fn render_ink(
        &self,
        width: f32,
        height: f32,
        time: f64,
        display: LyricDisplay,
        seek: impl Fn(f64, &mut gpui::Window, &mut gpui::App) + Clone + 'static,
    ) -> AnyElement {
        let rows = self.readings(time, display.ink, display.translation, display.romanization);
        let warm = display.style == LyricStyle::Doom;
        let plain = !rows.plain.is_empty();
        let mut stage = div()
            .id("writing-surface")
            .size_full()
            .flex()
            .justify_center()
            .overflow_hidden();
        if plain || !rows.translation.is_empty() || !rows.roman.is_empty() {
            let scale = (height * 0.024).min(width * 0.027).clamp(12.0, 22.);
            let tone = if warm { 0xfff2dc } else { 0xeef9ff };
            let row_limit =
                if height < 365. && !rows.roman.is_empty() && !rows.translation.is_empty() {
                    1
                } else {
                    2
                };
            let mut caption = div()
                .flex()
                .flex_col()
                .items_center()
                .text_center()
                .max_w(px(width * 0.94))
                .gap(px(2.))
                .rounded(px(8.))
                .bg(gpui::rgba(if warm { 0x100e0ac2 } else { 0x08161dba }))
                .px(px(scale * 0.79))
                .py(px((scale * 0.29).max(3.)));
            if plain {
                let size = (width * 0.045).min(height * 0.084).clamp(16., 36.);
                caption = caption.child(
                    div()
                        .line_clamp(3)
                        .text_size(px(size))
                        .font_weight(FontWeight::MEDIUM)
                        .line_height(px(size * 1.28))
                        .text_color(rgb(tone))
                        .child(rows.plain.join("   ·   ")),
                );
            }
            if !rows.translation.is_empty() {
                caption = caption.child(
                    div()
                        .line_clamp(row_limit)
                        .text_size(px(scale))
                        .line_height(px(scale * 1.28))
                        .text_color(rgb(tone))
                        .child(rows.translation.join("   ·   ")),
                );
            }
            if !rows.roman.is_empty() {
                let size = (scale * 0.82).max(11.);
                caption = caption.child(
                    div()
                        .line_clamp(row_limit)
                        .text_size(px(size))
                        .line_height(px(size * 1.23))
                        .text_color(rgb(if warm { 0xe7cfae } else { 0xbfdbe9 }))
                        .child(rows.roman.join("   ·   ")),
                );
            }
            stage = stage
                .when(plain, |s| s.items_center())
                .when(!plain, |s| {
                    s.items_end().pb(px((height * 0.022).clamp(2., 21.)))
                })
                .child(caption);
        }
        let lines = &self.lyrics.lines;
        let next = lines
            .iter()
            .skip(lines.partition_point(|l| l.start <= time))
            .find(|l| l.text != folia_core::INTERLUDE_TEXT && !l.text.trim().is_empty())
            .map(|l| l.start);
        stage
            .when_some(next, |s, at| {
                s.cursor_pointer().on_click(move |_, win, cx| {
                    cx.stop_propagation();
                    seek(at, win, cx);
                })
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics_page::LoadedLyrics;

    #[test]
    fn pen_visible_lyrics_are_never_reprinted_and_answers_keep_their_own_aids() {
        let stage = LyricStage::new(LoadedLyrics {
            word_timed: false,
            lines: vec![LoadedLine {
                start: 1.,
                end: 2.,
                text: "山".into(),
                translation: Some("Mountain".into()),
                romanization: Some("shān".into()),
                background_vocals: vec![folia_core::BackgroundVocal {
                    start: 1.5,
                    end: 4.,
                    text: "川".into(),
                    translation: Some("River".into()),
                    romanization: Some("chuān".into()),
                    ..Default::default()
                }],
                ..Default::default()
            }],
        });
        let both = stage.readings(1.7, Coverage::FULL, true, true);
        assert!(both.plain.is_empty());
        assert_eq!(&both.translation[..], &["Mountain", "River"]);
        assert_eq!(&both.roman[..], &["shān", "chuān"]);
        let cold = stage.readings(1.7, Coverage::default(), false, false);
        assert_eq!(&cold.plain[..], &["山", "川"]);
        assert!(cold.translation.is_empty() && cold.roman.is_empty());
        let answer = stage.readings(
            2.4,
            Coverage {
                lead: true,
                answers: [false, true],
            },
            true,
            false,
        );
        assert_eq!(&answer.plain[..], &["川"]);
        assert_eq!(&answer.translation[..], &["River"]);
        assert!(answer.roman.is_empty());
        let after = stage.readings(4.01, Coverage::default(), true, true);
        assert!(after.plain.is_empty() && after.translation.is_empty() && after.roman.is_empty());
    }
}
