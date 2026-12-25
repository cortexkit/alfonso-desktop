//! The press that can open a work lookup's answer, and the line it shows while waiting.

use std::{borrow::Cow, collections::HashMap, rc::Rc, sync::Arc};

use alfonso_core::{
    links::{self, WorkLink},
    panes::words::Page,
    wire::{
        transcript::Key,
        work_row::{Found, Lookup, Outcome, WorkLookups},
    },
};
use rune::{LiveRegion, Tx};

use crate::{
    chat::arrival::ReadFailure,
    dialog::{self, Dialog},
    shown::Shown,
    source::work_row_reads::{self, Pending},
    state::App,
};

pub(crate) const FINDING: &str = "Finding this work…";
pub(crate) const NOT_FOUND: &str = "No delegated work has this id.";

#[derive(Clone, Copy)]
pub(crate) enum Target<'a> {
    Item(&'a str),
    Execution(&'a str),
}

impl<'a> Target<'a> {
    fn id(self) -> &'a str {
        match self {
            Self::Item(id) | Self::Execution(id) => id,
        }
    }

    fn listed<'s>(self, s: &'s App, agent: &str) -> WorkLink<'s> {
        match self {
            Self::Item(id) => links::work_link(Some(&s.model), id),
            Self::Execution(id) => links::work_execution_link(Some(&s.model), agent, id),
        }
    }
}

pub(crate) enum Place {
    Card {
        page: Arc<Page>,
        focus: Option<String>,
    },
    Call,
    Link,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Line {
    Card,
    Toast,
}

struct Intent {
    id: String,
    origin: String,
    generation: u64,
    // A link can be pressed without a dialog. Do not cover a field that took
    // the keyboard while the lookup was out.
    window_focus: Option<Option<String>>,
    over_call: bool,
}

#[derive(Default)]
pub(crate) struct Search {
    rows: WorkLookups,
    pending: HashMap<String, Pending>,
    intent: Option<Intent>,
    generation: u64,
    line: Shown<Option<Line>>,
}

impl Search {
    /// A different destination may be opened, but the read can still fill the cache.
    pub(crate) fn leave(&mut self) {
        if self.intent.is_some() {
            self.generation = self.generation.wrapping_add(1);
        }
        self.clear_line();
    }

    fn clear_line(&mut self) {
        if self.line.is_some() {
            *self.line = None;
        }
    }

    pub(crate) fn finding_card(&self) -> bool {
        *self.line == Some(Line::Card)
    }

    pub(crate) fn finding_toast(&self) -> bool {
        *self.line == Some(Line::Toast)
    }

    #[cfg(test)]
    pub(crate) fn has_found(&self, id: &str) -> bool {
        matches!(self.rows.get(id), Some(Lookup::Answer(Outcome::Found(_))))
    }

    #[cfg(test)]
    pub(crate) fn evict_found(&mut self, id: &str) {
        let Some(Lookup::Answer(Outcome::Found(row))) = self.rows.get(id) else {
            panic!("expected a cached row to evict");
        };
        let row = row.clone();
        for index in 0..32 {
            let next = format!("wi_test_{index}");
            assert!(self.rows.ask(&next));
            self.rows.answer(&next, Outcome::Found(row.clone()));
        }
        assert!(!self.has_found(id));
    }
}

pub(crate) fn session_agent<'a>(s: &'a App, key: Option<&Key>) -> Option<&'a str> {
    let key = key?;
    s.model.agents.iter().find_map(|agent| {
        (s.data.chat_of(&agent.id).as_ref() == Some(key)).then_some(agent.id.as_str())
    })
}

pub(crate) fn open(
    s: &mut App,
    origin: Option<&str>,
    target: Target<'_>,
    place: Place,
    tx: &mut Tx,
) {
    let origin = origin
        .or_else(|| s.current_agent(tx.window_key()))
        .unwrap_or(&s.windows.get(tx.window_key()).focus)
        .to_owned();
    let over_call = matches!(place, Place::Call);
    match target.listed(s, &origin) {
        WorkLink::Open { agent, item } => {
            let (agent, item) = (agent.to_owned(), item.clone());
            let opened = if over_call {
                super::open_item_over(s, &agent, &item, tx)
            } else {
                super::open_item(s, &agent, &item, tx)
            };
            if opened && let Place::Card { page, focus } = place {
                s.arrival_read_failure = Some(ReadFailure::new(page, focus));
            }
            return;
        }
        WorkLink::Unavailable(reason) => {
            s.windows.get_mut(tx.window_key()).work_search.leave();
            message(s, place, reason.into(), tx);
            return;
        }
        WorkLink::Missing => {}
    }

    let id = target.id();
    if let Some(Lookup::Answer(Outcome::Found(row))) =
        s.windows.get(tx.window_key()).work_search.rows.get(id)
    {
        let row = row.as_ref().clone();
        let reason = links::work_unavailable(&row.work);
        s.windows.get_mut(tx.window_key()).work_search.leave();
        if !open_found(s, &origin, row, over_call, tx) {
            message(s, place, reason.into(), tx);
        }
        return;
    }
    if s.windows
        .get(tx.window_key())
        .work_search
        .intent
        .as_ref()
        .is_some_and(|intent| {
            intent.id == id
                && intent.origin == origin
                && intent.generation == s.windows.get(tx.window_key()).work_search.generation
        })
    {
        return;
    }
    if s.windows.get_mut(tx.window_key()).work_search.rows.ask(id) {
        if let Some(pending) = start(s, &origin, id) {
            s.windows
                .get_mut(tx.window_key())
                .work_search
                .pending
                .insert(id.to_owned(), pending);
        } else {
            let outcome = work_row_reads::unavailable();
            let reason = words(&outcome).into_owned();
            s.windows
                .get_mut(tx.window_key())
                .work_search
                .rows
                .answer(id, outcome);
            s.windows.get_mut(tx.window_key()).work_search.leave();
            message(s, place, reason.into(), tx);
            return;
        }
    }

    let window_focus = s
        .windows
        .get(tx.window_key())
        .dialog
        .is_none()
        .then(|| tx.focused().map(str::to_owned));
    let line = match place {
        Place::Card { page, focus } => {
            dialog::words::open(s, page, focus, tx);
            Line::Card
        }
        Place::Call | Place::Link => Line::Toast,
    };
    s.windows.get_mut(tx.window_key()).work_search.intent = Some(Intent {
        id: id.to_owned(),
        origin,
        generation: s.windows.get(tx.window_key()).work_search.generation,
        window_focus: if line == Line::Toast {
            window_focus
        } else {
            None
        },
        over_call,
    });
    if *s.windows.get(tx.window_key()).work_search.line != Some(line) {
        *s.windows.get_mut(tx.window_key()).work_search.line = Some(line);
    }
    tx.announce(FINDING.to_owned(), LiveRegion::Polite);
}

fn start(s: &mut App, _agent: &str, id: &str) -> Option<Pending> {
    #[cfg(test)]
    if let Some(reads) = &mut s.work_row_reads {
        return Some(reads.start(_agent, id));
    }
    s.live.as_ref()?.work_row(id)
}

fn open_found(s: &mut App, origin: &str, row: Found, over_call: bool, tx: &mut Tx) -> bool {
    let agent = row.owner.filter(|id| s.agent(id).is_some());
    let agent = agent.as_deref().unwrap_or(origin);
    if row.work.run.is_some() {
        return super::open_item(s, agent, &row.work, tx);
    }
    let snapshot = Rc::new(row.work);
    let Some(dialog) = super::transcript_dialog(agent, &snapshot, Some(snapshot.clone())) else {
        return false;
    };
    if over_call {
        super::cover(s, dialog, tx);
    } else {
        s.open_dialog(tx.window_key(), dialog);
    }
    true
}

fn words(outcome: &Outcome) -> Cow<'static, str> {
    match outcome {
        Outcome::Found(row) => links::work_unavailable(&row.work).into(),
        Outcome::NotFound => NOT_FOUND.into(),
        Outcome::Failed(reason) => reason.clone().into(),
    }
}

fn message(s: &mut App, place: Place, reason: Cow<'static, str>, tx: &mut Tx) {
    if let Place::Card { mut page, focus } = place {
        Arc::make_mut(&mut page).reason = Some(reason);
        dialog::words::open(s, page, focus, tx);
    } else {
        crate::pages::notify(s, reason.into_owned(), tx);
    }
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let search = &mut s.windows.get_mut(tx.window_key()).work_search;
    let mut ready = None;
    search.pending.retain(|id, task| {
        let Some(outcome) = task.answer() else {
            return true;
        };
        if search
            .intent
            .as_ref()
            .is_some_and(|intent| intent.id == *id)
        {
            ready = Some(outcome.clone());
        }
        search.rows.answer(id, outcome);
        false
    });
    let Some(answer) = ready else { return false };
    let intent = search
        .intent
        .take()
        .expect("the completed read was requested");
    let card = search.finding_card();
    search.clear_line();
    if intent.generation != search.generation {
        return false;
    }
    if intent
        .window_focus
        .as_ref()
        .is_some_and(|focus| focus.as_deref() != tx.focused())
    {
        return true;
    }
    match answer {
        Outcome::Found(row) => {
            let reason = links::work_unavailable(&row.work);
            if open_found(s, &intent.origin, *row, intent.over_call, tx) {
                return true;
            }
            finish(s, card, reason.into(), tx);
        }
        other => finish(s, card, words(&other), tx),
    }
    true
}

fn finish(s: &mut App, card: bool, reason: Cow<'static, str>, tx: &mut Tx) {
    if card {
        if let Some(Dialog::Words(opened)) = &mut *s.windows.get_mut(tx.window_key()).dialog {
            tx.announce(reason.to_string(), LiveRegion::Polite);
            Arc::make_mut(&mut opened.page).reason = Some(reason);
        }
    } else {
        crate::pages::notify(s, reason.into_owned(), tx);
    }
}
