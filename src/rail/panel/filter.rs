//! Filter and sort: the panel that changes what the window's rail lists
//! and in what order. It works on a copy of the window's rail list, its
//! draft: Apply puts the copy in place, once, and Cancel, Escape or a press
//! outside drop it. What a press does to the copy, how choices are named
//! and counted, and the tree of workspaces and projects are core's
//! (`alfonso_core::panes::rail`); this draws them and takes the presses and
//! keys.
//!
//! Every press addresses a choice by its id, never a row's place or name:
//! each row's key is made from the choice it stands for, so a press that
//! went down on one row and comes up after the rows changed under it
//! presses nothing. A search only hides rows: a press on a workspace still
//! takes in every project under it.
//!
//! The keyboard: Tab steps through the order, Clear filters, the search,
//! the tree, Cancel and Apply. In the tree the arrows move up and down,
//! → shows a workspace's projects and ← hides them, Space ticks or unticks
//! the row reached, and Return applies, as it does anywhere in the panel
//! except on Cancel.

use std::borrow::Cow;
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use alfonso_core::panes::rail::draft::ALL_WORKSPACES;
use alfonso_core::panes::rail::{Choice, Mark, RailList, Sort, Tree};
use rune::{
    Color, Cursor, El, GrowthSpec, Key, KeyEvent, Mods, ScrollSpec, Tx, col, el, row, text,
    text_input,
};

use super::close;
use crate::icons;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::icon;
use crate::ui::scale::{
    CONTROL_FILTER, CONTROL_REGULAR, CONTROL_SORT, LABEL, META, RADIUS_CHIP, RADIUS_RAIL_CONTROL,
    RAIL_APPLY_WIDTH, RAIL_BRANCH, RAIL_CANCEL_WIDTH, RAIL_FILTER_FOOT_GAP, RAIL_FILTER_GAP,
    RAIL_FILTER_LINE, RAIL_FILTER_LINE_TALL, RAIL_FILTER_RULE_ABOVE, RAIL_FILTER_RULE_BELOW,
    RAIL_FILTER_TREE_ABOVE, RAIL_FILTER_WIDTH, RAIL_SORT, RAIL_TICK_BOX, RAIL_TICK_CHEVRON,
    RAIL_TICK_CHEVRON_HIGH, RAIL_TICK_INDENT, RAIL_TICK_ROW, RAIL_TICK_ROWS_SHOWN, S2, S4, S6, S8,
    S12, TEXT, TITLE,
};

/// What the panel and the buttons that open it are called.
pub(crate) const TITLE_WORDS: &str = "Filter and sort";
/// The panel's search field, its tree and its buttons.
pub(crate) const SEARCH: &str = "rail-filter-search";
pub(crate) const TREE: &str = "rail-filter-tree";
pub(crate) const CANCEL: &str = "rail-filter-cancel";
/// The start of the keys of Apply and of the panel's Clear filters, which
/// end with a mark of what each was drawn for (see [`stamp`]).
pub(crate) const APPLY: &str = "rail-filter-apply";
pub(crate) const CLEAR: &str = "rail-filter-clear";
/// The panel's two headings, the box round its search, and its foot: the
/// rule over Cancel and Apply and their line.
pub(crate) const SORT_HEADING: &str = "rail-filter-sort-heading";
pub(crate) const TREE_HEADING: &str = "rail-filter-tree-heading";
pub(crate) const FIND_BOX: &str = "rail-filter-find";
pub(crate) const FOOT: &str = "rail-filter-footer";
/// What the tree says when the search matches no workspace or project.
pub(crate) const NONE_FOUND: &str = "No matching workspaces or projects";
const SORT_WORDS: &str = "Sort Fonsos by";
const TREE_WORDS: &str = "Workspaces and projects";
const FIND: &str = "Find a workspace or project";
/// The orders, in the order the choice shows them.
const SORTS: [(Sort, &str); 3] = [
    (Sort::Asks, "Most asks"),
    (Sort::Name, "Name"),
    (Sort::Project, "Project"),
];
/// The tick or dash in a row's box, and the chevron before a workspace's.
const TICK_GLYPH: f32 = 10.;
const CHEVRON: f32 = 16.;
/// The ring round the tree's row the keyboard reached, drawn inside the
/// row's edge so the row keeps its size.
const RING: f32 = S2;

/// What Filter and sort holds while it is open.
#[derive(Clone)]
pub(crate) struct Draft {
    /// What Apply puts in place: the window's list as changed so far.
    pub(crate) list: RailList,
    /// The window's list when the panel opened.
    applied: RailList,
    /// The workspaces, and No workspace, whose projects the tree shows.
    open: HashSet<Choice>,
    /// The row the keyboard last reached in the tree, by what it stands
    /// for; none before it has reached one ([`reached_in`]).
    at: Option<Line>,
    /// Whether the tree holds the keyboard, so its reached row is marked.
    tree_keys: bool,
}

impl Draft {
    /// A draft of the list window `which` applies, with the projects shown
    /// of each workspace partly chosen.
    pub(super) fn new(s: &App, which: impl Which) -> Self {
        let applied = (*s.windows.get(which).rail_list).clone();
        let mut draft = Self {
            list: applied.clone(),
            applied,
            open: HashSet::new(),
            at: None,
            tree_keys: false,
        };
        draft.open = parted(s, &draft);
        draft
    }

    /// The draft with `choices` ticked in place of those applied, and the
    /// projects shown of each workspace they choose part of: the panel part
    /// way through a change, for a picture.
    pub(super) fn drafting(mut self, s: &App, choices: Vec<Choice>) -> Self {
        self.list.choices = choices;
        self.open = parted(s, &self);
        self
    }
}

/// The workspaces that `draft` chooses part of, whose projects the tree
/// shows when the panel opens.
fn parted(s: &App, draft: &Draft) -> HashSet<Choice> {
    let tree = tree_for(s, draft);
    tree.branches
        .iter()
        .filter(|branch| tree.mark(&branch.choice, &draft.list.choices) == Mark::Part)
        .map(|branch| branch.choice.clone())
        .collect()
}

/// A row of the tree: All workspaces, a workspace (or No workspace), or a
/// project (or No project) under one.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Line {
    All,
    Branch(Choice),
    Leaf(Choice),
}

impl Line {
    /// The key of the row standing `at`th in the tree as drawn: what it
    /// stands for, and where. A row that a refresh moves takes another key,
    /// so a press held on it while the rows moved under the pointer finds
    /// the row it went down on gone, and presses nothing. A rename leaves
    /// both, and the press goes to the same choice.
    pub(crate) fn key(&self, at: usize) -> String {
        format!("rail-tick-{}@{at}", self.what())
    }

    /// The key of the place the tree's list keeps for the row standing
    /// `at`th, by which it scrolls a row it has not built yet into sight.
    /// It is not the row's own key, so each key names one element.
    pub(crate) fn slot_key(&self, at: usize) -> String {
        format!("rail-slot-{}@{at}", self.what())
    }

    /// What the row stands for, as a key part.
    fn what(&self) -> String {
        match self {
            Line::All => "all".to_owned(),
            Line::Branch(choice) | Line::Leaf(choice) => choice_key(choice),
        }
    }
}

/// A key part for `choice`, its kind and its id.
pub(crate) fn choice_key(choice: &Choice) -> String {
    match choice {
        Choice::Workspace(id) => format!("w-{id}"),
        Choice::Project(id) => format!("p-{id}"),
        Choice::NoProject(Some(id)) => format!("np-{id}"),
        Choice::NoProject(None) => "np".to_owned(),
        Choice::NoWorkspace => "nw".to_owned(),
    }
}

/// The tree for `draft`: the fleet and the registry as last read, keeping
/// the buckets that either the draft or the applied list chose.
fn tree_for(s: &App, draft: &Draft) -> Tree {
    let mut keep = draft.list.choices.clone();
    keep.extend(draft.applied.choices.iter().cloned());
    Tree::new(&s.model, s.data.projects.registry.as_ref(), &keep)
}

/// The rows in sight: with no search, All workspaces, each workspace, and
/// the projects of those shown open; with a search, what it finds, each
/// workspace found with its projects found.
fn lines(tree: &Tree, open: &HashSet<Choice>, query: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    if query.trim().is_empty() {
        lines.push(Line::All);
        for branch in &tree.branches {
            lines.push(Line::Branch(branch.choice.clone()));
            if open.contains(&branch.choice) {
                let leaves = branch.leaves.iter();
                lines.extend(leaves.map(|leaf| Line::Leaf(leaf.choice.clone())));
            }
        }
        return lines;
    }
    for (at, leaves) in tree.found(query) {
        let branch = &tree.branches[at];
        lines.push(Line::Branch(branch.choice.clone()));
        lines.extend(
            leaves
                .into_iter()
                .map(|leaf| Line::Leaf(branch.leaves[leaf].choice.clone())),
        );
    }
    lines
}

/// Whether `tree` still has a row for `line`.
fn holds(tree: &Tree, line: &Line) -> bool {
    match line {
        Line::All => true,
        Line::Branch(choice) => tree.branch(choice).is_some(),
        Line::Leaf(choice) => tree
            .branches
            .iter()
            .any(|branch| branch.leaves.iter().any(|leaf| leaf.choice == *choice)),
    }
}

/// The open draft of window `which`.
fn draft(s: &App, which: impl Which) -> Option<&Draft> {
    s.windows.get(which).rail_panel.draft()
}

/// Changes the draft of the window `tx` runs in by `change`, writing it
/// only when something changed.
fn edit(s: &mut App, tx: &mut Tx, change: impl FnOnce(&App, &Draft) -> Option<Draft>) {
    let window = s.windows.id_of(tx.window_key());
    let Some(next) = draft(s, window).and_then(|held| change(s, held)) else {
        return;
    };
    if let Some(held) = s.windows.get_mut(window).rail_panel.draft_mut() {
        *held = next;
        tx.instant();
    }
}

/// Ticks or unticks the row for `line` in the draft, when the tree still
/// has it. All workspaces shows every workspace again.
fn toggle(s: &mut App, tx: &mut Tx, line: &Line) {
    edit(s, tx, |s, held| {
        let tree = tree_for(s, held);
        if !holds(&tree, line) {
            return None;
        }
        let mut list = held.list.clone();
        match line {
            Line::All => list.clear(),
            Line::Branch(choice) | Line::Leaf(choice) => list.toggle(choice, &tree),
        }
        (list != held.list).then(|| Draft {
            list,
            ..held.clone()
        })
    });
}

/// Shows or hides the projects of the workspace `choice`: to `open` when
/// given, else the other way.
fn fold(s: &mut App, tx: &mut Tx, choice: &Choice, open: Option<bool>) {
    edit(s, tx, |_, held| {
        let now = held.open.contains(choice);
        let open = open.unwrap_or(!now);
        (open != now).then(|| {
            let mut next = held.clone();
            if open {
                next.open.insert(choice.clone());
            } else {
                next.open.remove(choice);
            }
            next
        })
    });
}

/// A mark of what a control was drawn for: another draft, or another list
/// applied in the window, gives another mark, and so another key. A press
/// that went down on the control for one and came up after the other was
/// in place finds the control it went down on gone, and presses nothing.
fn stamp(base: &str, parts: impl Hash) -> String {
    let mut hash = DefaultHasher::new();
    parts.hash(&mut hash);
    format!("{base}-{:016x}", hash.finish())
}

/// Puts the draft in place as the window's list, then closes the panel,
/// but only while the draft and the window's list are still those the
/// pressed button was drawn for.
fn apply(s: &mut App, tx: &mut Tx, drawn: &RailList, under: &RailList) {
    let window = s.windows.id_of(tx.window_key());
    let Some(held) = draft(s, window) else {
        return;
    };
    if held.list != *drawn || *s.windows.get(window).rail_list != *under {
        return;
    }
    let list = held.list.clone();
    close(s, tx);
    if *s.windows.get(window).rail_list != list {
        *s.windows.get_mut(window).rail_list = list;
    }
}

/// Empties the draft's choices, keeping its order, while they are still the
/// ones the pressed control was drawn for.
fn clear(s: &mut App, tx: &mut Tx, drawn: &[Choice]) {
    let focused = tx.focused().is_some_and(|key| key.starts_with(CLEAR));
    edit(s, tx, |_, held| {
        (held.list.choices == drawn && !held.list.is_all()).then(|| {
            let mut next = held.clone();
            next.list.clear();
            next
        })
    });
    // The control goes with the choices, so the keyboard moves on to the
    // search under it.
    if focused {
        crate::ui::focus(tx, SEARCH);
    }
}

/// The search changed: the tree's reached row goes, so the keyboard
/// coming into the tree next starts at the top of what the search found.
fn typed(s: &mut App, tx: &mut Tx) {
    edit(s, tx, |_, held| {
        held.at.is_some().then(|| Draft {
            at: None,
            ..held.clone()
        })
    });
}

/// The search field's keys: ↓ moves into the tree, Escape closes the panel.
fn search_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    match ev.key {
        // With nothing found there is no tree to go down into, and the
        // keyboard stays in the search.
        Key::Down => {
            let window = s.windows.id_of(tx.window_key());
            let query = &s.windows.get(window).rail_panel.search.text;
            let found = draft(s, window)
                .is_some_and(|held| !lines(&tree_for(s, held), &held.open, query).is_empty());
            if found {
                crate::ui::focus(tx, TREE);
            }
        }
        Key::Escape => close(s, tx),
        _ => return false,
    }
    true
}

/// Which of `lines` the keyboard stands on, `at` being the row it last
/// reached, by what that row stands for: none before it has reached one,
/// and none once a refresh took that row away. Then nothing acts on a row
/// until the person moves to one; a refresh never hands the keyboard to
/// whichever row now stands in the reached one's place.
fn reached_in(at: Option<&Line>, lines: &[Line]) -> Option<usize> {
    at.and_then(|line| lines.iter().position(|shown| shown == line))
}

/// The tree's keys, while it holds the keyboard.
fn tree_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let window = s.windows.id_of(tx.window_key());
    let Some(held) = draft(s, window) else {
        return false;
    };
    let query = s.windows.get(window).rail_panel.search.text.clone();
    let searching = !query.trim().is_empty();
    let tree = tree_for(s, held);
    let lines = lines(&tree, &held.open, &query);
    let Some(last) = lines.len().checked_sub(1) else {
        return false;
    };
    let at = reached_in(held.at.as_ref(), &lines);
    let shown_open = |choice: &Choice| searching || held.open.contains(choice);
    let to = match (&ev.key, at) {
        (Key::Home, _) | (Key::Down, None) => 0,
        (Key::End, _) | (Key::Up, None) => last,
        (Key::Up, Some(at)) => at.saturating_sub(1),
        (Key::Down, Some(at)) => (at + 1).min(last),
        // No row is reached, as when the one reached went in a refresh:
        // the keys that act on a row act on none until an arrow reaches one.
        (Key::Right | Key::Left, None) => return true,
        (Key::Text(space), None) if space == " " => return true,
        (Key::Right, Some(at)) => match &lines[at] {
            Line::Branch(choice) if !shown_open(choice) => {
                let choice = choice.clone();
                fold(s, tx, &choice, Some(true));
                return true;
            }
            Line::Branch(_) if matches!(lines.get(at + 1), Some(Line::Leaf(_))) => at + 1,
            _ => at,
        },
        (Key::Left, Some(at)) => match &lines[at] {
            Line::Branch(choice) if !searching && held.open.contains(choice) => {
                let choice = choice.clone();
                fold(s, tx, &choice, Some(false));
                return true;
            }
            Line::Leaf(_) => lines[..at]
                .iter()
                .rposition(|line| matches!(line, Line::Branch(_)))
                .unwrap_or(at),
            _ => at,
        },
        (Key::Text(space), Some(at)) if space == " " => {
            if !tx.key_repeat() {
                let line = lines[at].clone();
                toggle(s, tx, &line);
            }
            return true;
        }
        _ => return false,
    };
    let line = lines[to].clone();
    edit(s, tx, |_, held| {
        (held.at.as_ref() != Some(&line)).then(|| Draft {
            at: Some(line.clone()),
            ..held.clone()
        })
    });
    tx.scroll_into_view_in(TREE, lines[to].slot_key(to));
    true
}

/// Records whether the tree holds the keyboard, so its reached row is
/// marked only then. The keyboard coming into the tree, by ↓ from the
/// search or by Tab, reaches the row it last reached there while that row
/// is still shown, and otherwise the first row, which it then holds by what
/// that row stands for: a refresh that puts another row first moves
/// nothing.
fn tree_focus(s: &mut App, focused: bool, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    edit(s, tx, |s, held| {
        let mut next = held.clone();
        next.tree_keys = focused;
        if focused {
            let query = &s.windows.get(window).rail_panel.search.text;
            let lines = lines(&tree_for(s, held), &held.open, query);
            if reached_in(held.at.as_ref(), &lines).is_none() {
                next.at = lines.first().cloned();
            }
        }
        (next.tree_keys != held.tree_keys || next.at != held.at).then_some(next)
    });
}

/// One row as drawn: what it stands for, its words, what a screen reader
/// says of it, its box's mark and, for a workspace, whether its projects
/// show.
struct Shown {
    line: Line,
    words: String,
    spoken: String,
    mark: Mark,
    open: Option<bool>,
}

/// What the tree's rows are drawn from. Each row works it out again from
/// the window's state when it is built, so Rune, which builds a row again
/// only when something it read changed, sees every row read the draft.
struct TreeView {
    rows: Vec<Shown>,
    /// The row the keyboard reached, while the tree holds the keyboard.
    reached: Option<usize>,
    /// Whether the keyboard, not the pointer, moved last, so the reached
    /// row shows its ring.
    ring: bool,
    searching: bool,
}

/// The tree's rows in window `window`, while Filter and sort is open there.
fn tree_view(s: &App, window: WindowId) -> Option<TreeView> {
    let held = s.windows.get(window).rail_panel.draft()?;
    let tree = tree_for(s, held);
    let query = &s.windows.get(window).rail_panel.search.text;
    let searching = !query.trim().is_empty();
    let chosen = &held.list.choices;
    let shown = lines(&tree, &held.open, query);
    let reached = held
        .tree_keys
        .then(|| reached_in(held.at.as_ref(), &shown))
        .flatten();
    let rows: Vec<Shown> = shown
        .into_iter()
        .map(|line| match &line {
            Line::All => Shown {
                words: ALL_WORKSPACES.to_owned(),
                spoken: ALL_WORKSPACES.to_owned(),
                mark: Tree::all_mark(chosen),
                open: None,
                line,
            },
            Line::Branch(choice) => {
                let name = tree.name(choice).unwrap_or_default().to_owned();
                Shown {
                    spoken: name.clone(),
                    words: name,
                    mark: tree.mark(choice, chosen),
                    open: Some(searching || held.open.contains(choice)),
                    line,
                }
            }
            Line::Leaf(choice) => {
                let name = tree.name(choice).unwrap_or_default().to_owned();
                // Two workspaces can hold projects of the same name: a
                // screen reader hears which workspace each is in.
                let within = tree
                    .parent(choice)
                    .and_then(|parent| tree.name(&parent).map(str::to_owned))
                    .unwrap_or_default();
                Shown {
                    spoken: format!("{name}, in {within}"),
                    words: name,
                    mark: tree.mark(choice, chosen),
                    open: None,
                    line,
                }
            }
        })
        .collect();
    Some(TreeView {
        rows,
        reached,
        ring: !*s.windows.get(window).pointer_led,
        searching,
    })
}

/// Draws the panel: the order, the tree of workspaces and projects with its
/// search, and the foot with Cancel and Apply. `room` is the most height
/// the window leaves it; a long tree scrolls within it, and the controls
/// above and below it stay in sight.
pub(super) fn draw(s: &InWindow, held: &Draft, room: f32) -> El {
    let p = &s.palette;
    let tree = tree_for(s, held);
    let view = tree_view(s, s.id());
    let under = (*s.window().rail_list).clone();
    let heading = |words: &'static str| text(words).font(TITLE).color(p.ink).truncate();
    let sort = row()
        .key(SORT_HEADING)
        .h(RAIL_FILTER_LINE)
        .mx(S2)
        .center_y()
        .child(heading(SORT_WORDS).a11y_hidden());
    let workspaces = row()
        .key(TREE_HEADING)
        .h(RAIL_FILTER_LINE_TALL)
        .mx(S2)
        .center_y()
        .justify_between()
        .child(heading(TREE_WORDS).a11y_hidden().min_w(0.).shrink())
        .children((!held.list.is_all()).then(|| clear_button(s, &held.list.choices)));
    let rule = |above: f32, below: f32, inset: f32| {
        el().h(1.)
            .mt(above)
            .mb(below)
            .mx(inset)
            .fill(p.rule)
            .a11y_hidden()
    };
    let foot = row()
        .w_full()
        .h(CONTROL_REGULAR)
        .gap(S8)
        .center_y()
        .child(
            text(held.list.foot(&tree))
                .key("rail-filter-foot")
                .font(TEXT)
                .color(p.ink_2)
                .truncate()
                .grow(1.)
                .min_w(0.)
                .shrink(),
        )
        .child(cancel_button(s))
        .child(apply_button(s, &held.list, &under));
    // The foot is the rule over it and its line, so it is measured from the rule down.
    let foot = col()
        .key(FOOT)
        .w_full()
        .mt(RAIL_FILTER_FOOT_GAP)
        .child(rule(0., RAIL_FILTER_FOOT_GAP, 0.))
        .child(foot);
    col()
        .role("dialog")
        .label(TITLE_WORDS)
        .w(RAIL_FILTER_WIDTH)
        .max_h(room)
        .min_h(0.)
        .padding(S12)
        .child(sort)
        .child(sort_choice(s, held.list.sort).mt(RAIL_FILTER_GAP))
        .child(rule(RAIL_FILTER_RULE_ABOVE, RAIL_FILTER_RULE_BELOW, S2))
        .child(workspaces)
        .child(search(s).mt(RAIL_FILTER_GAP))
        .children(view.map(|view| tree_list(s, view).mt(RAIL_FILTER_TREE_ABOVE)))
        .child(foot)
}

/// The choice of order: Most asks, Name and Project, side by side. The
/// arrows move between them and Space or Return picks one.
fn sort_choice(s: &InWindow, picked: Sort) -> El {
    let p = &s.palette;
    let segments = SORTS.iter().map(|&(sort, words)| {
        let on = sort == picked;
        let segment = row()
            .key(format!("rail-sort-{words}"))
            .role("radio")
            .label(words)
            .checked(on)
            .focusable(true)
            .keyboard_focus_only()
            .preserve_focus_on_press(true)
            .press_on_return()
            .grow(1.)
            .h_full()
            .center()
            .radius(RADIUS_RAIL_CONTROL - S2)
            .child(
                text(words)
                    .font(if on { RAIL_SORT } else { TEXT })
                    .color(p.ink)
                    .truncate()
                    .a11y_hidden(),
            )
            .on_press(move |s: &mut App, tx: &mut Tx| {
                edit(s, tx, |_, held| {
                    (held.list.sort != sort).then(|| {
                        let mut next = held.clone();
                        next.list.sort = sort;
                        next
                    })
                });
            });
        if on {
            segment.fill(p.raised).box_shadow(rune::Shadow {
                spread: 0.5,
                color: p.ground_rule,
                ..rune::Shadow::default()
            })
        } else {
            segment.hover_fill(p.sheet_3)
        }
    });
    row()
        .key("rail-sort")
        .role("radiogroup")
        .label(SORT_WORDS)
        .focus_group()
        .w_full()
        .h(CONTROL_SORT)
        .padding(S2)
        .gap(S2)
        .radius(RADIUS_RAIL_CONTROL)
        .fill(p.neutral_wash)
        .children(segments)
}

/// The panel's Clear filters: empties the draft's choices and keeps its
/// order. It shows only while something is chosen.
fn clear_button(s: &InWindow, drawn: &[Choice]) -> El {
    let p = &s.palette;
    let drawn = drawn.to_vec();
    row()
        .key(stamp(CLEAR, &drawn))
        .role("button")
        .label(crate::rail::CLEAR_FILTERS)
        .focusable(true)
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .press_on_return()
        .center_y()
        .px(S4)
        .child(
            text(crate::rail::CLEAR_FILTERS)
                .font(META)
                .color(p.link_ink)
                .a11y_hidden(),
        )
        .on_press(move |s: &mut App, tx: &mut Tx| clear(s, tx, &drawn))
}

/// The search: narrows the tree to the workspaces and projects whose names
/// hold what is typed. It changes no choice.
fn search(s: &InWindow) -> El {
    let p = &s.palette;
    let window = s.id();
    let field = text_input(&s.window().rail_panel.search, TEXT)
        .key(SEARCH)
        .label(FIND)
        .single_line()
        .placeholder(FIND, p.ink_3)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .grow(1.)
        .min_w(0.)
        // The box round the field draws the ring, and only when the
        // keyboard brought the focus here.
        .no_focus_ring()
        .on_edit(move |s: &mut App| &mut s.windows.get_mut(window).rail_panel.search)
        .on_input_change(typed)
        .on_input_key(search_key);
    row()
        .key(FIND_BOX)
        .w_full()
        .h(CONTROL_FILTER)
        .px(S8)
        .gap(S6)
        .center_y()
        .radius(RADIUS_RAIL_CONTROL)
        .fill(p.raised)
        .border(1., p.rule_2)
        .border_layout()
        .focus_visible_within_ring(2., 0., p.control_ring)
        .child(icon(&icons::SEARCH, 14., p.ink_3).a11y_hidden())
        .child(field)
}

/// The tree: as many rows as fit, up to nine, then it scrolls. Only the
/// rows near sight are built. With a search that finds nothing, it says so
/// in their place.
fn tree_list(s: &InWindow, view: TreeView) -> El {
    let window = s.id();
    let p = &s.palette;
    if view.rows.is_empty() {
        return row()
            .key("rail-filter-none")
            .role("status")
            .label(NONE_FOUND)
            .w_full()
            .h(RAIL_TICK_ROW)
            .px(S6)
            .center_y()
            .child(
                text(NONE_FOUND)
                    .font(TEXT)
                    .color(p.ink_3)
                    .truncate()
                    .a11y_hidden(),
            );
    }
    let count = view.rows.len();
    let high = (count as f32).min(RAIL_TICK_ROWS_SHOWN) * RAIL_TICK_ROW;
    let mut version = DefaultHasher::new();
    for shown in &view.rows {
        (&shown.line, &shown.words, shown.mark as u8, shown.open).hash(&mut version);
    }
    (view.reached, view.ring).hash(&mut version);
    let keys: Rc<Vec<String>> = Rc::new(
        view.rows
            .iter()
            .enumerate()
            .map(|(at, shown)| shown.line.slot_key(at))
            .collect(),
    );
    let mut list = col()
        .key(TREE)
        .role("tree")
        .label(TREE_WORDS)
        .focusable(true)
        .no_focus_ring()
        .w_full()
        .h(high)
        .min_h(0.)
        .shrink()
        .scroll(ScrollSpec::default())
        .on_key(tree_key)
        .on_focus_within_change(tree_focus)
        .child(
            col()
                .w_full()
                .growth(GrowthSpec::default())
                .virtual_rows(
                    count,
                    RAIL_TICK_ROW,
                    move |_: &App, at| {
                        keys.get(at)
                            .map_or(Cow::Borrowed(""), |key| Cow::Owned(key.clone()))
                    },
                    move |s: &App, at| {
                        tree_view(s, window).map_or_else(el, |view| tick_row(s, &view, at))
                    },
                )
                .virtual_rows_version(version.finish()),
        );
    if let Some(reached) = view.reached {
        list = list.active_descendant(view.rows[reached].line.key(reached));
    }
    list
}

/// The `at`th row of the tree: for a workspace, the button that shows or
/// hides its projects, then the box and the name, which a press ticks.
fn tick_row(s: &App, view: &TreeView, at: usize) -> El {
    let Some(shown) = view.rows.get(at) else {
        return el();
    };
    let p = &s.palette;
    let reached = view.reached == Some(at);
    let (inset, strong) = match shown.line {
        Line::All => (S6 - RING, true),
        Line::Branch(_) => (S4 - RING, true),
        Line::Leaf(_) => (S6 + 2. * RAIL_TICK_INDENT - RING, false),
    };
    let line = shown.line.clone();
    let mut tick = row()
        .key(shown.line.key(at))
        .role("treeitem")
        .label(shown.spoken.clone())
        .level(match shown.line {
            Line::Leaf(_) => 2,
            _ => 1,
        })
        .position_in_set(at + 1, view.rows.len())
        .focusable(true)
        .tab_index(-1)
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .focus_selected(reached)
        .grow(1.)
        .min_w(0.)
        .h(RAIL_TICK_ROW)
        .pl(inset)
        .pr(S6 - RING)
        .gap(S8)
        .center_y()
        .radius(RADIUS_RAIL_CONTROL)
        .hover_fill(p.sheet_2)
        .fill(if reached {
            p.sheet_2
        } else {
            Color::TRANSPARENT
        })
        // The ring's room is always kept, so nothing moves when it shows.
        .border(
            RING,
            if reached && view.ring {
                p.control_ring
            } else {
                Color::TRANSPARENT
            },
        )
        .border_layout()
        .child(tick_box(s, shown.mark))
        .child(
            text(shown.words.clone())
                .font(if strong { RAIL_BRANCH } else { TEXT })
                .color(p.ink)
                .truncate()
                .min_w(0.)
                .shrink()
                .a11y_hidden(),
        )
        .on_press(move |s: &mut App, tx: &mut Tx| toggle(s, tx, &line));
    tick = match shown.mark {
        Mark::On => tick.checked(true),
        Mark::Part => tick.checked_mixed(),
        Mark::Off => tick.checked(false),
    };
    if let Some(open) = shown.open {
        tick = tick.expanded(open);
    }
    let Line::Branch(choice) = &shown.line else {
        return row().w_full().h(RAIL_TICK_ROW).child(tick);
    };
    let open = shown.open == Some(true);
    let mut chevron = row()
        .key(format!("rail-fold-{}@{at}", choice_key(choice)))
        .w(RAIL_TICK_CHEVRON)
        .h(RAIL_TICK_CHEVRON_HIGH)
        .ml(RAIL_TICK_INDENT + S2 - RAIL_TICK_CHEVRON)
        .center()
        .radius(RADIUS_CHIP)
        .preserve_focus_on_press(true)
        .a11y_hidden()
        .child(icon(
            if open {
                &icons::CHEVRON_DOWN
            } else {
                &icons::CHEVRON_RIGHT
            },
            CHEVRON,
            p.ink_3,
        ));
    // While a search shows every workspace it finds open, there is nothing
    // to fold.
    if !view.searching {
        let choice = choice.clone();
        chevron = chevron
            .hover_fill(p.sheet_2)
            .on_press(move |s: &mut App, tx: &mut Tx| fold(s, tx, &choice, None));
    } else {
        chevron = chevron.cursor(Cursor::Default);
    }
    row()
        .w_full()
        .h(RAIL_TICK_ROW)
        .center_y()
        .child(chevron)
        .child(tick)
}

/// The box a row ticks: empty, ticked, or with a dash while only some of
/// what is under a workspace is chosen.
fn tick_box(s: &App, mark: Mark) -> El {
    let p = &s.palette;
    let empty = el()
        .size(RAIL_TICK_BOX, RAIL_TICK_BOX)
        .radius(RADIUS_CHIP)
        .a11y_hidden();
    let glyph = match mark {
        Mark::Off => {
            return empty.fill(p.raised).border(1., p.ink_4).border_layout();
        }
        Mark::On => &icons::CHECK,
        Mark::Part => &icons::MINUS,
    };
    row()
        .size(RAIL_TICK_BOX, RAIL_TICK_BOX)
        .radius(RADIUS_CHIP)
        .center()
        .fill(p.picked_mark)
        .a11y_hidden()
        .child(icon(glyph, TICK_GLYPH, p.main_ink))
}

/// A button of the panel's foot.
fn foot_button(words: &'static str, key: String, fill: Color, rule: Color, ink: Color) -> El {
    row()
        .key(key)
        .role("button")
        .label(words)
        .focusable(true)
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .press_on_return()
        .h(CONTROL_REGULAR)
        .center()
        .radius(RADIUS_RAIL_CONTROL)
        .fill(fill)
        .border(1., rule)
        .border_layout()
        .child(text(words).font(LABEL).color(ink).a11y_hidden())
}

/// Cancel: closes the panel and drops what it changed.
fn cancel_button(s: &InWindow) -> El {
    let p = &s.palette;
    foot_button("Cancel", CANCEL.to_owned(), p.raised, p.rule_2, p.ink)
        .w(RAIL_CANCEL_WIDTH)
        .hover_fill(p.sheet_2)
        .on_press(close)
}

/// Apply: puts the draft in place, then closes the panel. Return presses
/// it from anywhere in the panel but Cancel.
fn apply_button(s: &InWindow, drawn: &RailList, under: &RailList) -> El {
    let p = &s.palette;
    let key = stamp(
        APPLY,
        (drawn.sort, &drawn.choices, under.sort, &under.choices),
    );
    let (drawn, under) = (drawn.clone(), under.clone());
    foot_button("Apply", key, p.main_fill, p.main_fill, p.main_ink)
        .w(RAIL_APPLY_WIDTH)
        .default_button()
        .on_press(move |s: &mut App, tx: &mut Tx| apply(s, tx, &drawn, &under))
}

/// The panel open in window `which`, for a test: the draft of Filter and
/// sort, when that is the one.
#[cfg(test)]
pub(crate) fn draft_of(s: &App, which: impl Which) -> Option<RailList> {
    draft(s, which).map(|held| held.list.clone())
}

/// Whether Filter and sort's tree knows it holds the keyboard, for a test.
#[cfg(test)]
pub(crate) fn tree_keys_of(s: &App, which: impl Which) -> Option<bool> {
    draft(s, which).map(|held| held.tree_keys)
}
