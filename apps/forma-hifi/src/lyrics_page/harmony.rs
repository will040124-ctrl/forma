//! Backing vocals retain their own onsets and releases, independent of the
//! lead. A physical lane keeps just its current shaped text and timing map.
use super::{ControlPalette, HighlightStyle, LyricStage, StyledText, div, ease, px, rgb};
use gpui::{Div, FontWeight, SharedString, prelude::*};
use std::ops::Range;

pub(super) const RELEASE: f64 = 0.20;

pub(super) struct Voice {
    index: usize,
    text: SharedString,
    glyphs: Vec<(Range<usize>, folia_lyrics::GraphemeTiming)>,
}

impl LyricStage {
    pub(super) fn harmony_line(
        &self,
        time: f64,
        palette: ControlPalette,
        animate: bool,
    ) -> Option<Div> {
        let voices = self.responses();
        let active = voices.visible(time, if animate { RELEASE } else { 0. });
        if active.is_empty() {
            return None;
        }
        let mut cache = self.voice_cache.borrow_mut();
        let primary = gpui::Hsla::from(rgb(palette.text));
        let tone = primary.blend(gpui::Hsla::from(rgb(palette.accent)).opacity(0.36));
        let mut row = div()
            .flex()
            .items_center()
            .min_w_0()
            .max_w_full()
            .gap(px(12.));
        for index in active {
            let line = &voices.lines[index];
            let slot = &mut cache[usize::from(voices.lane(index) == 3)];
            if slot.as_ref().is_none_or(|v| v.index != index) {
                let timed = line.timed();
                let glyphs = folia_lyrics::graphemes(&line.text)
                    .into_iter()
                    .zip(folia_lyrics::grapheme_timeline(&timed))
                    .collect();
                *slot = Some(Voice {
                    index,
                    text: line.text.clone().into(),
                    glyphs,
                });
            }
            let Some(voice) = slot.as_ref() else { continue };
            // Paint one shaped run. Splitting strings into word-sized divs
            // dropped spaces and broke joined scripts, punctuation and accents.
            let mut text = StyledText::new(voice.text.clone());
            let mut opacity = 1.;
            if animate {
                opacity = 1. - ease((time - line.end) / RELEASE);
                text = text.with_highlights(voice.glyphs.iter().map(|(range, clock)| {
                    let duration = (clock.end - clock.start).max(0.015);
                    let amount = ease((time - clock.start) / duration);
                    (
                        range.clone(),
                        HighlightStyle {
                            color: Some(tone),
                            fade_out: Some(0.38 * (1. - amount)),
                            ..Default::default()
                        },
                    )
                }));
            }
            row = row.child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tone)
                    .opacity(opacity)
                    .child(text),
            );
        }
        Some(row)
    }

    pub(super) fn harmony_caption(
        &self,
        time: f64,
        palette: ControlPalette,
        animate: bool,
    ) -> Option<Div> {
        let row = self.harmony_line(time, palette, animate)?;
        Some(
            div()
                .absolute()
                .top(px(8.))
                .left_0()
                .right_0()
                .px(px(12.))
                .flex()
                .justify_center()
                .child(
                    div()
                        .min_w_0()
                        .max_w_full()
                        .rounded(px(7.))
                        .px(px(10.))
                        .py(px(3.))
                        .text_size(px(13.))
                        .line_height(px(17.))
                        .bg(rgb(palette.canvas).opacity(0.77))
                        .child(row),
                ),
        )
    }
}
