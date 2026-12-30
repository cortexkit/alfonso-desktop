//! What the apps keep of unsent messages, ask fields and document notes.
//! Each app supplies its own file path and runs its own save timer.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::panes::ask_dialog::composer::MentionField;
use crate::panes::ask_dialog::unsent::SavedQuestion;
use crate::panes::room::quote_box::{Quoted, with_quotes};
use crate::saved_copies::write_private;
use crate::wire::outbox::{SavedFile, SavedMessage};
use crate::wire::rooms::SavedPost;
use crate::wire::{notes::Notes, reviews::Subject};

mod store;

pub use store::Store;

/// The file's name in an app's own configuration folder.
pub const FILE: &str = "drafts.json";

/// Save once per pause in typing, rather than once per key.
pub const SAVE_AFTER: Duration = Duration::from_millis(500);

/// The key of one text field in an ask. Ask ids start with `ask_`,
/// Alfonso ids with `agent_` and room ids with `rm_`, so the keys stay apart.
pub fn ask_key(ask: &str, field: &str) -> String {
    format!("{ask}/{field}")
}

/// How an earlier version of the app began the key of a file's notes, before
/// its path. It named no Fonso, so notes written for one turned up on the
/// same file opened from another's chat.
const FILE_ALONE: &str = "notes/file:";

/// A document keeps its draft notes across versions. A file is identified
/// by its Fonso, the paired `computer` that Fonso is read from (none for
/// this one) and its path; an attachment by artifact and the ask it was
/// opened from. The notes on a file are found by [`Drafts::notes_key_of`].
pub fn notes_key(subject: &Subject, computer: Option<&str>) -> String {
    match subject {
        Subject::File { path, agent, .. } => {
            format!("notes/file/{}/{agent}/{path}", computer.unwrap_or("here"))
        }
        Subject::Artifact { artifact, ask, .. } => format!("notes/artifact:{artifact}/{ask}"),
        Subject::Review { review, .. } => format!("notes/review:{review}"),
    }
}

/// The key of the posts a room's message box sent that the module hasn't
/// taken yet. Room ids start with `rm_`, so the key never meets a room's
/// own draft.
pub fn posts_key(room: &str) -> String {
    format!("posts/{room}")
}

/// The key of the messages an Alfonso's message box sent that Occipital
/// hasn't taken yet. Alfonso ids start with `agent_`, so the key never
/// meets the Alfonso's own draft.
pub fn sent_key(agent: &str) -> String {
    format!("sent/{agent}")
}

/// When to save a document's notes. A new round must be kept before it goes out.
pub fn notes_save(before: Option<&Notes>, after: &Notes) -> NotesSave {
    if after.round.is_some()
        && before.and_then(|notes| notes.round.as_ref()) != after.round.as_ref()
    {
        NotesSave::Now
    } else {
        NotesSave::Soon
    }
}

/// The timing of a change to the notes in the drafts file.
pub enum NotesSave {
    /// Save before sending the newly prepared round.
    Now,
    /// Save with the next batch of edits.
    Soon,
}

/// Stores documents that still have a draft or round, and forgets empty ones.
pub fn keep_notes(held: &mut HashMap<String, Notes>, key: &str, notes: Notes) {
    if notes.is_empty() {
        held.remove(key);
    } else {
        held.insert(key.to_string(), notes);
    }
}

/// An unsent message or an ask field's text. The files added to a message
/// stand beside it ([`Drafts::files`]).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Draft {
    /// What's written after the last quote, or all of it with no quote.
    pub text: String,
    /// Each quoted passage keeps the text written just before it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quotes: Vec<Quoted>,
}

impl Draft {
    /// Whether nothing is written and nothing quoted, not even a space.
    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.quotes.is_empty()
    }

    /// The message the draft sends: each quote with the words written
    /// before it, then the words after the last one.
    pub fn message(&self) -> String {
        let parts: Vec<_> = self
            .quotes
            .iter()
            .map(|quoted| (quoted.before.clone(), quoted.quote.clone()))
            .collect();
        with_quotes(&parts, &self.text)
    }

    /// The draft to copy. Unlike sending, copying must not trim the person's
    /// writing or shorten a quote to the service's character limit.
    pub fn copied(&self) -> String {
        let mut blocks = Vec::new();
        for quoted in &self.quotes {
            if !quoted.before.is_empty() {
                blocks.push(quoted.before.clone());
            }
            blocks.push(
                quoted
                    .quote
                    .lines()
                    .map(|line| format!("> {line}"))
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
        }
        if !self.text.is_empty() {
            blocks.push(self.text.clone());
        }
        blocks.join("\n\n")
    }
}

/// Where a field of an ask stands among what the person wrote to it: their
/// question, their answer, then the form's own fields. None for a field
/// that holds something else, such as the form's picks.
fn field_rank(field: &str) -> Option<u8> {
    match MentionField::from_draft_key(field) {
        Some(MentionField::Question) => Some(0),
        Some(MentionField::OwnWords) => Some(1),
        None => (field.starts_with("form/") || field.starts_with("own/")).then_some(2),
    }
}

/// Blank text alone is not a draft, but a quote alone is.
pub fn is_empty(text: &str, quotes: &[Quoted]) -> bool {
    text.trim().is_empty() && quotes.is_empty()
}

/// Where every shared draft takes its revisions from. A draft can be made
/// again under the key (Alfonso, ask field or room) of one that was dropped,
/// while a window still holds an editor that saw the dropped one. One counter
/// for all of them means the new draft's revisions never match what that
/// editor saw, so it always catches up.
static REVISIONS: AtomicU64 = AtomicU64::new(1);

fn next_revision() -> u64 {
    REVISIONS.fetch_add(1, Ordering::Relaxed)
}

/// An unsent draft that several windows show and edit at once: one message
/// box's words and quotes, and a revision that moves with every change to
/// them or to what goes out with them (a staged file).
///
/// Each window edits the draft through editors of its own, which hold what
/// only that window has: its caret and selection, an input method's
/// unfinished composition, and undo. A window's edit sets the draft here at
/// once. Every other window keeps the revision it last caught up with, and
/// [`Shared::follow`] tells it what to do when that is no longer the
/// draft's.
#[derive(Debug)]
pub struct Shared {
    draft: Draft,
    pub removals: crate::panes::chat_files::removals::History,
    revision: u64,
    /// The revision at which the words or quotes last changed. A change to
    /// what goes out with them moves `revision` alone, so a window keeps its
    /// caret, undo and composition over words that are as it shows them.
    words_at: u64,
}

/// What a window does with its editors over a [`Shared`] draft, given the
/// revision it last caught up with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Follow {
    /// It has seen the draft as it is.
    Current,
    /// Only what goes out with the words changed: it notes the revision and
    /// keeps its editors as they are.
    Note,
    /// The words changed somewhere else: it rebuilds its editors from them,
    /// keeping its caret where it was as far as the new words reach, and
    /// dropping its undo and any unfinished composition, which no longer
    /// match the words.
    Rebuild,
}

impl Shared {
    pub fn new(draft: Draft) -> Self {
        let revision = next_revision();
        Self {
            draft,
            removals: Default::default(),
            revision,
            words_at: revision,
        }
    }

    pub fn draft(&self) -> &Draft {
        &self.draft
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The revision of the words alone, unchanged by adding or removing files.
    pub fn words_revision(&self) -> u64 {
        self.words_at
    }

    /// Takes `draft` as what is written now. Returns whether that changed
    /// anything; only a change moves the revision.
    pub fn set(&mut self, draft: Draft) -> bool {
        if draft == self.draft {
            return false;
        }
        self.draft = draft;
        self.revision = next_revision();
        self.words_at = self.revision;
        true
    }

    /// Notes a change to what goes out with the words, such as a staged
    /// file, which every window's next look must see as a new revision.
    pub fn touch(&mut self) {
        self.revision = next_revision();
    }

    /// What a window that last caught up with revision `seen` does now.
    pub fn follow(&self, seen: u64) -> Follow {
        if seen == self.revision {
            Follow::Current
        } else if (self.words_at..self.revision).contains(&seen) {
            Follow::Note
        } else {
            Follow::Rebuild
        }
    }

    /// Whether a window whose person last saw revision `shown` may send the
    /// draft as it stands: only when nothing changed it since, in another
    /// window or beside the words. A send refused here does nothing; the
    /// window first shows what the draft holds now.
    pub fn may_send(&self, shown: u64) -> bool {
        shown == self.revision
    }

    /// Empties the draft that a send took at revision `sent`, unless it
    /// changed since. Returns whether it did. A send uses the draft up by its
    /// revision, never by comparing words: words written after the send, the
    /// same ones again included, stay.
    pub fn consume(&mut self, sent: u64) -> bool {
        if self.revision != sent {
            return false;
        }
        self.removals.clear();
        self.set(Draft::default());
        true
    }
}

impl Default for Shared {
    fn default() -> Self {
        Self::new(Draft::default())
    }
}

impl std::ops::Deref for Shared {
    type Target = Draft;

    fn deref(&self) -> &Draft {
        &self.draft
    }
}

/// An entry in `drafts.json`. Keep reading plain text from files written
/// before the message box could stage quotes on their own.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum Saved {
    /// A message box's or an ask field's text, with no quote.
    Text(String),
    /// A message box's text after its last quote, its quotes, and the files
    /// added to it.
    Quoting {
        /// What is written after the last quote.
        text: String,
        /// The quoted passages, each with what is written before it.
        quotes: Vec<Quoted>,
        /// In the entry of an ask's question box: the question sent from that
        /// box that wasn't taken yet. Its words are in `text` and `quotes` as
        /// well, since a version from before this member reads those alone.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        asked: Option<Box<SavedQuestion>>,
        /// The files that aren't sent yet. A version of the app from before
        /// they were kept reads the entry without them.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<SavedFile>,
    },
    /// The posts a room's message box sent that the module hasn't taken
    /// yet, in the order sent, under [`posts_key`]. It comes before
    /// [`Self::Notes`] because a saved entry is matched by its members, in
    /// this order, and an entry holding only `posts` must match here.
    Posts {
        /// Each post's first request and how far it got.
        posts: Vec<SavedPost>,
    },
    /// The messages an Alfonso's message box sent that Occipital hasn't
    /// taken yet, in the order sent, under [`sent_key`]. Before
    /// [`Self::Notes`] for the same reason as [`Self::Posts`].
    Sent {
        /// Each message's words, files and how far it got.
        sent: Vec<SavedMessage>,
    },
    /// The person's draft notes on one document. Boxed: they are many
    /// times the size of the two message variants.
    Notes(Box<Notes>),
}

impl Saved {
    /// What the file keeps of a message box or an ask field; none when
    /// there is nothing to keep.
    pub fn message(text: &str, quotes: &[Quoted]) -> Option<Self> {
        if is_empty(text, quotes) {
            None
        } else if quotes.is_empty() {
            Some(Self::Text(text.to_string()))
        } else {
            Some(Self::Quoting {
                text: text.to_string(),
                quotes: quotes.to_vec(),
                asked: None,
                files: Vec::new(),
            })
        }
    }

    /// The message draft an entry holds; none for a document's notes, a
    /// room's posts or an Alfonso's messages on their way.
    pub fn draft(self) -> Option<Draft> {
        match self {
            Self::Text(text) => Some(Draft {
                text,
                ..Draft::default()
            }),
            Self::Quoting { text, quotes, .. } => Some(Draft { text, quotes }),
            Self::Notes(_) | Self::Posts { .. } | Self::Sent { .. } => None,
        }
    }
}

/// The file holds notes, posts and messages on their way separately from
/// message boxes and ask fields.
#[derive(Clone, Default)]
pub struct Drafts {
    /// Message boxes' and ask fields' drafts, by their key.
    pub messages: HashMap<String, Draft>,
    /// The files added to a message that isn't sent, by the message's key,
    /// also while it has no words.
    pub files: HashMap<String, Vec<SavedFile>>,
    /// Each document's draft notes, by [`notes_key`].
    pub notes: HashMap<String, Notes>,
    /// Each room's posts that the module hasn't taken yet, by room id.
    pub posts: HashMap<String, Vec<SavedPost>>,
    /// Each Alfonso's messages that Occipital hasn't taken yet, by its id.
    pub sent: HashMap<String, Vec<SavedMessage>>,
    /// The question about each ask that Agent Coordination hasn't taken yet,
    /// by ask id. `messages` holds its words, too.
    pub questions: HashMap<String, SavedQuestion>,
}

impl Drafts {
    /// The key the notes on `subject` are kept under, whose Fonso is read
    /// from the paired `computer`, or from this one. A Fonso lives on one
    /// computer at a time, so notes kept for it on this file under another
    /// were written before it moved or before the app knew where it lives:
    /// they are the same notes, and keep their key until they are sent.
    pub fn notes_key_of(&self, subject: &Subject, computer: Option<&str>) -> String {
        let key = notes_key(subject, computer);
        let Subject::File { path, agent, .. } = subject else {
            return key;
        };
        if self.notes.contains_key(&key) {
            return key;
        }
        let same = |notes: &Notes| {
            matches!(&notes.subject, Subject::File { path: held, agent: of, .. }
                if held == path && of == agent)
        };
        self.notes
            .iter()
            .filter(|(_, notes)| same(notes))
            .map(|(held, _)| held)
            .min()
            .cloned()
            .unwrap_or(key)
    }

    /// What can still be copied after an ask ends. Read the local entries,
    /// not the form: a closed ask may have lost its questions, and form
    /// editors may contain suggestions the person never typed. Never copy
    /// the serialized choices or another kind of dialog's fields.
    pub fn ask_writing(&self, ask: &str) -> Option<String> {
        self.ask_fields(ask, |_| true)
    }

    /// What a closed form keeps of the person's answers, as
    /// [`Self::ask_writing`] gives it: all but their question to the Fonso,
    /// which has a box of its own.
    pub fn ask_answers(&self, ask: &str) -> Option<String> {
        let question = MentionField::Question.draft_key();
        self.ask_fields(ask, |field| field != question)
    }

    /// Whether the person wrote in one of the ask's form questions.
    pub fn wrote_in_form(&self, ask: &str) -> bool {
        self.ask_fields(ask, |field| field_rank(field) == Some(2))
            .is_some()
    }

    /// The asks that hold something the person wrote, once for each field.
    pub fn asks_with_writing(&self) -> impl Iterator<Item = &str> {
        let written = self.messages.iter().filter_map(|(key, draft)| {
            let (ask, field) = key.split_once('/')?;
            field_rank(field)?;
            (!is_empty(&draft.text, &draft.quotes)).then_some(ask)
        });
        written.chain(self.files.keys().filter_map(|key| {
            let (ask, field) = key.split_once('/')?;
            (field_rank(field).is_some() && !self.messages.contains_key(key)).then_some(ask)
        }))
    }

    fn ask_fields(&self, ask: &str, wanted: impl Fn(&str) -> bool) -> Option<String> {
        let prefix = ask_key(ask, "");
        let mut fields = Vec::new();
        for (key, draft) in &self.messages {
            let Some(field) = key.strip_prefix(&prefix) else {
                continue;
            };
            let Some(rank) = field_rank(field).filter(|_| wanted(field)) else {
                continue;
            };
            if !is_empty(&draft.text, &draft.quotes) {
                fields.push(((rank, field), draft));
            }
        }
        if fields.is_empty() {
            return None;
        }
        fields.sort_unstable_by_key(|(key, _)| *key);
        let blocks: Vec<_> = fields.iter().map(|(_, draft)| draft.copied()).collect();
        Some(blocks.join("\n\n"))
    }

    /// The files of every message and question, on its way or not sent yet.
    fn files_mut(&mut self) -> impl Iterator<Item = &mut SavedFile> {
        let sent = self.sent.values_mut().flatten();
        let asked = self.questions.values_mut();
        sent.flat_map(|message| message.files_mut())
            .chain(asked.flat_map(SavedQuestion::files_mut))
            .chain(self.files.values_mut().flatten())
    }

    /// Keeps the files added to the unsent message under `key`, or forgets
    /// that it had any. Reports whether to save.
    pub fn set_files(&mut self, key: &str, files: Vec<SavedFile>) -> bool {
        if files.is_empty() {
            self.files.remove(key).is_some()
        } else if self.files.get(key) == Some(&files) {
            false
        } else {
            self.files.insert(key.to_string(), files);
            true
        }
    }

    /// Reads a whole file's text. A message's files are missing from it
    /// until [`Store::open`] finds them beside it. One entry that cannot be
    /// read fails the whole read: the app then starts with no drafts, not
    /// with some of them.
    pub fn decode(text: &str) -> serde_json::Result<Self> {
        let mut drafts = Self::default();
        for (key, saved) in serde_json::from_str::<BTreeMap<String, Saved>>(text)? {
            match saved {
                Saved::Notes(mut held) => {
                    held.name_reviews();
                    // An earlier version's key named no Fonso; its notes do.
                    // Nothing is known yet of where that Fonso lives, and
                    // [`Self::notes_key_of`] finds them wherever it is.
                    let named =
                        matches!(held.subject, Subject::File { .. }) && key.starts_with(FILE_ALONE);
                    let key = Some(notes_key(&held.subject, None))
                        .filter(|new| named && !drafts.notes.contains_key(new))
                        .unwrap_or(key);
                    drafts.notes.insert(key, *held);
                }
                Saved::Posts { posts } => {
                    if let Some(room) = key.strip_prefix("posts/") {
                        drafts.posts.insert(room.to_string(), posts);
                    }
                }
                Saved::Sent { sent } => {
                    if let Some(agent) = key.strip_prefix("sent/") {
                        drafts.sent.insert(agent.to_string(), sent);
                    }
                }
                mut other => {
                    if let Saved::Quoting { asked, files, .. } = &mut other {
                        if let Some(asked) = asked.take()
                            && let Some((ask, field)) = key.split_once('/')
                            && field == MentionField::Question.draft_key()
                        {
                            drafts.questions.insert(ask.to_string(), *asked);
                        }
                        if !files.is_empty() {
                            drafts.files.insert(key.clone(), std::mem::take(files));
                        }
                    }
                    let draft = other.draft();
                    let draft = draft.filter(|draft| !is_empty(&draft.text, &draft.quotes));
                    drafts.messages.extend(draft.map(|draft| (key, draft)));
                }
            }
        }
        Ok(drafts)
    }

    /// Keeps `room`'s posts on their way, or forgets the room when it has
    /// none. Reports whether to save.
    pub fn set_posts(&mut self, room: &str, posts: Vec<SavedPost>) -> bool {
        if posts.is_empty() {
            self.posts.remove(room).is_some()
        } else if self.posts.get(room) == Some(&posts) {
            false
        } else {
            self.posts.insert(room.to_string(), posts);
            true
        }
    }

    /// Keeps `agent`'s messages on their way, or forgets the Alfonso when it
    /// has none. Reports whether to save.
    pub fn set_sent(&mut self, agent: &str, sent: Vec<SavedMessage>) -> bool {
        if sent.is_empty() {
            self.sent.remove(agent).is_some()
        } else if self.sent.get(agent) == Some(&sent) {
            false
        } else {
            self.sent.insert(agent.to_string(), sent);
            true
        }
    }

    /// Keeps the question about ask `ask` that wasn't taken yet, or forgets
    /// it. Reports whether to save.
    pub fn set_question(&mut self, ask: &str, question: Option<SavedQuestion>) -> bool {
        match question {
            None => self.questions.remove(ask).is_some(),
            Some(question) if self.questions.get(ask) == Some(&question) => false,
            Some(question) => {
                self.questions.insert(ask.to_string(), question);
                true
            }
        }
    }

    /// Keep the draft, or forget it when empty. Reports whether to save.
    pub fn set(&mut self, key: &str, draft: Draft) -> bool {
        let empty = is_empty(&draft.text, &draft.quotes);
        if empty {
            self.messages.remove(key).is_some()
        } else if self.messages.get(key) == Some(&draft) {
            false
        } else {
            self.messages.insert(key.to_string(), draft);
            true
        }
    }

    /// Sets a draft's text and keeps its quotes. Reports whether to save.
    pub fn set_text(&mut self, key: &str, text: String) -> bool {
        let mut draft = self.messages.get(key).cloned().unwrap_or_default();
        draft.text = text;
        self.set(key, draft)
    }

    /// What the file keeps of the unsent message or field under `key`.
    fn saved(&self, key: &str) -> Option<Saved> {
        let (text, quotes) =
            (self.messages.get(key)).map_or(("", &[][..]), |draft| (&*draft.text, &*draft.quotes));
        match self.files.get(key).filter(|files| !files.is_empty()) {
            None => Saved::message(text, quotes),
            Some(files) => Some(Saved::Quoting {
                text: text.to_string(),
                quotes: quotes.to_vec(),
                asked: None,
                files: files.clone(),
            }),
        }
    }

    /// Writes every draft, every document's notes, and every room's posts,
    /// Alfonso's messages and ask's question on their way to `file`, whole or
    /// not at all.
    pub fn write(&self, file: &Path) -> Result<(), String> {
        write(
            file,
            self.messages
                .keys()
                .chain(self.files.keys())
                .filter_map(|key| Some((key.as_str(), self.saved(key)?))),
            &self.notes,
            &self.posts,
            &self.sent,
            &self.questions,
        )
    }
}

/// Forget every draft field from the ask, but not any other ask or its notes.
pub fn forget_ask<T>(drafts: &mut HashMap<String, T>, ask: &str) -> bool {
    let prefix = ask_key(ask, "");
    let before = drafts.len();
    drafts.retain(|key, _| !key.starts_with(&prefix));
    drafts.len() != before
}

/// Forget the ask's draft fields as [`forget_ask`] does, all but field
/// `kept`.
pub fn forget_ask_but<T>(drafts: &mut HashMap<String, T>, ask: &str, kept: &str) -> bool {
    let (prefix, kept) = (ask_key(ask, ""), ask_key(ask, kept));
    let before = drafts.len();
    drafts.retain(|key, _| !key.starts_with(&prefix) || *key == kept);
    drafts.len() != before
}

/// Write every kind of entry with keys in order, even when the app keeps
/// other data alongside the text it hands to the file.
pub fn write<'a>(
    file: &Path,
    messages: impl Iterator<Item = (&'a str, Saved)>,
    notes: &HashMap<String, Notes>,
    posts: &HashMap<String, Vec<SavedPost>>,
    sent: &HashMap<String, Vec<SavedMessage>>,
    questions: &HashMap<String, SavedQuestion>,
) -> Result<(), String> {
    let question_keys: Vec<_> = questions
        .iter()
        .map(|(ask, held)| (ask_key(ask, MentionField::Question.draft_key()), held))
        .collect();
    let post_keys: Vec<_> = posts
        .iter()
        .map(|(room, held)| (posts_key(room), held))
        .collect();
    let sent_keys: Vec<_> = sent
        .iter()
        .map(|(agent, held)| (sent_key(agent), held))
        .collect();
    let mut kept: BTreeMap<&str, Saved> = messages.collect();
    for (key, held) in notes {
        kept.insert(key.as_str(), Saved::Notes(Box::new(held.clone())));
    }
    for (key, held) in &post_keys {
        kept.insert(
            key.as_str(),
            Saved::Posts {
                posts: (*held).clone(),
            },
        );
    }
    for (key, held) in &sent_keys {
        kept.insert(
            key.as_str(),
            Saved::Sent {
                sent: (*held).clone(),
            },
        );
    }
    for (key, held) in &question_keys {
        let Draft { text, quotes } = held.words();
        // The pending question owns its photos. Files in the box belong to
        // the next draft and must never join a retry of the previous one.
        let files = match kept.remove(key.as_str()) {
            Some(Saved::Quoting { files, .. }) => files,
            _ => Vec::new(),
        };
        kept.insert(
            key.as_str(),
            Saved::Quoting {
                text,
                quotes,
                asked: Some(Box::new((*held).clone())),
                files,
            },
        );
    }
    let json = serde_json::to_vec_pretty(&kept).map_err(|error| error.to_string())?;
    let (Some(folder), Some(name)) = (file.parent(), file.file_name()) else {
        return Err("no file to write to".into());
    };
    write_private(folder, &name.to_string_lossy(), &json).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_ask_writing_keeps_whole_quotes_and_only_this_asks_typed_fields() {
        let mut drafts = Drafts::default();
        for (field, text) in [
            ("picks", "internal"),
            ("reply", "proposal"),
            ("secret", "not an ask field"),
        ] {
            drafts.set_text(&ask_key("ask_one", field), text.into());
        }
        drafts.set_text("ask_one_more/question", "someone else".into());
        assert_eq!(drafts.ask_writing("ask_one"), None);
        let passage = "ab".repeat(1_200);
        drafts.set(
            "ask_one/question",
            Draft {
                text: "After  ".into(),
                quotes: vec![Quoted {
                    before: " Before".into(),
                    quote: format!("One\n{passage}"),
                }],
            },
        );
        drafts.set_text("ask_one/answer", "Answer".into());
        drafts.set_text("ask_one/own/topic", "Free text".into());
        drafts.set_text("ask_one/form/qty", "4".into());
        assert_eq!(
            drafts.ask_writing("ask_one"),
            Some(format!(
                " Before\n\n> One\n> {passage}\n\nAfter  \n\nAnswer\n\n4\n\nFree text"
            ))
        );
        // A form's kept answers leave out the question to the Fonso.
        assert_eq!(
            drafts.ask_answers("ask_one").as_deref(),
            Some("Answer\n\n4\n\nFree text")
        );
        assert!(drafts.wrote_in_form("ask_one"));
        assert!(!drafts.wrote_in_form("ask_one_more"));
        let mut writing: Vec<_> = drafts.asks_with_writing().collect();
        writing.sort_unstable();
        writing.dedup();
        assert_eq!(writing, ["ask_one", "ask_one_more"]);
        forget_ask_but(&mut drafts.messages, "ask_one", "question");
        assert_eq!(drafts.ask_answers("ask_one"), None);
        assert!(drafts.ask_writing("ask_one").is_some());
        assert!(drafts.ask_writing("ask_one_more").is_some());
    }

    fn words(text: &str) -> Draft {
        Draft {
            text: text.into(),
            quotes: Vec::new(),
        }
    }

    /// Setting the words a draft already holds is no change: no window has
    /// anything to catch up with.
    #[test]
    fn only_a_change_moves_a_shared_drafts_revision() {
        let mut shared = Shared::new(words("Hello"));
        let first = shared.revision();
        assert!(!shared.set(words("Hello")));
        assert_eq!(shared.revision(), first);
        assert!(shared.set(words("Hello there")));
        assert!(shared.revision() > first);
        assert_eq!(shared.text, "Hello there");
    }

    /// The window that made an edit has seen it; another window that saw
    /// the words before rebuilds its editors from the new ones.
    #[test]
    fn the_editing_window_is_current_and_another_window_rebuilds() {
        let mut shared = Shared::new(words("Hel"));
        let other = shared.revision();
        shared.set(words("Hello"));
        let editing = shared.revision();
        assert_eq!(shared.follow(editing), Follow::Current);
        assert_eq!(shared.follow(other), Follow::Rebuild);
    }

    /// A staged file moves the revision but not the words, so a window that
    /// saw the words as they are keeps its caret, undo and composition.
    #[test]
    fn a_change_beside_the_words_is_noted_without_a_rebuild() {
        let mut shared = Shared::new(words("Look at this"));
        let seen = shared.revision();
        shared.touch();
        assert_eq!(shared.follow(seen), Follow::Note);
        // Words changed and then a file: a window that saw neither rebuilds.
        shared.set(words("Look at these"));
        shared.touch();
        assert_eq!(shared.follow(seen), Follow::Rebuild);
    }

    /// A draft made again under a key an earlier one had takes a newer
    /// revision, so an editor kept from the earlier draft rebuilds.
    #[test]
    fn a_draft_made_again_is_never_taken_for_one_already_seen() {
        let old = Shared::new(words("Earlier"));
        let seen = old.revision();
        let again = Shared::new(words("Later"));
        assert_eq!(again.follow(seen), Follow::Rebuild);
    }

    /// A window may send only the draft its person saw: one changed since,
    /// in words or beside them, is refused until the window shows it.
    #[test]
    fn a_send_needs_the_revision_its_window_showed() {
        let mut shared = Shared::new(words("Hello"));
        let shown = shared.revision();
        assert!(shared.may_send(shown));
        shared.set(words("Hello all"));
        assert!(!shared.may_send(shown), "another window changed the words");
        let shown = shared.revision();
        shared.touch();
        assert!(!shared.may_send(shown), "a file was staged beside them");
        assert!(shared.may_send(shared.revision()));
    }

    /// A send empties the draft it took, and nothing written after it: the
    /// same words written again stay, as they are a new revision.
    #[test]
    fn a_send_uses_up_its_revision_and_never_compares_words() {
        let mut shared = Shared::new(words("Ship it"));
        let sent = shared.revision();
        assert!(shared.consume(sent));
        assert_eq!(shared.text, "");

        let mut shared = Shared::new(words("Ship it"));
        let sent = shared.revision();
        shared.set(words("Ship"));
        shared.set(words("Ship it"));
        assert!(!shared.consume(sent), "written again after the send");
        assert_eq!(shared.text, "Ship it");
    }

    /// The message a draft sends puts each quote with the words before it,
    /// as the room's and the chat's message boxes always composed it.
    #[test]
    fn a_drafts_message_composes_its_quotes_and_words() {
        let draft = Draft {
            text: "Why?".into(),
            quotes: vec![Quoted {
                before: "About this:".into(),
                quote: "The build failed.".into(),
            }],
        };
        assert_eq!(
            draft.message(),
            "About this:\n\n> The build failed.\n\nWhy?"
        );
        assert_eq!(words(" Plain ").message(), "Plain");
    }
    /// A document's notes, with a round on its way, come back from the file
    /// as they were, and aren't read as a message draft.
    #[test]
    fn a_documents_notes_and_their_round_survive_the_file() {
        use crate::wire::reviews::Kind;
        let subject = Subject::File {
            path: "/p/plan.md".into(),
            sha256: "a".repeat(64),
            agent: "agent_1".into(),
        };
        let mut held = Notes::new(subject.clone());
        let id = held.add(Kind::Comment, None);
        held.edit(&id, Some("Good overview.".into()), None);
        held.round_to_send(None, "send-1").unwrap();
        let key = notes_key(&subject, None);
        assert_eq!(key, "notes/file/here/agent_1//p/plan.md");
        let file = BTreeMap::from([(key.as_str(), Saved::Notes(Box::new(held.clone())))]);
        let text = serde_json::to_string(&file).unwrap();
        let read: BTreeMap<String, Saved> = serde_json::from_str(&text).unwrap();
        match read.into_values().next().unwrap() {
            Saved::Notes(back) => assert_eq!(*back, held),
            _ => panic!("the notes read back as a message draft"),
        }
    }

    fn on_file(agent: &str, text: &str) -> Notes {
        use crate::wire::reviews::Kind;
        let mut notes = Notes::new(Subject::File {
            path: "/p/plan.md".into(),
            sha256: "a".repeat(64),
            agent: agent.into(),
        });
        let id = notes.add(Kind::Comment, None);
        notes.edit(&id, Some(text.into()), None);
        notes
    }

    /// Notes on one file for two Fonsos are two sets, and so are those of a
    /// file with the same path on another computer.
    #[test]
    fn a_files_notes_belong_to_one_fonso_on_one_computer() {
        let (first, second) = (on_file("agent_1", "One"), on_file("agent_2", "Two"));
        let mut drafts = Drafts::default();
        let key = drafts.notes_key_of(&first.subject, None);
        keep_notes(&mut drafts.notes, &key, first.clone());
        let other = drafts.notes_key_of(&second.subject, None);
        assert_ne!(other, key);
        assert!(
            !drafts.notes.contains_key(&other),
            "the first Fonso's notes"
        );
        keep_notes(&mut drafts.notes, &other, second.clone());
        assert_eq!(drafts.notes[&key], first);
        assert_eq!(drafts.notes[&other], second);
        assert_ne!(
            notes_key(&first.subject, None),
            notes_key(&first.subject, Some("ab12"))
        );
        // Its Fonso moved to a paired computer: the words are found there.
        assert_eq!(drafts.notes_key_of(&first.subject, Some("ab12")), key);
    }

    /// An earlier version kept a file's notes under its path alone. They go
    /// to the Fonso they name, and a round on its way stays as it was built,
    /// to the byte, or the service would take it for another.
    #[test]
    fn notes_kept_by_path_alone_go_to_the_fonso_they_name() {
        let mut waiting = on_file("agent_1", "On its way");
        waiting.round_to_send(None, "send-1").unwrap();
        let round = serde_json::to_string(&waiting.round).unwrap();
        let old = BTreeMap::from([("notes/file:/p/plan.md", &waiting)]);
        let read = Drafts::decode(&serde_json::to_string(&old).unwrap()).unwrap();
        let key = read.notes_key_of(&waiting.subject, None);
        assert_eq!(read.notes.keys().collect::<Vec<_>>(), [&key]);
        assert_eq!(read.notes[&key], waiting);
        assert_eq!(
            serde_json::to_string(&read.notes[&key].round).unwrap(),
            round
        );
        let other = on_file("agent_2", "").subject;
        assert!(!read.notes.contains_key(&read.notes_key_of(&other, None)));
    }

    /// A room's posts on their way come back from the file as they were,
    /// beside the room's own draft, and never as a message draft or notes.
    #[test]
    fn a_rooms_posts_on_their_way_survive_the_file_beside_its_draft() {
        use crate::wire::rooms::{SavedState, post_params};
        let mut drafts = Drafts::default();
        drafts
            .messages
            .insert("rm_a".into(), words("Still writing"));
        let posts = vec![SavedPost {
            params: post_params("rm_a", "On its way", "send-1", 1_000, false),
            state: SavedState::Waiting,
            reason: Some("Agent Coordination can\u{2019}t be reached right now.".into()),
            unreachable: true,
            after: Some(7),
        }];
        assert!(drafts.set_posts("rm_a", posts.clone()));
        assert!(!drafts.set_posts("rm_a", posts.clone()), "nothing changed");
        let dir = std::env::temp_dir().join(format!("alfonso-posts-{}", std::process::id()));
        let file = dir.join(FILE);
        drafts.write(&file).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        let read = Drafts::decode(&text).unwrap();
        assert_eq!(read.posts["rm_a"], posts);
        assert_eq!(read.messages["rm_a"], words("Still writing"));
        assert_eq!(read.messages.len(), 1, "the posts read back as a draft");
        assert!(read.notes.is_empty(), "the posts read back as notes");
        let mut emptied = read;
        assert!(emptied.set_posts("rm_a", Vec::new()));
        assert!(emptied.posts.is_empty());
    }

    /// An Alfonso's messages on their way come back from the file as they
    /// were, files and uploads included, beside the Alfonso's own draft and
    /// a room's posts, and never as a message draft, posts or notes.
    #[test]
    fn an_alfonsos_messages_on_their_way_survive_the_file_beside_its_draft() {
        use crate::wire::outbox::{Outbox, SendState, Sent};
        let mut drafts = Drafts::default();
        drafts
            .messages
            .insert("agent_a".into(), words("Still writing"));
        drafts.posts.insert(
            "rm_a".into(),
            vec![SavedPost {
                params: crate::wire::rooms::post_params("rm_a", "Post", "send-1", 1, false),
                state: crate::wire::rooms::SavedState::Waiting,
                reason: None,
                unreachable: true,
                after: None,
            }],
        );
        let mut sent = Sent::for_test("On its way", SendState::Sending);
        sent.agent = "agent_a".into();
        sent.files = vec![crate::attachments::Staged {
            name: "shot.png".into(),
            mime: "image/png".into(),
            bytes: std::sync::Arc::from(vec![0_u8, 1, 2, 255]),
        }];
        let outbox = Outbox {
            sent: vec![sent],
            editing: Vec::new(),
        };
        let messages = outbox.kept().remove("agent_a").unwrap();
        assert!(drafts.set_sent("agent_a", messages.clone()));
        assert!(
            !drafts.set_sent("agent_a", messages.clone()),
            "nothing changed"
        );
        let dir = std::env::temp_dir().join(format!("alfonso-sent-{}", std::process::id()));
        let file = dir.join(FILE);
        drafts.write(&file).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        let raw: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(raw["sent/agent_a"]["sent"][0]["text"], "On its way");
        assert_eq!(raw["sent/agent_a"]["sent"][0]["state"], "sending");
        let read = Drafts::decode(&text).unwrap();
        assert_eq!(read.sent["agent_a"], messages);
        assert_eq!(read.messages["agent_a"], words("Still writing"));
        assert_eq!(read.messages.len(), 1, "the messages read back as a draft");
        assert_eq!(read.posts.len(), 1, "the messages read back as posts");
        assert!(read.notes.is_empty(), "the messages read back as notes");
        let mut emptied = read;
        assert!(emptied.set_sent("agent_a", Vec::new()));
        assert!(emptied.sent.is_empty());
    }

    /// The file before stays whole until the new one is: a second name for
    /// it still reads as it did, which it wouldn't had the write emptied the
    /// file first.
    #[test]
    fn a_save_never_empties_the_file_before_it() {
        let dir = std::env::temp_dir().join(format!("alfonso-whole-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (file, before) = (dir.join(FILE), dir.join("before.json"));
        let mut drafts = Drafts::default();
        drafts.set_text("agent_a", "First".into());
        drafts.write(&file).unwrap();
        std::fs::hard_link(&file, &before).unwrap();
        drafts.set_text("agent_a", "Second".into());
        drafts.write(&file).unwrap();
        let read = |path: &Path| {
            let text = std::fs::read_to_string(path).unwrap();
            Drafts::decode(&text).unwrap().messages["agent_a"].clone()
        };
        assert_eq!(read(&before), words("First"), "it was emptied in place");
        assert_eq!(read(&file), words("Second"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The previous writer used these three untagged entries in a sorted map.
    /// Keep its shape independent of the current writer so a change in the
    /// file's bytes is visible even when both the new reader and writer agree.
    #[derive(serde::Serialize)]
    #[serde(untagged)]
    enum ProductEntry {
        Text(String),
        Quoting { text: String, quotes: Vec<Quoted> },
        Notes(Box<Notes>),
    }

    #[test]
    fn product_drafts_round_trip_byte_for_byte() {
        use crate::wire::reviews::Kind;

        let subject = Subject::File {
            path: "/p/plan.md".into(),
            sha256: "a".repeat(64),
            agent: "agent_1".into(),
        };
        let mut notes = Notes::new(subject.clone());
        let id = notes.add(Kind::Comment, None);
        notes.edit(&id, Some("Review this passage.".into()), None);
        notes.round_to_send(None, "send-1").unwrap();
        let old = BTreeMap::from([
            (
                "agent_a".into(),
                ProductEntry::Text("Half a thought".into()),
            ),
            (
                ask_key("ask_a", "question"),
                ProductEntry::Text("What about…".into()),
            ),
            (
                notes_key(&subject, None),
                ProductEntry::Notes(Box::new(notes)),
            ),
            (
                "rm_a".into(),
                ProductEntry::Quoting {
                    text: "Why?\n".into(),
                    quotes: vec![Quoted {
                        before: "About this:".into(),
                        quote: "The build failed.".into(),
                    }],
                },
            ),
        ]);
        let original = serde_json::to_string_pretty(&old).unwrap();
        let read = Drafts::decode(&original).unwrap();
        let dir = std::env::temp_dir().join(format!("alfonso-drafts-{}", std::process::id()));
        let file = dir.join(FILE);
        read.write(&file).unwrap();
        let written = std::fs::read(file).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(written, original.into_bytes());
    }
}
