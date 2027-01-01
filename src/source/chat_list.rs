//! The chats as Chat Views serves them, one list each: what the app holds of
//! them, and the connections they are read over.
//!
//! What to ask for and when is not decided here. [`Chats`] holds the lists and
//! says that; this module tells it what happened and does what it answers. It
//! opens watches and sends reads, hands on what they bring, wakes the window
//! when the follower asks for it, and keeps copies on this computer's disk
//! ([`kept`]).
//!
//! # How it runs
//!
//! - Every poll hands in what all windows show ([`Live::show_chat_lists`]).
//! - A watch is one task from its opening to its end, a read is another. What
//!   they bring waits in [`Lists::arrived`], in the order it came, until the
//!   poll has taken every arrival ([`Live::tick_chat_lists`]).
//! - A chat is read where its Fonso lives, or over the link its quick session
//!   was proven for. When that changes, everything under way for the chat
//!   ends, and the follower is told that the connection went and came back.
//! - A pane draws from [`Data::chat_list`] and is drawn again only when that
//!   chat changed.

use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use alfonso_chat::list::chats::{Chats, Room, Step};
use alfonso_chat::list::follow::{
    Ask, AskId, Event, Failure, Follow, Found, Limits, Millis, Need, Of, Screen, Sees, Target, What,
};
use alfonso_chat::list::{
    shared::{Held, Kind, View},
    wire, words,
};
use alfonso_chat::watches;
use alfonso_core::log_line;
use alfonso_core::wire::conn::{CallError, Conn, SubscribeOptions, Write};
use alfonso_core::wire::quick_chat::{listed_computer, listed_session};
use alfonso_core::wire::transcript::Key;
use alfonso_core::wire::{Op, call_options, chat_list_failure, full_read_options, result_or_bare};
use tokio::task::AbortHandle;

use super::reach::QuickLink;
use super::{Data, Live, Out};
use crate::instance::Run;
use crate::shown::{Shown, ShownBy};
use crate::state::now_ms;

mod ahead;
mod clock;
mod kept;
#[cfg(not(any(test, feature = "tooling")))]
mod no_sample;
#[cfg(any(test, feature = "tooling"))]
mod sample;
mod timing;
pub(crate) use ahead::{AheadPane, AheadScreens};
#[cfg(any(test, feature = "tooling"))]
pub(crate) use alfonso_chat::list::sample::Sample;
#[cfg(not(any(test, feature = "tooling")))]
pub(crate) use no_sample::Sample;
#[cfg(any(test, feature = "test-support"))]
pub(crate) use sample::served;
#[cfg(test)]
mod tests;

const ROOM: Room = Room {
    watched: watches::OF_LISTS,
    held: 24,
    chat: Limits {
        read: 60,
        ahead: 30,
        held: 3000,
    },
};

/// How long a chat on a screen may be without a watch before the person reads
/// that nothing new comes in. A watch that has to be opened again is there
/// sooner than this.
const STILL_AFTER: Millis = 10_000;

/// The same for a chat of which nothing was read yet and which Chat Views says
/// it doesn't know. A new Fonso's chat is like that until its program has made
/// it, which takes a slow computer most of a minute.
const UNKNOWN_AFTER: Millis = 60_000;

fn still_after(follow: Option<&Follow>) -> Millis {
    match follow.is_some_and(isnt_known) {
        true => UNKNOWN_AFTER,
        false => STILL_AFTER,
    }
}

/// Whether nothing was read of the chat and Chat Views says that there is none.
fn isnt_known(follow: &Follow) -> bool {
    let why = follow.refused().or(follow.trouble());
    follow.held().chat().is_none() && why.is_some_and(words::is_gone)
}

/// How many reads are out at once on one connection.
const READS: usize = 4;

/// How many of a watch's notices wait while its task hands them on.
const NOTICES: usize = 64;

/// The links the quick sessions on screen are read over, each under its
/// [`listed`](alfonso_core::wire::quick_chat::QuickChatKey::listed) name. One
/// without a link is away, and nothing is asked for it anywhere.
pub(crate) type QuickRoutes = HashMap<Key, Option<QuickLink>>;

/// One call of [`Live::find_in_chat_list`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct FindId(u64);

/// The chats' lists, with everything that is under way for them.
pub(crate) struct Lists {
    chats: Chats,
    by: HashMap<Key, Chat>,
    /// What the windows showed at the last poll.
    screens: Vec<(Screen, Key, Sees)>,
    quick: QuickRoutes,
    /// The versions of all that decides where a chat is read, when that was
    /// last worked out.
    seen: Option<Inputs>,
    /// The watches and reads that are out.
    tasks: HashMap<(Key, AskId), Task>,
    /// The reads that wait for their turn.
    waiting: Vec<Waiting>,
    ahead: ahead::Ahead,
    /// What the tasks brought since the last poll.
    arrived: Vec<Arrived>,
    /// Places to go to in chats that aren't held yet.
    finds: HashMap<Key, (FindId, Target)>,
    /// Chats that were refused and are asked for again in the next poll.
    again: Vec<Key>,
    clock: clock::Clock,
    /// The moment the window is woken at, and what wakes it. None once it has.
    alarm: Option<(Millis, Option<AbortHandle>)>,
    /// The last number given to a task, a find, or a change of what a screen
    /// shows. None is given twice.
    last: u64,
    /// The copies on disk, in a window that may write them.
    shelf: Option<kept::Shelf>,
    /// This app is in no account ([`Data::chats_without_account`]).
    no_account: bool,
    /// The copies of chats that are gone were looked for since the start.
    swept: bool,
    /// The watches that samples speak on in place of a connection.
    #[cfg(any(test, feature = "tooling"))]
    samples: HashMap<Key, AskId>,
    /// The samples that stand for a kept copy whose watch hasn't answered yet.
    #[cfg(test)]
    pub(crate) kept_only: std::collections::HashSet<Key>,
    /// When what a sample says is heard, for one whose picture shows a wait.
    #[cfg(any(test, feature = "tooling"))]
    sample_at: Option<i64>,
}

/// What the feed knows of one chat beside its list.
struct Chat {
    route: Option<Route>,
    /// The last link of a quick session, for when it is no longer on screen.
    quick: Option<Option<QuickLink>>,
    /// Its copy is being read from disk. The follower learns of the chat only
    /// after that.
    opening: bool,
    /// When a screen last showed another part of it.
    touched: u64,
    visit: u64,
    wake_at: Option<Millis>,
    finding: Option<FindId>,
    found: Option<(FindId, Found)>,
    /// A failure whose sentence depends on more than its code.
    own_words: Option<(Failure, String)>,
    /// The Fonso was at work when the chat last said so.
    working: bool,
    /// How often its Fonso began or ended a turn.
    turns: u64,
    /// It has said how it stands since the way to it was last another one. What it
    /// said first tells of before.
    told: bool,
    /// The way to it was lost, and nothing has answered since.
    lost: bool,
    /// Its list changed since its copy was written.
    changed: bool,
    /// Rises with every change of its list.
    revision: u64,
    short_simple: Option<(u64, bool)>,
    water: Option<timing::Water>,
    early: Vec<timing::Early>,
    /// It is gone, or no app may read it: no copy of it is written.
    barred: bool,
    /// It is no longer there, so it is held only while a screen shows it.
    gone: bool,
    /// Whose chat it is, as last known: an archived Fonso has no sessions, and none
    /// of them leads from the chat to it then.
    fonso: Option<String>,
    /// That Fonso was archived when it was last said where it lives.
    archived: bool,
    /// Since when a screen shows it while no watch of it says anything, or it
    /// says that nothing comes from its program, though there is a way to it.
    unwatched: Option<Millis>,
    /// That has lasted for [`STILL_AFTER`].
    still: bool,
}

impl Chat {
    fn new(route: Option<Route>, quick: Option<Option<QuickLink>>) -> Self {
        Self {
            route,
            quick,
            opening: false,
            touched: 0,
            visit: 0,
            wake_at: None,
            finding: None,
            found: None,
            own_words: None,
            working: false,
            turns: 0,
            told: false,
            lost: false,
            changed: false,
            revision: 0,
            short_simple: None,
            water: None,
            early: Vec::new(),
            barred: false,
            gone: false,
            fonso: None,
            archived: false,
            unwatched: None,
            still: false,
        }
    }
}

/// The connection a chat is read over.
struct Route {
    conn: Conn,
    by: By,
}

/// What makes one route another: the same computer behind a new link has to
/// be asked again as well.
enum By {
    /// This computer, over the daemon's connection with this number. None
    /// until the first number was reported.
    Here(Option<u64>),
    /// A paired computer, by the number of the Fonso's binding to it.
    Paired(u64),
    Quick(Box<QuickLink>),
}

impl Route {
    fn is(&self, other: &Self) -> bool {
        match (&self.by, &other.by) {
            (By::Here(Some(one)), By::Here(Some(other))) => one == other,
            (By::Here(_), By::Here(_)) => true,
            (By::Paired(one), By::Paired(other)) => one == other,
            (By::Quick(one), By::Quick(other)) => one.goes_on(other),
            _ => false,
        }
    }

    fn paired(&self) -> Option<&str> {
        self.conn.paired_fingerprint()
    }
}

/// The versions of the stores that say where a chat is read, and this
/// computer's connection.
type Inputs = ([u64; 7], Option<u64>, bool);

struct Task {
    /// Stands on everything this task sends. What an ended task sent before it
    /// ended can still arrive, and is known by another number.
    number: u64,
    /// The connection a read is out on; none for a watch.
    read_over: Option<Option<String>>,
    /// It is a watch that has said something, so it stands. One that Chat Views is
    /// about to refuse says something first, too, and doesn't.
    opened: bool,
    dropped: bool,
    what: What,
    handle: AbortHandle,
}

struct Waiting {
    chat: Key,
    ask: Ask,
    since: Instant,
}

enum Arrived {
    /// The chat's copy was looked for, and this is what it holds.
    Kept(Key, Option<Box<Held>>),
    Said {
        chat: Key,
        id: AskId,
        task: u64,
        event: Event,
        trouble: Option<Box<Trouble>>,
        timing: Option<timing::Turnaround>,
    },
}

/// A failure as the feed notes it. The follower gets it, too, and logs it with
/// the service's code and message.
struct Trouble {
    failure: Failure,
    /// What the person reads, when only the connection could say it. For any
    /// other failure [`words::words`] has the sentence.
    words: Option<String>,
}

impl Default for Lists {
    fn default() -> Self {
        Self {
            chats: Chats::new(ROOM),
            by: HashMap::new(),
            screens: Vec::new(),
            quick: QuickRoutes::new(),
            seen: None,
            tasks: HashMap::new(),
            waiting: Vec::new(),
            ahead: ahead::Ahead::default(),
            arrived: Vec::new(),
            finds: HashMap::new(),
            again: Vec::new(),
            clock: clock::Clock::default(),
            alarm: None,
            last: 0,
            shelf: None,
            no_account: false,
            swept: false,
            #[cfg(any(test, feature = "tooling"))]
            samples: HashMap::new(),
            #[cfg(test)]
            kept_only: std::collections::HashSet::new(),
            #[cfg(any(test, feature = "tooling"))]
            sample_at: None,
        }
    }
}

impl Lists {
    /// What is held of `chat`, for the poll beside other parts of [`Data`].
    pub(super) fn held(&self, chat: &Key) -> Option<&Held> {
        self.chats.of(chat).map(Follow::held)
    }

    /// The connection `chat` is read over, while there is one.
    pub(super) fn connection(&self, chat: &Key) -> Option<Conn> {
        let route = self.by.get(chat)?.route.as_ref()?;
        Some(route.conn.clone())
    }

    /// What is held of the chats, for the pass that draws them.
    pub(crate) fn chats(&self) -> &Chats {
        &self.chats
    }

    fn is_on_screen(&self, chat: &Key) -> bool {
        self.screens.iter().any(|(_, shows, _)| shows == chat)
    }

    /// `chats` in the order in which they are asked about: those on a screen,
    /// then the ones shown last.
    fn most_needed_first(&self, mut chats: Vec<Key>) -> Vec<Key> {
        chats.sort_by_cached_key(|chat| {
            let touched = self.by.get(chat).map_or(0, |record| record.touched);
            (!self.is_on_screen(chat), Reverse(touched))
        });
        chats
    }

    /// Notes which chats on a screen get nothing new.
    fn note_still(&mut self) {
        let now = self.clock.now();
        let (tasks, screens) = (&self.tasks, &self.screens);
        for (chat, record) in &mut self.by {
            let on_screen =
                record.route.is_some() && screens.iter().any(|(_, shows, _)| shows == chat);
            let waits = on_screen
                && !tasks
                    .iter()
                    .any(|((of, _), task)| task.opened && of == chat);
            // The chat can also say itself that its program can't be heard.
            let entry = self.chats.of(chat).and_then(|follow| follow.held().chat());
            let waits = waits || on_screen && entry.and_then(words::trouble).is_some();
            record.unwatched = waits.then(|| record.unwatched.unwrap_or(now));
            let since = record.unwatched.map(|at| now.saturating_sub(at));
            let after = still_after(self.chats.of(chat));
            record.still = since.is_some_and(|since| since >= after);
        }
    }

    /// Notes whether the Fonso of `chat` works, by what the list says now. True
    /// when it has just come to rest.
    fn note_turn(&mut self, chat: &Key) -> bool {
        let (Some(record), Some(follow)) = (self.by.get_mut(chat), self.chats.of(chat)) else {
            return false;
        };
        // Without the entry nothing is said of it, as in a copy just read.
        let Some(state) = follow.held().chat() else {
            return false;
        };
        let activity = state.content.get("activity");
        let activity = activity.and_then(|activity| activity.get("state")?.as_str());
        let working = activity == Some("busy");
        let differs = std::mem::replace(&mut record.working, working) != working;
        record.turns += u64::from(differs);
        differs && !working
    }

    /// How often the chat began or ended a turn, and whether one runs. None until
    /// it has said so over the way it is read now.
    pub(crate) fn told_turns(&self, chat: &Key) -> Option<(u64, bool)> {
        let record = self.by.get(chat).filter(|record| record.told)?;
        Some((record.turns, record.working))
    }

    fn next(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    /// The link that was last said for a quick session's chat. One that left the
    /// screen keeps it for as long as that stands.
    fn quick_route(&self, chat: &Key) -> Option<Option<QuickLink>> {
        let named = self.quick.get(chat);
        let kept = || self.by.get(chat)?.quick.as_ref();
        named.or_else(kept).cloned()
    }

    /// Whether the follower asked to be woken at a moment that has come.
    fn is_due(&mut self) -> bool {
        match self.alarm {
            Some((at, _)) => at <= self.clock.now(),
            None => false,
        }
    }

    /// Ends everything under way for `chat`.
    fn end(&mut self, chat: &Key) {
        if let Some(record) = self.by.get_mut(chat) {
            record.told = false;
            record.water = None;
            record.early.clear();
        }
        self.waiting.retain(|waiting| waiting.chat != *chat);
        self.tasks.retain(|(of, _), task| {
            let ends = of == chat;
            if ends {
                task.handle.abort();
            }
            !ends
        });
    }

    /// The follower no longer needs `id`. A read that is out already is left
    /// alone: Chat Views answers it all the same, and until then it counts
    /// among those that are out.
    fn drop_ask(&mut self, chat: &Key, id: AskId) {
        self.waiting
            .retain(|waiting| waiting.chat != *chat || waiting.ask.id != id);
        let key = (chat.clone(), id);
        if let Some(task) = self.tasks.get_mut(&key) {
            task.dropped = true;
        }
        if let Some(record) = self.by.get_mut(chat) {
            record.early.retain(|early| early.id != id);
        }
        if self
            .tasks
            .get(&key)
            .is_some_and(|task| task.read_over.is_none())
            && let Some(watch) = self.tasks.remove(&key)
        {
            watch.handle.abort();
        }
    }

    /// Writes `chat`'s copy when its list changed since the last one.
    fn write_copy(&mut self, chat: &Key, owner: kept::Owner) {
        let (Some(shelf), Some(record), Some(follow)) =
            (&self.shelf, self.by.get_mut(chat), self.chats.of(chat))
        else {
            return;
        };
        // A worker's or a run's transcript is opened once and seldom again.
        let is_kept = owner.fonso.is_some() || is_quick(chat);
        if !record.changed || record.barred || !is_kept {
            return;
        }
        record.changed = false;
        let copy = follow.keep(kept::ENTRIES, kept::BYTES);
        if copy.is_empty() {
            return;
        }
        let (chat, now) = (chat.clone(), self.clock.wall());
        shelf.give(move |folder| folder.write(&chat, owner, &copy, now));
    }

    /// The next read to send: what somebody waits for most, then the chat they
    /// last touched, then the one asked for first.
    fn next_read(&self) -> Option<usize> {
        let out = |over: Option<&str>| {
            let reads = self
                .tasks
                .values()
                .filter_map(|task| task.read_over.as_ref());
            reads.filter(|on| on.as_deref() == over).count()
        };
        let mut best: Option<(usize, (Need, Reverse<u64>))> = None;
        for (at, waiting) in self.waiting.iter().enumerate() {
            let Some(chat) = self.by.get(&waiting.chat) else {
                continue;
            };
            let Some(route) = &chat.route else {
                continue;
            };
            let need = if self.ahead.owns(&waiting.chat, waiting.ask.id)
                && !self
                    .screens
                    .iter()
                    .any(|(_, key, sees)| key == &waiting.chat && sees.view == View::Simple)
            {
                Need::Later
            } else {
                waiting.ask.need
            };
            let rank = (need, Reverse(chat.touched));
            if best.as_ref().is_none_or(|(_, than)| rank < *than) && out(route.paired()) < READS {
                best = Some((at, rank));
            }
        }
        best.map(|(at, _)| at)
    }
}

impl Drop for Lists {
    fn drop(&mut self) {
        if let Some((_, Some(alarm))) = self.alarm.take() {
            alarm.abort();
        }
    }
}

/// Whether `chat` is a quick session's.
fn is_quick(chat: &Key) -> bool {
    listed_computer(chat).is_some()
}

/// Where the copies of chats go: a folder in this user's own cache, for the
/// person's own live windows. A window that only looks, or that draws a
/// picture, reads none and writes none, and a run that has one keeps none.
pub(crate) fn copies_folder(run: Run, a_window_only_looks: bool) -> Option<PathBuf> {
    if run.draws_pictures() || a_window_only_looks {
        return None;
    }
    run.desktop(dirs::cache_dir)
        .flatten()
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join("Alfonso").join("chats"))
}

/// What a pane reads. Each of these marks the pane as one that shows the chat.
impl Data {
    /// What there is to draw of `chat`. None until it is held, which it is a
    /// moment after a screen first showed it.
    pub(crate) fn chat_list(&self, chat: &Key) -> Option<&Follow> {
        ShownBy::of(&self.chat_lists, chat).chats.of(chat)
    }

    /// [`Self::chat_list`] for the poll. It marks nothing.
    pub(crate) fn held_chat_list(&self, chat: &Key) -> Option<&Follow> {
        ShownBy::peek(&self.chat_lists).chats.of(chat)
    }

    /// A cached page or an earlier connection can still show the chat but
    /// cannot authorize a replacement or identify an older sender.
    pub(crate) fn retry_chat(&self, chat: &Key) -> Option<&Follow> {
        let lists = ShownBy::of(&self.chat_lists, chat);
        let follow = lists.chats.of(chat)?;
        if follow.refused().is_some() || follow.trouble().is_some() {
            return None;
        }
        #[cfg(any(test, feature = "tooling"))]
        if lists.samples.contains_key(chat) {
            return Some(follow);
        }
        lists
            .tasks
            .iter()
            .any(|((of, _), task)| task.opened && of == chat)
            .then_some(follow)
    }

    /// Whether what is held of `chat` is what its watch says now. Before the
    /// watch answered it is the copy from when the chat was last read, and what
    /// it lacks is history, not news. Marks nothing.
    pub(crate) fn chat_is_current(&self, chat: &Key) -> bool {
        let lists = ShownBy::peek(&self.chat_lists);
        #[cfg(test)]
        if lists.kept_only.contains(chat) {
            return false;
        }
        #[cfg(any(test, feature = "tooling"))]
        if lists.samples.contains_key(chat) {
            return true;
        }
        lists
            .tasks
            .iter()
            .any(|((of, _), task)| task.opened && of == chat)
    }

    /// The chats that are held, by the names their lists have. Marks nothing.
    pub(crate) fn held_chat_lists(&self) -> impl Iterator<Item = &Key> {
        ShownBy::peek(&self.chat_lists).by.keys()
    }

    /// Lets go of a chat that was deleted: of its copy on disk at once, and of
    /// what is held of it as soon as no screen shows it.
    pub(crate) fn drop_deleted_chat(&mut self, chat: &Key) {
        let lists = ShownBy::quiet(&mut self.chat_lists);
        if let Some(record) = lists.by.get_mut(chat) {
            record.barred = true;
            record.gone = true;
        }
        if let Some(shelf) = &lists.shelf {
            let chat = chat.clone();
            shelf.give(move |folder| folder.remove(&chat));
        }
        self.forget_chat_lists();
    }

    /// Lets go of what is noted of chats the follower no longer holds.
    fn forget_chat_lists(&mut self) {
        let lists = ShownBy::quiet(&mut self.chat_lists);
        for (chat, _) in lists.by.iter().filter(|(_, record)| record.gone) {
            lists.chats.forget(chat);
        }
        let gone: Vec<Key> = lists
            .by
            .iter()
            .filter(|(chat, record)| !record.opening && lists.chats.of(chat).is_none())
            .map(|(chat, _)| chat.clone())
            .collect();
        for chat in gone {
            let lists = ShownBy::quiet(&mut self.chat_lists);
            lists.end(&chat);
            lists.by.remove(&chat);
            lists.finds.remove(&chat);
            ShownBy::forget(&mut self.chat_lists, &chat);
            self.forget_beside_list(&chat);
        }
    }

    #[cfg(test)]
    pub(crate) fn keeps_chat_copies(&self) -> bool {
        ShownBy::peek(&self.chat_lists).shelf.is_some()
    }

    /// Where the copy of `chat` lies, once all that was given to the disk is done.
    #[cfg(test)]
    pub(crate) fn chat_copy(&self, chat: &Key) -> PathBuf {
        let shelf = ShownBy::peek(&self.chat_lists).shelf.as_ref();
        shelf.expect("copies are kept").file(chat)
    }

    /// Whether the list has this entry, wherever it stands.
    pub(crate) fn holds_entry(&self, chat: &Key, entry: &str) -> bool {
        matches!(self.entry_kind(chat, entry), Some(Some(_)))
    }

    /// Whether everything of the chat is held as it is now, so that what isn't
    /// there isn't in the chat. Marks nothing.
    pub(crate) fn holds_all_of(&self, chat: &Key) -> bool {
        let runs = self
            .held_chat_list(chat)
            .map(|it| it.held().runs(View::Full));
        matches!(runs.as_deref(), Some([run])
            if !run.old && run.stretch.from.is_none() && run.stretch.before.is_none())
    }

    /// Whether a message of `chat` is known.
    pub(crate) fn chat_has_messages(&self, chat: &Key) -> bool {
        self.chat_list(chat).is_some_and(|it| {
            let runs = it.held().runs(View::Full);
            runs.iter()
                .any(|run| run.entries.iter().any(|entry| entry.message.is_some()))
        })
    }

    /// What the list has under this name: `Some(None)` when it was taken back,
    /// and none when the list doesn't know the name. Marks nothing.
    pub(crate) fn entry_kind(&self, chat: &Key, entry: &str) -> Option<Option<Kind>> {
        let held = self.held_chat_list(chat)?.held();
        if held.is_withdrawn(entry) {
            return Some(None);
        }
        held.entry(entry).map(|entry| Some(entry.kind))
    }

    /// The number of the last change of `chat`'s list, for whoever keeps
    /// something made from it. Marks nothing.
    pub(crate) fn chat_list_revision(&self, chat: &Key) -> u64 {
        let record = ShownBy::peek(&self.chat_lists).by.get(chat);
        record.map_or(0, |record| record.revision)
    }

    /// Whether nothing new has come to `chat` for a while although a screen
    /// shows it and there is a way to it. Marks nothing.
    pub(crate) fn chat_stands_still(&self, chat: &Key) -> bool {
        let record = ShownBy::peek(&self.chat_lists).by.get(chat);
        record.is_some_and(|record| record.still)
    }

    /// The line over the rows of `chat` while it stands still. Marks nothing.
    pub(crate) fn chat_still_words(&self, chat: &Key) -> Option<String> {
        self.chat_stands_still(chat).then(|| {
            let follow = self.held_chat_list(chat);
            let entry = follow.and_then(|follow| follow.held().chat());
            words::over_rows(
                entry,
                follow.and_then(Follow::trouble),
                sentences::Language::English,
            )
        })
    }

    /// Whether a question about `chat` can be answered soon: there is a way to it,
    /// and it hasn't been silent for a while. Marks nothing.
    pub(crate) fn chat_can_be_asked(&self, chat: &Key) -> bool {
        let lists = ShownBy::peek(&self.chat_lists);
        lists.connection(chat).is_some() && !self.chat_stands_still(chat)
    }

    /// How often the Fonso of `chat` began or ended a turn since the app holds the
    /// chat. A press that was meant for one turn is held to it by this, also when
    /// the turn ended and another began before the window was drawn again.
    pub(crate) fn chat_turns(&self, chat: &Key) -> u64 {
        let record = ShownBy::peek(&self.chat_lists).by.get(chat);
        record.map_or(0, |record| record.turns)
    }

    /// The link a quick session's chat is read over, `Some(None)` while it is
    /// away. None for any other chat.
    pub(super) fn quick_chat_route(&self, chat: &Key) -> Option<Option<QuickLink>> {
        let said = ShownBy::peek(&self.chat_lists).quick_route(chat);
        let is_quick = said.is_some() || listed_session(chat) != chat.1;
        is_quick.then(|| said.flatten().filter(|quick| quick.reached.current(self)))
    }

    /// What became of the last place somebody wanted to go to in `chat`, and
    /// which call of [`Live::find_in_chat_list`] that was.
    pub(crate) fn chat_list_found(&self, chat: &Key) -> Option<(FindId, &Found)> {
        let record = ShownBy::of(&self.chat_lists, chat).by.get(chat)?;
        record.found.as_ref().map(|(id, found)| (*id, found))
    }

    /// Whether the chat's owner lets no app read it. Then nothing of it is
    /// drawn, whatever is still held.
    pub(crate) fn chat_list_is_forbidden(&self, chat: &Key) -> bool {
        let follow = ShownBy::of(&self.chat_lists, chat).chats.of(chat);
        let refused = follow.and_then(Follow::refused);
        refused.is_some_and(words::is_forbidden)
    }

    /// Why `chat` can't be read, or why nothing new comes at the moment, in
    /// words for the person.
    pub(crate) fn chat_list_words(&self, chat: &Key) -> Option<String> {
        let lists = ShownBy::of(&self.chat_lists, chat);
        let follow = lists.chats.of(chat)?;
        let failure = follow.refused().or(follow.trouble())?;
        let own = lists.by.get(chat)?.own_words.as_ref();
        if let Some((_, words)) = own.filter(|(of, _)| of == failure) {
            return Some(words.clone());
        }
        Some(self.chat_failure_words(chat, failure))
    }

    /// [`Self::chat_list_words`] of the chat a Fonso has now. Chat Views doesn't
    /// know a new Fonso's chat before its program has made it, so nothing calls
    /// the chat gone while that may still be going on.
    pub(crate) fn fonso_chat_words(&self, chat: &Key) -> Option<String> {
        let follow = ShownBy::of(&self.chat_lists, chat).chats.of(chat)?;
        let may_come = isnt_known(follow) && !self.chat_stands_still(chat);
        (!may_come).then(|| self.chat_list_words(chat)).flatten()
    }

    /// Whether the way to `chat` was lost and nothing has answered since. The follower
    /// itself says nothing of it: a chat with rows shows them meanwhile.
    pub(super) fn chat_way_lost(&self, chat: &Key) -> bool {
        let lists = ShownBy::of(&self.chat_lists, chat);
        lists.by.get(chat).is_some_and(|record| record.lost)
    }

    /// What the person reads about a call for `chat` that failed.
    pub(crate) fn chat_failure_words(&self, chat: &Key, failure: &Failure) -> String {
        let lists = ShownBy::of(&self.chat_lists, chat);
        let route = lists.by.get(chat).and_then(|record| record.route.as_ref());
        let agent = self.chat_agent(chat);
        let paired = match (agent, route) {
            (Some(agent), _) => self.read_from(agent),
            (None, Some(route)) if !matches!(route.by, By::Here(_)) => route.paired(),
            (None, _) => None,
        };
        let computer = match (agent, paired) {
            (Some(agent), paired) => self.serving_name(agent, paired),
            (None, Some(paired)) => self.computer_label(paired).map(Cow::Borrowed),
            (None, None) => self.this_label().map(Cow::Borrowed),
        };
        let computer = computer.as_deref().unwrap_or(match paired {
            Some(_) => "the other computer",
            None => "this computer",
        });
        let fonso = agent.and_then(|agent| self.fleet.name(agent));
        words::words(
            failure,
            words::Names {
                fonso: fonso.unwrap_or("This chat"),
                computer,
            },
            sentences::Language::English,
        )
    }
}

impl Data {
    /// Keeps copies of the chats in `folder`, or none at all
    /// ([`copies_folder`]).
    pub(crate) fn keep_chat_lists_in(&mut self, folder: Option<&Path>) {
        let lists = ShownBy::quiet(&mut self.chat_lists);
        let same = match (&lists.shelf, folder) {
            (Some(shelf), Some(folder)) => shelf.is_at(folder),
            (None, None) => true,
            _ => false,
        };
        if !same {
            lists.shelf = folder.map(|folder| kept::Shelf::open(folder.to_owned()));
        }
    }

    /// Asks for `chat` once more, if it was refused. A refusal holds for as long as
    /// the same panes show the chat. So this is for when something says that the
    /// answer may be another one: its Fonso is back from the archive, or the way to
    /// the chat is new.
    pub(super) fn ask_refused_chat_again(&mut self, chat: &Key) {
        let lists = ShownBy::quiet(&mut self.chat_lists);
        let follow = lists.chats.of(chat);
        let refused = follow.is_some_and(|follow| follow.refused().is_some());
        if refused && !lists.again.contains(chat) {
            lists.again.push(chat.clone());
        }
    }

    /// The Fonso of `chat` is back from the archive: from this one, where that is
    /// known.
    pub(super) fn chat_is_back(&mut self, chat: &Key, from: Option<&str>) {
        self.ask_refused_chat_again(chat);
        // What is read beside the list, and whoever sends, go by a refusal of their
        // own.
        ShownBy::apply_key(&mut self.refusals, chat, |refusals| {
            let archive = from.or(refusals.archive_of(chat)).map(str::to_owned);
            archive.is_some_and(|archive| refusals.clear_archive(chat, &archive))
        });
    }

    /// Whether `fonso` is archived. None while nobody surely knows where it lives.
    fn is_archived(&self, fonso: Option<&str>) -> Option<bool> {
        let places = &ShownBy::peek(&self.places).by_agent;
        let place = fonso.and_then(|fonso| places.get(fonso));
        let place = place.filter(|place| !place.stale)?;
        Some(place.is_archived())
    }

    /// Whose chat it is, as far as that is known or was.
    fn whose_chat(&self, chat: &Key) -> Option<&str> {
        let record = ShownBy::peek(&self.chat_lists).by.get(chat);
        let known = record.and_then(|record| record.fonso.as_deref());
        self.chat_agent(chat).or(known)
    }

    /// Both complete fleet lists have stopped naming the known owner. A
    /// failure from Chat Views, or a Fonso missing from only one list, says
    /// nothing about whether an unseen chat should still be kept up to date.
    fn owner_no_longer_listed(&self, chat: &Key) -> bool {
        !is_quick(chat)
            && self.fleet.read
            && self.residences.read
            && self.whose_chat(chat).is_some_and(|agent| {
                !self.fleet.agents.contains_key(agent)
                    && !self.residences.rows.contains_key(agent)
                    && !self.elsewhere(agent)
                    && self.is_archived(Some(agent)) != Some(true)
            })
    }

    fn chat_list_inputs(&self, connected: bool) -> Inputs {
        (
            [
                ShownBy::version(&self.places),
                ShownBy::version(&self.residences),
                ShownBy::version(&self.sessions),
                ShownBy::version(&self.details),
                ShownBy::version(&self.bindings),
                Shown::version(&self.fleet),
                self.links.revision(),
            ],
            self.sign_ins_transport_epoch,
            connected,
        )
    }

    /// Whose chat it is, for its copy. The transcripts of a Fonso's workers count
    /// as its chats elsewhere. Here only the one it lives in does.
    fn chat_list_owner(&self, chat: &Key) -> kept::Owner {
        let lives_in = |fonso: &&str| self.chat_of(fonso).as_ref() == Some(chat);
        let fonso = self.whose_chat(chat).filter(lives_in);
        let record = ShownBy::peek(&self.chat_lists).by.get(chat);
        let route = record.and_then(|record| record.route.as_ref());
        // A quick session's own computer is known only while there is a way to it.
        let is_away = || is_quick(chat) && route.is_none_or(|route| route.paired().is_some());
        kept::Owner {
            paired: fonso.map_or_else(is_away, |fonso| self.elsewhere(fonso)),
            fonso: fonso.map(str::to_owned),
        }
    }

    /// Says whether this app is in no account. Without one it has no paired
    /// computers, so the copies of the chats it read from them go, and none is
    /// written until one of them can be read again.
    pub(crate) fn chats_without_account(&mut self, none: bool) {
        let lists = ShownBy::peek(&self.chat_lists);
        if lists.no_account == none || lists.shelf.is_none() {
            return;
        }
        let chats = lists.by.keys().filter(|_| none);
        let away: Vec<Key> = chats
            .filter(|chat| self.chat_list_owner(chat).paired)
            .cloned()
            .collect();
        let lists = ShownBy::quiet(&mut self.chat_lists);
        lists.no_account = none;
        for chat in away {
            if let Some(record) = lists.by.get_mut(&chat) {
                record.barred = true;
            }
        }
        if let Some(shelf) = lists.shelf.as_ref().filter(|_| none) {
            shelf.give(kept::Folder::remove_paired);
        }
    }

    /// Writes what is held of `chat` to its copy, if that changed since.
    pub(crate) fn write_chat_copy(&mut self, chat: &Key) {
        let owner = self.chat_list_owner(chat);
        ShownBy::quiet(&mut self.chat_lists).write_copy(chat, owner);
    }
}

impl Live {
    /// Reads the chats in `screens`, which is all that every window shows
    /// now. `quick` has the link of each quick session among them; any other
    /// chat is read where its Fonso lives. Called in each poll: when nothing
    /// is different from the last one, it only compares.
    pub(crate) fn show_chat_lists(
        &self,
        data: &mut Data,
        screens: &[(Screen, Key, Sees)],
        quick: &QuickRoutes,
        ahead: Option<AheadScreens<'_>>,
    ) {
        let inputs = data.chat_list_inputs(self.here_conn().is_some());
        let lists = ShownBy::quiet(&mut data.chat_lists);
        let routes_stay = lists.seen == Some(inputs) && same_routes(&lists.quick, quick);
        let screens_changed = lists.screens != screens;
        let nothing_waits = lists.arrived.is_empty() && lists.again.is_empty();
        let due = lists.is_due();
        if !routes_stay {
            lists.quick.clone_from(quick);
            self.reroute_chat_lists(data, screens, false);
            self.sweep_chat_copies(data);
            // Asking for a Fonso's route can decide where it is read, which
            // is no reason to work the routes out again.
            let inputs = data.chat_list_inputs(self.here_conn().is_some());
            ShownBy::quiet(&mut data.chat_lists).seen = Some(inputs);
        } else if screens_changed {
            self.reroute_chat_lists(data, screens, true);
        }
        if !routes_stay || screens_changed || !nothing_waits || due {
            self.leave_refused_chats(data);
            if ShownBy::peek(&data.chat_lists).screens != screens {
                self.rescreen_chat_lists(data, screens);
            }
            self.tick_chat_lists(data);
        }
        self.read_chat_ahead(data, ahead);
    }

    /// Goes to a place in `chat`. What became of it is said by
    /// [`Data::chat_list_found`] under the number returned here.
    pub(crate) fn find_in_chat_list(&self, data: &mut Data, chat: &Key, target: Target) -> FindId {
        let lists = ShownBy::quiet(&mut data.chat_lists);
        let id = FindId(lists.next());
        lists.finds.insert(chat.clone(), (id, target));
        self.go_to_finds(data, chat);
        self.tick_chat_lists(data);
        id
    }

    /// Only a withdrawal goes out, over the same connection which still holds
    /// the named chat. The reply’s `stays` map says why each message could
    /// not be withdrawn, including one that was already delivered.
    pub(crate) fn withdraw_waiting(
        &self,
        data: &mut Data,
        agent: &str,
        chat: &Key,
        id: &str,
        then: impl FnOnce(alfonso_core::wire::outbox::withdrawal::Outcome) + Send + 'static,
    ) -> bool {
        use alfonso_core::wire::outbox::withdrawal::Outcome;
        let write = if listed_computer(chat).is_some() {
            let chats = &data.quick_sessions.chats;
            let Some(route) = chats.listed(chat).and_then(|key| chats.held_route(key)) else {
                return false;
            };
            if !route.current(data) {
                return false;
            }
            Write::new(route.conn, Default::default())
        } else {
            if data.chat_of(agent).as_ref() != Some(chat) || data.chat_agent(chat) != Some(agent) {
                return false;
            }
            let Some(write) = self.write_to(data, agent) else {
                return false;
            };
            write
        };
        let params =
            serde_json::json!({"harness": chat.0, "session": listed_session(chat), "ids": [id]});
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let result = write
                .call(Op::OccipitalChatTakeBack, &params, call_options())
                .await;
            let outcome = match result {
                Ok(bytes) => String::from_utf8(bytes).map_or(Outcome::Unknown, Outcome::Answered),
                Err(error) => {
                    log_line!("chat list: taking a message back: {error}");
                    Outcome::Unknown
                }
            };
            out.change(move |_| then(outcome));
        });
        true
    }

    /// Takes back the messages `ids` in `chat`, which were refused or may never
    /// have arrived, and hands `then` the names of those that are gone. The
    /// list itself loses them by its watch, like everything that goes.
    ///
    /// A write: only for a press that the window's input gate let through.
    /// False when nothing was sent, because there is no way to the chat now;
    /// `then` isn't called.
    pub(crate) fn take_back_in_chat_list(
        &self,
        data: &mut Data,
        chat: &Key,
        ids: Vec<String>,
        then: impl FnOnce(&mut Data, Result<Vec<String>, Failure>) + Send + 'static,
    ) -> bool {
        let lists = ShownBy::peek(&data.chat_lists);
        let Some(route) = lists.by.get(chat).and_then(|chat| chat.route.as_ref()) else {
            return false;
        };
        let conn = route.conn.clone();
        let write = match data.chat_agent(chat).map(str::to_owned) {
            // Stopped when the Fonso moves before it is sent.
            Some(agent) => self.write_to(data, &agent),
            None if listed_computer(chat).is_some() => {
                let sessions = &data.quick_sessions.chats;
                sessions
                    .listed(chat)
                    .and_then(|chat| sessions.held_route(chat))
                    .filter(|route| route.current(data))
                    .map(|route| Write::new(route.conn, Default::default()))
            }
            None => Some(Write::new(conn, Default::default())),
        };
        let Some(write) = write else {
            return false;
        };
        let (out, chat) = (self.out.clone(), chat.clone());
        self.runtime.spawn(async move {
            let taken = take_back(&write, &chat, &ids).await;
            out.change(move |data| then(data, taken));
        });
        true
    }

    /// Takes in what the watches and reads brought, does what is due, and
    /// sends the reads whose turn it is. Called whenever something arrived,
    /// the follower's own alarm included.
    pub(crate) fn tick_chat_lists(&self, data: &mut Data) {
        let lists = ShownBy::quiet(&mut data.chat_lists);
        for arrived in std::mem::take(&mut lists.arrived) {
            match arrived {
                Arrived::Kept(chat, copy) => self.open_chat_list(data, &chat, copy),
                Arrived::Said {
                    chat,
                    id,
                    task,
                    event,
                    trouble,
                    timing,
                } => {
                    let key = (chat, id);
                    let was_ahead = ShownBy::peek(&data.chat_lists).ahead.owns(&key.0, id);
                    let speculative_failure = was_ahead
                        && match &event {
                            Event::Answer(_, Ok(bytes)) => wire::answer(bytes).is_err(),
                            Event::Answer(_, Err(_)) => true,
                            _ => false,
                        };
                    let ahead = self.finish_ahead_read(data, &key, &event, speculative_failure);
                    let lists = ShownBy::quiet(&mut data.chat_lists);
                    if lists.tasks.get(&key).is_none_or(|open| open.number != task) {
                        continue;
                    }
                    let is_notice = matches!(event, Event::Notice(..));
                    let trace = lists.trace(&key, &event, timing, was_ahead);
                    if !is_notice {
                        lists.tasks.remove(&key);
                    }
                    let chat = &key.0;
                    let event = if ahead && speculative_failure {
                        // A speculative failure says nothing about whether the visible chat can be read.
                        Event::Answer(id, Err(Failure::Other("read ahead ended".into())))
                    } else {
                        lists.heard(chat, trouble);
                        event
                    };
                    let now = lists.clock.now();
                    let steps = lists.chats.handle(chat, event, now);
                    let copied_early = lists.note_trace(chat, trace, &steps);
                    let follow = lists.chats.of(chat);
                    let fails = follow.is_some_and(|follow| follow.trouble().is_some());
                    if let Some(watch) = lists.tasks.get_mut(&key) {
                        watch.opened |= !fails;
                    }
                    self.do_chat_steps(data, steps);
                    if was_ahead || copied_early {
                        data.write_chat_copy(chat);
                    }
                    let lists = ShownBy::quiet(&mut data.chat_lists);
                    if let Some(record) = lists.by.get_mut(chat) {
                        record.told |= is_notice;
                    }
                }
            }
        }
        let lists = ShownBy::quiet(&mut data.chat_lists);
        if lists.is_due() {
            let now = lists.clock.now();
            let due: Vec<Key> = lists
                .by
                .iter_mut()
                .filter(|(_, chat)| chat.wake_at.is_some_and(|at| at <= now))
                .map(|(key, chat)| {
                    chat.wake_at = None;
                    key.clone()
                })
                .collect();
            for chat in lists.most_needed_first(due) {
                let steps =
                    ShownBy::quiet(&mut data.chat_lists)
                        .chats
                        .handle(&chat, Event::Tick, now);
                self.do_chat_steps(data, steps);
            }
        }
        let lists = ShownBy::quiet(&mut data.chat_lists);
        let now = lists.clock.now();
        let cut = lists.chats.cut_unseen(now);
        self.do_chat_steps(data, cut);
        self.send_chat_reads(data);
        // This marks nothing: each poll ends with comparing what every pane says
        // over its chat, and draws the ones that say something else now.
        ShownBy::quiet(&mut data.chat_lists).note_still();
        self.set_chat_alarm(data);
    }

    /// Tells the follower of every chat whose route is another one now. Only
    /// chats with unlisted owners change routes as screens leave or show them.
    fn reroute_chat_lists(
        &self,
        data: &mut Data,
        screens: &[(Screen, Key, Sees)],
        visibility_only: bool,
    ) {
        let lists = ShownBy::peek(&data.chat_lists);
        let shown = |chat: &Key| screens.iter().any(|(_, shows, _)| shows == chat);
        let chats = lists.by.keys().filter(|chat| {
            !visibility_only
                || (lists.is_on_screen(chat) != shown(chat) && data.owner_no_longer_listed(chat))
        });
        let chats = lists.most_needed_first(chats.cloned().collect());
        for chat in chats {
            // Recent chats normally keep following while out of sight. Put
            // this one aside until its owner is listed or a reader shows it.
            let route = if !shown(&chat) && data.owner_no_longer_listed(&chat) {
                None
            } else {
                self.chat_list_route(data, &chat)
            };
            let quick = ShownBy::peek(&data.chat_lists).quick.get(&chat).cloned();
            let fonso = data.whose_chat(&chat).map(str::to_owned);
            let archived = data.is_archived(fonso.as_deref());
            let lists = ShownBy::quiet(&mut data.chat_lists);
            let Some(record) = lists.by.get_mut(&chat) else {
                continue;
            };
            record.fonso = fonso;
            let was_archived = record.archived;
            record.archived = archived.unwrap_or(was_archived);
            let is_back = was_archived && !record.archived;
            if quick.is_some() {
                record.quick = quick;
            }
            let (had, has) = (record.route.is_some(), route.is_some());
            let stays = match (&record.route, &route) {
                (Some(old), Some(new)) => old.is(new),
                (None, None) => true,
                _ => false,
            };
            record.route = route;
            record.lost |= had && !has;
            if is_back {
                data.chat_is_back(&chat, None);
            }
            if stays {
                continue;
            }
            let lists = ShownBy::quiet(&mut data.chat_lists);
            lists.end(&chat);
            let now = lists.clock.now();
            for (tell, there) in [(had, false), (has, true)] {
                if tell {
                    let steps = ShownBy::quiet(&mut data.chat_lists).chats.handle(
                        &chat,
                        Event::Connection(there),
                        now,
                    );
                    self.do_chat_steps(data, steps);
                }
            }
            if has {
                data.ask_refused_chat_again(&chat);
            }
        }
    }

    /// Asks again for the chats that were refused and that something was heard of
    /// since. [`Follow`] asks for a refused chat only when a screen begins to show
    /// it. So the screens leave these chats here, and begin to show them anew when
    /// the windows say what they show, later in the same poll.
    fn leave_refused_chats(&self, data: &mut Data) {
        let lists = ShownBy::quiet(&mut data.chat_lists);
        let again = std::mem::take(&mut lists.again);
        let now = lists.clock.now();
        let left = lists
            .screens
            .extract_if(.., |(_, chat, _)| again.contains(chat));
        let left: Vec<Screen> = left.map(|(screen, ..)| screen).collect();
        for screen in left {
            let lists = ShownBy::quiet(&mut data.chat_lists);
            let steps = lists.chats.leave(screen, now);
            self.do_chat_steps(data, steps);
        }
    }

    /// Where `chat` is read; none while there is no way to it.
    fn chat_list_route(&self, data: &mut Data, chat: &Key) -> Option<Route> {
        if let Some(quick) = data.quick_chat_route(chat) {
            let quick = quick?;
            return Some(Route {
                conn: quick.reached.conn.clone(),
                by: By::Quick(Box::new(quick)),
            });
        }
        let reached = self.reach_chat(data, chat)?;
        let away = reached.agent().filter(|agent| data.elsewhere(agent));
        let by = match away {
            Some(agent) => By::Paired(data.binding_number(agent)?),
            // The daemon's connection is down, and comes back by itself.
            None if data.sign_ins_transport_epoch == Some(0) => return None,
            None => By::Here(data.sign_ins_transport_epoch),
        };
        Some(Route {
            conn: reached.conn,
            by,
        })
    }

    /// Tells the follower what the screens show that they didn't before.
    fn rescreen_chat_lists(&self, data: &mut Data, screens: &[(Screen, Key, Sees)]) {
        let lists = ShownBy::quiet(&mut data.chat_lists);
        let before = std::mem::replace(&mut lists.screens, screens.to_vec());
        let now = lists.clock.now();
        if let Some(active) = &lists.ahead.active
            && !screens.iter().any(|(_, key, _)| key == &active.chat)
        {
            // The real screen must leave last: it decides the order in which watches are kept.
            self.leave_chat_ahead(data);
        }
        for (screen, chat, _) in &before {
            if screens
                .iter()
                .any(|(at, shows, _)| (at, shows) == (screen, chat))
            {
                continue;
            }
            let steps = ShownBy::quiet(&mut data.chat_lists)
                .chats
                .leave(*screen, now);
            self.do_chat_steps(data, steps);
            if !screens.iter().any(|(_, shows, _)| shows == chat) {
                data.write_chat_copy(chat);
            }
        }
        for shown in screens {
            if before.contains(shown) {
                continue;
            }
            let (screen, chat, sees) = shown;
            self.know_chat_list(data, chat);
            let lists = ShownBy::quiet(&mut data.chat_lists);
            let touched = lists.next();
            if let Some(record) = lists.by.get_mut(chat) {
                record.touched = touched;
                if !before.iter().any(|(_, key, _)| key == chat) {
                    record.visit = touched;
                }
            }
            if lists.chats.of(chat).is_some() {
                let steps = lists.chats.show(*screen, chat, sees.clone(), || None, now);
                self.do_chat_steps(data, steps);
            } else {
                self.look_for_copy(data, chat);
            }
        }
        data.forget_chat_lists();
    }

    /// Notes a chat that a screen shows for the first time.
    fn know_chat_list(&self, data: &mut Data, chat: &Key) {
        if ShownBy::peek(&data.chat_lists).by.contains_key(chat) {
            return;
        }
        let route = self.chat_list_route(data, chat);
        let fonso = data.whose_chat(chat).map(str::to_owned);
        let archived = data.is_archived(fonso.as_deref()).unwrap_or_default();
        let lists = ShownBy::quiet(&mut data.chat_lists);
        let quick = lists.quick.get(chat).cloned();
        let record = Chat {
            fonso,
            archived,
            ..Chat::new(route, quick)
        };
        lists.by.insert(chat.clone(), record);
    }

    /// Looks for the copy of a chat that isn't held, away from the window's
    /// thread, and opens the chat once that is done.
    fn look_for_copy(&self, data: &mut Data, chat: &Key) {
        let lists = ShownBy::quiet(&mut data.chat_lists);
        let Some(record) = lists.by.get_mut(chat).filter(|record| !record.opening) else {
            return;
        };
        record.opening = true;
        let now = lists.clock.wall();
        let looks = lists.shelf.as_ref().is_some_and(|shelf| {
            let (out, chat) = (self.out.clone(), chat.clone());
            shelf.give(move |folder| {
                let copy = folder.read(&chat, now).map(Box::new);
                out.change(move |data| data.chat_list_arrived(Arrived::Kept(chat, copy)));
            })
        });
        if !looks {
            self.open_chat_list(data, chat, None);
        }
    }

    /// Shows a chat to the follower for the first time, on every screen that
    /// has it by now, with what is kept of it.
    fn open_chat_list(&self, data: &mut Data, chat: &Key, copy: Option<Box<Held>>) {
        let lists = ShownBy::quiet(&mut data.chat_lists);
        let Some(record) = lists.by.get_mut(chat).filter(|record| record.opening) else {
            return;
        };
        record.opening = false;
        let there = record.route.is_some();
        let screens: Vec<(Screen, Sees)> = lists
            .screens
            .iter()
            .filter(|(_, shows, _)| shows == chat)
            .map(|(screen, _, sees)| (*screen, sees.clone()))
            .collect();
        let now = lists.clock.now();
        let (mut copy, mut opened) = (copy, false);
        for (screen, sees) in screens {
            let steps = ShownBy::quiet(&mut data.chat_lists).chats.show(
                screen,
                chat,
                sees,
                || copy.take().map(|copy| *copy),
                now,
            );
            // It was asked for before the follower knows that there is no way
            // to it, so nothing of that is sent.
            self.do_chat_steps(data, steps);
            if !std::mem::replace(&mut opened, true) && !there {
                let steps = ShownBy::quiet(&mut data.chat_lists).chats.handle(
                    chat,
                    Event::Connection(false),
                    now,
                );
                self.do_chat_steps(data, steps);
            }
        }
        // A pane that waited for the chat draws it now, even if the follower
        // has nothing to say about it.
        ShownBy::apply_key(&mut data.chat_lists, chat, |_| opened);
        self.go_to_finds(data, chat);
        data.forget_chat_lists();
    }

    /// Hands on the place somebody wants to go to in `chat`, once it is held.
    fn go_to_finds(&self, data: &mut Data, chat: &Key) {
        let lists = ShownBy::quiet(&mut data.chat_lists);
        if lists.chats.of(chat).is_none() {
            return;
        }
        let (Some((id, target)), Some(record)) = (lists.finds.remove(chat), lists.by.get_mut(chat))
        else {
            return;
        };
        record.finding = Some(id);
        let now = lists.clock.now();
        let steps = lists.chats.handle(chat, Event::Find(target), now);
        self.do_chat_steps(data, steps);
    }

    /// Does what the follower says.
    fn do_chat_steps(&self, data: &mut Data, steps: Vec<Step>) {
        data.chat_drawn.answered(&steps, now_ms());
        for Step { chat, output } in steps {
            for line in output.log {
                // The follower doesn't know which chat it is about.
                let line = line.strip_prefix("chat list: ").unwrap_or(&line);
                log_line!("chat list: {}: {line}", listed_session(&chat));
            }
            let lists = ShownBy::quiet(&mut data.chat_lists);
            for id in output.drop {
                lists.drop_ask(&chat, id);
            }
            let found = output.found.is_some();
            if let Some(record) = lists.by.get_mut(&chat) {
                record.wake_at = output.wake_at;
                record.found = match (output.found, record.finding) {
                    (Some(found), Some(id)) => Some((id, found)),
                    _ => record.found.take(),
                };
            }
            for ask in output.asks {
                match ask.what {
                    What::Watch { .. } => self.open_chat_watch(data, &chat, ask),
                    What::Read { .. } => {
                        let chat = chat.clone();
                        let lists = ShownBy::quiet(&mut data.chat_lists);
                        lists.waiting.push(Waiting {
                            chat,
                            ask,
                            since: Instant::now(),
                        });
                    }
                }
            }
            if output.draw {
                self.chat_list_changed(data, &chat);
                data.follow_refusal(&chat);
            }
            ShownBy::apply_key(&mut data.chat_lists, &chat, |_| output.draw || found);
        }
    }

    /// Writes the chat's copy when its Fonso has just come to rest.
    fn chat_list_changed(&self, data: &mut Data, chat: &Key) {
        let lists = ShownBy::quiet(&mut data.chat_lists);
        let Some(record) = lists.by.get_mut(chat) else {
            return;
        };
        record.changed = true;
        record.revision += 1;
        if lists.note_turn(chat) {
            data.write_chat_copy(chat);
        }
    }

    /// Sends the reads whose turn it is.
    fn send_chat_reads(&self, data: &mut Data) {
        loop {
            let lists = ShownBy::quiet(&mut data.chat_lists);
            let Some(at) = lists.next_read() else {
                return;
            };
            let Waiting { chat, ask, since } = lists.waiting.remove(at);
            let Some(route) = lists.by.get(&chat).and_then(|chat| chat.route.as_ref()) else {
                continue;
            };
            let conn = route.conn.clone();
            let over = route.paired().map(str::to_owned);
            let options = match over {
                Some(_) => full_read_options(),
                None => call_options(),
            };
            let (op, params) = request(&chat, &ask.what);
            let number = lists.next();
            let told = Told::new(&self.out, &chat, ask.id, number);
            let read = self.runtime.spawn(async move {
                let sent = Instant::now();
                let answer = conn.call(op, &params, options).await;
                told.end(
                    answer,
                    Event::Answer,
                    Some(timing::Turnaround::new(since, sent)),
                );
            });
            lists.tasks.insert(
                (chat, ask.id),
                Task {
                    number,
                    read_over: Some(over),
                    opened: false,
                    dropped: false,
                    what: ask.what,
                    handle: read.abort_handle(),
                },
            );
        }
    }

    fn open_chat_watch(&self, data: &mut Data, chat: &Key, ask: Ask) {
        let lists = ShownBy::quiet(&mut data.chat_lists);
        let Some(route) = lists.by.get(chat).and_then(|chat| chat.route.as_ref()) else {
            return;
        };
        let conn = route.conn.clone();
        let (op, params) = request(chat, &ask.what);
        let number = lists.next();
        let what = ask.what.clone();
        let told = Told::new(&self.out, chat, ask.id, number);
        let watch = self.runtime.spawn(async move {
            let sent = Instant::now();
            let options = SubscribeOptions {
                event_buffer: NOTICES,
                ..Default::default()
            };
            // Opening succeeds before Chat Views has looked at the request:
            // a refusal is how the watch ends.
            let ended = match conn.watch(op, &params, options).await {
                Ok(mut watch) => {
                    let mut first = true;
                    while let Some(notice) = watch.next().await {
                        if std::mem::take(&mut first) {
                            timing::note_watch(&told.chat, &what, sent, &notice);
                        }
                        if !told.tell(Event::Notice(told.id, notice), None, None) {
                            return;
                        }
                    }
                    watch.ended().await
                }
                Err(error) => Err(error),
            };
            told.end(ended, Event::Ended, None);
        });
        lists.tasks.insert(
            (chat.clone(), ask.id),
            Task {
                number,
                read_over: None,
                opened: false,
                dropped: false,
                what: ask.what,
                handle: watch.abort_handle(),
            },
        );
    }

    /// Has the window woken when the follower next has something to do.
    fn set_chat_alarm(&self, data: &mut Data) {
        let lists = ShownBy::quiet(&mut data.chat_lists);
        let next = lists.by.iter().flat_map(|(key, chat)| {
            let still = chat.unwatched.filter(|_| !chat.still);
            let still = still.map(|since| since + still_after(lists.chats.of(key)));
            chat.wake_at.into_iter().chain(still)
        });
        let next = next.min();
        let next = next.into_iter().chain(lists.ahead.due).min();
        match (&lists.alarm, next) {
            (None, None) => return,
            (Some((at, Some(_))), Some(next)) if *at == next => return,
            _ => {}
        }
        if let Some((_, Some(alarm))) = lists.alarm.take() {
            alarm.abort();
        }
        let Some(at) = next else {
            return;
        };
        // A moment later than asked, so that the time has surely come.
        let wait = Duration::from_millis(at.saturating_sub(lists.clock.now()) + 1);
        let out = self.out.clone();
        let alarm = self.runtime.spawn(async move {
            tokio::time::sleep(wait).await;
            out.change(|data| {
                if let Some((_, alarm)) = &mut ShownBy::quiet(&mut data.chat_lists).alarm {
                    *alarm = None;
                }
            });
        });
        lists.alarm = Some((at, Some(alarm.abort_handle())));
    }

    /// Once after a start, when the whole fleet was read: lets go of the
    /// copies of chats whose Fonso is gone.
    fn sweep_chat_copies(&self, data: &mut Data) {
        if ShownBy::peek(&data.chat_lists).swept || !data.fleet.read || !data.residences.read {
            return;
        }
        let fonsos: HashSet<String> = data
            .fleet
            .agents
            .keys()
            .chain(data.residences.rows.keys())
            .chain(data.places.by_agent.keys())
            .cloned()
            .collect();
        let lists = ShownBy::quiet(&mut data.chat_lists);
        let now = lists.clock.wall();
        if let Some(shelf) = &lists.shelf {
            lists.swept = shelf.give(move |folder| folder.sweep(&fonsos, now));
        }
    }
}

impl Data {
    fn chat_list_arrived(&mut self, arrived: Arrived) {
        ShownBy::quiet(&mut self.chat_lists).arrived.push(arrived);
    }
}

impl Lists {
    /// Notes what a watch or a read said about the chat besides its words:
    /// that it works, or why it doesn't.
    fn heard(&mut self, chat: &Key, trouble: Option<Box<Trouble>>) {
        let Some(record) = self.by.get_mut(chat) else {
            return;
        };
        let Some(trouble) = trouble else {
            record.barred = false;
            record.lost = false;
            return;
        };
        let Trouble {
            failure,
            words: own,
        } = *trouble;
        if words::is_gone(&failure) || words::is_forbidden(&failure) {
            record.barred = true;
            if let Some(shelf) = &self.shelf {
                let chat = chat.clone();
                shelf.give(move |folder| folder.remove(&chat));
            }
        }
        record.own_words = own.map(|own| (failure, own));
    }
}

/// The way of one watch or read to the window's thread.
struct Told {
    out: Out,
    chat: Key,
    id: AskId,
    task: u64,
}

impl Told {
    fn new(out: &Out, chat: &Key, id: AskId, task: u64) -> Self {
        Self {
            out: out.clone(),
            chat: chat.clone(),
            id,
            task,
        }
    }

    /// False once the window is gone.
    fn tell(
        &self,
        event: Event,
        trouble: Option<Box<Trouble>>,
        timing: Option<timing::Turnaround>,
    ) -> bool {
        let arrived = Arrived::Said {
            chat: self.chat.clone(),
            id: self.id,
            task: self.task,
            event,
            trouble,
            timing,
        };
        self.out.change(move |data| data.chat_list_arrived(arrived))
    }

    fn end<T>(
        &self,
        result: Result<T, CallError>,
        event: impl FnOnce(AskId, Result<T, Failure>) -> Event,
        timing: Option<timing::Turnaround>,
    ) {
        let (result, trouble) = match result {
            Ok(answer) => (Ok(answer), None),
            Err(error) => {
                let (failure, words) = chat_list_failure(&error);
                let trouble = Trouble {
                    failure: failure.clone(),
                    words,
                };
                (Err(failure), Some(Box::new(trouble)))
            }
        };
        self.tell(event(self.id, result), trouble, timing);
    }
}

/// The most messages one request can take back.
const TAKEN_BACK: usize = 100;

async fn take_back(write: &Write, chat: &Key, ids: &[String]) -> Result<Vec<String>, Failure> {
    #[derive(serde::Deserialize)]
    struct Reply {
        gone: Vec<String>,
    }
    let op = Op::OccipitalChatTakeBack;
    let mut gone = Vec::new();
    for ids in ids.chunks(TAKEN_BACK) {
        let params =
            serde_json::json!({"harness": chat.0, "session": listed_session(chat), "ids": ids});
        let reply = write
            .call(op, &params, call_options())
            .await
            .map_err(|error| {
                let session = listed_session(chat);
                log_line!("chat list: {session}: {}: {error}", op.name());
                chat_list_failure(&error).0
            })?;
        let reply = result_or_bare(&reply).and_then(serde_json::from_value::<Reply>);
        gone.extend(
            reply
                .map_err(|error| Failure::Other(error.to_string()))?
                .gone,
        );
    }
    Ok(gone)
}

/// What to send for one of the follower's questions about `chat`.
pub(super) fn request(chat: &Key, what: &What) -> (Op, serde_json::Map<String, serde_json::Value>) {
    let (name, mut params) = wire::request(what);
    params.insert("harness".into(), chat.0.as_str().into());
    params.insert("session".into(), listed_session(chat).into());
    let op = match what {
        What::Watch { .. } => Op::OccipitalChatWatch,
        What::Read { .. } => Op::OccipitalChatRead,
    };
    debug_assert_eq!(op.name(), name);
    (op, params)
}

fn same_routes(one: &QuickRoutes, other: &QuickRoutes) -> bool {
    one.len() == other.len()
        && one
            .iter()
            .all(|(chat, route)| match (route, other.get(chat)) {
                (Some(route), Some(Some(other))) => route.goes_on(other),
                (None, Some(None)) => true,
                _ => false,
            })
}
