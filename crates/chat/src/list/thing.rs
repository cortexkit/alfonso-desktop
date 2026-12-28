//! One entry of a chat as the thing its row shows.
//!
//! [`thing`] looks at one entry alone, at what the whole chat is set to
//! ([`Setting`]) and at the few answers the app has beside the chat
//! ([`Outside`]). The same entry always gives the same thing, whichever way
//! and in which order the chat arrived. What depends on other entries is in
//! [`super::making`].
//!
//! The members of an entry's `content` have the names they have on a stored
//! message and its parts. What is true of a whole step of a reply is in
//! `content.step`.
//!
//! An entry this version can't show is one quiet line and never a gap. Two kinds
//! are never drawn in a chat, so nothing stands in their place.

mod answer;
mod arrival;
mod call;
mod numbered;
mod say;

use std::sync::Arc;

use occipital_chat_list::{Entry, Kind, State};
use serde_json::{Map, Value, json};

use super::commands::Command;
use crate::ask_calls::Standing;
use crate::clock::{Zone, day_of, written_at};
use crate::context::MessageState;
use crate::rows::items::{
    self, Action, Item, Line, LineTone, MessageFile, Party, PassedOn, Reasoning, Said, SaidBy,
    Sending, SendingKind, User,
};
use crate::rows::steps::Thing;
use crate::rows::tools::AskTo;
use crate::transcript::{
    Key, Message, ModelFallback, Part, QueuedSend, StepReply, VAULT_UNAVAILABLE, computer_label,
    step_reply, who_said,
};

/// What stands for an entry whose kind, state or reason is newer than this
/// version.
pub const CANT_SHOW: &str = "This version of Alfonso can\u{2019}t show this.";
/// What stands for a message or a part whose stored data is damaged.
const CANT_READ: &str = "This part of the chat can\u{2019}t be read.";
const NO_REPLY: &str = "Failed, no reply";
/// Stands under the words that the person stopped the Fonso at.
pub(super) const STOPPED: &str = "Stopped. The model doesn\u{2019}t have this part.";

/// What the app knows beside the chat. An answer can change while the chat
/// stays as it is: the app then says so ([`super::making::Making::heard`]).
/// What a call did is on its entry, as its record (`content.record`) or, while
/// it runs, its start record (`content.start`).
pub trait Outside {
    /// A Fonso's name, by its id.
    fn name(&self, agent: &str) -> Option<String>;
    /// How the ask with this id stands.
    fn standing(&self, ask: &str) -> Standing;
    /// What Magic Context last said of a stored message.
    fn mark(&self, message: &str) -> Option<&MessageState>;
    /// The `summary` of the view with this pin, which the maker of a tool
    /// serves ([`crate::summed`]).
    fn summary(&self, pin: &str) -> Option<&Value>;
    /// What the app knows of a message of the person's that waits, was refused
    /// or may not have arrived, by its entry's name. None when this app neither
    /// sent it nor tried to delete it.
    fn sent(&self, _message: &str) -> Option<SentHere> {
        None
    }
}

/// What an app knows of a message of the person's beside its entry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SentHere {
    /// How it stands for the app that sent it, with what the person can do
    /// about it. It takes the place of the entry's own words, which are the same
    /// for everyone.
    pub standing: Option<Sending>,
    /// Its files as the app that sent it has them. The entry of a message that
    /// waits knows a picture only by its name.
    pub files: Vec<MessageFile>,
    /// Why the chat still has it, though the person deleted it here.
    pub not_deleted: Option<String>,
}

/// What a call's maker recorded of it once it had ended.
pub(super) fn record(entry: &Entry) -> Option<&Value> {
    entry
        .content
        .get("record")
        .filter(|record| record.is_object())
}

/// What a call's maker recorded of it when it began.
pub(super) fn start(entry: &Entry) -> Option<&Value> {
    entry.content.get("start").filter(|start| start.is_object())
}

/// What a whole chat is shown with. When any of it changes, every thing is
/// made again.
#[derive(Clone, Debug)]
pub struct Setting {
    /// The name of the Fonso whose chat it is.
    pub speaker: String,
    /// Whose turn a message is said to wait for: the Fonso's, by name, or
    /// “the session” where no Fonso has one.
    pub waits_for: String,
    /// The person can delete a message here that was refused, and send its words
    /// again.
    pub takes_back: bool,
    /// Whom a message to this chat's Fonso is to.
    pub addressee: Party,
    /// Whom the chat's asks go to.
    pub ask_to: AskTo,
    /// The person can answer here, so an ask is a card.
    pub ask_cards: bool,
    /// A voice call that ended is a card
    /// ([`CALL_CARD`](crate::call_record::CALL_CARD) in an app).
    pub call_cards: bool,
    /// A call that waits for a command left in the background, or looks at it, is
    /// named after that command, by its description.
    pub names_commands: bool,
    /// The chat is a run's transcript, where what a module asks of the model
    /// stands as an entry of its own.
    pub prompts: bool,
    /// Where the chat's files are read from.
    pub chat: Option<Key>,
    pub zone: Zone,
    /// The app's clock. Only its day counts: a time on another day is given
    /// with its day.
    pub now: i64,
}

impl Setting {
    /// Whether everything looks the same under both.
    pub(super) fn is_same(&self, other: &Self) -> bool {
        let zone = |setting: &Self| matches!(setting.zone, Zone::Utc);
        self.speaker == other.speaker
            && self.waits_for == other.waits_for
            && self.takes_back == other.takes_back
            && self.addressee == other.addressee
            && self.ask_to == other.ask_to
            && self.ask_cards == other.ask_cards
            && self.call_cards == other.call_cards
            && self.names_commands == other.names_commands
            && self.prompts == other.prompts
            && self.chat == other.chat
            && zone(self) == zone(other)
            && day_of(self.now, self.zone) == day_of(other.now, other.zone)
    }

    /// The time beside a row. Empty for an entry without one.
    fn clock(&self, at: Option<i64>) -> String {
        at.map_or_else(String::new, |at| written_at(at, self.now, self.zone))
    }
}

/// What an entry became.
#[derive(Clone, Debug, Default)]
pub struct Made {
    /// The thing, and under it what is sent with it. Empty for an entry that
    /// has nothing to show yet, such as words of which none has come, and for one
    /// that a chat never draws.
    pub things: Vec<Thing>,
    /// How long its words are in all, in bytes, when the entry holds only the
    /// beginning of them.
    pub(super) whole: Option<u64>,
    pub(super) ties: Ties,
}

/// How an entry is tied to others, for the rules that look at more than one.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Ties {
    pub ask: Option<Ask>,
    /// The person's message, by its stored name, whose words it quotes.
    pub quotes: Option<String>,
    /// These are the person's own words, stored under this name.
    pub wrote: Option<String>,
    /// It says something to the person in a stored message that another
    /// model answered than the one asked.
    pub stood_in: Option<(String, ModelFallback)>,
    /// It is a call's card, and these are the names of the entries it passed
    /// on, whether the list holds them or not.
    pub passed_on: Option<Vec<String>>,
    /// It holds words of the person's from a call, which that call's page
    /// repeats.
    pub from_a_call: Option<PassedOn>,
    /// The person stopped the Fonso here, so no model gets these words.
    pub stopped: bool,
    /// It is the call that began a command in the background.
    pub began: Option<Command>,
    /// It is a call about such a command, by the id of that command's task.
    pub about: Option<String>,
}

/// What an entry has to do with an ask.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Ask {
    pub id: String,
    pub does: Does,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Does {
    /// The Fonso asked. Its thing is the ask's card.
    Asks,
    /// The Fonso added something to the ask. Its thing points to the card.
    Adds,
    /// The person answered. Its thing is the ask's card, too.
    Answers,
}

/// The key of an entry's row. A second attempt at a reply can put another
/// kind under the same id, and that is another row.
pub fn key(id: &str, kind: Kind) -> String {
    let kind = match kind {
        Kind::Person => "person",
        Kind::HandOff => "handOff",
        Kind::VoiceCall => "voiceCall",
        Kind::AskAnswer => "askAnswer",
        Kind::Arrival => "arrival",
        Kind::Say => "say",
        Kind::Passage => "passage",
        Kind::Thinking => "thinking",
        Kind::Call => "call",
        Kind::File => "file",
        Kind::Empty => "empty",
        Kind::Unreadable => "unreadable",
        Kind::Closing => "closing",
        Kind::Instructions => "instructions",
        Kind::Chat => "chat",
        _ => "other",
    };
    format!("{id}:{kind}")
}

/// The name of the entry whose row has this key ([`key`]). A key that names no
/// entry comes back as it is.
pub fn entry_of(key: &str) -> &str {
    match key.rsplit_once(':') {
        Some((id, kind)) if KINDS.contains(&kind) => id,
        _ => key,
    }
}

/// The last word of each [`key`].
const KINDS: [&str; 16] = [
    "person",
    "handOff",
    "voiceCall",
    "askAnswer",
    "arrival",
    "say",
    "passage",
    "thinking",
    "call",
    "file",
    "empty",
    "unreadable",
    "closing",
    "instructions",
    "chat",
    "other",
];

/// Makes the thing of one entry.
///
/// `words` are for a text that a screen shows only the beginning of so far
/// ([`super::pace`]): they stand in the place of all the entry holds, and
/// more of them are expected.
pub fn thing(entry: &Entry, words: Option<&str>, setting: &Setting, outside: &dyn Outside) -> Made {
    let one = One {
        entry,
        words,
        setting,
        outside,
        key: key(&entry.id, entry.kind),
    };
    let mut made = match (entry.state, entry.kind) {
        // Neither is ever in a chat's list. Should one be, there is nothing
        // to say about it.
        (State::Withdrawn, _) | (_, Kind::Chat) => Made::default(),
        // A step that only closed its turn stands in the list for others who read
        // a chat.
        (_, Kind::Closing) => Made::default(),
        (_, Kind::Instructions) => one.instructions(),
        (State::Other, _) => one.line(CANT_SHOW),
        (_, Kind::Person) => one.person(),
        // What a call handed over while it ran, and the call itself once it
        // had ended.
        (_, Kind::HandOff | Kind::VoiceCall) => one.hand_off(),
        (_, Kind::AskAnswer) => one.answer(),
        (_, Kind::Arrival) => one.arrival(),
        (_, Kind::Say) => one.say(),
        (_, Kind::Passage) => one.passage(),
        (_, Kind::Thinking) => one.thinking(),
        (_, Kind::Call) => one.call(),
        (_, Kind::File) => one.file_of_a_reply(),
        (_, Kind::Empty) => one.empty(),
        (_, Kind::Unreadable) => one.line(CANT_READ),
        _ => one.call_card().unwrap_or_else(|| one.line(CANT_SHOW)),
    };
    let length = entry.content.get("length").and_then(Value::as_u64);
    let holds = entry.text().map_or(0, str::len) as u64;
    made.whole = length.filter(|length| *length > holds);
    made.ties.stopped = entry.state == State::Stopped && !made.things.is_empty();
    made
}

/// A thumbnail proves that the chat knows a file, not that this computer
/// can attach it. Sending the caption alone would withdraw the original.
/// Read the raw parts: the display decoder skips parts it doesn't recognize.
pub fn retry_text(entry: &Entry) -> Result<&str, &'static str> {
    const INCOMPLETE: &str = "This computer can’t verify the complete message.";
    let parts = entry
        .content
        .get("parts")
        .and_then(Value::as_array)
        .ok_or(INCOMPLETE)?;
    if parts.iter().any(|part| part["type"] == "file") {
        return Err(
            "This computer doesn’t have the original files. Use the device you sent them from.",
        );
    }
    let text = entry
        .text()
        .filter(|s| !s.trim().is_empty())
        .ok_or(INCOMPLETE)?;
    if entry
        .content
        .get("length")
        .is_some_and(|len| len.as_u64() != Some(text.len() as u64))
    {
        return Err(INCOMPLETE);
    }
    match parts.as_slice() {
        [] => Ok(text),
        [part] if part["type"] == "text" && part["text"] == text => Ok(text),
        _ => Err(INCOMPLETE),
    }
}

/// An entry on its way to become a thing.
struct One<'a> {
    entry: &'a Entry,
    words: Option<&'a str>,
    setting: &'a Setting,
    outside: &'a dyn Outside,
    key: String,
}

impl From<Thing> for Made {
    fn from(thing: Thing) -> Self {
        Made {
            things: vec![thing],
            ..Made::default()
        }
    }
}

impl From<Item> for Made {
    fn from(item: Item) -> Self {
        Thing::Item(Arc::new(item)).into()
    }
}

impl From<items::Entry> for Made {
    fn from(entry: items::Entry) -> Self {
        Thing::Entry(Arc::new(entry)).into()
    }
}

/// A word of an entry's content. Empty when it isn't there.
fn word<'a>(content: &'a Map<String, Value>, name: &str) -> &'a str {
    content
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// A line in the app's own words.
pub(super) fn line(id: String, tone: LineTone, text: String) -> Line {
    Line {
        id,
        tone,
        icon: None,
        text,
        countdown: false,
        more: None,
        actions: Vec::new(),
        said: None,
        models: None,
    }
}

impl One<'_> {
    fn content(&self) -> &Map<String, Value> {
        &self.entry.content
    }

    fn word(&self, name: &str) -> &str {
        word(self.content(), name)
    }

    /// The words that show of a text that appears word by word.
    fn text(&self) -> &str {
        self.words.unwrap_or_else(|| self.word("text"))
    }

    fn time(&self) -> String {
        self.setting.clock(self.entry.at_ms)
    }

    /// The stored message's name, or what the entry goes by without one.
    fn message(&self) -> &str {
        self.entry.message.as_deref().unwrap_or(&self.entry.id)
    }

    /// Members that say something of a whole stored message, read as they are
    /// on such a message: each by itself, so that one this version can't read
    /// hides none of the others.
    fn stored(&self, content: &Map<String, Value>, members: &[&str]) -> Option<Message> {
        let mut message = json!({"messageId": self.message(), "role": "assistant", "parts": []});
        let mut any = false;
        for name in members {
            if let Some(value) = content.get(*name) {
                message[*name] = value.clone();
                any = true;
            }
        }
        any.then(|| serde_json::from_value(message).ok()).flatten()
    }

    /// What is known of the step it belongs to.
    fn step(&self, members: &[&str]) -> Option<Message> {
        let step = self.content().get("step").and_then(Value::as_object)?;
        self.stored(step, members)
    }

    /// The parts of the message, as it is stored.
    fn parts(&self) -> impl Iterator<Item = Part> {
        let parts = self.content().get("parts").and_then(Value::as_array);
        let parts = parts.into_iter().flatten();
        parts.filter_map(|part| serde_json::from_value(part.clone()).ok())
    }

    fn line(&self, text: &str) -> Made {
        Item::Line(line(self.key.clone(), LineTone::Quiet, text.to_owned())).into()
    }

    fn person(&self) -> Made {
        let (quote, text) = crate::words::quoting(self.word("text"));
        let files = self.files();
        let sending = self.sending();
        if text.is_empty() && quote.is_none() && files.is_empty() && sending.is_none() {
            return self.line(CANT_SHOW);
        }
        let mut made = Made::from(Item::User(User {
            id: self.key.clone(),
            text,
            quote,
            changed_by: self.changed_by(),
            about: None,
            photos: 0,
            files,
            sending,
            time: self.time(),
        }));
        made.ties.wrote = Some(self.message().to_owned());
        made
    }

    /// The modules that changed the message. A name that isn't one says
    /// nothing to anybody, so it is left out.
    fn changed_by(&self) -> Vec<String> {
        let ids = self.content().get("changedBy").and_then(Value::as_array);
        let ids = ids.into_iter().flatten().filter_map(Value::as_str);
        let ids = ids.filter(|id| !id.trim().is_empty());
        ids.map(str::to_owned).collect()
    }

    /// The files the person sent. A picture without a digest is read by its
    /// place among them. While the message waits, the app that sent it draws its
    /// own copies: with the entry's, a picture would become its name and then a
    /// picture again.
    fn files(&self) -> Vec<MessageFile> {
        if matches!(
            self.entry.state,
            State::Waiting | State::Unknown | State::Refused
        ) {
            let here = self.outside.sent(&self.entry.id);
            let files = here.map(|here| here.files).unwrap_or_default();
            if !files.is_empty() {
                return files;
            }
        }
        let files = self
            .parts()
            .filter(|part| matches!(part, Part::File { .. }));
        let files = files.enumerate();
        files.filter_map(|(at, part)| self.file(at, part)).collect()
    }

    fn file(&self, at: usize, part: Part) -> Option<MessageFile> {
        use crate::rows::items::FilePicture;
        let Part::File {
            name,
            mime,
            bytes,
            sha256,
            width,
            height,
            video,
        } = part
        else {
            return None;
        };
        let is_image = mime
            .as_deref()
            .is_some_and(|mime| mime.starts_with("image/"));
        // Facts of a video say that it was read as one, whatever its type
        // or its name.
        let is_video = video.is_some()
            || crate::files::is_video(name.as_deref().unwrap_or_default(), mime.as_deref());
        let picture = match &sha256 {
            Some(digest) if is_image => Some(FilePicture::Stored(digest.clone())),
            None if is_image => {
                let message = self.entry.message.clone();
                message.map(|message| FilePicture::SentPosition(message, at))
            }
            Some(digest) if is_video => Some(FilePicture::StoredVideo(digest.clone(), video)),
            _ => None,
        };
        Some(MessageFile {
            name: name.unwrap_or_else(|| crate::files::chat_file_name(mime.as_deref()).into()),
            mime,
            bytes,
            picture,
            width,
            height,
            stored_chat: self.setting.chat.clone(),
            sha256,
        })
    }

    /// How a message stands that the Fonso hasn't read. None for one it has.
    fn sending(&self) -> Option<Sending> {
        let whose = &self.setting.waits_for;
        let (kind, text, reason) = match self.entry.state {
            State::Waiting => {
                let send = self.send("queued");
                let send = send.as_ref();
                let text = if send.is_some_and(QueuedSend::held) {
                    "Sending\u{2026}".into()
                } else if let Some(words) = send.and_then(QueuedSend::wait_words) {
                    words.into()
                } else {
                    format!("Queued: sends when {whose} finishes this turn")
                };
                (SendingKind::Floating, text, None)
            }
            State::Unknown => (
                SendingKind::Unconfirmed,
                "May not have arrived".into(),
                None,
            ),
            State::Refused => (
                SendingKind::Failed,
                "Couldn\u{2019}t be sent".into(),
                self.send("unsent").as_ref().and_then(refusal),
            ),
            _ => return None,
        };
        let own = Sending {
            kind,
            text,
            reason,
            actions: Vec::new(),
            press: None,
            tip: None,
        };
        let here = self.outside.sent(&self.entry.id).unwrap_or_default();
        let is_sent_here = here.standing.is_some();
        let mut sending = here.standing.unwrap_or(own);
        // Whoever sent it, a message that was refused can be taken back from
        // here, so that its row doesn't stay for as long as the chat does.
        let is_over = self.entry.state == State::Refused || here.not_deleted.is_some();
        let comes_back = self.setting.takes_back && !is_sent_here;
        let goes_again = comes_back
            && self.entry.state == State::Refused
            && here.not_deleted.is_none()
            && match retry_text(self.entry) {
                Ok(_) => true,
                Err(why) => {
                    sending.reason = Some(match sending.reason {
                        Some(reason) => format!("{reason} {why}"),
                        None => why.to_owned(),
                    });
                    false
                }
            };
        if goes_again {
            sending.actions.push(Action {
                label: "Send again".into(),
                does: Some(items::Does::TryAgain),
            });
        }
        if comes_back && is_over {
            sending.actions.push(Action {
                label: "Delete".into(),
                does: Some(items::Does::Delete),
            });
        }
        if let Some(why) = here.not_deleted {
            sending.kind = SendingKind::Failed;
            sending.text = format!("Not deleted: {why}");
        }
        Some(sending)
    }

    /// What is known of a message on its way, in this state.
    fn send(&self, state: &str) -> Option<QueuedSend> {
        let mut send = self.content().clone();
        send.insert("state".into(), state.into());
        send.insert("clientMessageId".into(), self.entry.id.as_str().into());
        serde_json::from_value(Value::Object(send)).ok()
    }

    /// The Fonso's words: to the person when they are final, and otherwise
    /// between two of its calls and to nobody. Of words it was stopped at, nobody
    /// can say which they would have become. They are drawn like an answer, because
    /// that is never folded away.
    fn passage(&self) -> Made {
        let text = numbered::without_number(self.text());
        if text.trim().is_empty() {
            return Made::default();
        }
        let is_final = self.content().get("final") == Some(&Value::Bool(true));
        if !is_final && self.entry.state != State::Stopped {
            return Item::Commentary {
                id: self.key.clone(),
                text: text.trim().to_owned(),
            }
            .into();
        }
        self.said(text, None)
    }

    /// Words of the Fonso's to the person.
    fn said(&self, text: &str, quote: Option<String>) -> Made {
        let rich = self.stored(self.content(), &["richUi"]);
        let rich = rich.and_then(|stored| stored.rich_ui);
        let stood_in = self.step(&["modelFallback"]);
        let stood_in = stood_in.and_then(|step| step.model_fallback);
        // The reader of tagged replies draws a callout once the line of its
        // opening tag has ended, so such a reply keeps the break it ends on.
        let markdown = match rich {
            Some(_) => text.trim_start(),
            None => text.trim(),
        };
        // A tag whose end doesn't show yet is still being written, also when
        // the entry has all of it.
        let goes_on = self.entry.state == State::Writing || self.words.is_some();
        let mut made = Made::from(Item::Said(Said {
            id: self.key.clone(),
            markdown: markdown.to_owned(),
            rich: rich.map(|stamp| (stamp, goes_on)),
            quote,
            about: None,
            time: self.time(),
        }));
        made.ties.stood_in = stood_in.map(|models| (self.message().to_owned(), models));
        made
    }

    fn thinking(&self) -> Made {
        let text = self.text().trim();
        if text.is_empty() {
            return Made::default();
        }
        let message = self.entry.message.as_deref();
        let state = message.and_then(|message| self.outside.mark(message));
        items::Entry::Reasoning(Reasoning {
            id: self.key.clone(),
            text: text.to_owned(),
            dropped: state.and_then(|state| state.dropped_reasoning(self.entry.part.as_deref())),
        })
        .into()
    }

    /// Why a step ended without anything to show.
    fn empty(&self) -> Made {
        let id = self.key.clone();
        let step = self.step(&["error", "runnerEntry"]);
        if let Some(error) = step.as_ref().and_then(|step| step.error.as_ref()) {
            return Item::Line(Line {
                said: error.said().map(|words| SaidBy {
                    from: who_said("provider"),
                    text: words.to_owned(),
                    open: false,
                }),
                ..line(id, LineTone::Failed, error.summary())
            })
            .into();
        }
        let wrote = step.filter(|step| step.runner_entry.is_some());
        match (wrote, self.word("reason")) {
            (None, "") => Item::Line(line(id, LineTone::Failed, NO_REPLY.to_owned())).into(),
            (None, _) => self.line(CANT_SHOW),
            (Some(wrote), _) => match step_reply(&[wrote], 0, false) {
                Some(StepReply::RunnerWritten { summary, detail }) => Item::Line(Line {
                    more: Some(detail),
                    ..line(id, LineTone::Quiet, summary.to_owned())
                })
                .into(),
                _ => self.line(CANT_SHOW),
            },
        }
    }
}

/// Why a message will not be delivered, for the line under it. None for a
/// reason this version doesn't know: that it couldn't be sent is said anyway.
fn refusal(send: &QueuedSend) -> Option<String> {
    if let Some(list) = send.model_list() {
        return Some(list.given_back(computer_label(None, false)));
    }
    let words = match send.runner_code.as_deref() {
        Some("account_limit_exhausted") => {
            "This Fonso\u{2019}s model accounts were at their limit when its turn came."
        }
        Some("account_selection_refused") => {
            "No model account could be chosen for this Fonso when its turn came."
        }
        Some("concurrency_full") => {
            "This Fonso\u{2019}s model account was busy with other replies when its turn came."
        }
        Some("account_selection_final") => "There is no model account this Fonso may use.",
        Some(VAULT_UNAVAILABLE) => {
            "The Credential Vault on the Fonso\u{2019}s computer couldn\u{2019}t be reached."
        }
        _ => match (send.reason.as_deref()?, send.cause.as_deref()) {
            ("host_refused", Some("attachment_unreadable")) => {
                "The Fonso\u{2019}s host can\u{2019}t read a file in this message."
            }
            ("host_refused", Some("host_configuration_invalid")) => {
                "The Fonso\u{2019}s host isn\u{2019}t set up correctly."
            }
            ("host_refused", Some("host_version_unsupported")) => {
                "The Fonso\u{2019}s host runs a version that isn\u{2019}t supported."
            }
            ("host_refused", Some("host_policy_refused")) => {
                "A policy on the Fonso\u{2019}s host doesn\u{2019}t allow this message."
            }
            ("handover_failed", _) => "This Fonso\u{2019}s host didn\u{2019}t come back in time.",
            ("withdrawn", _) => "It was withdrawn before it reached this Fonso.",
            ("superseded", _) => "Another message took its place.",
            ("expired" | "hold_expired", _) => "It waited too long to be delivered.",
            ("steer_expired", _) => "The turn it was meant for ended first.",
            ("session_ended", _) => "The chat ended before it was delivered.",
            ("template_part_gone", _) => "A file it carried is gone.",
            _ => return None,
        },
    };
    Some(words.into())
}
