//! Abilities turned off that aren't confirmed yet. Turning one off holds at
//! once, but an email or draft the Alfonso had already handed to another
//! app may still finish, and until that is over nobody can say whether it
//! did. The row shows off, with a quiet line that says so and a way to
//! check again; nothing about it is an error.
//!
//! The line stands while the list says so, and from the revoke's own answer
//! on, which comes before any list can say it. The words of that answer
//! are kept for as long as the line stands; without them, as after a lost
//! answer or a restart of the app, the list's own words show. Only a list whose read began
//! after the answer can end it: an earlier read may have looked before the
//! ability was turned off.

use std::collections::BTreeMap;
use std::time::Duration;

use super::{Ability, State};

/// The line when the service gave no words of its own that can be shown.
pub const NOT_CONFIRMED: &str =
    "Access is off. Something that was already under way may still finish.";

/// How long after the last read of the list ended it is read again by
/// itself, while a row in sight has the line.
pub const READ_AGAIN_AFTER: Duration = Duration::from_secs(15);

/// The abilities of one Alfonso on one computer that a revoke's answer said
/// are off but not confirmed yet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unconfirmed {
    answers: BTreeMap<String, Answer>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Answer {
    /// The service's words, when they can be shown.
    words: Option<String>,
    /// The number of the last read of the list that had begun when the
    /// answer came. A read with a higher number began after it.
    last_read: u64,
}

/// Shows `row` as the revoke's answer said it is.
fn off(row: &mut Ability) {
    row.state = State::None;
    row.withdrawing = true;
}

impl Unconfirmed {
    /// None at all.
    pub const fn new() -> Self {
        Self {
            answers: BTreeMap::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.answers.is_empty()
    }

    /// Takes a revoke's answer that `ability` is off but not confirmed yet,
    /// with the service's `words`, when `last_read` was the number of the
    /// last read of the list that had begun. `list`, the one held now, was
    /// read before it and shows the ability off from here on.
    pub fn answered(
        &mut self,
        ability: &str,
        words: Option<String>,
        last_read: u64,
        list: Option<&mut Vec<Ability>>,
    ) {
        self.answers
            .insert(ability.to_owned(), Answer { words, last_read });
        for row in list.into_iter().flatten() {
            if row.ability == ability {
                off(row);
            }
        }
    }

    /// Takes the `list` that read number `read` gave for this Alfonso on
    /// this computer. A read that began after an answer ends that answer's
    /// line once it shows the ability on, or no longer says its removal is
    /// open; one that began earlier says nothing about it, so its row stays
    /// as the answer said. An ability the list doesn't name keeps its words
    /// for when it does.
    pub fn listed(&mut self, read: u64, list: &mut [Ability]) {
        self.answers.retain(|ability, answer| {
            let Some(row) = list.iter_mut().find(|row| row.ability == *ability) else {
                return true;
            };
            if read <= answer.last_read {
                off(row);
                return true;
            }
            row.withdrawing && row.state != State::Granted
        });
    }

    /// The line under `ability`'s row, while its removal isn't confirmed:
    /// the words of the revoke's answer, else those of the list's row, else
    /// the app's own.
    pub fn line<'a>(&'a self, ability: &'a Ability) -> Option<&'a str> {
        ability.unconfirmed().then(|| {
            self.answers
                .get(&ability.ability)
                .and_then(|answer| answer.words.as_deref())
                .or(ability.message.as_deref())
                .unwrap_or(NOT_CONFIRMED)
        })
    }
}
