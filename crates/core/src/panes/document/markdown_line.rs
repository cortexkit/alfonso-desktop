use std::{borrow::Cow, ops::Range};

use pulldown_cmark::{Event, Options, Parser, Tag};

use super::MAX_LINES;

/// A link whose first line belongs to a formatted top-level block.
#[derive(Debug)]
pub struct Target {
    /// The start of the block's first source line, including indentation.
    pub block_start: usize,
    first: Range<usize>,
    lines: Range<usize>,
    hidden: Vec<Range<usize>>,
}

/// Locates the block containing the first line and the bytes named by the link.
/// The renderer still gets the final say on which of those bytes have visible text.
pub fn target(source: &str, first: u32, last: Option<u32>) -> Option<Target> {
    let first = first as usize;
    let last = last.map_or(first, |last| last as usize);
    if first == 0 || last < first || last > MAX_LINES {
        return None;
    }
    let mut at = 0;
    let mut lines = source.split_inclusive('\n').map(|line| {
        let start = at;
        at += line.len();
        start..start + line.trim_end_matches(['\r', '\n']).len()
    });
    let first_bytes = lines.nth(first - 1)?;
    if source[first_bytes.clone()].trim().is_empty() {
        return None;
    }
    let end = if last == first {
        first_bytes.end
    } else {
        lines.nth(last - first - 1)?.end
    };
    let lines = first_bytes.start..end;

    // Links into metadata belong in Source even when it has a formatted display.
    let front_matter = front_matter(source);
    if front_matter
        .as_ref()
        .is_some_and(|matter| first_bytes.start < matter.end)
    {
        return None;
    }

    // Match Rune's parser options so its block keys use the same offsets.
    // Rune can split a paragraph at a numbered item that doesn't start at 1.
    // A link to that item lands one block early, at the paragraph, but the
    // mark still uses the item's own source bytes.
    let options =
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS;
    let markdown = front_matter.map_or(Cow::Borrowed(source), |matter| {
        Cow::Owned(matter.markdown())
    });
    let parser = Parser::new_ext(&markdown, options);
    let mut hidden = Vec::new();
    // Reference definitions have source positions but emit no text events.
    hidden.extend(
        parser
            .reference_definitions()
            .iter()
            .filter_map(|(_, def)| intersect(&lines, &def.span)),
    );
    let mut depth = 0;
    let mut block_start = None;
    for (event, span) in parser.into_offset_iter() {
        if depth == 0 {
            if span.start >= lines.end {
                break;
            }
            if matches!(
                event,
                Event::Start(
                    Tag::Paragraph
                        | Tag::Heading { .. }
                        | Tag::CodeBlock(_)
                        | Tag::BlockQuote(_)
                        | Tag::List(_)
                        | Tag::Table(_)
                        | Tag::HtmlBlock
                ) | Event::Rule
            ) && intersect(&first_bytes, &span).is_some()
            {
                block_start = Some(source[..span.start].rfind('\n').map_or(0, |lf| lf + 1));
            }
        }
        match event {
            Event::Start(tag) => {
                depth += 1;
                // A block comment can emit one HTML event per line.
                if matches!(tag, Tag::HtmlBlock)
                    && source[span.clone()].trim_start().starts_with("<!--")
                    && let Some(bytes) = intersect(&lines, &span)
                {
                    hidden.push(bytes);
                }
            }
            Event::End(_) => depth -= 1,
            Event::Html(text) | Event::InlineHtml(text)
                if text.trim_start().starts_with("<!--") =>
            {
                if let Some(bytes) = intersect(&lines, &span) {
                    hidden.push(bytes);
                }
            }
            _ => {}
        }
    }
    if hidden.iter().any(|span| {
        intersect(&first_bytes, span).is_some_and(|overlap| {
            source[first_bytes.start..overlap.start].trim().is_empty()
                && source[overlap.end..first_bytes.end].trim().is_empty()
        })
    }) {
        return None;
    }
    hidden.sort_unstable_by_key(|span| span.start);
    Some(Target {
        block_start: block_start?,
        first: first_bytes,
        lines,
        hidden,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Fence {
    Yaml,
    Toml,
}

pub struct FrontMatter<'a> {
    pub fence: Fence,
    pub text: &'a str,
    source: &'a str,
    end: usize,
}

impl FrontMatter<'_> {
    pub fn markdown(&self) -> String {
        // Blank the prefix instead of slicing it off: Markdown block keys,
        // search hits and selections must still name bytes in the original file.
        let mut body = String::with_capacity(self.source.len());
        body.extend(self.source[..self.end].bytes().map(|byte| match byte {
            b'\r' | b'\n' => char::from(byte),
            _ => ' ',
        }));
        body.push_str(&self.source[self.end..]);
        body
    }
}

pub fn formatted_source(source: &str) -> Cow<'_, str> {
    front_matter(source).map_or(Cow::Borrowed(source), |matter| {
        Cow::Owned(matter.markdown())
    })
}

pub fn front_matter(source: &str) -> Option<FrontMatter<'_>> {
    let mut lines = source.split_inclusive('\n');
    let opener = lines.next()?;
    let fence = opener.trim_end_matches([' ', '\t', '\r', '\n']);
    let kind = match fence {
        "---" => Fence::Yaml,
        "+++" => Fence::Toml,
        _ => return None,
    };
    let mut end = opener.len();
    for line in lines {
        if line.trim_end_matches([' ', '\t', '\r', '\n']) == fence {
            return Some(FrontMatter {
                fence: kind,
                text: &source[opener.len()..end],
                source,
                end: end + line.len(),
            });
        }
        end += line.len();
    }
    None
}

fn intersect(a: &Range<usize>, b: &Range<usize>) -> Option<Range<usize>> {
    let range = a.start.max(b.start)..a.end.min(b.end);
    (!range.is_empty()).then_some(range)
}

impl Target {
    /// Clips the renderer's source ranges to the linked lines. A destination
    /// with nothing visible on its first line belongs in Source instead.
    pub fn marks(
        &self,
        source: &str,
        rendered: impl IntoIterator<Item = Range<usize>>,
    ) -> Option<Vec<Range<usize>>> {
        let mut marks = Vec::new();
        for mut range in rendered
            .into_iter()
            .filter_map(|r| intersect(&self.lines, &r))
        {
            for hidden in &self.hidden {
                if let Some(overlap) = intersect(&range, hidden) {
                    if range.start < overlap.start {
                        marks.push(range.start..overlap.start);
                    }
                    range.start = overlap.end;
                }
            }
            if !range.is_empty() {
                marks.push(range);
            }
        }
        marks
            .iter()
            .any(|range| {
                intersect(range, &self.first).is_some_and(|first| !source[first].trim().is_empty())
            })
            .then_some(marks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = "Hello **spruce**\nsecond paragraph line\n\n- first item\n- linked item\n\n| Tree |\n| --- |\n| Aspen |\n\n```rs\nlet a = 1;\nlet b = 2;\n```\n";

    fn bytes(words: &str) -> Range<usize> {
        let start = SOURCE.find(words).unwrap();
        start..start + words.len()
    }

    #[test]
    fn markdown_front_matter_requires_matching_fences_on_the_first_line() {
        for (prefix, fence, text) in [
            ("---\nname: Orchard\n---\n", Fence::Yaml, "name: Orchard\n"),
            (
                "+++\r\nname = 'Orchard'\r\n+++\r\n",
                Fence::Toml,
                "name = 'Orchard'\r\n",
            ),
        ] {
            let source = format!("{prefix}Body starts here.\n");
            let matter = front_matter(&source).expect("first-line fences delimit metadata");
            assert_eq!(matter.fence, fence);
            assert_eq!(matter.text, text);
            assert_eq!(matter.end, prefix.len());
        }
        for source in [
            "---\nname: Orchard\n",
            "+++\nname = 'Orchard'\n---\n",
            "\n---\nname: Orchard\n---\n",
            "A heading\n---\nAn ordinary paragraph.\n---\n",
        ] {
            assert!(front_matter(source).is_none(), "{source:?}");
            assert_eq!(formatted_source(source), source);
        }
    }

    #[test]
    fn markdown_link_after_front_matter_uses_the_body_at_original_offsets() {
        let prefix = "---\r\ntitle: Élan\r\n```\r\n---\r\n";
        let body = "# Body immediately after metadata\n";
        let source = format!("{prefix}{body}");
        assert_eq!(&formatted_source(&source)[prefix.len()..], body);
        assert!(target(&source, 2, None).is_none());
        assert_eq!(target(&source, 5, None).unwrap().block_start, prefix.len());
    }

    #[test]
    fn markdown_link_lines_land_at_the_top_level_block() {
        for (line, start, text) in [
            (2, "Hello", "second paragraph line"),
            (5, "- first item", "linked item"),
            (9, "| Tree |", "Aspen"),
            (13, "```rs", "let b = 2;"),
        ] {
            let link = target(SOURCE, line, None).expect("the line has a block");
            assert_eq!(link.block_start, SOURCE.find(start).unwrap());
            assert_eq!(link.marks(SOURCE, [bytes(text)]), Some(vec![bytes(text)]));
        }
    }

    #[test]
    fn markdown_link_indented_code_after_a_list_lands_at_the_code_block() {
        let source = "123. A list item\n\n    first line of code\n    linked line of code\n";
        let code = source.find("    first line of code").unwrap();
        let text = source.find("linked line of code").unwrap()..source.len() - 1;
        let link = target(source, 4, None).expect("the indented line belongs to the code block");
        assert_eq!(link.block_start, code);
        assert_eq!(link.marks(source, [text.clone()]), Some(vec![text]));
    }

    #[test]
    fn markdown_link_range_marks_visible_text_across_blocks() {
        let link = target(SOURCE, 2, Some(4)).unwrap();
        let rendered = [
            bytes("Hello"),
            bytes("spruce**\nsecond paragraph line"),
            bytes("first item"),
            bytes("linked item"),
        ];
        assert_eq!(link.block_start, 0);
        assert_eq!(
            link.marks(SOURCE, rendered),
            Some(vec![bytes("second paragraph line"), bytes("first item")])
        );
    }

    #[test]
    fn markdown_link_to_unshown_or_out_of_bounds_lines_falls_back_to_source() {
        let source =
            "---\ntitle: Orchard\n---\n\n<!--\nprivate note\n-->\n\nVisible\n\n[ref]: /elsewhere\n";
        for line in [0, 2, 6, 8, 11, 12] {
            assert!(target(source, line, None).is_none(), "line {line}");
        }
        let source = "visible\n<!-- inline comment -->\nstill visible\n";
        let comment = "<!-- inline comment -->";
        let start = source.find(comment).unwrap();
        if let Some(link) = target(source, 2, None) {
            assert_eq!(
                link.marks(source, std::iter::once(start..start + comment.len())),
                None
            );
        }
        assert!(target(SOURCE, 2, Some(1)).is_none());
        assert!(target(SOURCE, 2, Some(15)).is_none());
        assert!(target(&"x\n".repeat(MAX_LINES + 1), (MAX_LINES + 1) as u32, None).is_none());
        // A table delimiter belongs to the table but has no rendered text.
        assert_eq!(
            target(SOURCE, 8, None)
                .unwrap()
                .marks(SOURCE, [bytes("Tree"), bytes("Aspen")]),
            None
        );
    }

    #[test]
    fn markdown_link_keeps_markdown_formatted_and_html_and_text_as_source() {
        use super::super::{Shape, page_source, shape};
        use crate::history::Document;

        for (path, expected) in [
            ("/report.md", Shape::Markdown),
            ("/report.html", Shape::Source),
            ("/report.txt", Shape::Source),
        ] {
            let file = Document::File {
                path: path.into(),
                line: Some(2),
                last_line: None,
                from: Some(("sample".into(), "session".into())),
            };
            assert_eq!(shape(path, None, SOURCE.as_bytes()), expected);
            assert!(
                page_source(&file).is_none(),
                "a named HTML line must not open the page"
            );
        }
        assert!(target(SOURCE, 2, None).is_some());
    }
}
