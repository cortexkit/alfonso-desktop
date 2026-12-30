//! Revisit a line that a call showed from an earlier copy of a file.

pub const CHANGED: &str = "This file has changed since.";
const NEARBY: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub line: u32,
    /// Symbol lists give a number but not the source text itself.
    pub text: Option<String>,
}

impl Anchor {
    pub fn expects_replacement(&self) -> bool {
        self.text
            .as_ref()
            .is_some_and(|text| text.contains('\u{fffd}'))
    }

    /// Return the current line, or the original number if its text is gone.
    pub fn locate(&self, source: &[u8]) -> (u32, bool) {
        let Some(expected) = &self.text else {
            return (self.line, false);
        };
        let index = self.line.saturating_sub(1) as usize;
        let start = index.saturating_sub(NEARBY);
        let end = index.saturating_add(NEARBY);
        // The tool and reader both replace invalid UTF-8. Prefer the closest
        // whole line, and the earlier one if two occurrences are equally far away.
        let source = String::from_utf8_lossy(source);
        let nearest = source
            .lines()
            .enumerate()
            .skip(start)
            .take(end - start + 1)
            .filter(|(_, line)| *line == expected.as_str())
            .min_by_key(|(row, _)| (row.abs_diff(index), *row));
        nearest.map_or((self.line, true), |(row, _)| (row as u32 + 1, false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn call_file_line_stays_put_moves_or_reports_missing_text() {
        let anchor = Anchor {
            line: 555,
            text: Some("fn found() {}".into()),
        };
        for line in [355, 505, 555, 605, 755, 756] {
            let source = format!("{}fn found() {{}}\r\n", "other line\n".repeat(line - 1));
            let expected = if line == 756 {
                (555, true)
            } else {
                (line as u32, false)
            };
            assert_eq!(anchor.locate(source.as_bytes()), expected);
        }
        assert_eq!(anchor.locate(b"replaced\n"), (555, true));
    }

    #[test]
    fn call_file_compares_the_rendered_replacement_for_invalid_utf8() {
        let anchor = Anchor {
            line: 2,
            text: Some("first \u{fffd} last".into()),
        };
        assert!(anchor.expects_replacement());
        assert_eq!(anchor.locate(b"heading\nfirst \xff last\r\n"), (2, false));
        assert_eq!(anchor.locate(b"heading\n first \xff last\n"), (2, true));
    }
}
