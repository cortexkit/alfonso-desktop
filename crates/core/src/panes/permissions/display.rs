//! The standing permission as a card, without changing its write or review.

use std::ops::Range;

use chrono::{Datelike, Months};

use super::everywhere::{NOT_ALLOWED, NOT_ALLOWED_LOCKED, Standing};
use super::{Card, Row, SharedRow};
use crate::clock::Zone;

pub const ALSO_ALLOWED: &str = "Also allowed";
pub const REVOKE_ALL: &str = "Revoke all…";
pub const REVOKE_REVIEW: &str = "Revoke…";
pub const SENDING: &str = super::retention::SENDING;

/// A date the person can scan, and the precise time behind it.
pub struct Date {
    pub label: String,
    pub exact: String,
}

impl Date {
    pub fn of(granted: i64, expiry: Option<i64>, now: i64, zone: Zone) -> Option<Self> {
        let expiry = expiry.and_then(|ms| zone.at(ms));
        let granted = super::about::believable(granted, now)
            .then(|| zone.at(granted))
            .flatten();
        let ends = expiry.is_some();
        let at = expiry.or(granted)?;
        let today = zone.at(now)?.date_naive();
        let day = at.date_naive();
        let last_month = today.with_day(1)?.checked_sub_months(Months::new(1))?;
        let date = || {
            let format = if day.year() == today.year()
                || (day.year(), day.month()) == (last_month.year(), last_month.month())
            {
                "%-d %B"
            } else {
                "%-d %B %Y"
            };
            at.format(format).to_string()
        };
        let label = if ends {
            if day == today {
                format!("until {}", at.format("%H:%M"))
            } else {
                format!("until {}", date())
            }
        } else if day == today {
            "since today".into()
        } else if today.pred_opt() == Some(day) {
            "since yesterday".into()
        } else {
            format!("since {}", date())
        };
        let verb = if ends { "Expires" } else { "Set" };
        Some(Self {
            label,
            exact: format!("{verb} {}", at.format("%-d %B %Y at %H:%M:%S %:z")),
        })
    }
}

/// An action can end along with its parent, but not with another action. A
/// parent omitted from a read must not leave a sibling that purports to revoke all.
pub fn groups(rows: &[Row]) -> impl Iterator<Item = &[Row]> {
    let mut left = rows;
    std::iter::from_fn(move || {
        let first = left.first()?;
        let end = if first.has_dependents {
            1 + left
                .windows(2)
                .take_while(|pair| pair[1].continues(&pair[0]))
                .count()
        } else {
            1
        };
        let (card, rest) = left.split_at(end);
        left = rest;
        Some(card)
    })
}

/// Only a head with displayed consequences replaces its actual press caption.
pub fn caption(resting: &'static str, extras: usize) -> &'static str {
    if extras > 0 { REVOKE_ALL } else { resting }
}

pub fn has_shared_button(card: &Card) -> bool {
    card.scopes.is_some() || card.message == Some(SENDING)
}

pub fn group_name(title: &str, extras: usize) -> String {
    if extras == 0 {
        title.to_owned()
    } else {
        format!("{title}, 1 permission and {extras} more")
    }
}

pub struct Note {
    pub words: String,
    pub warning: bool,
}

/// Text shared by drawing, matching the search, and naming each row's control.
pub struct Line<'a> {
    pub title: Option<&'a str>,
    pub scope: String,
    pub date: Option<&'a Date>,
    pub notes: Vec<Note>,
}

impl Line<'_> {
    pub fn finds(&self, query: &Query) -> bool {
        self.title
            .into_iter()
            .chain([self.scope.as_str()])
            .chain(self.date.map(|date| date.label.as_str()))
            .chain(self.notes.iter().map(|note| note.words.as_str()))
            .any(|words| query.finds(words))
    }

    pub fn action_name(&self, caption: &str) -> String {
        let action = caption.trim_end_matches('…');
        match (self.title, self.scope.as_str()) {
            (Some(title), "") => format!("{action}: {title}"),
            (Some(title), scope) => format!("{action}: {title}, {scope}"),
            (None, scope) => format!("{action}: {scope}"),
        }
    }
}

impl Row {
    pub fn presentation<'a>(&'a self, head: Option<&Row>) -> Line<'a> {
        let mut line = Line {
            title: head
                .is_none_or(|head| head.subject != self.subject)
                .then_some(self.subject.as_str()),
            scope: if self.scope.trim().is_empty() {
                self.installed_module.as_deref().unwrap_or_default().into()
            } else {
                self.scope
                    .lines()
                    .map(str::trim)
                    .collect::<Vec<_>>()
                    .join(" · ")
            },
            date: self.date.as_ref(),
            notes: Vec::new(),
        };
        let mut note = |words: &str, warning| {
            if !words.is_empty() && !line.notes.iter().any(|note| note.words == words) {
                line.notes.push(Note {
                    words: words.into(),
                    warning,
                });
            }
        };
        let mut on = None;
        match &self.shared {
            Some(SharedRow::Flagged) => note(super::INCOMPLETE, true),
            Some(SharedRow::Card(card)) => {
                on = computers(card, &mut note);
            }
            None => {}
        }
        let standing = match &self.standing {
            Some(Standing::No) => Some(NOT_ALLOWED),
            Some(Standing::NoLocked) => Some(NOT_ALLOWED_LOCKED),
            Some(
                Standing::Waiting { line, .. }
                | Standing::NoThere { line }
                | Standing::Stopped { line, .. },
            ) => Some(line.as_str()),
            None => self.refusal,
        };
        for words in [
            standing,
            self.problem.as_deref(),
            self.danger,
            self.unchecked.as_deref(),
            self.there.as_ref().and_then(|place| place.off.as_deref()),
        ]
        .into_iter()
        .flatten()
        {
            note(words, true);
        }
        // The dimmed control describes the send without adding a line that
        // would move the button or the cards under it while the list is read.
        if let Some(words) = self.status.as_deref().filter(|words| *words != SENDING) {
            note(words, true);
        }
        if let Some(words) = self
            .installed_module
            .as_deref()
            .filter(|words| *words != line.scope)
        {
            note(words, false);
        }
        if let Some(words) = on.as_deref().or(self.only.as_deref()) {
            if line.scope.is_empty() {
                line.scope = super::scope_line(words);
            } else if !line.scope.ends_with(words) {
                line.scope.truncate(line.scope.trim_end_matches('.').len());
                line.scope.push_str(", ");
                line.scope.push_str(words);
            }
        }
        line
    }

    /// Keep the full record, including ordinary answers and their exact times,
    /// outside the visual card so it can still be copied for troubleshooting.
    pub fn copy_details(&self, zone: Zone) -> String {
        let mut lines = vec![
            self.subject.clone(),
            self.scope.clone(),
            self.detail.clone(),
        ];
        lines.extend(self.date.as_ref().map(|date| date.exact.clone()));
        if self.status.as_deref() == Some(SENDING) {
            lines.push(SENDING.into());
        }
        lines.extend(
            self.presentation(None)
                .notes
                .into_iter()
                .map(|note| note.words),
        );
        if let Some(SharedRow::Card(card)) = &self.shared {
            lines.push(card.summary.clone());
            if card.message == Some(SENDING) && self.status.as_deref() != Some(SENDING) {
                lines.push(SENDING.into());
            }
            for computer in &card.computers {
                lines.push(computer.spoken(zone));
                lines.extend(computer.reason.clone());
            }
        }
        lines.retain(|line| !line.is_empty());
        lines.join("\n")
    }
}

fn computers(card: &Card, note: &mut impl FnMut(&str, bool)) -> Option<String> {
    let names: Vec<_> = card
        .computers
        .iter()
        .map(|one| {
            if one.this_computer.is_some() {
                "this computer"
            } else {
                one.name.as_str()
            }
        })
        .collect();
    if card.incomplete {
        note(super::INCOMPLETE, true);
    }
    if let Some(words) = card.note {
        note(words, true);
    }
    if let Some(words) = card.message.filter(|words| *words != SENDING) {
        note(words, true);
    }
    let removal_said = card.summary.starts_with("Removed on ");
    if removal_said || card.historical || card.computers.is_empty() {
        note(&card.summary, true);
    }
    // A few computers each get a line with their reason. Many of them share
    // one, so that the card stays a card.
    let waits = super::computers::NO_CONFIRMATION;
    let answer = |computer: &super::ComputerLine| match computer.word {
        "Waiting" | "Queued" => waits,
        word => word,
    };
    for (computer, name) in card.computers.iter().zip(&names) {
        let word = answer(computer);
        let mut of: Vec<_> = card
            .computers
            .iter()
            .zip(&names)
            .filter_map(|(other, name)| (answer(other) == word).then_some(*name))
            .collect();
        let many = of.len() > NAMED;
        if !many {
            of = vec![*name];
        }
        let subject = super::scope_line(&listed(&of));
        let words = match word {
            "Applied" if card.message == Some(super::FAILED_ELSEWHERE) => {
                Some(format!("{subject} may still have access"))
            }
            "Applied" => None,
            _ if word == waits => {
                let have = if many { "haven’t" } else { "hasn’t" };
                Some(format!("{subject} {have} answered yet"))
            }
            "Refused" => Some(format!("{subject} refused")),
            "Can’t verify" => Some(format!("{subject} can’t verify this permission")),
            "Removed" if removal_said => None,
            "Removed" => Some(format!("Removed on {}", listed(&of))),
            super::computers::REVOKE_PENDING => None, // The pending removal has a fuller note below.
            other => Some(format!("{subject}: {other}")),
        };
        if let Some(words) = words.as_deref() {
            note(words, true);
        }
        if let Some(reason) = computer.reason.as_deref().filter(|_| !many) {
            note(reason, true);
        }
    }
    for words in &card.notes {
        note(words, true);
    }
    // Historical rows do not say the permission still counts on computers
    // that confirmed the removal. The remaining answers each speak for themselves.
    if card.historical || names.len() < 2 {
        return None;
    }
    let counts: Vec<_> = card
        .computers
        .iter()
        .zip(&names)
        .filter_map(|(computer, name)| (computer.word != "Removed").then_some(*name))
        .collect();
    (!counts.is_empty()).then(|| format!("on {}", listed(&counts)))
}

/// How many computers a sentence names before it only counts them.
const NAMED: usize = 3;

/// The names in one sentence. Of more than a few, the first ones stand for
/// all of them.
fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [first @ .., last] if names.len() <= NAMED + 1 => {
            format!("{} and {last}", first.join(", "))
        }
        many => format!(
            "{} and {} others",
            many[..NAMED].join(", "),
            many.len() - NAMED
        ),
    }
}

#[derive(Clone, Default)]
pub struct Query(Option<regex::Regex>);

impl Query {
    pub fn new(words: &str) -> Self {
        let words = words.trim();
        Self(
            (!words.is_empty())
                .then(|| {
                    regex::RegexBuilder::new(&regex::escape(words))
                        .case_insensitive(true)
                        .build()
                        .ok()
                })
                .flatten(),
        )
    }

    pub fn finds(&self, words: &str) -> bool {
        self.0
            .as_ref()
            .is_some_and(|pattern| pattern.is_match(words))
    }

    pub fn marks<'a>(&'a self, words: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
        self.0
            .iter()
            .flat_map(move |pattern| pattern.find_iter(words).map(|hit| hit.range()))
    }

    pub fn active(&self) -> bool {
        self.0.is_some()
    }

    pub fn finds_card(&self, rows: &[Row]) -> bool {
        !self.active()
            || rows.split_first().is_some_and(|(head, extras)| {
                (self.finds(ALSO_ALLOWED) && !extras.is_empty())
                    || head.presentation(None).finds(self)
                    || extras
                        .iter()
                        .any(|row| row.presentation(Some(head)).finds(self))
            })
    }
}
