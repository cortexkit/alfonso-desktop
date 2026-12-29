//! Which computer each Alfonso is read from.
//!
//! An Alfonso lives on one of the person's computers. Its chat, board,
//! details and context are read from the computer that holds it: this one,
//! or a paired one over that computer's link. Core keeps the rule
//! (`alfonso_core::wire::bindings`): an Alfonso is read through one binding
//! at a time, each with a number never used again. This module runs that
//! decision for the app, forgets what was read from a computer the Alfonso
//! left, and hands each per-Alfonso read its connection together with
//! the binding it was asked on, so its answer is dropped when it lands
//! after the binding changed.
//!
//! A computer whose link is lost and found again is still the same computer.
//! What was read of its Alfonsos stays while there is no link, and is read
//! again over the next one. Nothing can be sent there meanwhile, and nothing
//! drawn for the old link counts for the new one: those rest on the binding's
//! number.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use alfonso_core::computer_labels::{Called, Machines, Names, shown, usable};
use alfonso_core::live::Elsewhere;
use alfonso_core::live_context;
use alfonso_core::panes::details_dialog::shown_source::{Facts, ShownSource, shown_source};
use alfonso_core::panes::quick_sessions::OwnerKey;
use alfonso_core::wire::bindings::{Binding, BindingState, Computer, Decision, LinkAnswer};
use alfonso_core::wire::conn::{
    CancelWrite, Conn, PairedError, PairedFailure, PairedFuture, PairedLink, PairedStream, Write,
};
use alfonso_core::wire::context::SessionRef;
use alfonso_core::wire::quick_chat::{QuickChatKey, listed_session};
use alfonso_core::wire::transcript::{Key, Naming, computer_within};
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
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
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
    /// The way to a quick session's chat, which has no Fonso either and is
    /// never read from this computer for want of another.
    quick: Option<Box<QuickWay>>,
}

/// A read of a quick session's chat goes over the link of the computer that
/// has the session, and counts while the claim it went out under stands: from
/// when a window shows the session, listed as the only one with its id there,
/// until it no longer is, or no window shows it.
#[derive(Clone)]
struct QuickWay {
    chat: QuickChatKey,
    claim: u64,
    link: QuickReached,
}

impl Reached {
    /// The way to a quick session's chat.
    pub(crate) fn quick(chat: QuickChatKey, claim: u64, link: QuickReached) -> Self {
        Self {
            conn: link.conn.clone(),
            guard: None,
            quick: Some(Box::new(QuickWay { chat, claim, link })),
        }
    }

    /// Whether the read's answer may still be kept: its Alfonso is read
    /// through the same binding as when the read was asked, or its quick
    /// session is still shown and proved over the same link.
    pub(crate) fn current(&self, data: &Data) -> bool {
        let bound = self
            .guard
            .as_ref()
            .is_none_or(|(agent, number)| ShownBy::peek(&data.bindings).is_current(agent, *number));
        bound
            && self.quick.as_ref().is_none_or(|way| {
                let chats = &data.quick_sessions.chats;
                way.link.current(data) && chats.claims(&way.chat, way.claim)
            })
    }

    /// Whether a read over `other` goes to the same chat on the same link.
    pub(crate) fn same_way(&self, other: &Self) -> bool {
        let quick = match (&self.quick, &other.quick) {
            (Some(one), Some(other)) => {
                (&one.chat, one.claim) == (&other.chat, other.claim)
                    && one.link.same_route(&other.link)
            }
            (one, other) => one.is_none() && other.is_none(),
        };
        quick && self.agent() == other.agent()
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
    pub(crate) fn model_scope(&self) -> String {
        format!(
            "{:?}",
            (
                self.owner.as_str(),
                self.generation,
                self.conn.paired_fingerprint()
            )
        )
    }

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

/// The link that the list of a quick session's chat is read over, and the claim
/// it is read under. What was asked for before the session's proof went doesn't
/// count once the proof is back, also over the same link.
#[derive(Clone)]
pub(crate) struct QuickLink {
    pub(crate) reached: QuickReached,
    claim: u64,
}

impl QuickLink {
    /// Whether what was asked for over `other` still counts.
    pub(crate) fn goes_on(&self, other: &Self) -> bool {
        self.claim == other.claim && self.reached.same_route(&other.reached)
    }
}

/// The link of `chat`, a quick session's chat: none as well while the session
/// isn't proved, so nothing is read of it then.
pub(crate) fn quick_chat_link(s: &crate::state::App, chat: &QuickChatKey) -> Option<QuickLink> {
    let chats = &s.data.quick_sessions.chats;
    let way = chats.way_to(chat)?.quick?;
    Some(QuickLink {
        reached: way.link,
        claim: chats.claim(chat),
    })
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
    /// A paired computer holds the Alfonso and has no link now: nothing about
    /// the Alfonso is read anywhere meanwhile. What was read there before
    /// stays.
    Waiting,
    /// Read through a paired computer's link.
    Paired,
}

/// What a new decision about an Alfonso's binding means for what was read
/// of it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Rebound {
    /// The computer it is read from has no link now.
    Lost(String),
    /// It is read from the same computer over another link.
    Relinked(String),
    /// It is read from another computer.
    Moved(String),
}

/// The app's bookkeeping of bindings, which no draw reads.
#[derive(Default)]
pub(crate) struct Reach {
    /// The Alfonsos a binding was decided for, so each is decided again
    /// when what it depends on changes.
    decided: HashSet<String>,
    /// The paired computer each Alfonso was read from when its link was
    /// lost, while there is no other: what was read of the Alfonso is still
    /// held.
    unreached: HashMap<String, String>,
    /// The tasks started for each Alfonso, closed when its binding is
    /// replaced: a watch on the old computer must not stay open.
    tasks: HashMap<String, Vec<AbortHandle>>,
    writes: HashMap<String, Vec<std::sync::Weak<CancelWrite>>>,
    /// Which Alfonso each held chat belongs to, worked out again when what
    /// it depends on changed.
    chats: HashMap<Key, String>,
    /// Which Alfonso each chat belongs to that was read from another
    /// computer. It is kept when the way to that computer closes, which
    /// forgets the Alfonso's sessions: what is still open of such a chat
    /// must not count as this computer's then.
    remote_chats: HashMap<Key, String>,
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

    /// What every computer Connected Devices knows is called. A pane that
    /// reads it is drawn again when a name changes, and not when anything
    /// else in the list does.
    pub(crate) fn computer_names(&self) -> &Names {
        let _: &Names = &self.computer_names;
        Shown::peek(&self.computers).names()
    }

    /// Mark only the panes that read computer names, and only when a name changed.
    pub(crate) fn follow_computer_names(&mut self) -> bool {
        let now = Shown::peek(&self.computers).names();
        if now == Shown::peek(&self.computer_names) {
            return false;
        }
        *self.computer_names = now.clone();
        true
    }

    /// Which state of the names a list kept between frames was drawn from.
    /// Its rows are built later than its pane, so asking counts as reading.
    pub(crate) fn computer_names_stamp(&self) -> (u64, u64) {
        let _: &Names = &self.computer_names;
        Shown::stamp(&self.computer_names)
    }

    /// What the computer with this fingerprint is called on every page; none
    /// where Connected Devices has no name for it.
    pub(crate) fn computer_label(&self, fingerprint: &str) -> Option<&str> {
        self.computer_names().label(fingerprint)
    }

    /// What this computer is called: as Connected Devices names it, or by the
    /// name Agents and Projects has for it until then.
    pub(crate) fn this_label(&self) -> Option<&str> {
        self.computer_names()
            .here()
            .map(Called::label)
            .or_else(|| usable(self.this_computer.as_deref(), "").map(shown))
    }

    /// The same names for a module that knows a computer by its machine id.
    pub fn machines(&self) -> Machines<'_> {
        self.machines_with(self.project_computers.this_computer())
    }

    /// [`Self::machines`], where the machine id of this computer is `here`.
    pub(crate) fn machines_with<'a>(&'a self, here: Option<&'a str>) -> Machines<'a> {
        let names = self.computer_names();
        let here = here.zip(names.this_id());
        let paired = self.links.paired_entries().into_iter();
        Machines::new(
            names,
            paired
                .filter_map(|entry| Some((entry.box_id?, entry.fingerprint)))
                .chain(here),
        )
    }

    /// The name of the computer that serves the Alfonso's chat, when it is
    /// known: this one, or with `computer`, the paired one with that
    /// fingerprint.
    pub(crate) fn serving_name<'a>(
        &'a self,
        agent: &str,
        computer: Option<&str>,
    ) -> Option<Cow<'a, str>> {
        let Some(fingerprint) = computer else {
            return self.this_label().map(Cow::Borrowed);
        };
        self.computer_label(fingerprint)
            .map(Cow::Borrowed)
            .or_else(|| {
                (self.read_from(agent) == Some(fingerprint))
                    .then(|| self.holder_name(agent))
                    .flatten()
                    .filter(|name| usable(Some(name), fingerprint).is_some())
                    .map(Cow::Owned)
            })
    }

    /// What a line in the Alfonso's chat calls the computer that serves it.
    pub(crate) fn serving_label(&self, agent: &str) -> String {
        let computer = self.read_from(agent);
        alfonso_core::wire::transcript::computer_label(
            self.serving_name(agent, computer).as_deref(),
            computer.is_some(),
            sentences::Language::English,
        )
    }

    /// What a sentence in the Alfonso's chat calls that computer
    /// ([`computer_within`]). None until the app knows which one it is.
    pub(crate) fn serving_within(&self, agent: &str) -> Option<String> {
        let binding = ShownBy::of(&self.bindings, agent).binding(agent);
        if matches!(binding, BindingState::Undecided) {
            return None;
        }
        let computer = self.read_from(agent);
        let name = self.serving_name(agent, computer);
        Some(computer_within(
            name.as_deref(),
            computer.is_some(),
            sentences::Language::English,
        ))
    }

    /// The computer name here is part of a sentence, not the heading of the row.
    pub(crate) fn naming<'a>(&'a self, computer: &'a str) -> Naming<'a> {
        Naming {
            computer: Some(computer),
            models: Some(Shown::peek(&self.model_names)),
        }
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

    /// What the computer that holds the Alfonso is called.
    pub(crate) fn holder_name(&self, agent: &str) -> Option<String> {
        let place = self.place_of(agent)?;
        let machine = place.holder_box.as_deref().unwrap_or_default();
        self.machines().label(machine, place.holder_name.as_deref())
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
            computer_name: &|fingerprint, sent| {
                let names = self.computer_names();
                names.or_sent(fingerprint, sent).map(Called::into_label)
            },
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
                    BindingState::Waiting { fingerprint } => Elsewhere {
                        home: self.sessions.head_of(agent),
                        steps: self.remote_steps.last_of(fingerprint),
                    },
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
    pub(super) fn decide(&mut self, agent: &str) -> Decision {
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

    /// Decides the Alfonso again, and says what became of the binding it was
    /// read through. An Alfonso decided for the first time, or one that only
    /// waited so far, had nothing read for it yet.
    fn rebound(&mut self, agent: &str) -> Option<Rebound> {
        let had_link = matches!(
            ShownBy::peek(&self.bindings).binding(agent),
            BindingState::Bound(_)
        );
        // The computer that what is held of it came from: none for this one.
        let held = match ShownBy::peek(&self.bindings).binding(agent) {
            BindingState::Undecided => None,
            BindingState::Waiting { .. } => {
                let from = self.reach.unreached.get(agent);
                from.map(|computer| Some(computer.clone()))
            }
            BindingState::Bound(binding) => Some(match &binding.computer {
                Computer::Here => None,
                Computer::Paired { fingerprint, .. } => Some(fingerprint.clone()),
            }),
        };
        if self.decide(agent) == Decision::Unchanged {
            return None;
        }
        self.reach.unreached.remove(agent);
        let waits = matches!(
            ShownBy::peek(&self.bindings).binding(agent),
            BindingState::Waiting { .. }
        );
        if !waits && Shown::peek(&self.just_lost).contains_key(agent) {
            self.just_lost.remove(agent);
        }
        let from = held?;
        let agent = agent.to_owned();
        let same = |computer: &String| from.as_ref() == Some(computer);
        match ShownBy::peek(&self.bindings).binding(&agent) {
            BindingState::Waiting { fingerprint } if same(fingerprint) => {
                let computer = fingerprint.clone();
                self.reach.unreached.insert(agent.clone(), computer);
                if had_link {
                    self.just_lost.insert(agent.clone(), None);
                }
                Some(Rebound::Lost(agent))
            }
            BindingState::Bound(Binding {
                computer: Computer::Paired { fingerprint, .. },
                ..
            }) if same(fingerprint) => Some(Rebound::Relinked(agent)),
            _ => Some(Rebound::Moved(agent)),
        }
    }

    /// Decides every known Alfonso again. Returns those whose earlier
    /// binding was replaced.
    fn rebind(&mut self) -> Vec<Rebound> {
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
            .filter_map(|agent| self.rebound(&agent))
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
    ///
    /// After a link was replaced, the sessions of its computer are read anew,
    /// and until then nothing names them. A chat whose list is held stays its
    /// Alfonso's meanwhile: a chat of nobody's is read from this computer, which
    /// doesn't have it.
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
        let bindings = ShownBy::peek(&self.bindings);
        let remote = chats.iter().filter(|(_, agent)| {
            !matches!(
                bindings.binding(agent),
                BindingState::Undecided
                    | BindingState::Bound(Binding {
                        computer: Computer::Here,
                        ..
                    })
            )
        });
        self.reach
            .remote_chats
            .extend(remote.map(|(key, agent)| (key.clone(), agent.clone())));
        let had = std::mem::take(&mut self.reach.chats);
        for (key, agent) in had {
            // While an Alfonso's computer has no link, a chat it leaves stays
            // its own: reads of that chat were stopped with the link, and what
            // marks them as under way goes once the Alfonso is read again.
            let is_known =
                self.residences.rows.contains_key(&agent) || self.reach.decided.contains(&agent);
            if self.reach.unreached.contains_key(&agent)
                || is_known && self.chat_list(&key).is_some()
            {
                chats.entry(key).or_insert(agent);
            }
        }
        self.reach.chats = chats;
    }

    /// The Alfonso a chat belongs to, also one read from a computer that the
    /// app has no way to now.
    pub(super) fn chat_holder(&self, key: &Key) -> Option<&str> {
        let reach = &self.reach;
        let held = reach.chats.get(key).or_else(|| reach.remote_chats.get(key));
        held.map(String::as_str)
    }

    /// The chats whose reads went through the Alfonso's binding: those it has,
    /// and any it has left since the binding was made.
    fn bound_chats(&self, agent: &str) -> HashSet<Key> {
        let mut keys = self.chats_of(agent);
        let owned = self.reach.chats.iter();
        keys.extend(
            owned
                .filter(|(_, owner)| *owner == agent)
                .map(|(key, _)| key.clone()),
        );
        keys
    }

    /// Makes everything of the Alfonso due to be read again over another link
    /// to the same computer. What was read stands until the answers come, and
    /// every mark of a read under way goes: the read was stopped with the old
    /// link and would be waited for without an end.
    fn read_alfonso_over(&mut self, agent: &str) {
        let keys = self.bound_chats(agent);
        ShownBy::quiet(&mut self.boards).forget(agent);
        ShownBy::apply_key(&mut self.details, agent, |held| held.read_over(agent));
        Shown::apply(&mut self.configurations, |held| held.relink(agent));
        Shown::quiet(&mut self.moves).unwatch(agent);
        ShownBy::quiet(&mut self.sessions).read_over(agent);
        Shown::apply(&mut self.stored_steps, |history| history.read_over(agent));

        let now = std::time::Instant::now();
        for key in &keys {
            if self
                .commands
                .all
                .subjects
                .iter()
                .any(|one| one.chat == *key)
            {
                self.commands.all.forget_chat(key);
            }
            self.call_words.read_over(key);
            Shown::quiet(&mut self.work_facts).read_over(key);
            Shown::quiet(&mut self.ask_calls).read_over(key);
            if self.exact_steps.holds(key) {
                self.exact_steps.drop_unanswered(key);
            }
            if self.stops.contains_key(key) {
                self.stops.remove(key);
            }
            Shown::quiet(&mut self.runners).read_over(key, now);
        }

        // A chat's context is held under the runner that served it when it was
        // read, which can be another one than serves it now.
        let ids: HashSet<&String> = keys.iter().map(|key| &key.1).collect();
        let sessions: HashSet<SessionRef> = (self.breakdowns.sessions())
            .chain(self.metas.sessions())
            .chain(self.summarizers.sessions())
            .chain(self.work_breakdowns.sessions())
            .chain(self.map_overlays.sessions())
            .filter(|session| ids.contains(&session.session))
            .cloned()
            .chain(
                keys.iter()
                    .filter_map(|key| self.runners.context_ref(key.clone())),
            )
            .collect();
        self.read_context_again(sessions.iter().cloned().collect());
        for session in &sessions {
            Shown::quiet(&mut self.work_breakdowns).read_again(session);
            ShownBy::quiet(&mut self.map_states).start_over(session);
        }
        Shown::apply(&mut self.cache_why, |held| {
            held.drop_unanswered(|session| ids.contains(&session.session))
        });
    }

    /// Forgets everything kept for the Alfonso: what belongs to it by its
    /// id, and everything kept for any of its chats. Every keyed cell writes
    /// the keys it drops, so a pane drawn from them is built again, and a
    /// cell read across Alfonsos is written only when it held something of
    /// this one. Returns the chats forgotten.
    pub(crate) fn forget_alfonso(&mut self, agent: &str) -> HashSet<Key> {
        // Its reads were stopped for every chat last known as its own, which
        // may include one it has left since.
        let keys = self.bound_chats(agent);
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
            ShownBy::quiet(&mut self.refusals).forget(key);
            ShownBy::forget(&mut self.refusals, key);
            self.call_cache.forget(key);
            self.call_words.forget(key);
            if self.work_facts.holds(key) {
                self.work_facts.forget(key);
            }
            Shown::quiet(&mut self.ask_calls).read_over(key);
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
                        .or_else(|| data.computer_label(fingerprint).map(str::to_owned)),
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
        #[cfg(any(test, feature = "test-support"))]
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
                    match &binding.computer {
                        Computer::Paired { fingerprint, .. } => {
                            data.serving_name(agent, Some(fingerprint))
                        }
                        Computer::Here => data.holder_name(agent).map(Cow::Owned),
                    }
                    .as_deref(),
                ),
                guard: Some((agent.to_owned(), binding.number)),
                quick: None,
            }),
            BindingState::Waiting { .. } | BindingState::Undecided => None,
        }
    }

    /// The connection to read a chat through: its Alfonso's, or this
    /// computer for a chat that belongs to no Alfonso the app knows. A quick
    /// session's chat goes over its own link alone.
    pub(crate) fn reach_chat(&self, data: &mut Data, key: &Key) -> Option<Reached> {
        if listed_session(key) != key.1 {
            let chats = &data.quick_sessions.chats;
            return chats.listed(key).and_then(|chat| chats.way_to(chat));
        }
        match data.reach.chats.get(key).cloned() {
            Some(agent) => self.reach(data, &agent),
            None => Some(Reached {
                conn: self.here_conn()?,
                guard: None,
                quick: None,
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
    /// watches, and forgets what they brought from a computer the Alfonso
    /// left. The next reads open on the new binding. Returns whether any was
    /// replaced.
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
        for rebound in &replaced {
            let (Rebound::Lost(agent) | Rebound::Relinked(agent) | Rebound::Moved(agent)) = rebound;
            for write in data.reach.writes.remove(agent).unwrap_or_default() {
                if let Some(write) = write.upgrade() {
                    write.cancel();
                }
            }
            for task in data.reach.tasks.remove(agent).unwrap_or_default() {
                task.abort();
            }
            match rebound {
                Rebound::Lost(_) => {}
                Rebound::Relinked(_) => data.read_alfonso_over(agent),
                Rebound::Moved(_) => _ = data.forget_alfonso(agent),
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
#[cfg(any(test, feature = "test-support"))]
pub(crate) mod fake;
#[cfg(test)]
pub(crate) mod tests;
