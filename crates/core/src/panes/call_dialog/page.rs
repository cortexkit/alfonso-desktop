//! The page parts supported by the desktop and the words each part speaks.

pub use occipital_lang::{Decimal, DisplayText, MarkdownKind, Tree, TreeNode, TreeValue};

pub mod refresh;

use crate::panes::{
    call_view::{
        page::{PageParts, PagePictures},
        resumed,
    },
    document,
};
use crate::wire::tool_display::{
    Call, Display, PinView, Read, Slot, SlotState, ToolDisplay, page_reads,
};
use crate::wire::transcript::{ExactMessage, Key, Message};

/// Requests for a single open call. The caller keeps the attempts for this
/// opening, so a missing answer or an error does not trigger a loop. What is
/// recorded of the call is on its entry in the chat's list, and a detail is read
/// only when that says that there is one.
pub fn reads(display: &ToolDisplay, chat: &Key, call: &Call) -> Vec<Read> {
    let view = match display.pin(&call.pin) {
        None => return vec![Read::Views(vec![call.pin.clone()], Default::default())],
        Some(PinView::Unknown) => return Vec::new(),
        Some(PinView::View(view)) => view,
    };
    let Some(digest) = &view.page else {
        return Vec::new();
    };
    let mut reads = Vec::new();
    if display.kept_template(digest).is_none() && !display.unsupported_template(digest) {
        reads.push(Read::Template(digest.clone()));
    }
    let has_detail = display
        .record(chat, &call.key)
        .is_some_and(|record| record.detail);
    if has_detail && display.kept_detail(chat, &call.key).is_none() {
        reads.push(Read::Detail(chat.clone(), call.key.clone()));
    }
    reads
}

/// Whether an opened call shows the query that its stored record names, and no
/// page: a resumed web search
/// ([`resumed::pinned`]) whose view, held, has a `summary` to word it and no
/// page. Its detail is never read: the summary words only the record.
pub fn reads_stored_query(display: &ToolDisplay, call: &Call) -> bool {
    resumed::pinned(call)
        && matches!(
            display.pin(&call.pin),
            Some(PinView::View(view)) if view.page.is_none() && view.summary.is_some()
        )
}

/// The evaluated page and its slots, but only if all parts can be drawn: a
/// page of the older parts as before, or a page holding a newer part whose
/// every node lowers ([`crate::panes::call_view::page::complete`]).
pub fn evaluated(
    display: &ToolDisplay,
    chat: &Key,
    call: &Call,
    exact: Option<&ExactMessage>,
    now: u64,
    zone: &str,
) -> Option<(Tree, Vec<Slot>)> {
    evaluated_with_reads(display, chat, call, exact, None, now, zone)
}

/// [`evaluated`], with the answers of the page's named reads when `reads`
/// is the stored message holding `call` and the opening that reads for it
/// ([`ToolDisplay::page_with_reads`]). A page that holds them is drawn by
/// the same rule as any other.
pub fn evaluated_with_reads(
    display: &ToolDisplay,
    chat: &Key,
    call: &Call,
    exact: Option<&ExactMessage>,
    reads: Option<(&Message, &page_reads::Opening)>,
    now: u64,
    zone: &str,
) -> Option<(Tree, Vec<Slot>)> {
    let page = match reads {
        Some(reads) => display.page_with_reads(chat, call, exact, reads, now, zone),
        None => display.page(chat, call, exact, now, zone),
    };
    match page {
        Display::Rich { tree, slots } if drawn_page(&tree) => Some((tree, slots)),
        _ => None,
    }
}

/// Whether the dialog draws `tree` as a page. A page holding a newer part
/// is drawn only when the whole of it lowers; a page of older parts keeps
/// the rule it always had.
pub fn drawn_page(tree: &Tree) -> bool {
    if has_new_parts(tree) {
        crate::panes::call_view::page::complete(tree)
    } else {
        drawable_page(tree)
    }
}

/// What View says when no page can be drawn. An unnamed provider stays
/// unnamed rather than guessing from the tool's name.
pub fn missing(tool: &str, provider: Option<&str>) -> (String, String) {
    let writer = provider.unwrap_or("The module that provides the tool");
    (
        format!("{tool} has no view of its own yet"),
        format!(
            "Its input and output are under Raw. {writer} writes the view, as it writes the tool."
        ),
    )
}

/// The components this app draws in a tool row. A tree with any other is
/// drawn as the call's chip.
pub(crate) const ROW_PARTS: &[&str] = &[
    "ToolHeader",
    "ToolText",
    "Slot",
    "Elapsed",
    "Agent",
    "Model",
    "Badge",
    "Styled",
    "Card",
    "TextContent",
    "InlineCode",
    "Stat",
    "Progress",
    "Divider",
];

/// The components this app draws on a tool page in addition to those in
/// [`ROW_PARTS`] and the newer ones it lowers ([`NEW_PARTS`]). A page
/// holding any other is drawn as the call's input and output alone.
pub(crate) const PAGE_PARTS: &[&str] = &[
    "CardHeader",
    "CodeBlock",
    "FileContent",
    "Diff",
    "Callout",
    "OpenItem",
    "ShellOutput",
];

/// The page-only components of the tool catalog's version 1.1, besides
/// those above. Each is lowered to the dialog's own parts
/// ([`crate::panes::call_view::page`]); none is drawn in a row, and `Fact`
/// only ever stands inside `Facts`.
pub const NEW_PARTS: &[&str] = &[
    "Output",
    "FileChanges",
    "FileLines",
    "SparseLines",
    "Picture",
    "Matches",
    "Facts",
    "Fact",
    "State",
    "Fold",
    "Rows",
    "Parties",
    "Hint",
];

/// Whether any node of `tree` is one of [`NEW_PARTS`]. Such a page is drawn
/// from its lowered parts.
pub fn has_new_parts(tree: &Tree) -> bool {
    fn any(nodes: &[TreeNode]) -> bool {
        nodes.iter().any(|node| match node {
            TreeNode::Component { name, children, .. } => {
                NEW_PARTS.contains(&name.as_str()) || any(children)
            }
            TreeNode::Markdown { children, .. } => any(children),
            _ => false,
        })
    }
    any(&tree.blocks)
}

/// Whether every node of `tree` is one this app draws in a row.
pub fn drawable(tree: &Tree) -> bool {
    every(&tree.blocks, &|name| ROW_PARTS.contains(&name))
}

/// Whether every node of `tree` is one this app draws on a page. A page may
/// also hold paragraphs of text, since an inline component such as
/// `OpenItem` always arrives inside one.
pub fn drawable_page(tree: &Tree) -> bool {
    tree.blocks.iter().all(|node| match node {
        TreeNode::Markdown {
            kind: MarkdownKind::Paragraph,
            children,
        } => inline(children),
        node => every(std::slice::from_ref(node), &|name| {
            ROW_PARTS.contains(&name) || PAGE_PARTS.contains(&name)
        }),
    })
}

/// A shell page either names a background task or follows its own call.
#[derive(Clone, Copy)]
pub enum ShellOutput<'a> {
    Call,
    Task(&'a str),
}

impl<'a> ShellOutput<'a> {
    pub fn from_props(props: &'a [(DisplayText, TreeValue)]) -> Self {
        match prop(props, "task") {
            Some(TreeValue::String(task)) => Self::Task(task.as_str()),
            _ => Self::Call,
        }
    }

    pub fn first(nodes: &'a [TreeNode]) -> Option<Self> {
        nodes.iter().find_map(|node| match node {
            TreeNode::Component { name, props, .. } if name.as_str() == "ShellOutput" => {
                Some(Self::from_props(props))
            }
            TreeNode::Component { children, .. } => Self::first(children),
            _ => None,
        })
    }
}

/// A file name in a change card is useful only when it distinguishes the
/// card from another named change on the same page.
pub fn several_named_diffs(tree: &Tree) -> bool {
    fn count(nodes: &[TreeNode]) -> usize {
        nodes
            .iter()
            .map(|node| match node {
                TreeNode::Component {
                    name,
                    props,
                    children,
                    ..
                } => {
                    usize::from(name.as_str() == "Diff" && !text_prop(props, "path").is_empty())
                        + count(children)
                }
                _ => 0,
            })
            .sum()
    }
    count(&tree.blocks) >= 2
}

/// A written or read file and the line boundary between its preview and the rest.
pub struct FileContent<'a> {
    pub path: &'a str,
    pub text: &'a str,
    lines: usize,
    cut: usize,
    hidden: usize,
}

impl<'a> FileContent<'a> {
    pub fn from_props(props: &'a [(DisplayText, TreeValue)]) -> Self {
        // The template supplies the whole file, not a cut preview.
        Self::of(text_prop(props, "path"), text_prop(props, "text"))
    }

    pub fn of(path: &'a str, text: &'a str) -> Self {
        // A document needs a contiguous prefix so its Markdown can still be
        // parsed.
        Self::new(path, text, 17)
    }

    fn new(path: &'a str, text: &'a str, limit: usize) -> Self {
        let lines = text.lines().count();
        let mut kept = limit.min(lines);
        // A table's head without the row of dashes below it is no table yet,
        // and would show its bars. It stays with the rows that are hidden.
        if kept > 1 && document::language(path) == "markdown" {
            let mut around = text.lines().skip(kept - 1);
            if around.next().is_some_and(|head| head.contains('|'))
                && around.next().is_some_and(is_table_rule)
            {
                kept -= 1;
            }
        }
        let hidden = lines - kept;
        let cut = if hidden == 0 {
            text.len()
        } else {
            text.split_inclusive('\n').take(kept).map(str::len).sum()
        };
        Self {
            path,
            text,
            lines,
            cut,
            hidden,
        }
    }

    pub fn is_markdown(&self) -> bool {
        document::language(self.path) == "markdown"
    }

    pub fn line_count(&self) -> String {
        let unit = if self.lines == 1 { "line" } else { "lines" };
        format!("{} {unit}", self.lines)
    }

    pub fn preview(&self) -> (&'a str, usize) {
        (&self.text[..self.cut], self.hidden)
    }
}

/// Whether `line` is the row of dashes between a table's head and its rows.
fn is_table_rule(line: &str) -> bool {
    line.contains('|')
        && line.contains('-')
        && line
            .chars()
            .all(|mark| matches!(mark, '|' | '-' | ':' | '>' | ' ' | '\t'))
}

fn every(nodes: &[TreeNode], known: &dyn Fn(&str) -> bool) -> bool {
    nodes.iter().all(|node| match node {
        TreeNode::Component { name, children, .. } => {
            known(name.as_str()) && every(children, known)
        }
        TreeNode::Text(_) => true,
        _ => false,
    })
}

/// The components this app draws inside a page's paragraph, in the run of
/// its text.
const INLINE_PARTS: &[&str] = &["OpenItem", "InlineCode", "Badge", "Agent", "Model"];

/// Whether a paragraph's contents are all ones this app draws in a line of
/// text: words, code spans, emphasis and the inline components it knows.
pub(crate) fn inline(nodes: &[TreeNode]) -> bool {
    nodes.iter().all(|node| match node {
        TreeNode::Text(_) | TreeNode::Reference(_) => true,
        TreeNode::Markdown { kind, children } => match kind {
            MarkdownKind::Code(_) | MarkdownKind::SoftBreak | MarkdownKind::HardBreak => true,
            MarkdownKind::Emphasis | MarkdownKind::Strong | MarkdownKind::Strikethrough => {
                inline(children)
            }
            _ => false,
        },
        TreeNode::Component { name, .. } => INLINE_PARTS.contains(&name.as_str()),
        _ => false,
    })
}

/// Append the words a screen reader hears for a page or row part.
pub fn say(
    node: &TreeNode,
    path: &[usize],
    parts: &mut Vec<String>,
    waiting: &[Slot],
    now_ms: u64,
) {
    say_lowered(node, path, parts, waiting, now_ms, None);
}

/// Like [`say`], for a page lowered to the dialog's parts when it holds a
/// newer part: those parts' words come from `lowered`.
pub fn say_lowered(
    node: &TreeNode,
    path: &[usize],
    parts: &mut Vec<String>,
    waiting: &[Slot],
    now_ms: u64,
    lowered: Option<&PageParts>,
) {
    let reading = Reading {
        waiting,
        now_ms,
        copying: false,
        shell: &no_shell,
        lowered,
        pictures: None,
    };
    words(node, path, parts, &reading);
}

/// Copy a page's readable words, but preserve the exact text of written files.
pub fn copy_text(tree: &Tree, waiting: &[Slot], now_ms: u64) -> Option<String> {
    copy_text_with_shell(tree, waiting, now_ms, |_| None)
}

/// Copy the live shell output where it replaces the template's fallback.
pub fn copy_text_with_shell<'a>(
    tree: &Tree,
    waiting: &[Slot],
    now_ms: u64,
    shell: impl Fn(ShellOutput<'_>) -> Option<&'a str>,
) -> Option<String> {
    let reading = Reading {
        waiting,
        now_ms,
        copying: true,
        shell: &shell,
        lowered: None,
        pictures: None,
    };
    let parts = read_blocks(tree, &reading);
    (!parts.is_empty()).then(|| parts.join("\n"))
}

/// What Copy (`copying`) or a screen reader takes from a page lowered to
/// the dialog's parts, one entry for each block that shows something, in
/// reading order and untrimmed.
pub(crate) fn lowered_words(
    tree: &Tree,
    lowered: &PageParts,
    waiting: &[Slot],
    now_ms: u64,
    copying: bool,
) -> Vec<String> {
    let pictures = (!copying).then(|| lowered.pictures());
    let reading = Reading {
        waiting,
        now_ms,
        copying,
        shell: &no_shell,
        lowered: Some(lowered),
        pictures: pictures.as_ref(),
    };
    let mut parts = read_blocks(tree, &reading);
    if let Some(pictures) = pictures.filter(|_| lowered.attachments_before.is_none()) {
        parts.extend(
            pictures
                .attached
                .iter()
                .map(|&at| lowered.attachments[at].name.clone()),
        );
    }
    parts
}

fn read_blocks<'a, F>(tree: &Tree, reading: &Reading<'_, F>) -> Vec<String>
where
    F: Fn(ShellOutput<'_>) -> Option<&'a str>,
{
    let mut parts = Vec::new();
    for (index, node) in tree.blocks.iter().enumerate() {
        words(node, &[index], &mut parts, reading);
    }
    parts
}

/// A reading that follows no shell keeps every ShellOutput's own content.
fn no_shell<'a>(_: ShellOutput<'_>) -> Option<&'a str> {
    None
}

/// How one page is being read, for Copy or for a screen reader.
struct Reading<'r, F> {
    waiting: &'r [Slot],
    now_ms: u64,
    copying: bool,
    shell: &'r F,
    /// The page lowered to the dialog's parts, when it holds any newer
    /// component. Their words and a followed shell's live output then
    /// come from the lowered page.
    lowered: Option<&'r PageParts>,
    pictures: Option<&'r PagePictures>,
}

fn words<'a, F>(node: &TreeNode, path: &[usize], parts: &mut Vec<String>, reading: &Reading<'_, F>)
where
    F: Fn(ShellOutput<'_>) -> Option<&'a str>,
{
    if let (Some(lowered), Some(pictures)) = (reading.lowered, reading.pictures) {
        if lowered.attachments_before.as_deref() == Some(path) {
            parts.extend(
                pictures
                    .attached
                    .iter()
                    .map(|&at| lowered.attachments[at].name.clone()),
            );
        }
        if pictures
            .hidden
            .iter()
            .any(|&(block, _)| lowered.blocks[block].path == path)
        {
            return;
        }
    }
    let TreeNode::Component {
        name,
        props,
        children,
        ..
    } = node
    else {
        match node {
            TreeNode::Text(text) | TreeNode::Reference(text) => {
                parts.push(text.as_str().to_string());
            }
            TreeNode::Markdown {
                kind: MarkdownKind::Code(code),
                ..
            } => parts.push(code.as_str().to_string()),
            // A paragraph reads as one phrase, its pieces joined as the
            // line shows them (its text carries its own spaces), not as
            // a list of fragments.
            TreeNode::Markdown { children, .. } => {
                let mut phrase = Vec::new();
                for (index, child) in children.iter().enumerate() {
                    let mut child_path = path.to_vec();
                    child_path.push(index);
                    words(child, &child_path, &mut phrase, reading);
                }
                let words = phrase.concat();
                if !words.trim().is_empty() {
                    parts.push(words);
                }
            }
            _ => {}
        }
        return;
    };
    let copying = reading.copying;
    if let Some(lowered) = reading.lowered {
        match name.as_str() {
            name if NEW_PARTS.contains(&name) => {
                parts.extend(lowered.block_words(path, copying));
                return;
            }
            "ShellOutput" => {
                if let Some(text) = lowered.live_output(path) {
                    if !text.is_empty() {
                        parts.push(text.into());
                    }
                    return;
                }
            }
            _ => {}
        }
    }
    let mut said = |words: String| {
        if !words.trim().is_empty() {
            parts.push(words);
        }
    };
    match name.as_str() {
        // Both components carry their words in props, not child nodes.
        // A page consisting of just a header and a diff needs them too.
        "CardHeader" => {
            said(string(props, "title"));
            return said(string(props, "subtitle"));
        }
        "Diff" => {
            let Some(TreeValue::List(hunks)) = prop(props, "hunks") else {
                return;
            };
            let lines: Vec<_> = hunks
                .iter()
                .filter_map(super::hunk::read_hunk)
                .flat_map(|hunk| super::hunk::hunk_lines(&hunk))
                .collect();
            if !lines.is_empty() {
                parts.push(lines.join("\n"));
            }
            return;
        }
        "ToolHeader" => {
            said(string(props, "title"));
            // The failure mark is only a colour on the icon, which a
            // screen reader can't see, so it says the word.
            if boolean(props, "failed") {
                said("failed".into());
            }
            said(string(props, "subtitle"));
        }
        "Slot" => match reading.waiting.iter().find(|slot| slot.path == path) {
            Some(slot) if slot.state == SlotState::Loading => return said("loading".into()),
            Some(_) => return said("not kept".into()),
            None => {}
        },
        "Elapsed" => {
            let start = number(props, "start").unwrap_or(0.) as u64;
            let end = number(props, "end").map_or(reading.now_ms, |end| end as u64);
            return said(clock(end.saturating_sub(start)));
        }
        "InlineCode" => return said(string(props, "code")),
        "CodeBlock" => {
            let text = string(props, "codeString");
            if copying {
                parts.push(text);
            } else {
                said(format!(
                    "Code, {}",
                    crate::panes::call_view::line_count(&text)
                ));
            }
            return;
        }
        "FileContent" => {
            if copying {
                parts.push(string(props, "text"));
                return;
            }
            return said(format!(
                "File, {}",
                FileContent::from_props(props).line_count()
            ));
        }
        "ShellOutput" => {
            if let Some(text) = (reading.shell)(ShellOutput::from_props(props)) {
                if !text.is_empty() {
                    parts.push(text.into());
                }
                return;
            }
        }
        "OpenItem" => {
            return said(non_empty_string(
                string(props, "label"),
                string(props, "id"),
            ));
        }
        "Stat" => {
            said(string(props, "label"));
            said(match prop(props, "value") {
                Some(TreeValue::Number(n)) => n.to_string(),
                Some(TreeValue::String(text)) => text.as_str().to_string(),
                _ => String::new(),
            });
            return;
        }
        "Badge" | "ToolText" | "TextContent" => {
            let own = string(props, "text");
            if !own.is_empty() {
                return said(own);
            }
        }
        "Agent" | "Model" => return said(string(props, "id")),
        _ => {}
    }
    for (index, child) in children.iter().enumerate() {
        let mut child_path = path.to_vec();
        child_path.push(index);
        words(child, &child_path, parts, reading);
    }
}

pub fn prop<'a>(
    props: &'a [(occipital_lang::DisplayText, TreeValue)],
    key: &str,
) -> Option<&'a TreeValue> {
    props
        .iter()
        .find(|(name, _)| name.as_str() == key)
        .map(|(_, value)| value)
}

pub fn string(props: &[(occipital_lang::DisplayText, TreeValue)], key: &str) -> String {
    text_prop(props, key).into()
}

fn text_prop<'a>(props: &'a [(DisplayText, TreeValue)], key: &str) -> &'a str {
    match prop(props, key) {
        Some(TreeValue::String(text)) => text.as_str(),
        _ => "",
    }
}

pub fn number(props: &[(occipital_lang::DisplayText, TreeValue)], key: &str) -> Option<f64> {
    match prop(props, key) {
        Some(TreeValue::Number(n)) => n.to_string().parse().ok(),
        _ => None,
    }
}

pub fn boolean(props: &[(occipital_lang::DisplayText, TreeValue)], key: &str) -> bool {
    matches!(prop(props, key), Some(TreeValue::Boolean(true)))
}

/// A duration as the language's `Elapsed` shows it: m:ss under an hour,
/// h:mm:ss from an hour, at most 9:59:59.
pub fn clock(ms: u64) -> String {
    let seconds = (ms / 1000).min(9 * 3600 + 59 * 60 + 59);
    match seconds {
        s if s < 3600 => format!("{}:{:02}", s / 60, s % 60),
        s => format!("{}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60),
    }
}

fn non_empty_string(text: String, fallback: String) -> String {
    if text.is_empty() { fallback } else { text }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_preview_preserves_line_endings_and_never_cuts_a_character() {
        let file = FileContent::new("notes.MARKDOWN", "é\r\n\r\nlast\n", 2);
        assert!(file.is_markdown());
        assert_eq!(file.line_count(), "3 lines");
        assert_eq!(file.preview(), ("é\r\n\r\n", 1));
        assert_eq!(file.text, "é\r\n\r\nlast\n");
    }

    #[test]
    fn a_preview_never_ends_between_a_tables_head_and_its_dashes() {
        let text = "# Tides\n\n| Harbour | High |\n| --- | ---: |\n| North | 4.1 |\n";
        let (shown, hidden) = FileContent::new("tides.md", text, 3).preview();
        assert_eq!((shown, hidden), ("# Tides\n\n", 3), "the bars would show");
        for limit in [2, 4] {
            let (shown, hidden) = FileContent::new("tides.md", text, limit).preview();
            assert_eq!((shown.lines().count(), hidden), (limit, 5 - limit));
        }
        let (code, _) = FileContent::new("tides.txt", text, 3).preview();
        assert_eq!(code.lines().count(), 3, "plain text shows its bars anyway");
    }

    #[test]
    fn a_limit_at_or_past_the_end_has_nothing_to_reveal() {
        let file = FileContent::new("lines.txt", "only line\n", 1);
        assert!(!file.is_markdown());
        assert_eq!(file.line_count(), "1 line");
        assert_eq!(file.preview(), (file.text, 0));
        assert_eq!(FileContent::new("empty.txt", "", 1).preview(), ("", 0));
    }
}
