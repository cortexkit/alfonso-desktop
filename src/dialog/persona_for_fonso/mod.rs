//! The instructions-only editor opened from a Fonso’s About page.

use alfonso_core::panes::details_dialog::shown_source::ShownSource;
use alfonso_core::panes::persona_for_fonso::{self as rules, Loaded, Method, Save, Source};
use alfonso_core::wire::persona_authoring::private::{PersonaList, Receipt, RequestKey};
use alfonso_core::wire::{Op, details::Details};
use rune::{TextEdit, Tx};

use super::Dialog;
use crate::source::reach::WritePlace;
use crate::state::{App, WindowId};

mod draw;
pub(crate) mod scenes;
mod source;

pub(super) use draw::draw;
pub(crate) use source::{Pending, Reply};
pub(super) use source::{landed, poll, sent};

pub(in crate::dialog) const OPEN: &str = "details-change-instructions";
const FIELD: &str = "fonso-instructions-text";
const SAVE: &str = "fonso-instructions-save";
const AGAIN: &str = "fonso-instructions-try-again";
const CHECK: &str = "fonso-instructions-check-again";

#[derive(Clone, Debug, PartialEq, Eq)]
struct At {
    place: WritePlace,
    paired: Option<alfonso_core::panes::details_dialog::remote_actions::Pair>,
    local_epoch: Option<u64>,
}

impl At {
    fn of(s: &App, agent: &str) -> Option<Self> {
        let place = s.data.write_place(agent);
        match s.data.shown_source(agent) {
            ShownSource::Local if place == WritePlace::Here => Some(Self {
                place,
                paired: None,
                local_epoch: s.data.sign_ins_transport_epoch,
            }),
            ShownSource::Paired(holder) if place.fingerprint() == Some(&holder.fingerprint) => {
                Some(Self {
                    place,
                    paired: Some(holder.pair()),
                    local_epoch: None,
                })
            }
            _ => None,
        }
    }

    fn same_computer(&self, other: &Self) -> bool {
        self.paired == other.paired
    }

    fn method(&self, s: &App) -> Option<Method> {
        let Some(pair) = &self.paired else {
            return s.data.persona_list.for_fonso;
        };
        let binding = s.data.computer_bindings.get(&pair.fingerprint);
        Method::from_offers(|op| {
            s.data
                .details_actions
                .offers
                .offer(&pair.fingerprint, binding, op)
                == alfonso_core::details_calls::Offer::Shared
        })
    }

    fn assignment_offered(&self, s: &App) -> bool {
        let Some(pair) = &self.paired else {
            return self.method(s).is_some();
        };
        s.data.details_actions.offers.offer(
            &pair.fingerprint,
            s.data.computer_bindings.get(&pair.fingerprint),
            Op::CoreAgentSetPersona,
        ) == alfonso_core::details_calls::Offer::Shared
    }
}

#[derive(Clone)]
struct Ready {
    read_at: At,
    loaded: Loaded,
    list: PersonaList,
}

#[derive(Clone)]
enum Stage {
    Reading,
    ReadFailed,
    Ready,
    Saving,
    Checking,
    Unconfirmed(Box<Save>),
    HalfDone(Receipt),
    Assigning,
    Done,
}

pub struct Opened {
    id: String,
    agent: String,
    name: String,
    origin: At,
    source: Source,
    ready: Option<Ready>,
    edit: TextEdit,
    stage: Stage,
    problem: Option<&'static str>,
}

impl Opened {
    pub(super) fn holds_changes(&self) -> bool {
        self.ready
            .as_ref()
            .is_some_and(|ready| ready.loaded.prompt() != self.edit.text)
            && !matches!(
                self.stage,
                Stage::HalfDone(_) | Stage::Assigning | Stage::Done
            )
    }
}

fn matching_details<'a>(s: &'a App, agent: &str) -> Option<&'a Details> {
    s.data.details.by_agent.get(agent)
}

fn current_source(s: &App, agent: &str) -> Option<Source> {
    Source::of(matching_details(s, agent)?.persona.as_ref()?)
}

pub(in crate::dialog) fn offered(s: &App, agent: &str) -> bool {
    current_source(s, agent).is_some() && At::of(s, agent).and_then(|at| at.method(s)).is_some()
}

pub(in crate::dialog) fn open(s: &mut App, agent: &str, tx: &mut Tx) {
    let Some((origin, source, name)) = At::of(s, agent)
        .filter(|at| at.method(s).is_some())
        .zip(current_source(s, agent))
        .zip(s.agent(agent).map(|agent| agent.name.clone()))
        .map(|((origin, source), name)| (origin, source, name))
    else {
        return;
    };
    let window = s.windows.id_of(tx.window_key());
    let retained = source::retained(s, agent, &origin);
    if retained.is_some_and(|pending| {
        s.window_holding_dialog(|dialog| source::owns(dialog, pending.id()))
            .is_some()
    }) {
        return;
    }
    let opened = retained.map(Pending::reopen).unwrap_or_else(|| Opened {
        id: alfonso_core::wire::outbox::new_id(),
        agent: agent.into(),
        name,
        origin,
        source,
        ready: None,
        edit: TextEdit::new(""),
        stage: Stage::Reading,
        problem: None,
    });
    let id = opened.id.clone();
    let stage = opened.stage.clone();
    s.cover_with_reader(
        window,
        Dialog::PersonaForFonso(Box::new(opened)),
        Some(OPEN.into()),
    );
    crate::gate::rest_again(s, window);
    match stage {
        Stage::Reading => source::read(s, window, &id),
        Stage::Unconfirmed(_) => source::check(s, window, &id),
        Stage::HalfDone(_) => crate::ui::focus_when_shown(tx, AGAIN),
        _ => {}
    }
    tx.instant();
}

fn get<'a>(s: &'a App, window: WindowId, id: &str) -> Option<&'a Opened> {
    match s.windows.find(window)?.dialog.as_ref()? {
        Dialog::PersonaForFonso(opened) if opened.id == id => Some(opened),
        _ => None,
    }
}

fn get_mut<'a>(s: &'a mut App, window: WindowId, id: &str) -> Option<&'a mut Opened> {
    match s.windows.find_mut(window)?.dialog.as_mut()? {
        Dialog::PersonaForFonso(opened) if opened.id == id => Some(opened),
        _ => None,
    }
}

fn plan(s: &App, opened: &Opened) -> Option<(At, Method)> {
    let at = At::of(s, &opened.agent)?;
    let ready = opened.ready.as_ref()?;
    if !matches!(opened.stage, Stage::Ready)
        || !opened.holds_changes()
        || ready.read_at != at
        || source::retained(s, &opened.agent, &at).is_some()
        || current_source(s, &opened.agent).as_ref() != Some(&opened.source)
    {
        return None;
    }
    let method = at.method(s)?;
    Some((at, method))
}

fn save(s: &mut App, window: WindowId, id: &str, drawn: &str, tx: &mut Tx) {
    let Some(opened) = get(s, window, id).filter(|opened| opened.edit.text == drawn) else {
        return;
    };
    let Some((at, method)) = plan(s, opened) else {
        return;
    };
    let ready = opened.ready.as_ref().expect("the plan has a read");
    let key = RequestKey::new(&alfonso_core::wire::outbox::new_id()).expect("new id");
    let Some(save) = ready
        .loaded
        .draft_save(&opened.name, &ready.list, drawn, key)
        .and_then(|write| Save::new(method, write, &opened.agent))
    else {
        return;
    };
    let operation = at.place.operation(None, save.operation());
    if !s.allows(SAVE, &operation, tx) {
        return;
    }
    source::save(s, window, id, at, save);
}

fn again(s: &mut App, window: WindowId, id: &str, tx: &mut Tx) {
    let Some(opened) = get(s, window, id) else {
        return;
    };
    if matches!(opened.stage, Stage::ReadFailed) {
        source::read(s, window, id);
        return;
    }
    let Stage::HalfDone(receipt) = &opened.stage else {
        return;
    };
    let Some(at) = At::of(s, &opened.agent)
        .filter(|at| opened.origin.same_computer(at) && at.assignment_offered(s))
    else {
        return;
    };
    let request = rules::assignment(&opened.agent, receipt);
    let operation = at.place.operation(None, request.operation());
    if s.allows(AGAIN, &operation, tx) {
        source::assign_again(s, window, id, at, request);
    }
}
