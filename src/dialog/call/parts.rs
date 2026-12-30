//! A provider's evaluated page. Unknown parts are rejected before drawing;
//! these are the same parts the tool cards can draw, with room for a page.

use alfonso_core::{
    links,
    panes::{
        call_dialog::page::{
            self, MarkdownKind, NEW_PARTS, Tree, TreeNode, TreeValue, boolean, number, prop, string,
        },
        call_view::page::PageParts,
    },
    wire::tool_display::{Slot, SlotState},
};
use rune::{Color, Cursor, El, col, el, row};

use super::draw::{card, code, icon_button, rule, words};
use super::view::page::{self as lowered, PageDraw};
use super::{Opened, copy, now};
use crate::state::InWindow;
use crate::ui::scale::{S2, S4, S6, S8, S10, S12, S16};
use crate::{
    icons,
    palette::Palette,
    ui::{MEDIUM, REGULAR, SEMIBOLD, avatar, icon, pressable},
};

pub(super) mod diff;
pub(super) mod file;

pub(super) fn wants_wide(nodes: &[TreeNode]) -> bool {
    nodes.iter().any(|node| matches!(node, TreeNode::Component { name, children, .. } if matches!(name.as_str(), "Diff" | "FileContent" | "FileChanges") || wants_wide(children)))
}

/// The page as the View draws it. `lowered` is the page lowered to the
/// dialog's parts when it holds a newer part; each newer block is drawn
/// from it in its place, and one that shows nothing takes no room.
pub(super) fn draw(
    s: &InWindow,
    opened: &Opened,
    (tree, slots): (&Tree, &[Slot]),
    lowered: Option<&PageParts>,
    width: f32,
    wide: bool,
) -> El {
    if lowered.is_some_and(|lowered| lowered.nothing) {
        return lowered::nothing(s);
    }
    let painter = Painter {
        s,
        opened,
        slots,
        wide,
        several_diffs: page::several_named_diffs(tree),
        page: lowered.map(|lowered| PageDraw::new(lowered, width)),
    };
    let gap = if page::has_new_parts(tree) {
        super::view::PART_GAP
    } else {
        S10
    };
    let mut content = col().w_full().min_w(0.).gap(gap);
    let mut at = 0;
    while let Some(node) = tree.blocks.get(at) {
        if painter.left_out(node, &[at]) {
            at += 1;
            continue;
        }
        if !painter.attachments_in(at..at + 2)
            && let Some(file) = painter.file_pair(node, tree.blocks.get(at + 1), &[at], &[at + 1])
        {
            content = content.child(file);
            at += 2;
            continue;
        }
        // A provider may give a refusal before a run of label/value rows.
        // Keep the rows together, without asking the template for nested cards.
        let facts_at = at + usize::from(refusal(node));
        let facts_end = facts_at
            + tree.blocks[facts_at..]
                .iter()
                .take_while(|item| fact_row(item).is_some())
                .count();
        if facts_end >= facts_at + 2 && !painter.attachments_in(at..facts_end) {
            content = content.child(painter.facts(&tree.blocks, at..facts_end));
            at = facts_end;
            continue;
        }
        if refusal(node) {
            let pieces = tree.blocks[at + 1..]
                .as_chunks::<2>()
                .0
                .iter()
                .take_while(|pair| {
                    component(&pair[0], "ToolText") && component(&pair[1], "CodeBlock")
                })
                .count();
            if pieces != 0 && !painter.attachments_in(at..at + 1 + pieces * 2) {
                let end = at + 1 + pieces * 2;
                content = content.child(painter.refused_change(&tree.blocks, at, end));
                at = end;
                continue;
            }
        }
        content = content.child(painter.node(node, &[at]));
        at += 1;
    }
    let not_shown = painter
        .page
        .as_ref()
        .and_then(|page| lowered::pictures_not_shown(s, page));
    content
        .children(painter.attachments_at(None))
        .children(not_shown)
}

struct Painter<'a> {
    s: &'a InWindow<'a>,
    opened: &'a Opened,
    slots: &'a [Slot],
    wide: bool,
    several_diffs: bool,
    page: Option<PageDraw<'a>>,
}

impl Painter<'_> {
    /// A file row and its next card name the same file. Give them one head
    /// so Tab reaches the group once and the arrows reach the card's lines.
    fn file_pair(
        &self,
        first: &TreeNode,
        second: Option<&TreeNode>,
        at: &[usize],
        next: &[usize],
    ) -> Option<El> {
        use alfonso_core::panes::call_view::{
            file_open::numbered_read,
            page::{Destination, PagePart},
        };

        if !component(first, "Rows") {
            return None;
        }
        let [PagePart::Rows(rows)] = self.page.as_ref()?.lowered.block(at)? else {
            return None;
        };
        let [row] = rows.as_slice() else { return None };
        let Some(Destination::File(path)) = &row.open else {
            return None;
        };
        let scope = super::file_open::Scope::new(self.s, self.opened)?;
        scope.path(path)?;
        let TreeNode::Component { name, props, .. } = second? else {
            return None;
        };
        let head = Some(super::file_open::RowHead {
            line: row.line,
            about: row
                .row
                .detail
                .as_deref()
                .or_else(|| row.row.state.as_ref().map(|(_, words)| words.as_str())),
        });
        let same = |other: &str| other == path;
        match name.as_str() {
            "FileContent" if same(&string(props, "path")) => {
                Some(file::draw(self.s, self.opened, props, next, head))
            }
            "Diff" => {
                let named = string(props, "path");
                if !(same(&named) || named.is_empty() && scope.single_path().is_some_and(same)) {
                    return None;
                }
                let TreeValue::List(hunks) = page::prop(props, "hunks")? else {
                    return None;
                };
                if !hunks.iter().any(|hunk| diff::read_hunk(hunk).is_some()) {
                    return None;
                }
                Some(diff::draw(
                    self.s,
                    self.opened,
                    props,
                    next,
                    self.wide,
                    self.several_diffs,
                    head,
                ))
            }
            "CodeBlock" if scope.reading() && scope.single_path().is_some_and(same) => {
                let code = string(props, "codeString");
                let source = numbered_read(&code, false)?;
                super::view::shown_file(
                    self.s,
                    &format!("call-read-{next:?}"),
                    path,
                    source.rows,
                    &scope,
                    head,
                    source.note.as_deref(),
                )
            }
            _ => None,
        }
    }

    fn attachments_at(&self, before: Option<&[usize]>) -> impl Iterator<Item = El> {
        self.page
            .iter()
            .filter(move |page| page.lowered.attachments_before.as_deref() == before)
            .flat_map(move |page| page.attachments(self.s, self.opened))
    }

    fn attachments_in(&self, group: std::ops::Range<usize>) -> bool {
        self.page.as_ref().is_some_and(|page| {
            !page.pictures.attached.is_empty()
                && page
                    .lowered
                    .attachments_before
                    .as_ref()
                    .is_some_and(|path| group.contains(&path[0]))
        })
    }

    /// Whether `node` shows nothing on a lowered page: a newer block whose
    /// every part was left out, or a Card holding only such blocks. It takes
    /// no room, so it leaves no empty card or gap.
    fn left_out(&self, node: &TreeNode, path: &[usize]) -> bool {
        let Some(page) = &self.page else {
            return false;
        };
        match node {
            TreeNode::Component { name, .. } if NEW_PARTS.contains(&name.as_str()) => {
                page.hides_block(path)
            }
            TreeNode::Component { name, children, .. }
                if name.as_str() == "Card" && !children.is_empty() =>
            {
                children.iter().enumerate().all(|(index, child)| {
                    let mut at = path.to_vec();
                    at.push(index);
                    self.left_out(child, &at)
                })
            }
            _ => false,
        }
    }

    fn facts(&self, nodes: &[TreeNode], range: std::ops::Range<usize>) -> El {
        let p = &self.s.palette;
        card(p, 12.).children(range.enumerate().flat_map(|(index, at)| {
            let cell = if let Some(cells) = fact_row(&nodes[at]) {
                let label = string(cells[0], "text");
                let value = string(cells[1], "text");
                let extra = cells.get(2).map(|props| string(props, "text"));
                row()
                    .w_full()
                    .min_w(0.)
                    .px(S16)
                    .py(S10)
                    .gap(S16)
                    .center_y()
                    .child(
                        words(label, 12., 16., REGULAR, p.ink_3)
                            .w(92.)
                            .wrap()
                            .wrap_anywhere(),
                    )
                    .child(
                        words(value, 13., 18., REGULAR, p.ink)
                            .grow(1.)
                            .min_w(0.)
                            .shrink()
                            .wrap()
                            .wrap_anywhere(),
                    )
                    .children(extra.map(|id| {
                        code(id, 11., 16., REGULAR, p.ink_3)
                            .min_w(0.)
                            .shrink()
                            .truncate()
                    }))
            } else {
                self.node(&nodes[at], &[at])
            };
            (index > 0).then(|| rule(p)).into_iter().chain([cell])
        }))
    }

    fn refused_change(&self, nodes: &[TreeNode], start: usize, end: usize) -> El {
        let p = &self.s.palette;
        card(p, 8.).child(self.node(&nodes[start], &[start])).child(
            col().w_full().px(S16).pb(14.).gap(S12).children(
                nodes[start + 1..end].as_chunks::<2>().0.iter().map(|pair| {
                    let TreeNode::Component { props: label, .. } = &pair[0] else {
                        unreachable!()
                    };
                    let TreeNode::Component { props: body, .. } = &pair[1] else {
                        unreachable!()
                    };
                    col()
                        .w_full()
                        .gap(S4)
                        .child(words(string(label, "text"), 11., 14., MEDIUM, p.ink_3).wrap())
                        .child(
                            card(p, 8.).fill(p.sheet_2).px(S12).py(S8).child(
                                code(string(body, "codeString"), 11., 17., REGULAR, p.ink)
                                    .wrap()
                                    .wrap_anywhere(),
                            ),
                        )
                }),
            ),
        )
    }

    fn node(&self, node: &TreeNode, path: &[usize]) -> El {
        let draw = self.draw_node(node, path);
        let mut pictures = self.attachments_at(Some(path)).peekable();
        if pictures.peek().is_none() {
            draw
        } else {
            col()
                .w_full()
                .min_w(0.)
                .gap(super::view::PART_GAP)
                .children(pictures)
                .child(draw)
        }
    }

    fn draw_node(&self, node: &TreeNode, path: &[usize]) -> El {
        if let TreeNode::Component { name, props, .. } = node
            && name.as_str() == "ShellOutput"
            && let Some(shell) = self
                .opened
                .page_output(self.s, page::ShellOutput::from_props(props))
        {
            return super::view::shell_output(self.s, &format!("page-shell-{path:?}"), shell.text);
        }
        if let TreeNode::Component { name, .. } = node
            && NEW_PARTS.contains(&name.as_str())
            && let Some(page) = &self.page
        {
            // Each part of the block carries its own words for a screen
            // reader, as in a built view.
            let parts = page.lowered.block(path).unwrap_or_default();
            return lowered::block(self.s, self.opened, page, path, parts);
        }
        let mut spoken = Vec::new();
        page::say_lowered(
            node,
            path,
            &mut spoken,
            self.slots,
            now(self.s),
            self.page.as_ref().map(|page| page.lowered),
        );
        let draw = self.part(node, path);
        if spoken.is_empty()
            || matches!(node, TreeNode::Component { name, .. } if matches!(name.as_str(), "OpenItem" | "Card"))
        {
            draw
        } else {
            draw.label(spoken.join(", "))
        }
    }

    fn part(&self, node: &TreeNode, path: &[usize]) -> El {
        let p = &self.s.palette;
        let kids = |children: &[TreeNode]| {
            let mut shown = Vec::new();
            let mut index = 0;
            while let Some(child) = children.get(index) {
                let mut at = path.to_vec();
                at.push(index);
                let mut next = path.to_vec();
                next.push(index + 1);
                let pictured = self
                    .page
                    .as_ref()
                    .and_then(|page| page.lowered.attachments_before.as_deref());
                if pictured != Some(at.as_slice())
                    && pictured != Some(next.as_slice())
                    && let Some(file) = self.file_pair(child, children.get(index + 1), &at, &next)
                {
                    shown.push(file);
                    index += 2;
                } else {
                    if !self.left_out(child, &at) {
                        shown.push(self.node(child, &at));
                    }
                    index += 1;
                }
            }
            shown
        };
        let TreeNode::Component {
            name,
            props,
            children,
            ..
        } = node
        else {
            return match node {
                TreeNode::Text(value) | TreeNode::Reference(value) => {
                    words(value.as_str(), 13., 18., REGULAR, p.ink)
                        .wrap()
                        .wrap_anywhere()
                }
                TreeNode::Markdown {
                    kind: MarkdownKind::Paragraph,
                    children,
                } => row()
                    .w_full()
                    .min_w(0.)
                    .flex_wrap()
                    .children(kids(children)),
                TreeNode::Markdown {
                    kind: MarkdownKind::Code(value),
                    ..
                } => code(value.as_str(), 11.5, 15., REGULAR, p.ink),
                TreeNode::Markdown {
                    kind: MarkdownKind::HardBreak,
                    ..
                } => el().w_full(),
                TreeNode::Markdown {
                    kind: MarkdownKind::SoftBreak,
                    ..
                } => words(" ", 13., 18., REGULAR, p.ink),
                TreeNode::Markdown { kind, children } => match kind {
                    MarkdownKind::Strong => words(words_in(children), 13., 18., SEMIBOLD, p.ink),
                    _ => row()
                        .min_w(0.)
                        .shrink()
                        .flex_wrap()
                        .children(kids(children)),
                },
                _ => el(),
            };
        };
        let get = |key| string(props, key);
        let tone = tone(&get("tone"), p);
        match name.as_str() {
            "ShellOutput" => col().w_full().min_w(0.).children(kids(children)),
            "ToolHeader" => row()
                .w_full()
                .min_w(0.)
                .center_y()
                .gap(S6)
                .h(18.)
                .child(icon(
                    &icons::FILE_TEXT,
                    14.,
                    if boolean(props, "failed") {
                        p.danger
                    } else {
                        p.ink_3
                    },
                ))
                .child(
                    words(get("title"), 13., 18., SEMIBOLD, p.ink)
                        .truncate()
                        .min_w(0.)
                        .shrink(),
                )
                .child(
                    words(get("subtitle"), 12., 16., REGULAR, p.ink_3)
                        .truncate()
                        .min_w(0.)
                        .shrink(),
                )
                .child(el().grow(1.))
                .children(kids(children)),
            "ToolText" | "TextContent" => {
                let (size, line) = match (get("font").as_str(), get("size").as_str()) {
                    ("mono", "small") => (11.5, 15.),
                    ("mono", _) => (12.5, 17.),
                    ("serif", "large") => (16., 22.),
                    ("serif", _) => (14., 19.),
                    (_, "small") => (12., 16.),
                    (_, "large") => (15., 20.),
                    _ => (13., 18.),
                };
                let colour = if get("tone").is_empty() { p.ink } else { tone };
                let value = get("text");
                let line_el = if get("font") == "mono" {
                    code(value, size, line, REGULAR, colour)
                } else {
                    words(value, size, line, REGULAR, colour)
                };
                line_el.min_w(0.).shrink().wrap().wrap_anywhere()
            }
            "Slot" => {
                let lines = number(props, "lines").unwrap_or(1.).clamp(1., 3.) as f32;
                let code_box = get("box") == "code";
                let waiting = self
                    .slots
                    .iter()
                    .find(|slot| slot.path == path)
                    .map(|slot| slot.state);
                let mut slot = col().key(format!("call-slot-{path:?}")).min_w(0.);
                // On a page, only a placeholder keeps the slot's fixed
                // lines; ready content takes its own height in the page's
                // scroller, so nothing in it is cut off.
                if waiting.is_some() {
                    slot = slot
                        .h(if code_box {
                            10. + lines * 15.
                        } else {
                            lines * 18.
                        })
                        .clip_rounded(0.);
                }
                let width = match get("width").as_str() {
                    "narrow" => Some(8.),
                    "short" => Some(12.),
                    "medium" => Some(24.),
                    "long" => Some(40.),
                    _ => None,
                };
                slot = if let Some(width) = width {
                    slot.w(width * 13. * 0.6)
                } else {
                    slot.w_full()
                };
                if code_box {
                    slot = slot.radius(6.).fill(p.sheet_2).px(S8).py(5.);
                }
                match waiting {
                    Some(SlotState::Loading) => {
                        slot.child(words("Loading…", 12., 16., REGULAR, p.ink_3))
                    }
                    Some(SlotState::NotKept) => {
                        slot.child(words("—", 12., 16., REGULAR, p.faint_words()))
                    }
                    None => slot.children(kids(children)),
                }
            }
            "Elapsed" => {
                let start = number(props, "start").unwrap_or(0.) as u64;
                let end = number(props, "end").map_or_else(|| now(self.s), |n| n as u64);
                words(
                    page::clock(end.saturating_sub(start)),
                    12.,
                    16.,
                    REGULAR,
                    p.ink_3,
                )
            }
            "Agent" | "Model" => {
                let id = get("id");
                let agent = (name.as_str() == "Agent")
                    .then(|| self.s.agent(&id))
                    .flatten();
                let value = agent.map_or(id.as_str(), |agent| agent.name.as_str());
                let name_el = words(value, 13., 18., REGULAR, p.ink)
                    .min_w(0.)
                    .shrink()
                    .truncate();
                if name.as_str() == "Agent" {
                    row()
                        .min_w(0.)
                        .shrink()
                        .gap(S6)
                        .center_y()
                        .children(agent.map(|agent| {
                            avatar(self.s, agent, 16.)
                                .key(format!("call-agent-avatar-{path:?}"))
                                .a11y_hidden()
                        }))
                        .child(name_el)
                } else {
                    name_el
                }
            }
            "Badge" => {
                let value = fallback(get("text"), || words_in(children));
                row().px(S6).radius(6.).fill(tone.alpha(0.12)).child(
                    words(value, 12., 16., SEMIBOLD, tone)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
            }
            "Styled" => words(words_in(children), 13., 18., REGULAR, tone)
                .wrap()
                .wrap_anywhere(),
            "InlineCode" => row().px(S4).radius(4.).fill(p.sheet_2).child(code(
                get("code"),
                11.5,
                15.,
                REGULAR,
                p.ink_2,
            )),
            "Stat" => {
                let value = match prop(props, "value") {
                    Some(TreeValue::Number(n)) => n.to_string(),
                    _ => get("value"),
                };
                col()
                    .min_w(0.)
                    .child(words(get("label"), 12., 16., REGULAR, p.ink_3).wrap())
                    .child(words(value, 15., 20., SEMIBOLD, tone).wrap())
                    .children(
                        non_empty(get("caption"))
                            .map(|caption| words(caption, 12., 16., REGULAR, p.ink_3).wrap()),
                    )
            }
            "Progress" => {
                let value = number(props, "value").unwrap_or(0.).clamp(0., 1.) as f32;
                col()
                    .w_full()
                    .gap(S2)
                    .children(
                        non_empty(get("label"))
                            .map(|label| words(label, 12., 16., REGULAR, p.ink_3)),
                    )
                    .child(
                        el().w_full()
                            .h(4.)
                            .radius(2.)
                            .fill(p.sheet_2)
                            .child(el().w_frac(value).h_full().radius(2.).fill(tone)),
                    )
            }
            "Divider" => rule(p),
            "CardHeader" => col()
                .w_full()
                .min_w(0.)
                .child(
                    words(get("title"), 17., 22., SEMIBOLD, p.ink)
                        .wrap()
                        .wrap_anywhere(),
                )
                .children(non_empty(get("subtitle")).map(|subtitle| {
                    words(subtitle, 12., 16., REGULAR, p.ink_3)
                        .wrap()
                        .wrap_anywhere()
                })),
            "CodeBlock" => {
                use alfonso_core::panes::{call_dialog::Piece, call_view::Fold};
                let window = self.s.id();
                let value = get("codeString");
                let copied = value.clone();
                // Older Write pages publish the saved file as a code block
                // when the detail has no separate copy of the saved text.
                if let Some(written) =
                    super::file_open::Scope::new(self.s, self.opened).and_then(|scope| {
                        let file = scope.written_path()?;
                        super::view::written_file(
                            self.s,
                            &format!("call-written-{path:?}"),
                            file,
                            &value,
                            &scope,
                            None,
                        )
                    })
                {
                    return col()
                        .w_full()
                        .min_w(0.)
                        .gap(S6)
                        .child(row().w_full().justify_end().child(icon_button(
                            format!("call-code-copy-{path:?}"),
                            &icons::COPY,
                            "Copy",
                            self.s.window().gate.looks_only(),
                            p,
                            move |s, tx| copy(s, copied.clone(), tx),
                        )))
                        .child(written);
                }
                let expanded = file::Face::expanded(self.opened, path);
                let pieces = Fold::OUTPUT.pieces(&value, expanded);
                card(p, 8.)
                    .px(S12)
                    .py(S10)
                    .gap(S2)
                    .child(row().w_full().justify_end().child(icon_button(
                        format!("call-code-copy-{path:?}"),
                        &icons::COPY,
                        "Copy",
                        self.s.window().gate.looks_only(),
                        p,
                        move |s, tx| copy(s, copied.clone(), tx),
                    )))
                    .children(pieces.into_iter().map(|piece| {
                        match piece {
                            Piece::Text(_, text) => {
                                code(text.to_owned(), 11.5, 15., REGULAR, p.ink_2)
                                    .wrap()
                                    .wrap_anywhere()
                            }
                            Piece::Cut(count) => {
                                let part = path.to_vec();
                                super::draw::expand_bar(
                                    p,
                                    format!("{count} lines not shown"),
                                    format!("call-code-all-{path:?}"),
                                    move |s, _| file::Face::expand(s, window, &part),
                                )
                            }
                        }
                    }))
            }
            "FileContent" => file::draw(self.s, self.opened, props, path, None),
            "Diff" => diff::draw(
                self.s,
                self.opened,
                props,
                path,
                self.wide,
                self.several_diffs,
                None,
            ),
            "Callout" => {
                let danger = matches!(get("tone").as_str(), "danger" | "error");
                let body = words(
                    fallback(get("description"), || words_in(children)),
                    12.,
                    17.,
                    REGULAR,
                    p.ink_2,
                )
                .wrap()
                .wrap_anywhere();
                let contents =
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .gap(S2)
                        .children(non_empty(get("title")).map(|title| {
                            words(title, 13., 18., MEDIUM, p.ink).wrap().wrap_anywhere()
                        }))
                        .child(body);
                if danger {
                    row()
                        .w_full()
                        .min_w(0.)
                        .px(S16)
                        .py(14.)
                        .gap(S8)
                        .items_start()
                        .child(icon(&icons::INFO, 16., p.danger))
                        .child(contents)
                } else {
                    row()
                        .w_full()
                        .min_w(0.)
                        .px(S10)
                        .py(S8)
                        .gap(S8)
                        .radius(6.)
                        .fill(tone.alpha(0.08))
                        .border_sides([0., 0., 0., 3.], tone)
                        .border_layout()
                        .child(contents)
                }
            }
            "OpenItem" => {
                let id = get("id");
                let label = fallback(get("label"), || id.clone());
                if matches!(links::target(&id), links::Target::Other) {
                    return words(label, 13., 18., REGULAR, p.ink);
                }
                pressable(
                    words(label.clone(), 13., 18., REGULAR, p.link_ink)
                        .role("link")
                        .label(label)
                        .focusable(true)
                        .keyboard_focus_only()
                        .cursor(Cursor::Pointer),
                    move |s, tx| super::open_link(s, &id, tx),
                )
            }
            "Card" if get("direction") == "row" => {
                let mut line = row().w_full().min_w(0.).gap(S6).center_y();
                if boolean(props, "wrap") {
                    line = line.flex_wrap();
                }
                if get("justify") == "between" {
                    line = line.justify_between();
                }
                line.children(kids(children).into_iter().zip(children).map(|(el, node)| {
                    if matches!(node, TreeNode::Component { name, props, .. } if name.as_str() == "ToolText" && string(props, "width") != "natural") {
                        el.min_w(0.).shrink().grow(1.)
                    } else { el }
                }))
            }

            "Card" => col().w_full().min_w(0.).gap(S6).children(kids(children)),
            _ => el(),
        }
    }
}

type Props = [(page::DisplayText, TreeValue)];

fn component(node: &TreeNode, kind: &str) -> bool {
    matches!(node, TreeNode::Component { name, .. } if name.as_str() == kind)
}

fn refusal(node: &TreeNode) -> bool {
    matches!(node, TreeNode::Component { name, props, .. } if name.as_str() == "Callout" && matches!(string(props, "tone").as_str(), "danger" | "error"))
}

fn fact_row(node: &TreeNode) -> Option<Vec<&Props>> {
    let TreeNode::Component {
        name,
        props,
        children,
        ..
    } = node
    else {
        return None;
    };
    if name.as_str() != "Card"
        || string(props, "direction") != "row"
        || !(2..=3).contains(&children.len())
    {
        return None;
    }
    let cells = children
        .iter()
        .map(|node| match node {
            TreeNode::Component { name, props, .. } if name.as_str() == "ToolText" => {
                Some(props.as_slice())
            }
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    (string(cells[0], "width") == "natural" && string(cells[0], "tone") == "muted").then_some(cells)
}

fn words_in(nodes: &[TreeNode]) -> String {
    nodes
        .iter()
        .map(|node| match node {
            TreeNode::Text(value) | TreeNode::Reference(value) => value.as_str().to_owned(),
            TreeNode::Markdown {
                kind: MarkdownKind::Code(value),
                ..
            } => value.as_str().to_owned(),
            TreeNode::Component { children, .. } | TreeNode::Markdown { children, .. } => {
                words_in(children)
            }
            _ => String::new(),
        })
        .collect()
}

fn tone(name: &str, p: &Palette) -> Color {
    match name {
        "danger" | "error" => p.danger,
        "warn" | "warning" => p.page_warning,
        "ok" | "success" => p.ok,
        "info" | "accent" => p.ink,
        "neutral" => p.ink_2,
        _ => p.ink_3,
    }
}

fn non_empty(value: String) -> Option<String> {
    (!value.is_empty()).then_some(value)
}
fn fallback(value: String, other: impl FnOnce() -> String) -> String {
    non_empty(value).unwrap_or_else(other)
}
