//! The live watch each selected chat shares: which chats get one, the hints
//! each window's selection takes from it, and the link generation that
//! retires both when the connection or the binding under them is replaced.
//!
//! A window's call dialog asks for a live watch only while its View shows
//! a stored call with a provider page whose template is held, and while
//! what that page reads is not all final ([`demand`]). Windows on the same
//! chat share one watch, and every window's selection gets its own hints
//! from it. The watches are worked out again by the poll ([`reconcile`]),
//! never by a draw: a chat no selection asks for is closed, and within
//! the 24 watches Occipital allows, the transcripts' own watches come
//! first and the newest selections next.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use alfonso_core::panes::call_dialog::Tab;
use alfonso_core::wire::tool_display::{
    Call, LiveFrame, Notice, follow_live, live_frame, live_watch_plan,
};
use alfonso_core::wire::transcript::{Key, Transcripts};
use tokio::task::AbortHandle;

use crate::dialog::Dialog;
use crate::shown::{Shown, ShownBy};
use crate::source::reach::Reached;
use crate::source::{Data, Live};
use crate::state::{App, Which};

/// One window's selected call that asks for a live watch now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Demand {
    /// When the call was selected: a number that grows with each selection.
    pub(crate) selection: u64,
    pub(crate) chat: Key,
    pub(crate) call: String,
    pub(crate) pin: String,
}

/// A catch-up refreshes the record and detail. Only a notice that actually
/// named this call can also refresh the page's declared reads. If both
/// arrived before the next poll, the named notice covers both.
#[derive(Default)]
struct Hints {
    catch_up: bool,
    named: bool,
    pins: bool,
    live: Option<u64>,
}

struct Listener {
    call: String,
    pin: String,
    hints: Hints,
}

impl Listener {
    fn hear(&mut self, frame: &LiveFrame) {
        match frame {
            LiveFrame::Notice(Notice::Calls(calls)) => {
                self.hints.catch_up |= calls.is_empty();
                self.hints.named |= calls.contains(&self.call);
            }
            LiveFrame::Notice(Notice::Pins(pins)) if pins.contains(&self.pin) => {
                self.hints.pins = true;
            }
            LiveFrame::Live { call, seq } if *call == self.call => {
                self.hints.live = self.hints.live.max(Some(*seq));
            }
            _ => {}
        }
    }

    fn take(&mut self) -> Vec<LiveFrame> {
        let hints = std::mem::take(&mut self.hints);
        let mut frames = Vec::new();
        if hints.named {
            frames.push(LiveFrame::Notice(Notice::Calls(vec![self.call.clone()])));
        } else if hints.catch_up {
            frames.push(LiveFrame::Notice(Notice::Calls(Vec::new())));
        }
        if hints.pins {
            frames.push(LiveFrame::Notice(Notice::Pins(vec![self.pin.clone()])));
        }
        if let Some(seq) = hints.live {
            frames.push(LiveFrame::Live {
                call: self.call.clone(),
                seq,
            });
        }
        frames
    }
}

/// A chat's open live watch.
struct Open {
    /// Its number: a frame of an earlier watch of the chat carries another.
    number: u64,
    /// The link generation it was opened on.
    link: u64,
    /// The connection and binding it was opened over; none for a recorded
    /// one.
    reached: Option<Reached>,
    stop: Option<tokio::sync::watch::Sender<bool>>,
    task: Option<AbortHandle>,
    /// Each selection on the chat that asks for it, by its number.
    listeners: BTreeMap<u64, Listener>,
    /// What it said since the chat's stretch lines last took it
    /// ([`Watches::take_words`]).
    words: WordsHints,
}

/// What a chat's watch said that the words of its stretch lines may come
/// from ([`crate::source::call_words`]): the calls whose records it named,
/// whether it asked to catch up on every call, and the pins whose views
/// grew.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct WordsHints {
    pub(crate) calls: BTreeSet<String>,
    pub(crate) catch_up: bool,
    pub(crate) pins: BTreeSet<String>,
}

impl WordsHints {
    fn hear(&mut self, frame: &LiveFrame) {
        match frame {
            LiveFrame::Notice(Notice::Calls(calls)) if calls.is_empty() => self.catch_up = true,
            LiveFrame::Notice(Notice::Calls(calls)) => self.calls.extend(calls.iter().cloned()),
            LiveFrame::Notice(Notice::Pins(pins)) => self.pins.extend(pins.iter().cloned()),
            LiveFrame::Live { .. } | LiveFrame::Ignored => {}
        }
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        if let Some(stop) = &self.stop {
            stop.send_replace(true);
        }
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}

/// A watch opened or closed in a test, where nothing is sent.
#[cfg(test)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Recorded {
    Opened(Key, u64),
    Closed(Key, u64),
}

/// The live watches, kept for the poll alone: no draw reads them.
#[derive(Default)]
pub(crate) struct Watches {
    /// The link generation: it grows with every change of this computer's
    /// connection, which a paired computer's fingerprint or this
    /// computer's address can't show, as both stay the same across a
    /// reconnect.
    link: u64,
    /// The last number given to a watch or a selection.
    numbers: u64,
    open: BTreeMap<Key, Open>,
    /// In a test, the watches opened and closed, in order; while set, none
    /// is really opened.
    #[cfg(test)]
    pub(crate) recorded: Option<Vec<Recorded>>,
}

impl Watches {
    /// The link generation the reads and watches started now belong to.
    pub(crate) fn link(&self) -> u64 {
        self.link
    }

    /// This computer's connection dropped or came back: every watch and
    /// every read in flight belongs to the link before.
    pub(crate) fn relink(&mut self) {
        self.link += 1;
    }

    /// A new number for a selection, above every one given before.
    pub(crate) fn select(&mut self) -> u64 {
        self.numbers += 1;
        self.numbers
    }

    /// Whether a live watch of `chat` is open.
    #[cfg(test)]
    pub(crate) fn watching(&self, chat: &Key) -> bool {
        self.open.contains_key(chat)
    }

    /// The number of the chat's open watch, for a test to send its frames.
    #[cfg(test)]
    pub(crate) fn number(&self, chat: &Key) -> Option<u64> {
        self.open.get(chat).map(|open| open.number)
    }

    /// Takes one frame of watch `number` of `chat`. A frame of a watch
    /// since closed, or that can't be read, changes nothing: the watch
    /// keeps listening.
    pub(crate) fn heard(&mut self, chat: &Key, number: u64, frame: &[u8]) {
        let Some(open) = self.open.get_mut(chat).filter(|open| open.number == number) else {
            return;
        };
        let Ok(frame) = live_frame(frame) else {
            return;
        };
        for listener in open.listeners.values_mut() {
            listener.hear(&frame);
        }
        open.words.hear(&frame);
    }

    /// What chat `chat`'s watch said for its stretch lines since they last
    /// took it; nothing while no watch of it is open.
    pub(crate) fn take_words(&mut self, chat: &Key) -> WordsHints {
        self.open
            .get_mut(chat)
            .map(|open| std::mem::take(&mut open.words))
            .unwrap_or_default()
    }

    /// The frames for selection `selection` of `chat` since it last took
    /// them, as few as ask for the same reads.
    pub(crate) fn take(&mut self, chat: &Key, selection: u64) -> Vec<LiveFrame> {
        self.open
            .get_mut(chat)
            .and_then(|open| open.listeners.get_mut(&selection))
            .map_or_else(Vec::new, Listener::take)
    }

    /// The chat can no longer be read: its watch closes, and nothing it
    /// said reaches a selection.
    pub(crate) fn forget(&mut self, chat: &Key) {
        self.close(chat);
    }

    fn close(&mut self, chat: &Key) {
        if let Some(open) = self.open.remove(chat) {
            #[cfg(test)]
            if let Some(recorded) = &mut self.recorded {
                recorded.push(Recorded::Closed(chat.clone(), open.number));
            }
            drop(open);
        }
    }

    /// Each open watch's listeners become the selections that ask for it
    /// now. One that stays keeps what it has not taken yet; one that left
    /// takes nothing more.
    fn listen(&mut self, demands: &[Demand]) {
        for (chat, open) in &mut self.open {
            let wanted: BTreeMap<u64, &Demand> = demands
                .iter()
                .filter(|demand| demand.chat == *chat)
                .map(|demand| (demand.selection, demand))
                .collect();
            open.listeners
                .retain(|selection, _| wanted.contains_key(selection));
            for (selection, demand) in wanted {
                open.listeners.entry(selection).or_insert_with(|| Listener {
                    call: demand.call.clone(),
                    pin: demand.pin.clone(),
                    hints: Hints::default(),
                });
            }
        }
    }
}

/// The live watch window `which` asks for now, if it asks for one.
///
/// Only a View in sight, never one behind another dialog or in a hidden
/// window, of a call its chat holds stored, with a pinned view whose page
/// template is held, and while that page still wants to hear what changes
/// ([`alfonso_core::panes::call_dialog::page::refresh::Opening::listening`]),
/// or its named reads do ([`super::named_reads`]).
/// A tab the person has not picked yet is View only by those same checks;
/// Raw and Tool never are. Nothing here evaluates the page.
pub(crate) fn demand(s: &App, which: impl Which) -> Option<Demand> {
    let window = s.windows.get(which);
    if !window.on_screen {
        return None;
    }
    let Some(Dialog::Call(opened)) = Shown::peek(&window.dialog) else {
        return None;
    };
    if opened.pending_step.is_some()
        || opened.reads.offline
        || matches!(opened.chosen_tab(), Some(Tab::Raw | Tab::Tool))
    {
        return None;
    }
    let chat = opened.chat.as_ref()?;
    let transcripts = ShownBy::peek(&s.data.transcripts);
    if transcripts.is_not_readable(chat) {
        return None;
    }
    let (_, _, part) = opened.stored(transcripts.of(chat)?)?;
    let call = Call::of(part)?;
    let opening = opened.reads.opening.as_ref()?;
    // A page whose named reads a notice can still ask for again keeps
    // listening after its record and final detail are held.
    let listening =
        opening.listening(&opened.reads.display) || opened.reads.named_reads_listening();
    (same_call(opening.call(), &call) && listening).then(|| Demand {
        selection: opened.reads.selection,
        chat: chat.clone(),
        call: call.key,
        pin: call.pin,
    })
}

/// What every open window asks for, in the order the windows opened.
pub(crate) fn demands(s: &App) -> Vec<Demand> {
    s.windows
        .ids()
        .into_iter()
        .filter_map(|which| demand(s, which))
        .collect()
}

/// The watches the transcripts hold, with those the chats about to be
/// shown will open: they come first, so a live watch they displace closes
/// before they open.
fn transcript_watches(transcripts: &Transcripts, shown: &HashSet<Key>) -> usize {
    let held = transcripts.held_watches(None);
    shown.iter().fold(held, |total, key| {
        total + transcripts.held_watches(Some(key)).saturating_sub(held)
    })
}

/// Opens and closes the live watches so each chat that `demands` names has
/// one while there is room for it, and no other chat does. A watch opened
/// on a link or binding since replaced is closed first, and opened again
/// on the new one if it is still asked for. `shown` holds the chats whose
/// transcripts are followed now. A chat with no room, or whose computer
/// has not answered, is tried again at a later poll, never by a timer.
pub(crate) fn reconcile(
    live: Option<&Live>,
    data: &mut Data,
    demands: &[Demand],
    shown: &HashSet<Key>,
) {
    reconcile_with_words(live, data, demands, &[], shown);
}

/// [`reconcile`], with `words` naming each chat whose stretch lines in
/// sight wait for a record of a call ([`crate::source::call_words`]). Such
/// a chat shares the one watch its selections open, and ranks below every
/// selection for the room left.
pub(crate) fn reconcile_with_words(
    live: Option<&Live>,
    data: &mut Data,
    demands: &[Demand],
    words: &[Key],
    shown: &HashSet<Key>,
) {
    let link = data.call_live.link;
    let stale: Vec<Key> = data
        .call_live
        .open
        .iter()
        .filter(|(_, open)| {
            open.link != link
                || open
                    .reached
                    .as_ref()
                    .is_some_and(|reached| !reached.current(data))
        })
        .map(|(chat, _)| chat.clone())
        .collect();
    for chat in &stale {
        data.call_live.close(chat);
    }
    let current: Vec<Key> = data.call_live.open.keys().cloned().collect();
    let ranked: Vec<(u64, Key)> = demands
        .iter()
        .map(|demand| (demand.selection, demand.chat.clone()))
        .chain(words.iter().map(|chat| (0, chat.clone())))
        .collect();
    let plan = live_watch_plan(
        transcript_watches(ShownBy::peek(&data.transcripts), shown),
        &ranked,
        &current,
    );
    for chat in &plan.close {
        data.call_live.close(chat);
    }
    for chat in &plan.open {
        open(live, data, chat);
    }
    data.call_live.listen(demands);
}

fn open(live: Option<&Live>, data: &mut Data, chat: &Key) {
    let link = data.call_live.link;
    #[cfg(test)]
    if data.call_live.recorded.is_some() {
        let number = data.call_live.select();
        let recorded = data.call_live.recorded.as_mut().unwrap();
        recorded.push(Recorded::Opened(chat.clone(), number));
        data.call_live.open.insert(
            chat.clone(),
            Open {
                number,
                link,
                reached: None,
                stop: None,
                task: None,
                listeners: BTreeMap::new(),
                words: WordsHints::default(),
            },
        );
        return;
    }
    let Some(live) = live else {
        return;
    };
    let Some(reached) = live.reach_chat(data, chat) else {
        return;
    };
    let number = data.call_live.select();
    let (stop, stopped) = tokio::sync::watch::channel(false);
    let (out, key) = (live.out.clone(), chat.clone());
    let follow = follow_live(reached.conn.clone(), chat.clone(), stopped, move |frame| {
        let key = key.clone();
        out.change(move |data| data.call_live.heard(&key, number, &frame))
    });
    let task = live.spawn_reached(data, &reached, follow);
    data.call_live.open.insert(
        chat.clone(),
        Open {
            number,
            link,
            reached: Some(reached),
            stop: Some(stop),
            task: Some(task),
            listeners: BTreeMap::new(),
            words: WordsHints::default(),
        },
    );
}

impl Live {
    /// The live watches for the calls the windows show, and for the chats
    /// whose stretch lines in sight wait for records (`words`), worked out
    /// before the chats in `shown` are followed.
    pub(crate) fn watch_calls(
        &self,
        data: &mut Data,
        demands: &[Demand],
        words: &[Key],
        shown: &HashSet<Key>,
    ) {
        reconcile_with_words(Some(self), data, demands, words, shown);
    }
}

/// Whether `held` and `call` are the same call under the same pin: an
/// opening reads for the one call it was made for.
pub(crate) fn same_call(held: &Call, call: &Call) -> bool {
    held.key == call.key && held.pin == call.pin
}

#[cfg(all(test, tests_in = "source"))]
mod tests;
