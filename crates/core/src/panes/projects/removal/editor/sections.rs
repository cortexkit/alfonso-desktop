//! What the review offers to delete, once every service answered: one
//! section for the records shared between computers, then one per member,
//! this computer first. Every checkbox names exactly one control, and only
//! controls the current draw shows can be pressed.
//!
//! Counts are the services' own, shown as digits. Records a service keeps
//! whatever is chosen (memories not yet synced, chats still in use) are
//! separate warnings and never part of a checkbox's count.

use std::{fmt, sync::Arc};

use super::{
    super::{
        choices::{ChatChoices, chat_choices},
        number,
    },
    Computer,
};
use crate::wire::projects::removal::{
    review::{Counts, Facts, Group, GroupId, Owner, Review},
    selection::{Problem, Selection, records},
    status::Scope,
};

/// Shown under a computer's chats while Chat Views counts the records of
/// the chats checked there.
pub const CHECKING_RECORDS: &str = "Checking records for the selected chats…";

/// One heading and the rows under it.
#[derive(Debug, PartialEq, Eq)]
pub struct Section {
    pub heading: String,
    pub rows: Vec<Row>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Row {
    Choice(Choice),
    /// A shared group the computers report differently. It is shown without
    /// a checkbox and stops nothing else.
    Divergent(String),
    /// Records that stay whatever is chosen.
    Warning(String),
    /// What the chats checked on this computer would also delete, shown
    /// directly under its quick sessions and worker chats.
    Records(Records),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Records {
    /// No chat is checked on this computer.
    Hint(&'static str),
    /// Chat Views hasn't counted the checked chats' records yet. Nothing can
    /// be confirmed meanwhile.
    Checking(&'static str),
    Counted {
        heading: String,
        /// Tool records first, then delivery records, each its own control.
        choices: Vec<Choice>,
        /// Messages still waiting to send: a sentence, never a choice.
        notice: Option<String>,
    },
}

/// One checkbox. A press hands `control` back with the draw's revision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub label: String,
    pub checked: bool,
    pub control: Control,
}

/// What one checkbox changes.
#[derive(Clone)]
pub enum Control {
    /// One group of one computer's review.
    Group { computer: String, group: GroupId },
    /// The shared memories and the shared saved answers together, one
    /// checkbox for two groups.
    Shared,
    /// A Chat Views group, bound to the very counts it was drawn from: once
    /// the chats checked on that computer change, it no longer applies.
    Records {
        review: Arc<records::Review>,
        group: GroupId,
    },
}

impl PartialEq for Control {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Group { computer, group },
                Self::Group {
                    computer: c,
                    group: g,
                },
            ) => computer == c && group == g,
            (Self::Shared, Self::Shared) => true,
            (
                Self::Records { review, group },
                Self::Records {
                    review: r,
                    group: g,
                },
            ) => Arc::ptr_eq(review, r) && group == g,
            _ => false,
        }
    }
}

impl Eq for Control {}

// Machine ids and the Chat Views digest are not for logs.
impl fmt::Debug for Control {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Group { group, .. } => f
                .debug_struct("Group")
                .field("group", group)
                .finish_non_exhaustive(),
            Self::Shared => f.write_str("Shared"),
            Self::Records { group, .. } => f
                .debug_struct("Records")
                .field("group", group)
                .finish_non_exhaustive(),
        }
    }
}

/// The count of checked groups and the confirming button's words.
#[derive(Debug, PartialEq, Eq)]
pub struct Footer {
    /// Groups checked, the shared memories and answers counting as two.
    pub selected: usize,
    pub text: String,
    pub button: &'static str,
    /// Whether the button may be pressed: only once the registry's preview
    /// of exactly these choices matched them.
    pub enabled: bool,
}

/// Every group a review can hold, for counting the checked ones.
const GROUPS: [GroupId; 11] = [
    GroupId::QuickSessions,
    GroupId::WorkerChats,
    GroupId::MemoriesShared,
    GroupId::MemoriesLocal,
    GroupId::AnswersShared,
    GroupId::AnswersLocal,
    GroupId::Chats,
    GroupId::Notes,
    GroupId::Records,
    GroupId::Display,
    GroupId::SendRecords,
];

/// The shared section first, when any member shares, then one section per
/// computer in `computers`' order.
pub(super) fn sections(
    selection: &Selection,
    computers: &[Computer],
    now_ms: u64,
) -> Result<Vec<Section>, Problem> {
    let mut sections = Vec::with_capacity(computers.len() + 1);
    sections.extend(shared(selection, computers));
    for computer in computers {
        sections.push(Section {
            heading: computer.label.clone(),
            rows: local(selection, &computer.id, now_ms)?,
        });
    }
    Ok(sections)
}

pub(super) fn footer(selection: &Selection, computers: &[Computer]) -> Footer {
    let selected = computers
        .iter()
        .map(|c| {
            GROUPS
                .iter()
                .filter(|&&g| selection.checked(&c.id, g))
                .count()
        })
        .sum();
    let (text, button) = match selected {
        0 => ("No data selected for deletion".to_owned(), "Remove project"),
        1 => (
            "1 group selected for deletion".to_owned(),
            "Remove and delete selected",
        ),
        n => (
            format!("{n} groups selected for deletion"),
            "Remove and delete selected",
        ),
    };
    Footer {
        selected,
        text,
        button,
        enabled: false,
    }
}

/// Whether `control` is one of the checkboxes in `sections`.
pub(super) fn offered(sections: &[Section], control: &Control) -> bool {
    let mut choices = sections
        .iter()
        .flat_map(|s| &s.rows)
        .flat_map(|row| match row {
            Row::Choice(choice) => std::slice::from_ref(choice),
            Row::Records(Records::Counted { choices, .. }) => choices.as_slice(),
            _ => &[],
        });
    choices.any(|choice| choice.control == *control)
}

/// Why a control the draw doesn't show can't be pressed.
pub(super) fn refusal(selection: &Selection, control: &Control) -> Problem {
    match control {
        Control::Group { computer, group } => match selection.selectable(computer, *group) {
            Err(problem) => problem,
            Ok(()) if find(selection, computer, *group).is_some_and(empty) => Problem::NoItems,
            // A shared half while both halves share one checkbox.
            Ok(()) => Problem::UnknownGroup,
        },
        Control::Shared => selection
            .shared_with()
            .first()
            .and_then(|issuer| {
                [GroupId::MemoriesShared, GroupId::AnswersShared]
                    .into_iter()
                    .find_map(|g| selection.selectable(issuer, g).err())
            })
            .unwrap_or(Problem::UnknownGroup),
        Control::Records { .. } => Problem::DifferentOpening,
    }
}

fn review<'a>(selection: &'a Selection, computer: &str, owner: Owner) -> Option<&'a Review> {
    selection
        .reviews()
        .iter()
        .find(|r| r.computer() == computer && r.owner() == owner)
}

fn find<'a>(selection: &'a Selection, computer: &str, id: GroupId) -> Option<&'a Group> {
    review(selection, computer, id.owner())?
        .groups()
        .iter()
        .find(|g| g.id == id)
}

/// Shared memories and answers appear here once, from the first computer
/// sharing them, which is the one the removal asks to delete them
/// everywhere. Members with sharing off keep their records in their own
/// section and are not named here.
fn shared(selection: &Selection, computers: &[Computer]) -> Option<Section> {
    let participants = selection.shared_with();
    let issuer = participants.first()?;
    let sharing: Vec<&Computer> = computers
        .iter()
        .filter(|c| participants.contains(&c.id))
        .collect();
    let heading = if sharing.len() == computers.len() {
        match computers.len() {
            2 => "On both computers",
            3.. => "On all of them",
            _ => "Shared records",
        }
        .to_owned()
    } else {
        let labels: Vec<&str> = sharing.iter().map(|c| c.label.as_str()).collect();
        format!("Shared records · {}", labels.join(", "))
    };
    let mut groups: Vec<(&Group, Result<(), Problem>)> =
        review(selection, issuer, Owner::MagicContext)?
            .groups()
            .iter()
            .filter(|g| g.scope == Scope::Shared)
            .map(|g| (g, selection.selectable(issuer, g.id)))
            .collect();
    // Memories before saved answers, whatever order the service sent.
    groups.sort_by_key(|(g, _)| g.id);
    let selectable: Vec<&Group> = groups
        .iter()
        .filter(|(_, offer)| offer.is_ok())
        .map(|(g, _)| *g)
        .collect();
    let combined = selectable.len() == 2;
    let mut rows = Vec::new();
    if combined {
        rows.push(Row::Choice(Choice {
            label: format!("{} and {}", text(selectable[0]), text(selectable[1])),
            checked: selectable.iter().all(|g| selection.checked(issuer, g.id)),
            control: Control::Shared,
        }));
    }
    for (group, offer) in &groups {
        match offer {
            Ok(()) if !combined => rows.push(choice(selection, issuer, group)),
            Err(Problem::DifferentSharedItems) => rows.push(Row::Divergent(format!(
                "The computers report different {}. These records can’t be selected.",
                if group.id == GroupId::MemoriesShared {
                    "memories"
                } else {
                    "saved answers"
                }
            ))),
            _ => {}
        }
        // Each computer that shares reports what it hasn't sent yet.
        for computer in &sharing {
            let warning = find(selection, &computer.id, group.id)
                .and_then(|g| unsynced(g, Some(&computer.label)));
            rows.extend(warning.map(Row::Warning));
        }
    }
    Some(Section { heading, rows })
}

/// One computer's own records: its chats, what Chat Views counts for the
/// chats checked, then Magic Context's local groups in the service's order.
fn local(selection: &Selection, computer: &str, now_ms: u64) -> Result<Vec<Row>, Problem> {
    let mut rows = Vec::new();
    if let Some(chats) = review(selection, computer, Owner::AgentCoordination) {
        let held = match chats.facts() {
            Facts::AgentCoordination(held) => *held,
            Facts::MagicContext { .. } => unreachable!("an Agent Coordination review"),
        };
        let mut any = false;
        for (id, held, one, many) in [
            (
                GroupId::QuickSessions,
                held.quick_sessions,
                "quick session",
                "quick sessions",
            ),
            (
                GroupId::WorkerChats,
                held.worker_chats,
                "worker chat",
                "worker chats",
            ),
        ] {
            if let Some(group) = chats.groups().iter().find(|g| g.id == id)
                && !empty(group)
            {
                rows.push(choice(selection, computer, group));
                any = true;
            }
            if held != 0 {
                let verb = if held == 1 { "is" } else { "are" };
                rows.push(Row::Warning(format!(
                    "{} {verb} still in use and will stay.",
                    number(held, one, many)
                )));
            }
        }
        if any {
            let records = dependent(selection, computer, now_ms)?;
            // A heading with nothing under it says nothing.
            let bare = matches!(&records, Records::Counted { choices, notice: None, .. }
                if choices.is_empty());
            if !bare {
                rows.push(Row::Records(records));
            }
        }
    }
    if let Some(magic) = review(selection, computer, Owner::MagicContext) {
        for group in magic.groups().iter().filter(|g| g.scope == Scope::Local) {
            if !empty(group) {
                rows.push(choice(selection, computer, group));
            }
            rows.extend(unsynced(group, None).map(Row::Warning));
        }
    }
    Ok(rows)
}

fn dependent(selection: &Selection, computer: &str, now_ms: u64) -> Result<Records, Problem> {
    Ok(match chat_choices(selection, computer, now_ms)? {
        ChatChoices::NoneSelected { hint } => Records::Hint(hint),
        ChatChoices::Checking { .. } => Records::Checking(CHECKING_RECORDS),
        ChatChoices::Reviewed {
            heading,
            display,
            delivery,
            notice,
        } => Records::Counted {
            heading,
            choices: display
                .into_iter()
                .chain(delivery)
                .map(|c| Choice {
                    label: c.label,
                    checked: c.checked,
                    control: Control::Records {
                        review: c.review,
                        group: c.id,
                    },
                })
                .collect(),
            notice,
        },
    })
}

fn choice(selection: &Selection, computer: &str, group: &Group) -> Row {
    Row::Choice(Choice {
        label: text(group),
        checked: selection.checked(computer, group.id),
        control: Control::Group {
            computer: computer.to_owned(),
            group: group.id,
        },
    })
}

/// Quick sessions, worker chats, memories, saved answers and notes get the
/// app's own short words around the service's count. Any other group, or one
/// whose rows have no count, keeps the service's label.
fn text(group: &Group) -> String {
    match (group.id, group.counts) {
        (GroupId::QuickSessions, Counts::Chats { chats }) => {
            number(chats, "quick session", "quick sessions")
        }
        (GroupId::WorkerChats, Counts::Chats { chats }) => {
            number(chats, "worker chat", "worker chats")
        }
        // Observations alone have no count of memories to show.
        (_, Counts::Memories { memories, .. }) if memories != 0 => {
            number(memories, "memory", "memories")
        }
        (_, Counts::Answers { answers, .. }) if answers != 0 => {
            number(answers, "saved answer", "saved answers")
        }
        (_, Counts::Notes { notes }) if notes != 0 => number(notes, "note", "notes"),
        (GroupId::Records, _) => group.label.replace("code index", "commit index"),
        _ => group.label.clone(),
    }
}

/// A group with nothing to delete has no checkbox: a shared one, which is
/// listed even when empty, or a local one whose items all wait to be synced and
/// so will stay. Any other local group has rows to delete, although its counts
/// may all be zero, because Magic Context counts only what a person would
/// recognise.
fn empty(group: &Group) -> bool {
    match group.counts {
        Counts::Chats { chats } => chats == 0,
        Counts::Memories {
            memories: 0,
            observations: 0,
            not_synced,
        }
        | Counts::Answers {
            answers: 0,
            not_synced,
        } => group.scope == Scope::Shared || not_synced.is_some(),
        _ => false,
    }
}

/// Memories and answers not yet synced are not among the group's count,
/// and no removal deletes them. `on` names the computer in the shared
/// section, where each sharing computer reports its own.
fn unsynced(group: &Group, on: Option<&str>) -> Option<String> {
    let (n, one, many) = match group.counts {
        Counts::Memories {
            not_synced: Some(n),
            ..
        } => (n, "memory", "memories"),
        Counts::Answers {
            not_synced: Some(n),
            ..
        } => (n, "saved answer", "saved answers"),
        _ => return None,
    };
    if n == 0 {
        return None;
    }
    let place = on.map(|label| format!(" on {label}")).unwrap_or_default();
    let verb = if n == 1 { "hasn’t" } else { "haven’t" };
    Some(format!(
        "{}{place} {verb} synced yet and will stay.",
        number(n, one, many)
    ))
}
