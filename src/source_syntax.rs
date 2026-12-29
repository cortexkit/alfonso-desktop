//! The reader's syntax colours, shared by views of named files.

use std::{ops::Range, rc::Rc};

use alfonso_core::panes::document::language;
use rune::Span;
use rune_kit::syntax::{self, Highlight, Highlighter, SyntaxTheme};

/// Keep tokens for the whole excerpt so a multiline token keeps its colour
/// even when the lines that open it are outside the viewport.
#[derive(Default)]
pub(crate) struct SourceSyntax {
    line_offsets: Vec<usize>,
    tokens: Rc<[Highlight]>,
}

impl SourceSyntax {
    pub(crate) fn new<'a>(name: &str, lines: impl IntoIterator<Item = &'a str>) -> Self {
        Self::excerpt(name, lines, None)
    }

    /// A range can start inside a Markdown code block. Give the scanner the
    /// missing fence, but count offsets from the first line the person sees.
    pub(crate) fn excerpt<'a>(
        name: &str,
        lines: impl IntoIterator<Item = &'a str>,
        opening_fence: Option<&str>,
    ) -> Self {
        let language = match language(name) {
            // Rune offers its general scanner as "auto" for unfamiliar
            // extensions. Keep a file plain unless its name identifies a language.
            "text" => syntax::lang_for_path(name).filter(|&lang| lang != "auto"),
            language => Some(language),
        };
        let Some(language) = language.filter(|language| syntax::known(language)) else {
            return Self::default();
        };
        let lines = lines.into_iter();
        let mut code = String::new();
        if let Some(fence) = opening_fence {
            code.push_str(fence);
            code.push('\n');
        }
        let mut line_offsets = Vec::with_capacity(lines.size_hint().0);
        for line in lines {
            if !line_offsets.is_empty() {
                code.push('\n');
            }
            line_offsets.push(code.len());
            code.push_str(line);
        }
        if line_offsets.is_empty() {
            return Self::default();
        }
        #[cfg(test)]
        HIGHLIGHT_RUNS.set(HIGHLIGHT_RUNS.get() + 1);
        let tokens = Highlighter::builtin().highlight(Some(language), &code);
        Self {
            line_offsets,
            tokens,
        }
    }

    pub(crate) fn spans(&self, theme: &SyntaxTheme, line: usize, len: usize) -> Vec<Span> {
        self.spans_in(theme, line, 0..len)
    }

    /// The spans of `bytes` of `line`, counted from where those bytes start.
    pub(crate) fn spans_in(
        &self,
        theme: &SyntaxTheme,
        line: usize,
        bytes: Range<usize>,
    ) -> Vec<Span> {
        let Some(&start) = self.line_offsets.get(line) else {
            return Vec::new();
        };
        self.spans_at(theme, start + bytes.start..start + bytes.end)
    }

    /// Clip to the visible bytes and rebase the spans to the drawn text.
    pub(crate) fn spans_at(
        &self,
        theme: &SyntaxTheme,
        Range { start, end }: Range<usize>,
    ) -> Vec<Span> {
        if start == end {
            return Vec::new();
        }
        let first = self.tokens.partition_point(|(range, _)| range.end <= start);
        let spans = self.tokens[first..]
            .iter()
            .take_while(|(range, _)| range.start < end)
            .map(|(range, paint)| {
                (
                    range.start.max(start) - start..range.end.min(end) - start,
                    *paint,
                )
            })
            .collect::<Vec<_>>();
        theme.spans(&spans, 0)
    }
}

#[cfg(test)]
thread_local! {
    pub(crate) static HIGHLIGHT_RUNS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune_kit::syntax::Syntax;

    #[test]
    fn an_excerpt_ending_a_code_block_colours_the_next_heading_as_a_heading() {
        let theme = SyntaxTheme::neutral(true);
        let heading = "# Low water";
        let excerpt = SourceSyntax::excerpt("a.md", ["foo()", "```", heading], Some("```"));
        let alone = SourceSyntax::new("a.md", [heading]).spans(&theme, 0, heading.len());
        assert!(!alone.is_empty());
        assert_eq!(excerpt.spans(&theme, 2, heading.len()), alone);
    }

    #[test]
    fn document_source_crosses_lines_and_keeps_utf8_offsets() {
        let theme = SyntaxTheme::neutral(true);
        let lines = ["/* é", "still a comment */", "let café = 1;"];
        let syntax = SourceSyntax::new("example.rs", lines);
        assert_eq!(
            syntax.spans(&theme, 1, lines[1].len()),
            [Span::new(0, lines[1].len()).color(theme.color(Syntax::Comment))]
        );
        assert!(
            syntax
                .spans(&theme, 2, lines[2].len())
                .contains(&Span::new(12, 13).color(theme.color(Syntax::Number)))
        );
    }

    #[test]
    fn document_source_uses_the_kit_for_other_names_and_leaves_unknown_plain() {
        let theme = SyntaxTheme::neutral(true);
        let line = "SELECT 1";
        assert!(
            !SourceSyntax::new("example.sql", [line])
                .spans(&theme, 0, line.len())
                .is_empty()
        );
        for name in ["example.not-a-language", "observations.unregistered-format"] {
            let source = SourceSyntax::new(name, [line]);
            assert!(source.spans(&theme, 0, line.len()).is_empty(), "{name}");
            assert!(source.line_offsets.is_empty(), "scanned {name} as code");
        }
    }
}
