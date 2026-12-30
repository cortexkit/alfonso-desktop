//! The one walk over a page: it checks every node, and lowers each newer
//! component in the branch the dialog shows to the dialog's parts.

use std::collections::HashSet;

use super::{
    ChangeKind, Control, Destination, FileChange, FoundLine, MatchGroup, NO_OUTPUT, NumberedLines,
    OutputStream, PICTURE_UNAVAILABLE, Page, PageBlock, PagePart, PageParts, PageRow,
    Unrepresentable, Why, repeats_title, words,
};
use crate::panes::call_dialog::{
    hunk,
    page::{
        self as tree, DisplayText, MarkdownKind, NEW_PARTS, PAGE_PARTS, ROW_PARTS, ShellOutput,
        Tree, TreeNode, TreeValue, prop,
    },
};
use crate::panes::call_view::{
    CompletionMark, HintStyle, Part, Row, StateKind, TableRow, WordsFold, attached_pictures,
    returned_picture,
};
use crate::wire::transcript::ToolFile;

type Props = [(DisplayText, TreeValue)];

pub(super) fn project(tree: &Tree, page: &Page<'_>) -> Result<PageParts, Unrepresentable> {
    let mut walk = Walk {
        page,
        out: PageParts::default(),
        first_output: None,
    };
    for (index, node) in tree.blocks.iter().enumerate() {
        match node {
            TreeNode::Markdown {
                kind: MarkdownKind::Paragraph,
                children,
            } => {
                if !tree::inline(children) {
                    return Err(reject(vec![index], Why::UnknownNode));
                }
                walk.paragraph(children, &[index]);
                if !children.is_empty() {
                    walk.output_at(&[index]);
                }
            }
            TreeNode::Component { .. } | TreeNode::Text(_) => walk.node(node, vec![index], true)?,
            _ => return Err(reject(vec![index], Why::UnknownNode)),
        }
    }
    let named = walk
        .out
        .blocks
        .iter()
        .flat_map(|block| &block.parts)
        .filter_map(|part| match part {
            PagePart::Native(Part::Picture(file)) => file.sha256.as_deref(),
            _ => None,
        })
        .collect::<HashSet<_>>();
    walk.out.attachments = attached_pictures(page.media)
        .filter(|file| file.sha256.as_deref().is_some_and(|id| !named.contains(id)))
        .collect();
    if !walk.out.attachments.is_empty() {
        walk.out.attachments_before = walk.first_output.take().map(|path| above(tree, path));
    }
    walk.out.nothing = walk.out.attachments.is_empty()
        && tree
            .blocks
            .iter()
            .enumerate()
            .all(|(index, node)| walk.blank(node, &[index]));
    Ok(walk.out)
}

/// A picture goes above a horizontal card, not beside the output inside it.
fn above(tree: &Tree, mut path: Vec<usize>) -> Vec<usize> {
    let mut nodes = &tree.blocks[..];
    for (depth, &index) in path.iter().enumerate() {
        let Some(TreeNode::Component {
            name,
            props,
            children,
            ..
        }) = nodes.get(index)
        else {
            break;
        };
        if name.as_str() == "Card" && tree::string(props, "direction") == "row" {
            path.truncate(depth + 1);
            break;
        }
        nodes = children;
    }
    path
}

fn reject(path: Vec<usize>, why: Why) -> Unrepresentable {
    Unrepresentable { path, why }
}

struct Walk<'w, 'a> {
    page: &'w Page<'a>,
    out: PageParts,
    first_output: Option<Vec<usize>>,
}

impl Walk<'_, '_> {
    fn output_at(&mut self, path: &[usize]) {
        if !self.page.media.is_empty() && self.first_output.is_none() {
            self.first_output = Some(path.to_vec());
        }
    }

    /// Check `node` and lower the newer components in it. `shown` is false
    /// inside a shell's content that its live output replaces: that content
    /// is checked, but neither lowered nor read. A Slot's content is lowered
    /// like any other; a waiting Slot holds none until it is ready.
    fn node(
        &mut self,
        node: &TreeNode,
        path: Vec<usize>,
        shown: bool,
    ) -> Result<(), Unrepresentable> {
        let TreeNode::Component {
            name,
            props,
            children,
            ..
        } = node
        else {
            return match node {
                TreeNode::Text(text) => {
                    if shown && !text.as_str().trim().is_empty() {
                        self.output_at(&path);
                    }
                    Ok(())
                }
                _ => Err(reject(path, Why::UnknownNode)),
            };
        };
        let name = name.as_str();
        if name == "Fact" {
            return Err(reject(path, Why::FactOutsideFacts));
        }
        if NEW_PARTS.contains(&name) {
            let parts =
                lower(name, props, children, self.page).map_err(|why| reject(path.clone(), why))?;
            if shown {
                if parts.iter().any(|part| match part {
                    PagePart::Text { .. }
                    | PagePart::Native(Part::Words { .. })
                    | PagePart::Lines(_)
                    | PagePart::Matches { .. }
                    | PagePart::FileChanges(_) => true,
                    PagePart::Output { streams, .. } => !streams.is_empty(),
                    _ => false,
                }) {
                    self.output_at(&path);
                }
                self.controls(&path, &parts);
                self.out.blocks.push(PageBlock { path, parts });
            }
            return Ok(());
        }
        if !ROW_PARTS.contains(&name) && !PAGE_PARTS.contains(&name) {
            return Err(reject(path, Why::UnknownComponent(name.into())));
        }
        let mut inner = shown;
        match name {
            "OpenItem" if shown => {
                if let Some(to) =
                    Destination::of(&tree::string(props, "id")).filter(Destination::openable)
                {
                    self.out.controls.push((path.clone(), Control::Open(to)));
                }
            }
            "ShellOutput" if shown => {
                if let Some(text) = (self.page.shell)(ShellOutput::from_props(props)) {
                    if !text.is_empty() {
                        self.output_at(&path);
                    }
                    self.out.live.push((path.clone(), text));
                    inner = false;
                }
            }
            "CodeBlock" if shown && !tree::string(props, "codeString").is_empty() => {
                self.output_at(&path);
            }
            "FileContent" if shown && !tree::string(props, "text").is_empty() => {
                self.output_at(&path);
            }
            "TextContent" if shown && !tree::string(props, "text").is_empty() => {
                self.output_at(&path);
            }
            "ToolText"
                if shown
                    && tree::string(props, "tone").is_empty()
                    && !tree::string(props, "text").is_empty() =>
            {
                self.output_at(&path);
            }
            _ => {}
        }
        for (index, child) in children.iter().enumerate() {
            let mut at = path.clone();
            at.push(index);
            self.node(child, at, inner)?;
        }
        Ok(())
    }

    /// The links in a paragraph that open something.
    fn paragraph(&mut self, nodes: &[TreeNode], path: &[usize]) {
        for (index, node) in nodes.iter().enumerate() {
            let mut at = path.to_vec();
            at.push(index);
            match node {
                TreeNode::Component { name, props, .. } if name.as_str() == "OpenItem" => {
                    if let Some(to) =
                        Destination::of(&tree::string(props, "id")).filter(Destination::openable)
                    {
                        self.out.controls.push((at, Control::Open(to)));
                    }
                }
                TreeNode::Markdown { children, .. } => self.paragraph(children, &at),
                _ => {}
            }
        }
    }

    fn controls(&mut self, path: &[usize], parts: &[PagePart]) {
        for part in parts {
            let opens: Vec<_> = match part {
                PagePart::Rows(rows) => rows.iter().filter_map(|row| row.open.clone()).collect(),
                PagePart::Matches { groups, .. } => groups
                    .iter()
                    .filter_map(|group| group.open.clone())
                    .collect(),
                PagePart::Native(Part::Words { fold: Some(_), .. })
                | PagePart::Text { fold: Some(_), .. } => {
                    self.out.controls.push((path.to_vec(), Control::ShowAll));
                    Vec::new()
                }
                _ => Vec::new(),
            };
            self.out.controls.extend(
                opens
                    .into_iter()
                    .filter(Destination::openable)
                    .map(|to| (path.to_vec(), Control::Open(to))),
            );
        }
    }

    /// Whether a block shows nothing: a newer component whose every part was
    /// left out, or a Card holding only such blocks.
    fn blank(&self, node: &TreeNode, path: &[usize]) -> bool {
        match node {
            TreeNode::Component { name, .. } if NEW_PARTS.contains(&name.as_str()) => {
                self.out.block(path).is_none_or(<[_]>::is_empty)
            }
            TreeNode::Component { name, children, .. } if name.as_str() == "Card" => {
                children.iter().enumerate().all(|(index, child)| {
                    let mut at = path.to_vec();
                    at.push(index);
                    self.blank(child, &at)
                })
            }
            TreeNode::Text(text) => text.as_str().trim().is_empty(),
            _ => false,
        }
    }
}

/// One newer component's parts, or why it can't be drawn.
fn lower(
    name: &str,
    props: &Props,
    children: &[TreeNode],
    page: &Page<'_>,
) -> Result<Vec<PagePart>, Why> {
    if name == "Facts" {
        return facts(children, page.title);
    }
    if !children.is_empty() {
        return Err(Why::UnexpectedChild(name.into()));
    }
    match name {
        "Output" => output(props),
        "FileChanges" => file_changes(props),
        "FileLines" => file_lines(props),
        "SparseLines" => sparse_lines(props),
        "Picture" => picture(props, page.media),
        "Matches" => matches(props),
        "State" => state(props),
        "Fold" => fold(props),
        "Rows" => rows(props),
        "Parties" => parties(props),
        "Hint" => Ok(vec![PagePart::Native(Part::Hint {
            text: required_text(props, "text")?,
            style: HintStyle::Quiet,
        })]),
        _ => Err(Why::UnknownComponent(name.into())),
    }
}

fn facts(children: &[TreeNode], title: Option<&str>) -> Result<Vec<PagePart>, Why> {
    let mut rows = Vec::new();
    for child in children {
        let (props, grandchildren) = match child {
            TreeNode::Component {
                name,
                props,
                children,
                ..
            } if name.as_str() == "Fact" => (props, children),
            // A newline between Fact tags becomes a soft break in the evaluated page.
            TreeNode::Markdown {
                kind: MarkdownKind::SoftBreak,
                children,
            } if children.is_empty() => continue,
            TreeNode::Text(text) if text.as_str().trim().is_empty() => continue,
            TreeNode::Component { name, .. } => {
                return Err(Why::UnexpectedChild(name.as_str().into()));
            }
            _ => return Err(Why::UnexpectedChild("Facts".into())),
        };
        if !grandchildren.is_empty() {
            return Err(Why::UnexpectedChild("Fact".into()));
        }
        let label = required_text(props, "label")?;
        let unit = text(props, "unit")?;
        if !matches!(unit.as_deref(), None | Some("bytes" | "count")) {
            return Err(Why::Invalid("unit"));
        }
        let detail = text(props, "detail")?.filter(|detail| !detail.trim().is_empty());
        let Some(value) = fact_value(&label, prop(props, "value"), unit.as_deref())? else {
            continue;
        };
        if repeats_title(title, &value, detail.as_deref()) {
            continue;
        }
        rows.push(TableRow {
            name: label,
            text: value,
            code: detail,
        });
    }
    Ok(if rows.is_empty() {
        Vec::new()
    } else {
        vec![PagePart::Native(Part::Table {
            rows,
            refusal: None,
        })]
    })
}

/// A fact's value in words, or none for a value that is null, empty or an
/// empty list. Text stays as given; a yes or no and a list read as words.
fn fact_value(
    label: &str,
    value: Option<&TreeValue>,
    unit: Option<&str>,
) -> Result<Option<String>, Why> {
    Ok(match value {
        None | Some(TreeValue::Null) => None,
        Some(TreeValue::String(text)) => {
            Some(text.as_str().to_owned()).filter(|text| !text.trim().is_empty())
        }
        Some(TreeValue::Boolean(yes)) => Some(if *yes { "Yes" } else { "No" }.into()),
        Some(TreeValue::Number(n)) => Some(words::number_fact(label, &n.to_string(), unit)),
        Some(TreeValue::List(items)) => {
            let items = items
                .iter()
                .map(|item| match item {
                    TreeValue::String(text) => Ok(text.as_str()),
                    _ => Err(Why::Invalid("value")),
                })
                .collect::<Result<Vec<_>, _>>()?;
            (!items.is_empty()).then(|| items.join(", "))
        }
        Some(_) => return Err(Why::Invalid("value")),
    })
}

fn output(props: &Props) -> Result<Vec<PagePart>, Why> {
    let given = list(props, "streams")?.ok_or(Why::Missing("streams"))?;
    let lines = whole(props, "lines")?;
    let bytes = whole(props, "bytes")?;
    let exit = integer(props, "exitCode")?;
    let running = flag(props, "running")?.unwrap_or(false);
    let (mut out, mut err) = (None, None);
    for stream in given {
        let fields = record(stream, "streams")?;
        let error = match required_text(fields, "name")?.as_str() {
            "out" => false,
            "err" => true,
            _ => return Err(Why::BadStream),
        };
        let start = required_text(fields, "start")?;
        let end = text(fields, "end")?;
        let omitted = (
            whole(fields, "omittedLines")?,
            whole(fields, "omittedBytes")?,
        );
        let held = if error { &mut err } else { &mut out };
        if held.is_some() {
            return Err(Why::DuplicateStream);
        }
        // Without an end, the start is the whole stream: nothing was left out.
        let gap = end.as_ref().and_then(|_| words::gap(omitted.0, omitted.1));
        *held = Some(OutputStream {
            error,
            start,
            gap,
            end,
        });
    }
    let streams: Vec<_> = [out, err]
        .into_iter()
        .flatten()
        .filter(|stream| !stream.is_empty())
        .collect();
    let caption = |copies| {
        PagePart::Native(Part::Caption {
            label: "Output".into(),
            facts: words::output_facts(lines, bytes, exit, running),
            copies,
        })
    };
    if streams.is_empty() {
        return Ok(vec![
            caption(None),
            PagePart::Native(Part::Hint {
                text: NO_OUTPUT.into(),
                style: HintStyle::Quiet,
            }),
        ]);
    }
    Ok(vec![
        caption(Some(words::streams_text(&streams))),
        PagePart::Output { streams, running },
    ])
}

fn file_changes(props: &Props) -> Result<Vec<PagePart>, Why> {
    let files = list(props, "files")?.ok_or(Why::Missing("files"))?;
    let mut changes = Vec::new();
    for file in files {
        let fields = record(file, "files")?;
        let path = required_text(fields, "path")?;
        let from = text(fields, "from")?;
        let change = match text(fields, "change")?.as_deref() {
            None | Some("edit") => ChangeKind::Edit,
            Some("new") => ChangeKind::New,
            Some("delete") => ChangeKind::Delete,
            Some("move") => ChangeKind::Move(from.clone()),
            Some(_) => return Err(Why::BadChange),
        };
        if from.is_some() && !matches!(change, ChangeKind::Move(_)) {
            return Err(Why::FromWithoutMove);
        }
        let hunks = list(fields, "hunks")?
            .ok_or(Why::Missing("hunks"))?
            .iter()
            .map(|value| {
                let TreeValue::Record(hunk) = value else {
                    return Err(Why::BadHunk);
                };
                whole(hunk, "oldStart")?;
                whole(hunk, "newStart")?;
                hunk::read_supplied(value).ok_or(Why::BadHunk)
            })
            .collect::<Result<_, _>>()?;
        changes.push(FileChange {
            path,
            change,
            hunks,
        });
    }
    Ok(if changes.is_empty() {
        Vec::new()
    } else {
        vec![PagePart::FileChanges(changes)]
    })
}

fn file_lines(props: &Props) -> Result<Vec<PagePart>, Why> {
    let path = text(props, "path")?.unwrap_or_default();
    let start = whole(props, "start")?.ok_or(Why::Missing("start"))?;
    let copies = required_text(props, "text")?;
    let total = whole(props, "total")?;
    // A final newline ends the last line rather than starting another, and
    // empty text has no line to number.
    let rows: Vec<_> = copies
        .lines()
        .enumerate()
        .map(|(index, line)| (start.saturating_add(index as u64), line.to_owned()))
        .collect();
    Ok(vec![PagePart::Lines(NumberedLines {
        path,
        label: words::lines_label(start, rows.len(), total),
        rows,
        copies,
    })])
}

fn sparse_lines(props: &Props) -> Result<Vec<PagePart>, Why> {
    let path = text(props, "path")?.unwrap_or_default();
    let rows = list(props, "lines")?
        .ok_or(Why::Missing("lines"))?
        .iter()
        .map(|line| {
            let fields = record(line, "lines")?;
            let number = whole(fields, "n")?.ok_or(Why::Missing("n"))?;
            Ok((number, required_text(fields, "text")?))
        })
        .collect::<Result<Vec<_>, Why>>()?;
    let copies = rows
        .iter()
        .map(|(number, text)| format!("{number}: {text}"))
        .collect::<Vec<_>>()
        .join("\n");
    Ok(vec![PagePart::Lines(NumberedLines {
        path,
        label: None,
        rows,
        copies,
    })])
}

/// A picture shows only one the call itself returned, named by its exact
/// SHA-256; anything else is never read and says so quietly.
fn picture(props: &Props, media: &[ToolFile]) -> Result<Vec<PagePart>, Why> {
    let id = required_text(props, "media")?;
    let digest = id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit());
    let file = media
        .iter()
        .filter(|_| digest)
        .find(|file| file.sha256.as_deref() == Some(id.as_str()))
        .and_then(|media| {
            let mut picture = returned_picture(media)?;
            // Only the call knows the original size. The thumbnail can be much smaller.
            if let (Some(detail), Some(bytes)) = (&mut picture.detail, media.bytes) {
                detail.push_str(" · ");
                detail.push_str(&crate::sizes::size(bytes));
            }
            Some(picture)
        });
    Ok(vec![PagePart::Native(file.map_or_else(
        || Part::Hint {
            text: PICTURE_UNAVAILABLE.into(),
            style: HintStyle::Quiet,
        },
        Part::Picture,
    ))])
}

fn matches(props: &Props) -> Result<Vec<PagePart>, Why> {
    let shown = whole(props, "shown")?;
    let total = whole(props, "total")?;
    let groups = list(props, "groups")?
        .ok_or(Why::Missing("groups"))?
        .iter()
        .map(|group| {
            let fields = record(group, "groups")?;
            let lines = list(fields, "lines")?
                .ok_or(Why::Missing("lines"))?
                .iter()
                .map(found_line)
                .collect::<Result<_, _>>()?;
            Ok(MatchGroup {
                title: required_text(fields, "title")?,
                subtitle: text(fields, "subtitle")?,
                open: text(fields, "open")?.as_deref().and_then(Destination::of),
                lines,
            })
        })
        .collect::<Result<Vec<_>, Why>>()?;
    let count = words::match_count(shown, total);
    Ok(if groups.is_empty() && count.is_none() {
        Vec::new()
    } else {
        vec![PagePart::Matches { groups, count }]
    })
}

fn found_line(line: &TreeValue) -> Result<FoundLine, Why> {
    let fields = record(line, "lines")?;
    let number = whole(fields, "n")?;
    let text = required_text(fields, "text")?;
    // A line found by meaning alone marks nothing.
    let by_meaning = match self::text(fields, "how")?.as_deref() {
        None | Some("words" | "both") => false,
        Some("meaning") => true,
        Some(_) => return Err(Why::Invalid("how")),
    };
    let spans = if by_meaning {
        Vec::new()
    } else {
        words::spans(&text, prop(fields, "spans"))
    };
    Ok(FoundLine {
        number,
        text,
        spans,
        cut: flag(fields, "cut")?.unwrap_or(false),
    })
}

/// A state's kind picks its mark; one the app doesn't know is information,
/// which has none.
fn state_kind(kind: &str, delivery: bool) -> StateKind {
    let mark = if delivery {
        CompletionMark::Package
    } else {
        CompletionMark::Check
    };
    match kind {
        "running" => StateKind::Running,
        "ended" => StateKind::Ended(mark),
        "accepted" => StateKind::Accepted(mark),
        "failed" => StateKind::Failed,
        _ => StateKind::Info,
    }
}

fn state(props: &Props) -> Result<Vec<PagePart>, Why> {
    let kind = required_text(props, "kind")?;
    let delivery = flag(props, "delivery")?.unwrap_or(false);
    Ok(vec![PagePart::Native(Part::state(
        state_kind(&kind, delivery),
        required_text(props, "text")?,
        None,
    ))])
}

fn fold(props: &Props) -> Result<Vec<PagePart>, Why> {
    let text = required_text(props, "text")?;
    Ok(vec![if flag(props, "markdown")?.unwrap_or(false) {
        PagePart::Native(Part::words(text))
    } else {
        let fold = WordsFold::for_text(&text);
        PagePart::Text { text, fold }
    }])
}

fn rows(props: &Props) -> Result<Vec<PagePart>, Why> {
    let rows = list(props, "rows")?
        .ok_or(Why::Missing("rows"))?
        .iter()
        .map(|row| {
            let fields = record(row, "rows")?;
            let state = match prop(fields, "state") {
                None | Some(TreeValue::Null) => None,
                Some(TreeValue::Record(state)) => {
                    let kind = required_text(state, "kind")?;
                    let words = required_text(state, "text")?;
                    Some((state_kind(&kind, false).tone(), words))
                }
                Some(_) => return Err(Why::Invalid("state")),
            };
            Ok(PageRow {
                row: Row {
                    label: required_text(fields, "label")?,
                    detail: text(fields, "detail")?,
                    state,
                },
                open: text(fields, "open")?.as_deref().and_then(Destination::of),
                line: whole(fields, "line")?,
            })
        })
        .collect::<Result<Vec<_>, Why>>()?;
    Ok(if rows.is_empty() {
        Vec::new()
    } else if rows
        .iter()
        .any(|row| row.open.is_some() || row.line.is_some())
    {
        vec![PagePart::Rows(rows)]
    } else {
        vec![PagePart::Native(Part::Rows(
            rows.into_iter().map(|row| row.row).collect(),
        ))]
    })
}

fn parties(props: &Props) -> Result<Vec<PagePart>, Why> {
    let to = list(props, "to")?
        .unwrap_or_default()
        .iter()
        .map(|agent| match agent {
            TreeValue::String(agent) => Ok(agent.as_str().to_owned()),
            _ => Err(Why::Invalid("to")),
        })
        .collect::<Result<_, _>>()?;
    Ok(vec![PagePart::Parties {
        from: required_text(props, "from")?,
        to,
        room: text(props, "room")?,
        note: text(props, "note")?,
    }])
}

fn text(props: &Props, key: &'static str) -> Result<Option<String>, Why> {
    match prop(props, key) {
        None | Some(TreeValue::Null) => Ok(None),
        Some(TreeValue::String(text)) => Ok(Some(text.as_str().to_owned())),
        Some(_) => Err(Why::Invalid(key)),
    }
}

fn required_text(props: &Props, key: &'static str) -> Result<String, Why> {
    text(props, key)?.ok_or(Why::Missing(key))
}

fn flag(props: &Props, key: &'static str) -> Result<Option<bool>, Why> {
    match prop(props, key) {
        None | Some(TreeValue::Null) => Ok(None),
        Some(TreeValue::Boolean(flag)) => Ok(Some(*flag)),
        Some(_) => Err(Why::Invalid(key)),
    }
}

fn list<'p>(props: &'p Props, key: &'static str) -> Result<Option<&'p [TreeValue]>, Why> {
    match prop(props, key) {
        None | Some(TreeValue::Null) => Ok(None),
        Some(TreeValue::List(items)) => Ok(Some(items)),
        Some(_) => Err(Why::Invalid(key)),
    }
}

fn record<'p>(value: &'p TreeValue, key: &'static str) -> Result<&'p Props, Why> {
    match value {
        TreeValue::Record(fields) => Ok(fields),
        _ => Err(Why::Invalid(key)),
    }
}

/// A whole number that may be negative, such as an exit code.
fn integer(props: &Props, key: &'static str) -> Result<Option<i64>, Why> {
    match prop(props, key) {
        None | Some(TreeValue::Null) => Ok(None),
        Some(TreeValue::Number(n)) => n
            .to_string()
            .parse()
            .map(Some)
            .map_err(|_| Why::BadNumber(key)),
        Some(_) => Err(Why::Invalid(key)),
    }
}

/// A line number or a count: whole and never negative.
fn whole(props: &Props, key: &'static str) -> Result<Option<u64>, Why> {
    match prop(props, key) {
        None | Some(TreeValue::Null) => Ok(None),
        Some(TreeValue::Number(n)) => n
            .to_string()
            .parse()
            .map(Some)
            .map_err(|_| Why::BadNumber(key)),
        Some(_) => Err(Why::Invalid(key)),
    }
}
