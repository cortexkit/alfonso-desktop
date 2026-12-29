use std::fmt::Write as _;

use alfonso_core::panes::document::{
    front_matter::{Column, yaml_columns},
    markdown_line::{Fence, FrontMatter},
};
use rune::{El, TextStyle, col, text};
use rune_kit::markdown::Markdown;

use crate::state::InWindow;
use crate::ui::REGULAR;

const TABLE: &str = "document-front-matter-table";
const CODE: &str = "document-front-matter-code";

pub(super) fn draw(s: &InWindow, matter: &FrontMatter<'_>) -> El {
    let columns = (matter.fence == Fence::Yaml)
        .then(|| yaml_columns(matter.text))
        .flatten();
    if let Some(columns) = columns {
        // The metadata has its own Markdown root, so its markup does not shift body offsets.
        // Use the ordinary table's bottom margin between the two roots.
        let source = table_source(&columns);
        let markdown = Markdown::new(source.as_str())
            .autolink(false)
            .block_keys([(0, TABLE)]);
        return super::draw::markdown_with(s, (&source, None), markdown, |_, _, _| {}).mb(16.);
    }
    col()
        .w_full()
        .min_w(0.)
        .pb(14.)
        .child(literal(s, matter.text.trim_end_matches(['\r', '\n'])))
}

fn table_source(columns: &[Column<'_>]) -> String {
    let mut source = String::from("|");
    for column in columns {
        plain_cell(&mut source, column.key);
        source.push('|');
    }
    source.push_str("\n|");
    for _ in columns {
        source.push_str("---|");
    }
    source.push_str("\n|");
    for column in columns {
        if column.literal {
            code_cell(&mut source, column.value);
        } else {
            plain_cell(&mut source, column.value);
        }
        source.push('|');
    }
    source.push('\n');
    source
}

fn plain_cell(out: &mut String, text: &str) {
    if text.is_empty() {
        out.push_str("&#32;");
    }
    for c in text.chars() {
        if c.is_ascii_punctuation() || c.is_ascii_whitespace() {
            let _ = write!(out, "&#{};", u32::from(c));
        } else {
            out.push(c);
        }
    }
}

fn code_cell(out: &mut String, text: &str) {
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            // A physical newline would start another table row. Decode it inside the cell instead.
            out.push_str("&#10;");
        }
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        let fence = "`".repeat(1 + line.split(|c| c != '`').map(str::len).max().unwrap_or(0));
        // CommonMark removes one padding space at either end of a nonblank code span.
        let pad = if line.bytes().all(|b| b == b' ') {
            ""
        } else {
            " "
        };
        out.push_str(&fence);
        out.push_str(pad);
        for c in line.chars() {
            if c == '|' {
                out.push('\\');
            }
            out.push(c);
        }
        out.push_str(pad);
        out.push_str(&fence);
    }
}

fn literal(s: &InWindow, source: &str) -> El {
    let window = s.id();
    let p = &s.palette;
    col()
        .key(CODE)
        .w_full()
        .min_w(0.)
        .fill(p.sheet_2)
        .selection_group(true)
        .border(1., p.rule)
        .border_layout()
        .padding(9.)
        .child(
            text(source)
                .role("code")
                .font(TextStyle::new(13., REGULAR).mono())
                .color(p.ink)
                .wrap_anywhere()
                .selectable(!s.windows.get(window).gate.looks_only()),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune_kit::markdown::{Block, Style, parse};

    #[test]
    fn front_matter_markdown_keeps_punctuation_and_multiline_code_in_their_cells() {
        let columns = [
            Column {
                key: "title | date",
                value: "[not a link](/tmp/example) &copy;",
                literal: false,
            },
            Column {
                key: "map",
                value: "  a: `x|y`\r\n  b: x\\|y",
                literal: true,
            },
            Column {
                key: "empty",
                value: "",
                literal: false,
            },
        ];
        let blocks = parse(&table_source(&columns));
        let [Block::Table(table)] = blocks.as_slice() else {
            panic!("expected one Markdown table, got {blocks:?}");
        };
        assert_eq!(table.head.len(), 3);
        assert_eq!(table.head[0].text, columns[0].key);
        assert_eq!(table.rows.len(), 1);
        let cells = &table.rows[0];
        assert_eq!(cells.len(), 3);
        assert_eq!(cells[0].text, columns[0].value);
        assert!(cells[0].links.is_empty() && cells[0].spans.is_empty());
        let map = &cells[1];
        assert!(map.text.contains('\n'));
        assert_eq!(
            map.spans
                .iter()
                .filter(|(_, _, style)| *style == Style::Code)
                .map(|(start, end, _)| &map.text[*start as usize..*end as usize])
                .collect::<Vec<_>>(),
            ["  a: `x|y`", "  b: x\\|y"],
        );
        assert!(cells[2].text.trim().is_empty());
    }
}
