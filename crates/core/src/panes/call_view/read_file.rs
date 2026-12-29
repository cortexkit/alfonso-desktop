//! A Markdown file that a call read, as the document it is and not as the
//! numbered lines the tool returned.

use super::Part;
use crate::panes::{call_dialog::page::FileContent, document};

/// What the card of such a file shows besides its numbered lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadMarkdown {
    path: String,
    text: String,
    /// How many lines these are, or which ones. The formatted text has no
    /// numbers that would say it.
    pub about: String,
    /// The start of a code block whose end is in the excerpt. Only the
    /// renderers need this context; it isn't a line to number or copy.
    pub opening_fence: Option<String>,
}

impl ReadMarkdown {
    /// None for a part that holds no lines, or the lines of another file.
    /// Lines around a gap have none either: what is left out may have ended a
    /// table or a code block, so the lines after it can't be formatted.
    pub fn of(part: &Part) -> Option<Self> {
        let Part::Lines {
            path,
            first,
            lines,
            some_of_file,
            ..
        } = part
        else {
            return None;
        };
        if !is_markdown(path) || lines.is_empty() {
            return None;
        }
        let text = lines.join("\n");
        let about = match lines.len() {
            count if *some_of_file => {
                let last = first.saturating_add(count as u64 - 1);
                format!("Lines {first} to {last}")
            }
            1 => "1 line".into(),
            count => format!("{count} lines"),
        };
        // Nothing stands above a file's first line, so a code block without
        // an end there was cut at its end and still formats well.
        let opening_fence = if *first > 1 && begins_in_code(&text) {
            text.lines()
                .find_map(Fence::of)
                .map(|f| f.mark.to_string().repeat(f.length))
        } else {
            None
        };
        Some(Self {
            path: path.clone(),
            text,
            about,
            opening_fence,
        })
    }

    pub fn content(&self) -> FileContent<'_> {
        FileContent::of(&self.path, &self.text)
    }
}

pub(super) fn is_markdown(path: &str) -> bool {
    document::language(path) == "markdown"
}

/// Whether these lines from the middle of a file begin with the rest of a code
/// block. Formatted, all their text would show as code and all their code as
/// text.
fn begins_in_code(text: &str) -> bool {
    // The code block that is open, read as if the lines began outside one.
    let mut open: Option<Fence> = None;
    let mut any = false;
    for fence in text.lines().filter_map(Fence::of) {
        // Only a fence that begins a block names a language. When the first
        // one does, the text above it is no code.
        if !any && fence.names_language {
            return false;
        }
        any = true;
        open = match open {
            None => Some(fence),
            Some(begun) if !fence.can_end(&begun) => Some(begun),
            // A block begins here, so the one before it ended earlier: each
            // fence has the other meaning.
            Some(_) if fence.names_language => return true,
            Some(_) => None,
        };
    }
    open.is_some()
}

/// A line that begins or ends a code block.
struct Fence {
    mark: char,
    length: usize,
    names_language: bool,
}

impl Fence {
    fn of(line: &str) -> Option<Self> {
        // A code block in a quote or a list has their marks before its fence.
        let line = line.trim_start_matches([' ', '\t', '>']);
        let line = ["- ", "* ", "+ "]
            .iter()
            .find_map(|item| line.strip_prefix(item))
            .or_else(|| {
                let after = line.trim_start_matches(|c: char| c.is_ascii_digit());
                (after.len() < line.len())
                    .then(|| after.strip_prefix(". "))
                    .flatten()
            })
            .unwrap_or(line)
            .trim();
        let mark = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
        let named = line.trim_start_matches(mark);
        let length = line.len() - named.len();
        // "```a``` b" is a line of text with code in it.
        (length >= 3 && !(mark == '`' && named.contains('`'))).then(|| Self {
            mark,
            length,
            names_language: !named.trim().is_empty(),
        })
    }

    fn can_end(&self, begun: &Self) -> bool {
        self.mark == begun.mark && self.length >= begun.length
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(path: &str, first: u64, text: &str, some_of_file: bool) -> Part {
        Part::Lines {
            path: path.into(),
            first,
            lines: text.lines().map(str::to_owned).collect(),
            some_of_file,
            more: None,
        }
    }

    #[test]
    fn the_caption_names_the_lines_of_a_part_and_counts_a_whole_file() {
        let about = |first, some| {
            ReadMarkdown::of(&part("notes/tides.md", first, "# Tides\n\nHigh.", some))
                .unwrap()
                .about
        };
        assert_eq!(about(1, false), "3 lines");
        assert_eq!(about(1, true), "Lines 1 to 3");
        assert_eq!(about(120, true), "Lines 120 to 122");
    }

    #[test]
    fn only_a_markdown_file_is_a_document() {
        for (path, is) in [
            ("tides.md", true),
            ("TIDES.MARKDOWN", true),
            ("tides.rs", false),
            ("tides.txt", false),
        ] {
            let part = part(path, 1, "# Tides", false);
            assert_eq!(ReadMarkdown::of(&part).is_some(), is, "{path}");
            assert_eq!(FileContent::of(path, "").is_markdown(), is, "{path}");
        }
        let around_a_gap = Part::LinesAt {
            path: "tides.md".into(),
            label: "Lines 1 to 1 and 9 to 9".into(),
            rows: vec![(1, "```".into()), (9, "High.".into())],
            more: None,
        };
        assert!(ReadMarkdown::of(&around_a_gap).is_none());
    }

    #[test]
    fn a_document_is_copied_without_line_numbers() {
        let text = "# Tides\n\n| Harbour | High |\n| --- | --- |";
        assert_eq!(
            part("tides.md", 40, text, true).copy_text(),
            format!("tides.md\n{text}")
        );
        assert_eq!(
            ReadMarkdown::of(&part("tides.md", 40, text, true))
                .unwrap()
                .content()
                .text,
            text
        );
        assert_eq!(
            part("tides.rs", 40, "fn high() {}", true).copy_text(),
            "tides.rs\n40 fn high() {}"
        );
    }

    #[test]
    fn a_part_that_begins_inside_a_code_block_opens_on_its_numbered_lines() {
        for (inside, text) in [
            // The fence that ends the block, and nothing after it.
            (true, "let high = 4;\n```\n\n# Low water"),
            (true, "let high = 4;\n~~~\n\n# Low water"),
            (true, "let high = 4;\n```\ntext\n```sh\ntide --low\n```"),
            // As many fences as blocks have, but the second one begins a block.
            (true, "let high = 4;\n```\ntext\n```sh\ntide --low"),
            (true, "    tide --high\n    ```\n\n2. Read the low water."),
            (false, "# Low water\n\nNo code at all."),
            (false, "# Low water\n```\ntide --low\n```\ntext"),
            (false, "# Low water\n```sh\ntide --low\n```\ntext"),
            // The end of the last block is what is missing.
            (false, "# Low water\n```sh\ntide --low"),
            (
                false,
                "1. Run\n   ```sh\n   tide\n   ```\n2. ```sh\n   tide --low",
            ),
            // A longer fence holds shorter ones as its text.
            (false, "````md\n```sh\ntide\n```\n````\ntext"),
            (false, "Type ```tide``` and press Return."),
        ] {
            let opens = |first| {
                ReadMarkdown::of(&part("tides.md", first, text, true))
                    .unwrap()
                    .opening_fence
                    .is_some()
            };
            assert_eq!(opens(40), inside, "{text}");
            assert!(!opens(1), "nothing stands above the first line: {text}");
        }
    }
}
