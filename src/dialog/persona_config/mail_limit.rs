//! Both mail switches lead to the same review of the Fonso's shared limit.

mod draw;
#[cfg(test)]
tests_in! { details: mod tests; }

use alfonso_core::gate::Operation;
use alfonso_core::panes::details_dialog::mail::{
    Change, Facts, Outcome, Prepare, Prepared, Refusal, Request, Review,
};
use alfonso_core::panes::details_dialog::window::Part;
use alfonso_core::panes::persona_config::Tab;
use alfonso_core::wire::mail::{APPLE_MAIL, GMAIL};
use rune::Tx;

use super::{Opened, opened, showing};
use crate::dialog::{self, Dialog, details, one_holder::Held};
use crate::source::mail;
use crate::state::{App, Which, WindowId};

const FINAL: &str = "mail-limit-main";

pub(super) struct RowLimit {
    pub words: String,
    pub opens: bool,
}

fn inbox<'a>(s: &'a App, page: &Opened) -> Option<&'a mail::Inbox> {
    if !s.data.mail.available() {
        return None;
    }
    let agent = page.agent.as_deref()?;
    if !mail::held_here(s, agent) {
        return None;
    }
    s.data.mail.inbox(agent)
}

pub(in crate::dialog) fn is_limited(s: &App, page: &Opened) -> bool {
    inbox(s, page)
        .and_then(|inbox| inbox.assignments.last())
        .is_some_and(|assigned| assigned.limit.blocks_tools())
}

pub(super) fn for_row(s: &App, page: &Opened, id: &str) -> Option<RowLimit> {
    if !matches!(id, GMAIL | APPLE_MAIL) {
        return None;
    }
    let inbox = inbox(s, page)?;
    let limit = &inbox.assignments.last()?.limit;
    limit.ability_words().map(|words| RowLimit {
        words,
        opens: limit.active && inbox.sent.is_none(),
    })
}

pub(super) struct Question {
    pub agent: String,
    pub name: String,
    pub step: Step,
}

pub(super) enum Step {
    Reading { ticket: u64, facts: Facts },
    Review(Box<Review>),
    Assigned(Vec<String>),
    Unrestricted,
    Sent(String),
    Refused(Refusal),
    Refresh,
}

fn question(s: &App, which: impl Which) -> Option<&Question> {
    s.windows.get(which).dialog.as_ref()?.as_area()
}

pub(crate) fn result_agent(s: &App, window: WindowId) -> Option<&str> {
    let question = question(s, window)?;
    let Step::Sent(id) = &question.step else {
        return None;
    };
    let sent = s.data.mail.inbox(&question.agent)?.sent.as_ref()?;
    sent.for_request(id).then_some(question.agent.as_str())
}

fn set(s: &mut App, which: impl Which, step: Step) {
    if let Some(question) = s
        .windows
        .get_mut(which)
        .dialog
        .as_mut()
        .and_then(Dialog::as_area_mut::<Question>)
    {
        question.step = step;
    }
}

fn looks_only(s: &App, tx: &Tx) -> bool {
    s.run().looks_only()
        || s.run().draws_pictures()
        || s.windows.get(tx.window_key()).gate.looks_only()
}

fn request(agent: &str) -> Prepare {
    Prepare {
        agent: agent.into(),
        change: Change::LiftLimit,
    }
}

fn begin(s: &mut App, agent: &str, window: WindowId) -> Step {
    let Some(inbox) = s
        .data
        .mail
        .inbox(agent)
        .filter(|inbox| inbox.sent.is_none())
    else {
        return Step::Refused(Refusal::Other);
    };
    let facts = inbox.lift_facts();
    let ticket = s
        .data
        .mail
        .send(agent, Request::Prepare(request(agent)), Some(window));
    Step::Reading { ticket, facts }
}

pub(super) fn open(s: &mut App, id: &str, back: &str, tx: &mut Tx) {
    if looks_only(s, tx) || !showing(s, Tab::Abilities, tx) {
        return;
    }
    let here = s.windows.id_of(tx.window_key());
    let Some(page) = opened(s, here) else { return };
    if !for_row(s, page, id).is_some_and(|limit| limit.opens) {
        return;
    }
    let Some(agent) = page.agent.clone() else {
        return;
    };
    let Some(name) = s.agent(&agent).map(|agent| agent.name.clone()) else {
        return;
    };
    if s.forward_to_holder(&Held::MailLimit(agent.clone()), tx) {
        return;
    }
    let step = begin(s, &agent, here);
    s.cover_with_reader(
        here,
        Dialog::Of(Box::new(Question { agent, name, step })),
        Some(back.into()),
    );
    crate::ui::focus_when_shown(tx, dialog::SURFACE);
    tx.instant();
}

pub(crate) fn prepared(
    s: &mut App,
    window: WindowId,
    ticket: u64,
    answer: Result<Prepared, Refusal>,
) {
    if !s.windows.has(window) {
        return;
    }
    let Some(question) = question(s, window) else {
        return;
    };
    let Step::Reading {
        ticket: sent,
        facts,
    } = question.step
    else {
        return;
    };
    if ticket != sent {
        return;
    }
    let Some(inbox) = s.data.mail.inbox(&question.agent) else {
        return;
    };
    let step = match answer {
        Ok(_) if facts != inbox.lift_facts() => Step::Refresh,
        Ok(prepared) => Review::take_lift(prepared, &request(&question.agent), facts, ticket)
            .map_or(Step::Refused(Refusal::Changed), |review| {
                Step::Review(Box::new(review))
            }),
        Err(refusal) => refused(refusal),
    };
    set(s, window, step);
}

fn refused(refusal: Refusal) -> Step {
    match refusal {
        Refusal::AssignmentsPresent(addresses) => Step::Assigned(addresses),
        Refusal::NotRestricted => Step::Unrestricted,
        other => Step::Refused(other),
    }
}

pub(super) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let here = s.windows.id_of(tx.window_key());
    let Some(question) = question(s, here) else {
        return false;
    };
    let agent = question.agent.clone();
    match &question.step {
        Step::Unrestricted => {
            if s.data.mail.available() && mail::held_here(s, &agent) && !looks_only(s, tx) {
                s.data.mail.replace_reads(&agent);
            }
            dialog::close_now(s, tx);
        }
        Step::Refresh if !looks_only(s, tx) => {
            let step = begin(s, &agent, here);
            set(s, here, step);
        }
        Step::Sent(id) => {
            let Some((_, outcome)) = s
                .data
                .mail
                .inbox(&agent)
                .and_then(|inbox| inbox.result.as_ref())
                .filter(|(result, _)| id == result)
            else {
                return false;
            };
            match outcome {
                Outcome::Done => dialog::close_now(s, tx),
                Outcome::NotDone(Some(Refusal::Changed)) => set(s, here, Step::Refresh),
                Outcome::NotDone(refusal) => {
                    set(s, here, refused(refusal.clone().unwrap_or(Refusal::Other)))
                }
                Outcome::Unknown => return false,
            }
        }
        _ => return false,
    }
    true
}

fn allow(s: &mut App, drawn: &Review, drawn_name: &str, tx: &mut Tx) {
    let here = s.windows.id_of(tx.window_key());
    let Some(question) = question(s, here) else {
        return;
    };
    let Step::Review(review) = &question.step else {
        return;
    };
    let agent = &question.agent;
    if looks_only(s, tx)
        || !s.data.mail.available()
        || !mail::held_here(s, agent)
        || question.name != drawn_name
        || s.agent(agent).is_none_or(|agent| agent.name != drawn_name)
    {
        return;
    }
    let Some(inbox) = s
        .data
        .mail
        .inbox(agent)
        .filter(|inbox| inbox.sent.is_none())
    else {
        return;
    };
    if !inbox.assignments.known() {
        return;
    }
    let Some(commit) = review.commit(
        drawn,
        inbox.lift_facts(),
        s.app_clock_ms(),
        alfonso_core::wire::outbox::new_id,
    ) else {
        if review.as_ref() == drawn {
            set(s, here, Step::Refresh);
            tx.instant();
        }
        return;
    };
    let operation = Operation {
        kind: "desktop.mail_review",
        target: agent.clone(),
        choice: format!(
            "lift\n{:?}",
            (s.windows.number(here), review.visit, &commit.review)
        ),
    };
    if s.allows(FINAL, &operation, tx) {
        set(s, here, Step::Sent(commit.request_id.clone()));
        s.data.mail.commit(&operation.target, commit);
        tx.instant();
    }
}

fn open_mail(s: &mut App, visit: &str, tx: &mut Tx) {
    if !question(s, tx.window_key()).is_some_and(|question| {
        question.agent == visit && matches!(question.step, Step::Assigned(_))
    }) {
        return;
    }
    dialog::close_now(s, tx);
    if details::shown_agent(s, tx.window_key()) == Some(visit) {
        details::window::show(s, Part::Mail, tx);
    }
}
