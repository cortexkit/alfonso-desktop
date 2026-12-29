use std::ops::Range;

use rune_kit::markdown::Rendered;

/// A passage is stored in source bytes. Project it through the full document
/// so even a range starting or ending inside Markdown markup reads as drawn.
pub(super) struct Quotes<'a> {
    source: &'a str,
    rendered: &'a Rendered,
}

impl<'a> Quotes<'a> {
    pub(super) fn new(source: &'a str, rendered: &'a Rendered) -> Self {
        Self { source, rendered }
    }

    pub(super) fn passage(&self, source: &Range<usize>) -> Option<String> {
        let mut words = String::new();
        for (block, text) in self.rendered.texts().enumerate() {
            let start = words.len();
            self.append(block, text, 0..text.len(), source, &mut words);
            if start != 0 && words.len() > start {
                words.insert(start, ' ');
            }
        }
        (!words.trim().is_empty()).then_some(words)
    }

    fn append(
        &self,
        block: usize,
        text: &str,
        visible: Range<usize>,
        passage: &Range<usize>,
        out: &mut String,
    ) {
        let mapped = self
            .rendered
            .source_ranges(self.source, block, visible.clone());
        if !mapped
            .iter()
            .any(|r| r.start < passage.end && passage.start < r.end)
        {
            return;
        }
        // Most of a block is wholly inside or outside the passage. Split only
        // where the span crosses an edge, down to one character for entities
        // and other characters whose source takes more bytes than they do.
        let mid = text.ceil_char_boundary(visible.start + visible.len() / 2);
        if mid <= visible.start
            || mid >= visible.end
            || mapped
                .iter()
                .all(|r| passage.start <= r.start && r.end <= passage.end)
        {
            out.push_str(&text[visible]);
        } else {
            self.append(block, text, visible.start..mid, passage, out);
            self.append(block, text, mid..visible.end, passage, out);
        }
    }
}
