use alfonso_core::panes::details_dialog::elsewhere::Control;
use alfonso_core::panes::details_dialog::remote_actions::{Action, Offer, Review};
use alfonso_core::panes::details_dialog::{PendingPersona, pending_persona, pending_refusal};
use alfonso_core::panes::private_personas::Versions;
use alfonso_core::wire::Op;
use alfonso_core::wire::details::Details;
use rune::{Tx, WakeKey};

use super::wire::{self, Apply, PersonaChanged, PersonaFailure};
use super::{
    Call, Failure, Opened, PERSONA, Page, Persona, ShownSource, opened, opened_mut, remote,
};
use crate::source::reach::WritePlace;
use crate::state::{App, WindowId};
use crate::ui::action::Waiting;

pub(super) const LINK: &str = "details-pending-persona-link";
pub(super) const CANCEL: &str = "details-pending-persona-cancel";
pub(super) const CONFIRM: &str = "details-pending-persona-confirm";
const WAKE: WakeKey = WakeKey::new(0x4445_5450_454e_4447);

#[derive(Default)]
pub(super) struct State {
    own: Option<(Place, Persona)>,
    pub(super) question: Option<Question>,
    write: Option<(Target, u64)>,
    feedback: Waiting,
    note: Option<(Target, String)>,
    serial: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Place {
    route: WritePlace,
    local_epoch: Option<u64>,
}

impl Place {
    fn at(s: &App, agent: &str) -> Self {
        let route = s.data.write_place(agent);
        Self {
            local_epoch: (route == WritePlace::Here)
                .then_some(s.data.sign_ins_transport_epoch)
                .flatten(),
            route,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Target {
    review: Review<WindowId>,
    place: Place,
    persona: Persona,
    base: Option<Persona>,
    persona_waits: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Question {
    target: Target,
    serial: u64,
}

impl State {
    pub(super) fn feedback(&self) -> Waiting {
        if self.writing() {
            self.feedback
        } else {
            Waiting::Ready
        }
    }

    pub(super) fn writing(&self) -> bool {
        self.write.is_some()
    }
}

fn pending<'a>(s: &'a App, agent: &str) -> Option<&'a Persona> {
    s.data.details.by_agent.get(agent)?.persona_pending.as_ref()
}

/// Applying only the base sends the persona the Fonso already runs.
fn selection(details: &Details) -> Option<(&Persona, bool)> {
    if let Some(persona) = &details.persona_pending {
        Some((persona, true))
    } else if details.persona_base_pending.is_some() {
        Some((details.persona.as_ref()?, false))
    } else {
        None
    }
}

fn offered(s: &App, agent: &str) -> bool {
    if s.data.waiting_to_write(agent) {
        return false;
    }
    let source = s.data.shown_source(agent);
    match &source {
        ShownSource::Local => s.data.persona_list.sets_fonso_persona,
        ShownSource::Paired(_) => {
            remote::holder_offer(s, &source, Op::CoreAgentSetPersona) == Offer::Shared
        }
        ShownSource::Unavailable(_) => false,
    }
}

pub(super) fn words(
    s: &App,
    opened: &Opened,
    versions: &Versions,
    name: &str,
) -> Option<PendingPersona> {
    let details = s.data.details.by_agent.get(opened.agent())?;
    let own = opened
        .pending_persona
        .own
        .as_ref()
        .and_then(|(place, persona)| (*place == Place::at(s, opened.agent())).then_some(persona));
    pending_persona(
        details.persona_pending.as_ref(),
        details.persona_base_pending.as_ref(),
        details.persona.as_ref(),
        own,
        versions,
        name,
        offered(s, opened.agent()),
    )
}

pub(super) fn note<'a>(s: &App, opened: &'a Opened, which: WindowId) -> Option<&'a str> {
    let (target, words) = opened.pending_persona.note.as_ref()?;
    target.same_pending(s, which).then_some(words)
}

pub(super) fn question<'a>(s: &App, opened: &'a Opened, which: WindowId) -> Option<&'a Question> {
    let question = opened.pending_persona.question.as_ref()?;
    question.target.current(s, which).then_some(question)
}

pub(super) fn saved_instructions(s: &mut App, which: WindowId, id: &str, persona: &Persona) {
    let place = Place::at(s, id);
    if let Some(opened) = opened_mut(s, which).filter(|opened| opened.agent() == id) {
        opened.pending_persona.own = Some((place, persona.clone()));
    }
}

impl Target {
    fn same_place(&self, s: &App, which: WindowId) -> bool {
        remote::accepts(s, which, &self.review) && Place::at(s, &self.review.agent) == self.place
    }

    fn same_pending(&self, s: &App, which: WindowId) -> bool {
        self.same_place(s, which)
            && s.data
                .details
                .by_agent
                .get(&self.review.agent)
                .is_some_and(|details| {
                    selection(details) == Some((&self.persona, self.persona_waits))
                        && details.persona_base_pending == self.base
                })
    }

    fn current(&self, s: &App, which: WindowId) -> bool {
        self.review
            .lapse(remote::review(s, which).as_ref())
            .is_none()
            && self.same_pending(s, which)
            && opened(s, which).is_some_and(|held| {
                held.on_about() && matches!(held.page, Page::Rows) && held.archive.is_none()
            })
            && offered(s, &self.review.agent)
    }
}

pub(super) fn settle(s: &mut App, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    let Some(held) = opened(s, which) else {
        tx.cancel_wake(WAKE);
        return false;
    };
    let state = &held.pending_persona;
    let own_left = state.own.as_ref().is_some_and(|(place, saved)| {
        *place != Place::at(s, held.agent())
            || pending(s, held.agent())
                .is_none_or(|pending| pending.id != saved.id || pending.digest() != saved.digest())
    });
    let note_left = state
        .note
        .as_ref()
        .is_some_and(|(target, _)| !target.same_pending(s, which));
    let write_left = state
        .write
        .as_ref()
        .is_some_and(|(target, _)| !target.same_place(s, which));
    let question_left = state
        .question
        .as_ref()
        .is_some_and(|question| !question.target.current(s, which));
    if own_left || note_left || write_left {
        let state = &mut opened_mut(s, which).expect("About is open").pending_persona;
        if own_left {
            state.own = None;
        }
        if note_left {
            state.note = None;
        }
        if write_left {
            state.write = None;
        }
    }
    if question_left {
        cancel(s, tx);
    }
    let feedback_changed = poll_feedback(s, which, tx);
    own_left || note_left || write_left || question_left || feedback_changed
}

fn poll_feedback(s: &mut App, which: WindowId, tx: &mut Tx) -> bool {
    let held = opened(s, which).expect("the details are open");
    let state = &held.pending_persona;
    let now = crate::gate::now(s);
    let pending = held.shows_about_rows() && state.question.is_some() && state.writing();
    let next = if pending {
        state.feedback.advance(now)
    } else {
        Waiting::Ready
    };
    next.wake(now, WAKE, tx);
    if next == state.feedback {
        return false;
    }
    opened_mut(s, which)
        .expect("the details are open")
        .pending_persona
        .feedback = next;
    true
}

pub(super) fn target(s: &App, opened: &Opened, which: WindowId) -> Option<Target> {
    if opened.persona_write.is_some() || opened.pending_persona.writing() {
        return None;
    }
    let review = remote::review(s, which)?;
    let details = s.data.details.by_agent.get(opened.agent())?;
    let (persona, persona_waits) = selection(details)?;
    let target = Target {
        review,
        place: Place::at(s, opened.agent()),
        persona: persona.clone(),
        base: details.persona_base_pending.clone(),
        persona_waits,
    };
    (target.current(s, which) && persona.pending_selector().is_some()).then_some(target)
}

fn stage(opened: &mut Opened, target: Target) {
    let state = &mut opened.pending_persona;
    state.serial += 1;
    state.question = Some(Question {
        target,
        serial: state.serial,
    });
    state.note = None;
}

pub(super) fn open(s: &mut App, drawn: &Target, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    if !drawn.current(s, which) {
        return;
    }
    let held = opened(s, which).expect("About is open");
    if held.pending_persona.question.is_some() || target(s, held, which).is_none() {
        return;
    }
    stage(opened_mut(s, which).expect("About is open"), drawn.clone());
    crate::ui::focus_when_shown(tx, CANCEL);
    tx.instant();
}

pub(super) fn cancel(s: &mut App, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    if !opened(s, which).is_some_and(|held| held.pending_persona.question.is_some()) {
        return false;
    }
    opened_mut(s, which)
        .expect("About is open")
        .pending_persona
        .question = None;
    focus_row(s, which, tx);
    tx.instant();
    true
}

fn focus_row(s: &App, which: WindowId, tx: &mut Tx) {
    if let Some(held) = opened(s, which).filter(|held| held.on_about()) {
        let key = if target(s, held, which).is_some() {
            LINK
        } else {
            PERSONA
        };
        crate::ui::focus_when_shown(tx, key);
    }
}

pub(super) fn confirm(s: &mut App, question: &Question, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Some(held) = opened(s, which) else { return };
    let state = &held.pending_persona;
    if state.question.as_ref() != Some(question) {
        return;
    }
    let drawn = &question.target;
    if !drawn.current(s, which) {
        cancel(s, tx);
        return;
    }
    if held.persona_write.is_some() || state.writing() {
        return;
    }
    let Some(selector) = drawn.persona.pending_selector() else {
        return;
    };
    let request = wire::set_persona(&drawn.review.agent, selector, Apply::Now);
    let mut operation = request.operation();
    // A screen reader can repeat a press after the computer confirms it.
    // That confirmation belongs to this question and the versions shown,
    // even when different versions would send the same request body.
    use std::fmt::Write as _;
    let _ = write!(
        operation.choice,
        "\n{}\n{}\n{:?}\n{:?}",
        drawn.review.opening, question.serial, drawn.place, drawn.persona,
    );
    if let Some(base) = &drawn.base {
        let _ = write!(operation.choice, "\n{:?}\n{}", base, drawn.persona_waits);
    }
    let press = s.press_kind(CONFIRM, tx);
    let allowed = match drawn.review.source {
        ShownSource::Local => s.allows_press(which, CONFIRM, &operation, press),
        ShownSource::Paired(_) => remote::press(
            s,
            which,
            CONFIRM,
            &drawn.review,
            Action::ChangePersona,
            None,
            |s, _| {
                Some(Control::Button {
                    enabled: drawn.current(s, which),
                })
            },
            operation,
            press,
        )
        .is_some(),
        ShownSource::Unavailable(_) => false,
    };
    if allowed {
        let now = crate::gate::now(s);
        let held = opened_mut(s, which).expect("About is open");
        held.pending_persona.write = Some((drawn.clone(), question.serial));
        held.pending_persona.feedback = Waiting::start(now);
        held.pending_persona.feedback.wake(now, WAKE, tx);
        super::send(s, Call::ApplyPending(request, question.serial), tx);
    }
}

pub(super) fn answered(
    s: &mut App,
    which: WindowId,
    serial: u64,
    result: Result<PersonaChanged, PersonaFailure>,
    tx: &mut Tx,
) -> bool {
    if !opened(s, which).is_some_and(|held| {
        held.pending_persona
            .write
            .as_ref()
            .is_some_and(|(_, sent)| *sent == serial)
    }) {
        return false;
    }
    let held = opened_mut(s, which).expect("About sent the change");
    let (target, _) = held
        .pending_persona
        .write
        .take()
        .expect("the press was sent");
    if !target.same_place(s, which) {
        return true;
    }
    let agent = &target.review.agent;
    let result = result.and_then(|reply| {
        (reply.agent_id == *agent && reply.persona.is_some_and(|taken| taken.is(&target.persona)))
            .then_some(())
            .ok_or(PersonaFailure::Other(Failure::Unanswered))
    });
    let (note, read) = match result {
        Ok(()) => (None, true),
        Err(PersonaFailure::Stored) => {
            let name = s
                .agent(agent)
                .map_or("this Fonso", |agent| agent.name.as_str());
            let note = if target.base.is_some() {
                format!("The change is saved, but {name} doesn’t have it yet.")
            } else {
                format!("The new persona is saved, but {name} doesn’t have it yet.")
            };
            (Some(note), true)
        }
        Err(PersonaFailure::Other(failure)) => pending_refusal(&failure, &target.review.source),
    };
    if read {
        // The choices list says which persona was selected, not whether the
        // Fonso uses it yet. Only a fresh details read can clear the waiting row.
        crate::shown::ShownBy::quiet(&mut s.data.details).forget(agent);
        s.wake_for_poll();
    }
    if target.same_pending(s, which)
        && let Some(note) = note
    {
        opened_mut(s, which)
            .expect("About is open")
            .pending_persona
            .note = Some((target, note));
    }
    cancel(s, tx);
    true
}

pub(super) fn scene(s: &mut App, which: WindowId) {
    let held = opened(s, which).expect("the scene opened About");
    let target = target(s, held, which).expect("the scene has a pending persona");
    stage(opened_mut(s, which).expect("About is open"), target);
}
