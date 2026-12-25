//! What the Permissions page adds for answers that count on several of the
//! person's computers: a permission given by a mere press on one of them
//! that waits here for this computer's check, a "no" that holds on all of
//! them, and a permission such a "no" stops. And the dialog in which the
//! person confirms the first or lifts the second.
//!
//! The person signs both, a whole record at a time. One record can hold
//! several rows of the page, so its dialog can show more than was pressed.

use std::collections::{BTreeMap, BTreeSet};

use crate::panes::lasting::{Computers, Sentence, Who};
use crate::wire::permissions::Identity;

use super::{Card, HolderGroup, List, Row, SharedRow};

/// The most permissions one press signs.
const AT_ONCE: usize = 32;

/// A row of the page by its module and that module's own id for it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RowId {
    pub module: String,
    pub id: String,
}

impl RowId {
    pub fn of(identity: &Identity) -> Self {
        Self {
            module: identity.module.clone(),
            id: identity.id.clone(),
        }
    }
}

/// One signed record: its rows, each with its sentence, and the computers
/// all of them count on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// What tells the record from every other.
    pub digest: String,
    pub rows: Vec<(RowId, Sentence)>,
    pub computers: Computers,
}

/// What is known of one row beyond the list itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Known {
    /// It doesn't count until the person confirms it on the computer whose
    /// page this is.
    Waiting(Record),
    /// A "no" on all of the record's computers, for the Fonso named, or for
    /// several when none is.
    No {
        record: Record,
        fonso: Option<String>,
    },
    /// The "no" on the row named stops it completely.
    Stopped(RowId),
}

/// What is known of the page's rows.
#[derive(Clone, Debug, Default)]
pub struct Everywhere {
    /// The name of the computer whose permissions the page lists; none when
    /// it is this one.
    pub computer: Option<String>,
    pub rows: BTreeMap<RowId, Known>,
    /// The full name of the plugin for the service a row's title names, for
    /// rows that name one.
    pub services: BTreeMap<RowId, String>,
}

/// What a card shows of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    /// It waits, and how many of its computers have it. Both stand on one
    /// line, which also unfolds the computers.
    Waiting {
        line: String,
        computers: String,
    },
    No,
    Stopped {
        line: String,
        by: RowId,
    },
}

/// The line over the list when more than one permission waits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfirmAll {
    pub line: String,
    pub button: String,
    /// The rows its button is for.
    pub rows: Vec<RowId>,
}

/// The button on a row that waits.
pub const CONFIRM_ROW: &str = "Confirm\u{2026}";
/// The status line of a "no".
pub const NOT_ALLOWED: &str = "Not allowed";
/// The button on a "no".
pub const ALLOW_AGAIN_ROW: &str = "Allow again\u{2026}";

/// The row a card stands for; none for one that isn't shared, or couldn't
/// be read completely.
pub fn row_id(row: &Row) -> Option<RowId> {
    match &row.shared {
        Some(SharedRow::Card(card)) => Some(RowId::of(&card.identity)),
        _ => None,
    }
}

fn groups(list: &mut List) -> impl Iterator<Item = &mut HolderGroup> {
    list.given
        .iter_mut()
        .chain(list.workers.iter_mut().flat_map(|w| &mut w.groups))
}

impl Everywhere {
    /// Marks the rows of `list` with what is known of them.
    pub fn mark(&self, list: &mut List) {
        let on = self.computer.as_deref().unwrap_or("this computer");
        let listed: BTreeSet<RowId> = groups(list)
            .flat_map(|group| group.rows.iter().filter_map(row_id))
            .collect();
        for group in groups(list) {
            group.everyone = group.agent.is_none()
                && group
                    .rows
                    .iter()
                    .filter_map(row_id)
                    .any(|id| self.is_for_everyone(&id));
        }
        let mut waiting = Vec::new();
        for row in groups(list).flat_map(|group| &mut group.rows) {
            let (id, computers) = match &row.shared {
                Some(SharedRow::Card(card)) => (RowId::of(&card.identity), short_summary(card)),
                _ => continue,
            };
            row.service = self.services.get(&id).cloned();
            row.standing = self.rows.get(&id).and_then(|known| match known {
                Known::Waiting(_) => {
                    waiting.push(id.clone());
                    Some(Standing::Waiting {
                        line: format!("Needs your confirmation on {on}"),
                        computers,
                    })
                }
                Known::No { .. } => Some(Standing::No),
                // The line leads to the "no", so without that row in the
                // list there is nothing to say.
                Known::Stopped(by) if listed.contains(by) => Some(Standing::Stopped {
                    line: format!("Stopped by \u{201c}{}\u{201d}", self.no_line(by)?),
                    by: by.clone(),
                }),
                Known::Stopped(_) => None,
            });
        }
        let count = waiting.len();
        list.confirm = (count > 1).then(|| {
            waiting.truncate(AT_ONCE);
            ConfirmAll {
                line: format!("{count} permissions need your confirmation on {on}"),
                button: if count > AT_ONCE {
                    format!("Confirm the first {AT_ONCE}\u{2026}")
                } else {
                    "Confirm all\u{2026}".into()
                },
                rows: waiting,
            }
        });
    }

    fn no_line(&self, id: &RowId) -> Option<&str> {
        match self.rows.get(id)? {
            Known::No { record, .. } => record
                .rows
                .iter()
                .find(|(row, _)| row == id)
                .map(|(_, sentence)| sentence.words.as_str()),
            _ => None,
        }
    }

    /// Whether the row's own sentence is about every Fonso.
    fn is_for_everyone(&self, id: &RowId) -> bool {
        let Some(Known::Waiting(record) | Known::No { record, .. }) = self.rows.get(id) else {
            return false;
        };
        record
            .rows
            .iter()
            .any(|(row, sentence)| row == id && sentence.who == Some(Who::Everyone))
    }

    /// Whether the row is a "no" on several computers. Such a row is lifted
    /// with a signature, never revoked.
    pub fn is_no(&self, id: &RowId) -> bool {
        matches!(self.rows.get(id), Some(Known::No { .. }))
    }

    /// The dialog for the rows `pressed`; none when none of them is one it
    /// can be asked for.
    pub fn review(&self, asks: Asks, pressed: &[RowId]) -> Option<Review> {
        let mut records: Vec<(Record, Option<String>)> = Vec::new();
        let mut taken = BTreeSet::new();
        for id in pressed {
            let (record, fonso) = match (asks, self.rows.get(id)) {
                (Asks::Confirm, Some(Known::Waiting(record))) => (record, &None),
                (Asks::AllowAgain, Some(Known::No { record, fonso })) => (record, fonso),
                _ => continue,
            };
            taken.insert(id.clone());
            if !records.iter().any(|(held, _)| held.digest == record.digest) {
                records.push((record.clone(), fonso.clone()));
            }
        }
        let opened = records.iter().map(|(record, _)| record.rows.len()).sum();
        let lets = match records.as_slice() {
            [(_, Some(first)), rest @ ..]
                if rest.iter().all(|(_, fonso)| fonso.as_ref() == Some(first)) =>
            {
                Some(first.clone())
            }
            _ => None,
        };
        (opened > 0).then_some(Review {
            asks,
            pressed: taken,
            records,
            lets,
            opened,
        })
    }
}

/// What the line of a waiting row says of its computers. The line has just
/// said what is missing, so the count needs fewer words than elsewhere.
fn short_summary(card: &Card) -> String {
    match card.confirmed {
        Some((applied, all)) => format!("{applied} of {all} confirmed"),
        None => card.summary.clone(),
    }
}

impl Standing {
    /// What a screen reader hears for the line of a waiting row, whose press
    /// unfolds the row's computers; none for any other row.
    pub fn spoken(&self, open: bool) -> Option<String> {
        match self {
            Self::Waiting { line, computers } => {
                Some(format!("{line}, {computers}, {}", super::card::fold(open)))
            }
            _ => None,
        }
    }
}

/// What the dialog asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asks {
    /// To let waiting permissions count.
    Confirm,
    /// To lift a "no".
    AllowAgain,
}

/// The dialog's records, as they stand on the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    asks: Asks,
    pressed: BTreeSet<RowId>,
    /// Each with the one Fonso a "no" is for, if it is for one.
    records: Vec<(Record, Option<String>)>,
    /// The one Fonso all the "no"s it opened with are for.
    lets: Option<String>,
    /// How many permissions stood in it when it opened.
    opened: usize,
}

/// Sentences that share a line about their computers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub sentences: Vec<Sentence>,
    /// The computers' names, or, for a "no", what lifting it there does.
    pub computers: String,
}

/// The dialog in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewView {
    pub title: String,
    /// That some or all changed since it opened.
    pub changed: Option<String>,
    pub groups: Vec<Group>,
    /// Why more stands here than was pressed.
    pub together: Option<&'static str>,
    pub after: Option<&'static str>,
    /// The main button; none once nothing is left to sign.
    pub button: Option<&'static str>,
}

const TOGETHER: &str = "These belong together.";
const THEY_COUNT: &str = "They then count on all of these computers.";
const IT_COUNTS: &str = "It then counts on all of these computers.";

impl Review {
    /// Takes out every record that holds one of the rows `changed`: what
    /// the person read isn't what would be signed for it any more.
    pub fn leave_out(&mut self, changed: &[RowId]) {
        self.records
            .retain(|(record, _)| !record.rows.iter().any(|(row, _)| changed.contains(row)));
    }

    /// The rows the main button would sign for.
    fn count(&self) -> usize {
        self.records
            .iter()
            .map(|(record, _)| record.rows.len())
            .sum()
    }

    pub fn view(&self) -> ReviewView {
        let left = self.count();
        // With nothing left the title still says what was asked.
        let named = if left == 0 { self.opened } else { left };
        let title = match self.asks {
            Asks::AllowAgain => match &self.lets {
                Some(fonso) => format!("Let {fonso} ask again?"),
                None => "Let these Fonsos ask again?".to_owned(),
            },
            Asks::Confirm if named == 1 => "Confirm this permission?".to_owned(),
            Asks::Confirm => format!("Confirm {named} permissions?"),
        };
        let gone = self.opened - left;
        let changed = match (gone, left) {
            (0, _) => None,
            (1, 0) => Some("It changed meanwhile. Nothing was signed.".to_owned()),
            (_, 0) => Some("All of them changed meanwhile. Nothing was signed.".to_owned()),
            (1, _) => {
                Some("1 of them changed meanwhile and isn\u{2019}t in here any more.".to_owned())
            }
            _ => Some(format!(
                "{gone} of them changed meanwhile and aren\u{2019}t in here any more."
            )),
        };
        let mut groups: Vec<Group> = Vec::new();
        for (record, fonso) in &self.records {
            let on = record.computers.words();
            let computers = match self.asks {
                Asks::Confirm => on,
                // Lifting a "no" allows nothing by itself: the person is
                // asked again.
                Asks::AllowAgain => format!(
                    "This \u{201c}no\u{201d} goes away on {on}. {} will ask you the next time.",
                    fonso.as_deref().unwrap_or("They")
                ),
            };
            let sentences = record.rows.iter().map(|(_, sentence)| sentence.clone());
            match groups.iter_mut().find(|group| group.computers == computers) {
                Some(group) => group.sentences.extend(sentences),
                None => groups.push(Group {
                    sentences: sentences.collect(),
                    computers,
                }),
            }
        }
        let together = self.records.iter().any(|(record, _)| {
            record
                .rows
                .iter()
                .any(|(row, _)| !self.pressed.contains(row))
        });
        ReviewView {
            title,
            changed,
            groups,
            together: together.then_some(TOGETHER),
            after: match (self.asks, left) {
                (Asks::AllowAgain, _) | (_, 0) => None,
                (Asks::Confirm, 1) => Some(IT_COUNTS),
                (Asks::Confirm, _) => Some(THEY_COUNT),
            },
            button: (left > 0).then_some(match self.asks {
                Asks::Confirm => "Confirm",
                Asks::AllowAgain => "Allow again",
            }),
        }
    }
}

#[cfg(test)]
mod tests;
