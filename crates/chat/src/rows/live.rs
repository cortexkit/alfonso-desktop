//! A real chat as the items the chat column draws.
//!
//! The data layer holds a chat as Occipital serves it: messages of parts,
//! and beside them the records of what woke the Alfonso and of what came
//! with a call's result. This turns them into chat items: the
//! person's words, the Alfonso's words to the person, its work between
//! them, what it sent other Alfonsos, what arrived, and its asks.
//!
//! The rules are tested on whole made-up chats (`fixtures/rune-chat/README.md`
//! shows every form). Each item's
//! id is made from the id of the message it comes
//! from, so it stays the same as the chat grows at either end.
//!
//! A reply the Alfonso is writing now comes from the display stream, and
//! stands in the chat until the chat's messages hold all of it
//! ([`Writing`]). Its words show a few at a time, paced by the rule the
//! product uses ([`Writing::reveal`]).
//!
//! While a reply is written the chat is made again on every batch of its
//! words. Only the messages a reply can still change are made again then:
//! the part before them is kept ([`KeptPrefix`]) for as long as the stored
//! messages, and the few other things it was made from, stay as they were.
//!
//! How an ask stands comes from the ask itself and never from the chat
//! ([`Held::standing`]): the record of the call that filed it names the
//! ask, and prefrontal says whether that ask waits or how it ended.
//!
//! Not read yet, so not here: what any other call's record says of how it
//! ended (a command's exit code, the lines an edit changed, the work a
//! worker's wake is about). Also not read: how many tokens each call's
//! result takes of what the model is sent, and whether the Alfonso has
//! marked that result to be left out of what is sent next, or it already
//! is; a row here shows neither.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    ops::Range,
    sync::Arc,
};

use crate::ask_calls::Closing;
use crate::ask_calls::{self, Ended, Recipient, Standing};
use crate::clock::{Zone, written_at};
use crate::context::{CallMark, SessionRef};
use crate::map_states::MapStates;
use crate::model_names;
use crate::notices::{Notice as Rode, NoticeRecord};
use crate::transcript::{
    Block, BlockKind, Key, LastRun, Live, LiveCall, Message, Part, Phase, Piece, Pieces, Placement,
    ReplyMethod, Role, Transcript, who_said,
};
use crate::wake::{Answer, WakeItem, WakeRecord, WakeRefs};
use crate::{opens, resumed, words};
use serde_json::Value;

use self::door::{Door, Given, Running, Told};
use super::call_row;
use super::fold::lasted;
use super::items::Delivery;
use super::items::{
    About, Arrival, ArrivalReading, Arrivals, AskCard, AskReplyCard, Call, Changes, Doing, Entry,
    FilePicture, Item, Line, LineTone, Mark, MessageFile, Note, Notice, Opens, Party, Pinned,
    PromptFrom, Reasoning, Resumed, Said, SaidBy, Sent, ThreadPlace, Tone, Trailing, User,
};
use super::tools::{self, AskTo, Input, first_line};
use crate::reveal::Reveal;

/// What the data layer holds of one chat.
pub struct Held<'a> {
    pub zone: Zone,
    /// The model's clock, which tells today from other days: the chat has
    /// no line naming each day, so a time from another day carries its day
    /// ([`crate::clock::written_at`]).
    pub now: i64,
    /// Oldest first.
    pub messages: &'a [Message],
    /// What woke the Alfonso, by the id of the message that carried it. A
    /// message read and found to carry none has a `None`.
    pub wakes: &'a HashMap<String, Option<WakeRecord>>,
    /// A module's notice that has a record of its own, by message id.
    pub notice_records: &'a HashMap<String, Option<NoticeRecord>>,
    /// What came with each call's result, by the call's key.
    pub rode: &'a HashMap<String, Vec<Rode>>,
    /// The replies being written, oldest first.
    pub writing: &'a [Writing<'a>],
    pub standing: &'a AskStanding<'a>,
    /// Whom a reply that names no recipient went to, as the record of its
    /// call says ([`ReplyRecipient`]).
    pub recipient: &'a ReplyRecipient<'a>,
    /// Whether the Alfonso is in a turn now.
    pub live: bool,
}

/// Says how the ask stands that an `ask` call filed, and the ask's id once
/// it is known, given the call's key and whether the call itself failed.
pub type AskStanding<'a> = dyn Fn(&str, bool) -> (Standing, Option<String>) + 'a;

/// Whom the record of a `peer_send` call that answers a message without
/// naming its recipient says it went to, given the call's key and the sent
/// message's id as the call's own reply gives it, when the chat holds that
/// reply. `None` until the record is read, and when it confirms nobody.
pub type ReplyRecipient<'a> = dyn Fn(&str, Option<&str>) -> Option<Recipient> + 'a;

/// The context states and their revision for one session's stored messages.
pub struct Marks<'a> {
    pub states: &'a MapStates,
    pub session: SessionRef,
    pub revision: u64,
}

/// A reply the display stream holds and the chat's messages don't hold
/// whole yet. The stream is ahead of the messages: a runner stores a reply
/// when a step of it ends, and may store its start before that.
pub struct Writing<'a> {
    pub reply: &'a Live,
    /// The stored message with its id, when the chat holds one. The reply
    /// shows in that message's place, so no word of it shows twice and what
    /// came after it stays after it. With none, the reply follows the
    /// messages.
    pub in_place_of: Option<&'a str>,
    copy: Option<&'a Message>,
    /// What shows at each of its places, in order: a stored part once it
    /// stands for its live block, the live block as far as it shows until
    /// then ([`Live::pieces`]).
    pub pieces: Pieces<'a>,
    /// Whether a call the stream shows running can still be running
    /// ([`Transcript::calls_run`]); otherwise none shows running.
    calls_run: bool,
}

impl<'a> Writing<'a> {
    /// `reply`, with its stored `copy` if the chat holds one, as far as
    /// `reveal` shows it when it is the reply being paced. Without a reveal
    /// of its own the reply shows whole. `calls_run`: a call the stream
    /// shows running can still be running ([`Transcript::calls_run`]).
    pub fn new(
        reply: &'a Live,
        copy: Option<&'a Message>,
        reveal: Option<&Reveal>,
        calls_run: bool,
    ) -> Self {
        let reveal = reveal.filter(|reveal| reveal.of(reply));
        Writing {
            reply,
            in_place_of: copy.map(|copy| copy.message_id.as_str()),
            copy,
            pieces: reply.pieces(copy, reveal, calls_run),
            calls_run,
        }
    }

    /// When this reply next changes by time alone: a reply with no copy is
    /// let go [`crate::transcript::UNMATCHED_GRACE`] after it
    /// was complete, while the session is out of a turn (`in_turn` false).
    /// None while it isn't complete, or once it has a copy: the copy takes
    /// its places as soon as the reveal has shown their words, with no wait
    /// of its own.
    pub fn deadline(&self, in_turn: bool) -> Option<std::time::Instant> {
        match self.copy {
            Some(_) => None,
            None => self.reply.unmatched_at(&[], in_turn),
        }
    }

    /// Changes whenever what the reply shows does: which places show a
    /// stored part, and how much of each live block shows.
    pub fn shape(&self, hasher: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        self.reply.message_id.hash(hasher);
        self.pieces.landed.hash(hasher);
        for piece in &self.pieces.list {
            match piece {
                Piece::Stored { at, progress, .. } => {
                    (0u8, *at, progress.map(|call| phase_mark(&call.phase))).hash(hasher)
                }
                Piece::Live {
                    block,
                    words,
                    growing,
                } => (
                    1u8,
                    block.order,
                    block.reply_method,
                    words.len(),
                    *growing,
                    block.call.as_ref().map(|call| phase_mark(&call.phase)),
                )
                    .hash(hasher),
            }
        }
    }
}

/// A call's phase as a number, for [`Writing::shape`].
fn phase_mark(phase: &Phase) -> u8 {
    match phase {
        Phase::Running => 0,
        Phase::Answered => 1,
        Phase::Unanswered => 2,
    }
}

/// Which stored message each item or work entry came from. One message can
/// make several rows, and a folded row can hold parts of several messages.
pub type Origins = HashMap<String, String>;

/// Who replies, who receives messages and which transcript names the replies.
pub struct Identity<'a> {
    pub speaker: &'a str,
    pub addressee: Party,
    /// The chat is a run's transcript opened from Analytics, which shows
    /// the system's instructions and each module's prompt as an entry of
    /// its own ([`super::items::Prompt`]). Any other chat shows no system
    /// instructions and puts a module's prompt among the work, as a notice.
    pub prompts: bool,
    pub transcript: Option<&'a Transcript>,
    /// Whom the chat's `ask` calls go to, which their rows name.
    pub ask_to: AskTo,
}

impl<'a> Identity<'a> {
    pub fn alfonso(speaker: &'a str) -> Self {
        Self {
            speaker,
            transcript: None,
            addressee: Party::Alfonso {
                name: speaker.to_owned(),
                id: None,
            },
            prompts: false,
            ask_to: AskTo::Person,
        }
    }
}

pub fn items_with_origins(
    held: &Held,
    agent: &str,
    name_of: &dyn Fn(&str) -> Option<String>,
) -> (Vec<Item>, Origins) {
    build(
        held,
        &Identity::alfonso(agent),
        name_of,
        true,
        None,
        None,
        false,
    )
}

/// A saved page holds messages alone. What a live chat reads beside them is
/// missing: what woke the Alfonso (a peer's message, a worker's result), the
/// records of its tool calls, and how each ask it filed stands. `now` tells
/// today's times from other days' ([`Held::now`]).
pub fn recorded_items(
    messages: &[Message],
    speaker: &str,
    now: i64,
    zone: Zone,
) -> (Vec<Item>, Origins) {
    let held = Held {
        zone,
        now,
        messages,
        wakes: &HashMap::new(),
        notice_records: &HashMap::new(),
        rode: &HashMap::new(),
        writing: &[],
        standing: &|_, _| (Standing::Checking, None),
        recipient: &|_, _| None,
        live: false,
    };
    items_with_origins(&held, speaker, &|_| None)
}

/// The last run's ending belongs under its messages, even if it left no reply.
/// `computer` is what to call the computer that serves the chat.
pub fn run_ending(run: &LastRun, now: i64, zone: Zone, computer: &str) -> Option<Line> {
    run.ending_on(now, zone, computer)
        .map(|ending| ending_line(run, ending, false))
}

pub fn ending_line(run: &LastRun, ending: crate::transcript::Ending, countdown: bool) -> Line {
    use crate::transcript::Tone;
    Line {
        id: format!("run-ending:{}", run.run_id),
        tone: match ending.tone {
            Tone::Failed => LineTone::Failed,
            Tone::Stopped => LineTone::Stopped,
            Tone::Waiting => LineTone::Waiting,
        },
        icon: None,
        text: ending.words,
        countdown,
        more: None,
        actions: Vec::new(),
        said: ending.said.map(|said| SaidBy {
            from: said.who(),
            text: said.text,
            open: false,
        }),
        models: None,
    }
}

/// Projects a stored chat with the host that can serve its attached files.
pub fn stored_items(
    held: &Held,
    name: &str,
    name_of: &dyn Fn(&str) -> Option<String>,
    chat: &Key,
    read_only: bool,
) -> (Vec<Item>, Origins) {
    build(
        held,
        &Identity::alfonso(name),
        name_of,
        !read_only,
        Some(chat),
        None,
        false,
    )
}

/// Builds stored and live messages in one order, using `speaker` to name replies.
fn build(
    held: &Held,
    identity: &Identity<'_>,
    name_of: &dyn Fn(&str) -> Option<String>,
    ask_cards: bool,
    chat: Option<&Key>,
    marks: Option<&Marks<'_>>,
    details_say: bool,
) -> (Vec<Item>, Origins) {
    let projection = Projection {
        held,
        simple: &[],
        identity,
        name_of,
        ask_cards,
        chat,
        marks,
        says: uses_say(details_say, speaks_with_say(held.messages), held.writing),
        newest: held.live.then(|| newest_assistant(held.messages)).flatten(),
    };
    projection.complete(&mut Prefix::default(), 0)
}

/// Whether any of `messages` holds something said with the `say` tool.
fn speaks_with_say(messages: &[Message]) -> bool {
    messages.iter().any(|message| {
        message
            .parts
            .iter()
            .any(|part| matches!(part, Part::Message(_)))
    })
}

/// The host can know how the Alfonso speaks even when no held message says
/// anything to the person. Before the host answers, the messages can tell us.
fn uses_say(details_say: bool, stored_says: bool, writing: &[Writing]) -> bool {
    details_say || stored_says || writing.iter().any(|one| one.reply.speaks_with_say())
}

/// What making a chat's items needs to know of its stored messages before
/// it starts: where each message is, which is the Alfonso's newest, and
/// whether the chat uses `say`. The window reads it again when the stored
/// content changes or when the session details change what it knows about
/// `say`, not with every batch of streamed words.
pub struct History {
    /// The chat and the content revision this was read at.
    key: Key,
    revision: u64,
    /// Whether the details or any stored message names the `say` tool.
    says: bool,
    /// The messages held, and the older conversation (`Transcript::simple`:
    /// the person's and the Alfonso's words from before those messages,
    /// without the work between them), which stands before them when the
    /// chat shows the conversation alone.
    full: MessageIndex,
    simple: MessageIndex,
}

/// One list of stored messages, as [`History`] keeps it.
struct MessageIndex {
    /// Whether any message says something with `say`.
    says: bool,
    /// Where the Alfonso's newest message is.
    newest: Option<usize>,
    /// Where each message is, by its id; the first, should an id repeat.
    by_id: HashMap<String, usize>,
}

impl MessageIndex {
    fn new(messages: &[Message]) -> Self {
        let mut by_id = HashMap::with_capacity(messages.len());
        for (at, message) in messages.iter().enumerate() {
            by_id.entry(message.message_id.clone()).or_insert(at);
        }
        Self {
            says: speaks_with_say(messages),
            newest: newest_assistant(messages),
            by_id,
        }
    }
}

fn newest_assistant(messages: &[Message]) -> Option<usize> {
    messages
        .iter()
        .rposition(|message| message.role == Role::Assistant)
}

impl History {
    pub fn key(&self) -> &Key {
        &self.key
    }

    /// Whether `kept` was made from what `transcript` stores now, so `keep`
    /// would change nothing.
    pub fn holds(
        kept: Option<&Self>,
        key: &Key,
        transcript: &Transcript,
        details_say: bool,
    ) -> bool {
        kept.is_some_and(|held| {
            held.key == *key
                && held.revision == transcript.content_revision()
                && held.says == uses_say(details_say, held.full.says || held.simple.says, &[])
        })
    }

    /// The history of `key`'s `transcript`, read again into `kept` only if
    /// `kept` is of another chat or of an earlier revision, or the host's
    /// answer changes what is known of its use of `say`.
    pub fn keep<'a>(
        kept: &'a mut Option<Self>,
        key: &Key,
        transcript: &Transcript,
        details_say: bool,
    ) -> &'a Self {
        if !Self::holds(kept.as_ref(), key, transcript, details_say) {
            let full = MessageIndex::new(&transcript.messages);
            let simple = MessageIndex::new(&transcript.simple.messages);
            *kept = Some(Self {
                key: key.clone(),
                revision: transcript.content_revision(),
                says: uses_say(details_say, full.says || simple.says, &[]),
                full,
                simple,
            });
        }
        kept.as_ref().unwrap()
    }

    /// Whether the Alfonso speaks with `say`, including anything underway.
    pub fn says(&self, writing: &[Writing]) -> bool {
        uses_say(false, self.says, writing)
    }

    /// Whether a message is stored after `copy`, as the person's message
    /// accepted between two steps follows the reply before it.
    pub fn followed(&self, copy: &Message, messages: &[Message]) -> bool {
        self.full
            .by_id
            .get(&copy.message_id)
            .is_some_and(|&at| at + 1 < messages.len())
    }

    /// The stored copy of `reply` among `messages`, as `Live::stored_copy`
    /// finds it, without walking the whole chat: the message with its id,
    /// through the index.
    pub fn stored_copy<'a>(&self, reply: &Live, messages: &'a [Message]) -> Option<&'a Message> {
        self.full
            .by_id
            .get(&reply.message_id)
            .and_then(|&at| messages.get(at))
    }

    /// What is needed to make the chat's items from `held`, with `simple`,
    /// the older conversation, standing before its messages (empty when the
    /// chat does not show it).
    pub fn project<'a>(
        &self,
        held: &'a Held<'a>,
        simple: &'a [Message],
        identity: &'a Identity<'a>,
        name_of: &'a dyn Fn(&str) -> Option<String>,
        chat: &'a Key,
        read_only: bool,
    ) -> Projection<'a> {
        let newest = held
            .live
            .then(|| {
                self.full.newest.map(|at| simple.len() + at).or({
                    if simple.is_empty() {
                        None
                    } else {
                        self.simple.newest
                    }
                })
            })
            .flatten();
        Projection {
            held,
            simple,
            identity,
            name_of,
            ask_cards: !read_only,
            chat: Some(chat),
            marks: None,
            says: self.says(held.writing),
            newest,
        }
    }

    /// Where `projection`'s messages divide: everything before this place
    /// is as stored and no reply being written can change it. It is the
    /// first message a streamed reply stands in place of, or the Alfonso's
    /// newest message while it works, whichever comes first, and the end of
    /// the messages when there is neither.
    pub fn cut(&self, projection: &Projection) -> usize {
        let simple = !projection.simple.is_empty();
        let replaced = projection
            .held
            .writing
            .iter()
            .filter_map(|one| {
                let id = one.in_place_of?;
                if simple && let Some(&at) = self.simple.by_id.get(id) {
                    return Some(at);
                }
                self.full
                    .by_id
                    .get(id)
                    .map(|at| projection.simple.len() + at)
            })
            .min();
        projection.cut_at(replaced)
    }
}

/// One making of a chat's items: the messages (`simple`, then `held`'s),
/// the replies being written, and the names and settings the items are
/// worded with.
pub struct Projection<'a> {
    held: &'a Held<'a>,
    simple: &'a [Message],
    identity: &'a Identity<'a>,
    name_of: &'a dyn Fn(&str) -> Option<String>,
    ask_cards: bool,
    chat: Option<&'a Key>,
    marks: Option<&'a Marks<'a>>,
    says: bool,
    /// When the Alfonso works, a call with no end in its newest message
    /// is still running. Earlier calls without an end aren't running.
    newest: Option<usize>,
}

/// Everything the part before the cut was made from, apart from the names
/// and ask standings it looked up ([`KeptPrefix`]). A kept part is used
/// again only under the same mark. A time in it names its day when that
/// isn't `today`, so it is made again when the day changes.
#[derive(PartialEq, Eq)]
struct PrefixMark {
    revision: u64,
    marks_revision: Option<u64>,
    cut: usize,
    conversation: bool,
    says: bool,
    asks: Option<u64>,
    speaker: String,
    addressee: Party,
    prompts: bool,
    ask_to: AskTo,
    chat: Option<Key>,
    today: Option<chrono::NaiveDate>,
}

/// How an ask a call filed stands, and its id once known.
type AskState = (Standing, Option<String>);

/// A reply's call key and the sent message's id its own reply gave, as a
/// recipient was looked up by.
type RecipientLookup = (String, Option<String>);

/// The part of a chat before the cut, kept between makings: the builder's
/// state after its last message, before any closing pass.
pub struct KeptPrefix {
    mark: PrefixMark,
    state: Prefix,
    /// The Alfonso names and the ask standings looked up while making it,
    /// with the answers they gave, and the recipients the records of
    /// replies gave. They can change with no change of the transcript, so
    /// each is asked again before the part is used again.
    names: HashMap<String, Option<String>>,
    asks: HashMap<(String, bool), AskState>,
    recipients: HashMap<RecipientLookup, Option<Recipient>>,
}

impl<'a> Projection<'a> {
    pub fn with_marks(mut self, marks: Option<&'a Marks<'a>>) -> Self {
        self.marks = marks;
        self
    }
}

impl Projection<'_> {
    /// How many stored messages the chat is made from.
    // Only ever a count: no one asks whether a chat is empty this way.
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.simple.len() + self.held.messages.len()
    }

    /// The chat's items, making only the part from `cut` on when `kept`
    /// holds the part before it under the same mark; otherwise that part is
    /// made first and kept. `revision` is the transcript's content
    /// revision, `conversation` whether the older conversation is joined in
    /// front, and `asks` changes with what is known of the waiting asks.
    pub fn resume(
        &self,
        kept: &mut Option<KeptPrefix>,
        revision: u64,
        cut: usize,
        conversation: bool,
        asks: Option<u64>,
    ) -> (Vec<Item>, Origins) {
        let mark = PrefixMark {
            revision,
            marks_revision: self.marks.map(|marks| marks.revision),
            cut,
            conversation,
            says: self.says,
            asks,
            speaker: self.identity.speaker.to_owned(),
            addressee: self.identity.addressee.clone(),
            prompts: self.identity.prompts,
            ask_to: self.identity.ask_to.clone(),
            chat: self.chat.cloned(),
            today: crate::clock::day_of(self.held.now, self.held.zone),
        };
        // Other Alfonsos' names and the records of filed asks and of replies
        // can change independently of the transcript. Check only the ones
        // read while making the prefix instead of walking its messages again.
        if kept.as_ref().is_none_or(|p| {
            p.mark != mark
                || p.names.iter().any(|(id, name)| (self.name_of)(id) != *name)
                || p.asks
                    .iter()
                    .any(|((call, failed), state)| (self.held.standing)(call, *failed) != *state)
                || p.recipients.iter().any(|((call, sent), found)| {
                    (self.held.recipient)(call, sent.as_deref()) != *found
                })
        }) {
            let names = RefCell::new(HashMap::new());
            let asks = RefCell::new(HashMap::new());
            let recipients = RefCell::new(HashMap::new());
            let name_of = |id: &str| {
                let name = (self.name_of)(id);
                names.borrow_mut().insert(id.to_owned(), name.clone());
                name
            };
            let standing = |call: &str, failed: bool| {
                let state = (self.held.standing)(call, failed);
                asks.borrow_mut()
                    .insert((call.to_owned(), failed), state.clone());
                state
            };
            let recipient = |call: &str, sent: Option<&str>| {
                let found = (self.held.recipient)(call, sent);
                recipients
                    .borrow_mut()
                    .insert((call.to_owned(), sent.map(str::to_owned)), found.clone());
                found
            };
            let held = Held {
                standing: &standing,
                recipient: &recipient,
                ..*self.held
            };
            let state = Projection {
                held: &held,
                name_of: &name_of,
                ..*self
            }
            .prefix(cut);
            *kept = Some(KeptPrefix {
                mark,
                state,
                names: names.into_inner(),
                asks: asks.into_inner(),
                recipients: recipients.into_inner(),
            });
        }
        self.finish(&mut kept.as_mut().unwrap().state, cut)
    }

    fn cut_at(&self, replaced: Option<usize>) -> usize {
        replaced
            .into_iter()
            .chain(self.newest)
            .min()
            .unwrap_or_else(|| self.len())
    }

    fn range(&self, range: Range<usize>) -> impl Iterator<Item = (usize, &Message)> {
        let offset = self.simple.len();
        self.simple[range.start.min(offset)..range.end.min(offset)]
            .iter()
            .chain(
                &self.held.messages
                    [range.start.saturating_sub(offset)..range.end.saturating_sub(offset)],
            )
            .enumerate()
            .map(move |(at, message)| (range.start + at, message))
    }

    fn prefix(&self, cut: usize) -> Prefix {
        let mut prefix = Prefix::default();
        self.visit(&mut prefix, |b| {
            for (at, message) in self.range(0..cut) {
                b.stored(message, None, at < self.simple.len());
            }
        });
        prefix
    }

    fn finish(&self, prefix: &mut Prefix, cut: usize) -> (Vec<Item>, Origins) {
        // An answer can update an earlier ask, and the closing passes need
        // to see both halves. Keep the state before those changes for the
        // next piece of text.
        self.complete(&mut prefix.clone(), cut)
    }

    fn complete(&self, prefix: &mut Prefix, cut: usize) -> (Vec<Item>, Origins) {
        self.visit(prefix, |b| {
            self.messages(b, cut..self.len());
            for one in self
                .held
                .writing
                .iter()
                .filter(|one| one.in_place_of.is_none())
            {
                b.origin = Some(one.reply.message_id.as_str());
                b.writing(one);
            }
        });
        let made = &mut prefix.made;
        made.settle_quotes();
        made.settle_replies(self.held.live, self.says);
        made.note_fallbacks(self.ask_cards);
        (
            std::mem::take(&mut made.items),
            std::mem::take(&mut made.origins),
        )
    }

    fn messages<'a>(&'a self, b: &mut Builder<'a, '_>, range: Range<usize>) {
        for (at, message) in self.range(range) {
            let stream = self
                .held
                .writing
                .iter()
                .find(|one| one.in_place_of == Some(message.message_id.as_str()));
            b.stored(message, stream, at < self.simple.len());
        }
    }

    fn visit<'a>(
        &'a self,
        prefix: &mut Prefix,
        project: impl for<'d> FnOnce(&mut Builder<'a, 'd>),
    ) {
        let as_set = AsSet {
            speaker: self.identity.speaker,
            addressee: &self.identity.addressee,
            prompts: self.identity.prompts,
            ask_to: &self.identity.ask_to,
            ask_cards: self.ask_cards,
            chat: self.chat,
            has_transcript: self.identity.transcript.is_some(),
            zone: self.held.zone,
            now: self.held.now,
        };
        let newest = self.newest.and_then(|at| self.range(at..at + 1).next());
        let mut door = Running {
            held: self.held,
            transcript: self.identity.transcript,
            name_of: self.name_of,
            marks: self.marks,
            says: self.says,
            newest: newest.map(|(_, message)| message.message_id.as_str()),
            told: &mut prefix.told,
        };
        project(&mut Builder {
            as_set,
            door: &mut door,
            made: &mut prefix.made,
            origin: None,
            simple_row: false,
        });
    }
}

/// What the whole chat is made with. A change of any of it makes everything
/// anew, so a message may use it without asking.
#[derive(Clone, Copy)]
struct AsSet<'a> {
    speaker: &'a str,
    addressee: &'a Party,
    /// The system's instructions and each module's prompt stand as
    /// entries of their own ([`Identity::prompts`]).
    prompts: bool,
    /// Whom the chat's `ask` calls go to ([`Identity::ask_to`]).
    ask_to: &'a AskTo,
    ask_cards: bool,
    chat: Option<&'a Key>,
    /// Standalone scene files have no transcript, and with it no side data.
    has_transcript: bool,
    zone: Zone,
    /// Only its day counts: a time from another day carries its day.
    now: i64,
}

/// Turns the messages of a chat of either subject into items.
///
/// It reads the message it is given, what the whole chat is set to, and the
/// answers of its [`Door`], and nothing else: who keeps a message's items
/// asks the same questions again to know whether they still hold.
struct Builder<'a, 'd> {
    as_set: AsSet<'a>,
    door: &'d mut dyn Door<'a>,
    made: &'d mut Made,
    origin: Option<&'a str>,
    /// Simple pages already contain just the answer parts. Their ids never
    /// borrow delivery facts from a different page of the full transcript.
    simple_row: bool,
}

/// A call whose result came with messages, for the place that shows them.
#[derive(Clone, Debug, PartialEq)]
struct Rider {
    /// The call's own row.
    row: String,
    key: String,
    /// When the result came, or zero where the record doesn't say.
    at: i64,
}

/// What of a call says where its riders stand.
struct Ride<'a> {
    row: String,
    key: Option<&'a str>,
    started: Option<u64>,
    finished: Option<u64>,
    written: Option<i64>,
}

/// [`riders`] of a reply being written. `name` gives the name a message
/// first streamed under.
fn riders_of(one: &Writing, twice: &Twice, name: impl Fn(&str) -> String) -> Vec<Vec<Rider>> {
    riders(one.pieces.list.iter().map(|piece| match piece {
        Piece::Stored { at, part, .. } => {
            let copy = one.copy?;
            let ordered = copy.placement() == Placement::Ordered;
            let name = || name(&copy.message_id);
            let row = || stored_row(&name(), copy, *at, part, ordered, &twice.stored);
            stored_ride(copy, part, row)
        }
        Piece::Live { block, .. } => {
            let call = block.call.as_ref()?;
            Some(Ride {
                row: live_row(&name(&one.reply.message_id), block, &twice.live),
                key: call.call_key.as_deref(),
                started: call.started_at_ms,
                finished: call.finished_at_ms,
                written: None,
            })
        }
    }))
}

/// The row of the part at index `n` of a stored message that first streamed
/// under `name`. A call has one row from its announcement on the stream to
/// its stored part, whatever place either gives it ([`call_row`]).
fn stored_row(
    name: &str,
    message: &Message,
    n: usize,
    part: &Part,
    ordered: bool,
    repeated: &HashSet<&str>,
) -> String {
    match call_row::of_part(part) {
        Some(call) if !repeated.contains(call) => call_row::id(name, call),
        _ => message.order_of(n).filter(|_| ordered).map_or_else(
            || format!("{}:{n}", message.message_id),
            |order| ordered_row(name, order),
        ),
    }
}

/// The row of a call as the display stream holds it.
fn live_row(name: &str, block: &Block, repeated: &HashSet<&str>) -> String {
    match call_row::of_block(block) {
        Some(call) if !repeated.contains(call) => call_row::id(name, call),
        _ => ordered_row(name, block.order),
    }
}

/// A stored call, as [`riders`] asks for it.
fn stored_ride<'p>(
    message: &'p Message,
    part: &'p Part,
    row: impl FnOnce() -> String,
) -> Option<Ride<'p>> {
    let went = Went::stored(message, part)?;
    Some(Ride {
        row: row(),
        key: went.call_key,
        started: went.started_at_ms,
        finished: went.finished_at_ms,
        written: went.written_at_ms,
    })
}

/// Whether what came with a result is a message to the Fonso, not a
/// module's own line that asks nothing.
fn is_arrival(one: &Rode) -> bool {
    one.notice_record.is_some()
        || one
            .wake
            .as_ref()
            .is_some_and(|record| !record.items.is_empty())
}

/// For each piece of a message, the calls whose messages stand after it.
/// They stand after the last call that had begun when the result came, not
/// right under their own: of two calls that run side by side, the first
/// one's messages come once the second one's row stands, and must not push
/// it down. A call without its times keeps them under itself.
fn riders<'a>(pieces: impl IntoIterator<Item = Option<Ride<'a>>>) -> Vec<Vec<Rider>> {
    let pieces: Vec<_> = pieces.into_iter().collect();
    let mut after: Vec<Vec<Rider>> = vec![Vec::new(); pieces.len()];
    for (own, ride) in pieces.iter().enumerate() {
        let Some(ride) = ride else {
            continue;
        };
        let Some(key) = ride.key else {
            continue;
        };
        let begun = |other: &Option<Ride>| {
            let started = other.as_ref().and_then(|other| other.started);
            started.is_some_and(|started| ride.finished.is_some_and(|end| started < end))
        };
        let host = pieces[own + 1..].iter().rposition(begun);
        after[host.map_or(own, |at| own + 1 + at)].push(Rider {
            row: ride.row.clone(),
            key: key.to_owned(),
            at: ride
                .finished
                .map(|ms| ms as i64)
                .or(ride.written)
                .unwrap_or(0),
        });
    }
    for riders in &mut after {
        riders.sort_by_key(|rider| rider.at);
    }
    after
}

/// A reply the person reads, of a stored message another model answered:
/// where the note that says so can go ([`Builder::note_fallbacks`]).
#[derive(Clone)]
#[cfg_attr(test, derive(Debug, PartialEq))]
struct FallbackReply {
    /// The reply's place among the items.
    at: usize,
    /// The place after the reply and what it sends with it.
    after: usize,
    /// The stored message's id, which the note's origin names.
    message: String,
    /// The note's key: made from the name the reply first streamed under,
    /// so it stays the same when the runner gives the reply a stored id.
    key: String,
    /// Shown from the display stream as far as its pacing has come, not
    /// yet as stored.
    live: bool,
    models: crate::transcript::ModelFallback,
}

/// What a builder made so far, before any closing passes.
#[derive(Clone, Default)]
#[cfg_attr(test, derive(Debug, PartialEq))]
struct Made {
    items: Vec<Item>,
    origins: Origins,
    /// The last item is a block of work that the next entry joins.
    open: bool,
    /// The Alfonso's messages that quote the person, as the item's place
    /// and the id of the message quoted.
    answers_to: Vec<(usize, String)>,
    /// The person's messages, as the item's place and the message's id.
    written: Vec<(usize, String)>,
    /// The place of each tentative reply and how its own step speaks.
    /// A later call can still make the words commentary.
    replies: Vec<(usize, ReplyMethod)>,
    /// The replies of messages another model answered, in the order they
    /// were added.
    fallback_replies: Vec<FallbackReply>,
}

/// A chat made up to some message, before any closing passes.
#[derive(Clone, Default)]
#[cfg_attr(test, derive(Debug, PartialEq))]
struct Prefix {
    made: Made,
    told: Told,
}

pub fn ordered_row(name: &str, order: u64) -> String {
    format!("{name}:o{order}")
}

/// A tool may still be running in the same step. Match the exact notice
/// to the live row, not another message with the same words.
pub fn live_notice_row(chat: &Transcript, key: &str) -> Option<String> {
    chat.live.iter().chain(&chat.finished).find_map(|live| {
        live.blocks
            .iter()
            .find(|block| {
                block.kind == BlockKind::Message
                    && !block.withdrawn
                    && !block.text.trim().is_empty()
                    && block.call_key.as_deref() == Some(key)
            })
            .map(|block| ordered_row(chat.streamed_as(&live.message_id), block.order))
    })
}

impl<'a> Builder<'a, '_> {
    /// Keep a fold or keyboard pick on the same block through a rename
    /// and the switch to a saved message. Order can skip undrawn blocks,
    /// so distinguish it from a stored part index (a plain decimal suffix).
    fn block_id(&mut self, message: &str, order: u64) -> String {
        ordered_row(&self.door.streamed_as(message), order)
    }

    fn stored(&mut self, message: &'a Message, stream: Option<&Writing<'a>>, simple: bool) {
        self.simple_row = simple;
        #[cfg(any(test, feature = "test-support"))]
        STORED_VISITS.set(STORED_VISITS.get() + 1);
        self.origin = Some(message.message_id.as_str());
        match &message.role {
            Role::User => self.user(message),
            Role::Assistant => match stream {
                Some(one) => self.writing(one),
                None => self.assistant(message),
            },
            Role::Other(role) if self.as_set.prompts && role == "system" => {
                let system = super::excerpt::prompt(message, PromptFrom::System, String::new());
                if let Some(system) = system {
                    self.push(Item::Prompt(system));
                }
            }
            // A tool's result: its call is a part of the Alfonso's message
            // before it.
            Role::Tool | Role::Other(_) => {}
        }
        self.failed(message);
    }

    /// Why the message failed, as a line under what it holds.
    fn failed(&mut self, message: &Message) {
        if let Some(error) = &message.error {
            self.push(Item::Line(Line {
                id: format!("{}:failed", message.message_id),
                tone: LineTone::Failed,
                icon: None,
                text: error.summary(),
                countdown: false,
                more: None,
                actions: Vec::new(),
                said: error.said().map(|words| SaidBy {
                    from: who_said("provider"),
                    text: words.to_string(),
                    open: false,
                }),
                models: None,
            }));
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static STORED_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
thread_local! {
    /// The rows the notes another model answered moved, since last taken
    /// ([`Builder::note_fallbacks`]).
    static NOTE_MOVES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many stored messages were read into items on this thread, since last
/// asked.
#[cfg(any(test, feature = "test-support"))]
pub fn take_stored_visits() -> usize {
    STORED_VISITS.replace(0)
}

/// The calls a reply being written holds more than once, whose rows are named
/// by their place and not by the call's id. Each source is checked by itself:
/// the very same call normally occurs once in each. During handover the rows
/// drawn together are checked, too, in case the two sources put the same call
/// at different places.
#[derive(Default)]
struct Twice<'a> {
    live: HashSet<&'a str>,
    stored: HashSet<&'a str>,
}

impl<'a> Twice<'a> {
    fn of(one: &'a Writing) -> Self {
        let live = one.reply.blocks.iter();
        let mut twice = Twice {
            live: call_row::repeated(live.filter_map(call_row::of_block)),
            stored: HashSet::new(),
        };
        if let Some(copy) = one.copy {
            let stored = copy.parts.iter();
            twice.stored = call_row::repeated(stored.filter_map(call_row::of_part));
            let both = call_row::repeated(one.pieces.list.iter().filter_map(|piece| match piece {
                Piece::Stored { part, .. } => call_row::of_part(part),
                Piece::Live { block, .. } => call_row::of_block(block),
            }));
            twice.stored.extend(&both);
            twice.live.extend(both);
        }
        twice
    }
}

/// What is known of how a call went, from the stored message that holds it
/// or from the display stream.
struct Went<'a> {
    failed: bool,
    ended: bool,
    /// The call can still be running: it is in the newest message of an
    /// Alfonso that works, or the stream says it runs. A call with no end
    /// anywhere else was cut off, and runs no more.
    may_run: bool,
    started_at_ms: Option<u64>,
    finished_at_ms: Option<u64>,
    /// Why it ended without an answer, as the runner says it.
    unanswered: Option<&'a str>,
    call_key: Option<&'a str>,
    /// When the message that holds it was written, for a call with no
    /// times of its own.
    written_at_ms: Option<i64>,
    full_arguments: Option<&'a str>,
    output: Option<&'a str>,
    /// The model is still writing the call's input: the display stream
    /// holds only its start, which isn't yet whole JSON.
    writing: bool,
    /// The call's input is held whole. A runner may show a call before it
    /// sends the call's input, and a missing field then means "not known
    /// yet", not "left out": an `ask` with no `action` is not yet known to
    /// file a question, and a `peer_send` with no `agent` is not yet known
    /// to have gone to nobody named.
    input_known: bool,
    /// The view pin of a stored call, its input as stored, and the fields
    /// the chat cut from that input: what tells a resumed web search
    /// ([`crate::resumed::is_resumed`]). A call
    /// the display stream holds has none.
    pinned: Option<(&'a str, &'a Input, &'a [String])>,
    /// The view pin a call names: a stored call's, input or none, or the
    /// one a display-stream frame gives.
    pin: Option<&'a str>,
}

impl<'a> Went<'a> {
    /// How the stored call went, with the display stream's `call` filling
    /// in what the stored copy doesn't say yet: that it runs, when it
    /// started, and how it ended. Only a call the copy hasn't ended gets
    /// any ([`Live::pieces`]).
    fn with_progress(self, call: &'a LiveCall) -> Went<'a> {
        Went {
            failed: self.failed || call.is_error,
            ended: self.ended || call.ended(),
            may_run: self.may_run || call.phase == Phase::Running,
            started_at_ms: self.started_at_ms.or(call.started_at_ms),
            finished_at_ms: self.finished_at_ms.or(call.finished_at_ms),
            unanswered: self.unanswered.or(call.unanswered.as_deref()),
            call_key: self.call_key.or(call.call_key.as_deref()),
            ..self
        }
    }

    /// From `part`, if it is a tool call, stored in `message`. Whether it
    /// can still run is for the caller to say.
    fn stored(message: &'a Message, part: &'a Part) -> Option<Went<'a>> {
        let Part::Tool {
            is_error,
            status,
            started_at_ms,
            finished_at_ms,
            unanswered,
            call_key,
            arguments,
            arguments_truncated,
            content,
            input,
            schema_pin,
            input_truncated_fields,
            ..
        } = part
        else {
            return None;
        };
        Some(Went {
            failed: stored_failed(part),
            ended: finished_at_ms.is_some()
                || status.is_some()
                || is_error.is_some()
                || unanswered.is_some(),
            may_run: false,
            started_at_ms: *started_at_ms,
            finished_at_ms: *finished_at_ms,
            unanswered: unanswered.as_deref(),
            call_key: call_key.as_deref(),
            written_at_ms: message.created_at_ms,
            full_arguments: arguments.as_deref().filter(|_| !arguments_truncated),
            output: content.as_deref(),
            writing: false,
            input_known: input.is_some()
                || arguments
                    .as_deref()
                    .is_some_and(|json| serde_json::from_str::<Input>(json).is_ok()),
            pinned: schema_pin
                .as_deref()
                .zip(input.as_deref())
                .map(|(pin, input)| (pin, input, input_truncated_fields.as_slice())),
            pin: schema_pin.as_deref(),
        })
    }
}

/// Whether the stored tool call `part` failed, by its own error state. A
/// call's row and the call dialog's head both go by this.
pub fn stored_failed(part: &Part) -> bool {
    matches!(part, Part::Tool { is_error, status, .. }
        if *is_error == Some(true) || status.as_deref() == Some("error"))
}

/// What the end of a call's row says of a call that ended without an
/// answer (why, as its runner says it) or that failed. `None` for any other
/// call, where the tool's own words stand. The call dialog's head says the
/// same of a call it steps to.
pub fn ended_note(unanswered: Option<&str>, failed: bool) -> Option<Trailing> {
    if let Some(why) = unanswered {
        let mut why = why.replace('_', " ");
        if let Some(first) = why.get_mut(0..1) {
            first.make_ascii_uppercase();
        }
        Some(Trailing::Text(Note::new(why, Tone::Muted)))
    } else if failed {
        Some(Trailing::Text(Note::new("Failed", Tone::Danger)))
    } else {
        None
    }
}

/// A module's name as a notice's sender is shown.
fn sender(module: &str) -> String {
    if let Some(name) = crate::module_names::plain(module) {
        return name.into();
    }
    match module {
        "" => "Notice".into(),
        other => {
            let mut name = other.to_string();
            if let Some(first) = name.get_mut(0..1) {
                first.make_ascii_uppercase();
            }
            name
        }
    }
}

/// Text put into the chat for the Alfonso, without the tags it is wrapped
/// in.
fn unwrapped(text: &str) -> String {
    text.replace("<system-reminder>", "")
        .replace("</system-reminder>", "")
        .trim()
        .to_string()
}

/// Fit the message on one line. An arrow and a colon need not mark a
/// recipient: the colon may belong to JSON, and `**` can be literal code.
fn preview(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The person's words, apart from the lines they start with that quote the
/// Alfonso (each marked with ">").
pub fn quoting(written: &str) -> (Option<String>, String) {
    let written = written.trim();
    let mut quoted = Vec::new();
    let mut rest = written;
    while let Some(line) = rest.lines().next().filter(|line| line.starts_with('>')) {
        quoted.push(line.trim_start_matches('>').trim());
        rest = rest[line.len()..].trim_start_matches('\n');
    }
    let quote = quoted.join(" ");
    let quote = quote.split_whitespace().collect::<Vec<_>>().join(" ");
    (
        (!quote.is_empty()).then_some(quote),
        rest.trim().to_string(),
    )
}

/// What a notice about a command left in the background says, as one line:
/// "[BACKGROUND BASH COMPLETED]" over "- task <id> <what>".
fn background(body: &str) -> Option<String> {
    let rest = body.strip_prefix("[BACKGROUND BASH ")?;
    let (how, rest) = rest.split_once("]\n- ")?;
    let rest = rest.strip_prefix("task ").unwrap_or(rest);
    let (_, about) = rest.lines().next()?.split_once(' ')?;
    let about = about.split(':').next().unwrap_or(about);
    Some(format!(
        "{} {about}",
        if how == "COMPLETED" {
            "A background command ended"
        } else {
            "A background command is still running"
        }
    ))
}

impl<'a> Builder<'a, '_> {
    fn clock(&self, at: i64) -> String {
        written_at(at, self.as_set.now, self.as_set.zone)
    }

    fn name(&mut self, agent_id: &str, given: Option<&str>) -> String {
        given
            .map(str::to_string)
            .or_else(|| self.door.name(agent_id))
            .unwrap_or_else(|| "Unknown".into())
    }

    /// Whom a `peer_send` reply that names no recipient went to: the
    /// recipient's name, its agent id where known, and the sent message's
    /// id where the record gives it. `call_key` is the key of a send that
    /// didn't fail, `answers` the id of the message it answers, and `sent`
    /// the sent message's id from the call's own reply.
    ///
    /// Prefrontal's record of the send names the Alfonso it went to by id,
    /// which counts only when this window knows that Alfonso's name. Without
    /// it, the arrival of the message it answers names its sender, when the
    /// chat still holds that arrival and it named one. The reply's words are
    /// never read for a recipient: they can quote or discuss another Alfonso.
    fn replied_to(
        &mut self,
        call_key: Option<&str>,
        answers: &str,
        sent: Option<&str>,
    ) -> (String, Option<String>, Option<String>) {
        let recorded = call_key
            .and_then(|key| self.door.recipient(key, sent))
            .and_then(|found| Some((self.door.name(&found.agent)?, found)));
        if let Some((name, found)) = recorded {
            return (name, Some(found.agent), found.message);
        }
        match self.door.sender_of(answers) {
            Some((name, agent)) => (name, agent, None),
            None => ("Unknown".into(), None, None),
        }
    }

    /// Adds `item`, which ends the block of work before it.
    fn push(&mut self, item: Item) {
        self.remember_origin(item.id());
        self.made.open = false;
        self.made.items.push(item);
    }

    /// Adds `entry` to the block of work the chat ends on, or starts one.
    fn work(&mut self, entry: Entry) {
        self.remember_origin(entry.id());
        if self.made.open
            && let Some(Item::Work { entries, .. }) = self.made.items.last_mut()
        {
            entries.push(entry);
            return;
        }
        self.made.items.push(Item::Work {
            id: format!("w:{}", entry.id()),
            entries: vec![entry],
        });
        self.made.open = true;
    }

    fn remember_origin(&mut self, key: &str) {
        if let Some(message) = self.origin {
            let origins = &mut self.made.origins;
            origins.insert(key.to_string(), message.to_string());
        }
    }

    fn notice(
        &mut self,
        id: String,
        from: String,
        text: String,
        whole: &str,
        at: i64,
        woken: bool,
    ) {
        if !text.is_empty() {
            let time = self.clock(at);
            self.work(Entry::Notice(Notice {
                id,
                from,
                text,
                whole: Arc::from(whole),
                woke: (woken && !time.is_empty())
                    .then(|| words::woke_line(self.as_set.speaker, &time)),
                time,
            }));
        }
    }

    /// Learns the rooms a notice names: "##fleet-notices (rm_…)".
    fn learn_rooms(&mut self, text: &str) {
        for line in text.lines() {
            let Some((name, rest)) = line.split_once(" (rm_") else {
                continue;
            };
            let Some((id, _)) = rest.split_once(')') else {
                continue;
            };
            let name = name.trim().trim_start_matches('#').trim();
            if !name.is_empty() && line.trim_start().starts_with('#') {
                self.door.names_room(format!("rm_{id}"), format!("#{name}"));
            }
        }
    }

    /// One arrival from a wake record. In an Alfonso's chat the person's
    /// answer to an ask goes on its card instead of having its own row.
    fn arrived(
        &mut self,
        item: &WakeItem,
        wake: &WakeRecord,
        delivered: Option<&Arc<str>>,
        woke: Option<&str>,
        id: String,
    ) -> Option<Arrival> {
        let text = preview(&item.excerpt);
        let reading = words::Body::Text(words::Words::for_wake(item, wake, delivered));
        let mut row = Arrival {
            id,
            reading: Arc::new(ArrivalReading {
                opens: opens::opens(item, None),
                ..ArrivalReading::default()
            }),
            from: Party::Mark(Mark::Notice, None),
            to: None,
            subject: None,
            lead: None,
            text,
            time: self.clock(item.at),
            urgent: false,
            ended: None,
            status: None,
        };
        match &item.refs {
            WakeRefs::PeerMessage { id } => {
                let from = item
                    .from
                    .as_ref()
                    .map(|from| self.name(&from.agent_id, from.display_name.as_deref()))
                    .unwrap_or_else(|| "Unknown".into());
                let to = item.to.as_ref().map(|to| Party::Alfonso {
                    name: self.name(&to.agent_id, to.display_name.as_deref()),
                    id: Some(to.agent_id.clone()),
                });
                // An arrival that names no sender says nothing of whom a
                // reply to it goes to.
                if let Some(sender) = &item.from {
                    let agent = Some(sender.agent_id.clone()).filter(|agent| !agent.is_empty());
                    self.door.arrived_from(id, (from.clone(), agent));
                }
                if item.from.is_none() || item.to.is_none() {
                    Arc::make_mut(&mut row.reading).title = Some(match (&item.from, &to) {
                        (Some(_), _) => from.clone(),
                        (_, Some(Party::Alfonso { name, .. })) => name.clone(),
                        _ => Mark::Message.name().into(),
                    });
                }
                row.from = Party::Alfonso {
                    name: from,
                    id: item.from.as_ref().map(|from| from.agent_id.clone()),
                };
                row.to = Some(to.unwrap_or_else(|| self.as_set.addressee.clone()));
            }
            WakeRefs::RoomPost {
                room,
                first_seq,
                last_seq,
            } => {
                let posts = last_seq.saturating_sub(*first_seq) + 1;
                // The excerpt starts with who wrote the newest post.
                let (who, said) = match row.text.split_once(": ") {
                    Some((who, said))
                        if !who.is_empty()
                            && who.chars().all(|c| {
                                c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-'
                            }) =>
                    {
                        (Some(who.to_string()), said.to_string())
                    }
                    _ => (None, row.text.clone()),
                };
                row.from = Party::Mark(Mark::Rooms, None);
                row.subject = self.door.room(room);
                // Several posts: how many, then the newest one's words.
                row.lead = if posts > 1 {
                    Some(format!("{posts} posts"))
                } else {
                    who
                };
                row.text = said;
            }
            WakeRefs::WorkerQuestion { .. } => row.from = Party::Mark(Mark::WorkerAsks, None),
            WakeRefs::WorkResult { .. } => {
                row.from = Party::Mark(Mark::Worker, None);
                // The record says the work's title and how it ended:
                // "<title> — finished".
                if let Some((title, how)) = row.text.rsplit_once(" \u{2014} ")
                    && !how.contains(' ')
                {
                    let mut how = how.to_string();
                    if let Some(first) = how.get_mut(0..1) {
                        first.make_ascii_uppercase();
                    }
                    row.subject = Some(title.to_string());
                    row.text = how;
                }
            }
            WakeRefs::SidekickAnswer { .. } => {
                row.from = Party::Mark(Mark::Sidekick, None);
                let said = row
                    .text
                    .strip_prefix("[SIDEKICK ANSWER]")
                    .map(|rest| rest.trim_start_matches([' ', ':']).to_string());
                if let Some(said) = said {
                    row.text = said;
                }
            }
            WakeRefs::ApprovalCard { .. } => row.from = Party::Mark(Mark::Approval, None),
            WakeRefs::AskAnswer {
                ask,
                question,
                answer,
                by_person,
                ..
            } => {
                if *by_person && self.as_set.ask_cards {
                    let page = Arc::new(words::Page {
                        mark: Mark::Ask,
                        title: question.clone(),
                        time: row.time.clone(),
                        woke: woke.map(str::to_owned),
                        reason: Some(words::ASK_UNAVAILABLE.into()),
                        body: reading,
                    });
                    let given = Given {
                        ask: ask.clone(),
                        question: question.clone(),
                        answer: match answer {
                            Answer::Option(label) => label.clone(),
                            Answer::Text(words) => words.clone(),
                            Answer::Form { answered, total } => {
                                format!("Answered {answered} of {total} questions")
                            }
                        },
                        id: format!("{}:answer", row.id),
                        page,
                    };
                    if let Some(card) = self.door.answered(&mut self.made.items, given) {
                        self.push(Item::Ask(card));
                    }
                    return None;
                }
                row.from = Party::Mark(Mark::Ask, None);
                if !by_person {
                    row.subject = Some("No answer".into());
                    row.lead = Some("The default applied.".into());
                    row.text = question.clone();
                }
            }
            WakeRefs::Notice { family, title } => {
                if family == "flow_digest" {
                    row.from = Party::Mark(Mark::Flow, None);
                    // A flow's digest starts with the flow's name.
                    if let Some((flow, rest)) = row.text.split_once(": ") {
                        let flow = flow.split(" v").next().unwrap_or(flow);
                        if !flow.is_empty()
                            && flow
                                .chars()
                                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
                        {
                            row.subject = Some(flow.to_string());
                            row.text = rest.to_string();
                        }
                    }
                } else if !title.is_empty() {
                    row.subject = Some(title.clone());
                }
            }
            WakeRefs::Unknown { .. } => {}
        }
        Arc::make_mut(&mut row.reading).body = Some(reading);
        Some(row)
    }

    /// A module's notice with a record of its own. The module that runs
    /// shell commands writes one about a command left in the background,
    /// and that one is a command's card. Any other record is that module's
    /// notice: it is named for its module and says the notice's own first
    /// line, never "Ended" or an exit code it does not have.
    fn recorded(
        record: &NoticeRecord,
        wake: Option<&WakeRecord>,
        delivered: Option<&Arc<str>>,
        time: String,
        id: String,
    ) -> Arrival {
        let data = &record.data;
        let text = |key: &str| data.get(key).and_then(Value::as_str).unwrap_or_default();
        // A watch that saw its pattern reports while its command goes on, so
        // that record is neither an end nor a plain "still running".
        let matched = text("watch_reason") == "pattern_match";
        let running = record.view.contains("still_running")
            || text("kind") == "still_running"
            || text("status") == "running";
        let ms = ["duration_ms", "elapsed_ms"]
            .into_iter()
            .find_map(|key| data.get(key).and_then(Value::as_i64));
        let about = match text("description") {
            "" => first_line(text("command")),
            described => described,
        };
        let took = ms.map(|ms| {
            if running {
                format!("{} so far", lasted(ms))
            } else {
                lasted(ms)
            }
        });
        let printed = match text("watch_match") {
            seen if matched && !seen.is_empty() => Some(format!("Printed \u{201c}{seen}\u{201d}")),
            _ => None,
        };
        let said: Vec<String> = [Some(about.to_string()), took, printed]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect();
        let subject = if matched {
            "Watch matched"
        } else if running {
            "Still running"
        } else {
            "Ended"
        };
        let one = wake
            .filter(|wake| wake.items.len() == 1 && wake.omitted_items.unwrap_or_default() == 0);
        let opens = one.map_or_else(
            || opens::opens_notice(record),
            |wake| opens::opens(&wake.items[0], Some(record)),
        );
        let command = words::Command::from_record(record);
        let reading_title = if let Some(command) = &command {
            Some(
                command
                    .description
                    .clone()
                    .unwrap_or_else(|| Mark::Command.name().into()),
            )
        } else {
            Some(sender(&record.sender))
        };
        let reading = command.map_or_else(
            || {
                let text = one
                    .map(|wake| words::Words::for_wake(&wake.items[0], wake, delivered))
                    .or_else(|| {
                        delivered
                            .filter(|text| !text.is_empty())
                            .map(|text| words::Words::whole(text.clone()))
                    });
                let text = text
                    .filter(|text| !text.excerpt)
                    .or_else(|| {
                        data.get("text")
                            .and_then(Value::as_str)
                            .map(words::Words::whole)
                    })
                    .or_else(|| one.map(|wake| words::Words::for_wake(&wake.items[0], wake, None)))
                    .unwrap_or_else(|| words::Words::whole(about));
                words::Body::Text(text)
            },
            words::Body::Command,
        );
        let (mark, subject, text, ended) = match &reading {
            words::Body::Text(notice) => (
                Mark::Notice,
                sender(&record.sender),
                first_line(&notice.text).to_string(),
                None,
            ),
            _ => (
                Mark::Command,
                subject.to_string(),
                said.join(" \u{b7} "),
                data.get("exit_code").and_then(Value::as_i64).map(|code| {
                    Note::new(
                        format!("Exit {code}"),
                        if code == 0 {
                            Tone::Success
                        } else {
                            Tone::Danger
                        },
                    )
                }),
            ),
        };
        Arrival {
            id,
            reading: Arc::new(ArrivalReading {
                opens,
                body: Some(reading),
                title: reading_title,
                woke: None,
            }),
            from: Party::Mark(mark, None),
            to: None,
            subject: Some(subject),
            lead: None,
            text,
            time,
            urgent: false,
            ended,
            status: None,
        }
    }

    /// Keep delivery separate from the heading. Even a single row with no
    /// heading can arrive with a result while the Fonso is still working.
    fn together(&mut self, id: String, mut rows: Vec<Arrival>, delivery: Delivery) {
        if rows.is_empty() {
            return;
        }
        if let Delivery::Woken(time) = &delivery
            && !time.is_empty()
        {
            let line = words::woke_line(self.as_set.speaker, time);
            for row in &mut rows {
                Arc::make_mut(&mut row.reading).woke = Some(line.clone());
            }
        }
        self.push(Item::Arrivals(Arrivals {
            id,
            delivery: Some(delivery),
            rows,
        }));
    }

    /// A message in the user's place: the person's words, what woke the
    /// Alfonso, or a module's message to it.
    fn user(&mut self, message: &Message) {
        if message.marks.hand_off {
            self.hand_off(message);
        } else {
            self.received(message);
        }
    }

    /// A voice call's hand-off: the call module's message to the Alfonso,
    /// which carries what the person said on the call inside the module's
    /// framing for the Alfonso. The framing is not the person's words, so
    /// the line in its place never quotes it: it has the person's words
    /// when the module's record of the call holds them, and says only where
    /// the message came from otherwise. The line's id is the same either
    /// way, so nothing below it moves when the record arrives. The message
    /// as the module sent it is kept beside the line, made as any other
    /// module's message is, for the settings that show it.
    fn hand_off(&mut self, message: &Message) {
        let start = self.made.items.len();
        let written = self.made.written.len();
        // A block of work the chat ends on stands outside the hand-off, so
        // the module's message must not join it: there it would show its
        // framing wherever the line shows instead.
        self.made.open = false;
        self.received(message);
        let sent = self.made.items.split_off(start);
        // Places in the items, which no longer hold the module's message.
        self.made.written.truncate(written);
        let text = match self.door.said_on_call(message) {
            Some(said) => format!("You said on the call: \u{ab}{said}\u{bb}"),
            None => "From your call".into(),
        };
        self.push(Item::HandOff {
            line: Box::new(Item::Line(Line {
                id: format!("{}:hand-off", message.message_id),
                tone: LineTone::Quiet,
                icon: None,
                text,
                countdown: false,
                more: None,
                actions: Vec::new(),
                said: None,
                models: None,
            })),
            sent,
        });
    }

    /// Only a notice delivered with a tool result belongs under the call.
    /// A module's own message breaks the run of work even if it immediately
    /// follows a call. Otherwise folding can hide it and turn the previous
    /// answer into commentary.
    fn standalone(&mut self, message: &Message, module: &str, body: Arc<str>) {
        let at = message.created_at_ms.unwrap_or_default();
        let delivery = message
            .marks
            .notice
            .as_ref()
            .and_then(|n| n.delivered_as.as_deref());
        let name = crate::module_names::plain(module).map(str::to_owned);
        let row = Arrival {
            id: format!("{}:notice", message.message_id),
            text: first_line(&body).to_owned(),
            reading: Arc::new(ArrivalReading {
                body: Some(words::Body::Text(words::Words::whole(body))),
                title: name.clone(),
                ..ArrivalReading::default()
            }),
            from: Party::Mark(Mark::Notice, None),
            to: None,
            subject: name,
            lead: None,
            time: self.clock(at),
            urgent: false,
            ended: None,
            status: None,
        };
        let id = format!("{}:wake", message.message_id);
        if matches!(delivery, Some("idle_start" | "steer")) {
            let how = if delivery == Some("idle_start") {
                Delivery::Woken(row.time.clone())
            } else {
                Delivery::Arrived(row.time.clone())
            };
            self.together(id, vec![row], how);
        } else {
            self.push(Item::Arrivals(Arrivals {
                id,
                rows: vec![row],
                delivery: None,
            }));
        }
    }

    fn received(&mut self, message: &Message) {
        let mid = &message.message_id;
        let at = message.created_at_ms.unwrap_or(0);
        let mut files: Vec<_> = message
            .parts
            .iter()
            .filter(|part| matches!(part, Part::File { .. }))
            .enumerate()
            .filter_map(|(index, part)| match part {
                Part::File {
                    name,
                    mime,
                    bytes,
                    sha256,
                    width,
                    height,
                    video,
                } => Some(MessageFile {
                    name: name
                        .clone()
                        .unwrap_or_else(|| crate::files::chat_file_name(mime.as_deref()).into()),
                    mime: mime.clone(),
                    bytes: *bytes,
                    picture: if mime
                        .as_deref()
                        .is_some_and(|mime| mime.starts_with("image/"))
                    {
                        Some(match sha256 {
                            Some(digest) => FilePicture::Stored(digest.clone()),
                            None => FilePicture::SentPosition(mid.clone(), index),
                        })
                    } else if video.is_some()
                        || crate::files::is_video(
                            name.as_deref().unwrap_or_default(),
                            mime.as_deref(),
                        )
                    {
                        // Facts on the page say Occipital read the file as
                        // a video, whatever its type or name.
                        sha256
                            .clone()
                            .map(|digest| FilePicture::StoredVideo(digest, video.clone()))
                    } else {
                        None
                    },
                    width: *width,
                    height: *height,
                    stored_chat: self.as_set.chat.cloned(),
                    sha256: sha256.clone(),
                }),
                _ => None,
            })
            .collect();
        // What woke the Alfonso, from its record: a block of its own. One
        // that came between two steps of a turn arrived; it woke nothing.
        let record = self.door.woke(mid);
        let own = self.door.notice_record(mid);
        let module = message
            .marks
            .notice
            .as_ref()
            .map(|n| n.sender.as_str())
            .or_else(|| message.marks.sent_by.as_ref().map(|s| s.module.as_str()));
        let mut told = false;
        if record.is_some()
            || own.is_some()
            || (module.is_some() && message.marks.speaks_for.is_none())
        {
            let steered = message
                .marks
                .notice
                .as_ref()
                .is_some_and(|notice| notice.delivered_as.as_deref() == Some("steer"));
            let woke = (!steered).then(|| words::woke_line(self.as_set.speaker, &self.clock(at)));
            let delivery = message
                .parts
                .iter()
                .filter_map(|part| match part {
                    Part::Injected { text, .. } | Part::Text(text) if !text.trim().is_empty() => {
                        Some(text.as_str())
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            let delivered: Option<Arc<str>> =
                (!delivery.is_empty()).then(|| Arc::from(unwrapped(&delivery.join("\n\n"))));
            let delivered = delivered.as_ref();
            for part in &message.parts {
                if let Part::Injected { text, .. } = part {
                    self.learn_rooms(text);
                }
            }
            // A writer's notice record describes the same arrival as the wake.
            let rows = if let Some(own) = own {
                vec![Self::recorded(
                    own,
                    record,
                    delivered,
                    self.clock(at),
                    format!("{mid}:record"),
                )]
            } else if let Some(record) = record {
                record
                    .items
                    .iter()
                    .enumerate()
                    .filter_map(|(n, item)| {
                        self.arrived(
                            item,
                            record,
                            delivered,
                            woke.as_deref(),
                            format!("{mid}:wake:{n}"),
                        )
                    })
                    .collect()
            } else if self.as_set.prompts
                && !message.marks.hand_off
                && message.marks.notice.is_none()
                && let Some(sent) = &message.marks.sent_by
                && let Some(prompt) = super::excerpt::prompt(
                    message,
                    PromptFrom::Module(sender(&sent.module)),
                    crate::clock::clock_seconds(at, self.as_set.zone),
                )
            {
                // In Runs the module's request is the input to the run. Keep
                // its original parts for Copy, not the unwrapped notice text.
                self.push(Item::Prompt(prompt));
                Vec::new()
            } else {
                if let (Some(module), Some(body)) =
                    (module, delivered.filter(|text| !text.is_empty()))
                {
                    // The older injected form of an ask clarification carries
                    // the person's own words, not the module's.
                    if body.starts_with(CLARIFICATION)
                        && message
                            .parts
                            .iter()
                            .any(|part| matches!(part, Part::Injected { .. }))
                    {
                        self.told(message, body, format!("{mid}:0"), files.len());
                    } else {
                        self.standalone(message, module, body.clone());
                    }
                }
                Vec::new()
            };
            let how = if steered {
                Delivery::Arrived(self.clock(at))
            } else {
                Delivery::Woken(self.clock(at))
            };
            self.together(format!("{mid}:wake"), rows, how);
            told = true;
        }
        for (n, part) in message.parts.iter().enumerate() {
            let id = format!("{mid}:{n}");
            match part {
                Part::Text(text) if !text.trim().is_empty() => {
                    if let Some(carried) = &message.marks.speaks_for {
                        // Another Alfonso's words, carried by a module.
                        let from = self.name(&carried.agent_id, None);
                        self.push(Item::Message(Arrival {
                            id,
                            reading: Arc::new(ArrivalReading {
                                body: Some(words::Body::Text(words::Words::whole(text.as_str()))),
                                ..ArrivalReading::default()
                            }),
                            from: Party::Alfonso {
                                name: from,
                                id: Some(carried.agent_id.clone()),
                            },
                            to: Some(self.as_set.addressee.clone()),
                            subject: None,
                            lead: None,
                            text: preview(text),
                            time: self.clock(at),
                            urgent: false,
                            ended: None,
                            status: None,
                        }));
                    } else if module.is_none() {
                        let (quote, text) = quoting(text);
                        let place = self.made.items.len();
                        self.made.written.push((place, mid.clone()));
                        self.push(Item::User(User {
                            id,
                            text,
                            quote,
                            about: None,
                            photos: 0,
                            files: std::mem::take(&mut files),
                            sending: None,
                            time: self.clock(at),
                        }));
                    }
                }
                Part::Injected { text, .. } if !told => self.told(message, text, id, files.len()),
                Part::HostNote(note) => self.push(Item::Line(Line {
                    id,
                    tone: LineTone::Quiet,
                    icon: None,
                    text: note.words().to_string(),
                    countdown: false,
                    more: None,
                    actions: Vec::new(),
                    said: None,
                    models: None,
                })),
                _ => {}
            }
        }
        if !told
            && !files.is_empty()
            && !message.parts.iter().any(|part| {
                matches!(part, Part::Text(text) if !text.trim().is_empty())
                    || matches!(part, Part::Injected { .. })
            })
        {
            self.push(Item::User(User {
                id: format!("{mid}:files"),
                text: String::new(),
                quote: None,
                about: None,
                photos: 0,
                files,
                sending: None,
                time: self.clock(at),
            }));
        }
    }

    /// What the Alfonso was told from outside its own turn, where no
    /// record says what it was: read from the notice's own text.
    fn told(&mut self, message: &Message, text: &str, id: String, photos: usize) {
        let body = unwrapped(text);
        let at = message.created_at_ms.unwrap_or(0);
        // What the person wrote in an ask's thread is a message of theirs,
        // not an answer. A small line over it says so.
        if body.starts_with(CLARIFICATION)
            && let Some((_, rest)) = body.split_once("User request: ")
            && let Some(Ok(written)) = serde_json::Deserializer::from_str(rest)
                .into_iter::<String>()
                .next()
        {
            let (quote, text) = quoting(&written);
            self.push(Item::User(User {
                id,
                text,
                quote,
                about: Some(About {
                    label: "On an ask".into(),
                    asked: true,
                }),
                photos,
                files: Vec::new(),
                sending: None,
                time: self.clock(at),
            }));
            return;
        }
        self.learn_rooms(&body);
        let woken = message
            .marks
            .notice
            .as_ref()
            .is_some_and(|notice| notice.delivered_as.as_deref() == Some("idle_start"));
        if let Some(line) = background(&body) {
            return self.notice(id, crate::module_names::AFT.into(), line, &body, at, woken);
        }
        if !body.starts_with("Inbox") {
            let from = message
                .marks
                .notice
                .as_ref()
                .map_or_else(|| "Notice".to_string(), |notice| sender(&notice.sender));
            return self.notice(id, from, first_line(&body).to_string(), &body, at, woken);
        }
        // An inbox notice with no record: one line for each of its parts.
        for (n, section) in body.split("\n## ").skip(1).enumerate() {
            let (heading, content) = section.split_once('\n').unwrap_or((section, ""));
            let from = match heading.trim() {
                "Room posts" => "Rooms",
                "Peer messages" => "Messages",
                "Worker completions" => "Worker",
                "Worker questions" => "Worker asks",
                "Sidekick answers" => "Sidekick",
                "Flow digests" => "Reminder",
                other => other,
            };
            self.notice(
                format!("{id}:{n}"),
                from.to_string(),
                first_line(content).to_string(),
                content,
                at,
                woken,
            );
        }
    }

    fn assistant(&mut self, message: &Message) {
        let ordered = message.placement() == Placement::Ordered;
        let repeated = call_row::repeated(message.parts.iter().filter_map(call_row::of_part));
        let name = self.door.streamed_as(&message.message_id);
        let riders = riders(message.parts.iter().enumerate().map(|(n, part)| {
            let row = || stored_row(&name, message, n, part, ordered, &repeated);
            stored_ride(message, part, row)
        }));
        for (n, (part, riders)) in message.parts.iter().zip(riders).enumerate() {
            self.stored_part(message, n, part, ordered, None, &repeated);
            self.arrivals_of(&riders);
        }
    }

    /// The part at index `n` of an Alfonso's stored `message`. A call the
    /// stored copy hasn't ended shows the `progress` the display stream
    /// gives it.
    fn stored_part<'p>(
        &mut self,
        message: &'p Message,
        n: usize,
        part: &'p Part,
        ordered: bool,
        progress: Option<&'p LiveCall>,
        repeated: &HashSet<&str>,
    ) {
        let mid = &message.message_id;
        let at = message.created_at_ms.unwrap_or(0);
        let name = self.door.streamed_as(mid);
        let id = stored_row(&name, message, n, part, ordered, repeated);
        match part {
            Part::Reasoning { text, part_key, .. } if !text.trim().is_empty() => {
                let state = self.door.mark(mid);
                self.work(Entry::Reasoning(Reasoning {
                    id,
                    text: text.trim().to_string(),
                    dropped: state.and_then(|state| state.dropped_reasoning(part_key.as_deref())),
                }));
            }
            Part::Message(said) if !said.text.trim().is_empty() => {
                let reply = said.reply_to.as_ref();
                if let Some(reply) = reply
                    && reply.quote.is_some()
                    && reply.verified
                {
                    let place = self.made.items.len();
                    let quoted = reply.message_id.clone();
                    self.made.answers_to.push((place, quoted));
                }
                let place = self.made.items.len();
                self.push(Item::Said(Said {
                    id: id.clone(),
                    markdown: said.text.trim().to_string(),
                    rich: message.rich_ui.clone().map(|stamp| (stamp, false)),
                    // A quote the Alfonso made up never shows as the
                    // person's.
                    quote: reply
                        .filter(|reply| reply.verified)
                        .and_then(|reply| reply.quote.clone()),
                    about: None,
                    time: self.clock(at),
                }));
                self.media(&id, mid, &said.media);
                self.fallback_reply(message, place, false);
            }
            Part::Text(text) if !text.trim().is_empty() => {
                if !self.simple_row && self.as_set.has_transcript && !self.answers(message) {
                    self.push(Item::Commentary {
                        id,
                        text: text.trim().to_owned(),
                    });
                    return;
                }
                let place = self.made.items.len();
                let said = Said {
                    id,
                    markdown: text.trim().to_string(),
                    rich: message.rich_ui.clone().map(|stamp| (stamp, false)),
                    quote: None,
                    about: None,
                    time: self.clock(at),
                };
                if self.simple_row || self.as_set.has_transcript {
                    self.push(Item::Said(said));
                } else {
                    // Standalone scene files have no transcript side data.
                    self.made.replies.push((place, message.reply_method));
                    self.push(Item::Reply(said));
                }
                self.fallback_reply(message, place, false);
            }
            Part::Tool {
                tool,
                input,
                arguments,
                part_key,
                ..
            } => {
                // The call's input as its tool was given it: bounded
                // for a row where the reader does that, else whole.
                let parsed;
                let input: &Input = match input {
                    Some(input) => input,
                    None => {
                        parsed = arguments
                            .as_deref()
                            .and_then(|json| serde_json::from_str::<Input>(json).ok())
                            .unwrap_or_default();
                        &parsed
                    }
                };
                if let Some(mut went) = Went::stored(message, part) {
                    // Whether the message is the newest matters to a call
                    // with no end alone.
                    went.may_run = !went.ended && self.door.newest(mid);
                    let went = match progress {
                        Some(call) => went.with_progress(call),
                        None => went,
                    };
                    let state = self.door.mark(mid);
                    let mark = state.and_then(|state| state.call_mark(part_key.as_deref()));
                    self.call(tool, input, id, went, mark);
                }
            }
            _ => {}
        }
    }

    /// A reply as the display stream holds it, place by place in its order
    /// ([`Writing::pieces`]): each place's stored part once it stands for
    /// the live block there, and the live block, as far as it shows, until
    /// then.
    fn writing(&mut self, one: &Writing) {
        let twice = Twice::of(one);
        let mut names = HashMap::new();
        for message in one
            .copy
            .map(|copy| &copy.message_id)
            .into_iter()
            .chain([&one.reply.message_id])
        {
            names.insert(message.clone(), self.door.streamed_as(message));
        }
        let riders = riders_of(one, &twice, |message| names[message].clone());
        for (piece, riders) in one.pieces.list.iter().zip(riders) {
            self.piece(one, piece, &twice);
            self.arrivals_of(&riders);
        }
    }

    /// One place of a reply being written.
    fn piece(&mut self, one: &Writing, piece: &Piece, twice: &Twice) {
        match piece {
            Piece::Stored {
                at, part, progress, ..
            } => {
                if let Some(copy) = one.copy {
                    let ordered = copy.placement() == Placement::Ordered;
                    self.stored_part(copy, *at, part, ordered, *progress, &twice.stored);
                }
            }
            Piece::Live {
                block,
                words,
                growing,
            } => {
                let live = one.reply;
                let place = self.made.items.len();
                match block.kind {
                    BlockKind::Reasoning => self.thought(live, block, words, *growing),
                    BlockKind::Text => self.written(live, block, words, *growing),
                    BlockKind::Message => self.saying(live, block),
                    BlockKind::Tool => self.streamed(live, block, one.calls_run, &twice.live),
                    _ => {}
                }
                // Words to the person still shown from the stream keep
                // their message's note back until they stand as stored.
                if matches!(block.kind, BlockKind::Text | BlockKind::Message)
                    && self.made.items.len() > place
                    && let Some(copy) = one.copy
                {
                    self.fallback_reply(copy, place, true);
                }
            }
        }
    }

    /// Words of a live passage as they show: formatting left open at the
    /// point shown is closed while the passage still grows.
    fn shown_words(words: &str, growing: bool) -> String {
        if growing {
            crate::reveal::closed(words)
        } else {
            words.to_string()
        }
    }

    /// A live reply's words without the blank space around them. A reply
    /// written in the display format keeps the line break it ends with: the
    /// reply reader draws a callout as soon as its opening tag's line ends,
    /// and without that line break the callout would stay hidden until its
    /// first word arrives.
    fn trimmed<'w>(live: &Live, words: &'w str) -> &'w str {
        if live.rich_ui.is_some() {
            words.trim_start()
        } else {
            words.trim()
        }
    }

    /// A passage of the reply's thinking, as far as it shows.
    fn thought(&mut self, live: &Live, block: &Block, words: &str, growing: bool) {
        let text = Self::shown_words(words, growing);
        if text.trim().is_empty() {
            return;
        }
        let id = self.block_id(&live.message_id, block.order);
        self.work(Entry::Reasoning(Reasoning {
            id,
            text: text.trim().to_string(),
            dropped: None,
        }));
    }

    /// Chat Views has already withheld any possible closing line.
    fn written(&mut self, live: &Live, block: &Block, words: &str, growing: bool) {
        let text = Self::shown_words(words, growing);
        let text = Self::trimmed(live, &text);
        if text.is_empty() {
            return;
        }
        // A live step can arrive without a recorded reply method. Until
        // the saved turn confirms it used text, only an explicit say
        // message belongs in Conversation.
        if self.as_set.has_transcript && block.reply_method != ReplyMethod::Text {
            let id = self.block_id(&live.message_id, block.order);
            self.push(Item::Commentary {
                id,
                text: text.to_owned(),
            });
            return;
        }
        let place = self.made.items.len();
        self.made.replies.push((place, block.reply_method));
        let id = self.block_id(&live.message_id, block.order);
        self.push(Item::Reply(Said {
            id,
            markdown: text.to_string(),
            rich: live.rich_ui.clone().map(|stamp| (stamp, true)),
            quote: None,
            about: None,
            // The stream gives a reply no time; its stored copy has one.
            time: String::new(),
        }));
    }

    /// A message the Alfonso is writing to the person with `say`.
    fn saying(&mut self, live: &Live, block: &Block) {
        let text = Self::trimmed(live, &block.text);
        if text.is_empty() {
            return;
        }
        let id = self.block_id(&live.message_id, block.order);
        self.push(Item::Said(Said {
            id,
            markdown: text.to_string(),
            rich: live.rich_ui.clone().map(|stamp| (stamp, true)),
            quote: None,
            about: None,
            time: String::new(),
        }));
    }

    /// A call as the display stream holds it: announced with its tool and
    /// call, and how it runs once its frames say. It shows running only
    /// while `calls_run`: out of a turn, or with its run paused, a call
    /// the stream last saw running runs no more on screen.
    fn streamed(&mut self, live: &Live, block: &Block, calls_run: bool, repeated: &HashSet<&str>) {
        let call = block.call.as_ref();
        let (Some(tool), Some(_)) = (
            block
                .tool
                .as_deref()
                .or(call.map(|call| call.tool.as_str())),
            block
                .call_id
                .as_deref()
                .or(call.map(|call| call.call_id.as_str())),
        ) else {
            return;
        };
        let id = live_row(&self.door.streamed_as(&live.message_id), block, repeated);
        // A call that may become a card draws nothing from the display
        // stream until its input is whole, even once it ends: the stored
        // reply that follows brings the input, and with it the card. So the
        // chat never shows it as a row of work first.
        let whole_input = call
            .and_then(|call| call.input.as_deref())
            .is_some_and(|json| serde_json::from_str::<serde::de::IgnoredAny>(json).is_ok());
        if !whole_input {
            let action = call
                .and_then(|call| call.input.as_deref())
                .and_then(crate::partial_json::partial_object)
                .and_then(|input| {
                    input
                        .get("action")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
                .unwrap_or_default();
            if self.may_become_card(tool, &action) {
                return;
            }
        }
        let Some(call) = call else {
            // Announced, with nothing more known: the row of a call whose
            // input is still being written, with no run or time of its own.
            let went = Went {
                failed: false,
                ended: false,
                may_run: false,
                started_at_ms: None,
                finished_at_ms: None,
                unanswered: None,
                call_key: None,
                written_at_ms: None,
                full_arguments: None,
                output: None,
                pinned: None,
                pin: None,
                writing: true,
                input_known: false,
            };
            return self.call(tool, &Input::default(), id, went, None);
        };
        // The input is still being written while the call streams; what
        // it already holds names the call's file or pattern.
        let input = call
            .input
            .as_deref()
            .and_then(crate::partial_json::partial_object)
            .unwrap_or_default();
        let whole = call
            .input
            .as_deref()
            .is_some_and(|json| serde_json::from_str::<serde::de::IgnoredAny>(json).is_ok());
        let went = Went {
            failed: call.is_error,
            ended: call.ended(),
            // The stream says outright that a call runs, as long as the
            // session's calls can run at all.
            may_run: calls_run,
            started_at_ms: call.started_at_ms,
            finished_at_ms: call.finished_at_ms,
            unanswered: call.unanswered.as_deref(),
            call_key: call.call_key.as_deref(),
            written_at_ms: None,
            full_arguments: None,
            output: None,
            // A frame that carries part of the input is of a call still
            // being written; one with no input at all says nothing of it.
            writing: call.phase == Phase::Running && call.input.is_some() && !whole,
            input_known: whole,
            pinned: None,
            // The pin the frame names, with its key, finds the call's tool
            // card while it runs, as the stored part's pin does later.
            pin: call.schema_pin.as_deref(),
        };
        self.call(tool, &input, id, went, None);
    }

    /// The files, pictures, links and change sets a `say` carries, after
    /// its words. `message` is the id of the message that sends them.
    fn media(&mut self, id: &str, message: &str, media: &[crate::transcript::SayMedia]) {
        let mut sent = Vec::new();
        for (n, one) in media.iter().enumerate() {
            match one.kind.as_str() {
                "diff" => self.push(Item::Changes(Changes {
                    id: format!("{id}:media:{n}"),
                    media: Some(std::sync::Arc::new(one.clone())),
                    ..Changes::default()
                })),
                _ => sent.push(Sent {
                    media: one.clone(),
                    note: one.byte_count.map(bytes),
                    message: Some(message.to_owned()),
                    stored_chat: self.as_set.chat.cloned(),
                }),
            }
        }
        if !sent.is_empty() {
            self.push(Item::Media {
                id: format!("{id}:media"),
                items: sent,
            });
        }
    }

    /// Whether a call of `tool` with the action `action` (empty while not
    /// yet known) may be drawn as a card once its input is whole: a
    /// question filed with `ask`, an answer appended to one, or a message
    /// sent with `peer_send`.
    fn may_become_card(&self, tool: &str, action: &str) -> bool {
        (self.as_set.ask_cards && tool == "ask" && matches!(action, "" | "create" | "append"))
            || tool == "peer_send"
    }

    fn call(
        &mut self,
        tool: &str,
        input: &Input,
        id: String,
        went: Went,
        mark: Option<CallMark<'_>>,
    ) {
        let Went {
            failed,
            ended,
            may_run,
            started_at_ms,
            finished_at_ms,
            unanswered,
            call_key,
            written_at_ms,
            full_arguments,
            output,
            writing,
            input_known,
            pinned,
            pin,
        } = went;

        let word = |key: &str| input.get(key).and_then(Value::as_str).unwrap_or_default();
        let at = started_at_ms
            .map(|ms| ms as i64)
            .or(written_at_ms)
            .unwrap_or(0);
        let action = word("action");
        // The preview can cut the text short, so use the whole arguments
        // for finding the entry when the chat holds them.
        let actual = (self.as_set.ask_cards && tool == "ask" && action == "append")
            .then_some(full_arguments)
            .flatten()
            .and_then(|json| serde_json::from_str::<Input>(json).ok());
        if self.as_set.ask_cards
            && let Some(append) =
                ask_calls::append(tool, actual.as_ref().unwrap_or(input), output, failed)
        {
            let earlier = append
                .id
                .and_then(|ask| self.door.earlier(&self.made.items, &id, ask));
            return self.push(Item::AskReply(AskReplyCard {
                id,
                ask: append.id.map(str::to_string),
                place: ThreadPlace {
                    text: append.text.map(str::to_string),
                    position: append.position,
                    at_ms: at,
                },
                earlier,
            }));
        }
        // A call of the `ask` tool that filed no ask: the tool turned it
        // away, and the Alfonso most often asks again right after. It is no
        // question to the person, so it is a row of the Alfonso's work.
        let mut not_filed = false;
        if self.as_set.ask_cards
            && tool == "ask"
            && input_known
            && (action.is_empty() || action == "create")
        {
            // An ask the Alfonso files is its question to the person: a
            // card in the chat, which says how the ask stands. Where the
            // person's answer arrived in the chat comes with what woke the
            // Alfonso ([`Door::answered`]).
            let (standing, ask) = match call_key {
                Some(key) => self.door.standing(key, failed),
                // A call with no key has no record to read.
                None if failed => (Standing::NotFiled, None),
                None => (Standing::Checking, None),
            };
            if standing != Standing::NotFiled {
                let questions = input
                    .get("questions")
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len);
                let answers = match &standing {
                    Standing::Ended(Ended::Closed {
                        closing: Closing::Answered { .. },
                        answer: Some(answer),
                        form,
                        ..
                    }) => form
                        .then(|| crate::ask_calls::form_answers(answer))
                        .flatten()
                        .map(|pairs| {
                            pairs
                                .into_iter()
                                .map(|(question, answer)| (Some(question), answer))
                                .collect()
                        })
                        .unwrap_or_else(|| vec![(None, answer.clone())]),
                    _ => Vec::new(),
                };
                let question = [word("question"), word("title")]
                    .into_iter()
                    .find(|question| !question.is_empty())
                    .unwrap_or("A question")
                    .to_string();
                // The card opens its ask by the ask's own id, which only the
                // call's record gives, and only where the shared rule says a
                // card opens: an ask that waits, or one whose ending is kept.
                let opens = ask.as_ref().filter(|_| standing.opens()).map(|ask| {
                    let row = standing.closed_row(ask, &question);
                    Opens {
                        ask: row.id,
                        outcome: row.outcome,
                        answer: row.answer,
                        closed_at: row.closed_at,
                    }
                });
                let card = AskCard {
                    id,
                    wake_words: None,
                    opens,
                    question,
                    stub: false,
                    count: (questions > 1).then(|| format!("{questions} questions")),
                    answers,
                    open: match standing {
                        Standing::Open => Some(true),
                        Standing::Ended(_) => Some(false),
                        _ => None,
                    },
                    // Until the call's record is read, the card says only
                    // that the Alfonso asked.
                    stands: match standing {
                        Standing::Checking => "Asked".into(),
                        standing => standing.words().0,
                    },
                };
                self.door.asked(self.made.items.len(), ask, &card);
                return self.push(Item::Ask(card));
            }
            not_filed = true;
        }
        // Until its input is known, a message is a running row of the
        // Alfonso's work: a card would name nobody and say nothing.
        if tool == "peer_send" && input_known {
            // To whom it went: named outright, or by its agent id, or the
            // name its own first words give. A message to a session outside
            // the registry has no Alfonso's name to show. A reply that names
            // nobody went where its record says ([`Builder::replied_to`]).
            let sent = output.and_then(opens::sent_message_id);
            let (to, to_id, recorded) = if ask_calls::unaddressed(input) {
                self.replied_to(call_key.filter(|_| !failed), word("reply_to_pmid"), sent)
            } else {
                let by_id = word("agent_id");
                let to = match word("agent") {
                    "" => (!by_id.is_empty())
                        .then(|| self.door.name(by_id).unwrap_or_else(|| by_id.to_owned()))
                        .or_else(|| {
                            let (name, _) = self.door.sender_of(word("reply_to_pmid"))?;
                            Some(name)
                        })
                        .or_else(|| {
                            let (_, rest) = word("message").split_once(" \u{2192} ")?;
                            let name: String = rest
                                .trim_start_matches('@')
                                .chars()
                                .take_while(|c| {
                                    c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '-'
                                })
                                .collect();
                            (!name.is_empty()).then_some(name)
                        })
                        .or_else(|| input.get("external").map(|_| "Another session".into()))
                        .unwrap_or_else(|| "Unknown".into()),
                    named => named.to_string(),
                };
                (to, None, None)
            };
            // A message that went opens the two Alfonsos' conversation, as
            // one received does, at the message when its id is known. A send
            // that was refused reached nobody, so its card opens its own
            // words.
            let opens = if failed {
                opens::Opens::Words
            } else {
                opens::Opens::Sent {
                    to: to.clone(),
                    message: sent.map(str::to_owned).or(recorded),
                }
            };
            return self.push(Item::Message(Arrival {
                id,
                reading: Arc::new(ArrivalReading {
                    opens,
                    body: Some(words::Body::Text(words::Words::whole(word("message")))),
                    ..ArrivalReading::default()
                }),
                from: Party::Alfonso {
                    name: self.as_set.speaker.to_string(),
                    id: None,
                },
                to: Some(Party::Alfonso {
                    name: to,
                    id: to_id,
                }),
                subject: None,
                lead: None,
                text: preview(word("message")),
                time: self.clock(at),
                urgent: word("urgency") == "high",
                ended: None,
                status: None,
            }));
        }
        // A stored call that may become a card draws nothing while its
        // input isn't held whole, so the chat never shows it as a row of
        // work and then swaps that row for its card. A stored call that
        // ended with no readable input falls back to its row.
        if self.may_become_card(tool, action) && !input_known && !ended {
            return;
        }
        let row = tools::row(tool, input, self.as_set.ask_to);
        let sum = tools::sum(tool, input);
        // A turn can start before its first message arrives. Only a call
        // that still shows as running can name the work in Conversation.
        let running = !ended && may_run;
        let doing = running.then(|| {
            // A command often arrives before its description. Don't show
            // the command half typed.
            let words = if writing && tool == "bash" && word("description").is_empty() {
                "Writing a command\u{2026}".to_string()
            } else {
                tools::doing(tool, &row, &sum)
            };
            Doing {
                key: call_key.map(str::to_owned),
                only_names: tools::only_names(tool, &row, &sum),
                words,
            }
        });
        let trailing = if running {
            Some(Trailing::Running { elapsed: None })
        } else if let Some(note) = ended_note(unanswered, failed) {
            Some(note)
        } else if not_filed {
            Some(Trailing::Text(Note::new("Not filed", Tone::Muted)))
        } else {
            row.trailing
        };
        self.work(Entry::Call(Call {
            id: id.clone(),
            group: tools::kind(tool, input),
            icon: row.icon,
            title: row.title,
            subtitle: row.subtitle,
            mono: row.mono,
            cut_middle: row.cut_middle,
            failed,
            stamped: mark.is_some_and(|mark| mark.stamp.is_some()),
            dropped: mark.is_some_and(|mark| mark.dropped),
            not_sent: mark.is_some_and(|mark| mark.not_sent),
            trailing,
            body: row.body,
            preview: None,
            took: match (started_at_ms, finished_at_ms) {
                (Some(from), Some(to)) if to >= from => lasted((to - from) as i64),
                _ => String::new(),
            },
            tokens: mark.and_then(|mark| mark.tokens),
            at: started_at_ms.map_or(0, |ms| ms as i64),
            end: finished_at_ms.map_or(0, |ms| ms as i64),
            sum: Some(sum),
            doing,
            resumed: self.resumed(tool, call_key, pinned),
            pinned: call_key.zip(pin).map(|(key, pin)| {
                Arc::new(Pinned {
                    tool: tool.to_owned(),
                    key: key.to_owned(),
                    pin: pin.to_owned(),
                })
            }),
        }));
        // What came with this call's result. A module's own line that asks
        // nothing (the time, how full the context is) is a quiet line under
        // the call. Anything with a record is an arrival, in a block that
        // stands where [`riders`] says.
        let Some(rode) = call_key.and_then(|key| self.door.came_with(key)) else {
            return;
        };
        let at = finished_at_ms
            .map(|ms| ms as i64)
            .or(written_at_ms)
            .unwrap_or(0);
        for (n, one) in rode.iter().enumerate() {
            if is_arrival(one) {
                continue;
            }
            self.learn_rooms(&one.text);
            let whole: Arc<str> = Arc::from(unwrapped(&one.text));
            let line = background(&whole).unwrap_or_else(|| first_line(&whole).to_string());
            self.notice(
                format!("{id}:rode:{n}"),
                sender(&one.sender),
                line,
                &whole,
                at,
                false,
            );
        }
    }

    /// The messages that came with the results of `riders`.
    fn arrivals_of(&mut self, riders: &[Rider]) {
        for rider in riders {
            let Some(rode) = self.door.came_with(&rider.key) else {
                continue;
            };
            let id = &rider.row;
            let mut rows = Vec::new();
            for (n, one) in rode.iter().enumerate() {
                if !is_arrival(one) {
                    continue;
                }
                self.learn_rooms(&one.text);
                let whole: Arc<str> = Arc::from(unwrapped(&one.text));
                if let Some(record) = &one.notice_record {
                    rows.push(Self::recorded(
                        record,
                        one.wake.as_ref(),
                        Some(&whole),
                        self.clock(rider.at),
                        format!("{id}:rode:{n}"),
                    ));
                } else if let Some(record) = &one.wake {
                    for (m, item) in record.items.iter().enumerate() {
                        rows.extend(self.arrived(
                            item,
                            record,
                            Some(&whole),
                            None,
                            format!("{id}:rode:{n}:{m}"),
                        ));
                    }
                }
            }
            self.together(
                format!("{id}:rode"),
                rows,
                Delivery::WithResult(self.clock(rider.at)),
            );
        }
    }

    /// Where a resumed web search's stored record is looked up
    /// ([`Resumed`]): only for a stored call of this chat with a key and a
    /// view pin. A chat read from saved pages has no chat to look in.
    fn resumed(
        &self,
        tool: &str,
        call_key: Option<&str>,
        pinned: Option<(&str, &Input, &[String])>,
    ) -> Option<Arc<Resumed>> {
        let (chat, call, (pin, input, cut)) = (self.as_set.chat?, call_key?, pinned?);
        (tool == resumed::TOOL && resumed::is_resumed(pin, input, cut)).then(|| {
            Arc::new(Resumed {
                chat: chat.clone(),
                call: call.to_owned(),
                pin: pin.to_owned(),
            })
        })
    }

    /// Keeps the place of a reply just added at `at`, with what it sends
    /// after it, when another model answered its `message`.
    fn fallback_reply(&mut self, message: &Message, at: usize, live: bool) {
        let Some(models) = &message.model_fallback else {
            return;
        };
        let mid = message.message_id.as_str();
        let name = self.door.streamed_as(mid);
        self.made.fallback_replies.push(FallbackReply {
            at,
            after: self.made.items.len(),
            message: mid.to_owned(),
            key: format!("{name}:fallback"),
            live,
            models: models.clone(),
        });
    }

    /// Whether the stored text of `message` answers the person. A recorded
    /// method applies to every text passage in the row. For older history
    /// only Chat Views knows whether the turn ended without a say, since the
    /// rest of the turn may be on another page.
    fn answers(&mut self, message: &Message) -> bool {
        match message.reply_method {
            ReplyMethod::Say => false,
            ReplyMethod::Text => true,
            ReplyMethod::Unknown => self.door.turn_said(&message.message_id) == Some(false),
        }
    }
}

/// The closing passes of a chat made from the top.
impl Made {
    /// A quote on the Alfonso's message is for answering one of several
    /// things the person asked in one message, each in a message of its
    /// own. A lone message that quotes the person's message right above it
    /// says nothing by the quote, so it shows none.
    fn settle_quotes(&mut self) {
        for (at, to) in self.answers_to.iter() {
            let lone = self
                .answers_to
                .iter()
                .filter(|(_, other)| other == to)
                .count()
                == 1;
            let above = self.written.iter().rev().find(|(place, _)| place < at);
            if lone
                && above.is_some_and(|(_, mid)| mid == to)
                && let Item::Said(said) = &mut self.items[*at]
            {
                said.quote = None;
            }
        }
    }

    /// Only live words and standalone scenes still need this pass. A full
    /// transcript already identified its answers from the row's own facts.
    fn settle_replies(&mut self, working: bool, says: bool) {
        for (at, method) in std::mem::take(&mut self.replies) {
            // Text mode speaks through every passage, even before a call.
            // Only the last one may still be growing.
            let last = at + 1 == self.items.len();
            if method == ReplyMethod::Text {
                if !(working && last)
                    && let Item::Reply(said) = &self.items[at]
                {
                    self.items[at] = Item::Said(said.clone());
                }
                continue;
            }
            // Standalone scenes have no transcript or turn reports.
            let next = self.items[at + 1..].iter().find(|later| match later {
                Item::Reply(_) => false,
                Item::Work { entries, .. } => entries
                    .iter()
                    .any(|entry| !matches!(entry, Entry::Reasoning(_))),
                _ => true,
            });
            let goes_on = match next {
                Some(Item::Work { .. } | Item::Message(_)) => true,
                Some(Item::Arrivals(arrivals)) => {
                    matches!(arrivals.delivery, Some(Delivery::WithResult(_)))
                }
                _ => false,
            };
            let Item::Reply(said) = &self.items[at] else {
                continue;
            };
            let said = said.clone();
            if method == ReplyMethod::Say || says || goes_on {
                self.items[at] = Item::Commentary {
                    id: said.id,
                    text: said.markdown,
                };
            } else if !(working && last) {
                self.items[at] = Item::Said(said);
            }
        }
    }

    /// Puts one note under each stored message another model answered,
    /// below the last of its replies the person reads (its words through
    /// `say`, or its answer) and what that reply sends, however many replies
    /// or frames the message holds. A message with no such reply gets no
    /// note. Nor does one whose last reply is still shown from the display
    /// stream, or is the chat's last words while the Alfonso works and may
    /// still grow or turn out to be words to nobody: its note comes once that
    /// reply stands as stored, so a note never moves from one reply to
    /// another. Run after [`Self::settle_replies`], which decides which
    /// words are replies, and last, since it moves the items after each
    /// note.
    ///
    /// It runs every time a streamed reply grows, so it stays linear in the
    /// chat's length however many notes there are: one pass over the kept
    /// replies, and the rows moved at most once.
    fn note_fallbacks(&mut self, ask_cards: bool) {
        // Most chats hold no reply another model wrote.
        if self.fallback_replies.is_empty() {
            return;
        }
        let replies = std::mem::take(&mut self.fallback_replies);
        // Each message's last reply the person reads is the first of its
        // replies met walking back from the end.
        let mut seen = HashSet::new();
        let mut last = vec![false; replies.len()];
        for (n, reply) in replies.iter().enumerate().rev() {
            if matches!(self.items[reply.at], Item::Said(_) | Item::Reply(_))
                && seen.insert(reply.message.as_str())
            {
                last[n] = true;
            }
        }
        // The replies were kept in the order they were added, so the notes
        // come out in the order of their places.
        let mut notes = Vec::new();
        for (reply, last) in replies.into_iter().zip(last) {
            if !last || reply.live || matches!(self.items[reply.at], Item::Reply(_)) {
                continue;
            }
            if ask_cards {
                self.origins.insert(reply.key.clone(), reply.message);
            }
            notes.push((reply.after, fallback_note(reply.key, reply.models)));
        }
        #[cfg(test)]
        let rows = self.items.len();
        match notes.len() {
            0 => {}
            // One note moves only the rows after it.
            1 => {
                let (after, note) = notes.pop().expect("one note");
                #[cfg(test)]
                NOTE_MOVES.set(NOTE_MOVES.get() + rows - after);
                self.items.insert(after, note);
            }
            // More go in one pass: each row moves once, into a list made
            // long enough for the rows and the notes together.
            _ => {
                let mut kept = std::mem::take(&mut self.items).into_iter();
                self.items.reserve_exact(kept.len() + notes.len());
                let mut moved = 0;
                for (after, note) in notes {
                    self.items.extend(kept.by_ref().take(after - moved));
                    moved = after;
                    self.items.push(note);
                }
                self.items.extend(kept);
                #[cfg(test)]
                NOTE_MOVES.set(NOTE_MOVES.get() + rows);
            }
        }
    }
}

const CLARIFICATION: &str = "Inbox wake notice from user via user_clarification";

/// A file's size in words: "837 KB".
pub fn bytes(n: u64) -> String {
    match n {
        0..1_000 => format!("{n} B"),
        1_000..1_000_000 => format!("{} KB", (n + 500) / 1_000),
        _ => format!("{:.1} MB", n as f64 / 1_000_000.),
    }
}

/// The note under a reply that another model wrote.
fn fallback_note(id: String, models: crate::transcript::ModelFallback) -> Item {
    Item::Line(Line {
        id,
        tone: LineTone::Model,
        icon: None,
        text: model_names::fallback_note(&models, &model_names::Names::new()),
        countdown: false,
        more: None,
        actions: Vec::new(),
        said: None,
        models: Some(models),
    })
}

mod door;
pub mod making;

#[cfg(any(test, feature = "test-support"))]
pub mod checked;

#[cfg(test)]
mod final_tests;

#[cfg(test)]
mod run_tests;

#[cfg(test)]
mod tests;
