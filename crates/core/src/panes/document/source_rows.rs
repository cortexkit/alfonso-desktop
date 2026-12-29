//! The rows a file's lines are drawn in. Short lines stand several to a
//! row. A line too long to lay out in one go, as programs write data files,
//! is cut in pieces with a row each, so that only the pieces near sight are
//! laid out. The cuts are the drawing's alone: such a line keeps its one
//! number, a search runs over all of it, and a copy joins it again.

use std::ops::Range;

use super::line_offsets::LineOffsets;

/// How many short lines stand in one row.
pub const LINES: usize = 16;

/// The most bytes of a line drawn as one text.
const PIECE: usize = 4 * 1024;

/// How far back from a piece's end a better place to cut is looked for.
const BACK: usize = 200;

/// One row to draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceRow {
    /// Whole lines.
    Lines(Range<usize>),
    /// The part `bytes` of one line, `chars` characters long.
    Piece {
        line: usize,
        bytes: Range<usize>,
        chars: usize,
    },
}

impl SourceRow {
    /// The line it starts on, and the byte of that line.
    fn start(&self) -> (usize, usize) {
        match self {
            Self::Lines(lines) => (lines.start, 0),
            Self::Piece { line, bytes, .. } => (*line, bytes.start),
        }
    }

    /// Each line it draws, by number, and which bytes of it.
    pub fn parts<'a>(
        &'a self,
        lines: &'a [String],
    ) -> impl Iterator<Item = (usize, Range<usize>)> + 'a {
        let (lines_of, piece) = match self {
            Self::Lines(all) => (all.clone(), None),
            Self::Piece { line, bytes, .. } => (*line..line + 1, Some(bytes)),
        };
        lines_of.map(move |line| {
            let bytes = piece.cloned().unwrap_or(0..lines[line].len());
            (line, bytes)
        })
    }

    /// A height it takes at the least, where a line of text is `height`
    /// high and holds at most `across` characters.
    fn least(&self, height: f32, across: f32) -> f32 {
        match self {
            Self::Lines(lines) => height * lines.len() as f32,
            Self::Piece { chars, .. } => height * (*chars as f32 / across).floor().max(1.),
        }
    }
}

/// Every row of a file, in order.
#[derive(Debug, Default)]
pub struct SourceRows {
    rows: Vec<SourceRow>,
    lines: LineOffsets,
    cut: bool,
}

impl SourceRows {
    pub fn new(text: &str) -> Self {
        let mut made = Self {
            lines: LineOffsets::new(text),
            ..Self::default()
        };
        let mut short = 0;
        for (line, raw) in text.split('\n').enumerate() {
            let words = drawn_line(raw);
            if words.len() <= PIECE {
                continue;
            }
            made.short_lines(short..line);
            made.pieces(line, words);
            short = line + 1;
        }
        made.short_lines(short..made.lines.len());
        made
    }

    fn short_lines(&mut self, lines: Range<usize>) {
        let rows = lines.clone().step_by(LINES);
        self.rows
            .extend(rows.map(|at| SourceRow::Lines(at..(at + LINES).min(lines.end))));
    }

    fn pieces(&mut self, line: usize, words: &str) {
        self.cut = true;
        let mut from = 0;
        while from < words.len() {
            let to = piece_end(words, from);
            self.rows.push(SourceRow::Piece {
                line,
                bytes: from..to,
                chars: words[from..to].chars().count(),
            });
            from = to;
        }
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn get(&self, at: usize) -> &SourceRow {
        &self.rows[at]
    }

    /// Whether some line is cut in pieces.
    pub fn is_cut(&self) -> bool {
        self.cut
    }

    /// The row that draws `byte` of `line`.
    pub fn row_of(&self, line: usize, byte: usize) -> usize {
        let after = self.rows.partition_point(|row| row.start() <= (line, byte));
        after.saturating_sub(1)
    }

    /// Each row's height at the least ([`SourceRow::least`]).
    pub fn heights(&self, height: f32, across: f32) -> Vec<f32> {
        self.rows
            .iter()
            .map(|row| row.least(height, across))
            .collect()
    }

    /// Where the list opens to show `line` with up to two lines above it: the
    /// row at the top, and how many of its lines are above the first one
    /// shown. A line in pieces isn't one of the two: it would fill the view
    /// in place of the line asked for.
    pub fn opens_at(&self, line: usize) -> (usize, usize) {
        let whole = |line: &usize| matches!(self.get(self.row_of(*line, 0)), SourceRow::Lines(_));
        let above = (line.saturating_sub(2)..line).rev();
        let first = above.take_while(whole).last().unwrap_or(line);
        let row = self.row_of(first, 0);
        (row, first - self.get(row).start().0)
    }

    /// The text from one end of a selection to the other, each given by its
    /// row, its line where the row holds several, and the byte in the text
    /// drawn there. None for ends this file doesn't have.
    pub fn copied(
        &self,
        text: &str,
        from: (usize, Option<usize>, usize),
        to: (usize, Option<usize>, usize),
    ) -> Option<String> {
        let place = |(row, line, byte): (usize, Option<usize>, usize)| {
            let (line, byte) = match self.rows.get(row)? {
                SourceRow::Lines(all) => (line.filter(|line| all.contains(line))?, byte),
                SourceRow::Piece { line, bytes, .. } if byte <= bytes.len() => {
                    (*line, bytes.start + byte)
                }
                SourceRow::Piece { .. } => return None,
            };
            drawn_line(text.get(self.lines.line(text, line)?)?).get(..byte)?;
            Some((line, byte))
        };
        // Slice the file rather than joining the drawn texts: the file has
        // the line endings, and drawing cuts long lines without adding any.
        self.lines.copied(text, place(from)?, place(to)?)
    }
}

/// A source line as the reader draws it, without its carriage return.
pub fn drawn_line(raw: &str) -> &str {
    raw.trim_end_matches('\r')
}

/// Where the piece of `words` that starts at `from` ends: after a space or a
/// mark near its fullest length, so that no word or drawn character is torn,
/// or at the last whole character when there is none.
fn piece_end(words: &str, from: usize) -> usize {
    let full = words.floor_char_boundary(from + PIECE);
    if full == words.len() {
        return full;
    }
    let bytes = words.as_bytes();
    (full - BACK..full)
        .rev()
        .find(|&at| bytes[at].is_ascii_whitespace() || bytes[at].is_ascii_punctuation())
        .map_or(full, |at| at + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(all: &[&str]) -> Vec<String> {
        all.iter().map(|line| (*line).to_owned()).collect()
    }

    fn data() -> String {
        (0..4_000)
            .map(|n| format!("{{\"name\":\"Schlüssel {n}\"}},"))
            .collect()
    }

    #[test]
    fn short_lines_stand_sixteen_to_a_row() {
        let rows = SourceRows::new(&format!("{}a line", "a line\n".repeat(39)));
        assert!(!rows.is_cut());
        let drawn: Vec<_> = (0..rows.len()).map(|at| rows.get(at).clone()).collect();
        assert_eq!(drawn, [0..16, 16..32, 32..40].map(SourceRow::Lines));
        assert_eq!(rows.row_of(33, 5), 2);
        let heights = rows.heights(20., 80.);
        assert_eq!(heights, [320., 320., 160.]);
        for (line, at) in [
            (0, (0, 0)),
            (1, (0, 0)),
            (2, (0, 0)),
            (18, (1, 0)),
            (39, (2, 5)),
        ] {
            assert_eq!(rows.opens_at(line), at, "line {line}");
        }
    }

    #[test]
    fn a_long_line_is_cut_between_words_and_stays_one_line() {
        let long = data();
        let all = lines(&["first", &long, "third", "fourth"]);
        let rows = SourceRows::new(&all.join("\n"));
        assert!(rows.is_cut());
        assert_eq!(*rows.get(0), SourceRow::Lines(0..1));
        assert_eq!(*rows.get(rows.len() - 1), SourceRow::Lines(2..4));
        let mut drawn = String::new();
        for at in 1..rows.len() - 1 {
            let [(1, bytes)] = &rows.get(at).parts(&all).collect::<Vec<_>>()[..] else {
                panic!("row {at} isn't one piece of the long line");
            };
            assert!((1..=PIECE).contains(&bytes.len()));
            assert_eq!(rows.row_of(1, bytes.start), at);
            assert_eq!(rows.row_of(1, bytes.end - 1), at);
            let words = &all[1][bytes.clone()];
            assert!(words.ends_with(|end: char| end.is_ascii_punctuation() || end == ' '));
            drawn.push_str(words);
        }
        assert_eq!(drawn, long, "nothing is lost between the pieces");
        // The third line opens at itself, not at the end of the long one.
        let last = rows.len() - 1;
        assert_eq!(rows.opens_at(2), (last, 0));
        assert_eq!(rows.opens_at(3), (last, 0));
        assert_eq!(rows.opens_at(1), (0, 0));
        let above: f32 = rows.heights(20., 100.)[..last].iter().sum();
        assert!(above > 20. * long.chars().count() as f32 / 100. * 0.9);
    }

    #[test]
    fn a_long_line_without_a_place_to_cut_is_cut_between_characters() {
        let long = "ü".repeat(10_000);
        let rows = SourceRows::new(&long);
        let ends: Vec<_> = (0..rows.len()).map(|at| rows.get(at).start().1).collect();
        assert_eq!(ends, [0, 4_096, 8_192, 12_288, 16_384]);
    }

    #[test]
    fn a_copy_over_the_cuts_gives_the_file_as_it_is() {
        let long = data();
        let all = format!("first\n{long}\nthird\nfourth");
        let rows = SourceRows::new(&all);
        let last = rows.len() - 1;
        let SourceRow::Piece { bytes, .. } = rows.get(3) else {
            panic!("a piece");
        };
        assert_eq!(
            rows.copied(&all, (1, None, 2), (3, None, 4)).unwrap(),
            long[2..bytes.start + 4]
        );
        assert_eq!(
            rows.copied(&all, (0, Some(0), 1), (last, Some(3), 2))
                .unwrap(),
            format!("irst\n{long}\nthird\nfo")
        );
        assert_eq!(
            rows.copied(&all, (last, Some(2), 1), (last, Some(2), 3))
                .unwrap(),
            "hi"
        );
        assert_eq!(rows.copied(&all, (0, Some(9), 0), (1, None, 1)), None);
    }

    #[test]
    fn a_copy_keeps_blank_lines_and_whitespace_to_the_files_end() {
        for ending in ["\n", "\r\n"] {
            let file = ["", "  élan\t  ", "", "", "語尾\t "].join(ending);
            let rows = SourceRows::new(&file);
            let at = |line, byte| (0, Some(line), byte);
            assert_eq!(rows.copied(&file, at(0, 0), at(4, 8)).unwrap(), file);
            assert_eq!(
                rows.copied(&file, at(1, 4), at(4, 3)).unwrap(),
                ["lan\t  ", "", "", "語"].join(ending)
            );
            assert_eq!(rows.copied(&file, at(2, 0), at(3, 0)).unwrap(), ending);
            assert_eq!(rows.copied(&file, at(1, 3), at(4, 3)), None);

            let file = format!("{file}{ending}{ending}");
            let rows = SourceRows::new(&file);
            assert_eq!(rows.copied(&file, at(0, 0), at(6, 0)).unwrap(), file);
        }
    }

    #[test]
    fn a_copy_from_the_end_of_one_block_to_the_start_of_the_next() {
        let file = format!("{}left\r\nright", "\r\n".repeat(15));
        let rows = SourceRows::new(&file);
        assert_eq!(
            rows.copied(&file, (0, Some(15), 4), (1, Some(16), 0)),
            Some("\r\n".into())
        );
    }
}
