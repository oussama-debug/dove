//! The text being typed, with its selection and the input method's marked (composing) range.
//! Offsets are UTF-8 bytes inside, and UTF-16 units at the input method's edge.
//! Adapted from `examples/input.rs` of the gpui crate 0.3.0 (Apache-2.0); changed: split from the
//! view, ranges kept ordered and clamped so no input method range can panic.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation as _;

#[derive(Debug, Default)]
pub struct Draft {
    text: String,
    selected: Range<usize>,
    reversed: bool,
    marked: Option<Range<usize>>,
}

impl Draft {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn selected(&self) -> Range<usize> {
        self.selected.start..self.selected.end
    }

    pub fn is_reversed(&self) -> bool {
        self.reversed
    }

    pub fn marked(&self) -> Option<Range<usize>> {
        self.marked.as_ref().map(|range| range.start..range.end)
    }

    pub fn cursor(&self) -> usize {
        if self.reversed {
            self.selected.start
        } else {
            self.selected.end
        }
    }

    pub fn selected_text(&self) -> &str {
        self.text.get(self.selected()).unwrap_or_default()
    }

    pub fn move_to(&mut self, offset: usize) {
        let offset = offset.min(self.text.len());
        self.selected = offset..offset;
        self.reversed = false;
    }

    pub fn select_to(&mut self, offset: usize) {
        let offset = offset.min(self.text.len());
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
        self.selected = 0..self.text.len();
        self.reversed = false;
    }

    pub fn previous_boundary(&self, offset: usize) -> usize {
        self.text
            .grapheme_indices(true)
            .rev()
            .find_map(|(index, _)| (index < offset).then_some(index))
            .unwrap_or(0)
    }

    pub fn next_boundary(&self, offset: usize) -> usize {
        self.text
            .grapheme_indices(true)
            .find_map(|(index, _)| (index > offset).then_some(index))
            .unwrap_or(self.text.len())
    }

    pub fn len_utf16(&self) -> usize {
        self.text.encode_utf16().count()
    }

    pub fn utf16_of(&self, offset: usize) -> usize {
        self.text
            .char_indices()
            .take_while(|(index, _)| *index < offset)
            .map(|(_, character)| character.len_utf16())
            .sum()
    }

    pub fn offset_of_utf16(&self, offset: usize) -> usize {
        let mut units = 0;
        for (index, character) in self.text.char_indices() {
            if units >= offset {
                return index;
            }
            units += character.len_utf16();
        }
        self.text.len()
    }

    pub fn utf16_range(&self, range: &Range<usize>) -> Range<usize> {
        self.utf16_of(range.start)..self.utf16_of(range.end)
    }

    pub fn range_of_utf16(&self, range: &Range<usize>) -> Range<usize> {
        let (start, end) = (range.start.min(range.end), range.start.max(range.end));
        self.offset_of_utf16(start)..self.offset_of_utf16(end)
    }

    pub fn select_utf16(&mut self, range: &Range<usize>) {
        self.selected = self.range_of_utf16(range);
        self.reversed = false;
    }

    pub fn unmark(&mut self) {
        self.marked = None;
    }

    /// Replaces the given range, else the marked text, else the selection, and ends composition.
    pub fn replace(&mut self, range_utf16: Option<&Range<usize>>, new_text: &str) {
        let range = self.target(range_utf16);
        let end = range.start + new_text.len();
        self.text.replace_range(range, new_text);
        self.selected = end..end;
        self.reversed = false;
        self.marked = None;
    }

    /// Like [`Self::replace`], but the new text stays marked while the input method composes.
    /// `selected_utf16` is relative to the new text.
    pub fn replace_and_mark(
        &mut self,
        range_utf16: Option<&Range<usize>>,
        new_text: &str,
        selected_utf16: Option<&Range<usize>>,
    ) {
        let range = self.target(range_utf16);
        let start = range.start;
        self.text.replace_range(range, new_text);
        self.marked = (!new_text.is_empty()).then(|| start..start + new_text.len());
        let start_utf16 = self.utf16_of(start);
        let inserted_utf16 = new_text.encode_utf16().count();
        self.selected =
            selected_utf16.map_or(start + new_text.len()..start + new_text.len(), |selected| {
                self.range_of_utf16(
                    &(start_utf16 + selected.start.min(inserted_utf16)
                        ..start_utf16 + selected.end.min(inserted_utf16)),
                )
            });
        self.reversed = false;
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    fn target(&self, range_utf16: Option<&Range<usize>>) -> Range<usize> {
        range_utf16
            .map(|range| self.range_of_utf16(range))
            .or_else(|| self.marked())
            .unwrap_or_else(|| self.selected())
    }
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use crate::island::draft::Draft;

    fn typed(text: &str) -> Draft {
        let mut draft = Draft::default();
        draft.replace(None, text);
        draft
    }

    #[test]
    fn typing_inserts_at_the_cursor_and_moves_it() {
        let mut draft = typed("ac");
        draft.move_to(1);
        draft.replace(None, "b");
        assert_eq!(draft.text(), "abc");
        assert_eq!(draft.selected(), 2..2);
    }

    #[test]
    fn the_input_method_edge_counts_utf16_units() {
        let mut draft = typed("e🙂漢");
        assert_eq!(draft.len_utf16(), 4);
        draft.select_utf16(&(1..3));
        assert_eq!(draft.selected(), 1..5);
        assert_eq!(draft.utf16_range(&draft.selected()), 1..3);
        draft.select_utf16(&(3..99));
        assert_eq!(draft.selected(), 5..8);
    }

    #[test]
    fn a_reversed_or_out_of_range_request_is_clamped_instead_of_panicking() {
        let mut draft = typed("abc");
        draft.select_utf16(&Range { start: 9, end: 1 });
        assert_eq!(draft.selected(), 1..3);
        draft.replace(Some(&(2..40)), "Z");
        assert_eq!(draft.text(), "abZ");
    }

    #[test]
    fn composition_marks_the_new_text_and_a_commit_ends_it() {
        let mut draft = typed("A🙂Z");
        draft.replace_and_mark(Some(&(1..3)), "é🙂", Some(&(1..3)));
        assert_eq!(draft.text(), "Aé🙂Z");
        assert_eq!(draft.marked(), Some(1..7));
        assert_eq!(draft.selected(), 3..7);

        draft.replace_and_mark(None, "漢", Some(&(1..1)));
        assert_eq!(draft.text(), "A漢Z");
        assert_eq!(draft.marked(), Some(1..4));
        assert_eq!(draft.selected(), 4..4);

        draft.replace(None, "字");
        assert_eq!(draft.text(), "A字Z");
        assert_eq!(draft.marked(), None);
        assert_eq!(draft.selected(), 4..4);
    }

    #[test]
    fn an_empty_composition_removes_the_marked_text() {
        let mut draft = typed("AZ");
        draft.move_to(1);
        draft.replace_and_mark(None, "か", None);
        draft.replace_and_mark(None, "", Some(&(0..0)));
        assert_eq!(draft.text(), "AZ");
        assert_eq!(draft.marked(), None);
        assert_eq!(draft.selected(), 1..1);
    }

    #[test]
    fn selecting_past_the_anchor_flips_the_direction() {
        let mut draft = typed("abcd");
        draft.move_to(2);
        draft.select_to(0);
        assert_eq!((draft.selected(), draft.is_reversed()), (0..2, true));
        assert_eq!(draft.cursor(), 0);
        draft.select_to(4);
        assert_eq!((draft.selected(), draft.is_reversed()), (2..4, false));
        assert_eq!(draft.selected_text(), "cd");
    }

    #[test]
    fn boundaries_step_over_whole_graphemes() {
        let draft = typed("a👍🏽b");
        assert_eq!(draft.next_boundary(1), 9);
        assert_eq!(draft.previous_boundary(9), 1);
        assert_eq!(draft.previous_boundary(0), 0);
        assert_eq!(draft.next_boundary(10), 10);
    }
}
