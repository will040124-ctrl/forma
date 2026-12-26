//! Editing a line is one operation, including its two alternate readings.
//! Only the lead text owns the lead clock. The backing tracks stay independent.
use super::*;
use forma_ui::TextInput;
use gpui::{App, AppContext, Entity};
use std::ops::Range;

type Word = (f64, f64, String);

pub(super) struct LineEditor {
    pub(super) fields: [Entity<TextInput>; 3],
    // The single-line widget normalizes line breaks. Compare against its
    // own initial display so opening an old multiline entry edits nothing.
    initial: [String; 3],
}

pub(super) fn captions() -> [&'static str; 3] {
    [
        crate::i18n::text("原文", "Lead text"),
        crate::i18n::text("翻译", "Translation"),
        crate::i18n::text("罗马音", "Romanization"),
    ]
}

fn readings(line: &LoadedLine) -> [&str; 3] {
    [
        &line.text,
        line.translation.as_deref().unwrap_or_default(),
        line.romanization.as_deref().unwrap_or_default(),
    ]
}

impl AppState {
    pub(super) fn prepare_line_editor(&mut self, width: f32, cx: &mut Context<Self>) {
        let a = &self.workshop;
        if a.tab != Tab::Text || !self.workshop_matches() {
            return;
        }
        let Some(line) = a.lines().get(a.selected) else {
            return;
        };
        if line.text == folia_core::INTERLUDE_TEXT {
            return;
        }
        let palette = self.palette();
        let material = self.surfaces.get(crate::surface_preferences::SurfaceTarget::Search);
        if let Some(editor) = &a.editor {
            for (field, caption) in editor.fields.iter().zip(captions()) {
                field.update(cx, |input, cx| {
                    input.set_width(field_width(width, input.value()), cx);
                    input.set_palette(palette, cx);
                    input.set_surface(material, self.reduced, cx);
                    input.set_placeholder(caption, cx);
                });
            }
            return;
        }
        let values = readings(line);
        let fields = std::array::from_fn(|i| {
            let owner = cx.entity().downgrade();
            cx.new(|cx| {
                let id = gpui::ElementId::named_usize("ws:reading", i);
                let mut input = TextInput::new(id, captions()[i], palette, cx)
                    .width(field_width(width, values[i]));
                input.set_surface(material, self.reduced, cx);
                input.set_value(values[i], cx);
                input.set_on_change(move |_, _, cx| {
                    let _ = owner.update(cx, |s, cx| {
                        s.workshop.message.clear();
                        cx.notify();
                    });
                });
                input
            })
        });
        let initial = fields
            .each_ref()
            .map(|field| field.read(cx).value().to_owned());
        self.workshop.editor = Some(LineEditor { fields, initial });
    }
}

fn field_width(available: f32, value: &str) -> f32 {
    // TextInput paints a single shaped line. Give long values scrollable
    // space inside their own viewport instead of clipping the caret.
    let width = value
        .chars()
        .take(16_384)
        .map(|c| if c.is_ascii() { 9. } else { 16. })
        .sum::<f32>();
    available.max(width + 28.)
}

impl Workshop {
    pub(super) fn text_pending(&self, cx: &App) -> bool {
        let Some(editor) = &self.editor else {
            return false;
        };
        editor
            .fields
            .iter()
            .zip(&editor.initial)
            .any(|(field, original)| {
                let input = field.read(cx);
                input.is_composing() || input.value() != original
            })
    }

    // Flushed on selection, tab change, import, undo and save, including
    // export of a paused draft. Never take a partial IME composition.
    pub(super) fn finish_text(&mut self, cx: &App) -> bool {
        let Some(editor) = &self.editor else {
            return true;
        };
        if editor
            .fields
            .iter()
            .any(|field| field.read(cx).is_composing())
        {
            self.message =
                crate::i18n::text("请先完成输入法选字", "Finish composing text first.").into();
            return false;
        }
        let Some(line) = self.lines().get(self.selected) else {
            return false;
        };
        let original = readings(line);
        let values: [String; 3] = std::array::from_fn(|i| {
            let value = editor.fields[i].read(cx).value();
            if value == editor.initial[i] {
                original[i].to_owned()
            } else {
                value.to_owned()
            }
        });
        if let Err(reason) = self.apply_text(values.each_ref().map(String::as_str)) {
            self.message = reason.into();
            return false;
        }
        self.editor = None;
        true
    }

    fn apply_text(&mut self, values: [&str; 3]) -> Result<(), &'static str> {
        let Some(line) = self.lines().get(self.selected) else {
            return Ok(());
        };
        let old = readings(line);
        if values == old || line.text == folia_core::INTERLUDE_TEXT {
            return Ok(());
        }
        // Keep untouched source strings verbatim, even on legacy imports.
        for (value, before) in values.into_iter().zip(old) {
            if value != before && (value.len() > 16_384 || value.chars().any(char::is_control)) {
                return Err(crate::i18n::text(
                    "每栏限一行，最多 16 KB",
                    "Use one line per field, up to 16 KB.",
                ));
            }
        }
        let [lead, translation, romanization] = values;
        if lead.trim().is_empty() || lead.trim() == folia_core::INTERLUDE_TEXT {
            return Err(crate::i18n::text(
                "请输入原文，不能使用间奏占位符",
                "Enter lead text other than the instrumental marker.",
            ));
        }
        let words = (lead != old[0])
            .then(|| remap_words(line, lead))
            .transpose()?;
        let alternate = |text: &str| (!text.trim().is_empty()).then(|| text.to_owned());
        self.edit_line(|line| {
            if let Some(words) = words {
                line.words = words;
                line.text = lead.to_owned();
            }
            if translation != line.translation.as_deref().unwrap_or_default() {
                line.translation = alternate(translation);
            }
            if romanization != line.romanization.as_deref().unwrap_or_default() {
                line.romanization = alternate(romanization);
            }
        });
        self.glyph = None;
        self.message = crate::i18n::text("本行已写入草稿", "Line added to draft.").into();
        Ok(())
    }
}

pub(super) fn earliest_start(line: &LoadedLine) -> f64 {
    line.background_vocals
        .iter()
        .flat_map(|v| std::iter::once(v.start).chain(v.words.iter().map(|word| word.start)))
        .chain(line.words.iter().chain(&line.background).map(|word| word.0))
        .fold(line.start, f64::min)
}

/// Most importers omit spaces between timed words. Map to the actual source
/// string, accounting for those gaps without inventing additional word times.
pub(super) fn word_ranges<'a>(
    text: &str,
    words: impl IntoIterator<Item = &'a str>,
) -> Option<Vec<Range<usize>>> {
    let mut cursor = 0;
    let mut ranges = Vec::new();
    for word in words {
        if word.is_empty() {
            return None;
        }
        let start = cursor + text[cursor..].find(word)?;
        if !text[cursor..start].trim().is_empty() {
            return None;
        }
        cursor = start + word.len();
        ranges.push(start..cursor);
    }
    text[cursor..].trim().is_empty().then_some(ranges)
}

fn boundaries(text: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(folia_lyrics::graphemes(text).into_iter().map(|g| g.end))
        .collect()
}

fn incompatible_timing() -> &'static str {
    crate::i18n::text(
        "原文字时无法匹配，仍可编辑译文和罗马音",
        "The word times don’t match the lead text. You can still edit the other fields.",
    )
}

// Match the unchanged prefix/suffix in graphemes. Redistribute only the
// intervening text across the affected source spans. No fabricated times
// and no change to the line endpoints when a token disappears.
fn remap_words(line: &LoadedLine, text: &str) -> Result<Vec<Word>, &'static str> {
    if line.words.is_empty() {
        return Ok(vec![(line.start, line.end, text.to_owned())]);
    }
    let incompatible = incompatible_timing();
    let ranges =
        word_ranges(&line.text, line.words.iter().map(|w| w.2.as_str())).ok_or(incompatible)?;
    let old = boundaries(&line.text);
    let new = boundaries(text);
    let (n, m) = (old.len() - 1, new.len() - 1);
    let same = |i: usize, j: usize| line.text[old[i]..old[i + 1]] == text[new[j]..new[j + 1]];
    let mut head = 0;
    while head < n.min(m) && same(head, head) {
        head += 1;
    }
    let mut tail = 0;
    while tail < n.min(m) - head && same(n - 1 - tail, m - 1 - tail) {
        tail += 1;
    }
    let project = |i: usize| {
        if i <= head {
            i
        } else if i >= n - tail {
            m - (n - i)
        } else {
            let from = n - head - tail;
            let to = m - head - tail;
            head + ((i - head) * to + from / 2) / from
        }
    };
    let mut words = Vec::with_capacity(ranges.len());
    let mut start = 0;
    for (i, (a, b, original)) in line.words.iter().enumerate() {
        let end = if let Some(next) = ranges.get(i + 1) {
            let cut = old.binary_search(&next.start).map_err(|_| incompatible)?;
            new[project(cut)]
        } else {
            text.len()
        };
        let slice = &text[start..end];
        let token = if slice == original
            || (slice.trim() == original.trim() && slice.contains(original.as_str()))
        {
            original.as_str()
        } else {
            slice.trim()
        };
        if !token.is_empty() {
            words.push((*a, *b, token.to_owned()));
        }
        start = end;
    }
    Ok(words)
}

// Changing one glyph must not break all other words into single letters.
// A changed word splits only at the two edges of the chosen grapheme.
pub(super) fn preserve_word_groups(
    line: &LoadedLine,
    clock: &[Word],
    selected: usize,
    previous: Option<usize>,
) -> Result<Vec<Word>, &'static str> {
    if line.words.is_empty() {
        return Ok(clock.to_vec());
    }
    let ranges = word_ranges(&line.text, line.words.iter().map(|w| w.2.as_str()))
        .ok_or_else(incompatible_timing)?;
    let cuts = boundaries(&line.text);
    let mut out = Vec::with_capacity(ranges.len() + 2);
    for (range, word) in ranges.iter().zip(&line.words) {
        let (Ok(first), Ok(end)) = (
            cuts.binary_search(&range.start),
            cuts.binary_search(&range.end),
        ) else {
            return Err(incompatible_timing());
        };
        if (first..end).contains(&selected) {
            if first < selected {
                out.push((
                    word.0,
                    clock[selected - 1].1,
                    line.text[range.start..cuts[selected]].to_owned(),
                ));
            }
            out.push(clock[selected].clone());
            if selected + 1 < end {
                out.push((
                    clock[selected + 1].0,
                    word.1,
                    line.text[cuts[selected + 1]..range.end].to_owned(),
                ));
            }
        } else if previous == Some(end - 1) {
            out.push((word.0, clock[end - 1].1, word.2.clone()));
        } else {
            out.push(word.clone());
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Workshop {
        let mut w = Workshop::default();
        w.draft.lyrics = Arc::new(LoadedLyrics {
            word_timed: true,
            lines: vec![LoadedLine {
                start: 1.,
                end: 4.,
                text: "AA B\u{301}B CC".into(),
                words: vec![
                    (1., 1.875, "AA".into()),
                    (2., 2.75, "B\u{301}B".into()),
                    (3., 4., "CC".into()),
                ],
                translation: Some("T1".into()),
                romanization: Some("R1".into()),
                framing: Some(Framing::Right),
                background: vec![(0.75, 1.75, "X".into())],
                background_vocals: vec![folia_core::BackgroundVocal {
                    start: 0.75,
                    end: 1.75,
                    text: "X".into(),
                    agent_id: Some("v2".into()),
                    words: vec![folia_core::Word {
                        start: 0.5,
                        end: 1.75,
                        text: "X".into(),
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            }],
        });
        w
    }

    #[test]
    fn changing_three_readings_is_a_single_reversible_edit() {
        let mut w = fixture();
        let before = w.draft.lyrics.clone();
        w.apply_text(["AA Q\u{301}B CC", "", "R2"]).unwrap();
        let line = &w.lines()[0];
        assert_eq!(line.words[1], (2., 2.75, "Q\u{301}B".to_owned()));
        assert_eq!(line.words[0], before.lines[0].words[0]);
        assert_eq!(line.words[2], before.lines[0].words[2]);
        assert_eq!(line.background_vocals, before.lines[0].background_vocals);
        assert_eq!(line.background, before.lines[0].background);
        assert_eq!(line.framing, Some(Framing::Right));
        assert_eq!(line.translation, None);
        assert_eq!(line.romanization.as_deref(), Some("R2"));
        let after = serde_json::to_vec(&w.draft.lyrics).unwrap();
        w.undo();
        assert!(!w.dirty && !w.draft.edit_lyrics);
        assert_eq!(
            serde_json::to_vec(&w.draft.lyrics).unwrap(),
            serde_json::to_vec(&before).unwrap()
        );
        w.redo();
        assert!(w.dirty && w.draft.edit_lyrics);
        assert_eq!(serde_json::to_vec(&w.draft.lyrics).unwrap(), after);
        w.undo();
        w.apply_text(["AA B\u{301}B CC", "T2", "R1"]).unwrap();
        assert_eq!(w.lines()[0].words, before.lines[0].words);
        assert!(w.redo.is_empty());
    }

    #[test]
    fn inserting_and_removing_text_respects_outer_word_clocks() {
        let mut w = fixture();
        w.apply_text(["AA B\u{301}123B CC", "", ""]).unwrap();
        assert_eq!(w.lines()[0].words[1], (2., 2.75, "B\u{301}123B".to_owned()));
        w.apply_text(["AA CC", "", ""]).unwrap();
        assert_eq!(
            w.lines()[0].words,
            vec![(1., 1.875, "AA".into()), (3., 4., "CC".into())]
        );
        w.apply_text(["AA CC", "", ""]).unwrap();
        assert_eq!(w.undo.len(), 2);
    }

    #[test]
    fn invalid_input_and_incompatible_legacy_words_do_not_overwrite_a_line() {
        let mut w = fixture();
        for text in ["", "  ", folia_core::INTERLUDE_TEXT, "A\nB"] {
            assert!(w.apply_text([text, "", ""]).is_err());
        }
        Arc::make_mut(&mut w.draft.lyrics).lines[0].words[0].2 = "ZZ".into();
        assert!(w.apply_text(["A", "", ""]).is_err());
        w.glyph = Some(3);
        w.nudge(0.01);
        assert!(!w.dirty && w.undo.is_empty());
        w.apply_text(["AA B\u{301}B CC", "T2", "R1"]).unwrap();
        assert_eq!(w.lines()[0].words[0].2, "ZZ");
    }

    #[test]
    fn glyph_nudge_crosses_untimed_space_without_splitting_unrelated_words() {
        let mut w = fixture();
        let old = w.draft.lyrics.clone();
        w.glyph = Some(3);
        w.nudge(-0.05);
        let line = &w.lines()[0];
        assert_eq!(line.words[0], old.lines[0].words[0]);
        assert_eq!(line.words.last(), old.lines[0].words.last());
        assert_eq!(line.words[1].2, "B\u{301}");
        assert!((line.words[1].0 - 1.95).abs() < 1e-10);
        assert_eq!(line.background_vocals, old.lines[0].background_vocals);
    }

    #[test]
    fn marking_skips_rests_but_rejects_crossing_a_boundary_or_clipping_a_voice() {
        let mut w = fixture();
        Arc::make_mut(&mut w.draft.lyrics).lines.extend([
            LoadedLine {
                text: folia_core::INTERLUDE_TEXT.into(),
                start: 4.5,
                end: 6.,
                ..Default::default()
            },
            LoadedLine {
                text: "D".into(),
                start: 7.,
                end: 9.,
                ..Default::default()
            },
        ]);
        for bad in [0.25, 4.7, f64::NAN] {
            w.mark(bad, true);
            assert!(!w.dirty);
            assert_eq!(w.selected, 0);
        }
        w.mark(0.75, true);
        assert_eq!(w.selected, 2);
        assert_eq!(w.lines()[0].start, 0.75);
        assert_eq!(w.lines()[0].background_vocals[0].words[0].start, 0.25);
        w.undo();
        assert_eq!(w.selected, 0);
        assert_eq!(w.lines()[0].start, 1.);
    }

    #[test]
    fn whole_source_and_line_edits_can_be_redone_in_order() {
        let mut w = fixture();
        w.nudge(0.25);
        w.remember_draft();
        w.draft.lyrics = Arc::new(LoadedLyrics {
            word_timed: false,
            lines: vec![],
        });
        w.undo();
        assert_eq!(w.lines()[0].start, 1.25);
        w.undo();
        assert!(!w.dirty);
        w.redo();
        w.redo();
        assert!(w.dirty && w.lines().is_empty());
        w.undo();
        assert_eq!(w.lines()[0].start, 1.25);
    }
}
