//! Single-line text editing state with UTF-16 bridge and IME marked text.

use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Debug, Default)]
pub struct TextEdit {
    pub content: String,
    pub selected: Range<usize>,
    pub reversed: bool,
    /// Byte range currently owned by the input method (preedit).
    pub marked: Option<Range<usize>>,
}

impl TextEdit {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cursor(&self) -> usize {
        if self.reversed {
            self.selected.start
        } else {
            self.selected.end
        }
    }

    pub fn move_to(&mut self, offset: usize) {
        let offset = offset.min(self.content.len());
        self.selected = offset..offset;
        self.reversed = false;
    }

    pub fn select_to(&mut self, offset: usize) {
        let offset = offset.min(self.content.len());
        if self.reversed {
            self.selected.start = offset;
        } else {
            self.selected.end = offset;
        }
        if self.selected.end < self.selected.start {
            self.reversed = !self.reversed;
            self.selected = self.selected.end..self.selected.start;
        }
    }

    pub fn select_all(&mut self) {
        self.selected = 0..self.content.len();
        self.reversed = false;
    }

    pub fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(index, _)| (index < offset).then_some(index))
            .unwrap_or(0)
    }

    pub fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(index, _)| (index > offset).then_some(index))
            .unwrap_or(self.content.len())
    }

    /// Replaces a UTF-16 range (or the marked range, or the selection) with
    /// committed text. Returns the new selection in bytes.
    pub fn replace_utf16(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
    ) -> Range<usize> {
        let text = sanitize(text);
        let range = range_utf16
            .map(|range| self.range_from_utf16(&range))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selected.clone());
        let range = clamp_range(&range, self.content.len());
        self.content.replace_range(range.clone(), &text);
        let cursor = range.start + text.len();
        self.selected = cursor..cursor;
        self.reversed = false;
        self.marked = None;
        self.selected.clone()
    }

    /// Replaces a range with preedit text and records it as marked.
    pub fn replace_and_mark_utf16(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        selected_utf16: Option<Range<usize>>,
    ) {
        let text = sanitize(text);
        let range = range_utf16
            .map(|range| self.range_from_utf16(&range))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selected.clone());
        let range = clamp_range(&range, self.content.len());
        self.content.replace_range(range.clone(), &text);
        if text.is_empty() {
            self.marked = None;
        } else {
            self.marked = Some(range.start..range.start + text.len());
        }
        let insertion_start = self.offset_to_utf16(range.start);
        let inserted_len = text.encode_utf16().count();
        self.selected = selected_utf16
            .map(|selected| {
                let start = insertion_start + selected.start.min(inserted_len);
                let end = insertion_start + selected.end.min(inserted_len);
                self.range_from_utf16(&(start..end))
            })
            .unwrap_or(range.start + text.len()..range.start + text.len());
        self.reversed = false;
    }

    pub fn unmark(&mut self) {
        self.marked = None;
    }

    pub fn text_for_utf16(&self, range_utf16: &Range<usize>) -> String {
        let range = self.range_from_utf16(range_utf16);
        self.content.get(range).unwrap_or("").to_string()
    }

    pub fn selected_utf16(&self) -> Range<usize> {
        self.range_to_utf16(&self.selected)
    }

    pub fn marked_utf16(&self) -> Option<Range<usize>> {
        self.marked
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    pub fn len_utf16(&self) -> usize {
        self.content.encode_utf16().count()
    }

    pub fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;
        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }
        utf8_offset
    }

    pub fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;
        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }
        utf16_offset
    }

    pub fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    pub fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range.start)..self.offset_from_utf16(range.end)
    }
}

fn sanitize(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
}

fn clamp_range(range: &Range<usize>, len: usize) -> Range<usize> {
    let start = range.start.min(len);
    let end = range.end.min(len).max(start);
    start..end
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_offsets_roundtrip_cjk_and_emoji() {
        let mut edit = TextEdit::new();
        edit.content = "界🙂a".into();
        assert_eq!(edit.len_utf16(), 4);
        assert_eq!(edit.offset_to_utf16(3), 1);
        assert_eq!(edit.offset_to_utf16(7), 3);
        assert_eq!(edit.offset_from_utf16(3), 7);
        let range = 1..3;
        let back = edit.range_from_utf16(&range);
        assert_eq!(back, 3..7);
        assert_eq!(edit.range_to_utf16(&back), range);
    }

    #[test]
    fn grapheme_boundaries_skip_zwj_sequences() {
        let mut edit = TextEdit::new();
        edit.content = "a👨‍👩‍👧‍👦b".into();
        let after_family = edit.content.len() - "b".len();
        assert_eq!(edit.next_boundary(1), after_family);
        assert_eq!(edit.previous_boundary(after_family), 1);
    }

    #[test]
    fn marked_text_is_replaced_on_commit() {
        let mut edit = TextEdit::new();
        edit.replace_and_mark_utf16(None, "ni", None);
        assert_eq!(edit.content, "ni");
        assert_eq!(edit.marked, Some(0..2));
        edit.replace_utf16(None, "你");
        assert_eq!(edit.content, "你");
        assert_eq!(edit.marked, None);
        assert_eq!(edit.selected, 3..3);
    }

    #[test]
    fn selection_direction_normalizes_and_cursor_follows() {
        let mut edit = TextEdit::new();
        edit.content = "abcdef".into();
        edit.move_to(4);
        edit.select_to(1);
        assert_eq!(edit.selected, 1..4);
        assert!(edit.reversed);
        assert_eq!(edit.cursor(), 1);
        edit.select_to(6);
        assert_eq!(edit.selected, 4..6);
        assert!(!edit.reversed);
    }

    #[test]
    fn committed_text_replaces_selection_and_sanitizes_newlines() {
        let mut edit = TextEdit::new();
        edit.content = "abcdef".into();
        edit.selected = 2..4;
        edit.replace_utf16(None, "中\n文");
        assert_eq!(edit.content, "ab中 文ef");
        assert_eq!(edit.cursor(), "ab中 文".len());
    }

    #[test]
    fn utf16_replacement_range_is_clamped() {
        let mut edit = TextEdit::new();
        edit.content = "abc".into();
        edit.replace_utf16(Some(10..20), "x");
        assert_eq!(edit.content, "abcx");
    }
}