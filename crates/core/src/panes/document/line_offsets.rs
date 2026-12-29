//! Byte positions for copying a selection of lines without depending on which
//! lines have been drawn.

use std::ops::Range;

#[derive(Debug, Default)]
pub struct LineOffsets(Vec<usize>);

impl LineOffsets {
    /// Index the original text, keeping its line endings between the lines.
    /// A final line ending leaves an empty line after it.
    pub fn new(text: &str) -> Self {
        Self(
            std::iter::once(0)
                .chain(text.match_indices('\n').map(|(byte, _)| byte + 1))
                .collect(),
        )
    }

    /// Lines supplied separately have no original separators. Use one line
    /// break per boundary, even when either line is empty.
    pub fn joined<'a>(lines: impl IntoIterator<Item = &'a str>) -> (String, Self) {
        let mut text = String::new();
        let mut starts = Vec::new();
        for line in lines {
            if !starts.is_empty() {
                text.push('\n');
            }
            starts.push(text.len());
            text.push_str(line);
        }
        (text, Self(starts))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn line(&self, text: &str, line: usize) -> Option<Range<usize>> {
        let start = *self.0.get(line)?;
        let end = self.0.get(line + 1).map_or(text.len(), |at| at - 1);
        Some(start..end)
    }

    /// The original slice between two (line index, byte within line) ends.
    pub fn copied(&self, text: &str, from: (usize, usize), to: (usize, usize)) -> Option<String> {
        let place = |(line, byte)| {
            let range = self.line(text, line)?;
            text.get(range.clone())?.get(..byte)?;
            Some(range.start + byte)
        };
        text.get(place(from)?..place(to)?).map(str::to_owned)
    }
}
