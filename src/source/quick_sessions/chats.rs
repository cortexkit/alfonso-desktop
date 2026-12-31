//! Quick sessions' chats in the app, each known by its whole
//! [`QuickChatKey`] (the computer that owns it, and the runner, harness and
//! session its row names), never by its harness and session alone.
//!
//! A window shows a quick session's chat after a press on its row
//! ([`super::area::open_chat`]), which takes the chat's key from the decoded
//! row the Sessions list holds for that row's computer: never from the model
//! picked now, an Alfonso's binding or another computer's row. The chat is
//! read and written only while that very row is proved to name it
//! ([`super::proof`]).
//!
//! Its messages are a list like any other chat's (`source/chat_list.rs`), held
//! under a name that has its computer in it ([`QuickChatKey::listed`]) and read
//! over the link proven for that computer. While there is no such link the chat
//! is away and what is held of it stays. Kept here, under the chat's whole key:
//!
//! - what its details say it lets this app do ([`details`]);
//! - each window's unsent words and files for it, with a revision every
//!   edit raises ([`DraftRevision`]). Only the draft survives a restart, never
//!   the press or its authority;
//! - each message pressed for and not yet settled ([`PendingSend`]): its
//!   attempt, the revision its words came from and the route it was
//!   reviewed on, and how far its press got, step by step ([`send`]). A
//!   changed route or the session's removal settles it. Once the window
//!   that pressed shows something else, or the row's proof goes, no further
//!   step of it goes ([`Chats::departed`], [`Chats::withdraw`]). Nothing is
//!   ever sent again on its own;
//! - each message its computer took, until the chat's list has it ([`sent`]);
//! - Stop's hold and the stop it sends ([`stop`]).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};

use alfonso_chat::list::follow::Follow;
use alfonso_chat::list::words;
use alfonso_core::attachments::Staged;
use alfonso_core::chat_levels::Level;
use alfonso_core::drafts::Draft as Words;
use alfonso_core::panes::chat_files::ChatFiles;
use alfonso_core::panes::quick_sessions::{OwnerKey, Retired, RowKey};
use alfonso_core::wire::outbox::Outbox;
use alfonso_core::wire::quick_chat::{QuickChatKey, listed_session};
use alfonso_core::wire::quick_sessions::Row;
use alfonso_core::wire::transcript::Key;
use rune::TextEdit;

use super::{App, Which, area, proof};
use crate::shown::Shown;
use crate::source::reach::{QuickReached, Reached, reach_quick_chat};

pub(crate) mod details;
mod drafts;
pub(super) use drafts::forget_draft;
pub(crate) use drafts::{keep_drafts, restore_draft};
pub(crate) mod files;
pub(crate) mod send;
pub(crate) mod sent;
pub(crate) mod stop;

pub(crate) use send::press_send;
#[cfg(test)]
pub(crate) use send::{Step, dispatch_step};
pub(crate) use stop::poll_window;

/// The level a quick session's chat shows until the person picks another
/// in its header: its messages and each call of its work.
pub(crate) const LEVEL: Level = Level::Work;

/// The quick session's chat a window shows: the row a press opened it from
/// and the chat that row named.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ShownChat {
    pub(crate) row: RowKey,
    pub(crate) chat: QuickChatKey,
}

/// One window's unsent words for one quick session's chat, as they stood
/// at one edit. A press reviewed on one revision never sends the words of
/// another, nor of another window or chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DraftRevision {
    pub(crate) chat: QuickChatKey,
    pub(crate) window: u64,
    pub(crate) revision: u64,
}

/// One window's message box over one quick session's chat.
#[derive(Default)]
pub(crate) struct QuickDraft {
    /// Last revision and delivery uncertainty copied into the drafts file.
    saved: Option<(u64, bool)>,
    pub(crate) words: crate::quote_box::Draft,
    measure: crate::chat::too_long::Measure,
    words_revision: u64,
    /// The files to go with the words, and why one was left out. A quick
    /// session has no project folder, so each goes into the prompt.
    pub(crate) files: ChatFiles,
    /// How the last message pressed for from this box ended, until the box
    /// changes or another press is taken.
    pub(crate) outcome: Option<Outcome>,
    /// Raised by every edit of the words or the files, from 1; 0 is a box
    /// never edited.
    revision: u64,
    /// Whether a file is being dragged over the box.
    pub(crate) file_over: bool,
    /// The link ended after a step left. Keep the text for copying, but
    /// don't turn it into another message while it is still that revision.
    possibly_received: bool,
}

impl QuickDraft {
    /// Whether the box holds something to send: words or a file.
    pub(crate) fn has_message(&self) -> bool {
        self.files.has_message(self.has_words())
    }

    /// Whether Send waits for a file that is still being read or prepared.
    pub(crate) fn waits_for_file(&self) -> bool {
        self.files.preparing() > 0
    }

    fn has_words(&self) -> bool {
        let words = self.words.saved();
        !alfonso_core::drafts::is_empty(&words.text, &words.quotes)
    }

    /// Whether a step of the message pressed for from these very words
    /// and files may have arrived, so they never go again as they are.
    pub(crate) fn possibly_received(&self) -> bool {
        self.possibly_received
    }
}

/// How a message pressed for from a box ended, as the box says under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// The session refused it, for this reason; the words stay.
    Refused(String),
    TooLong(alfonso_core::wire::outbox::size::TooLong),
    /// It never left: the words stay, and Send sends them again.
    NotSent,
    /// It may have arrived, so these words are never sent again as they
    /// are.
    PossiblyReceived,
}

/// A retry of an unsent message keeps its number and wire IDs, but only
/// the new press may dispatch it or settle it. A callback from the previous
/// press still holds that press's copy, even on a newly paired link.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Attempt {
    chat: QuickChatKey,
    number: u64,
    press: u64,
}

impl Attempt {
    #[cfg(test)]
    pub(crate) fn number(&self) -> u64 {
        self.number
    }
}

/// A message pressed for and not yet answered.
pub(crate) struct PendingSend {
    pub(crate) attempt: Attempt,
    /// The words' revision the press was reviewed on.
    pub(crate) from: DraftRevision,
    /// The words as the press found them; a retry sends these again.
    pub(crate) words: Words,
    /// The files as the press found them; a retry uploads these again.
    pub(crate) files: Vec<Staged>,
    /// The id the message goes out under, the same for every press of one
    /// attempt, so the session takes it at most once.
    client_id: String,
    /// When the person pressed for it first.
    at: i64,
    /// The link the press was reviewed on. A step goes out only over it.
    route: QuickReached,
    /// What the press was made under. A step goes out only while the window
    /// still shows that visit, and the row's proof never went since.
    authority: Authority,
    /// The window that pressed left the session, or the row's proof went,
    /// while a file's upload was out: once that step is answered, nothing
    /// more goes.
    stopped: bool,
    /// Whether any step of it (an upload's or the send's own) reached the
    /// link. Once one did, it may have arrived, whatever happens next.
    captured: bool,
    /// Settled as never sent, kept for a retry that needs a new press.
    not_sent: bool,
    /// How far the current press got.
    progress: send::Progress,
}

/// What lets a press write in a chat: the visit of the window it was made
/// in, and how many times the chat's proof had gone by then. A press whose
/// own is no longer the one that stands now writes nothing, even if it is
/// the same session again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Authority {
    visit: u64,
    writes: u64,
}

/// How many times what was read of a chat, and what was pressed for in it,
/// was called off. Shared by every window that shows the chat.
#[derive(Clone, Debug, Default)]
struct Serials {
    reads: u64,
    writes: u64,
    /// Held for as long as `reads` stands, for a read whose calls are made
    /// away from the window ([`Standing`]).
    stands: Arc<()>,
}

impl Serials {
    fn end_reads(&mut self) {
        self.reads += 1;
        self.stands = Arc::default();
    }
}

/// Whether the claim a read went out under still stands. A read of several
/// calls asks before each one, wherever it runs, so nothing more is asked of
/// a session once its row stops being proved or its chat is let go of.
#[derive(Clone, Debug)]
pub(crate) struct Standing(Weak<()>);

impl Standing {
    pub(crate) fn stands(&self) -> bool {
        self.0.strong_count() > 0
    }
}

/// A chat some window shows.
struct Followed {
    /// The route its follow reads over, or none while it is away or no
    /// window's row for it is proved.
    route: Option<QuickReached>,
    /// The claim its reads go out under. One answered under another claim is
    /// dropped.
    claim: u64,
}

/// How a message pressed for in a quick session's chat ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Settled {
    /// Accepted: the words left the window's box if it still held them.
    Sent(Attempt),
    /// Refused, for this reason: the words stay in the box.
    Refused(Attempt, String),
    /// No step reached the link: the words stay, and only a new press
    /// sends them, as the same attempt.
    NotSent(Attempt),
    /// A step reached the link and no answer came before the chat's route
    /// changed or its session went: the message may have arrived. It is
    /// never sent again.
    PossiblyReceived(Attempt),
}

/// Everything the app keeps of quick sessions' chats.
#[derive(Default)]
pub(crate) struct Chats {
    /// The messages that the sessions' computers took and that the chats' lists
    /// may not have yet ([`sent`]).
    pub(crate) sent: Shown<Outbox>,
    /// The chats some window shows.
    held: HashMap<QuickChatKey, Followed>,
    /// The chats whose session is gone. What is held of one stays for as long as
    /// a window shows it, and nothing reads it or writes to it again.
    retired: HashSet<QuickChatKey>,
    /// Kept for as long as the app runs, so a number never comes back.
    serials: HashMap<QuickChatKey, Serials>,
    /// What each chat's details say it lets this app do, as last read over
    /// the route it is followed over.
    details: HashMap<QuickChatKey, details::Read>,
    /// Each chat's Stop: the stop asked for last and how far it got.
    stops: HashMap<QuickChatKey, stop::Asked>,
    /// Each window's hold on a chat's Stop, by window number.
    holding: HashMap<u64, stop::Holding>,
    /// The level each chat is shown at, where the person picked one; every
    /// other chat shows at [`LEVEL`]. Kept for as long as the app
    /// runs, and never saved.
    levels: HashMap<QuickChatKey, Level>,
    /// The chat each row the Sessions list holds names, so a row's
    /// retirement reaches its chat.
    rows: HashMap<RowKey, QuickChatKey>,
    drafts: HashMap<(u64, QuickChatKey), QuickDraft>,
    pending: Vec<PendingSend>,
    attempts: u64,
    speech: Vec<(u64, Settled)>,
    #[cfg(test)]
    settled: Vec<Settled>,
    #[cfg(test)]
    pub(crate) take_back_answers: Vec<Vec<String>>,
    /// The ids a test's messages and stops go out under, in order, in place
    /// of fresh ones, so what goes out can be compared with a recording.
    #[cfg(test)]
    pub(crate) next_ids: std::collections::VecDeque<String>,
}

/// Whether window `which` shows a session's chat whose box holds words that
/// weren't sent.
pub(crate) fn words_in_sight(s: &App, which: impl Which) -> bool {
    area::visit(s, which)
        .and_then(|visit| {
            let window = s.windows.number(which);
            s.data.quick_sessions.chats.draft(window, &visit.shown.chat)
        })
        .is_some_and(QuickDraft::has_words)
}

impl Chats {
    /// Window `window`'s box over `chat`, as it stands.
    pub(crate) fn draft(&self, window: u64, chat: &QuickChatKey) -> Option<&QuickDraft> {
        self.drafts.get(&(window, chat.clone()))
    }

    /// Window `window`'s box over `chat`, made empty if it has none.
    pub(crate) fn draft_mut(&mut self, window: u64, chat: &QuickChatKey) -> &mut QuickDraft {
        self.drafts.entry((window, chat.clone())).or_default()
    }

    /// The files of window `window`'s box over `chat`, to change, where the chat
    /// still takes a message. A file that is read only after its session was
    /// deleted goes nowhere, and nothing waits for it any more.
    pub(crate) fn files_mut(&mut self, window: u64, chat: &QuickChatKey) -> Option<&mut ChatFiles> {
        let sendable = self.sendable(chat);
        let draft = self.drafts.get_mut(&(window, chat.clone()))?;
        if !sendable {
            draft.files.give_up_all();
            return None;
        }
        Some(&mut draft.files)
    }

    /// The words or the files of window `window`'s box over `chat` changed:
    /// their revision goes up, so no press reviewed before sends them, and
    /// what the box said of its last message goes.
    pub(crate) fn edited(&mut self, window: u64, chat: &QuickChatKey) -> DraftRevision {
        let draft = self.draft_mut(window, chat);
        draft.revision += 1;
        draft.possibly_received = false;
        draft.outcome = None;
        DraftRevision {
            chat: chat.clone(),
            window,
            revision: draft.revision,
        }
    }

    /// Where window `window`'s words for `chat` stand now.
    pub(crate) fn revision(&self, window: u64, chat: &QuickChatKey) -> DraftRevision {
        DraftRevision {
            chat: chat.clone(),
            window,
            revision: self.draft(window, chat).map_or(0, |draft| draft.revision),
        }
    }

    /// The level `chat` is shown at.
    pub(crate) fn level_of(&self, chat: &QuickChatKey) -> Level {
        self.levels.get(chat).copied().unwrap_or(LEVEL)
    }

    /// The drafts have been saved. Drop the closed window's editors and holds.
    pub(crate) fn window_closed(&mut self, window: u64) {
        self.drafts.retain(|(number, _), _| *number != window);
        self.holding.remove(&window);
    }

    /// Whether window `window`'s box over `chat` holds something to send.
    pub(super) fn holds_message(&self, window: u64, chat: &QuickChatKey) -> bool {
        self.draft(window, chat)
            .is_some_and(QuickDraft::has_message)
    }

    /// How window `window`'s box over `chat` stands: its revision and what
    /// it says of its last message. It differs once the person edits the box
    /// or a message pressed for from it ends.
    pub(super) fn box_state(&self, window: u64, chat: &QuickChatKey) -> super::deletes::BoxState {
        self.draft(window, chat)
            .map_or((0, None), |draft| (draft.revision, draft.outcome.clone()))
    }

    /// Drops window `window`'s box over `chat`, words, files and all.
    pub(super) fn drop_box(&mut self, window: u64, chat: &QuickChatKey) {
        self.drafts.remove(&(window, chat.clone()));
    }

    /// The claim a read of `chat` goes out under now.
    pub(crate) fn claim(&self, chat: &QuickChatKey) -> u64 {
        self.serials.get(chat).map_or(0, |serials| serials.reads)
    }

    /// The route a read of `chat` may go out over now, and how the read tells
    /// whether it may still go on. None while the chat is away, isn't proved
    /// or its session is gone.
    pub(crate) fn reads_over(&mut self, chat: &QuickChatKey) -> Option<(QuickReached, Standing)> {
        if !self.sendable(chat) || !self.claims(chat, self.claim(chat)) {
            return None;
        }
        let route = self.held_route(chat)?;
        let serials = self.serials.entry(chat.clone()).or_default();
        Some((route, Standing(Arc::downgrade(&serials.stands))))
    }

    /// Whether an answer to a read of `chat` that went out under `claim` may
    /// still be kept: a window has shown the chat, proved, ever since.
    pub(crate) fn claims(&self, chat: &QuickChatKey, claim: u64) -> bool {
        self.claim(chat) == claim
            && self
                .held
                .get(chat)
                .is_some_and(|held| held.route.is_some() && held.claim == claim)
    }

    /// The proof that `chat` is the one its row names went: every read of
    /// it that is out is dropped when it is answered, and no press made
    /// before this writes anything more, in any window, even if the proof
    /// is back at once. What was handed off already settles by its answer
    /// ([`Self::called_off`]).
    pub(crate) fn withdraw(&mut self, chat: &QuickChatKey) {
        let serials = self.serials.entry(chat.clone()).or_default();
        serials.end_reads();
        serials.writes += 1;
    }

    /// How many times what was pressed for in `chat` was called off
    /// ([`Self::withdraw`]). A press made under another count than the one
    /// that stands now writes nothing.
    pub(super) fn called_off_times(&self, chat: &QuickChatKey) -> u64 {
        self.serials.get(chat).map_or(0, |serials| serials.writes)
    }

    /// Settles each message pressed for whose press may write nothing more
    /// because its chat's proof went ([`Self::withdraw`]).
    fn called_off(&mut self) {
        let serials = &self.serials;
        let gone: Vec<Attempt> = self
            .pending
            .iter()
            .filter(|pending| {
                serials
                    .get(&pending.attempt.chat)
                    .is_some_and(|serials| serials.writes != pending.authority.writes)
            })
            .map(|pending| pending.attempt.clone())
            .collect();
        for attempt in gone {
            self.stop_short(&attempt);
        }
    }

    /// Window `window` no longer shows the visit numbered `visit`: no
    /// further step of a message pressed for there goes, though the window
    /// come back to it.
    pub(super) fn departed(&mut self, window: u64, visit: u64) {
        let left: Vec<Attempt> = self
            .pending
            .iter()
            .filter(|pending| pending.from.window == window && pending.authority.visit == visit)
            .map(|pending| pending.attempt.clone())
            .collect();
        for attempt in left {
            self.stop_short(&attempt);
        }
    }

    /// Sends nothing more of `attempt` on its own. With no step out it is
    /// settled as never sent, whatever files went up: the message itself
    /// never left, and those files needn't go up again. A file's step that
    /// is out is waited for first. A message handed off settles by its own
    /// receipt.
    fn stop_short(&mut self, attempt: &Attempt) {
        let Some(pending) = self
            .pending
            .iter_mut()
            .find(|pending| &pending.attempt == attempt && !pending.not_sent)
        else {
            return;
        };
        match pending.progress.out() {
            Some(send::Step::Send) => {}
            Some(_) => pending.stopped = true,
            None => {
                self.settle(attempt, send::Ended::NotSent);
            }
        }
    }

    /// Whether a message may be pressed for in `chat`: not once its session
    /// is gone. The words stay in the box, to copy, all the same.
    pub(crate) fn sendable(&self, chat: &QuickChatKey) -> bool {
        !self.retired.contains(chat)
    }

    /// A fresh id for a message or a stop to go out under.
    fn new_id(&mut self) -> String {
        #[cfg(test)]
        if let Some(id) = self.next_ids.pop_front() {
            return id;
        }
        alfonso_core::wire::outbox::new_id()
    }

    /// Takes a press on Send for the words `from` names, over `route`,
    /// which the caller checked is the chat's route now ([`begin_send`]).
    /// Taken only while those words are still the box's and hold
    /// something, they have no other attempt that is unsettled or can still
    /// be sent again ([`retry`]), and the chat's session is there. Returns
    /// the attempt to send as.
    fn begin(
        &mut self,
        from: &DraftRevision,
        route: &QuickReached,
        authority: Authority,
        at: i64,
    ) -> Option<Attempt> {
        if !self.sendable(&from.chat) || self.unsettled(from) {
            return None;
        }
        let draft = self.draft(from.window, &from.chat)?;
        if draft.revision != from.revision
            || draft.possibly_received
            || !draft.files.can_send(draft.has_words())
        {
            return None;
        }
        let (words, files) = (draft.words.saved(), draft.files.staged.clone());
        self.attempts += 1;
        let attempt = Attempt {
            chat: from.chat.clone(),
            number: self.attempts,
            press: 1,
        };
        let client_id = self.new_id();
        self.pending.push(PendingSend {
            attempt: attempt.clone(),
            from: from.clone(),
            words,
            files,
            client_id,
            at,
            route: route.clone(),
            authority,
            stopped: false,
            captured: false,
            not_sent: false,
            progress: send::Progress::default(),
        });
        let draft = self.draft_mut(from.window, &from.chat);
        draft.outcome = None;
        draft.files.note = None;
        Some(attempt)
    }

    /// Whether `from`'s words already have an attempt: one unsettled, or one
    /// never sent that a new press can still send again. Those words get no
    /// second attempt, so they can never go twice.
    fn unsettled(&self, from: &DraftRevision) -> bool {
        self.pending.iter().any(|pending| &pending.from == from)
    }

    /// The attempt never sent that a new press on `from`'s words would
    /// send again, if they have one.
    pub(crate) fn unsent(&self, from: &DraftRevision) -> Option<Attempt> {
        self.pending
            .iter()
            .find(|pending| &pending.from == from && pending.not_sent)
            .map(|pending| pending.attempt.clone())
    }

    /// Takes a new press to send `attempt` again, which was never sent,
    /// over `route`, which the caller checked is the chat's route now
    /// ([`retry`]). Refused once the chat's session is gone or the attempt
    /// was settled otherwise. The message keeps its number and id, and the
    /// files that went up over this very route; the press goes on from the
    /// first step still due.
    fn reopen(
        &mut self,
        attempt: &Attempt,
        route: &QuickReached,
        authority: Authority,
    ) -> Option<Attempt> {
        if !self.sendable(&attempt.chat) {
            return None;
        }
        let pending = self
            .pending
            .iter_mut()
            .find(|pending| &pending.attempt == attempt && pending.not_sent)?;
        pending.attempt.press = pending.attempt.press.checked_add(1)?;
        pending.not_sent = false;
        pending.stopped = false;
        if !pending.route.same_route(route) {
            pending.progress = send::Progress::default();
        }
        pending.route = route.clone();
        pending.authority = authority;
        let (from, attempt) = (pending.from.clone(), pending.attempt.clone());
        if let Some(draft) = self.drafts.get_mut(&(from.window, from.chat)) {
            draft.outcome = None;
        }
        Some(attempt)
    }

    /// The answer to `attempt`'s send. One for an attempt already settled,
    /// or another chat's, changes nothing: returns false. An accepted
    /// message leaves the box only if the box still holds the words it was
    /// pressed for.
    #[cfg(test)]
    pub(crate) fn answered(&mut self, attempt: &Attempt, accepted: bool) -> bool {
        self.settle(
            attempt,
            if accepted {
                send::Ended::Accepted
            } else {
                send::Ended::Refused(String::new())
            },
        )
    }

    /// `attempt` ended as `ended`. One already settled, or another chat's,
    /// changes nothing: returns false.
    fn settle(&mut self, attempt: &Attempt, ended: send::Ended) -> bool {
        let Some(index) = self
            .pending
            .iter()
            .position(|pending| &pending.attempt == attempt && !pending.not_sent)
        else {
            return false;
        };
        if ended == send::Ended::NotSent {
            // The message itself never reached the link, so a later change
            // of route can't make it one that may have arrived.
            let pending = &mut self.pending[index];
            pending.not_sent = true;
            pending.stopped = false;
            pending.captured = false;
            pending.progress.keep_uploaded();
            let from = pending.from.clone();
            self.note(&from, Some(Outcome::NotSent), false);
            let settled = Settled::NotSent(attempt.clone());
            self.speech.push((from.window, settled.clone()));
            #[cfg(test)]
            self.settled.push(settled);
            return true;
        }
        let pending = self.pending.remove(index);
        let from = &pending.from;
        let settled = match ended {
            send::Ended::Accepted => {
                if let Some(draft) = self.drafts.get_mut(&(from.window, from.chat.clone()))
                    && draft.revision == from.revision
                {
                    // The next message can be typed at once: the box keeps
                    // the keyboard, in its last field where a quote's, now
                    // gone, had it.
                    let typing = draft.words.after.focused
                        || draft.words.quotes.iter().any(|part| part.before.focused);
                    draft.words = crate::quote_box::Draft::default();
                    draft.words.after.focused = typing;
                    draft.files.sent();
                    draft.revision += 1;
                    draft.words_revision += 1;
                }
                self.note(from, None, false);
                let (words, files) = (pending.words.message(), pending.files);
                let id = pending.client_id;
                self.took(&pending.attempt.chat, id, words, files, pending.at);
                Settled::Sent(pending.attempt)
            }
            send::Ended::Refused(reason) => {
                self.note(from, Some(Outcome::Refused(reason.clone())), false);
                Settled::Refused(pending.attempt, reason)
            }
            send::Ended::TooLong(over) => {
                if self.revision(from.window, &from.chat) == *from {
                    self.note(from, Some(Outcome::TooLong(over)), false);
                }
                Settled::Refused(pending.attempt, over.not_sent())
            }
            send::Ended::PossiblyReceived => {
                self.note(from, Some(Outcome::PossiblyReceived), true);
                Settled::PossiblyReceived(pending.attempt)
            }
            send::Ended::NotSent => unreachable!("settled above"),
        };
        self.speech.push((from.window, settled.clone()));
        #[cfg(test)]
        self.settled.push(settled);
        true
    }

    /// Says `outcome` under the box the words `from` came from, and, with
    /// `received`, keeps those very words from going again.
    fn note(&mut self, from: &DraftRevision, outcome: Option<Outcome>, received: bool) {
        let Some(draft) = self.drafts.get_mut(&(from.window, from.chat.clone())) else {
            return;
        };
        if received && draft.revision == from.revision {
            draft.possibly_received = true;
        }
        if draft.outcome != outcome {
            draft.outcome = outcome;
        }
    }

    /// Stops following `chat`. Every read of it that is out is dropped when
    /// it is answered, though the chat is shown again over the same link.
    fn let_go(&mut self, chat: &QuickChatKey) {
        if self.held.remove(chat).is_some() {
            self.serials.entry(chat.clone()).or_default().end_reads();
        }
    }

    /// The chats with a message pressed for and not yet settled.
    fn pending_chats(&self) -> Vec<QuickChatKey> {
        let mut chats: Vec<QuickChatKey> = self
            .pending
            .iter()
            .filter(|pending| !pending.not_sent)
            .map(|pending| pending.attempt.chat.clone())
            .collect();
        chats.sort();
        chats.dedup();
        chats
    }

    /// Every message pressed for in `chat` and not yet answered.
    pub(crate) fn pending(&self, chat: &QuickChatKey) -> impl Iterator<Item = &PendingSend> {
        self.pending
            .iter()
            .filter(move |pending| &pending.attempt.chat == chat)
    }

    /// Whether window `window`'s box over `chat` has a message on its way:
    /// pressed for, not yet answered, and not waiting for a new press.
    pub(crate) fn sending(&self, window: u64, chat: &QuickChatKey) -> bool {
        self.pending(chat)
            .any(|pending| pending.from.window == window && !pending.not_sent)
    }

    /// How the messages pressed for ended, since this was last asked.
    #[cfg(test)]
    pub(crate) fn take_settled(&mut self) -> Vec<Settled> {
        std::mem::take(&mut self.settled)
    }

    /// `chat`'s route is `now`. Each message pressed for over another route
    /// settles: one none of whose steps reached the link as never sent, one
    /// some step of which did as possibly received.
    fn route_changed(&mut self, chat: &QuickChatKey, now: Option<&QuickReached>) {
        let ended: Vec<(Attempt, send::Ended)> = self
            .pending
            .iter()
            .filter(|pending| {
                &pending.attempt.chat == chat
                    && !pending.not_sent
                    && !now.is_some_and(|now| now.same_route(&pending.route))
            })
            .map(|pending| {
                (
                    pending.attempt.clone(),
                    if pending.captured {
                        send::Ended::PossiblyReceived
                    } else {
                        send::Ended::NotSent
                    },
                )
            })
            .collect();
        for (attempt, ended) in ended {
            self.settle(&attempt, ended);
        }
    }

    /// Notes which chat each of `owner`'s rows names. A row naming another
    /// computer names no chat here.
    pub(crate) fn note_rows<'a>(&mut self, owner: &OwnerKey, rows: impl Iterator<Item = &'a Row>) {
        for row in rows.filter(|row| row.computer.id == owner.as_str()) {
            self.rows.insert(
                RowKey {
                    owner: owner.clone(),
                    id: row.id.clone(),
                },
                QuickChatKey::of_row(row),
            );
        }
    }

    /// Each of `retired` rows' sessions is gone: its chat is never read or
    /// sent to again, and what was pressed for in it settles. A window showing
    /// the chat keeps its last copy and its words. Returns the chats, whose
    /// copies on disk have to go.
    pub(crate) fn retire_rows(&mut self, retired: &[Retired]) -> Vec<QuickChatKey> {
        let gone = retired
            .iter()
            .filter_map(|gone| self.rows.remove(&gone.key));
        let gone: Vec<QuickChatKey> = gone.collect();
        for chat in &gone {
            self.retire(chat);
        }
        gone
    }

    fn retire(&mut self, chat: &QuickChatKey) {
        self.retired.insert(chat.clone());
        let ended: Vec<(Attempt, send::Ended)> = self
            .pending(chat)
            // One already settled as never sent was reported then.
            .filter(|pending| !pending.not_sent)
            .map(|pending| {
                (
                    pending.attempt.clone(),
                    if pending.captured {
                        send::Ended::PossiblyReceived
                    } else {
                        send::Ended::NotSent
                    },
                )
            })
            .collect();
        for (attempt, ended) in ended {
            self.settle(&attempt, ended);
        }
        // Nothing is sent to a session that is gone, not even again.
        self.pending.retain(|pending| &pending.attempt.chat != chat);
        if !self.held.contains_key(chat) {
            self.forget_beside(chat);
        }
    }

    /// Lets go of what is kept beside the messages of `chat`, whose session
    /// is gone and which no window shows now.
    fn forget_beside(&mut self, chat: &QuickChatKey) {
        self.details.remove(chat);
        self.stops.remove(chat);
        self.levels.remove(chat);
        self.let_sent_go(chat);
    }

    /// The chats that are known under a name of their own: those some window
    /// shows.
    pub(crate) fn shown(&self) -> impl Iterator<Item = &QuickChatKey> {
        self.held.keys()
    }

    /// Has `chat` be one that some window shows, for a test without one.
    #[cfg(test)]
    pub(crate) fn show_for_test(&mut self, chat: &QuickChatKey) {
        let (route, claim) = (None, 0);
        self.held.insert(chat.clone(), Followed { route, claim });
    }

    /// The shown chat that goes by `listed` ([`QuickChatKey::listed`]).
    pub(crate) fn listed(&self, listed: &Key) -> Option<&QuickChatKey> {
        if listed_session(listed) == listed.1 {
            return None;
        }
        self.held.keys().find(|chat| chat.listed() == *listed)
    }

    /// The way a read of `chat` goes now, with what must still hold when its
    /// answer comes. None while the chat is away, isn't proved or its session
    /// is gone.
    pub(crate) fn way_to(&self, chat: &QuickChatKey) -> Option<Reached> {
        let claim = self.claim(chat);
        if !self.sendable(chat) || !self.claims(chat, claim) {
            return None;
        }
        Some(Reached::quick(chat.clone(), claim, self.held_route(chat)?))
    }

    /// The route `chat`'s follow reads over, while a window shows the chat,
    /// its row is proved and it isn't away.
    pub(crate) fn held_route(&self, chat: &QuickChatKey) -> Option<QuickReached> {
        self.held.get(chat)?.route.clone()
    }
}

/// Report a quick session's existing send outcome in the window that sent it.
pub(crate) fn speak_sends(s: &mut App, tx: &mut rune::Tx) {
    use crate::source::screen_reader::feedback;
    let which = s.windows.id_of(tx.window_key());
    let here = s.windows.number(which);
    let results = std::mem::take(&mut s.data.quick_sessions.chats.speech);
    for (number, result) in results {
        let Some(window) = s.windows.numbered_id(number) else {
            continue;
        };
        if number != here {
            s.data.quick_sessions.chats.speech.push((number, result));
            continue;
        }
        let words = match result {
            Settled::Sent(_) => feedback::SENT,
            Settled::Refused(..) | Settled::NotSent(_) => feedback::NOT_SENT,
            Settled::PossiblyReceived(_) => feedback::UNKNOWN,
        };
        feedback::queue(s, window, words);
    }
}

/// Shows the chat row `row` names in window `which`, as a press on it does,
/// whether or not its computer is ready for quick sessions. None when the
/// list no longer has the row, or the row names a computer other than the
/// one it was listed for.
#[cfg(test)]
pub(crate) fn show(s: &mut App, which: impl Which, row: &RowKey) -> Option<QuickChatKey> {
    let shown = shown_from(s, row)?;
    let chat = shown.chat.clone();
    area::enter(s, which, shown);
    Some(chat)
}

/// The chat row `row` names, from the decoded row the Sessions list holds
/// for that row's computer, noted so the row's retirement reaches it. None
/// when the list no longer has the row, or the row names another computer.
pub(crate) fn shown_from(s: &mut App, row: &RowKey) -> Option<ShownChat> {
    let found = s.data.quick_sessions.engine.row(row)?;
    if found.computer.id != row.owner.as_str() {
        return None;
    }
    let chat = QuickChatKey::of_row(found);
    s.data
        .quick_sessions
        .chats
        .rows
        .insert(row.clone(), chat.clone());
    Some(ShownChat {
        row: row.clone(),
        chat,
    })
}

/// Window `which` no longer shows a quick session's chat.
#[cfg(test)]
pub(crate) fn hide(s: &mut App, which: impl Which) {
    area::leave(s, which);
}

/// What a press in window `which` may write to `chat` with now, and over
/// which route: only while the window shows a visit to that very chat whose
/// row is proved.
fn authority(s: &App, which: impl Which, chat: &QuickChatKey) -> Option<(Authority, QuickReached)> {
    let visit = area::visit(s, which).filter(|visit| &visit.shown.chat == chat)?;
    let route = proof::route(s, &visit.shown)?;
    let authority = Authority {
        visit: visit.serial(),
        writes: s.data.quick_sessions.chats.called_off_times(chat),
    };
    Some((authority, route))
}

/// [`authority`] in the window numbered `window`, while it is open.
fn authority_in(s: &App, window: u64, chat: &QuickChatKey) -> Option<(Authority, QuickReached)> {
    authority(s, s.windows.numbered_id(window)?, chat)
}

/// A press on Send that passed the input gate, for the words `from` names,
/// reviewed over `route` ([`review`]). Taken only while the words' window
/// shows the chat, its row proved, and `route` is still the chat's own
/// route, the words are as reviewed, and the chat's session is there.
/// Returns the attempt to send as; nothing is written yet.
pub(crate) fn begin_send(
    s: &mut App,
    from: &DraftRevision,
    route: &QuickReached,
) -> Option<Attempt> {
    let (authority, now) = authority_in(s, from.window, &from.chat)?;
    if !now.same_route(route) {
        return None;
    }
    let at = s.app_clock_ms();
    s.data
        .quick_sessions
        .chats
        .begin(from, route, authority, at)
}

/// A new press, through the input gate, to send again `attempt`, which was
/// never sent. Only the returned attempt can send those same words over
/// `route`, which must be the chat's own route now, in the window that
/// wrote them.
pub(crate) fn retry(s: &mut App, attempt: &Attempt, route: &QuickReached) -> Option<Attempt> {
    let window = s
        .data
        .quick_sessions
        .chats
        .pending(&attempt.chat)
        .find(|pending| &pending.attempt == attempt)?
        .from
        .window;
    let (authority, now) = authority_in(s, window, &attempt.chat)?;
    if !now.same_route(route) {
        return None;
    }
    s.data
        .quick_sessions
        .chats
        .reopen(attempt, route, authority)
}

/// What the head of a quick session's chat names: the session's title, the
/// computer that owns it, its folder and its persona, and the model it runs
/// on, as the decoded row the Sessions list holds gives them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Head {
    pub(crate) title: String,
    pub(crate) owner: OwnerKey,
    /// The name the row gives the computer. Show [`Self::computer`] instead.
    sent: String,
    /// The folder's whole path. Show [`Self::place`] or
    /// [`Self::place_name`] instead: a folder of the session's own has an id
    /// in its path.
    pub(crate) folder: String,
    /// Whether the folder was made for this session alone, which takes it
    /// with it when it is deleted.
    pub(crate) own_folder: bool,
    /// Whether the session is in a project.
    pub(crate) in_project: bool,
    pub(crate) persona: String,
    pub(crate) model: alfonso_core::wire::head_model::Selection,
}

impl Head {
    /// What the computer that owns the session is called now.
    pub(crate) fn computer(&self, s: &App) -> String {
        super::forms::owner_called(s, &self.owner, &self.sent)
    }

    /// Where the session works, in full: its folder's path, or No project.
    pub(crate) fn place(&self) -> &str {
        if self.own_folder {
            crate::rail::quick_form::NO_PROJECT
        } else {
            &self.folder
        }
    }

    /// The same in short: its folder's name, or No project.
    pub(crate) fn place_name(&self) -> &str {
        folder_name(self.place())
    }
}

/// What a session is called that has neither a title nor a project whose
/// folder could name it.
pub(crate) const UNTITLED: &str = "Untitled session";

/// The last part of `folder`'s path, on either kind of system.
pub(crate) fn folder_name(folder: &str) -> &str {
    folder
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(folder)
}

fn title_of(s: &App, chat: &QuickChatKey) -> String {
    let row = s
        .data
        .quick_sessions
        .chats
        .rows
        .iter()
        .find(|(_, value)| *value == chat);
    let title = row.and_then(|(row, _)| {
        head(
            s,
            &ShownChat {
                row: row.clone(),
                chat: chat.clone(),
            },
        )
    });
    title.map_or_else(
        || "Quick session".into(),
        |head| format!("Quick session “{}”", head.title),
    )
}

pub(crate) fn draft_title(s: &App, key: &str) -> Option<String> {
    key.strip_prefix("quick/")?;
    let chat = s
        .data
        .quick_sessions
        .chats
        .rows
        .values()
        .find(|chat| key.starts_with(&drafts::prefix(chat)));
    Some(chat.map_or_else(|| "Quick session".into(), |chat| title_of(s, chat)))
}

pub(crate) fn loading(
    s: &App,
    window: Option<u64>,
) -> impl Iterator<Item = alfonso_core::app_update::Unfinished> {
    s.data
        .quick_sessions
        .chats
        .drafts
        .iter()
        .filter_map(move |((owner, chat), draft)| {
            let count = draft.files.preparing();
            (count > 0 && window.is_none_or(|own| own == *owner)).then(|| {
                alfonso_core::app_update::Unfinished::Loading {
                    place: title_of(s, chat),
                    count,
                }
            })
        })
}

/// The head of the chat `shown` names, while the Sessions list holds its
/// row. A row with no title is named by its folder's last part, as the
/// list names it, or as [`UNTITLED`] where that folder is its own. What a window says of a session whose row it no longer
/// holds is what its own visit last learned of it ([`area::visit`]).
pub(crate) fn head(s: &App, shown: &ShownChat) -> Option<Head> {
    let row = s.data.quick_sessions.engine.row(&shown.row)?;
    Some(Head {
        title: row.title.clone().unwrap_or_else(|| {
            if row.own_folder {
                UNTITLED.to_owned()
            } else {
                folder_name(&row.folder).to_owned()
            }
        }),
        owner: shown.row.owner.clone(),
        sent: row.computer.name.clone(),
        folder: row.folder.clone(),
        own_folder: row.own_folder,
        in_project: row.project_id.is_some(),
        persona: persona_name(&row.persona),
        model: row.model.clone(),
    })
}

/// The name a persona selector is shown by: a starter's own name, else the
/// persona's name in its selector, without its scope or digest.
pub(crate) fn persona_name(selector: &str) -> String {
    use alfonso_core::panes::quick_sessions::STARTERS;
    if let Some(at) = STARTERS.iter().position(|starter| *starter == selector) {
        return ["Chat", "Code", "Code and web"][at].to_owned();
    }
    let name = selector.rsplit('/').next().unwrap_or(selector);
    let name = name.strip_prefix("local:").unwrap_or(name);
    let name = name.split('@').next().unwrap_or(name);
    name.strip_prefix("persona-").unwrap_or(name).to_owned()
}

/// Whether the row `shown` was opened from is proved, and its computer's
/// link ready.
pub(crate) fn proved(s: &App, shown: &ShownChat) -> bool {
    proof::proved(s, shown)
}

/// Whether `chat` is away: its owner has no link this app may read it over
/// now, or that link doesn't reach the service that has the chat. What is held
/// of it and every window's words stay. A read refused for another reason, one
/// still going, or a row no longer proved is not away: the computer can be
/// reached all the same.
pub(crate) fn away(s: &App, chat: &QuickChatKey) -> bool {
    if reach_quick_chat(s, chat).is_none() {
        return true;
    }
    let listed = chat.listed();
    let failure = s.data.held_chat_list(&listed).and_then(|follow: &Follow| {
        let refused = follow.refused();
        refused.or(follow.trouble())
    });
    // An older service is reached, and the chat says itself what to do then.
    failure.is_some_and(|failure| !words::is_too_old(failure))
        && s.data
            .chat_list_words(&listed)
            .is_some_and(|reason| unreachable(&reason))
}

/// Whether the sentence `reason` says that a link couldn't be reached, didn't
/// answer or needs an update first.
fn unreachable(reason: &str) -> bool {
    reason.ends_with("can\u{2019}t be reached right now.")
        || reason.ends_with("didn\u{2019}t answer in time.")
        || alfonso_core::wire::conn::says_too_old(reason)
        || reason == alfonso_core::wire::update_restart::RESTARTING
}

/// What a line in `chat` calls the computer that serves it. The chat names
/// that computer by its machine id, and a paired one's name is kept by the
/// fingerprint of its pairing.
pub(crate) fn serving(data: &crate::source::Data, chat: &QuickChatKey) -> String {
    let (name, paired) = match paired_owner(data, chat) {
        Some(fingerprint) => (data.computer_label(fingerprint), true),
        None => (data.this_label(), false),
    };
    alfonso_core::wire::transcript::computer_label(name, paired, sentences::Language::English)
}

/// What a sentence in `chat` calls that computer. None when it is neither this one
/// nor a paired one, as far as the app knows yet.
pub(crate) fn serving_within(data: &crate::source::Data, chat: &QuickChatKey) -> Option<String> {
    let paired = paired_owner(data, chat);
    let here = Shown::peek(&data.project_computers).this_computer();
    if paired.is_none() && here != Some(chat.computer()) {
        return None;
    }
    let name = paired.and_then(|fingerprint| data.computer_label(fingerprint));
    let words = alfonso_core::wire::transcript::computer_within(
        name,
        paired.is_some(),
        sentences::Language::English,
    );
    Some(words)
}

/// The fingerprint of the paired computer that has `chat`. None for one on this
/// computer.
fn paired_owner<'a>(data: &'a crate::source::Data, chat: &QuickChatKey) -> Option<&'a str> {
    if Shown::peek(&data.project_computers).this_computer() == Some(chat.computer()) {
        return None;
    }
    let mut paired = data.links.paired_entries().into_iter();
    let owner = paired.find(|paired| paired.box_id == Some(chat.computer()))?;
    Some(owner.fingerprint)
}

/// Whether window `which` could write to `chat` now: it shows the chat, whose
/// row is proved, and no script drives it.
pub(crate) fn writes_in(s: &App, which: impl Which, chat: &QuickChatKey) -> bool {
    let window = s.windows.id_of(which);
    !s.windows.get(window).gate.looks_only() && authority(s, window, chat).is_some()
}

/// The chats every window shows, each once, with the route it may be read
/// over: its owner's link, while the row some window opened it from is
/// proved.
fn wanted(s: &App) -> Vec<(QuickChatKey, Option<QuickReached>)> {
    let mut wanted: Vec<(QuickChatKey, Option<QuickReached>)> = Vec::new();
    for window in s.windows.ids() {
        let Some(visit) = area::visit(s, window) else {
            continue;
        };
        let route = proof::route(s, &visit.shown);
        match wanted
            .iter_mut()
            .find(|(chat, _)| *chat == visit.shown.chat)
        {
            Some((_, held)) if held.is_none() => *held = route,
            Some(_) => {}
            None => wanted.push((visit.shown.chat.clone(), route)),
        }
    }
    wanted
}

/// Settles over which link each quick chat a window shows is read: the one
/// proven for its owner, or none. When that link changes or the proof went
/// since, the chat is read under another claim. Lets go of the chats no window
/// shows. Returns whether a chat's route changed.
pub(super) fn poll(s: &mut App) -> bool {
    super::restore::retire(&mut s.data);
    let wanted = wanted(s);
    // A message pressed for in a chat no window shows any more settles all
    // the same once its owner's link changes.
    let pressed: Vec<(QuickChatKey, Option<QuickReached>)> = s
        .data
        .quick_sessions
        .chats
        .pending_chats()
        .into_iter()
        .map(|chat| {
            let route = reach_quick_chat(s, &chat);
            (chat, route)
        })
        .collect();
    let chats = &mut s.data.quick_sessions.chats;
    for (chat, route) in &pressed {
        chats.route_changed(chat, route.as_ref());
    }
    // A session that is gone, or whose link changed, settled its messages by
    // whether they may have arrived. The rest whose proof went were never
    // sent.
    chats.called_off();
    let Some(live) = s.live.as_ref() else {
        return false;
    };
    let mut changed = false;
    let gone: Vec<QuickChatKey> = chats
        .held
        .keys()
        .filter(|held| !wanted.iter().any(|(chat, _)| chat == *held))
        .cloned()
        .collect();
    for chat in gone {
        chats.let_go(&chat);
        if chats.retired.contains(&chat) {
            chats.forget_beside(&chat);
        }
        changed = true;
    }
    for (chat, route) in wanted {
        // A chat whose session is gone keeps the copy its window shows, if
        // it has one, and is never read again, whatever its owner's link
        // does.
        if chats.retired.contains(&chat) {
            chats.held.entry(chat).or_insert(Followed {
                route: None,
                claim: 0,
            });
            continue;
        }
        let claim = chats.claim(&chat);
        let same = chats.held.get(&chat).is_some_and(|held| {
            held.claim == claim
                && match (&held.route, &route) {
                    (Some(was), Some(now)) => was.same_route(now),
                    (None, None) => true,
                    _ => false,
                }
        });
        if same {
            continue;
        }
        changed = true;
        // What was asked for over another link counts no more. The chat keeps
        // what is held of it, and its list goes on from there.
        if chats.held.contains_key(&chat) {
            chats.let_go(&chat);
        }
        let claim = chats.claim(&chat);
        chats.held.insert(
            chat.clone(),
            Followed {
                route: route.clone(),
                claim,
            },
        );
        if let Some(route) = route {
            // What the chat lets this app do is read again over each new
            // route, beside its messages.
            details::read(live, chats, &chat, &route, claim);
        }
    }
    changed
}

/// Check again on window `which`'s chat, while it is away: that same chat is
/// read on from what is held of it, over its owner's link as it stands now, and
/// nothing is written. A chat with no route stays away until one comes.
pub(crate) fn check_again(s: &mut App, which: impl Which) {
    let Some(chat) = area::visit(s, which).map(|visit| visit.shown.chat.clone()) else {
        return;
    };
    s.data.quick_sessions.chats.let_go(&chat);
    s.wake_for_poll();
}

/// The destination a quick chat's message box was drawn with: the words, the
/// chat's route then and what let a press there write. A press counts only
/// while all of it is as drawn.
#[derive(Clone)]
pub(crate) struct QuickAt {
    from: DraftRevision,
    pub(crate) route: Option<QuickReached>,
    authority: Option<Authority>,
}

impl PartialEq for QuickAt {
    fn eq(&self, other: &Self) -> bool {
        self.from == other.from
            && self.authority == other.authority
            && match (&self.route, &other.route) {
                (Some(a), Some(b)) => a.same_route(b),
                (None, None) => true,
                _ => false,
            }
    }
}

impl QuickAt {
    /// A name for what a press here would send and where, other than any
    /// earlier one's. Send's place in the window is named by it, so a click
    /// begun on the button of one message never ends on the button of
    /// another.
    pub(crate) fn drawn_key(&self) -> String {
        format!(
            "quick-send-for-{:?}-{:?}-{}",
            self.from.revision,
            self.authority,
            self.route.is_some()
        )
    }
}

/// Where `chat`'s message box stands now in window `which`.
pub(crate) fn at(s: &App, which: impl Which, chat: &QuickChatKey) -> QuickAt {
    let from = s
        .data
        .quick_sessions
        .chats
        .revision(s.windows.number(which), chat);
    let (authority, route) = authority(s, which, chat).unzip();
    QuickAt {
        from,
        route,
        authority,
    }
}

/// Window `which`'s box over `chat`, for a quote to be put in or taken out;
/// none once the session is gone, when its words are only kept to copy.
pub(crate) fn quoting<'a>(
    s: &'a mut App,
    which: impl Which,
    chat: &QuickChatKey,
) -> Option<&'a mut crate::quote_box::Draft> {
    s.data
        .quick_sessions
        .chats
        .sendable(chat)
        .then(|| words_mut(s, which, chat))
}

/// Window `which`'s box over `chat`, made empty if it has none.
fn words_mut<'a>(
    s: &'a mut App,
    which: impl Which,
    chat: &QuickChatKey,
) -> &'a mut crate::quote_box::Draft {
    let window = s.windows.number(which);
    &mut s.data.quick_sessions.chats.draft_mut(window, chat).words
}

/// One field of window `which`'s box over `chat`: the words before quote
/// `before`, or the last field.
pub(crate) fn field<'a>(
    s: &'a mut App,
    which: impl Which,
    chat: &QuickChatKey,
    before: Option<usize>,
) -> &'a mut TextEdit {
    let words = words_mut(s, which, chat);
    match before {
        Some(index) => words.field(index),
        None => &mut words.after,
    }
}

/// Window `which` edited its box over `chat`.
pub(crate) fn keep(s: &mut App, which: impl Which, chat: &QuickChatKey) {
    let window = s.windows.number(which);
    let chats = &mut s.data.quick_sessions.chats;
    chats.draft_mut(window, chat).words_revision += 1;
    chats.edited(window, chat);
    super::look::refresh_window(s, which);
}

/// What a press on Send in window `which`'s box over `at`'s chat would
/// send: the words' revision and the route, while both are as the box was
/// drawn and the chat's session is there.
pub(crate) fn review(
    s: &App,
    which: impl Which,
    at: &QuickAt,
) -> Option<(DraftRevision, QuickReached)> {
    let route = at.route.clone()?;
    let chats = &s.data.quick_sessions.chats;
    if at != &self::at(s, which, &at.from.chat) || !chats.sendable(&at.from.chat) {
        return None;
    }
    Some((at.from.clone(), route))
}

/// Shows `chat` at `level` from now on, wherever it shows, as a pick in
/// window `which`'s detail control asks: only while `which` still shows that
/// very chat, so a pick in a panel opened over another chat changes nothing.
/// Returns whether the level changed.
pub(crate) fn set_level(s: &mut App, which: impl Which, chat: &QuickChatKey, level: Level) -> bool {
    let shows = area::visit(s, which).is_some_and(|visit| &visit.shown.chat == chat);
    if !shows || s.data.quick_sessions.chats.level_of(chat) == level {
        return false;
    }
    s.data
        .quick_sessions
        .chats
        .levels
        .insert(chat.clone(), level);
    s.draw_chat_lists();
    true
}
