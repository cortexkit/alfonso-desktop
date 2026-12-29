//! What the reader shows and does with the notes on one document.

/// The control that sends notes and the state it keeps while a round is out.
pub mod sending;

use std::hash::{Hash as _, Hasher as _};
use std::ops::Range;

use crate::anchor::{self, Found, Unanchored};
use crate::history::Document;
use crate::model::Model;
use crate::panes::review_send;
use crate::phrases::capitalized;
use crate::wire::notes::Notes;
use crate::wire::reviews::{Detail, Draft, Kind, MarkState, Note, Passage, Subject};
use sha2::Digest as _;

/// What notes on this Markdown document would be about. A chat file
/// must have an agent to send to; an attachment uses the ask it came with.
pub fn subject(
    document: &Document,
    bytes: &[u8],
    agent_of_session: impl FnOnce(&str, &str) -> Option<String>,
) -> Option<Subject> {
    match document {
        Document::Attachment { ask, artifact, .. } => Some(artifact_subject(ask, artifact, bytes)),
        Document::File {
            path,
            from: Some((harness, session)),
            ..
        } => Some(Subject::File {
            path: path.clone(),
            sha256: format!("{:x}", sha2::Sha256::digest(bytes)),
            agent: agent_of_session(harness, session)?,
        }),
        _ => None,
    }
}

/// Notes on an exact stored version, whether or not the question still
/// lists that version among its files.
pub fn artifact_subject(ask: &str, artifact: &str, bytes: &[u8]) -> Subject {
    Subject::Artifact {
        artifact: artifact.to_owned(),
        ask: ask.to_owned(),
        sha256: format!("{:x}", sha2::Sha256::digest(bytes)),
    }
}

/// The name of the agent the notes go to, as the person knows it.
pub fn addressee(subject: &Subject, model: &Model) -> String {
    agent_of(subject, model)
        .and_then(|id| model.agent(&id).map(|agent| agent.name.clone()))
        .unwrap_or_else(|| "the Fonso".into())
}

/// The id of the agent the notes go to: the file's, the review's, or the
/// one that asked the question an attachment came with.
pub fn agent_of(subject: &Subject, model: &Model) -> Option<String> {
    match subject {
        Subject::File { agent, .. } | Subject::Review { agent, .. } => Some(agent.clone()),
        Subject::Artifact { ask, .. } => model
            .asks
            .iter()
            .find(|held| held.id == *ask)
            .map(|held| held.agent.clone()),
    }
}

/// Whether the current selection covers any of the Markdown source.
pub fn has_selection(selection: Option<Range<usize>>) -> bool {
    selection.is_some_and(|range| !range.is_empty())
}

/// The anchor and exact quotation for a nonempty selection in the Markdown source.
/// No selection is not an error and doesn't start a note.
pub fn passage(
    source: &str,
    selection: Option<Range<usize>>,
) -> Result<Option<Passage>, &'static str> {
    selection
        .filter(|range| !range.is_empty())
        .map(|range| {
            anchor::make(source, range).map_err(|error| match error {
                Unanchored::TooLong => {
                    "A note can quote up to 4,096 bytes of the document. Select less of it."
                }
                Unanchored::Range => "That selection can\u{2019}t be quoted. Select whole words.",
            })
        })
        .transpose()
}

/// A kind of note the person can start on a selected passage.
#[derive(Clone, Copy)]
pub struct Choice {
    /// The draft that the choice writes.
    pub kind: Kind,
    /// The words on the selection bar.
    pub label: &'static str,
    /// The letter shown on the bar and typed to pick the choice.
    pub key: &'static str,
}

/// The selection bar's buttons, in order.
pub const CHOICES: [Choice; 3] = [
    Choice {
        kind: Kind::Comment,
        label: "Comment",
        key: "C",
    },
    Choice {
        kind: Kind::Question,
        label: "Question",
        key: "Q",
    },
    Choice {
        kind: Kind::Change,
        label: "Suggest change",
        key: "S",
    },
];

/// The kind written by the whole-document comment control.
pub const WHOLE_KIND: Kind = Kind::Comment;

/// What a key in a document with notes does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    /// Sends the draft notes as a round, if the press passes the input gate.
    Send,
    /// Closes the open fields, keeping the draft and returning to the document.
    Keep,
    /// Writes a comment without a passage.
    Whole,
    /// Writes a note on the selected passage.
    Passage(Kind),
    /// Dismisses the selection bar and clears the selection.
    ClearSelection,
}

/// Picks an action from the key, platform command modifier and current focus
/// and selection. Unclaimed keys are left to the document reader or field.
pub fn key(
    key: &str,
    command: bool,
    alt: bool,
    modified: bool,
    writing: bool,
    bar: bool,
    selected: bool,
) -> Option<KeyAction> {
    if key == "enter" && command {
        return Some(KeyAction::Send);
    }
    if writing {
        return (key == "escape").then_some(KeyAction::Keep);
    }
    if key == "c" && alt && !command {
        return Some(KeyAction::Whole);
    }
    if modified {
        return None;
    }
    if key == "escape" && bar {
        return Some(KeyAction::ClearSelection);
    }
    CHOICES
        .iter()
        .find(|choice| {
            selected && key.as_bytes() == [choice.key.as_bytes()[0].to_ascii_lowercase()]
        })
        .map(|choice| KeyAction::Passage(choice.kind))
}

/// The placeholders and labels for a new or reopened draft.
pub struct Fields {
    /// The note field's placeholder.
    pub placeholder: &'static str,
    /// A suggested change shows a replacement field before the note field.
    pub replacement: Option<ReplacementFields>,
}

/// The labels used when a draft has two fields.
pub struct ReplacementFields {
    /// The first field's label, for the proposed new words.
    pub replacement: &'static str,
    /// The second field's label, for the optional reason.
    pub note: &'static str,
}

/// Words and fields for the kind of draft being edited.
pub fn fields(kind: Kind) -> Fields {
    Fields {
        placeholder: match kind {
            Kind::Comment => "Your comment",
            Kind::Question => "Ask about this passage",
            Kind::Change => "Why change it (optional)",
        },
        replacement: (kind == Kind::Change).then_some(ReplacementFields {
            replacement: "Replace with",
            note: "Note",
        }),
    }
}

/// The button that closes a draft's fields without removing it.
pub const KEEP_DRAFT: &str = "Keep draft";
/// The button that opens an existing draft's fields.
pub const EDIT_DRAFT: &str = "Edit";
/// The button that deletes a draft.
pub const REMOVE_DRAFT: &str = "Remove";

/// Space before the first card when the margin is beside the document.
pub const CARD_TOP: f32 = 14.;
/// Space between notes cards.
pub const CARD_GAP: f32 = 8.;
/// The card's top at its passage's line, or below the preceding card.
pub fn card_top(anchor: Option<f32>, next: f32) -> f32 {
    anchor.map_or(next, |top| (top - 4.).max(next))
}

/// The earliest place for the next card, using an estimate before layout.
pub fn next_card(top: f32, height: Option<f32>) -> f32 {
    top + height.unwrap_or(110.) + CARD_GAP
}

/// A note's kind as the reader names and colours it, including a word it
/// doesn't recognise on an already sent note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Flavor {
    /// A comment about a passage or the whole document.
    Comment,
    /// A question about a passage.
    Question,
    /// A proposed replacement for a passage.
    Change,
    /// Another kind, named as the agent's review gives it.
    Other(String),
}

impl Flavor {
    fn of_draft(kind: Kind) -> Self {
        match kind {
            Kind::Comment => Flavor::Comment,
            Kind::Question => Flavor::Question,
            Kind::Change => Flavor::Change,
        }
    }

    fn of_word(word: &str) -> Self {
        match word {
            "comment" => Flavor::Comment,
            "question" => Flavor::Question,
            "change" => Flavor::Change,
            other => Flavor::Other(other.replace('_', " ")),
        }
    }

    /// The name of the kind as shown on a card.
    pub fn label(&self) -> String {
        match self {
            Flavor::Comment => "Comment".into(),
            Flavor::Question => "Question".into(),
            Flavor::Change => "Suggested change".into(),
            Flavor::Other(word) => capitalized(word),
        }
    }
}

/// Whether a card shows a draft or a sent note.
#[derive(Clone, Debug, PartialEq)]
pub enum Standing {
    /// An unsent note.
    Draft {
        /// Its passage is no longer found in the document.
        outdated: bool,
        /// Its round is on its way now.
        sending: bool,
    },
    /// A note on a review already sent to the agent.
    Sent {
        /// The review containing the note.
        review: String,
        /// The sent note and its thread.
        note: Box<Note>,
        /// The state the person gave it that waits to be sent, if any.
        waiting: Option<MarkState>,
    },
}

/// One note as the margin shows it.
#[derive(Clone, Debug)]
pub struct Card {
    /// "d:" and a draft's client id, or "s:" and a sent note's id.
    pub id: String,
    /// The tag a card's highlight reports its place under.
    pub tag: u64,
    /// The kind of note as named and marked in the margin.
    pub flavor: Flavor,
    /// Where its passage is in the version shown, in the Markdown source.
    pub found: Option<Range<usize>>,
    /// The text it quotes; none for a note on the whole document.
    pub quote: Option<String>,
    /// What the person wrote in the note field.
    pub text: String,
    /// The proposed replacement, on a suggested change.
    pub replacement: Option<String>,
    /// Whether the card is a draft or a sent note.
    pub standing: Standing,
}

impl Card {
    /// The draft's client id, if the card isn't a sent note.
    pub fn client_id(&self) -> Option<&str> {
        self.id.strip_prefix("d:")
    }

    /// Whether to use a dashed underline for the unsent passage.
    pub fn is_draft(&self) -> bool {
        matches!(self.standing, Standing::Draft { .. })
    }

    /// The status line next to the note's kind.
    pub fn status(&self) -> String {
        match &self.standing {
            Standing::Draft { outdated, sending } => match (sending, outdated) {
                (true, _) => "Sending\u{2026}",
                (false, true) => "Draft \u{b7} its passage changed",
                (false, false) => "Draft",
            }
            .into(),
            Standing::Sent {
                waiting: Some(state),
                ..
            } => format!(
                "{} \u{b7} {}",
                review_send::state_word(*state),
                review_send::MARK_NOT_SENT
            ),
            Standing::Sent { note, .. } => match note.state.as_str() {
                "open" => "Sent \u{b7} open".into(),
                "done" => "Done".into(),
                "wont_fix" => "Won\u{2019}t fix".into(),
                other => capitalized(&other.replace('_', " ")),
            },
        }
    }

    /// Whether to offer the draft's Remove control. Edit is also offered
    /// when the draft's fields are not already open.
    pub fn draft_actions(&self) -> bool {
        matches!(self.standing, Standing::Draft { sending: false, .. })
    }

    /// A change not being edited shows a before and after instead of a quote.
    pub fn shown_quote(&self, editing: bool) -> Option<&str> {
        match (&self.quote, &self.flavor) {
            (Some(_), Flavor::Change) if !editing => None,
            (Some(quote), _) => Some(quote),
            (None, _) => Some("The whole document"),
        }
    }
}

/// The name above a reply in the thread on a sent note.
pub fn reply_author(agent: bool, addressee: &str) -> String {
    if agent {
        addressee.to_string()
    } else {
        "You".into()
    }
}

/// The context shown when replying to this note.
pub fn reply_quote(note: &Note) -> String {
    note.anchor
        .as_ref()
        .and_then(|anchor| anchor.exact.clone())
        .unwrap_or_else(|| note.text.clone())
}

/// The button that opens the reply field for a sent note.
pub const REPLY: &str = "Reply";

/// The state control for a sent note and the state it gives the note, to
/// wait with the person's other drafts until they send them.
pub fn sent_action(note: &Note) -> (&'static str, MarkState) {
    if note.state == "open" {
        ("Done", MarkState::Done)
    } else {
        ("Open again", MarkState::Open)
    }
}

/// The tag a card's highlight reports its place under.
fn tag_of(id: &str) -> u64 {
    let mut hasher = std::hash::DefaultHasher::new();
    id.hash(&mut hasher);
    hasher.finish()
}

/// The margin's cards, whole-document notes first, then passage order,
/// then notes whose passage isn't found. Drafts precede sent notes at a tie.
pub fn cards(
    subject: &Subject,
    source: &str,
    notes: Option<&Notes>,
    sending: bool,
    detail: Option<&Detail>,
) -> Vec<Card> {
    let sha256 = match subject {
        Subject::File { sha256, .. } | Subject::Artifact { sha256, .. } => sha256.as_str(),
        Subject::Review { .. } => "",
    };
    let mut cards = Vec::new();
    if let Some(notes) = notes {
        for draft in &notes.drafts {
            cards.push(draft_card(
                source,
                draft,
                sending && notes.in_flight(&draft.client_id),
            ));
        }
    }
    if let Some(detail) = detail {
        for note in &detail.notes {
            let same_version = detail
                .rounds
                .iter()
                .find(|round| round.number == note.round)
                .and_then(|round| round.version.as_deref())
                == Some(sha256);
            let anchor = note.anchor.as_ref();
            let quote = anchor.and_then(|anchor| anchor.exact.clone());
            let found = quote.as_deref().and_then(|exact| {
                match anchor::locate_quote(
                    exact,
                    anchor.and_then(|anchor| anchor.start_line),
                    same_version,
                    source,
                ) {
                    Found::At { range, .. } => Some(range),
                    Found::Outdated => None,
                }
            });
            let id = format!("s:{}", note.id);
            cards.push(Card {
                tag: tag_of(&id),
                id,
                flavor: Flavor::of_word(&note.kind),
                found,
                quote,
                text: note.text.clone(),
                replacement: note.replacement.clone(),
                standing: Standing::Sent {
                    review: detail.id.clone(),
                    note: Box::new(note.clone()),
                    waiting: notes
                        .and_then(|notes| notes.mark_on(&detail.id, &note.id))
                        .map(|mark| mark.state),
                },
            });
        }
    }
    cards.sort_by_key(|card| match (&card.quote, &card.found) {
        (None, _) => (0, 0),
        (Some(_), Some(range)) => (1, range.start),
        (Some(_), None) => (2, 0),
    });
    cards
}

fn draft_card(source: &str, draft: &Draft, sending: bool) -> Card {
    let found = draft.passage.as_ref().and_then(|passage| {
        // On the version it was written on, its offsets name it; else
        // it is found where that is certain.
        let at = passage.start.zip(passage.end).map(|(s, e)| s..e);
        match at {
            Some(range) if source.get(range.clone()) == Some(passage.exact.as_str()) => Some(range),
            _ => match anchor::locate(passage, source) {
                Found::At { range, .. } => Some(range),
                Found::Outdated => None,
            },
        }
    });
    let id = format!("d:{}", draft.client_id);
    Card {
        tag: tag_of(&id),
        flavor: Flavor::of_draft(draft.kind),
        quote: draft.passage.as_ref().map(|passage| passage.exact.clone()),
        standing: Standing::Draft {
            outdated: draft.passage.is_some() && found.is_none(),
            sending,
        },
        found,
        text: draft.text.clone(),
        replacement: draft.replacement.clone(),
        id,
    }
}
