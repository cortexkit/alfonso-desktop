//! Compare Markdown without losing the block boundaries used by the document renderer.

use std::{collections::BTreeSet, ops::Range};

use markdown::mdast::Node;
use similar::{Algorithm, ChangeTag, DiffTag, TextDiff, capture_diff_slices};

pub mod view;

/// The renderer-relevant kind of a top-level Markdown block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Heading,
    Paragraph,
    ListItem,
    Code,
    Table,
    Quote,
    Other,
}

/// A block's kind and byte range in the original Markdown source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    pub range: Range<usize>,
}

/// Parse GitHub Flavored Markdown, exposing direct list items but keeping nested lists inside them.
pub fn blocks(source: &str) -> Vec<Block> {
    let Ok(root) = markdown::to_mdast(source, &markdown::ParseOptions::gfm()) else {
        return vec![Block {
            kind: BlockKind::Other,
            range: 0..source.len(),
        }];
    };
    let mut result = Vec::new();
    for node in root.children().into_iter().flatten() {
        if let Node::List(list) = node {
            result.extend(list.children.iter().filter_map(block));
        } else if let Some(block) = block(node) {
            result.push(block);
        }
    }
    result
}

fn block(node: &Node) -> Option<Block> {
    let position = node.position()?;
    let kind = match node {
        Node::Heading(_) => BlockKind::Heading,
        Node::Paragraph(_) => BlockKind::Paragraph,
        Node::ListItem(_) => BlockKind::ListItem,
        Node::Code(_) => BlockKind::Code,
        Node::Table(_) => BlockKind::Table,
        Node::Blockquote(_) => BlockKind::Quote,
        _ => BlockKind::Other,
    };
    Some(Block {
        kind,
        range: position.start.offset..position.end.offset,
    })
}

/// An unchanged span or a complete phrase replacement, including Markdown syntax.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phrase {
    Same(String),
    Replaced { removed: String, added: String },
}

/// A block-level change; unchanged ranges always refer to the new file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Same {
        new: Range<usize>,
    },
    Added {
        new: Range<usize>,
        kind: BlockKind,
    },
    Removed {
        old: Range<usize>,
        kind: BlockKind,
    },
    /// No phrases means a rewrite: show the old block whole, then the new one.
    Changed {
        old: Range<usize>,
        new: Range<usize>,
        kind: BlockKind,
        phrases: Option<Vec<Phrase>>,
    },
}

/// Compare block identities, then pair related edits without crossing their order.
pub fn compare(old: &str, new: &str) -> Vec<Row> {
    let old_blocks = blocks(old);
    let new_blocks = blocks(new);
    let old_text: Vec<_> = old_blocks
        .iter()
        .map(|b| old[b.range.clone()].trim_end())
        .collect();
    let new_text: Vec<_> = new_blocks
        .iter()
        .map(|b| new[b.range.clone()].trim_end())
        .collect();
    let mut rows = Vec::new();
    for op in capture_diff_slices(Algorithm::Myers, &old_text, &new_text) {
        let (tag, old_range, new_range) = op.as_tag_tuple();
        if tag == DiffTag::Equal {
            rows.extend(new_blocks[new_range].iter().map(|b| Row::Same {
                new: b.range.clone(),
            }));
        } else {
            let removed = &old_blocks[old_range];
            let added = &new_blocks[new_range];
            let mut pairs = vec![None; added.len()];
            let mut paired_old = vec![false; removed.len()];
            let mut next_new = 0;
            for (old_index, old_block) in removed.iter().enumerate() {
                if let Some(new_index) = (next_new..added.len()).find(|&i| {
                    old_block.kind == added[i].kind
                        && related(&old[old_block.range.clone()], &new[added[i].range.clone()])
                }) {
                    pairs[new_index] = Some(old_index);
                    paired_old[old_index] = true;
                    next_new = new_index + 1;
                }
            }
            rows.extend(
                removed
                    .iter()
                    .zip(paired_old)
                    .filter(|(_, paired)| !paired)
                    .map(|(b, _)| Row::Removed {
                        old: b.range.clone(),
                        kind: b.kind,
                    }),
            );
            for (new_index, b) in added.iter().enumerate() {
                rows.push(if let Some(old_index) = pairs[new_index] {
                    let before = &removed[old_index];
                    Row::Changed {
                        old: before.range.clone(),
                        new: b.range.clone(),
                        kind: b.kind,
                        phrases: phrases(&old[before.range.clone()], &new[b.range.clone()]),
                    }
                } else {
                    Row::Added {
                        new: b.range.clone(),
                        kind: b.kind,
                    }
                });
            }
        }
    }
    rows
}

fn related(old: &str, new: &str) -> bool {
    let mut old_words: Vec<_> = old.split_whitespace().map(str::to_lowercase).collect();
    let mut new_words: Vec<_> = new.split_whitespace().map(str::to_lowercase).collect();
    let larger = old_words.len().max(new_words.len());
    if larger == 0 {
        return false;
    }
    old_words.sort_unstable();
    new_words.sort_unstable();
    let (mut left, mut right, mut shared) = (0, 0, 0);
    // A multiset intersection counts repeated words only as often as both sides have them.
    while left < old_words.len() && right < new_words.len() {
        match old_words[left].cmp(&new_words[right]) {
            std::cmp::Ordering::Less => left += 1,
            std::cmp::Ordering::Greater => right += 1,
            std::cmp::Ordering::Equal => {
                shared += 1;
                left += 1;
                right += 1;
            }
        }
    }
    shared as f64 / larger as f64 >= 0.35
}

fn phrases(old: &str, new: &str) -> Option<Vec<Phrase>> {
    let old_tokens = tokens(old);
    let new_tokens = tokens(new);
    let smaller = word_tokens(&old_tokens).min(word_tokens(&new_tokens));
    let mut unchanged = 0;
    let mut parts = Vec::new();
    for op in capture_diff_slices(Algorithm::Myers, &old_tokens, &new_tokens) {
        let (tag, old_range, new_range) = op.as_tag_tuple();
        if tag == DiffTag::Equal {
            unchanged += word_tokens(&new_tokens[new_range.clone()]);
            parts.push(Phrase::Same(new_tokens[new_range].concat()));
        } else {
            let removed = old_tokens[old_range].concat();
            let added = new_tokens[new_range].concat();
            if let Some(Phrase::Replaced {
                removed: before,
                added: after,
            }) = parts.last_mut()
            {
                before.push_str(&removed);
                after.push_str(&added);
            } else {
                parts.push(Phrase::Replaced { removed, added });
            }
        }
    }
    // Widening a phrase for readability must not make unchanged words count as edits.
    if smaller == 0 || unchanged * 2 < smaller {
        return None;
    }
    let mut joined = Vec::new();
    let mut parts = parts.into_iter().peekable();
    while let Some(part) = parts.next() {
        if let Phrase::Same(ref text) = part
            && !text.contains(['\r', '\n'])
            && word_tokens(&tokens(text)) <= 2
            && matches!(joined.last(), Some(Phrase::Replaced { .. }))
            && matches!(parts.peek(), Some(Phrase::Replaced { .. }))
        {
            let Some(Phrase::Replaced { removed, added }) = joined.last_mut() else {
                unreachable!()
            };
            removed.push_str(text);
            added.push_str(text);
            if let Some(Phrase::Replaced {
                removed: next_old,
                added: next_new,
            }) = parts.next()
            {
                removed.push_str(&next_old);
                added.push_str(&next_new);
            }
        } else {
            joined.push(part);
        }
    }
    let mut result = Vec::new();
    for part in joined {
        match part {
            Phrase::Same(text) => push_same(&mut result, &text),
            Phrase::Replaced { removed, added } => {
                let (old_lead, removed, old_tail) = edges(&removed);
                let (new_lead, added, new_tail) = edges(&added);
                // The formatted document keeps the new spacing, except for a pure deletion.
                let (lead, tail) = if added.is_empty() && new_lead.is_empty() && new_tail.is_empty()
                {
                    (old_lead, old_tail)
                } else {
                    (new_lead, new_tail)
                };
                push_same(&mut result, lead);
                if removed.contains(['\r', '\n'])
                    || added.contains(['\r', '\n'])
                    || !balanced(removed)
                    || !balanced(added)
                {
                    return None;
                }
                if !removed.is_empty() || !added.is_empty() {
                    result.push(Phrase::Replaced {
                        removed: removed.into(),
                        added: added.into(),
                    });
                }
                push_same(&mut result, tail);
            }
        }
    }
    Some(result)
}

fn word_tokens(tokens: &[&str]) -> usize {
    tokens
        .iter()
        .filter(|token| !token.trim().is_empty())
        .count()
}

fn push_same(parts: &mut Vec<Phrase>, text: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(Phrase::Same(previous)) = parts.last_mut() {
        previous.push_str(text);
    } else {
        parts.push(Phrase::Same(text.into()));
    }
}

fn edges(text: &str) -> (&str, &str, &str) {
    let start = text.len() - text.trim_start().len();
    let end = text.trim_end().len().max(start);
    (&text[..start], &text[start..end], &text[end..])
}

fn tokens(source: &str) -> Vec<&str> {
    let mut result = Vec::new();
    let mut start = 0;
    while start < source.len() {
        let whitespace = source[start..].starts_with(char::is_whitespace);
        let end = if whitespace {
            source[start..]
                .find(|c: char| !c.is_whitespace())
                .map_or(source.len(), |n| start + n)
        } else if let Some(end) = atom_end(source, start) {
            end
        } else {
            source[start..]
                .char_indices()
                .skip(1)
                .find_map(|(offset, c)| {
                    (c.is_whitespace() || atom_end(source, start + offset).is_some())
                        .then_some(start + offset)
                })
                .unwrap_or(source.len())
        };
        result.push(&source[start..end]);
        start = end;
    }
    result
}

fn atom_end(source: &str, start: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    match bytes[start] {
        b'`' => {
            let width = bytes[start..].iter().take_while(|&&b| b == b'`').count();
            let mut index = start + width;
            while index < bytes.len() {
                if bytes[index] == b'`' {
                    let run = bytes[index..].iter().take_while(|&&b| b == b'`').count();
                    if run == width {
                        return Some(index + run);
                    }
                    index += run;
                } else {
                    index += 1;
                }
            }
            None
        }
        b'[' | b'!' => {
            let bracket = start + usize::from(bytes[start] == b'!');
            if bytes.get(bracket) != Some(&b'[') {
                return None;
            }
            let close = delimited_end(bytes, bracket, b'[', b']')?;
            if bytes.get(close) != Some(&b'(') {
                return None;
            }
            delimited_end(bytes, close, b'(', b')')
        }
        b'<' => source[start..].find('>').map(|offset| start + offset + 1),
        _ => None,
    }
}

fn delimited_end(bytes: &[u8], start: usize, open: u8, close: u8) -> Option<usize> {
    let mut depth = 0;
    let mut index = start;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => index += 1,
            b if b == open => depth += 1,
            b if b == close => {
                depth -= 1;
                if depth == 0 {
                    return Some(index + 1);
                }
            }
            _ => {}
        }
        index += 1;
    }
    None
}

fn balanced(text: &str) -> bool {
    if ['*', '_', '~', '`']
        .iter()
        .any(|&marker| text.matches(marker).count() % 2 != 0)
    {
        return false;
    }
    let mut stack = Vec::new();
    for c in text.chars() {
        match c {
            '[' | '(' | '<' => stack.push(c),
            ']' | ')' | '>' => {
                let open = match c {
                    ']' => '[',
                    ')' => '(',
                    _ => '<',
                };
                if stack.pop() != Some(open) {
                    return false;
                }
            }
            _ => {}
        }
    }
    stack.is_empty()
}

/// Markdown plus byte ranges in `source` covering removed and added markup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marked {
    pub source: String,
    pub removed: Vec<Range<usize>>,
    pub added: Vec<Range<usize>>,
}

/// Join phrases, striking complete removed phrases and marking added text by byte range.
pub fn marked(phrases: &[Phrase]) -> Marked {
    let mut result = Marked {
        source: String::new(),
        removed: Vec::new(),
        added: Vec::new(),
    };
    for phrase in phrases {
        match phrase {
            Phrase::Same(text) => result.source.push_str(text),
            Phrase::Replaced { removed, added } => {
                if !removed.is_empty() {
                    let start = result.source.len();
                    result.source.push_str("~~");
                    result.source.push_str(removed);
                    result.source.push_str("~~");
                    result.removed.push(start..result.source.len());
                }
                if !removed.is_empty() && !added.is_empty() {
                    result.source.push(' ');
                }
                if !added.is_empty() {
                    let start = result.source.len();
                    result.source.push_str(added);
                    result.added.push(start..result.source.len());
                }
            }
        }
    }
    result
}

/// Strike only single-line prose whose block markers can stay outside the strike.
pub fn struck(source: &str, kind: BlockKind) -> Marked {
    let unchanged = || Marked {
        source: source.into(),
        removed: Vec::new(),
        added: Vec::new(),
    };
    let line = source
        .strip_suffix("\r\n")
        .or_else(|| source.strip_suffix('\n'))
        .unwrap_or(source);
    if line.contains(['\r', '\n']) || line.contains("~~") {
        return unchanged();
    }
    let indent = line.len() - line.trim_start().len();
    let text = &line[indent..];
    let prefix = match kind {
        BlockKind::Paragraph => indent,
        BlockKind::Heading => {
            let hashes = text.bytes().take_while(|&b| b == b'#').count();
            if hashes == 0 || !text[hashes..].starts_with(char::is_whitespace) {
                return unchanged();
            }
            indent + hashes
        }
        BlockKind::ListItem => {
            let marker = if text.starts_with(['-', '*', '+']) {
                1
            } else {
                let digits = text.bytes().take_while(u8::is_ascii_digit).count();
                if digits == 0 || !matches!(text.as_bytes().get(digits), Some(b'.' | b')')) {
                    return unchanged();
                }
                digits + 1
            };
            if !text[marker..].starts_with(char::is_whitespace) {
                return unchanged();
            }
            let rest = text[marker..].trim_start();
            let task =
                rest.starts_with("[ ]") || rest.starts_with("[x]") || rest.starts_with("[X]");
            let task = task && (rest.len() == 3 || rest[3..].starts_with(char::is_whitespace));
            if task {
                line.len() - rest.len() + 3
            } else {
                indent + marker
            }
        }
        _ => return unchanged(),
    };
    let content = &line[prefix..];
    let start = prefix + content.len() - content.trim_start().len();
    let end = line.trim_end().len();
    if start >= end {
        return unchanged();
    }
    let mut result = marked(&[
        Phrase::Same(source[..start].into()),
        Phrase::Replaced {
            removed: source[start..end].into(),
            added: String::new(),
        },
        Phrase::Same(source[end..].into()),
    ]);
    result.added.clear();
    result
}

/// A visible range of rows, or an unchanged range hidden behind a fold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Rows(Range<usize>),
    Fold { rows: Range<usize> },
}

/// Group unchanged rows, retaining one adjacent context row on each side of changes.
pub fn layout(rows: &[Row], only_changes: bool, opened: &BTreeSet<usize>) -> Vec<Item> {
    let mut items = Vec::new();
    let mut index = 0;
    while index < rows.len() {
        if !matches!(rows[index], Row::Same { .. }) {
            items.push(Item::Rows(index..index + 1));
            index += 1;
            continue;
        }
        let start = index;
        while index < rows.len() && matches!(rows[index], Row::Same { .. }) {
            index += 1;
        }
        if !only_changes {
            items.push(Item::Rows(start..index));
            continue;
        }
        let fold_start = start + usize::from(start > 0);
        let fold_end = index
            .saturating_sub(usize::from(index < rows.len()))
            .max(fold_start);
        if fold_start > start {
            items.push(Item::Rows(start..fold_start));
        }
        if fold_start < fold_end {
            items.push(if opened.contains(&fold_start) {
                Item::Rows(fold_start..fold_end)
            } else {
                Item::Fold {
                    rows: fold_start..fold_end,
                }
            });
        }
        if fold_end < index {
            items.push(Item::Rows(fold_end..index));
        }
    }
    items
}

/// A plain-text diff line; emphasized word ranges are byte offsets in its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Same {
        text: String,
    },
    Added {
        text: String,
        words: Vec<Range<usize>>,
    },
    Removed {
        text: String,
        words: Vec<Range<usize>>,
    },
    Fold {
        lines: usize,
    },
}

/// Compare at most 20,000 lines per side, keeping three context lines per group.
pub fn lines(old: &str, new: &str) -> Option<Vec<Line>> {
    if old.lines().count() > 20_000 || new.lines().count() > 20_000 {
        return None;
    }
    let diff = TextDiff::from_lines(old, new);
    let mut result = Vec::new();
    let mut cursor = 0;
    for group in diff.grouped_ops(3) {
        let start = group.first()?.old_range().start;
        if start > cursor {
            result.push(Line::Fold {
                lines: start - cursor,
            });
        }
        for op in &group {
            for change in diff.iter_inline_changes(op) {
                let mut text = String::new();
                let mut words = Vec::new();
                for (emphasized, value) in change.iter_strings_lossy() {
                    let start = text.len();
                    text.push_str(&value);
                    if emphasized && start < text.len() {
                        words.push(start..text.len());
                    }
                }
                let len = text
                    .strip_suffix("\r\n")
                    .or_else(|| text.strip_suffix('\n'))
                    .unwrap_or(&text)
                    .len();
                text.truncate(len);
                for range in &mut words {
                    range.end = range.end.min(len);
                }
                words.retain(|range| range.start < range.end);
                result.push(match change.tag() {
                    ChangeTag::Equal => Line::Same { text },
                    ChangeTag::Delete => Line::Removed { text, words },
                    ChangeTag::Insert => Line::Added { text, words },
                });
            }
        }
        cursor = group.last()?.old_range().end;
    }
    let remaining = diff.old_slices().len() - cursor;
    if remaining > 0 {
        result.push(Line::Fold { lines: remaining });
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(text: &str) -> Phrase {
        Phrase::Same(text.into())
    }
    fn replaced(removed: &str, added: &str) -> Phrase {
        Phrase::Replaced {
            removed: removed.into(),
            added: added.into(),
        }
    }

    #[test]
    fn blocks_use_gfm_positions_and_flatten_only_direct_list_items() {
        let pieces = [
            ("# Heading", BlockKind::Heading),
            ("é paragraph", BlockKind::Paragraph),
            ("- first\n  - nested", BlockKind::ListItem),
            ("- second", BlockKind::ListItem),
            ("```rust\nlet x = 1;\n```", BlockKind::Code),
            ("| a | b |\n| - | - |\n| c | d |", BlockKind::Table),
            ("> quote", BlockKind::Quote),
            ("---", BlockKind::Other),
            ("<div>html</div>", BlockKind::Other),
            ("[ref]: /target", BlockKind::Other),
            ("[^note]: footnote", BlockKind::Other),
        ];
        let mut source = String::new();
        let mut expected = Vec::new();
        for (index, (text, kind)) in pieces.iter().enumerate() {
            if index > 0 {
                source.push_str(if index == 3 { "\n" } else { "\n\n" });
            }
            let start = source.len();
            source.push_str(text);
            expected.push(Block {
                kind: *kind,
                // The final list item includes its terminating newline, but not the blank separator.
                range: start..source.len() + usize::from(index == 3),
            });
        }
        assert_eq!(blocks(&source), expected);
        assert_eq!(blocks("\n\n"), vec![]);
    }

    #[test]
    fn compare_trims_identity_pairs_in_order_and_emits_unpaired_removals_first() {
        let old = "# same \n\nred apple here stays\n\n- unique old";
        let new = "# same\n\nblue apple here stays\n\n> unique old";
        assert_eq!(
            compare(old, new),
            vec![
                Row::Same { new: 0..6 },
                Row::Removed {
                    old: 31..43,
                    kind: BlockKind::ListItem
                },
                Row::Changed {
                    old: 9..29,
                    new: 8..29,
                    kind: BlockKind::Paragraph,
                    phrases: Some(vec![replaced("red", "blue"), same(" apple here stays")]),
                },
                Row::Added {
                    new: 31..43,
                    kind: BlockKind::Quote
                },
            ]
        );
        let old = "red apple\n\nblue berry";
        let new = "blue fruit\n\nred fruit";
        assert_eq!(
            compare(old, new),
            vec![
                Row::Removed {
                    old: 11..21,
                    kind: BlockKind::Paragraph
                },
                Row::Added {
                    new: 0..10,
                    kind: BlockKind::Paragraph
                },
                Row::Changed {
                    old: 0..9,
                    new: 12..21,
                    kind: BlockKind::Paragraph,
                    phrases: Some(vec![same("red "), replaced("apple", "fruit")])
                },
            ]
        );
    }

    #[test]
    fn pairing_threshold_requires_thirty_five_percent_shared_words() {
        assert_eq!(
            compare("a b c d e f", "a b g h i j"),
            vec![
                Row::Removed {
                    old: 0..11,
                    kind: BlockKind::Paragraph
                },
                Row::Added {
                    new: 0..11,
                    kind: BlockKind::Paragraph
                },
            ]
        );
        assert_eq!(
            compare("a b c d e", "a b f g h"),
            vec![Row::Changed {
                old: 0..9,
                new: 0..9,
                kind: BlockKind::Paragraph,
                phrases: None
            },]
        );
        assert!(related("A a a a a", "a a a a b"));
        assert!(!related("a a b c d", "a e f g h"));
        assert!(related(
            "a b c d e f g h i j k l m n o p q r s t",
            "a b c d e f g u v w x y z aa bb cc dd ee ff gg"
        ));
    }

    #[test]
    fn phrases_join_short_unchanged_stretches_and_keep_new_spacing() {
        assert_eq!(
            phrases(
                "start old in the red end stable tail",
                "start new in the blue end stable tail"
            ),
            Some(vec![
                same("start "),
                replaced("old in the red", "new in the blue"),
                same(" end stable tail")
            ])
        );
        assert_eq!(
            phrases("alpha  old omega tail", "alpha new omega tail"),
            Some(vec![
                same("alpha "),
                replaced("old", "new"),
                same(" omega tail")
            ])
        );
        assert_eq!(
            phrases("one two three four old", "one two three four"),
            Some(vec![same("one two three four "), replaced("old", "")])
        );
        assert_eq!(
            phrases("a old one two three red z", "a new one two three blue z"),
            Some(vec![
                same("a "),
                replaced("old", "new"),
                same(" one two three "),
                replaced("red", "blue"),
                same(" z")
            ])
        );
        assert_eq!(phrases("old a red b green", "new a blue b yellow"), None);
    }

    #[test]
    fn unbalanced_markers_rewrite_instead_of_breaking_surrounding_markdown() {
        assert_eq!(
            phrases(
                "keep these stable words *old* tail",
                "keep these stable words *new* tail"
            ),
            Some(vec![
                same("keep these stable words "),
                replaced("*old*", "*new*"),
                same(" tail")
            ])
        );
        assert_eq!(
            phrases(
                "keep these stable words *old tail",
                "keep these stable words *new tail"
            ),
            None
        );
        for (old, new) in [
            ("_old", "_new"),
            ("~old", "~new"),
            ("`old", "`new"),
            ("[old", "[new"),
            ("(old", "(new"),
            ("old>", "new>"),
        ] {
            assert_eq!(
                phrases(
                    &format!("keep these stable words {old} tail"),
                    &format!("keep these stable words {new} tail")
                ),
                None
            );
        }
        assert_eq!(
            phrases("one two three four old\nremoved", "one two three four new"),
            None
        );
        assert_eq!(phrases("", ""), None);
    }

    #[test]
    fn links_images_code_and_autolinks_are_atomic_phrase_tokens() {
        assert_eq!(
            tokens("a [nested [text]](url(x)) ![two words](img) ``a ` b`` <https://a.test> z"),
            vec![
                "a",
                " ",
                "[nested [text]](url(x))",
                " ",
                "![two words](img)",
                " ",
                "``a ` b``",
                " ",
                "<https://a.test>",
                " ",
                "z"
            ]
        );
        assert_eq!(
            phrases(
                "[old label](url) and `old code` plus stable words here",
                "[new label](url) and `new code` plus stable words here"
            ),
            Some(vec![
                replaced(
                    "[old label](url) and `old code`",
                    "[new label](url) and `new code`"
                ),
                same(" plus stable words here")
            ])
        );
        assert_eq!(
            phrases(
                "![old alt](img) stable words here",
                "![new alt](img) stable words here"
            ),
            Some(vec![
                replaced("![old alt](img)", "![new alt](img)"),
                same(" stable words here")
            ])
        );
    }

    #[test]
    fn marked_tracks_complete_strikes_and_added_utf8_byte_ranges() {
        assert_eq!(
            marked(&[
                same("a "),
                replaced("é", "new"),
                same(" "),
                replaced("gone", ""),
                replaced("", "!"),
                same(" z")
            ]),
            Marked {
                source: "a ~~é~~ new ~~gone~~! z".into(),
                removed: vec![2..8, 13..21],
                added: vec![9..12, 21..22]
            }
        );
        assert_eq!(
            marked(&[]),
            Marked {
                source: String::new(),
                removed: vec![],
                added: vec![]
            }
        );
    }

    #[test]
    fn struck_preserves_heading_list_task_markers_and_rejects_unsafe_blocks() {
        for (text, kind, output, range) in [
            ("# Title", BlockKind::Heading, "# ~~Title~~", 2..11),
            ("plain", BlockKind::Paragraph, "~~plain~~", 0..9),
            ("- [x] done", BlockKind::ListItem, "- [x] ~~done~~", 6..14),
            ("1) done", BlockKind::ListItem, "1) ~~done~~", 3..11),
            ("* done", BlockKind::ListItem, "* ~~done~~", 2..10),
            ("+ [ ] done", BlockKind::ListItem, "+ [ ] ~~done~~", 6..14),
            ("2. done", BlockKind::ListItem, "2. ~~done~~", 3..11),
            ("é\n", BlockKind::Paragraph, "~~é~~\n", 0..6),
        ] {
            assert_eq!(
                struck(text, kind),
                Marked {
                    source: output.into(),
                    removed: vec![range],
                    added: vec![]
                }
            );
        }
        for (text, kind) in [
            ("two\nlines", BlockKind::Paragraph),
            ("~~done~~", BlockKind::Paragraph),
            ("```code```", BlockKind::Code),
            ("| table |", BlockKind::Table),
            ("> quote", BlockKind::Quote),
            ("---", BlockKind::Other),
        ] {
            assert_eq!(
                struck(text, kind),
                Marked {
                    source: text.into(),
                    removed: vec![],
                    added: vec![]
                }
            );
        }
    }

    #[test]
    fn layout_folds_only_same_rows_and_opens_by_fold_start() {
        let same = Row::Same { new: 0..1 };
        let added = Row::Added {
            new: 0..1,
            kind: BlockKind::Paragraph,
        };
        let rows = vec![
            same.clone(),
            same.clone(),
            same.clone(),
            added.clone(),
            same.clone(),
            same.clone(),
            same.clone(),
            same.clone(),
            added,
            same.clone(),
            same.clone(),
            same,
        ];
        assert_eq!(
            layout(&rows, false, &BTreeSet::new()),
            vec![
                Item::Rows(0..3),
                Item::Rows(3..4),
                Item::Rows(4..8),
                Item::Rows(8..9),
                Item::Rows(9..12)
            ]
        );
        assert_eq!(
            layout(&rows, true, &BTreeSet::new()),
            vec![
                Item::Fold { rows: 0..2 },
                Item::Rows(2..3),
                Item::Rows(3..4),
                Item::Rows(4..5),
                Item::Fold { rows: 5..7 },
                Item::Rows(7..8),
                Item::Rows(8..9),
                Item::Rows(9..10),
                Item::Fold { rows: 10..12 }
            ]
        );
        assert_eq!(
            layout(&rows, true, &BTreeSet::from([0, 5, 10])),
            vec![
                Item::Rows(0..2),
                Item::Rows(2..3),
                Item::Rows(3..4),
                Item::Rows(4..5),
                Item::Rows(5..7),
                Item::Rows(7..8),
                Item::Rows(8..9),
                Item::Rows(9..10),
                Item::Rows(10..12)
            ]
        );
        assert_eq!(
            layout(&rows[3..5], true, &BTreeSet::new()),
            vec![Item::Rows(0..1), Item::Rows(1..2)]
        );
        assert_eq!(
            layout(&rows[2..6], true, &BTreeSet::new()),
            vec![
                Item::Rows(0..1),
                Item::Rows(1..2),
                Item::Rows(2..3),
                Item::Fold { rows: 3..4 }
            ]
        );
    }

    #[test]
    fn lines_keep_three_context_lines_folds_words_and_final_newline_changes() {
        assert_eq!(
            lines("é old tail\r\n", "é new tail\r\n"),
            Some(vec![
                Line::Removed {
                    text: "é old tail".into(),
                    words: std::iter::once(3..6).collect()
                },
                Line::Added {
                    text: "é new tail".into(),
                    words: std::iter::once(3..6).collect()
                },
            ])
        );
        assert_eq!(
            lines(
                "first\n1\n2\n3\n4\n5\n6\n7\n8\nlast\n",
                "FIRST\n1\n2\n3\n4\n5\n6\n7\n8\nLAST\n"
            ),
            Some(vec![
                Line::Removed {
                    text: "first".into(),
                    words: std::iter::once(0..5).collect()
                },
                Line::Added {
                    text: "FIRST".into(),
                    words: std::iter::once(0..5).collect()
                },
                Line::Same { text: "1".into() },
                Line::Same { text: "2".into() },
                Line::Same { text: "3".into() },
                Line::Fold { lines: 2 },
                Line::Same { text: "6".into() },
                Line::Same { text: "7".into() },
                Line::Same { text: "8".into() },
                Line::Removed {
                    text: "last".into(),
                    words: std::iter::once(0..4).collect()
                },
                Line::Added {
                    text: "LAST".into(),
                    words: std::iter::once(0..4).collect()
                },
            ])
        );
        assert_eq!(
            lines(
                "0\n1\n2\n3\n4\nold word\n6\n7\n8\n9\n10\n",
                "0\n1\n2\n3\n4\nnew word\n6\n7\n8\n9\n10\n"
            ),
            Some(vec![
                Line::Fold { lines: 2 },
                Line::Same { text: "2".into() },
                Line::Same { text: "3".into() },
                Line::Same { text: "4".into() },
                Line::Removed {
                    text: "old word".into(),
                    words: std::iter::once(0..3).collect()
                },
                Line::Added {
                    text: "new word".into(),
                    words: std::iter::once(0..3).collect()
                },
                Line::Same { text: "6".into() },
                Line::Same { text: "7".into() },
                Line::Same { text: "8".into() },
                Line::Fold { lines: 2 },
            ])
        );
        assert_eq!(
            lines("end\n", "end"),
            Some(vec![
                Line::Removed {
                    text: "end".into(),
                    words: vec![]
                },
                Line::Added {
                    text: "end".into(),
                    words: vec![]
                }
            ])
        );
        assert_eq!(
            lines("same\n", "same\n"),
            Some(vec![Line::Fold { lines: 1 }])
        );
        assert_eq!(lines("", ""), Some(vec![]));
        assert_eq!(lines(&"a\n".repeat(20_001), ""), None);
        assert_eq!(lines("", &"a\n".repeat(20_001)), None);
        assert_eq!(
            lines(&"a\n".repeat(20_000), &"a\n".repeat(20_000)),
            Some(vec![Line::Fold { lines: 20_000 }])
        );
    }

    #[test]
    fn an_upgrade_list_edit_keeps_phrases_and_parses_as_one_list_item() {
        let old = "- Existing photo albums sort once, automatically, after the upgrade. Copies now keep small pictures on the disk while they load, so leave some free space.\n";
        let new = "- This version sorts again: each walk's photo album is sorted once, automatically, the first time it is opened after the upgrade, which takes extra time for a while. Captions and the order you chose are kept. Copies keep small pictures on the disk while they load, so leave some free space.\n";
        let rows = compare(old, new);
        let [
            Row::Changed {
                old: old_range,
                new: new_range,
                kind: BlockKind::ListItem,
                phrases: Some(parts),
            },
        ] = rows.as_slice()
        else {
            panic!("expected one edited list item: {rows:?}")
        };
        assert_eq!(old_range, &(0..old.len() - 1));
        assert_eq!(new_range, &(0..new.len() - 1));
        assert_eq!(
            parts,
            &vec![
                same("- "),
                replaced(
                    "Existing photo albums sort once, automatically, after the upgrade. Copies now",
                    "This version sorts again: each walk's photo album is sorted once, automatically, the first time it is opened after the upgrade, which takes extra time for a while. Captions and the order you chose are kept. Copies"
                ),
                same(" keep small pictures on the disk while they load, so leave some free space.")
            ]
        );
        let marked = marked(parts);
        let root = markdown::to_mdast(&marked.source, &markdown::ParseOptions::gfm()).unwrap();
        let [Node::List(list)] = root.children().unwrap().as_slice() else {
            panic!("expected a list: {root:?}")
        };
        assert!(matches!(list.children.as_slice(), [Node::ListItem(_)]));
    }
}
