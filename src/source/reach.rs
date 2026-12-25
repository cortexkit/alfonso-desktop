//! Which computer each Alfonso is read from.
//!
//! An Alfonso lives on one of the person's computers. Its chat, board,
//! details and context are read from the computer that holds it: this one,
//! or a paired one over that computer's link. Core keeps the rule
//! (`alfonso_core::wire::bindings`): an Alfonso is read through one binding
//! at a time, each with a number never used again. This module runs that
//! decision for the app, forgets what was read through a binding that was
//! replaced, and hands each per-Alfonso read its connection together with
//! the binding it was asked on, so its answer is dropped when it lands
//! after the binding changed.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use alfonso_core::live::Elsewhere;
use alfonso_core::live_context;
use alfonso_core::panes::details_dialog::shown_source::{Facts, ShownSource, shown_source};
use alfonso_core::panes::quick_sessions::OwnerKey;
use alfonso_core::wire::bindings::{BindingState, Computer, Decision, LinkAnswer};
use alfonso_core::wire::conn::{
    CancelWrite, Conn, PairedError, PairedFailure, PairedFuture, PairedLink, PairedStream, Write,
};
use alfonso_core::wire::context::SessionRef;
use alfonso_core::wire::quick_chat::QuickChatKey;
use alfonso_core::wire::transcript::Key;
use tokio::task::AbortHandle;

use super::{Data, Live};
use crate::shown::{Shown, ShownBy};

/// The computer a control was drawn for. A new link to the same computer
/// gets a new binding number, too: an old control cannot spend a new link.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum WritePlace {
    Here,
    Waiting(String),
    Paired { fingerprint: String, number: u64 },
}

impl WritePlace {
    /// A paired place stays current only on the link it was reviewed on.
    pub(super) fn link_current(&self, data: &Data) -> bool {
        match self {
            Self::Here => true,
            Self::Waiting(_) => false,
            Self::Paired {
                fingerprint,
                number,
            } => data.computer_bindings.is_current(fingerprint, *number),
        }
    }

    pub(crate) fn fingerprint(&self) -> Option<&str> {
        match self {
            Self::Paired { fingerprint, .. } => Some(fingerprint),
            _ => None,
        }
    }

    /// The computer, also one the app has no link to now: none for this one.
    pub(crate) fn computer(&self) -> Option<&str> {
        match self {
            Self::Here => None,
            Self::Waiting(fingerprint) | Self::Paired { fingerprint, .. } => Some(fingerprint),
        }
    }

    pub(crate) fn number(&self) -> Option<u64> {
        match self {
            Self::Paired { number, .. } => Some(*number),
            _ => None,
        }
    }

    pub(crate) fn operation(
        &self,
        key: Option<&Key>,
        mut operation: alfonso_core::gate::Operation,
    ) -> alfonso_core::gate::Operation {
        // Existing local operations already name their local target. Paired
        // operations must also distinguish identical sessions on two links.
        if !matches!(self, Self::Here) {
            let (harness, session) = key.map_or(("", ""), |(h, s)| (h.as_str(), s.as_str()));
            operation.target = format!("{:?}", (self, harness, session, &operation.target));
        }
        operation
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ChatAt {
    pub(crate) place: WritePlace,
    pub(crate) key: Option<Key>,
}

/// A session can keep its id when its runner changes. A click on Send
/// or a screen reader's confirmation of that send must not transfer to
/// the new runner, even when the words in the message box are the same.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct ChatDestination {
    pub(crate) at: ChatAt,
    binding: Option<u64>,
    runner: Option<String>,
}

impl ChatDestination {
    pub(crate) fn of(data: &Data, agent: &str) -> Self {
        let at = data.chat_at(agent);
        Self {
            runner: at.key.as_ref().and_then(|key| data.chat_runner(agent, key)),
            binding: data.binding_number(agent),
            at,
        }
    }
}

impl ChatAt {
    pub(crate) fn operation(
        &self,
        operation: alfonso_core::gate::Operation,
    ) -> alfonso_core::gate::Operation {
        self.place.operation(self.key.as_ref(), operation)
    }
}

/// The connection a per-Alfonso read goes through, and the Alfonso and
/// binding its answer must still belong to when it lands.
#[derive(Clone)]
pub(crate) struct Reached {
    pub(crate) conn: Conn,
    /// None for a chat no Alfonso is known to own, such as a run's step:
    /// it is read from this computer, as every chat was before.
    guard: Option<(String, u64)>,
}

impl Reached {
    /// Whether the read's answer may still be kept: its Alfonso is read
    /// through the same binding as when the read was asked.
    pub(crate) fn current(&self, data: &Data) -> bool {
        self.guard
            .as_ref()
            .is_none_or(|(agent, number)| ShownBy::peek(&data.bindings).is_current(agent, *number))
    }

    /// The Alfonso the read is made for, when one is known.
    pub(crate) fn agent(&self) -> Option<&str> {
        self.guard.as_ref().map(|(agent, _)| agent.as_str())
    }
}

/// The link a quick session's chat is read and written over: the one the
/// Sessions list proved for the computer that owns the chat, while that
/// computer is ready for quick-session interactions. Never this computer's
/// connection for want of another: a chat without its owner's link is away.
#[derive(Clone)]
pub(crate) struct QuickReached {
    pub(crate) conn: Conn,
    owner: OwnerKey,
    generation: u64,
}

impl QuickReached {
    /// Whether an answer read over this route may still be kept: the
    /// owner's link is the very one the read went out on.
    pub(crate) fn current(&self, data: &Data) -> bool {
        data.quick_sessions
            .binding(&self.owner)
            .is_some_and(|binding| {
                binding.generation == self.generation
                    && super::quick_sessions::readiness::exact_transport(&binding.conn, &self.conn)
            })
    }

    /// Whether `other` goes over the same link to the same computer.
    pub(crate) fn same_route(&self, other: &Self) -> bool {
        self.owner == other.owner
            && self.generation == other.generation
            && super::quick_sessions::readiness::exact_transport(&self.conn, &other.conn)
    }
}

/// The route to `chat`, a quick session's chat, or `None` when it is away:
/// its owner has no link proven for it, or isn't ready for quick-session
/// interactions over that link. A chat no Alfonso owns is read from this
/// computer by [`Live::reach_chat`]; a quick session's chat never is.
pub(crate) fn reach_quick_chat(s: &crate::state::App, chat: &QuickChatKey) -> Option<QuickReached> {
    let owner = OwnerKey::new(chat.computer());
    let ready = super::quick_sessions::readiness::ready_for(s, &owner)?;
    Some(QuickReached {
        conn: ready.binding.conn.clone(),
        generation: ready.binding.generation,
        owner,
    })
}

/// Where a Fonso is read from when it is not this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Away {
    /// A paired computer holds the Alfonso and its link has not answered:
    /// nothing about the Alfonso is read anywhere meanwhile.
    Waiting,
    /// Read through a paired computer's link.
    Paired,
}

/// The app's bookkeeping of bindings, which no draw reads.
#[derive(Default)]
pub(crate) struct Reach {
    /// The Alfonsos a binding was decided for, so each is decided again
    /// when what it depends on changes.
    decided: HashSet<String>,
    /// The tasks started for each Alfonso, closed when its binding is
    /// replaced: a watch on the old computer must not stay open.
    tasks: HashMap<String, Vec<AbortHandle>>,
    writes: HashMap<String, Vec<std::sync::Weak<CancelWrite>>>,
    /// Which Alfonso each held chat belongs to, worked out again when what
    /// it depends on changed.
    chats: HashMap<Key, String>,
    /// The versions of what the decisions and the chats' owners depend on,
    /// when they were last worked out.
    seen: Option<[u64; 6]>,
    /// How many times the poll decided every Alfonso, and worked out every
    /// chat's owner.
    #[cfg(test)]
    pub(crate) decide_runs: usize,
    #[cfg(test)]
    pub(crate) attribute_runs: usize,
}

/// The inventory can repeat the fingerprint when the owner hasn't named a
/// device. It is not a name to show or use to confirm a choice.
pub(crate) fn shown_computer_name<'a>(name: Option<&'a str>, fingerprint: &str) -> Option<&'a str> {
    name.filter(|name| !name.trim().is_empty() && name.trim() != fingerprint.trim())
}

impl Data {
    /// Whether this message went to the computer whose chat the app now
    /// reads for its Alfonso: only that chat can show the message arrived
    /// and end its sending state.
    pub(crate) fn sent_computer(&self, sent: &alfonso_core::wire::outbox::Sent) -> bool {
        let place = self.write_place(&sent.agent);
        !matches!(place, WritePlace::Waiting(_)) && place.fingerprint() == sent.computer.as_deref()
    }

    pub(crate) fn write_place(&self, agent: &str) -> WritePlace {
        match ShownBy::of(&self.bindings, agent).binding(agent) {
            BindingState::Waiting { fingerprint } => WritePlace::Waiting(fingerprint.clone()),
            BindingState::Bound(binding) => match &binding.computer {
                Computer::Here => WritePlace::Here,
                Computer::Paired { fingerprint, .. } => WritePlace::Paired {
                    fingerprint: fingerprint.clone(),
                    number: binding.number,
                },
            },
            BindingState::Undecided => WritePlace::Here,
        }
    }

    pub(crate) fn chat_at(&self, agent: &str) -> ChatAt {
        ChatAt {
            place: self.write_place(agent),
            key: self.chat_of(agent),
        }
    }

    pub(crate) fn waiting_to_write(&self, agent: &str) -> bool {
        self.away(agent) == Some(Away::Waiting)
    }

    pub(crate) fn chat_agent(&self, key: &Key) -> Option<&str> {
        self.reach.chats.get(key).map(String::as_str)
    }

    /// Where the Alfonso is read from, when that is not this computer.
    pub(crate) fn away(&self, agent: &str) -> Option<Away> {
        match ShownBy::of(&self.bindings, agent).binding(agent) {
            BindingState::Undecided => None,
            BindingState::Waiting { .. } => Some(Away::Waiting),
            BindingState::Bound(binding) => match &binding.computer {
                Computer::Here => None,
                Computer::Paired { .. } => Some(Away::Paired),
            },
        }
    }

    /// The number of the binding the Alfonso is read through now; none
    /// while it waits for a paired computer's link or isn't decided yet.
    pub(crate) fn binding_number(&self, agent: &str) -> Option<u64> {
        match ShownBy::of(&self.bindings, agent).binding(agent) {
            BindingState::Bound(binding) => Some(binding.number),
            BindingState::Waiting { .. } | BindingState::Undecided => None,
        }
    }

    pub(crate) fn paired_computer_name(&self, fingerprint: &str) -> Option<&str> {
        let name = self
            .computers
            .inventory
            .as_ref()?
            .devices
            .iter()
            .find(|device| device.fingerprint == fingerprint)
            .and_then(|device| device.name.as_deref());
        shown_computer_name(name, fingerprint)
    }

    pub(crate) fn display_paired_name(&self, fingerprint: &str) -> Option<&str> {
        let paired_name = self.paired_computer_name(fingerprint)?;
        let name = self
            .computers
            .read
            .as_ref()
            .and_then(|read| read.as_ref().ok())
            .and_then(|list| {
                list.devices
                    .iter()
                    .find(|row| row.fingerprint == fingerprint)
            })
            .and_then(|row| shown_computer_name(Some(&row.name), fingerprint))
            .unwrap_or(paired_name);
        Some(self.display_computer_name(name))
    }

    pub(crate) fn display_computer_name<'a>(&self, name: &'a str) -> &'a str {
        alfonso_core::panes::computers::names::shown(&self.computers, name)
    }

    pub(crate) fn display_this_name(&self) -> Option<&str> {
        let name = self.this_computer.as_deref()?;
        let account_name = self
            .computers
            .inventory
            .as_ref()
            .and_then(|inventory| inventory.name.as_deref());
        Some(if account_name == Some(name) {
            self.display_computer_name(name)
        } else {
            name
        })
    }

    /// The name of the computer that serves the Alfonso's chat, when it is
    /// known: this one, or with `computer`, the paired one with that
    /// fingerprint.
    pub(crate) fn serving_name(&self, agent: &str, computer: Option<&str>) -> Option<&str> {
        let Some(fingerprint) = computer else {
            return self.display_this_name();
        };
        self.display_paired_name(fingerprint).or_else(|| {
            (self.read_from(agent) == Some(fingerprint))
                .then(|| self.holder_name(agent))
                .flatten()
                .and_then(|name| shown_computer_name(Some(name), fingerprint))
        })
    }

    /// What a line in the Alfonso's chat calls the computer that serves it.
    pub(crate) fn serving_label(&self, agent: &str) -> &str {
        let computer = self.read_from(agent);
        alfonso_core::wire::transcript::computer_label(
            self.serving_name(agent, computer),
            computer.is_some(),
        )
    }

    /// The fingerprint of the paired computer the Alfonso's chat is read
    /// from, also while the app waits for its link; none for this one.
    pub(super) fn read_from(&self, agent: &str) -> Option<&str> {
        match ShownBy::of(&self.bindings, agent).binding(agent) {
            BindingState::Waiting { fingerprint } => Some(fingerprint),
            BindingState::Bound(binding) => match &binding.computer {
                Computer::Here => None,
                Computer::Paired { fingerprint, .. } => Some(fingerprint),
            },
            BindingState::Undecided => None,
        }
    }

    pub(crate) fn holder_name(&self, agent: &str) -> Option<&str> {
        self.place_of(agent)?
            .holder_name
            .as_deref()
            .filter(|name| !name.trim().is_empty())
    }

    /// Whether nothing about the Alfonso may be sent to this computer: it
    /// is read from a paired computer, or waits for that computer's link.
    pub(crate) fn elsewhere(&self, agent: &str) -> bool {
        self.away(agent).is_some()
    }

    /// Stops a write made for `agent` that hasn't been sent when the
    /// Alfonso's binding is replaced.
    pub(crate) fn cancel_on_rebind(&mut self, agent: &str, cancel: &Arc<CancelWrite>) {
        let writes = self.reach.writes.entry(agent.to_owned()).or_default();
        writes.retain(|write| write.strong_count() > 0);
        writes.push(Arc::downgrade(cancel));
    }

    /// Where the details show the Alfonso from, by the one rule paired
    /// actions share: an Alfonso whose place is on another computer is
    /// never this computer's, even while no connection to that computer
    /// matches it.
    pub(crate) fn shown_source(&self, agent: &str) -> ShownSource {
        let place = self.place_of(agent);
        let holder = self.links.holder(place);
        shown_source(&Facts {
            place,
            holder: holder.as_deref(),
            binding: ShownBy::of(&self.bindings, agent).binding(agent),
            pairing_id: &|fingerprint| {
                self.approval_keys
                    .pairing_id(fingerprint)
                    .map(str::to_owned)
            },
            computer_name: &|fingerprint| self.paired_computer_name(fingerprint).map(str::to_owned),
        })
    }

    /// Whether the chat belongs to an Alfonso read from another computer.
    pub(crate) fn chat_elsewhere(&self, key: &Key) -> bool {
        self.reach
            .chats
            .get(key)
            .is_some_and(|agent| self.elsewhere(agent))
    }

    /// The Alfonsos read from another computer, or waiting for its link,
    /// each with the home session and the step feed its model steps are
    /// joined from there. This computer's step feed is joined to none of
    /// them.
    pub(crate) fn read_elsewhere(&self) -> HashMap<String, Elsewhere<'_>> {
        let bindings = ShownBy::peek(&self.bindings);
        self.reach
            .decided
            .iter()
            .filter_map(|agent| {
                let there = match bindings.binding(agent) {
                    BindingState::Waiting { .. } => Elsewhere::default(),
                    BindingState::Bound(binding) => match &binding.computer {
                        Computer::Here => return None,
                        Computer::Paired { fingerprint, link } => Elsewhere {
                            home: self.sessions.head_of(agent),
                            steps: self.remote_steps.of(fingerprint, link),
                        },
                    },
                    BindingState::Undecided => return None,
                };
                Some((agent.clone(), there))
            })
            .collect()
    }

    /// How many times the poll decided every Alfonso, and worked out every
    /// chat's owner, since the last call.
    #[cfg(test)]
    pub(crate) fn take_rebind_runs(&mut self) -> (usize, usize) {
        (
            std::mem::take(&mut self.reach.decide_runs),
            std::mem::take(&mut self.reach.attribute_runs),
        )
    }

    /// Decides the Alfonso's binding now, as the window's poll does.
    #[cfg(test)]
    pub(crate) fn decide_for_test(&mut self, agent: &str) {
        self.decide(agent);
        self.attribute_chats();
    }

    /// Send is drawn for one binding number. Even the first local binding
    /// or a new link to the same computer changes which press can send.
    fn decide(&mut self, agent: &str) -> Decision {
        let Data {
            bindings,
            places,
            links,
            reach,
            ..
        } = self;
        if !reach.decided.contains(agent) {
            reach.decided.insert(agent.to_owned());
        }
        let holder = links.holder(ShownBy::peek(places).by_agent.get(agent));
        let mut decision = Decision::Unchanged;
        ShownBy::apply_key(bindings, agent, |held| {
            decision = held.resolve(agent, holder.as_deref(), |fingerprint| {
                links.link_for(fingerprint)
            });
            decision != Decision::Unchanged
        });
        decision
    }

    /// Decides every known Alfonso again. Returns those whose earlier
    /// binding was replaced: what was read through it must be forgotten.
    /// An Alfonso decided for the first time, or one that was waiting, had
    /// nothing read for it yet.
    fn rebind(&mut self) -> Vec<String> {
        #[cfg(test)]
        {
            self.reach.decide_runs += 1;
        }
        let mut agents: Vec<String> = self
            .residences
            .rows
            .keys()
            .chain(self.places.by_agent.keys())
            .chain(self.reach.decided.iter())
            .cloned()
            .collect();
        agents.sort_unstable();
        agents.dedup();
        agents
            .into_iter()
            .filter(|agent| matches!(self.decide(agent), Decision::Replaced { old: Some(_), .. }))
            .collect()
    }

    /// The chats the app may hold for the Alfonso: its home, every session
    /// Entorhinal's watch lists for it, and every worker its details name.
    fn chats_of(&self, agent: &str) -> HashSet<Key> {
        let mut keys =
            live_context::sessions_of(agent, &self.residences, &self.sessions, &self.details);
        keys.extend(self.chat_of(agent));
        keys
    }

    /// Works out which Alfonso each chat the app may hold belongs to.
    fn attribute_chats(&mut self) {
        #[cfg(test)]
        {
            self.reach.attribute_runs += 1;
        }
        let mut chats = HashMap::new();
        for agent in self.residences.rows.keys().chain(self.reach.decided.iter()) {
            for key in self.chats_of(agent) {
                chats.entry(key).or_insert_with(|| agent.clone());
            }
        }
        self.reach.chats = chats;
    }

    /// Forgets everything kept for the Alfonso: what belongs to it by its
    /// id, and everything kept for any of its chats. Every keyed cell writes
    /// the keys it drops, so a pane drawn from them is built again, and a
    /// cell read across Alfonsos is written only when it held something of
    /// this one. Returns the chats forgotten.
    pub(crate) fn forget_alfonso(&mut self, agent: &str) -> HashSet<Key> {
        let mut keys = self.chats_of(agent);
        // Its reads were stopped for every chat last known as its own, which
        // may include one it has left since.
        keys.extend(
            self.reach
                .chats
                .iter()
                .filter(|(_, owner)| *owner == agent)
                .map(|(key, _)| key.clone()),
        );
        let refs: HashSet<SessionRef> = keys
            .iter()
            .filter_map(|key| self.runners.context_ref(key.clone()))
            .collect();
        let ids: HashSet<String> = keys.iter().map(|key| key.1.clone()).collect();
        let gone = |session: &SessionRef| ids.contains(&session.session);

        ShownBy::quiet(&mut self.boards).forget_agent(agent);
        ShownBy::forget(&mut self.boards, agent);
        ShownBy::quiet(&mut self.details).forget_agent(agent);
        ShownBy::forget(&mut self.details, agent);
        // What it is made of and its move to another harness were read and
        // watched through the replaced binding; their watches closed with
        // it, and the next poll that wants them starts on the new one.
        if Shown::peek(&self.configurations).holds(agent) {
            Shown::apply(&mut self.configurations, |held| held.forget(agent));
        }
        if Shown::peek(&self.moves).follows(agent) {
            Shown::apply(&mut self.moves, |moves| {
                moves.forget(agent);
                true
            });
        }
        // The binding already invalidates this Alfonso's readers. Clearing
        // the old rows need not also rebuild every context pane.
        ShownBy::quiet(&mut self.sessions).forget_agent(agent);
        // Its stored steps were read from the computer it left; a read still
        // on its way from there was closed with its binding.
        if self.stored_steps.of_agent(agent) {
            Shown::apply(&mut self.stored_steps, |history| {
                history.retain(|held, _, _| held != agent)
            });
        }

        for key in &keys {
            if self
                .commands
                .all
                .subjects
                .iter()
                .any(|subject| subject.chat == *key)
            {
                self.commands.all.forget_chat(key);
            }
            ShownBy::quiet(&mut self.transcripts).forget(key);
            ShownBy::forget(&mut self.transcripts, key);
            self.call_cache.forget(key);
            self.call_words.forget(key);
            if self.work_facts.holds(key) {
                self.work_facts.forget(key);
            }
            if self.ask_calls.holds(key) {
                self.ask_calls.forget_chat(key);
            }
            if self.attachment_details.holds(key) {
                self.attachment_details.forget(key);
            }
            if self.exact_steps.holds(key) {
                self.exact_steps.forget(key);
            }
            if self.stops.contains_key(key) {
                self.stops.remove(key);
            }
            Shown::quiet(&mut self.runners).forget(key);
            if self
                .call_context
                .as_ref()
                .is_some_and(|(held, _)| held == key)
            {
                *self.call_context = None;
            }
            if self.chat_file_sessions.contains(key) {
                self.chat_file_sessions.remove(key);
            }
            if self.facts_due.contains(key) {
                self.facts_due.retain(|due| due != key);
            }
        }

        if self.breakdowns.sessions().any(gone) {
            ShownBy::quiet(&mut self.breakdowns).keep(|session| !gone(session));
        }
        ShownBy::forget_removed(&mut self.breakdowns, |session, _| gone(session));
        if self.metas.sessions().any(gone) {
            ShownBy::quiet(&mut self.metas).keep(|session| !gone(session));
        }
        ShownBy::forget_removed(&mut self.metas, |session, _| gone(session));
        if self.summarizers.sessions().any(gone) {
            ShownBy::quiet(&mut self.summarizers).keep(|session| !gone(session));
        }
        ShownBy::forget_removed(&mut self.summarizers, |session, _| gone(session));
        if self.cache_why.holds(gone) {
            self.cache_why.forget(gone);
        }
        if self.work_breakdowns.sessions().any(gone) {
            self.work_breakdowns.keep(|session| !gone(session));
        }
        if self.map_overlays.sessions().any(gone) {
            self.map_overlays.keep(|session| !gone(session));
        }
        for session in &refs {
            ShownBy::apply_key(&mut self.map_states, session, |states| {
                let held = states.held(session);
                states.forget(session);
                held
            });
        }
        self.map_revisions.retain(|session, _| !gone(session));
        keys
    }
}

/// The link a picture reads an Alfonso through: a scene has no
/// connection, and this one answers nothing.
struct SceneLink;

/// A link for a picture, which answers nothing: a scene has no connection.
pub(crate) fn scene_link() -> Arc<dyn PairedLink> {
    Arc::new(SceneLink)
}

impl PairedLink for SceneLink {
    fn call(
        &self,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        Box::pin(async { Err(PairedError::Failed(PairedFailure::CannotBeReached)) })
    }

    fn watch(
        &self,
        _: &'static str,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        Box::pin(async { Err(PairedError::Failed(PairedFailure::CannotBeReached)) })
    }
}

impl Data {
    /// For a picture: the Alfonso held on a paired computer called `name`,
    /// read from there with `home` its session there when `read`, or
    /// waiting for that computer's link. A scene has no connection, so
    /// nothing is read or sent either way.
    pub(crate) fn scene_away(&mut self, agent: &str, name: &str, read: bool, home: &Key) {
        let place = alfonso_core::model::Place {
            agent_id: agent.to_owned(),
            status: "held_elsewhere".into(),
            holder_name: Some(name.to_owned()),
            holder_box: Some("5ce5ce5ce5ce5ce5ce5ce5ce5ce5ce00".into()),
            archive_id: None,
            archived_on: None,
            archived_on_name: None,
            stale: false,
            moving: None,
        };
        self.places.by_agent.insert(agent.to_owned(), place);
        self.reach.decided.insert(agent.to_owned());
        self.bindings.resolve(agent, Some("scene-computer"), |_| {
            if read {
                LinkAnswer::Ready(Arc::new(SceneLink))
            } else {
                LinkAnswer::NotYet
            }
        });
        if read {
            self.scene_head(agent, home);
        }
        self.attribute_chats();
    }
}

impl Live {
    pub(crate) fn write_to(&self, data: &mut Data, agent: &str) -> Option<Write> {
        self.write_to_cancelled_by(data, agent, &Arc::default())
    }

    /// The same, stopped by `cancel`, which the caller may also hand to
    /// whatever else can stop the write before it is sent. A replaced
    /// binding stops it too.
    pub(crate) fn write_to_cancelled_by(
        &self,
        data: &mut Data,
        agent: &str,
        cancel: &Arc<CancelWrite>,
    ) -> Option<Write> {
        if matches!(
            ShownBy::peek(&data.bindings).binding(agent),
            BindingState::Undecided
        ) {
            data.decide(agent);
            // Before the first decision a control can only have shown the
            // local destination. A newly discovered holder needs a new press.
            if data.write_place(agent) != WritePlace::Here {
                return None;
            }
        }
        let conn = match ShownBy::peek(&data.bindings).binding(agent) {
            BindingState::Waiting { .. } => return None,
            BindingState::Bound(binding) => match &binding.computer {
                Computer::Here => self.here_conn()?,
                Computer::Paired { fingerprint, link } => Conn::Paired {
                    fingerprint: fingerprint.clone(),
                    link: link.clone(),
                    name: data
                        .holder_name(agent)
                        .or_else(|| data.paired_computer_name(fingerprint))
                        .map(str::to_owned),
                },
            },
            BindingState::Undecided => self.here_conn()?,
        };
        data.cancel_on_rebind(agent, cancel);
        Some(Write::new(conn, cancel.clone()))
    }

    /// This computer's connection, once Subconscious has answered. A test
    /// may stand a recorder in for it.
    pub(crate) fn here_conn(&self) -> Option<Conn> {
        #[cfg(test)]
        if let Some(conn) = self.here_for_test.get() {
            return Some(conn.clone());
        }
        self.consumer.get().cloned().map(Conn::Here)
    }

    /// The connection to read the Alfonso through, or `None` while there is
    /// no connection or its paired computer's link has not answered.
    pub(crate) fn reach(&self, data: &mut Data, agent: &str) -> Option<Reached> {
        let here = self.here_conn()?;
        if matches!(
            ShownBy::peek(&data.bindings).binding(agent),
            BindingState::Undecided
        ) {
            data.decide(agent);
            // Its chats are read under its binding from the first read on,
            // without waiting for the next poll to work out every owner.
            for key in data.chats_of(agent) {
                data.reach
                    .chats
                    .entry(key)
                    .or_insert_with(|| agent.to_owned());
            }
        }
        match ShownBy::peek(&data.bindings).binding(agent) {
            BindingState::Bound(binding) => Some(Reached {
                conn: binding.connection(
                    &here,
                    data.holder_name(agent).or_else(|| match &binding.computer {
                        Computer::Paired { fingerprint, .. } => {
                            data.paired_computer_name(fingerprint)
                        }
                        Computer::Here => None,
                    }),
                ),
                guard: Some((agent.to_owned(), binding.number)),
            }),
            BindingState::Waiting { .. } | BindingState::Undecided => None,
        }
    }

    /// The connection to read a chat through: its Alfonso's, or this
    /// computer for a chat that belongs to no Alfonso the app knows.
    pub(crate) fn reach_chat(&self, data: &mut Data, key: &Key) -> Option<Reached> {
        match data.reach.chats.get(key).cloned() {
            Some(agent) => self.reach(data, &agent),
            None => Some(Reached {
                conn: self.here_conn()?,
                guard: None,
            }),
        }
    }

    /// Runs a read or watch started for `reached`'s Alfonso, so that a
    /// replaced binding closes it.
    pub(crate) fn spawn_reached(
        &self,
        data: &mut Data,
        reached: &Reached,
        task: impl std::future::Future<Output = ()> + Send + 'static,
    ) -> AbortHandle {
        let handle = self.runtime.spawn(task).abort_handle();
        self.close_with(data, reached, handle.clone());
        handle
    }

    /// Closes `task`, started some other way for `reached`'s Alfonso, with
    /// that Alfonso's other reads.
    pub(crate) fn close_with(&self, data: &mut Data, reached: &Reached, task: AbortHandle) {
        if let Some(agent) = reached.agent() {
            let tasks = data.reach.tasks.entry(agent.to_owned()).or_default();
            tasks.retain(|task| !task.is_finished());
            tasks.push(task);
        }
    }

    /// Decides every Alfonso's binding again when what the decisions
    /// depend on changed; for each one replaced, closes its reads and
    /// watches and forgets what they brought. The next reads open on the
    /// new binding. Returns whether anything was forgotten.
    ///
    /// With no account that can give links, each Alfonso's binding is
    /// decided when first read. While an account is opening, track which
    /// Alfonso owns each chat so an in-flight read can be dropped if the
    /// chat moves to a paired computer. The last pass after losing the
    /// account puts remote bindings back on this computer.
    pub(crate) fn rebind(&mut self, data: &mut Data) -> bool {
        let can_link = data.links.can_link();
        if !can_link && data.reach.seen.is_none() {
            return false;
        }
        if data.reach.seen == Some(data.rebind_inputs()) {
            return false;
        }
        let changed = self.rebind_now(data);
        if !can_link {
            data.reach.seen = None;
        }
        changed
    }

    /// The work of [`Self::rebind`], whatever changed.
    pub(crate) fn rebind_now(&mut self, data: &mut Data) -> bool {
        let replaced = data.rebind();
        for agent in &replaced {
            for write in data.reach.writes.remove(agent).unwrap_or_default() {
                if let Some(write) = write.upgrade() {
                    write.cancel();
                }
            }
            for task in data.reach.tasks.remove(agent).unwrap_or_default() {
                task.abort();
            }
            for key in data.forget_alfonso(agent) {
                self.followed.remove(&key);
            }
        }
        // A thumbnail is held by its digest, for every chat, so no Alfonso's
        // forgetting reaches it. But a read that was under way for a replaced
        // binding was just closed, and its digest would wait for an answer
        // that never comes. Unanswered reads are asked again when in sight.
        if !replaced.is_empty() {
            Shown::apply(&mut data.chat_thumbs, |thumbs| thumbs.drop_unanswered());
        }
        data.attribute_chats();
        // After the forgetting above, whose own writes are no reason to
        // decide again.
        data.reach.seen = Some(data.rebind_inputs());
        !replaced.is_empty()
    }
}

impl Data {
    /// The write versions of everything a decision or a chat's owner is
    /// worked out from: the places, the fleet rows, Entorhinal's sessions,
    /// the details, the bindings and the account's links. Each store
    /// raises its version on every write a reader could see.
    fn rebind_inputs(&self) -> [u64; 6] {
        [
            ShownBy::version(&self.places),
            ShownBy::version(&self.residences),
            ShownBy::version(&self.sessions),
            ShownBy::version(&self.details),
            ShownBy::version(&self.bindings),
            self.links.revision(),
        ]
    }
}

#[cfg(test)]
mod cut_off_reads;
#[cfg(test)]
pub(crate) mod fake;
#[cfg(test)]
pub(crate) mod tests;
