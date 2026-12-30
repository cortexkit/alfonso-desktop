//! Release notes use the reply Markdown renderer, without rich embeds.

use std::ops::Range;

use alfonso_core::{link_text, links};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use rune::El;
use rune_kit::{InputEdit, InputTransform};

use super::App;
use crate::ui::{
    self,
    scale::{S4, S6, S12, UPDATES_NOTE_HEADING, UPDATES_NOTE_TEXT},
};

pub(super) fn draw(s: &App, source: &str) -> El {
    let mut style = ui::markdown_fonts(ui::markdown_style(s), UPDATES_NOTE_TEXT)
        .heading_color(s.palette.ink_3)
        .list(S12, S4);
    for level in 1..=6 {
        style = style.heading_font(level, UPDATES_NOTE_HEADING);
        if level <= 4 {
            style = style.heading_margin(level, S6, S4);
        }
    }
    ui::reply_prose(s, source.to_owned(), |s, href, tx| {
        if let links::Target::Web(url) = links::target(href) {
            crate::panes::document::web(s, url, tx);
        }
    })
    // Rune's parse cache includes the input policy, so the same note is
    // not parsed again on each draw or when another version opens.
    .input_transform(InputTransform::new(edits))
    .autolink(false)
    .render(&style)
}

struct Flatten {
    range: Range<usize>,
    depth: usize,
    words: String,
}

fn simple(tag: &Tag<'_>) -> bool {
    match tag {
        Tag::Paragraph
        | Tag::Heading { .. }
        | Tag::CodeBlock(_)
        | Tag::List(_)
        | Tag::Item
        | Tag::Strong
        | Tag::HtmlBlock => true,
        Tag::Link { dest_url, .. } => matches!(links::target(dest_url), links::Target::Web(_)),
        _ => false,
    }
}

/// Edit only what the regular renderer should not format. The same parser
/// it uses supplies source ranges, including nested and reference markup.
fn edits(source: &str) -> Vec<InputEdit> {
    let options =
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS;
    let mut edits = Vec::new();
    let mut flat: Option<Flatten> = None;
    for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
        if let Some(held) = &mut flat {
            match event {
                Event::Start(_) => held.depth += 1,
                Event::End(tag) => {
                    held.depth -= 1;
                    if held.depth == 0 {
                        if let Some(done) = flat.take() {
                            edits.push(InputEdit::new(
                                done.range.start..range.end,
                                literal(done.words.trim()),
                            ));
                        }
                    } else if matches!(
                        tag,
                        TagEnd::TableCell | TagEnd::TableRow | TagEnd::Paragraph | TagEnd::Item
                    ) {
                        held.words.push(' ');
                    }
                }
                Event::Text(text)
                | Event::Code(text)
                | Event::Html(text)
                | Event::InlineHtml(text) => held.words.push_str(&text),
                Event::SoftBreak | Event::HardBreak => held.words.push(' '),
                _ => {}
            }
            continue;
        }
        match event {
            Event::Start(tag) if !simple(&tag) => {
                flat = Some(Flatten {
                    range,
                    depth: 1,
                    words: String::new(),
                })
            }
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) => {
                // Diff and Mermaid fences are ordinary code in a release note.
                if matches!(
                    info.split_whitespace().next(),
                    Some("diff" | "patch" | "mermaid")
                ) && let Some(line) = source[range.clone()].lines().next()
                    && let Some(at) = line.find(info.as_ref())
                {
                    let start = range.start + at;
                    edits.push(InputEdit::delete(start..start + info.len()));
                }
            }
            Event::Rule | Event::TaskListMarker(_) => edits.push(InputEdit::delete(range)),
            _ => {}
        }
    }
    edits.extend(
        link_text::turned_in_code(source)
            .into_iter()
            .map(|(range, text)| InputEdit::new(range, text)),
    );
    edits
}

fn literal(words: &str) -> String {
    let mut literal = String::new();
    for ch in words.chars() {
        if ch.is_ascii_punctuation() {
            literal.push('\\');
        }
        literal.push(ch);
    }
    literal
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune_kit::markdown::{Block, Dialect, Style, parse_with_transform};

    #[test]
    fn notes_keep_simple_markdown_and_flatten_other_markup() {
        let blocks = parse_with_transform(
            "Before **this** and `that`.\n\n## New\n\n- [Site](https://example.com)\n\n![A picture](https://example.com/p.png)\n\n| Colour | Width |\n| --- | --- |\n| Blue | Tall |\n\n<div>words</div>\n\n```mermaid\nA --> B\n```\n\n[Private file](/tmp/build.txt)",
            Dialect::new().html_as_text(true).autolink(false),
            &InputTransform::new(edits),
        );
        assert!(
            matches!(&blocks[0], Block::Para(line) if line.spans.iter().any(|span| span.2 == Style::Strong) && line.spans.iter().any(|span| span.2 == Style::Code))
        );
        assert!(matches!(&blocks[1], Block::Heading(2, line) if line.text == "New"));
        assert!(
            matches!(&blocks[2], Block::List { items, .. } if matches!(&items[0][0], Block::Para(line) if line.links[0].2 == "https://example.com"))
        );
        assert!(matches!(&blocks[3], Block::Para(line) if line.text == "A picture"));
        assert!(
            matches!(&blocks[4], Block::Para(line) if line.text.split_whitespace().eq(["Colour", "Width", "Blue", "Tall"]))
        );
        assert!(matches!(&blocks[5], Block::Para(line) if line.text.trim() == "<div>words</div>"));
        assert!(matches!(&blocks[6], Block::Code(code) if code.contains("A --> B")));
        assert!(
            matches!(&blocks[7], Block::Para(line) if line.text == "Private file" && line.links.is_empty())
        );
    }
}
