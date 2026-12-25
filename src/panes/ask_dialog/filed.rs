//! The question an ask dialog's press acts on, as the press found it: the
//! question's id, the computer and link its answer goes to, who asked it
//! and what, and the row the computer that asked it lists it by. A press
//! that waits for the computer check holds this, so a question refiled,
//! reassigned, asked again under the same id or listed by another computer
//! since is not the one the press was for. A control holds, as it was
//! drawn, a number made from where the question is answered and for whom
//! ([`digest`]) and the edition its computer lists it under ([`edition`]).

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use alfonso_core::model::{Ask, KeptForLater};
use alfonso_core::wire::asks::Pending;

use super::Opened;
use crate::dialog::one_holder::AskKey;
use crate::source::Data;
use crate::source::reach::ChatAt;
use crate::state::App;

/// The question as the person was shown it, which a refiled or reassigned
/// question under the same id no longer is.
struct Asked {
    agent: String,
    at: i64,
    q: String,
    kept: Option<KeptForLater>,
}

impl Asked {
    fn of(ask: &Ask) -> Self {
        Self {
            agent: ask.agent.clone(),
            at: ask.at,
            q: ask.q.clone(),
            kept: ask.kept.clone(),
        }
    }

    fn matches(&self, ask: &Ask) -> bool {
        ask.agent == self.agent && ask.at == self.at && ask.q == self.q && ask.kept == self.kept
    }
}

/// The question as the computer that asked it lists it: its revision, who
/// filed it, and how it is parked.
struct Listed {
    revision: u64,
    at: i64,
    q: String,
    asker_session: Option<String>,
    asker_agent: Option<String>,
    head_agent: Option<String>,
    kept: Option<KeptForLater>,
}

impl Listed {
    fn of(row: &Pending) -> Self {
        Self {
            revision: row.revision,
            at: row.ask.at,
            q: row.ask.q.clone(),
            asker_session: row.asker_session.clone(),
            asker_agent: row.asker_agent.clone(),
            head_agent: row.head_agent.clone(),
            kept: row.ask.kept.clone(),
        }
    }

    fn matches(&self, row: &Pending) -> bool {
        row.revision == self.revision
            && row.ask.at == self.at
            && row.ask.q == self.q
            && row.asker_session == self.asker_session
            && row.asker_agent == self.asker_agent
            && row.head_agent == self.head_agent
            && row.ask.kept == self.kept
    }
}

/// The list row of question `id` that `at` reads from, while that computer
/// is still reached over the same link.
pub(super) fn listed_at<'a>(data: &'a Data, at: &ChatAt, id: &str) -> Option<&'a Pending> {
    if !data.ask_ready(id, at) {
        return None;
    }
    data.asks.listed_on(at.place.fingerprint(), id)
}

/// The question open in a dialog, as one press found it.
pub(super) struct Filed {
    pub(super) id: String,
    at: Option<ChatAt>,
    issuer: Option<AskKey>,
    asked: Asked,
    /// The list row the press was made against; none in the design sample,
    /// which lists nothing.
    listed: Option<Listed>,
}

impl Filed {
    /// The revision from the issuer's list at the press. The design sample
    /// sends nothing and has no listing.
    pub(super) fn revision(&self) -> Option<u64> {
        self.listed.as_ref().map(|row| row.revision)
    }

    /// The question `opened` shows, as the app holds it and, in a live
    /// window, as the computer the dialog answers on lists it. None when
    /// that computer doesn't list it there now.
    pub(super) fn of(s: &App, opened: &Opened) -> Option<Self> {
        let id = &opened.id;
        let listed = if s.sample() {
            None
        } else {
            Some(Listed::of(listed_at(
                &s.data,
                opened.write_at.as_ref()?,
                id,
            )?))
        };
        let ask = s.model.asks.iter().find(|ask| ask.id == *id)?;
        Some(Self {
            id: id.clone(),
            at: opened.write_at.clone(),
            issuer: opened.issuer_key.clone(),
            asked: Asked::of(ask),
            listed,
        })
    }

    /// Whether `opened` still shows this question, answering it on the same
    /// computer and link, and the question is still asked and listed as it
    /// was.
    pub(super) fn holds(&self, s: &App, opened: &Opened) -> bool {
        opened.id == self.id
            && opened.write_at == self.at
            && opened.issuer_key == self.issuer
            && s.model
                .asks
                .iter()
                .find(|ask| ask.id == self.id)
                .is_some_and(|ask| self.asked.matches(ask))
            && self.still_listed(&s.data, s.sample())
    }

    /// Whether the question is still listed as it was, just after one
    /// change from the connection reached `data`. A press in the design
    /// sample is made against no list, and no arrival changes that.
    pub(super) fn arrived(&self, data: &Data) -> bool {
        self.listed.is_none() || self.still_listed(data, false)
    }

    /// The edition of the question its computer lists now, on the same
    /// computer and link it was pressed on ([`edition`]); none in the
    /// design sample, which lists nothing, and once that computer no longer
    /// lists it there.
    pub(super) fn edition(&self, data: &Data) -> Option<u64> {
        self.listed.as_ref()?;
        listed_edition(data, self.at.as_ref()?, &self.id)
    }

    /// Whether the question is still listed as it was, on the computer and
    /// link it was pressed on. The design sample lists nothing; a press made
    /// against a list never holds without one.
    fn still_listed(&self, data: &Data, sample: bool) -> bool {
        match (&self.listed, &self.at) {
            (None, _) => sample,
            (Some(listed), Some(at)) => {
                !sample && listed_at(data, at, &self.id).is_some_and(|row| listed.matches(row))
            }
            (Some(_), None) => false,
        }
    }
}

/// The edition of question `id` that `at` reads from, while that computer
/// is still reached over the same link: a number its list takes afresh
/// whenever the question it lists under that id asks something else, or
/// is filed, parked or revised anew, even when it comes back to what it
/// was; a new reply in its thread keeps it.
fn listed_edition(data: &Data, at: &ChatAt, id: &str) -> Option<u64> {
    if !data.ask_ready(id, at) {
        return None;
    }
    data.asks.edition_on(at.place.fingerprint(), id)
}

/// The edition of the question `opened` shows, as its computer lists it
/// now ([`listed_edition`]); none in the design sample.
pub(super) fn edition(s: &App, opened: &Opened) -> Option<u64> {
    if s.sample() {
        return None;
    }
    listed_edition(&s.data, opened.write_at.as_ref()?, &opened.id)
}

/// A number for where the question `opened` shows is answered and for whom:
/// the computer and link, who filed it, the dialog's Fonso, and the
/// question as the app holds it, who asks it, when, and how it is parked.
/// A control holds it as drawn, beside the question's [`edition`].
pub(super) fn digest(s: &App, opened: &Opened) -> u64 {
    let mut hasher = DefaultHasher::new();
    (
        &opened.id,
        &opened.write_at,
        &opened.issuer_key,
        &opened.taken.agent,
    )
        .hash(&mut hasher);
    s.model
        .asks
        .iter()
        .find(|ask| ask.id == opened.id)
        .map(|ask| (&ask.agent, ask.at, kept(&ask.kept)))
        .hash(&mut hasher);
    hasher.finish()
}

/// How a question is parked, as [`digest`] takes it in.
fn kept(kept: &Option<KeptForLater>) -> Option<(Option<&str>, Option<i64>)> {
    kept.as_ref().map(|kept| (kept.note.as_deref(), kept.at))
}
