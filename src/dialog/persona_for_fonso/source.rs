//! Runs reads and the exact operation approved by the press on the Fonso’s computer.

use alfonso_core::panes::persona_for_fonso::{Saved, assigned, assignment};
use alfonso_core::wire::agent_details::{Request, set_persona_reply};
use alfonso_core::wire::conn::{Conn, Write};
use alfonso_core::wire::persona_authoring::{Failure, private};
use alfonso_core::wire::{call_options, withheld};
use serde_json::Value;
use subc_client_rs::CallError;

use super::*;
use crate::shown::Shown;

enum Job {
    Read(Source),
    Save(Save, Option<Source>),
    Check(Save),
    Assign(Request, Receipt),
}

enum Answer {
    Read(Box<Ready>),
    ReadFailed,
    NoLongerSole(Box<Loaded>),
    Refused,
    NotSent,
    Unconfirmed(Box<Save>),
    HalfDone(Receipt),
    Done(Receipt),
}

pub(crate) struct Reply {
    id: String,
    agent: String,
    at: At,
    answer: Answer,
}

pub(in crate::dialog) fn sent(dialog: &Dialog, reply: &Reply) -> bool {
    owns(dialog, &reply.id)
}

pub(super) fn owns(dialog: &Dialog, id: &str) -> bool {
    matches!(dialog, Dialog::PersonaForFonso(opened) if opened.id == id)
}

/// Keeps the exact attempt and the editor it came from after the editor closes.
/// A separate save can also leave an assignment waiting for a fresh press.
pub(crate) struct Pending {
    id: String,
    agent: String,
    name: String,
    source: Source,
    ready: Ready,
    text: String,
    stage: Stage,
    checked_at: At,
}

impl Pending {
    pub(super) fn id(&self) -> &str {
        &self.id
    }

    pub(super) fn reopen(&self) -> Opened {
        Opened {
            id: self.id.clone(),
            agent: self.agent.clone(),
            name: self.name.clone(),
            origin: self.ready.read_at.clone(),
            source: self.source.clone(),
            ready: Some(self.ready.clone()),
            edit: TextEdit::new(&self.text),
            stage: self.stage.clone(),
            problem: None,
        }
    }
}

pub(super) fn retained<'a>(s: &'a App, agent: &str, at: &At) -> Option<&'a Pending> {
    s.data
        .persona_list
        .fonso_receipts
        .iter()
        .find(|pending| pending.agent == agent && pending.ready.read_at.same_computer(at))
}

fn pending_stage(s: &mut App, id: &str, at: At, stage: Stage) {
    Shown::apply(&mut s.data.persona_list, |held| {
        let Some(pending) = held
            .fonso_receipts
            .iter_mut()
            .find(|pending| pending.id == id)
        else {
            return false;
        };
        pending.stage = stage;
        pending.checked_at = at;
        true
    });
}

pub(super) fn read(s: &mut App, window: WindowId, id: &str) {
    let Some(opened) = get(s, window, id)
        .filter(|opened| matches!(opened.stage, Stage::Reading | Stage::ReadFailed))
    else {
        return;
    };
    let at = At::of(s, &opened.agent).filter(|at| {
        opened.origin.same_computer(at)
            && at.method(s).is_some()
            && current_source(s, &opened.agent).as_ref() == Some(&opened.source)
    });
    let Some(at) = at else {
        change(s, window, id, Stage::ReadFailed);
        return;
    };
    let agent = opened.agent.clone();
    let job = Job::Read(opened.source.clone());
    change(s, window, id, Stage::Reading);
    if !launch(s, agent, id.into(), at, job) {
        change(s, window, id, Stage::ReadFailed);
    }
}

pub(super) fn save(s: &mut App, window: WindowId, id: &str, at: At, save: Save) {
    let Some(opened) = get(s, window, id) else {
        return;
    };
    let Some(ready) = opened.ready.clone() else {
        return;
    };
    let pending = Pending {
        id: id.into(),
        agent: opened.agent.clone(),
        name: opened.name.clone(),
        source: opened.source.clone(),
        ready,
        text: opened.edit.text.clone(),
        stage: Stage::Saving,
        checked_at: at.clone(),
    };
    let only_if_sole = (!pending.ready.loaded.copies()).then(|| pending.source.clone());
    change(s, window, id, Stage::Saving);
    if launch(
        s,
        pending.agent.clone(),
        id.into(),
        at,
        Job::Save(save, only_if_sole),
    ) {
        s.data.persona_list.fonso_receipts.push(pending);
    } else {
        failed(s, window, id, "The instructions weren’t sent.");
    }
}

pub(super) fn check(s: &mut App, window: WindowId, id: &str) {
    let Some(opened) = get(s, window, id) else {
        return;
    };
    if !matches!(opened.stage, Stage::Unconfirmed(_)) {
        return;
    }
    let Some(at) = At::of(s, &opened.agent)
        .filter(|at| opened.origin.same_computer(at) && at.method(s).is_some())
    else {
        return;
    };
    check_at(s, id, at);
}

fn check_at(s: &mut App, id: &str, at: At) -> bool {
    let Some(pending) = s
        .data
        .persona_list
        .fonso_receipts
        .iter()
        .find(|one| one.id == id)
    else {
        return false;
    };
    let Stage::Unconfirmed(save) = &pending.stage else {
        return false;
    };
    let job = Job::Check((**save).clone());
    let agent = pending.agent.clone();
    if !launch(s, agent, id.into(), at.clone(), job) {
        return false;
    }
    pending_stage(s, id, at, Stage::Checking);
    if let Some(window) = s.window_with_dialog(|dialog| owns(dialog, id)) {
        change(s, window, id, Stage::Checking);
    }
    true
}

/// A new link to the same computer can answer a lost reply. A reconnect
/// never uses up a press or sends either write again.
pub(in crate::dialog) fn poll(s: &mut App) -> bool {
    let owed: Vec<_> = s
        .data
        .persona_list
        .fonso_receipts
        .iter()
        .filter_map(|pending| {
            if !matches!(pending.stage, Stage::Unconfirmed(_)) {
                return None;
            }
            let at = At::of(s, &pending.agent)?;
            (at != pending.checked_at
                && pending.ready.read_at.same_computer(&at)
                && at.method(s).is_some())
            .then(|| (pending.id.clone(), at))
        })
        .collect();
    let mut changed = false;
    for (id, at) in owed {
        changed |= check_at(s, &id, at);
    }
    changed
}

pub(super) fn assign_again(s: &mut App, window: WindowId, id: &str, at: At, request: Request) {
    let Some(Stage::HalfDone(receipt)) = get(s, window, id).map(|opened| &opened.stage) else {
        return;
    };
    let receipt = receipt.clone();
    let agent = request.agent().to_owned();
    if launch(
        s,
        agent,
        id.into(),
        at.clone(),
        Job::Assign(request, receipt),
    ) {
        change(s, window, id, Stage::Assigning);
        pending_stage(s, id, at, Stage::Assigning);
    }
}

fn change(s: &mut App, window: WindowId, id: &str, stage: Stage) {
    if let Some(opened) = get_mut(s, window, id) {
        opened.stage = stage;
        opened.problem = None;
    }
}

fn failed(s: &mut App, window: WindowId, id: &str, problem: &'static str) {
    if let Some(opened) = get_mut(s, window, id) {
        opened.stage = Stage::Ready;
        opened.problem = Some(problem);
    }
}

fn launch(s: &mut App, agent: String, id: String, at: At, job: Job) -> bool {
    let Some(live) = s.live.as_ref() else {
        return false;
    };
    if at.paired.is_none() && !crate::source::persona_list::transport_current(s) {
        return false;
    }
    let Some(link) = live.write_to(&mut s.data, &agent) else {
        return false;
    };
    if At::of(s, &agent).as_ref() != Some(&at) {
        return false;
    }
    crate::source::agent_dialogs::instructions(s, async move {
        let answer = execute(job, &agent, &at, &link).await;
        Reply {
            id,
            agent,
            at,
            answer,
        }
    });
    true
}

async fn execute(job: Job, agent: &str, at: &At, link: &Write) -> Answer {
    match job {
        Job::Read(source) => {
            let reply = call(link, at, Op::CorePersonaRead, source.params(), false).await;
            let Ok(loaded) = source.loaded(agent, reply.as_deref()) else {
                return Answer::ReadFailed;
            };
            let reply = call(link, at, Op::CorePersonaList, private::list_params(), false).await;
            let Ok(list) = private::list_reply(reply.as_deref()) else {
                return Answer::ReadFailed;
            };
            if !list.is_complete() {
                return Answer::ReadFailed;
            }
            Answer::Read(Box::new(Ready {
                read_at: at.clone(),
                loaded,
                list,
            }))
        }
        Job::Save(save, only_if_sole) => {
            // Another Fonso can be given this persona without changing its
            // digest. Check sole use again before anyone’s shared text changes.
            if let Some(source) = only_if_sole {
                let reply = call(link, at, Op::CorePersonaRead, source.params(), false).await;
                match source.loaded(agent, reply.as_deref()) {
                    Ok(loaded) if loaded.copies() => return Answer::NoLongerSole(Box::new(loaded)),
                    Ok(_) => {}
                    Err(_) => return Answer::NotSent,
                }
            }
            let (op, params) = save.call();
            let reply = call(link, at, op, params, true).await;
            match save.direct(reply.as_deref()) {
                Ok(Saved::Assigned(receipt)) => Answer::Done(receipt),
                Ok(Saved::NeedsAssignment(receipt)) => {
                    assign(assignment(agent, &receipt), receipt, at, link).await
                }
                Err(Failure::Refused(_)) => Answer::Refused,
                Err(Failure::Unanswered { maybe_sent: false }) => Answer::NotSent,
                Err(Failure::Unanswered { maybe_sent: true } | Failure::Malformed) => {
                    check_receipt(save, at, link).await
                }
            }
        }
        Job::Check(save) => check_receipt(save, at, link).await,
        Job::Assign(request, receipt) => assign(request, receipt, at, link).await,
    }
}

async fn check_receipt(save: Save, at: &At, link: &Write) -> Answer {
    let reply = call(
        link,
        at,
        Op::CorePersonaRequestStatus,
        save.status_params(),
        false,
    )
    .await;
    match save.recorded(reply.as_deref()) {
        Ok(Some(Saved::Assigned(receipt))) => Answer::Done(receipt),
        // A receipt found later proves only the save. The permission to give
        // it to the Fonso does not carry over to a receipt lookup.
        Ok(Some(Saved::NeedsAssignment(receipt))) => Answer::HalfDone(receipt),
        Ok(None) | Err(_) => Answer::Unconfirmed(Box::new(save)),
    }
}

async fn assign(request: Request, receipt: Receipt, at: &At, link: &Write) -> Answer {
    let reply = call(link, at, request.op(), request.params().clone(), true).await;
    if set_persona_reply(reply).is_ok_and(|changed| assigned(&request, &changed)) {
        Answer::Done(receipt)
    } else {
        Answer::HalfDone(receipt)
    }
}

async fn call(
    link: &Write,
    at: &At,
    op: Op,
    params: Value,
    writes: bool,
) -> Result<Vec<u8>, CallError> {
    if let (Conn::Here(consumer), Some(epoch)) = (link.conn(), at.local_epoch)
        && consumer.current_epoch() != epoch
    {
        return Err(withheld("the connection used for the instructions changed"));
    }
    if writes {
        link.call(op, &params, call_options()).await
    } else {
        link.read(op, &params, call_options()).await
    }
}

pub(in crate::dialog) fn landed(s: &mut App, window: WindowId, reply: Reply, tx: &mut Tx) -> bool {
    let Reply {
        id,
        agent,
        at,
        answer,
    } = reply;
    let current = At::of(s, &agent);
    let same_link = current.as_ref() == Some(&at);
    let saved = matches!(answer, Answer::Done(_) | Answer::HalfDone(_));
    let persona = if let Answer::Done(receipt) = &answer {
        s.data
            .persona_list
            .fonso_receipts
            .iter()
            .find(|pending| pending.id == id)
            .map(|pending| assigned_persona(pending, receipt))
    } else {
        None
    };
    match &answer {
        Answer::Unconfirmed(save) => {
            pending_stage(s, &id, at.clone(), Stage::Unconfirmed(save.clone()))
        }
        Answer::HalfDone(receipt) => {
            pending_stage(s, &id, at.clone(), Stage::HalfDone(receipt.clone()))
        }
        Answer::Done(_) | Answer::Refused | Answer::NotSent | Answer::NoLongerSole(_) => {
            Shown::apply(&mut s.data.persona_list, |held| {
                let count = held.fonso_receipts.len();
                held.fonso_receipts.retain(|pending| pending.id != id);
                held.fonso_receipts.len() != count
            });
        }
        _ => {}
    }
    if saved && current.as_ref().is_some_and(|now| at.same_computer(now)) {
        crate::shown::ShownBy::apply_key(&mut s.data.details, &agent, |held| {
            held.forget(&agent);
            false
        });
        if at.paired.is_none() {
            crate::source::persona_list::reread(s);
        }
        s.wake_for_poll();
    }
    let Some(opened) = get_mut(s, window, &id) else {
        if same_link && let Some(persona) = persona {
            super::super::details::instructions_saved(s, window, &agent, persona);
        }
        return saved;
    };
    opened.problem = None;
    match answer {
        Answer::Read(ready) if same_link => {
            opened.edit = TextEdit::new(ready.loaded.prompt());
            opened.ready = Some(*ready);
            opened.stage = Stage::Ready;
            crate::ui::focus_when_shown(tx, FIELD);
        }
        Answer::Read(_) | Answer::ReadFailed => opened.stage = Stage::ReadFailed,
        Answer::NoLongerSole(loaded) => {
            if let Some(ready) = opened.ready.as_mut() {
                ready.loaded = *loaded;
            }
            failed(s, window, &id, "The instructions weren’t sent.");
        }
        Answer::NotSent => failed(s, window, &id, "The instructions weren’t sent."),
        Answer::Refused => failed(s, window, &id, "The computer didn’t save the instructions."),
        Answer::Unconfirmed(save) => {
            opened.stage = Stage::Unconfirmed(save);
            crate::ui::focus_when_shown(tx, CHECK);
        }
        Answer::HalfDone(receipt) => {
            opened.stage = Stage::HalfDone(receipt);
            crate::ui::focus_when_shown(tx, AGAIN);
        }
        Answer::Done(_) => {
            opened.stage = Stage::Done;
            s.close_dialog(window);
            if same_link && let Some(persona) = persona {
                super::super::details::instructions_saved(s, window, &agent, persona);
            }
            crate::ui::focus_when_shown(tx, OPEN);
        }
    }
    true
}

fn assigned_persona(
    pending: &Pending,
    receipt: &Receipt,
) -> alfonso_core::wire::agent_details::Persona {
    let slot = receipt.slot();
    let loaded = &pending.ready.loaded;
    alfonso_core::wire::agent_details::Persona {
        id: slot.slug.local_name(),
        title: if loaded.copies() {
            loaded.copy_title(&pending.name)
        } else {
            loaded.title().into()
        },
        source: alfonso_core::wire::agent_details::PersonaSource::Local {
            digest: Some(slot.digest.as_str().into()),
        },
    }
}
