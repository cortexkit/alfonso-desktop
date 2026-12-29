//! The dialog that approves many held tools of one connection in one step,
//! without a window: which tools it lists and in which groups, which are
//! ticked, where the keyboard stands, how it follows a tool list read again
//! while it is open, and the one approval a press on its button asks for
//! ([`super::write::Batch`]).
//!
//! What the person saw is what goes. The dialog keeps its own copy of each
//! row as shown. When a newer list changes a row's revision, label, title or
//! description, the row takes the new values, loses its tick and says so,
//! and every press drawn before then asks for nothing. While an approval is
//! out the rows stand still: it has already gone with the ticks shown, and
//! its answer is compared with the list read after it.

use std::collections::{BTreeSet, HashMap};

use super::face;
use super::shared::{Shared, Stamp};
use super::target::Target;
use super::write::{Action, Batch, outcome_words};
use super::{NOT_OFFERED, OFF, ON, label_words};
use crate::wire::connections::tools::{HeldReason, Label, List, Refusal, Refused, Tool};
use alfonso_wire::checkbox::Mark;

// ---- Words

/// The button at the end of the tool area's line, which opens the dialog.
pub const REVIEW_ALL: &str = "Review all\u{2026}";
pub const TITLE: &str = "Approve tools";
/// After the plugin's or server's name, under the title.
pub const HERE: &str = "on this computer";
pub const CANCEL: &str = "Cancel";
/// Above the buttons.
pub const SENTENCE: &str = "This computer will ask you to verify it\u{2019}s you. Using a tool may still need separate approval.";
/// While the approval is out.
pub const WAITING: &str = "Waiting for this computer\u{2026}";
/// Why a tool is held: the server hadn't listed it before.
pub const NEW: &str = "New";
/// Why a tool is held: it changed since it was approved.
pub const CHANGED: &str = "Changed";
/// A row that changed while the dialog was open.
pub const CHANGED_NOW: &str = "Changed just now";
/// What a screen reader calls the list.
pub const LIST: &str = "Tools that need approval";
/// The button at the end of a group's heading, which ticks every tool of
/// the group.
pub const SELECT_ALL: &str = "Select all";
/// The same button once every tool of the group is ticked: it unticks them.
pub const CLEAR_ALL: &str = "Clear all";
/// What a row's arrow does, before the tool's title.
pub const DETAILS_OF: &str = "Details of";

/// How many tools wait for the person, as a row in the Catalog says it.
pub fn need_approval(tools: u64) -> String {
    match tools {
        1 => "1 tool needs your approval".into(),
        many => format!("{many} tools need your approval"),
    }
}

/// The tool area's line over its tools.
pub fn notice(tools: usize) -> String {
    format!("{tools} tools need your approval. Fonsos can\u{2019}t use them yet.")
}

/// The line under the list for the tools left out of it; none when every
/// tool that needs approval is listed.
pub fn cannot(tools: usize) -> Option<String> {
    match tools {
        0 => None,
        1 => Some("1 tool can\u{2019}t be approved here.".into()),
        many => Some(format!("{many} tools can\u{2019}t be approved here.")),
    }
}

/// How many of the listed tools are ticked.
pub fn selected(ticked: usize, listed: usize) -> String {
    format!("{ticked} of {listed} selected")
}

/// How many of a group's tools are ticked, beside its heading.
pub fn of(ticked: usize, listed: usize) -> String {
    format!("{ticked} of {listed}")
}

/// The words of the button that approves.
pub fn approve_words(ticked: usize) -> String {
    match ticked {
        0 => TITLE.into(),
        1 => "Approve 1 tool".into(),
        many => format!("Approve {many} tools"),
    }
}

/// How many tools a connection must hold back before they are offered for
/// review together. One tool has its own Review….
pub const TOGETHER: usize = 2;

// ---- The list

/// The groups, in the order shown.
pub const GROUPS: [Label; 4] = [
    Label::Read,
    Label::Write,
    Label::Destructive,
    Label::Unclassified,
];

/// Whether a tool labelled `label` starts ticked. The person ticks the
/// others on purpose.
fn starts_ticked(label: Label) -> bool {
    matches!(label, Label::Read | Label::Write)
}

/// One listed tool, as the dialog shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub tool: Tool,
    pub ticked: bool,
    /// It changed while the dialog was open.
    pub changed: bool,
}

impl Row {
    /// Why the tool is held, at the end of its row.
    pub fn why(&self) -> &'static str {
        match self.tool.held_reason {
            _ if self.changed => CHANGED_NOW,
            Some(HeldReason::Changed) => CHANGED,
            _ => NEW,
        }
    }

    /// The first line of the description that holds any words.
    pub fn first_line(&self) -> Option<&str> {
        self.tool
            .description
            .as_deref()?
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
    }
}

/// A line of the list: a group's heading, or a tool by its place among
/// [`Review::rows`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    Group(Label),
    Tool(usize),
}

/// What a line stands for, which it keeps when the list is read again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Group(Label),
    Tool(String),
}

/// Where the keyboard goes in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Up,
    Down,
    First,
    Last,
}

/// What a tool list read again meant for the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Followed {
    /// Nothing shown changed.
    Same,
    Changed,
    /// The list or the connection is gone, or nothing is left to approve:
    /// the dialog closes.
    Gone,
}

/// The dialog's state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    target: Target,
    /// The tools listed, in the service's order.
    rows: Vec<Row>,
    /// How many tools may need approval and can't be given it here.
    cannot: usize,
    /// The tools whose descriptions are open, by name.
    open: BTreeSet<String>,
    /// Where the keyboard stands in the list.
    at: Place,
    /// The list the rows were last compared with.
    seen: Stamp,
    /// Counts every change to the rows and to their ticks, so a press drawn
    /// before one asks for nothing after it.
    revision: u64,
    /// The approval on its way.
    out: Option<Stamp>,
    /// What the last approval came to, when it wasn't made.
    said: Option<&'static str>,
}

/// Whether a tool can't be approved here though it may need it: it can
/// return credentials, its state contradicts itself or is unknown, its name
/// repeats, or some of its details are unavailable.
fn left_out(tool: &Tool) -> bool {
    let face = face(tool);
    !face.offer.review && ![ON, OFF, NOT_OFFERED].contains(&face.status)
}

/// Whether the two differ in what the dialog showed of the tool.
fn differs(shown: &Tool, now: &Tool) -> bool {
    shown.revision != now.revision
        || shown.label != now.label
        || shown.title != now.title
        || shown.description != now.description
}

impl Review {
    /// The dialog for `target`, from its latest list. None unless that list
    /// is fresh, holds enough tools to review together and none of them is
    /// being changed.
    pub fn open(shared: &Shared, target: &Target) -> Option<Self> {
        let view = shared.view(target)?;
        let (seen, list) = view.latest()?;
        if !view.all_live() || view.approvable().count() < TOGETHER {
            return None;
        }
        let rows: Vec<Row> = view
            .approvable()
            .map(|tool| Row {
                ticked: starts_ticked(tool.label),
                changed: false,
                tool: tool.clone(),
            })
            .collect();
        let mut review = Self {
            target: target.clone(),
            rows,
            cannot: count_left_out(list),
            open: BTreeSet::new(),
            at: Place::Group(Label::Read),
            seen,
            revision: 0,
            out: None,
            said: None,
        };
        review.go(Step::First);
        Some(review)
    }

    pub fn target(&self) -> &Target {
        &self.target
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// How many tools the line under the list says can't be approved here.
    pub fn cannot(&self) -> usize {
        self.cannot
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Whether the approval is out: everything waits for its answer.
    pub fn waiting(&self) -> bool {
        self.out.is_some()
    }

    /// Whether the approval stamped `sent` is this dialog's.
    pub fn sent(&self, sent: Stamp) -> bool {
        self.out == Some(sent)
    }

    /// What the last approval came to, when it wasn't made.
    pub fn said(&self) -> Option<&'static str> {
        self.said
    }

    /// Whether the person ticked other tools than the dialog did, and no
    /// approval of them is out.
    pub fn picked(&self) -> bool {
        let changed = |row: &Row| row.ticked != starts_ticked(row.tool.label);
        !self.waiting() && self.rows.iter().any(changed)
    }

    pub fn ticked(&self) -> usize {
        self.rows.iter().filter(|row| row.ticked).count()
    }

    pub fn is_open(&self, tool: &str) -> bool {
        self.open.contains(tool)
    }

    // ---- Lines and groups

    fn group(&self, label: Label) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter(move |row| row.tool.label == label)
    }

    /// The list's lines: each group that holds a tool, with its tools under
    /// it in the service's order.
    pub fn lines(&self) -> Vec<Line> {
        let mut lines = Vec::with_capacity(self.rows.len() + GROUPS.len());
        for label in GROUPS {
            let mut tools = self
                .rows
                .iter()
                .enumerate()
                .filter(|(_, row)| row.tool.label == label)
                .map(|(at, _)| Line::Tool(at))
                .peekable();
            if tools.peek().is_some() {
                lines.push(Line::Group(label));
                lines.extend(tools);
            }
        }
        lines
    }

    /// The groups that hold a tool, in the order shown.
    pub fn groups(&self) -> Vec<Label> {
        let holds = |label: &Label| self.group(*label).next().is_some();
        GROUPS.into_iter().filter(holds).collect()
    }

    pub fn count(&self, label: Label) -> usize {
        self.group(label).count()
    }

    pub fn ticked_in(&self, label: Label) -> usize {
        self.group(label).filter(|row| row.ticked).count()
    }

    /// A group's box: ticked, partly ticked or not.
    pub fn mark(&self, label: Label) -> Mark {
        let ticked = self.ticked_in(label);
        if ticked == 0 {
            Mark::Off
        } else if ticked == self.count(label) {
            Mark::On
        } else {
            Mark::Part
        }
    }

    /// What the button at the end of a group's heading says. It does what a
    /// press on the group's box does ([`Review::toggle`]).
    pub fn all_words(&self, label: Label) -> &'static str {
        if self.mark(label) == Mark::On {
            CLEAR_ALL
        } else {
            SELECT_ALL
        }
    }

    /// [`Review::all_words`] for a screen reader, naming the group.
    pub fn all_spoken(&self, label: Label) -> String {
        format!("{} {} tools", self.all_words(label), label_words(label))
    }

    /// What a screen reader says of a group's heading.
    pub fn group_spoken(&self, label: Label) -> String {
        let ticked = selected(self.ticked_in(label), self.count(label));
        format!("{}, {ticked}", label_words(label))
    }

    /// The group the keyboard's line stands in.
    pub fn group_here(&self) -> Option<Label> {
        match &self.at {
            Place::Group(label) => Some(*label),
            Place::Tool(name) => {
                let row = self.rows.iter().find(|row| row.tool.name == *name)?;
                Some(row.tool.label)
            }
        }
    }

    /// Whether the keyboard stands on a group's heading.
    pub fn on_heading(&self) -> bool {
        matches!(self.at, Place::Group(_))
    }

    /// What `line` stands for.
    pub fn place(&self, line: Line) -> Place {
        match line {
            Line::Group(label) => Place::Group(label),
            Line::Tool(at) => Place::Tool(self.rows[at].tool.name.clone()),
        }
    }

    /// The line the keyboard stands on, among `lines`.
    pub fn at(&self, lines: &[Line]) -> Option<usize> {
        lines.iter().position(|line| match (line, &self.at) {
            (Line::Group(label), Place::Group(at)) => label == at,
            (Line::Tool(row), Place::Tool(name)) => self.rows[*row].tool.name == *name,
            _ => false,
        })
    }

    // ---- What the person does

    /// Moves the keyboard in the list, and gives the line it stands on now.
    pub fn go(&mut self, step: Step) -> Option<usize> {
        let lines = self.lines();
        let last = lines.len().checked_sub(1)?;
        let to = match (step, self.at(&lines)) {
            (Step::First, _) | (Step::Down, None) => 0,
            (Step::Last, _) | (Step::Up, None) => last,
            (Step::Up, Some(at)) => at.saturating_sub(1),
            (Step::Down, Some(at)) => (at + 1).min(last),
        };
        self.at = self.place(lines[to]);
        Some(to)
    }

    /// Moves the keyboard to `place`, where a press on it left off.
    pub fn go_to(&mut self, place: &Place) {
        self.at = place.clone();
    }

    /// Ticks or unticks a tool or a whole group: a group not wholly ticked
    /// is ticked whole. Nothing changes while an approval is out. True when
    /// a tick changed.
    pub fn toggle(&mut self, place: &Place) -> bool {
        if self.waiting() {
            return false;
        }
        let mut changed = false;
        match place {
            Place::Group(label) => {
                let tick = self.mark(*label) != Mark::On;
                for row in self.rows.iter_mut().filter(|row| row.tool.label == *label) {
                    changed |= row.ticked != tick;
                    row.ticked = tick;
                }
            }
            Place::Tool(name) => {
                if let Some(row) = self.rows.iter_mut().find(|row| row.tool.name == *name) {
                    row.ticked = !row.ticked;
                    changed = true;
                }
            }
        }
        if changed {
            self.revision += 1;
        }
        changed
    }

    /// [`Review::toggle`] for the line the keyboard stands on.
    pub fn toggle_here(&mut self) -> bool {
        let at = self.at.clone();
        self.toggle(&at)
    }

    /// Opens or closes a tool's whole description, or turns it the other
    /// way when `open` is none. True when it changed.
    pub fn show(&mut self, tool: &str, open: Option<bool>) -> bool {
        let shown = self.is_open(tool);
        let open = open.unwrap_or(!shown);
        if open == shown || !self.rows.iter().any(|row| row.tool.name == tool) {
            return false;
        }
        if open {
            self.open.insert(tool.to_owned());
        } else {
            self.open.remove(tool);
        }
        true
    }

    /// [`Review::show`] for the tool the keyboard stands on.
    pub fn show_here(&mut self, open: bool) -> bool {
        match self.at.clone() {
            Place::Tool(name) => self.show(&name, Some(open)),
            Place::Group(_) => false,
        }
    }

    // ---- The approval

    /// Whether the button can be pressed: something is ticked, no approval
    /// is out, and every ticked row still stands as shown.
    pub fn ready(&self, shared: &Shared) -> bool {
        self.out.is_none()
            && self.rows.iter().any(|row| row.ticked)
            && shared.stands(
                &self.target,
                self.seen,
                self.rows
                    .iter()
                    .filter(|row| row.ticked)
                    .map(|row| &row.tool),
            )
    }

    /// The approval a press drawn at `revision` asks for: every ticked tool
    /// at the revision shown, in the service's order. None once anything
    /// changed since it was drawn. Asked before the input gate
    /// (`crate::gate`) uses up the press's one authorisation.
    pub fn check(&self, shared: &Shared, revision: u64) -> Option<Batch> {
        (self.revision == revision && self.ready(shared)).then(|| Batch {
            target: self.target.clone(),
            tools: self
                .rows
                .iter()
                .filter(|row| row.ticked)
                .map(|row| (row.tool.name.clone(), row.tool.revision.clone()))
                .collect(),
        })
    }

    /// The approval went out, stamped `sent`.
    pub fn went(&mut self, sent: Stamp) {
        self.out = Some(sent);
        self.said = None;
        self.revision += 1;
    }

    /// The approval wasn't made, or may not have been. The ticks stay but
    /// for the tool the refusal names. The person cancelling this computer's
    /// check says nothing: they know. The list read after it says what else
    /// changed ([`Review::follow`]).
    pub fn refused(&mut self, refused: &Refused) {
        self.out = None;
        self.revision += 1;
        self.said = (refused.refusal != Refusal::Declined)
            .then(|| outcome_words(Action::Approve, refused.refusal));
        if let Some(name) = &refused.tool
            && let Some(row) = self.rows.iter_mut().find(|row| row.tool.name == *name)
        {
            row.ticked = false;
            row.changed = true;
        }
    }

    /// Follows `target`'s latest list. A row that changed takes its new
    /// values, loses its tick and says so; a tool that no longer awaits
    /// approval leaves; one that newly does is added without a tick, since
    /// the person may have looked past where it stands.
    pub fn follow(&mut self, shared: &Shared) -> Followed {
        let Some(view) = shared.view(&self.target) else {
            return Followed::Gone;
        };
        if self.waiting() {
            return Followed::Same;
        }
        let Some((sent, list)) = view.latest() else {
            return Followed::Gone;
        };
        if sent == self.seen {
            return Followed::Same;
        }
        self.seen = sent;
        let order = |rows: &[Row]| -> Vec<String> {
            rows.iter().map(|row| row.tool.name.clone()).collect()
        };
        // Tools added, gone or listed in another order.
        let listed = order(&self.rows);
        let mut before: HashMap<String, Row> = std::mem::take(&mut self.rows)
            .into_iter()
            .map(|row| (row.tool.name.clone(), row))
            .collect();
        let mut changed = false;
        self.rows = view
            .approvable()
            .cloned()
            .map(|tool| match before.remove(&tool.name) {
                Some(row) if differs(&row.tool, &tool) => {
                    changed = true;
                    Row {
                        tool,
                        ticked: false,
                        changed: true,
                    }
                }
                Some(row) => {
                    changed |= row.tool != tool;
                    Row { tool, ..row }
                }
                None => Row {
                    tool,
                    ticked: false,
                    changed: false,
                },
            })
            .collect();
        changed |= order(&self.rows) != listed;
        // What is left of these is listed no more.
        self.open.retain(|name| !before.contains_key(name));
        let cannot = count_left_out(list);
        changed |= std::mem::replace(&mut self.cannot, cannot) != cannot;
        if self.rows.is_empty() {
            return Followed::Gone;
        }
        if !changed {
            return Followed::Same;
        }
        self.revision += 1;
        Followed::Changed
    }

    /// What a screen reader says of a tool's row.
    pub fn spoken(&self, row: &Row) -> String {
        let mut said = format!(
            "{}. {}, {}",
            row.tool.title,
            label_words(row.tool.label),
            row.why()
        );
        if let Some(line) = row.first_line() {
            said.push_str(". ");
            said.push_str(line);
        }
        said
    }
}

fn count_left_out(list: &List) -> usize {
    list.tools.iter().filter(|tool| left_out(tool)).count()
}

#[cfg(test)]
mod tests;
