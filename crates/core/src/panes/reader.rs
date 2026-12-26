//! What the reader beside an artifacts list shows for the row picked there,
//! without a window.
//!
//! An artifact is something an Alfonso made for the person to open: a
//! Markdown document, a file, a picture or a link. A review is the person's
//! notes on a file, an attachment or a code change, each note with its own
//! thread, made over one or more rounds; Prefrontal keeps a copy of the
//! version each round was made on when it can. The reader shows the picked
//! row's content under its title: Markdown, text and code as they are, a
//! picture, a PDF's pages, a link with a way to open it, or for a review the
//! document its notes are on and then the notes themselves.
//!
//! A front end draws these answers and keeps what needs its own framework:
//! elements, scrolling, the picture it decodes, the reads, and every control
//! that sends something on the person's behalf.

use crate::clock::Zone;
use std::collections::HashMap;

use crate::artifacts_list::textual;
use crate::panes::document::{self, Shape};
use crate::panes::review_send::{self, Bar};
use crate::sizes::size;
pub(crate) use crate::times::reply_time;
use crate::wire::artifacts::{Content, Kind, Review, Row, kind_of_path};
use crate::wire::notes::{Item, Last, Notes};
use crate::wire::reviews::{Anchor, ChangedFile, Detail, DiffFile, Document, Draft, Held, Note};
use crate::wire::reviews::{Snapshot, Version};

/// What the reader says while no row is picked, which happens only over an
/// empty list.
pub const NOTHING_PICKED: &str = "An artifact you pick opens here.";

/// The words and screen-reader label of the control that opens a link in
/// the person's browser.
pub const OPEN_LINK: &str = "Open in the browser";

/// The words and screen-reader label of the control that opens a PDF the
/// reader shows in the app's own document reader, which has Open in….
pub const OPEN_PDF: &str = "Open PDF";

/// The screen-reader label of the strip of a review's stored versions.
pub const VERSIONS_LABEL: &str = "File versions";

/// What is said where two versions compared turn out to be the same text.
pub const NOTHING_CHANGED: &str = "Nothing changed between these versions.";

/// How far one step of the reader's scrolling keys moves it, in points.
pub const SCROLL_STEP: f32 = 48.;

/// The note picked in each review the reader has shown, by review id. The
/// reader's keys act on the note picked.
#[derive(Default)]
pub struct NotePick {
    by_review: HashMap<String, String>,
}

impl NotePick {
    /// Picks note `note` of review `review`.
    pub fn pick(&mut self, review: &str, note: &str) {
        self.by_review.insert(review.to_string(), note.to_string());
    }
}

/// The version picked in each review's history, by review id: the stored
/// copy it is, and whether the reader shows what changed since it rather
/// than the version as it was. None picked is the newest.
#[derive(Default)]
pub struct VersionPick {
    by_review: HashMap<String, (String, bool)>,
}

impl VersionPick {
    /// Picks the version stored as `artifact` of review `review`, as it was
    /// or, with `changes`, as what changed since it.
    pub fn pick(&mut self, review: &str, artifact: &str, changes: bool) {
        self.by_review
            .insert(review.to_string(), (artifact.to_string(), changes));
    }
}

/// The versions of `detail` the reader offers, newest first: the stored
/// copies of a file or an attachment. A code change has none.
pub fn versions(detail: &Detail) -> Vec<Version> {
    if matches!(detail.document, Document::Diff { .. }) {
        Vec::new()
    } else {
        detail.versions()
    }
}

/// The version of `detail` picked, among `versions`, newest first, and
/// whether its changes since show.
pub fn picked_version<'a>(
    detail: &Detail,
    versions: &'a [Version],
    pick: &VersionPick,
) -> Option<(&'a Version, bool)> {
    let held = pick.by_review.get(&detail.id);
    match held.and_then(|(artifact, changes)| {
        versions
            .iter()
            .find(|v| v.artifact == *artifact)
            .map(|v| (v, *changes))
    }) {
        Some(found) => Some(found),
        None => versions.first().map(|v| (v, false)),
    }
}

/// The picked version when it is an older one than the newest copy, and
/// whether its changes since show.
fn older<'a>(
    detail: &Detail,
    versions: &'a [Version],
    pick: &VersionPick,
) -> Option<(&'a Version, bool)> {
    picked_version(detail, versions, pick).filter(|(v, _)| {
        versions
            .first()
            .is_some_and(|newest| newest.artifact != v.artifact)
    })
}

/// A version's label in the strip: "Now" for the newest copy when the
/// review's newest round has it, otherwise the rounds made on it.
pub fn version_label(version: &Version, newest: bool, detail: &Detail) -> String {
    let last = detail.rounds.last().map(|r| r.number);
    if newest && last.is_some_and(|last| version.rounds.contains(&last)) {
        return "Now".into();
    }
    let label = match version.rounds.as_slice() {
        [one] => format!("Round {one}"),
        [first, .., last] => format!("Rounds {first}\u{2013}{last}"),
        [] => "A version".into(),
    };
    if newest {
        format!("{label}, newest copy")
    } else {
        label
    }
}

/// The reader's title and the line under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    pub title: String,
    /// What the row is, in words: a review's notes, a link's site, or a
    /// file's type and size as the list says them.
    pub meta: String,
}

/// The title and the line under it for `row`.
pub fn head(row: &Row) -> Head {
    let meta = match (&row.artifact, &row.review) {
        (_, Some(review)) => format!("Review \u{b7} {}", review_detail(review)),
        // What the list says of it, in words rather than its media type: a
        // link names its site.
        (Some(_), None) if row.kind == Kind::Link => format!("Link \u{b7} {}", row.detail),
        (Some(_), None) => row.detail.clone(),
        (None, None) => String::new(),
    };
    Head {
        title: row.title.clone(),
        meta,
    }
}

/// A review's notes in a few words, for the line under its title.
pub fn review_detail(review: &Review) -> String {
    review_counts(review.open_notes, review.notes)
}

/// `open` notes of `notes` in a few words: "4 open", "done, 3 notes".
fn review_counts(open: u64, notes: u64) -> String {
    match (open, notes) {
        (0, 0) => "no notes".into(),
        (0, 1) => "done, 1 note".into(),
        (0, notes) => format!("done, {notes} notes"),
        (open, _) => format!("{open} open"),
    }
}

/// What the reader's body is for a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body<'a> {
    /// A review, drawn from [`review`] once it is read.
    Review(&'a Review),
    /// A link's address, with [`OPEN_LINK`] to open it.
    Link(String),
    /// A stored artifact's bytes, read when the reader shows them and shown
    /// as `kind`; `title` names a picture's type when its own type does not.
    Stored {
        artifact: &'a str,
        kind: Kind,
        title: &'a str,
    },
    /// Words alone.
    Say(&'static str),
}

/// The artifact the reader shows as a page for `row`, which Prefrontal seals
/// by that id (`page.bundle {artifact}`): a stored HTML file the row is
/// itself. A link, a review and any other kind of file is not opened as a
/// page.
pub fn page_artifact(row: &Row) -> Option<&str> {
    match (&row.artifact, &row.review) {
        (Some(record), None) if record.kind != "link" && row.kind == Kind::Page => {
            Some(&record.artifact_id)
        }
        _ => None,
    }
}

/// What the reader's body is for `row`.
pub fn body(row: &Row) -> Body<'_> {
    match (&row.artifact, &row.review) {
        (_, Some(review)) => Body::Review(review),
        (Some(record), None) if record.kind == "link" => {
            Body::Link(record.url.clone().unwrap_or_default())
        }
        (Some(record), None) => Body::Stored {
            artifact: &record.artifact_id,
            kind: row.kind,
            title: &record.title,
        },
        (None, None) => Body::Say("Nothing to show."),
    }
}

/// What the reader says while a stored file, or a page, is being read.
pub const READING: &str = "Reading\u{2026}";

/// How many rows either side of the one picked a reader reads its
/// pictures ahead, so stepping to one shows it at once. One each way: a
/// read ahead takes a decoder from the picture picked next, and a slower
/// computer has fewer of them.
pub const AHEAD: usize = 1;

/// A stored file a reader reads ahead of showing it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ahead {
    pub artifact: String,
    pub kind: Kind,
    pub title: String,
}

impl Ahead {
    /// `row`'s stored file, if it is one.
    pub fn of(row: &Row) -> Option<Self> {
        match body(row) {
            Body::Stored {
                artifact,
                kind,
                title,
            } => Some(Self {
                artifact: artifact.to_owned(),
                kind,
                title: title.to_owned(),
            }),
            _ => None,
        }
    }
}

/// What a reader reads ahead when `rows[at]` is picked: that row's stored
/// file first, then the pictures among the rows up to [`AHEAD`] either side
/// of it, nearest first, the row after before the row before.
pub fn ahead(rows: &[&Row], at: usize) -> Vec<Ahead> {
    let mut ahead: Vec<Ahead> = rows
        .get(at)
        .and_then(|row| Ahead::of(row))
        .into_iter()
        .collect();
    for by in 1..=AHEAD {
        let after = rows.get(at + by);
        let before = at.checked_sub(by).and_then(|at| rows.get(at));
        for row in after.into_iter().chain(before) {
            if let Some(picture) = Ahead::of(row).filter(|file| file.kind == Kind::Image) {
                ahead.push(picture);
            }
        }
    }
    ahead
}

/// A stored artifact's type and bytes once they are read, or what to say
/// until then or instead: that they are being read, why the read failed, or
/// that the file is larger than this app reads.
pub fn stored(content: Option<&Content>) -> Result<(&str, &[u8]), String> {
    match content {
        None | Some(Content::Reading) => Err(READING.into()),
        Some(Content::Failed { reason, .. }) => Err(reason.clone()),
        Some(Content::TooLarge {
            size: bytes, limit, ..
        }) => Err(format!(
            "This file is {}. This app shows files up to {}.",
            size(*bytes),
            size(*limit)
        )),
        Some(Content::Bytes { mime, bytes, .. }) => Ok((mime, bytes)),
    }
}

/// What pressing the picture in the Artifacts reader does: the control's
/// spoken label.
pub const OPEN_IMAGE: &str = "Open the image";
/// How a person reaches the picture and opens it without a pointer: the
/// control's spoken key hint.
pub const OPEN_IMAGE_KEYS: &str = if cfg!(target_os = "macos") {
    "Tab, then Return: Open the image"
} else {
    "Tab, then Enter: Open the image"
};

/// What a picture that can't be shown says in a small frame: spoken, as its
/// tooltip, and as a line under its icon where one fits.
pub const PICTURE_CANT_SHOW: &str = "Can\u{2019}t show this picture";

/// What a picture's frame says when its file can't be read as an image.
pub const PICTURE_UNREADABLE: &str =
    "This picture can\u{2019}t be shown: its file isn\u{2019}t an image this app can read.";
/// What a picture's frame says when the picture is too large even for a
/// scaled-down preview; Open in\u{2026} beside it opens it in another app.
pub const PICTURE_TOO_LARGE: &str =
    "This picture is too large to show here. Open in\u{2026} shows it full size.";
/// [`PICTURE_TOO_LARGE`] in the reader beside a list, which has no Open
/// in\u{2026} of its own: the picture opens in the document viewer first.
pub const PICTURE_TOO_LARGE_TO_OPEN: &str =
    "This picture is too large to show here. Open it, then Open in\u{2026}, to see it full size.";

/// How an artifact's bytes are drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shown<'a, F> {
    /// A picture of a type the front end can draw, as that front end names
    /// the type.
    Picture(F),
    /// A Markdown document, drawn as the app draws Markdown elsewhere.
    Markdown(&'a str),
    /// Code or a diff, in the mono face on a block of its own.
    Code(&'a str),
    /// Plain text, as it is.
    Text(&'a str),
    /// A PDF, whose pages the front end's shared PDF preview draws.
    Pdf,
    /// Why the bytes can't be shown: a picture of a type that can't be
    /// drawn, a video, a file of another type, or bytes that aren't text.
    Say(String),
}

/// How `bytes` of type `mime` show as `kind`. `title` is the file's name or
/// path: with `mime` it tells Markdown from other text, and it names a
/// picture's type when `mime` does not. `picture` says whether, and as what,
/// the front end can draw a picture of a media type.
pub fn content<'a, F>(
    kind: Kind,
    title: &str,
    mime: &str,
    bytes: &'a [u8],
    picture: impl Fn(&str) -> Option<F>,
) -> Shown<'a, F> {
    if kind == Kind::Image {
        let format = picture(mime).or_else(|| {
            let extension = title
                .rsplit_once('.')
                .map(|(_, e)| e.to_ascii_lowercase())
                .unwrap_or_default();
            picture(&format!(
                "image/{}",
                if extension == "jpg" {
                    "jpeg"
                } else {
                    &extension
                }
            ))
        });
        return match format {
            Some(format) => Shown::Picture(format),
            None => Shown::Say(format!(
                "This image\u{2019}s type, {mime}, can\u{2019}t be shown here."
            )),
        };
    }
    // The row's kind says PDF even where the read's own type is a generic
    // one, as a stored copy's often is.
    if kind == Kind::Pdf {
        return Shown::Pdf;
    }
    // Whether the text reads as Markdown is the document dialog's own rule,
    // which looks at the name and at the type the copy was stored with, so a
    // file takes the same form in both. `kind` alone can't tell: a review of
    // `README` or `page.mdx`, or of an attachment listed without a type, has
    // a kind that says nothing of its text. A page's source stays code.
    let markdown = kind == Kind::Markdown
        || (kind != Kind::Page && document::shape(title, Some(mime), bytes) == Shape::Markdown);
    if !markdown && !textual(kind, mime) {
        let what = match kind {
            Kind::Video => "a video".to_string(),
            _ => format!("of type {mime}"),
        };
        return Shown::Say(format!(
            "This file is {what}, {}, which can\u{2019}t be shown here yet.",
            size(bytes.len() as u64)
        ));
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Shown::Say("This file isn\u{2019}t text this app can read.".into());
    };
    if markdown {
        return Shown::Markdown(text);
    }
    match kind {
        // An HTML page's source is code, in the mono face, as the document
        // reader shows it under Source.
        Kind::Code | Kind::Diff | Kind::Page => Shown::Code(text),
        _ => Shown::Text(text),
    }
}

/// How tall a stored PDF's preview stands in a review, its toolbar
/// included: half the reader pane's measured height `pane`, within `least`
/// and `most`, so the notes under it stay in reach in a short pane and the
/// pages stay readable in a tall one. Until the pane has been measured, or
/// where its height is not a number, it takes `least`.
pub fn review_pdf_height(pane: Option<f32>, least: f32, most: f32) -> f32 {
    match pane {
        Some(height) if height.is_finite() => (height / 2.).max(least).min(most),
        _ => least,
    }
}

/// What a review shows above its notes.
#[derive(Clone, Debug, PartialEq)]
pub enum ReviewDocument {
    /// What changed from an older version, stored as `old`, to the newest
    /// copy, stored as `new`: both are read, then compared with
    /// [`compare`]. `path` is the reviewed file's, empty for an attachment.
    ChangesSince {
        old: String,
        new: String,
        path: String,
    },
    /// A stored copy, read when it shows, as [`Body::Stored`] is.
    Stored {
        artifact: String,
        kind: Kind,
        title: String,
    },
    /// A code change's files, from [`diff_files`]. `round` is the newest
    /// round, whose changes the newest notes are on and which are read.
    Diff {
        round: Option<u64>,
        files: Vec<DiffFile>,
        base: String,
        head: String,
    },
    /// Why there is no document to show.
    Say(String),
}

/// One chip of a review's version strip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionChip {
    /// Its words, which are also its screen-reader label.
    pub label: String,
    /// The version shown now.
    pub on: bool,
    /// The stored copy the chip picks.
    pub artifact: String,
}

/// One of the two switches under an older version: it as it was, or what
/// changed since it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModeChip {
    /// A name for the switch that stays the same, for a front end's keys.
    pub id: &'static str,
    /// Its words, which are also its screen-reader label.
    pub label: &'static str,
    pub on: bool,
    /// Picks what changed since, rather than the version as it was.
    pub changes: bool,
    /// The older version's stored copy.
    pub artifact: String,
}

/// The strip of a review's versions, newest first, and for an older one the
/// switch between it as it was and what changed since it. Labelled
/// [`VERSIONS_LABEL`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Strip {
    pub chips: Vec<VersionChip>,
    pub modes: Option<[ModeChip; 2]>,
}

/// How a note's state reads: its role, which a front end gives a colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteTone {
    /// Open: it waits on the agent or the person.
    Needs,
    /// Done.
    Ok,
    /// Won't fix, or a state this app does not know.
    Quiet,
}

/// What the person does with a note from the reader. Each waits on this
/// computer until the person sends their drafts together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteKey {
    /// Opens the reply field under the note.
    Reply,
    Done,
    /// Asks why it won't be fixed, then marks it so.
    WontFix,
    Reopen,
    /// Takes back the state waiting on the note.
    Undo,
}

impl NoteKey {
    /// Whether the action is offered on the note in its current state,
    /// with or without a state of the person's (`marked`) waiting on it.
    /// A note whose new state waits offers only Undo.
    pub fn applies(self, note: &Note, marked: bool) -> bool {
        match self {
            Self::Undo => marked,
            _ if marked => false,
            Self::Reply => true,
            Self::Done | Self::WontFix => note.state == "open",
            Self::Reopen => note.state != "open",
        }
    }
}

/// What the note dialog writes, and the words it shows while doing so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Writing {
    /// Why a note won't be fixed, which marks it so.
    WontFix,
}

impl Writing {
    /// The line under the field that names the dialog's keys: Return marks
    /// the note, which waits with the person's other drafts.
    pub const SEND_HINT: &str = "Mark won\u{2019}t fix";
    /// Adds a line to the note instead of marking it.
    pub const LINE_HINT: &str = "Add a line";

    /// The dialog's heading.
    pub fn title(self) -> &'static str {
        match self {
            Self::WontFix => "Mark the note won\u{2019}t fix",
        }
    }

    /// What the empty field asks for.
    pub fn placeholder(self) -> &'static str {
        match self {
            Self::WontFix => "Why won\u{2019}t it be fixed?",
        }
    }

    /// The button's label.
    pub fn button(self) -> &'static str {
        match self {
            Self::WontFix => "Mark won\u{2019}t fix",
        }
    }

    /// The reason `text` gives, with the space around it removed, or why it
    /// can't be used: Prefrontal needs a reason for a note that won't be
    /// fixed.
    pub fn reason(self, text: &str) -> Result<String, &'static str> {
        let text = text.trim();
        if text.is_empty() {
            Err("Say why it won\u{2019}t be fixed.")
        } else {
            Ok(text.to_owned())
        }
    }
}

/// One of a note's actions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteAction {
    /// A name for the action that stays the same, for a front end's keys.
    pub id: &'static str,
    /// Its words, which are also its screen-reader label.
    pub label: &'static str,
    pub does: NoteKey,
}

/// One reply in a note's thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplyLine {
    /// The reply's id: Prefrontal's, or the draft's own while it waits.
    pub id: String,
    /// Who wrote it: the agent's name, or "You".
    pub who: String,
    /// When: "14:05" today, "Yesterday 18:20", or "12 Nov 18:20".
    pub when: String,
    pub text: String,
    /// For a reply the person wrote that waits to be sent.
    pub draft: Option<DraftReply>,
}

/// A reply the person wrote that waits to be sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftReply {
    pub id: String,
    /// Edit and Delete are offered: its round isn't on its way.
    pub editable: bool,
    /// Why the last round was refused for it.
    pub refusal: Option<&'static str>,
}

/// A state the person gave a note that waits to be sent, which the card
/// shows in place of the note's own: "Done · not sent".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkLine {
    /// "Done", "Won't fix" or "Open".
    pub state: &'static str,
    /// Undo is offered: its round isn't on its way.
    pub undo: bool,
}

/// One note's card, in words.
#[derive(Clone, Debug, PartialEq)]
pub struct NoteCard {
    /// The note itself, for the actions on it.
    pub note: Note,
    /// The note the reader's keys act on.
    pub picked: bool,
    /// Its kind and where it points, and its round when the review has more
    /// than one: "Question · Lines 3–5 · Round 2".
    pub place: String,
    pub state: String,
    pub tone: NoteTone,
    /// The state the person gave it that waits to be sent.
    pub mark: Option<MarkLine>,
    /// The text it quotes.
    pub quote: Option<String>,
    /// What it says.
    pub text: Option<String>,
    /// A change's proposed text: "Suggests: …".
    pub suggests: Option<String>,
    /// Why it won't be fixed, for a note marked so.
    pub wont_fix: Option<String>,
    /// Its thread, then the person's replies that wait to be sent.
    pub replies: Vec<ReplyLine>,
    /// Why the last round was refused for the state waiting on it.
    pub refusal: Option<String>,
    pub actions: Vec<NoteAction>,
}

/// A new note the person wrote that waits to be sent, at the end of the
/// review's notes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftCard {
    /// The draft's client id.
    pub id: String,
    pub kind: crate::wire::reviews::Kind,
    /// Its kind and where it points: "Comment · Line 3".
    pub place: String,
    pub quote: Option<String>,
    pub text: Option<String>,
    /// A change's proposed text: "Suggests: …".
    pub suggests: Option<String>,
    /// Edit and Delete are offered: its round isn't on its way.
    pub editable: bool,
}

/// The person's drafts on a review's document, which the reader shows
/// with the review's notes until they are sent.
#[derive(Clone, Copy, Default)]
pub struct Pending<'a> {
    /// The drafts on the document the review is of.
    pub notes: Option<&'a Notes>,
    /// Their round is on its way.
    pub sending: bool,
    /// How the last round ended.
    pub last: Option<&'a Last>,
    /// The agent the review goes to, as the person knows it.
    pub addressee: &'a str,
}

/// A review as the reader shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct ReviewView {
    /// The review's id as its read gives it, which the picks are kept under.
    pub id: String,
    /// The line under the title, counting the notes that wait to be sent
    /// with those Prefrontal has: "Review · 4 open".
    pub meta: String,
    pub strip: Option<Strip>,
    /// For an older version picked, which version shows and how.
    pub older_version: Option<String>,
    /// A warning that the copy shown is older than the newest round's
    /// version, which has no copy.
    pub older_copy: Option<String>,
    pub document: ReviewDocument,
    /// The caption over the notes, which counts them.
    pub caption: String,
    pub notes: Vec<NoteCard>,
    /// The person's new notes that wait to be sent, after the review's own.
    pub drafts: Vec<DraftCard>,
    /// What stands in for the notes when there are none.
    pub empty: Option<&'static str>,
    /// Said under the notes when the latest read failed.
    pub failed: Option<&'static str>,
    /// The bar at the reader's foot that counts what waits and sends it.
    pub bar: Option<Bar>,
}

/// What the review of `row` shows from `held`, what is held of it, or until
/// its first read answers what to say instead, with the person's drafts on
/// it (`pending`). `now` tells today's replies in a note's thread from older
/// ones ([`note_card`]).
pub fn review(
    row: &Row,
    held: Option<&Held>,
    versions_pick: &VersionPick,
    note_pick: &NotePick,
    pending: Pending<'_>,
    now: i64,
    zone: Zone,
) -> Result<ReviewView, String> {
    let (detail, failed) = match held {
        Some(held) => (held.detail.as_ref(), held.failed.clone()),
        None => (None, None),
    };
    let Some(detail) = detail else {
        return Err(failed.unwrap_or_else(|| "Reading the review\u{2026}".into()));
    };
    let copy = detail
        .snapshot()
        .map(|(artifact, _, round)| (artifact.to_string(), round));
    // A file or attachment with more than one stored version has a history;
    // an older version shows as it was, or as what changed since it.
    let versions = versions(detail);
    let older = older(detail, &versions, versions_pick).map(|(v, changes)| (v.clone(), changes));
    let strip = (versions.len() > 1).then(|| strip(detail, &versions, older.as_ref()));
    let document = match (&detail.document, &copy, &older) {
        (Document::File { path }, _, Some((version, true))) => ReviewDocument::ChangesSince {
            old: version.artifact.clone(),
            new: versions[0].artifact.clone(),
            path: path.clone(),
        },
        (Document::Artifact { .. }, _, Some((version, true))) => ReviewDocument::ChangesSince {
            old: version.artifact.clone(),
            new: versions[0].artifact.clone(),
            path: String::new(),
        },
        (Document::File { path }, _, Some((version, false))) => ReviewDocument::Stored {
            artifact: version.artifact.clone(),
            kind: kind_of_path(path),
            title: path.clone(),
        },
        (Document::Artifact { .. }, _, Some((version, false))) => ReviewDocument::Stored {
            artifact: version.artifact.clone(),
            kind: row.kind,
            title: row.title.clone(),
        },
        _ => match (&detail.document, &copy) {
            (
                Document::Diff {
                    files, base, head, ..
                },
                _,
            ) => ReviewDocument::Diff {
                // The changes as of the newest round, which the newest notes are on.
                round: detail.rounds.last().map(|r| r.number),
                files: files.clone(),
                base: base.clone(),
                head: head.clone(),
            },
            (Document::File { path }, Some((artifact, _))) => ReviewDocument::Stored {
                artifact: artifact.clone(),
                kind: kind_of_path(path),
                title: path.clone(),
            },
            // An attachment's round keeps the attachment itself as its copy.
            (Document::Artifact { .. }, Some((artifact, _))) => ReviewDocument::Stored {
                artifact: artifact.clone(),
                kind: row.kind,
                title: row.title.clone(),
            },
            (Document::Other(kind), _) => ReviewDocument::Say(format!(
                "A review of a {kind}, which this app can\u{2019}t show."
            )),
            (_, None) => ReviewDocument::Say(no_copy(detail)),
        },
    };
    // An older version as it was shows the notes made on it.
    let shown = shown_notes(detail, versions_pick);
    let older_version = older.as_ref().map(|(version, changes)| {
        let label = version_label(version, false, detail);
        if *changes {
            format!("What changed from {label}\u{2019}s version to the newest copy.")
        } else {
            format!("{label}\u{2019}s version, as it was, with the notes made on it.")
        }
    });
    let older_copy = older_copy(detail).filter(|_| older_version.is_none());
    let picked = picked_note(detail, versions_pick, note_pick).map(|note| note.id);
    let rounds = detail.rounds.len();
    // The person's drafts on this review: replies and marks only on the
    // review they were written on, and new notes, which go to it with them.
    let notes_held = pending.notes;
    let refused = notes_held.and_then(|notes| notes.refused(&detail.id));
    let drafts: Vec<DraftCard> = notes_held
        .map(|notes| {
            notes
                .drafts
                .iter()
                .map(|draft| draft_card(draft, !notes.in_flight(&draft.client_id)))
                .collect()
        })
        .unwrap_or_default();
    let thread = Thread {
        review: &detail.id,
        notes: notes_held,
        refused,
        addressee: pending.addressee,
        now,
        zone,
    };
    let open = shown.iter().filter(|n| n.state == "open").count() + drafts.len();
    let total = shown.len() + drafts.len();
    let open_all = detail.notes.iter().filter(|n| n.state == "open").count() + drafts.len();
    let notes: Vec<NoteCard> = shown
        .iter()
        .map(|note| {
            note_card(
                note,
                picked.as_deref() == Some(note.id.as_str()),
                rounds > 1,
                &thread,
            )
        })
        .collect();
    Ok(ReviewView {
        id: detail.id.clone(),
        meta: format!(
            "Review \u{b7} {}",
            review_counts(open_all as u64, (detail.notes.len() + drafts.len()) as u64)
        ),
        strip,
        older_version,
        older_copy,
        document,
        caption: format!("Notes \u{b7} {open} open of {total}"),
        empty: (notes.is_empty() && drafts.is_empty()).then_some("No notes."),
        notes,
        drafts,
        failed: failed.map(|_| "Showing the review as last read. The latest read failed."),
        bar: review_send::bar(
            notes_held,
            &detail.id,
            pending.sending,
            pending.last,
            pending.addressee,
            zone,
        ),
    })
}

/// What a note's card needs of the person's drafts: its review, what waits,
/// which one the last round was refused for, and how to say who wrote a
/// reply and when.
struct Thread<'a> {
    review: &'a str,
    notes: Option<&'a Notes>,
    refused: Option<&'a Item>,
    addressee: &'a str,
    now: i64,
    zone: Zone,
}

/// A new note that waits to be sent, as its card says it.
fn draft_card(draft: &Draft, editable: bool) -> DraftCard {
    let anchor = draft.passage.as_ref().map(|passage| Anchor {
        exact: Some(passage.exact.clone()),
        start_line: Some(passage.start_line),
        end_line: Some(passage.end_line),
    });
    DraftCard {
        id: draft.client_id.clone(),
        kind: draft.kind,
        place: format!(
            "{} \u{b7} {}",
            kind_word(draft.kind.word()),
            lines(anchor.as_ref())
        ),
        quote: draft.passage.as_ref().map(|passage| passage.exact.clone()),
        text: (!draft.text.trim().is_empty()).then(|| draft.text.clone()),
        suggests: draft
            .replacement
            .as_ref()
            .filter(|replacement| {
                draft
                    .passage
                    .as_ref()
                    .is_none_or(|passage| passage.exact != **replacement)
            })
            .map(|replacement| format!("Suggests: {replacement}")),
        editable,
    }
}

/// A note's kind as its card names it; a kind this app doesn't know shows
/// as Prefrontal names it.
fn kind_word(kind: &str) -> String {
    match kind {
        "comment" => "Comment".to_string(),
        "question" => "Question".to_string(),
        "change" => "Change".to_string(),
        other => other.replace('_', " "),
    }
}

/// The strip of a review's versions, newest first, and for an older one the
/// switch between it as it was and what changed since it.
fn strip(detail: &Detail, versions: &[Version], older: Option<&(Version, bool)>) -> Strip {
    let picked = older.map_or(versions[0].artifact.as_str(), |(v, _)| v.artifact.as_str());
    let chips = versions
        .iter()
        .enumerate()
        .map(|(index, version)| VersionChip {
            label: version_label(version, index == 0, detail),
            on: version.artifact == picked,
            artifact: version.artifact.clone(),
        })
        .collect();
    let modes = older.map(|(version, changes)| {
        let mode = |id, label, on, changes| ModeChip {
            id,
            label,
            on,
            changes,
            artifact: version.artifact.clone(),
        };
        [
            mode("as-it-was", "As it was", !changes, false),
            mode("changes-since", "Changes since", *changes, true),
        ]
    });
    Strip { chips, modes }
}

/// The texts of an older version and the newest copy, from what is held of
/// each, once both are read and are text; otherwise what to say instead.
pub fn compare(
    old: Option<&Content>,
    new: Option<&Content>,
) -> Result<(String, String), &'static str> {
    let text = |content: Option<&Content>| match content {
        Some(Content::Bytes { bytes, .. }) => Some(
            std::str::from_utf8(bytes)
                .map(str::to_string)
                .map_err(|_| ()),
        ),
        Some(Content::Failed { .. } | Content::TooLarge { .. }) => Some(Err(())),
        None | Some(Content::Reading) => None,
    };
    match (text(old), text(new)) {
        (Some(Ok(old)), Some(Ok(new))) => Ok((old, new)),
        (Some(Err(())), _) | (_, Some(Err(()))) => {
            Err("These versions can\u{2019}t be compared as text.")
        }
        _ => Err("Reading both versions\u{2026}"),
    }
}

/// What changed between two versions of a reviewed file or attachment, as
/// unified-diff hunks each starting with its `@@` line; empty when the texts
/// are the same. Prefrontal stores a copy of a round's version when it can,
/// and never compares rounds, so the app compares two stored copies itself,
/// line by line, with three lines of context around each change.
pub fn changes(old: &str, new: &str) -> String {
    similar::TextDiff::from_lines(old, new)
        .unified_diff()
        .context_radius(3)
        .to_string()
}

/// What to say when the copy shown is from an older round: notes from later
/// rounds may point into a version that is not shown.
pub fn older_copy(detail: &Detail) -> Option<String> {
    if matches!(detail.document, Document::Diff { .. }) {
        return None;
    }
    let (_, _, round) = detail.snapshot()?;
    let latest = detail.rounds.last()?.number;
    (round < latest).then(|| {
        format!(
            "This is round {round}\u{2019}s version. {} Notes from later rounds may point at text that differs.",
            no_copy(detail)
        )
    })
}

/// Why Prefrontal kept no copy of the newest round's version.
pub fn no_copy(detail: &Detail) -> String {
    let reason = detail.rounds.last().map(|round| round.snapshot.clone());
    match reason {
        Some(Snapshot::TooLarge(bytes)) => format!(
            concat!(
                "This version is {}, too large for ",
                crate::module_name!(PREFRONTAL),
                " to keep a copy."
            ),
            size(bytes)
        ),
        Some(Snapshot::Unavailable(reason)) => match reason.as_str() {
            "file_unreadable" => concat!(
                crate::module_name!(PREFRONTAL),
                " couldn\u{2019}t read this version of the file, so it kept no copy."
            )
            .into(),
            "remote_computer" => concat!(
                "The file is on another computer, so ",
                crate::module_name!(PREFRONTAL),
                " kept no copy here."
            )
            .into(),
            "version_mismatch" => concat!(
                "The file changed before ",
                crate::module_name!(PREFRONTAL),
                " could copy this version."
            )
            .into(),
            "not_captured" => concat!(
                "This review is older than ",
                crate::module_name!(PREFRONTAL),
                "\u{2019}s copies of reviewed files."
            )
            .into(),
            other => format!(
                concat!(
                    crate::module_name!(PREFRONTAL),
                    " kept no copy of this version ({})."
                ),
                other.replace('_', " ")
            ),
        },
        _ => concat!(
            crate::module_name!(PREFRONTAL),
            " kept no copy of this version."
        )
        .into(),
    }
}

/// A code change's files as the reader shows them.
#[derive(Clone, Debug, PartialEq)]
pub struct DiffView {
    /// "Changes from 1a2b3c4d to 5e6f7a8b": the commits, shortened.
    pub heading: String,
    /// The line under the heading: why the last read of the changes failed,
    /// also while only those of an older round show, or that they are being
    /// read. None once they are read.
    pub reading: Option<String>,
    /// Each file it touches, the least confident first so the files to read
    /// most closely lead. Until the changes are read, the files the review
    /// names, with no status and no lines.
    pub files: Vec<ChangedFile>,
    pub more: Option<MoreFiles>,
}

/// The control that reads a code change's next page of files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoreFiles {
    /// "Show 12 more files".
    pub title: String,
    pub label: &'static str,
}

/// A code change: each file it touches, the least confident first, with the
/// agent's confidence and reason, then its changes once Prefrontal's
/// `review.diff` has them. `files`, `base` and `head` are the review's own,
/// `round` its newest round, and `held` what is held of the review.
pub fn diff_files(
    files: &[DiffFile],
    base: &str,
    head: &str,
    round: Option<u64>,
    held: Option<&Held>,
) -> DiffView {
    let short = |commit: &str| commit.chars().take(8).collect::<String>();
    let rank = |confidence: &str| match confidence {
        "low" => 0,
        "medium" => 1,
        _ => 2,
    };
    let changes = held.and_then(|h| h.changes.as_ref());
    // The changes as read, or until then the files the review names.
    let mut shown: Vec<ChangedFile> = match changes {
        Some(changes) => changes.files.clone(),
        None => files
            .iter()
            .map(|file| ChangedFile {
                path: file.path.clone(),
                old_path: None,
                status: String::new(),
                confidence: file.confidence.clone(),
                reason: file.reason.clone(),
                hunks: String::new(),
            })
            .collect(),
    };
    shown.sort_by_key(|file| rank(&file.confidence));
    let more = changes.and_then(|c| {
        c.next
            .as_ref()
            .map(|_| c.total.saturating_sub(c.files.len()))
    });
    let failed = held.and_then(|h| h.changes_missing(round));
    let reading = failed.map(str::to_owned).or_else(|| {
        changes
            .is_none()
            .then(|| "Reading the changes\u{2026}".to_string())
    });
    DiffView {
        heading: format!("Changes from {} to {}", short(base), short(head)),
        reading,
        files: shown,
        more: more.filter(|n| *n > 0).map(|n| MoreFiles {
            title: format!("Show {n} more files"),
            label: "Show more files",
        }),
    }
}

/// The notes the reader shows: while an older version shows as it was, those
/// made on it; otherwise all of them.
pub fn shown_notes(detail: &Detail, pick: &VersionPick) -> Vec<Note> {
    let versions = versions(detail);
    match picked_version(detail, &versions, pick) {
        Some((version, false))
            if versions
                .first()
                .is_some_and(|newest| newest.artifact != version.artifact) =>
        {
            detail.notes_on(version).into_iter().cloned().collect()
        }
        _ => detail.notes.clone(),
    }
}

/// The note the reader's keys act on, among those shown: the one picked
/// while it is shown, else the first open one, else the first.
pub fn picked_note(detail: &Detail, versions: &VersionPick, notes: &NotePick) -> Option<Note> {
    let shown = shown_notes(detail, versions);
    let id = notes.by_review.get(&detail.id);
    id.and_then(|id| shown.iter().find(|n| n.id == *id))
        .or_else(|| shown.iter().find(|n| n.state == "open"))
        .or_else(|| shown.first())
        .cloned()
}

/// Where a note points, in words.
pub fn lines(anchor: Option<&Anchor>) -> String {
    match anchor.map(|a| (a.start_line, a.end_line)) {
        Some((Some(start), Some(end))) if end > start => format!("Lines {start}\u{2013}{end}"),
        Some((Some(line), _)) => format!("Line {line}"),
        Some(_) => "Part of the document".into(),
        None => "Whole document".into(),
    }
}

/// One note's card: what kind it is and where it points, the text it
/// quotes, what it says, its thread, and the person's actions on it, with
/// the person's drafts on it from `thread`: a state waiting in place of the
/// note's own, and replies waiting at the end of its thread.
/// `show_round` is whether the review has more than one round. A reply in
/// the thread says when it was written, with its day when that isn't
/// today: a review can stay open for days, and its thread has no day lines.
fn note_card(note: &Note, picked: bool, show_round: bool, thread: &Thread<'_>) -> NoteCard {
    let (state, tone) = match note.state.as_str() {
        "open" => ("Open", NoteTone::Needs),
        "done" => ("Done", NoteTone::Ok),
        "wont_fix" => ("Won\u{2019}t fix", NoteTone::Quiet),
        _ => ("", NoteTone::Quiet),
    };
    // A state this app does not know shows as Prefrontal names it.
    let state = if state.is_empty() {
        note.state.replace('_', " ")
    } else {
        state.to_string()
    };
    let mut place = vec![kind_word(&note.kind), lines(note.anchor.as_ref())];
    if show_round {
        place.push(format!("Round {}", note.round));
    }
    let notes = thread.notes;
    let mark = notes.and_then(|notes| {
        let mark = notes.mark_on(thread.review, &note.id)?;
        Some(MarkLine {
            state: review_send::state_word(mark.state),
            undo: !notes.mark_in_flight(thread.review, &note.id),
        })
    });
    let action = |id, label, does| NoteAction { id, label, does };
    let offered = [
        action("reply", "Reply", NoteKey::Reply),
        action("done", "Done", NoteKey::Done),
        action("wont-fix", "Won\u{2019}t fix", NoteKey::WontFix),
        action("reopen", "Reopen", NoteKey::Reopen),
    ];
    let actions = offered
        .into_iter()
        .filter(|action| action.does.applies(note, mark.is_some()))
        .collect();
    let who = |agent: bool| {
        if agent {
            thread.addressee.to_string()
        } else {
            review_send::YOU.to_string()
        }
    };
    let mut replies: Vec<ReplyLine> = note
        .replies
        .iter()
        .map(|reply| ReplyLine {
            id: reply.id.clone(),
            who: who(reply.agent),
            when: reply_time(reply.at, thread.now, thread.zone),
            text: reply.text.clone(),
            draft: None,
        })
        .collect();
    if let Some(notes) = notes {
        replies.extend(notes.replies_on(thread.review, &note.id).map(|reply| {
            ReplyLine {
                id: reply.id.clone(),
                who: who(false),
                when: reply_time(reply.at, thread.now, thread.zone),
                text: reply.text.clone(),
                draft: Some(DraftReply {
                    id: reply.id.clone(),
                    editable: !notes.reply_in_flight(&reply.id),
                    refusal: thread
                        .refused
                        .filter(|item| **item == Item::Removed(reply.id.clone()))
                        .map(review_send::refusal_line),
                }),
            }
        }));
    }
    let refusal = thread
        .refused
        .filter(|item| **item == Item::Mark(note.id.clone()) && mark.is_some())
        .map(|item| review_send::refusal_line(item).to_string());
    NoteCard {
        picked,
        place: place.join(" \u{b7} "),
        state,
        tone,
        mark,
        quote: note.anchor.as_ref().and_then(|a| a.exact.clone()),
        text: (!note.text.is_empty()).then(|| note.text.clone()),
        suggests: note
            .replacement
            .as_ref()
            .map(|replacement| format!("Suggests: {replacement}")),
        wont_fix: note
            .reason
            .as_ref()
            .filter(|_| note.state == "wont_fix")
            .map(|reason| format!("Won\u{2019}t fix: {reason}")),
        replies,
        refusal,
        actions,
        note: note.clone(),
    }
}

/// What one of the reader's keys does.
#[derive(Clone, Debug, PartialEq)]
pub enum ReaderKey {
    /// Not one of the reader's keys here; it goes on to the window's.
    Passed,
    /// Taken, and changes nothing, as `c` on the newest version.
    Took,
    /// Picks a version, as [`VersionPick::pick`] takes it.
    PickVersion { artifact: String, changes: bool },
    /// Picks the note with this id.
    PickNote(String),
    /// Acts on the note reached.
    Act(Box<Note>, NoteKey),
}

/// What the reader's key `key` does to review `detail`: `n` and `p` move
/// between its notes; on the note reached, `enter` opens the reply field,
/// `d` marks an open note done, `f` says why an open note won't be fixed,
/// `o` opens a closed note again, and `u` takes back the state waiting on
/// it. Each of these waits with the person's other drafts until they send
/// them. Where the review has a history, `v` steps to the next older
/// version, round to the newest again, and `c` switches an older version
/// between as it was and what changed since.
pub fn reader_key(
    key: &str,
    detail: &Detail,
    versions_pick: &VersionPick,
    note_pick: &NotePick,
) -> ReaderKey {
    let versions = versions(detail);
    if versions.len() > 1 && matches!(key, "v" | "c") {
        let (version, changes) = picked_version(detail, &versions, versions_pick)
            .map(|(v, c)| (v.artifact.clone(), c))
            .unwrap_or_default();
        let at = versions
            .iter()
            .position(|v| v.artifact == version)
            .unwrap_or(0);
        return match key {
            "v" => ReaderKey::PickVersion {
                artifact: versions[(at + 1) % versions.len()].artifact.clone(),
                changes: false,
            },
            _ if at > 0 => ReaderKey::PickVersion {
                artifact: version,
                changes: !changes,
            },
            _ => ReaderKey::Took,
        };
    }
    let Some(current) = picked_note(detail, versions_pick, note_pick) else {
        return ReaderKey::Passed;
    };
    match key {
        "n" | "p" => {
            let notes = shown_notes(detail, versions_pick);
            let at = notes.iter().position(|n| n.id == current.id).unwrap_or(0);
            let next = if key == "n" {
                (at + 1).min(notes.len() - 1)
            } else {
                at.saturating_sub(1)
            };
            ReaderKey::PickNote(notes[next].id.clone())
        }
        "enter" => ReaderKey::Act(Box::new(current), NoteKey::Reply),
        "d" => ReaderKey::Act(Box::new(current), NoteKey::Done),
        "f" => ReaderKey::Act(Box::new(current), NoteKey::WontFix),
        "o" => ReaderKey::Act(Box::new(current), NoteKey::Reopen),
        "u" => ReaderKey::Act(Box::new(current), NoteKey::Undo),
        _ => ReaderKey::Passed,
    }
}

/// Applies what a key picks to the picks of review `review`. Returns whether
/// it was one of the reader's keys.
pub fn apply_key(
    review: &str,
    does: &ReaderKey,
    versions: &mut VersionPick,
    notes: &mut NotePick,
) -> bool {
    match does {
        ReaderKey::Passed => return false,
        ReaderKey::PickVersion { artifact, changes } => versions.pick(review, artifact, *changes),
        ReaderKey::PickNote(note) => notes.pick(review, note),
        ReaderKey::Took | ReaderKey::Act(..) => {}
    }
    true
}

/// Moves the reader `by` steps of [`SCROLL_STEP`], or to an end for
/// `isize::MIN` and `isize::MAX`, from `offset` points down its `max`.
pub fn scroll(by: isize, offset: f32, max: f32) -> f32 {
    match by {
        isize::MIN => 0.,
        isize::MAX => max,
        by => (offset + SCROLL_STEP * by as f32).clamp(0., max),
    }
}

#[cfg(test)]
mod drafts_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::reviews::tests::detail_of;

    fn review_get() -> serde_json::Value {
        serde_json::from_str(include_str!(
            "../../../../fixtures/review-snapshots-v1/review-get.json"
        ))
        .unwrap()
    }

    #[test]
    fn a_reviews_notes_are_counted_in_words() {
        assert_eq!(review_counts(0, 0), "no notes");
        assert_eq!(review_counts(0, 1), "done, 1 note");
        assert_eq!(review_counts(0, 2), "done, 2 notes");
        assert_eq!(review_counts(1, 2), "1 open");
    }

    /// A row of a stored file `id` of `kind`, or of a link.
    fn listed(id: &str, kind: Kind) -> Row {
        let link = id.starts_with("link");
        let record: crate::wire::artifacts::Record = serde_json::from_value(serde_json::json!({
            "artifact_id": id, "title": format!("{id}.png"), "mime": "image/png",
            "kind": if link { "link" } else { "file" }, "created_at": 0,
        }))
        .unwrap();
        Row {
            id: id.into(),
            title: id.into(),
            kind,
            detail: String::new(),
            at: 0,
            artifact: Some(record),
            review: None,
            owner: None,
        }
    }

    /// The row picked is read first, whatever it is; then the pictures one
    /// row either side, the next before the previous; never a link, a
    /// document or anything further away.
    #[test]
    fn the_reader_reads_ahead_the_row_picked_then_the_pictures_beside_it() {
        let rows = [
            listed("far", Kind::Image),
            listed("before2", Kind::Image),
            listed("before1", Kind::Markdown),
            listed("picked", Kind::Markdown),
            listed("after1", Kind::Image),
            listed("link", Kind::Image),
            listed("after3", Kind::Image),
        ];
        let rows: Vec<&Row> = rows.iter().collect();
        let ids = |at| -> Vec<String> {
            ahead(&rows, at)
                .into_iter()
                .map(|file| file.artifact)
                .collect()
        };
        assert_eq!(ids(3), ["picked", "after1"]);
        assert_eq!(ids(0), ["far", "before2"]);
        assert_eq!(ids(6), ["after3"], "two rows away is not read ahead");
        assert_eq!(ids(5), ["after3", "after1"], "a link has nothing to read");
    }

    fn held_note(id: &str, state: &str) -> Note {
        Note {
            id: id.into(),
            kind: "question".into(),
            round: 1,
            anchor: None,
            text: "Why?".into(),
            replacement: None,
            state: state.into(),
            reason: None,
            replies: Vec::new(),
        }
    }

    /// A note's thread has no line naming each day, and a review can stay
    /// open for days, so a reply from another day says its day, and one
    /// from the day before says "Yesterday". The agent's replies name it.
    #[test]
    fn a_reply_from_another_day_says_its_day_and_a_reply_today_its_time() {
        let utc = |y, m, d, h| {
            chrono::NaiveDate::from_ymd_opt(y, m, d)
                .unwrap()
                .and_hms_opt(h, 29, 0)
                .unwrap()
                .and_utc()
                .timestamp_millis()
        };
        let reply = |agent, at| crate::wire::reviews::Reply {
            id: format!("r{at}"),
            agent,
            text: "Done.".into(),
            at,
        };
        let mut note = held_note("n1", "open");
        note.replies = vec![
            reply(true, utc(2025, 11, 12, 18)),
            reply(false, utc(2026, 11, 13, 20)),
            reply(true, utc(2026, 12, 3, 18)),
            reply(true, utc(2026, 12, 4, 9)),
        ];
        let thread = Thread {
            review: "rv_garden",
            notes: None,
            refused: None,
            addressee: "Alma",
            now: utc(2026, 12, 4, 17),
            zone: crate::clock::Zone::Utc,
        };
        let card = note_card(&note, false, false, &thread);
        assert_eq!(
            card.replies
                .iter()
                .map(|reply| (reply.who.as_str(), reply.when.as_str()))
                .collect::<Vec<_>>(),
            [
                ("Alma", "12 Nov 2025 18:29"),
                ("You", "13 Nov 20:29"),
                ("Alma", "Yesterday 18:29"),
                ("Alma", "09:29"),
            ]
        );
    }

    #[test]
    fn an_html_file_is_read_as_a_page_and_its_source_as_code() {
        let sample: serde_json::Value =
            serde_json::from_str(fixture!("artifacts-list-v1/list-default.json")).unwrap();
        let items = &sample["reply"]["result"]["items"];
        let record: crate::wire::artifacts::Record =
            serde_json::from_value(items[0].clone()).unwrap();
        let rows = crate::wire::artifacts::rows(vec![record.clone()], Vec::new(), &[]);
        assert_eq!(page_artifact(&rows[0]), Some("art_00000000000000a3"));
        // A link to a page is still a link, and a markdown file no page.
        let mut link = record.clone();
        link.kind = "link".into();
        link.url = Some("https://example.org/page.html".into());
        let rows = crate::wire::artifacts::rows(vec![link], Vec::new(), &[]);
        assert_eq!(page_artifact(&rows[0]), None);
        let mut notes = record;
        notes.mime = "text/markdown".into();
        notes.title = "notes.md".into();
        let rows = crate::wire::artifacts::rows(vec![notes], Vec::new(), &[]);
        assert_eq!(page_artifact(&rows[0]), None);

        let html = b"<!doctype html><h1>Plan</h1>";
        assert_eq!(
            content(Kind::Page, "report.html", "text/html", html, |_| None::<()>),
            Shown::Code("<!doctype html><h1>Plan</h1>")
        );
        // A page stored with no text type is still its source, as long as
        // its bytes are text.
        assert_eq!(
            content(
                Kind::Page,
                "mock.html",
                "application/octet-stream",
                html,
                |_| None::<()>
            ),
            Shown::Code("<!doctype html><h1>Plan</h1>")
        );
        assert!(matches!(
            content(
                Kind::Page,
                "mock.html",
                "application/octet-stream",
                &[0xff, 0xfe, 0x00],
                |_| None::<()>
            ),
            Shown::Say(_)
        ));
        assert_eq!(stored(None), Err(READING.to_string()));
    }

    /// What the reader draws of `text`, stored as `mime`, for the review
    /// `row` lists of `document`.
    fn review_draws<'a>(row: &Row, document: Document, mime: &str, text: &'a str) -> Shown<'a, ()> {
        let mut detail = detail_of(&review_get()["reply"]);
        detail.document = document;
        let mut held = crate::wire::reviews::Reviews::default();
        held.apply_read("rv".into(), Ok((detail, Vec::new())));
        let view = review(
            row,
            held.by_id.get("rv"),
            &VersionPick::default(),
            &NotePick::default(),
            Pending::default(),
            0,
            crate::clock::Zone::Utc,
        )
        .unwrap();
        let ReviewDocument::Stored { kind, title, .. } = view.document else {
            panic!("the review has a stored copy");
        };
        content(kind, &title, mime, text.as_bytes(), |_| None)
    }

    /// The name of a reviewed file, or the row of a reviewed attachment, may
    /// say nothing of what the text is. The stored copy's type does, and the
    /// document dialog goes by it too.
    #[test]
    fn a_reviews_document_reads_as_markdown_when_its_stored_copy_is() {
        let plan = "# Plan";
        let file = |path: &str| Document::File { path: path.into() };
        let attachment = || Document::Artifact {
            artifact: "art_a".into(),
        };
        let mut row = listed("rv", Kind::Other);
        row.title = "Design notes".into();
        for (document, mime) in [
            (file("README"), "text/markdown"),
            (file("docs/page.mdx"), "text/markdown; charset=utf-8"),
            (attachment(), "text/markdown"),
        ] {
            let what = format!("{document:?} stored as {mime}");
            assert_eq!(
                review_draws(&row, document, mime, plan),
                Shown::Markdown(plan),
                "{what}"
            );
        }
        // The name still decides where the stored type is a general one.
        row.title = "Design notes.md".into();
        assert_eq!(
            review_draws(&row, attachment(), "application/octet-stream", plan),
            Shown::Markdown(plan)
        );
        // Neither says Markdown: the text stays as it is.
        assert_eq!(
            review_draws(&row, file("README"), "text/plain", plan),
            Shown::Text(plan)
        );
        assert_eq!(
            review_draws(&row, file("src/main.rs"), "text/plain", plan),
            Shown::Code(plan)
        );
        // A page's source stays source, whatever its name.
        assert_eq!(
            content(Kind::Page, "plan.md", "text/html", b"<h1>", |_| None::<()>),
            Shown::Code("<h1>")
        );
    }

    #[test]
    fn a_pdf_row_shows_its_pages_whatever_its_name_and_type_and_other_kinds_are_unchanged() {
        let bytes = b"%PDF-1.7 not text\x00\xff";
        let none = |_: &str| None::<()>;
        for (title, mime) in [
            ("walkthrough.pdf", "application/pdf"),
            ("walkthrough", "application/octet-stream"),
            ("walkthrough", ""),
            ("walkthrough", "application/pdf; name=walkthrough"),
        ] {
            assert_eq!(
                content(Kind::Pdf, title, mime, bytes, none),
                Shown::Pdf,
                "{title} as {mime:?}"
            );
        }
        // The kind decides, not the type or name: a video, or a file of
        // another kind, still says why it can't be shown.
        assert_eq!(
            content(Kind::Video, "clip.mp4", "video/mp4", bytes, none),
            Shown::Say("This file is a video, 19 B, which can\u{2019}t be shown here yet.".into())
        );
        assert_eq!(
            content(Kind::Other, "walkthrough", "application/pdf", bytes, none),
            Shown::Say(
                "This file is of type application/pdf, 19 B, which can\u{2019}t be shown here yet."
                    .into()
            )
        );
        assert_eq!(
            content(Kind::Text, "notes.txt", "text/plain", b"Sow", none),
            Shown::Text("Sow")
        );
    }

    #[test]
    fn a_review_pdf_takes_half_the_measured_pane_within_its_bounds() {
        let height = |pane| review_pdf_height(pane, 200., 440.);
        assert_eq!(height(None), 200., "the least until the pane is measured");
        assert_eq!(height(Some(600.)), 300.);
        assert_eq!(height(Some(400.)), 200., "exactly the least");
        assert_eq!(height(Some(399.)), 200., "never below the least");
        assert_eq!(height(Some(880.)), 440., "exactly the most");
        assert_eq!(height(Some(1080.)), 440., "never above the most");
        assert_eq!(height(Some(0.)), 200.);
        assert_eq!(height(Some(f32::NAN)), 200.);
        assert_eq!(height(Some(f32::INFINITY)), 200.);
    }

    #[test]
    fn an_older_version_shows_its_own_notes_and_v_and_c_move_through_the_history() {
        let mut detail = detail_of(&review_get()["reply"]);
        detail.id = "rv".into();
        let on = |id: &str, round: u64| {
            let mut note = held_note(id, "open");
            note.round = round;
            note
        };
        detail.notes = vec![on("first", 1), on("second", 3), on("late", 5)];
        let (mut versions_pick, mut note_pick) = (VersionPick::default(), NotePick::default());
        let key = |key: &str, versions_pick: &mut VersionPick, note_pick: &mut NotePick| {
            let does = reader_key(key, &detail, versions_pick, note_pick);
            apply_key(&detail.id, &does, versions_pick, note_pick)
        };
        let state = |versions_pick: &VersionPick, note_pick: &NotePick| {
            let versions = detail.versions();
            let (version, changes) = picked_version(&detail, &versions, versions_pick)
                .map(|(v, c)| (v.artifact.clone(), c))
                .unwrap();
            let notes: Vec<String> = shown_notes(&detail, versions_pick)
                .into_iter()
                .map(|n| n.id)
                .collect();
            (
                version,
                changes,
                notes,
                picked_note(&detail, versions_pick, note_pick).map(|n| n.id),
            )
        };
        let (version, changes, notes, _) = state(&versions_pick, &note_pick);
        assert_eq!(
            (version.as_str(), changes),
            ("<snapshot-artifact-2>", false),
            "the newest copy shows first"
        );
        assert_eq!(
            notes,
            ["first", "second", "late"],
            "the newest version shows every note"
        );
        assert!(
            key("c", &mut versions_pick, &mut note_pick),
            "c is the reader's key while there is a history"
        );
        assert!(
            !state(&versions_pick, &note_pick).1,
            "the newest version has no changes since"
        );
        assert!(key("v", &mut versions_pick, &mut note_pick));
        let (version, changes, notes, picked) = state(&versions_pick, &note_pick);
        assert_eq!(
            (version.as_str(), changes),
            ("<snapshot-artifact-1>", false)
        );
        assert_eq!(
            notes,
            ["first"],
            "rounds 1 and 2's version shows only the notes made on it"
        );
        assert_eq!(
            picked.as_deref(),
            Some("first"),
            "the note reached is one shown"
        );
        assert!(key("c", &mut versions_pick, &mut note_pick));
        let (_, changes, notes, _) = state(&versions_pick, &note_pick);
        assert!(changes, "c switches to what changed since");
        assert_eq!(notes.len(), 3, "the changes since show every note");
        assert!(key("v", &mut versions_pick, &mut note_pick));
        assert_eq!(
            state(&versions_pick, &note_pick).0,
            "<snapshot-artifact-2>",
            "v goes round to the newest again"
        );
    }

    #[test]
    fn an_older_copy_says_which_round_it_is_and_why_the_newer_has_none() {
        let mut detail = detail_of(&review_get()["reply"]);
        assert_eq!(
            older_copy(&detail).as_deref(),
            Some(
                "This is round 3\u{2019}s version. Agent Coordination couldn\u{2019}t read this version of the file, so it kept no copy. \
                 Notes from later rounds may point at text that differs."
            )
        );
        // When the newest round has its own copy, there is nothing to say.
        detail.rounds.truncate(3);
        assert_eq!(older_copy(&detail), None);
    }

    #[test]
    fn a_changed_line_shows_as_removed_then_added_with_its_context() {
        let old = "one\ntwo\nthree\n";
        let new = "one\n2\nthree\nfour\n";
        let hunks = changes(old, new);
        let lines: Vec<&str> = hunks.lines().collect();
        assert!(lines[0].starts_with("@@ "), "{hunks}");
        assert_eq!(lines[1..], [" one", "-two", "+2", " three", "+four"]);
        assert_eq!(changes(old, old), "", "the same text has no changes");
    }
}
