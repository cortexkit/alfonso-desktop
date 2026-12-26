//! Which part of its chat a step log shows, how it goes to a step that isn't in
//! that part, and what it says in every poll that it reads.
//!
//! A log shows one stretch of the chat's list, as messages: the chat's end, or
//! what lies around an entry. The log names the rows in sight in every poll
//! ([`Sight::between`]), so older steps come by themselves as these near the
//! top. A step that isn't in the stretch is looked for in the whole chat, and
//! the log then shows what lies around it.

use std::ops::Range;

use alfonso_chat::list::follow::{Found, Target};
use alfonso_chat::list::messages::Messages;
use alfonso_chat::list::shown::Edge;
use alfonso_core::panes::work_side::SideTab;
use alfonso_core::wire::transcript::Key as ChatKey;

use super::{Log, Logs};
use crate::dialog::{run_transcript, step, work};
use crate::panes::About;
use crate::shown::Shown;
use crate::source::chat_list::FindId;
use crate::source::chat_messages::Around;
use crate::source::quick_sessions::area;
use crate::state::chat_screens::{Spot, SpotPlace};
use crate::state::{App, WindowId};
use crate::views::{Component, NodeView};

/// The part of the chat a log shows, and the step it is on its way to.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Stand {
    around: Around,
    goes: Option<Going>,
}

#[derive(Clone, Debug, PartialEq)]
struct Going {
    /// The step's stored message.
    message: String,
    /// The search for the step, and the search of this chat that was answered
    /// last when this one began. A chat looks for one place at a time, so an
    /// answer to neither of the two says that another search took over.
    search: Option<(FindId, Option<FindId>)>,
    /// The chat doesn't have it, or it couldn't be looked for.
    gone: bool,
}

impl Stand {
    pub(crate) fn at(around: Around) -> Self {
        Self { around, goes: None }
    }

    /// On the way to the step stored as `message`.
    pub(crate) fn to(message: &str) -> Self {
        Self {
            around: None,
            goes: Some(Going {
                message: message.to_owned(),
                search: None,
                gone: false,
            }),
        }
    }

    pub(crate) fn around(&self) -> &Around {
        &self.around
    }

    /// It is still looking for its step.
    pub(crate) fn goes(&self) -> bool {
        self.goes.as_ref().is_some_and(|going| !going.gone)
    }

    /// The step it went to isn't there.
    pub(crate) fn is_gone(&self) -> bool {
        self.goes.as_ref().is_some_and(|going| going.gone)
    }

    /// Whether a log that stands here shows something else than one there.
    fn differs(&self, other: &Self) -> bool {
        (&self.around, self.goes(), self.is_gone())
            != (&other.around, other.goes(), other.is_gone())
    }

    /// Takes the next step towards the message it goes to, if any.
    fn go_on(&mut self, s: &mut App, chat: &ChatKey) {
        let Some(going) = self.goes.as_mut().filter(|going| !going.gone) else {
            return;
        };
        s.data.tell_chat(chat, &self.around);
        let Some(messages) = s.data.peek_messages(chat, self.around.as_deref()) else {
            return;
        };
        if messages.message(&going.message).is_some() {
            self.goes = None;
            return;
        }
        if messages.above() == Edge::Unknown {
            // The chat's end is still being read, and may have it.
            return;
        }
        let Some(live) = Shown::peek(&s.live).as_ref() else {
            return;
        };
        let (id, before) = match going.search {
            Some(search) => search,
            None => {
                let before = s.data.chat_list_found(chat).map(|(id, _)| id);
                let target = Target::Message(going.message.clone());
                let id = live.find_in_chat_list(&mut s.data, chat, target);
                (id, before)
            }
        };
        going.search = Some((id, before));
        match s.data.chat_list_found(chat) {
            Some((found, Found::Here(entry))) if found == id => {
                *self = Self::at(Some(entry.clone()));
                s.data.tell_chat(chat, &self.around);
            }
            Some((found, _)) if found == id => going.gone = true,
            Some((found, _)) if Some(found) != before => going.search = None,
            _ => {}
        }
    }

    /// Keeps the rows in sight where the chat's end and they no longer hang
    /// together, and lets go of the place once they do again.
    fn settle(&mut self, s: &mut App, chat: &ChatKey, sight: Option<&Sight>) {
        let (Some(sight), None) = (sight, &self.goes) else {
            return;
        };
        let has = |s: &App, around: &Around| {
            let messages = s.data.peek_messages(chat, around.as_deref());
            messages.is_some_and(|messages| messages.has(&sight.first))
        };
        if self.around.is_none() {
            let list = s.data.chat_list(chat);
            let held = list.is_some_and(|list| list.held().entry(&sight.first).is_some());
            if held && !sight.at_end && !has(s, &None) {
                self.around = Some(sight.first.clone());
                s.data.tell_chat(chat, &self.around);
            }
        } else if sight.at_end {
            s.data.tell_chat(chat, &None);
            if has(s, &None) {
                self.around = None;
            }
        }
    }
}

/// The rows a log had in sight when it was last laid out.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Sight {
    /// The first entry of the first step, and the last of the last one.
    first: String,
    last: String,
    /// The chat's newest step is in sight.
    at_end: bool,
}

impl Sight {
    /// `at` are the places of the steps among the messages, `visible` the
    /// rows in sight.
    pub(crate) fn new(messages: &Messages, at: &[usize], visible: &Range<usize>) -> Option<Self> {
        let entries = |row: usize| {
            let message = messages.all().get(*at.get(row)?)?;
            messages.entries_of(&message.message_id)
        };
        let last = visible.end.min(at.len()).checked_sub(1)?;
        Some(Self {
            first: entries(visible.start)?.0.to_owned(),
            last: entries(last)?.1.to_owned(),
            at_end: last + 1 == at.len() && messages.below() == Edge::Whole,
        })
    }

    /// What the log says that it sees, also at the chat's end: something can be
    /// missing between two steps in sight there, too.
    fn between(&self) -> (String, String) {
        (self.first.clone(), self.last.clone())
    }
}

/// A list of steps some window shows, on a page or beside a transcript.
struct Listed {
    window: WindowId,
    spot: Spot,
    pane: u64,
    log: Log,
    /// The step the list opens at, for a run's.
    start: Option<String>,
}

fn listed(s: &App) -> Vec<Listed> {
    let mut all = Vec::new();
    for window in s.windows.ids() {
        let mut add = |place, pane, log, start| {
            let spot = Spot { window, place };
            all.push(Listed {
                window,
                spot,
                pane,
                log,
                start,
            });
        };
        let root = &s.view_of(window).root;
        for (pane, component) in s.panes_in_sight(window) {
            if component == Component::StepLog
                && let Some((_, agent)) = root.pane_subject(pane)
                && let Some(log) = super::log_of(s, &About::Agent(agent.to_owned()))
            {
                add(SpotPlace::Reader(pane), pane, log, None);
            }
        }
        if let Some(visit) = area::visit(s, window) {
            for (pane, component) in visit.tree().panes() {
                if component == Component::StepLog {
                    let log = Log::Quick(visit.shown.chat.clone());
                    add(SpotPlace::Reader(pane), pane, log, None);
                }
            }
        }
        let beside = SpotPlace::Steps(s.windows.get(window).covered_dialogs.len());
        if let Some((SideTab::Steps, worker)) = work::side_in_sight(s, window) {
            add(beside, work::PANE, Log::Chat(worker.key), None);
        }
        if let Some((chat, start)) = run_transcript::steps_in_sight(s, window) {
            let start = Some(start.to_owned());
            add(beside, run_transcript::PANE, Log::Chat(chat), start);
        }
    }
    all
}

/// Says what every step log and step dialog reads, and lets each that is on
/// its way to a step go on.
pub(crate) fn say_reads(s: &mut App) {
    for list in listed(s) {
        let chat = list.log.listed();
        let own = Shown::quiet(&mut s.windows.get_mut(list.window).panes.step_log);
        let held = own.for_log(list.pane, &list.log);
        let mut stand = held.stand.clone();
        if list.start.is_some() && held.went != list.start {
            held.went.clone_from(&list.start);
            stand = Stand::to(list.start.as_deref().unwrap_or_default());
        }
        let sight = held.sight.clone();
        stand.go_on(s, &chat);
        say(s, list.spot, &list.log, &stand, sight.as_ref());
        keep(s, &list, stand);
    }
    for (window, depth) in step::open_steps(s) {
        let place = SpotPlace::Dialog(depth);
        let Some((log, mut stand, sight)) = step::stands(s, window, depth) else {
            continue;
        };
        stand.go_on(s, &log.listed());
        say(s, Spot { window, place }, &log, &stand, sight.as_ref());
        step::keep(s, window, depth, stand);
        step::read_whole(s, window, depth);
    }
}

/// Once the messages were made: a log that was scrolled up keeps its rows when
/// the chat's end was cut off from them.
pub(crate) fn settle(s: &mut App) {
    for list in listed(s) {
        let own = Shown::peek(&s.windows.get(list.window).panes.step_log);
        let Some(held) = own.of(list.pane, &list.log) else {
            continue;
        };
        let (mut stand, sight) = (held.stand.clone(), held.sight.clone());
        stand.settle(s, &list.log.listed(), sight.as_ref());
        keep(s, &list, stand);
    }
    for (window, depth) in step::open_steps(s) {
        let Some((log, mut stand, sight)) = step::stands(s, window, depth) else {
            continue;
        };
        stand.settle(s, &log.listed(), sight.as_ref());
        step::keep(s, window, depth, stand);
    }
}

fn say(s: &mut App, spot: Spot, log: &Log, stand: &Stand, sight: Option<&Sight>) {
    if let Log::Quick(chat) = log {
        let link = crate::source::reach::quick_chat_link(s, chat);
        s.chat_screens.quick(chat, link);
    }
    let between = sight.map(Sight::between);
    let at_end = sight.is_some_and(|sight| sight.at_end);
    let around = stand.around.clone();
    s.chat_screens
        .reads(spot, log.listed(), around, between, at_end);
}

fn keep(s: &mut App, list: &Listed, stand: Stand) {
    let own: &mut Shown<Logs> = &mut s.windows.get_mut(list.window).panes.step_log;
    let held = Shown::quiet(own).for_log(list.pane, &list.log);
    if held.stand.differs(&stand) {
        own.for_log(list.pane, &list.log).stand = stand;
    } else {
        held.stand = stand;
    }
}

/// [`Stand::differs`] for the dialog of a step, which keeps its own.
pub(crate) fn shows_else(before: &Stand, now: &Stand) -> bool {
    before.differs(now)
}
