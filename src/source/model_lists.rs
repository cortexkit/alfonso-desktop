//! Which chats in sight are set to a model that can't be used any more, for the
//! model under their message box and the first line of the picker.
//!
//! What a chat's runner offers comes from Routing, by the request the model
//! picker makes when it opens. The app asks for it once on each connection when
//! a chat of this computer comes into sight, once more when the vault's list,
//! where the app holds it, gains or loses an entry, when the program becomes
//! usable or unusable, and once after a message or
//! a run that ended because of the model. Chats on one runner and harness share
//! a list. One request is out at a time, there is no timer, and a paired
//! computer is never asked.

use std::collections::{BTreeSet, HashMap, HashSet};

use alfonso_core::panes::model_gone::{self as rules, Gone, Listed, Seen};
use alfonso_core::sign_ins::last_entry;
use alfonso_core::wire::head_model::{self, Choices, Selection};
use alfonso_core::wire::outbox::SendState;
use alfonso_core::wire::quick_chat::QuickChatKey;
use alfonso_core::wire::transcript::ModelGone;
use alfonso_core::wire::{Op, call_options};

use super::Data;
use super::quick_sessions::area;
use crate::shown::Shown;
use crate::state::App;

/// The runner of a chat and, where it is known, the harness within it.
type On = (String, Option<String>);

/// A chat whose model the app looks after.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Whose {
    Fonso(String),
    Session(String),
}

/// A chat of this computer in sight, with what its model is judged by.
struct InSight {
    whose: Whose,
    on: On,
    model: Selection,
    /// The messages and runs that ended because of a model, each by a name of
    /// its own.
    ends: Vec<(String, ModelGone)>,
}

struct Read {
    choices: Choices,
    /// The number of the request it answers.
    number: u64,
}

#[derive(Default)]
pub(crate) struct Held {
    /// Why each chat in sight can't use its model; no entry while it can, or
    /// while nobody knows.
    gone: HashMap<Whose, Gone>,
    lists: HashMap<On, Read>,
    /// The lists asked for since something last said that they may differ.
    asked: HashSet<On>,
    out: Option<(On, u64)>,
    serial: u64,
    /// The connection the lists came over.
    link: Option<u64>,
    /// The vault's entries as the app last held them, by id and incarnation.
    entries: Option<BTreeSet<(String, String)>>,
    /// The number the next request had when each end was first seen.
    ends: HashMap<String, u64>,
    /// A picture set what it shows, which no poll may take back.
    pictured: bool,
    /// Stands in for Routing in a test, with each answer in place.
    #[cfg(test)]
    pub(crate) calls: Option<super::agent_dialogs::Calls>,
}

impl Held {
    fn learned(&mut self, on: On, choices: Choices, number: u64) {
        self.asked.insert(on.clone());
        self.lists.insert(on, Read { choices, number });
    }

    /// Takes the answer to request `number`. Returns whether it was the one
    /// waited for.
    fn answered(&mut self, on: On, number: u64, result: Result<Choices, String>) -> bool {
        // A connection that went took its requests along.
        if self.out.as_ref() != Some(&(on.clone(), number)) {
            return false;
        }
        self.out = None;
        // A switch can change while this read is in flight. Drop the old
        // answer without letting it mark the new list as already requested.
        if !self.asked.contains(&on) || self.lists.get(&on).is_some_and(|read| read.number > number)
        {
            return false;
        }
        match result {
            Ok(choices) => self.learned(on, choices, number),
            // The model shows as it did before; the picker says why no list
            // came when the person opens it.
            Err(why) => alfonso_core::log_line!("the models of {}: {why}", on.0),
        }
        true
    }

    /// Why the model of `chat` can't be used, by what is held now.
    fn judge(&self, s: &App, chat: &InSight) -> Option<Gone> {
        let read = self.lists.get(&chat.on);
        let end = chat
            .ends
            .iter()
            .filter(|(_, end)| end.is_about(&chat.model.provider, &chat.model.model))
            .max_by_key(|(name, _)| self.ends.get(name));
        let seen = end.and_then(|(name, _)| self.ends.get(name));
        rules::gone(
            &chat.model,
            Seen {
                listed: read.map(|read| Listed {
                    choices: &read.choices,
                    since_end: seen.is_none_or(|seen| read.number > *seen),
                }),
                vault: crate::panes::sign_ins::held_rows(s)
                    .map(|rows| last_entry::left(rows, &chat.model.provider)),
                end: end.map(|(_, end)| end.end),
            },
        )
    }
}

impl Data {
    /// Why the model of the Fonso `agent` can't be used, where that is known.
    pub(crate) fn model_gone(&self, agent: &str) -> Option<Gone> {
        self.model_lists.of(&Whose::Fonso(agent.to_owned()))
    }

    /// The same for a quick session.
    pub(crate) fn session_model_gone(&self, chat: &QuickChatKey) -> Option<Gone> {
        self.model_lists.of(&session(chat))
    }
}

impl Held {
    fn of(&self, whose: &Whose) -> Option<Gone> {
        self.gone.get(whose).copied()
    }
}

fn session(chat: &QuickChatKey) -> Whose {
    Whose::Session(format!("{chat:?}"))
}

/// A picker read the list of a runner on this computer. It counts as the
/// newest there is.
pub(crate) fn learned(data: &mut Data, runner: &str, harness: Option<&str>, choices: &Choices) {
    let held = Shown::quiet(&mut data.model_lists);
    held.serial += 1;
    let number = held.serial;
    let on = (runner.to_owned(), harness.map(str::to_owned));
    held.learned(on, choices.clone(), number);
}

/// Only Routing can tell us which models the program now offers. Leave the
/// current answer visible until that list arrives, just as on a vault change.
pub(super) fn program_changed(data: &mut Data, program: &str) {
    use alfonso_core::wire::harness_programs::{MODULE_ID, of_chat};
    Shown::quiet(&mut data.model_lists)
        .asked
        .retain(|(runner, harness)| {
            runner != MODULE_ID || harness.as_deref().and_then(of_chat) != Some(program)
        });
}

/// The person answered a request to let routing see withheld keys: the lists
/// that are empty because it couldn't see them are asked for again.
pub(super) fn keys_answered(data: &mut Data) {
    let held = Shown::quiet(&mut data.model_lists);
    let lists = &held.lists;
    held.asked
        .retain(|on| !matches!(lists.get(on), Some(read) if read.choices.withheld().is_some()));
}

/// The Fonso `agent` was just given `model`. A list that doesn't have it is
/// out of date then, and says nothing about it any more.
pub(crate) fn given(data: &mut Data, agent: &str, model: &Selection) {
    let Some(on) = data.details_of(agent).and_then(|details| {
        let (runner, _) = details.head.as_ref()?;
        Some((runner.clone(), details.runner_harness.clone()))
    }) else {
        return;
    };
    let held = Shown::quiet(&mut data.model_lists);
    let has = |read: &Read| {
        read.choices
            .models
            .iter()
            .any(|choice| choice.provider == model.provider && choice.model == model.model)
    };
    if held.lists.get(&on).is_some_and(|read| !has(read)) {
        held.lists.remove(&on);
    }
}

fn in_sight(s: &App) -> Vec<InSight> {
    let mut chats: Vec<InSight> = Vec::new();
    for (subject, key) in s.chats_in_sight() {
        let agent = subject.key();
        if chats
            .iter()
            .any(|chat| chat.whose == Whose::Fonso(agent.to_owned()))
            || s.data.elsewhere(agent)
        {
            continue;
        }
        let Some(details) = s.data.details_of(agent) else {
            continue;
        };
        let Some((runner, model)) = details.head.as_ref() else {
            continue;
        };
        let mut ends: Vec<(String, ModelGone)> = s
            .data
            .outbox
            .for_agent(agent)
            .filter_map(|sent| match &sent.state {
                SendState::ModelGone(gone) => Some((sent.id.clone(), gone.clone())),
                _ => None,
            })
            .collect();
        if let Some(now) = s.data.chat_now(&key)
            && let Some(run) = &now.last_run
            && let Some(gone) = run.error.as_ref().and_then(|error| error.model_gone())
        {
            ends.push((run.run_id.clone(), gone));
        }
        chats.push(InSight {
            whose: Whose::Fonso(agent.to_owned()),
            on: (runner.clone(), details.runner_harness.clone()),
            model: model.clone(),
            ends,
        });
    }
    for window in s.windows.ids() {
        let Some(visit) = area::visit(s, window) else {
            continue;
        };
        let chat = &visit.shown.chat;
        let here = super::stats_reads::quick_place(&s.data, chat)
            == Some(alfonso_core::panes::stats::reads::Place::Here);
        let (true, Some(known)) = (here, &visit.known) else {
            continue;
        };
        chats.push(InSight {
            whose: session(chat),
            on: (chat.runner().to_owned(), Some(chat.harness().to_owned())),
            model: known.model.clone(),
            ends: Vec::new(),
        });
    }
    chats
}

/// The number of the connection the lists are read over now; none while there
/// is none.
fn link(s: &App) -> Option<u64> {
    #[cfg(test)]
    if Shown::peek(&s.data.model_lists).calls.is_some() {
        return Some(0);
    }
    let live = Shown::peek(&s.live).as_ref()?;
    #[cfg(test)]
    if live.document_consumer().is_none() && live.here_conn().is_some() {
        return Some(0);
    }
    Some(live.document_consumer()?.current_epoch())
}

/// Asks for the list that is due, and works out what each chat in sight says of
/// its model, in the open pickers too. Returns whether any of it changed.
pub(crate) fn poll(s: &mut App) -> bool {
    if Shown::peek(&s.data.model_lists).pictured {
        return say_gone(s);
    }
    let chats = in_sight(s);
    let link = link(s);
    let entries = crate::panes::sign_ins::held_rows(s).map(|rows| {
        rows.iter()
            .map(|row| (row.id.clone(), row.incarnation.clone()))
            .collect::<BTreeSet<_>>()
    });
    let held = Shown::quiet(&mut s.data.model_lists);
    if held.link != link {
        held.link = link;
        held.lists.clear();
        held.asked.clear();
        held.out = None;
    }
    if let Some(entries) = entries
        && held.entries.as_ref() != Some(&entries)
    {
        // The first list the app holds says nothing new.
        if held.entries.replace(entries).is_some() {
            held.asked.clear();
        }
    }
    for chat in &chats {
        for (name, _) in &chat.ends {
            if !held.ends.contains_key(name) {
                held.ends.insert(name.clone(), held.serial);
                held.asked.remove(&chat.on);
            }
        }
    }
    let due = chats
        .iter()
        .map(|chat| &chat.on)
        .find(|on| !held.asked.contains(*on))
        .filter(|_| held.out.is_none() && link.is_some())
        .cloned();
    if let Some(on) = due {
        ask(s, on);
    }
    let held = Shown::peek(&s.data.model_lists);
    let gone: HashMap<Whose, Gone> = chats
        .iter()
        .filter_map(|chat| Some((chat.whose.clone(), held.judge(s, chat)?)))
        .collect();
    let mut changed = held.gone != gone;
    Shown::apply(&mut s.data.model_lists, |held| {
        let news = held.gone != gone;
        held.gone = gone;
        news
    });
    changed |= say_gone(s);
    changed
}

/// Has every open picker say what is known now. Returns whether one changed.
fn say_gone(s: &mut App) -> bool {
    s.windows.ids().into_iter().fold(false, |changed, window| {
        crate::dialog::model::say_gone(s, window) | changed
    })
}

/// The picker opens on the same list, so that it never shows a model as in use
/// that its first line says can't be used.
fn answered(data: &mut Data, on: On, number: u64, read: Result<Choices, String>) {
    let choices = read.as_ref().ok().cloned();
    let (runner, harness) = on.clone();
    if Shown::quiet(&mut data.model_lists).answered(on, number, read)
        && let Some(choices) = choices
    {
        Shown::quiet(&mut data.agent_dialogs)
            .known
            .remember(&runner, harness.as_deref(), choices);
    }
}

fn ask(s: &mut App, on: On) {
    let held = Shown::quiet(&mut s.data.model_lists);
    held.serial += 1;
    let number = held.serial;
    held.asked.insert(on.clone());
    held.out = Some((on.clone(), number));
    let (runner, harness) = on.clone();
    #[cfg(test)]
    if let Some(calls) = &mut held.calls {
        let read = super::agent_dialogs::ready(head_model::read_choices_using(
            &runner,
            harness.as_deref(),
            |params| std::future::ready(calls(Op::RoutingHeadChoices, params)),
        ));
        answered(&mut s.data, on, number, read);
        return;
    }
    let Some((conn, out, runtime)) = Shown::peek(&s.live).as_ref().and_then(|live| {
        let conn = live.here_conn()?;
        Some((conn, live.out.clone(), live.runtime.handle().clone()))
    }) else {
        held.out = None;
        return;
    };
    runtime.spawn(async move {
        let read = head_model::read_choices_using(&runner, harness.as_deref(), |params| {
            let conn = conn.clone();
            async move {
                conn.call(Op::RoutingHeadChoices, &params, call_options())
                    .await
            }
        })
        .await;
        out.change(move |data| {
            answered(data, on, number, read);
        });
    });
}

/// For a picture, whose window reads nothing: the chat of `agent` as it stands
/// once its model is known to be gone.
pub(crate) fn sample(s: &mut App, agent: &str, gone: Gone) {
    let held = &mut *s.data.model_lists;
    held.pictured = true;
    held.gone.insert(Whose::Fonso(agent.to_owned()), gone);
}
