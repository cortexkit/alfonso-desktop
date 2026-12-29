//! One review's notes and their threads, from Prefrontal, and the rounds
//! that carry what the person writes on a review: new notes, replies in a
//! note's thread, and a note marked done, won't fix or open again.
//!
//! A review is a set of notes the person pinned to a file, a code change or
//! an attachment, in rounds, each round on one version of the document. The
//! agent answers a note in its thread. `review.get {review}` returns the whole
//! review: its subject, its rounds with the stored copy of the version each
//! was made on, and its notes with their replies. This app follows no push
//! for one review, so the reader asks for a read each time it draws the
//! review, and a read goes out at most once every [`REREAD`]; the reader
//! draws again at that interval while it shows.
//!
//! The person writes notes of their own, on a file an agent pointed at
//! or on an attachment of a question: `review.create` opens a review with
//! the first round of them, and `review.round` adds a later round, on the
//! version the notes were written on, to the document's newest review.
//! `review.round` also carries the person's replies in sent notes' threads
//! and the states they gave sent notes (`replies` and `states`), so
//! everything the person writes on a review reaches the agent in one send.
//! Prefrontal applies all of a send or none of it: a refusal names the one
//! item it turned down by its `part` and `index`.
//!
//! Prefrontal serves all of these only to an operator, the person's own app,
//! which this app's local connection is accepted as. Records are decoded as
//! prefrontal's `reviews-v1` and `review-snapshots-v1` vectors pin them.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use serde_json::Value;
use subc_client_rs::CallError;

use super::conn::{Conn, Write};
use super::rooms::Retry;
use super::{Op, call_options};

/// The shortest time between two reads of one review.
pub const REREAD: Duration = Duration::from_secs(30);

/// The longest reply Prefrontal takes, in bytes.
pub const REPLY_MAX: usize = 8192;

/// Said under a code change whose stored files are gone. Prefrontal reads
/// them only from the copy it stored when the review began, never from the
/// repository, so they don't come back.
pub const FILES_NOT_KEPT: &str = "The files of this change weren\u{2019}t kept.";

/// How many reads of a code change's files in a row end in `store_error`
/// before the app says that they weren't kept. Versions of Prefrontal up to
/// December 2026 answer so for a stored copy that is missing on the disk, too.
const STORE_ERRORS_MOST: u32 = 5;

/// A review, as `review.get` returns it.
#[derive(Clone, Debug, PartialEq)]
pub struct Detail {
    pub id: String,
    pub document: Document,
    /// What the review is of, as the person's drafts on it name it: a file
    /// with its agent, an attachment with the question it came with, or
    /// else the review itself.
    pub subject: Option<Subject>,
    /// Oldest first.
    pub rounds: Vec<Round>,
    /// In Prefrontal's order: by round, then as they were pinned.
    pub notes: Vec<Note>,
}

impl Detail {
    /// The newest stored copy of a version the review's rounds were made on,
    /// with its size and its round's number. Newer rounds whose version
    /// Prefrontal kept no copy of are passed over, so the copy can be older
    /// than the version the newest notes point into.
    pub fn snapshot(&self) -> Option<(&str, u64, u64)> {
        self.rounds
            .iter()
            .rev()
            .find_map(|round| match &round.snapshot {
                Snapshot::Stored { artifact, size } => {
                    Some((artifact.as_str(), *size, round.number))
                }
                _ => None,
            })
    }

    /// The versions Prefrontal kept copies of, newest first. Rounds that share
    /// a copy, because the document did not change between them, are
    /// one version.
    pub fn versions(&self) -> Vec<Version> {
        let mut versions: Vec<Version> = Vec::new();
        for round in &self.rounds {
            let Snapshot::Stored { artifact, size } = &round.snapshot else {
                continue;
            };
            match versions.iter_mut().find(|v| v.artifact == *artifact) {
                Some(held) => held.rounds.push(round.number),
                None => versions.push(Version {
                    rounds: vec![round.number],
                    artifact: artifact.clone(),
                    size: *size,
                }),
            }
        }
        versions.reverse();
        versions
    }

    /// The notes made on `version`: those of the rounds made on it.
    pub fn notes_on<'a>(&'a self, version: &Version) -> Vec<&'a Note> {
        self.notes
            .iter()
            .filter(|note| version.rounds.contains(&note.round))
            .collect()
    }
}

/// What a review is of.
#[derive(Clone, Debug, PartialEq)]
pub enum Document {
    File {
        path: String,
    },
    /// A code change from `base` to `head`, with the agent's confidence in
    /// each file and any reason it gave, in the order Prefrontal sends them.
    Diff {
        repository: String,
        base: String,
        head: String,
        files: Vec<DiffFile>,
    },
    Artifact {
        artifact: String,
    },
    /// A subject kind this app does not recognize.
    Other(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct DiffFile {
    pub path: String,
    /// "high", "medium" or "low".
    pub confidence: String,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Round {
    pub number: u64,
    /// The content hash of the version the round was made on; rounds made
    /// on identical content share it.
    pub version: Option<String>,
    pub snapshot: Snapshot,
}

/// One version of the reviewed document Prefrontal kept a copy of, and the
/// rounds made on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    /// Oldest first.
    pub rounds: Vec<u64>,
    pub artifact: String,
    pub size: u64,
}

/// The copy Prefrontal kept of the version a round was made on.
#[derive(Clone, Debug, PartialEq)]
pub enum Snapshot {
    Stored {
        artifact: String,
        size: u64,
    },
    /// Too large to keep, at this size.
    TooLarge(u64),
    /// Not kept, for Prefrontal's reason, such as `file_unreadable` or
    /// `remote_computer`.
    Unavailable(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: String,
    /// "comment", "question" or "change"; any other word is kept.
    pub kind: String,
    pub round: u64,
    /// What the note points at, when it points at part of the document.
    pub anchor: Option<Anchor>,
    pub text: String,
    /// A change's proposed text.
    pub replacement: Option<String>,
    /// "open", "done" or "wont_fix".
    pub state: String,
    /// Why it was marked won't fix.
    pub reason: Option<String>,
    pub replies: Vec<Reply>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Anchor {
    /// The text the note quotes.
    pub exact: Option<String>,
    pub start_line: Option<u64>,
    pub end_line: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    pub id: String,
    /// From the agent, rather than the person.
    pub agent: bool,
    pub text: String,
    pub at: i64,
}

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_string)
}

fn number(value: &Value, key: &str) -> Option<u64> {
    value.get(key).and_then(Value::as_u64)
}

fn document(subject: &Value) -> Document {
    match subject.get("kind").and_then(Value::as_str).unwrap_or("") {
        "file" => match text(subject, "path") {
            Some(path) => Document::File { path },
            None => Document::Other("file".into()),
        },
        "artifact" => match text(subject, "artifact") {
            Some(artifact) => Document::Artifact { artifact },
            None => Document::Other("artifact".into()),
        },
        "diff" => Document::Diff {
            repository: text(subject, "repository").unwrap_or_default(),
            base: text(subject, "base").unwrap_or_default(),
            head: text(subject, "head").unwrap_or_default(),
            files: subject
                .get("files")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|file| {
                    Some(DiffFile {
                        path: text(file, "path")?,
                        confidence: text(file, "confidence").unwrap_or_default(),
                        reason: text(file, "reason"),
                    })
                })
                .collect(),
        },
        other => Document::Other(other.to_string()),
    }
}

fn snapshot(value: &Value) -> Snapshot {
    match value.get("state").and_then(Value::as_str) {
        Some("stored") => match (text(value, "artifactId"), number(value, "sizeBytes")) {
            (Some(artifact), Some(size)) => Snapshot::Stored { artifact, size },
            _ => Snapshot::Unavailable("incomplete".into()),
        },
        Some("too_large") => Snapshot::TooLarge(number(value, "sizeBytes").unwrap_or(0)),
        Some("unavailable") => Snapshot::Unavailable(text(value, "reason").unwrap_or_default()),
        other => Snapshot::Unavailable(other.unwrap_or("").to_string()),
    }
}

/// One note, or why it cannot be read.
fn note(value: &Value) -> Result<Note, String> {
    let id = text(value, "id").ok_or("a note without its id")?;
    let anchor = value
        .get("anchor")
        .filter(|a| a.is_object())
        .map(|anchor| Anchor {
            exact: text(anchor, "exact"),
            start_line: number(anchor, "startLine"),
            end_line: number(anchor, "endLine"),
        });
    let replies = value
        .get("replies")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|reply| {
            Some(Reply {
                id: text(reply, "id")?,
                agent: reply.pointer("/author/kind").and_then(Value::as_str) == Some("agent"),
                text: text(reply, "text").unwrap_or_default(),
                at: reply
                    .get("createdAtMs")
                    .and_then(Value::as_i64)
                    .unwrap_or(0),
            })
        })
        .collect();
    Ok(Note {
        kind: text(value, "kind").unwrap_or_default(),
        round: number(value, "round").unwrap_or(0),
        anchor,
        text: text(value, "text").unwrap_or_default(),
        replacement: text(value, "replacement"),
        state: text(value, "state").ok_or(format!("note {id}: no state"))?,
        reason: text(value, "reason"),
        replies,
        id,
    })
}

/// A `review.get` reply, and a line for each note this app could not read.
fn detail(value: &Value) -> Result<(Detail, Vec<String>), String> {
    let id = text(value, "id").ok_or("a review without its id")?;
    let mut notes = Vec::new();
    let mut unreadable = Vec::new();
    for value in value
        .get("notes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        match note(value) {
            Ok(note) => notes.push(note),
            Err(line) => unreadable.push(format!("review {id}: {line}")),
        }
    }
    let rounds = value
        .get("rounds")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|round| Round {
            number: number(round, "number").unwrap_or(0),
            version: text(round, "version"),
            snapshot: round
                .get("snapshot")
                .map_or(Snapshot::Unavailable(String::new()), snapshot),
        })
        .collect();
    let document = document(value.get("subject").unwrap_or(&Value::Null));
    let subject = subject_of(&id, value);
    Ok((
        Detail {
            id,
            document,
            subject,
            rounds,
            notes,
        },
        unreadable,
    ))
}

/// The subject of review `value`, whose id is `id`, as the person's drafts
/// name it: a file sent to the review's agent, an attachment of the
/// review's question, or else the review itself.
fn subject_of(id: &str, value: &Value) -> Option<Subject> {
    let subject = value.get("subject")?;
    let sha256 = text(subject, "sha256").unwrap_or_default();
    let agent = text(value, "agentId");
    match subject.get("kind").and_then(Value::as_str) {
        Some("file") => Some(Subject::File {
            path: text(subject, "path")?,
            sha256,
            agent: agent?,
        }),
        // The question's id stands in the subject. The review's own `askId` is
        // empty unless the review came with a question of its own.
        Some("artifact") => Some(Subject::Artifact {
            artifact: text(subject, "artifact")?,
            ask: text(subject, "ask").or_else(|| text(value, "askId"))?,
            sha256,
        }),
        _ => Some(Subject::Review {
            review: id.to_string(),
            agent: agent.unwrap_or_default(),
        }),
    }
}

/* ----------------------------------------------------------------- read */

/// A file a code change touches, with its changes as unified-diff hunks, as
/// `review.diff` returns it.
#[derive(Clone, Debug, PartialEq)]
pub struct ChangedFile {
    pub path: String,
    /// The path before a rename.
    pub old_path: Option<String>,
    /// "added", "modified", "deleted" or "renamed"; any other word is kept.
    pub status: String,
    pub confidence: String,
    pub reason: Option<String>,
    /// The file's hunks, each starting with its `@@` line; empty for a file
    /// renamed without changes.
    pub hunks: String,
}

/// The files of a code change read so far, in Prefrontal's order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Changes {
    pub round: u64,
    pub files: Vec<ChangedFile>,
    /// How many files the change touches in all.
    pub total: usize,
    /// Where the next page starts, while there is one.
    pub next: Option<String>,
}

/// A `review.diff` page.
fn changes(value: &Value) -> Result<Changes, String> {
    let files = value
        .get("files")
        .and_then(Value::as_array)
        .ok_or("a page of changes without its files")?
        .iter()
        .filter_map(|file| {
            Some(ChangedFile {
                path: text(file, "path")?,
                old_path: text(file, "oldPath"),
                status: text(file, "status").unwrap_or_default(),
                confidence: text(file, "confidence").unwrap_or_default(),
                reason: text(file, "reason"),
                hunks: text(file, "hunks").unwrap_or_default(),
            })
        })
        .collect::<Vec<_>>();
    Ok(Changes {
        round: number(value, "round").unwrap_or(0),
        total: number(value, "fileCount").map_or(files.len(), |n| n as usize),
        next: text(value, "nextFileCursor"),
        files,
    })
}

/// Takes `page` into the changes held: a `later` page of the same round adds
/// its files to them, and a first page replaces them.
fn merge(held: &mut Option<Changes>, page: Changes, later: bool) -> bool {
    if let Some(changes) = held
        .as_mut()
        .filter(|changes| later && changes.round == page.round)
    {
        let changed =
            !page.files.is_empty() || changes.next != page.next || changes.total != page.total;
        changes.files.extend(page.files);
        changes.next = page.next;
        changes.total = page.total;
        return changed;
    }
    if held.as_ref() == Some(&page) {
        return false;
    }
    *held = Some(page);
    true
}

fn diff_params(review: &str, round: u64, cursor: Option<&str>) -> Value {
    let mut params = serde_json::json!({ "review": review, "round": round });
    if let Some(cursor) = cursor {
        params["fileCursor"] = Value::String(cursor.to_string());
    }
    params
}

/// One review as last read.
#[derive(Default)]
pub struct Held {
    pub detail: Option<Detail>,
    /// Only changes to the review itself retire a press on a note. A read
    /// starting or an unchanged answer must not interrupt that press.
    detail_revision: u64,
    /// The code change's files read so far, for a review of one.
    pub changes: Option<Changes>,
    /// Why the last read of the changes failed.
    pub changes_failed: Option<String>,
    changes_pause: Option<ChangesPause>,
    /// The round whose files are being read.
    reading_changes: Option<u64>,
    /// Why the last read failed; a review read before stays.
    pub failed: Option<String>,
    asked: Option<Instant>,
    reading: bool,
}

/// When the files of a code change are asked for again, after a read of
/// those as of `round` failed.
#[derive(Debug)]
struct ChangesPause {
    round: u64,
    /// The read was of a page after the first.
    later: bool,
    /// None when they were refused for good.
    retry: Option<Retry>,
    /// How many reads in a row ended in `store_error`.
    store_errors: u32,
    /// The window was asked to look again once the pause is over.
    wake_asked: bool,
}

impl ChangesPause {
    fn may_ask(&self, now: Instant) -> bool {
        self.retry
            .is_some_and(|retry| !Retry::waits(Some(retry), now))
    }
}

impl Held {
    /// Why the files as of `round`, or their next page, are missing here. None
    /// while those files are held and no more of them were asked for.
    pub fn changes_missing(&self, round: Option<u64>) -> Option<&str> {
        let held = self
            .changes
            .as_ref()
            .is_some_and(|c| Some(c.round) == round);
        let later = self.changes_pause.as_ref().is_some_and(|p| p.later);
        self.changes_failed.as_deref().filter(|_| later || !held)
    }

    /// Takes why a read of the files as of `round`, of a `later` page or the
    /// first, failed at `now`. Returns what to say of it.
    fn pause_changes(&mut self, (round, later): (u64, bool), why: Unread, now: Instant) -> String {
        let last = self.changes_pause.take().filter(|last| last.round == round);
        let (retry, store_errors) = last.map_or((None, 0), |last| (last.retry, last.store_errors));
        let store_errors = match &why {
            Unread::StoreError(_) => store_errors + 1,
            _ => 0,
        };
        let (words, retry) = match why {
            Unread::NoReview(words) | Unread::ForGood(words) => (words, None),
            Unread::StoreError(_) if store_errors >= STORE_ERRORS_MOST => {
                (FILES_NOT_KEPT.into(), Some(Retry::longest(now)))
            }
            Unread::StoreError(words) | Unread::Failed(words) => {
                (words, Some(Retry::after(retry, now)))
            }
        };
        self.changes_pause = Some(ChangesPause {
            round,
            later,
            retry,
            store_errors,
            wake_asked: false,
        });
        words
    }

    fn replace_detail(&mut self, detail: Detail) -> bool {
        if self.detail.as_ref() == Some(&detail) {
            return false;
        }
        self.detail = Some(detail);
        self.detail_revision += 1;
        true
    }

    /// Whether a read of the review is on its way.
    pub fn is_reading(&self) -> bool {
        self.reading
    }
}

#[derive(Default)]
pub struct Reviews {
    pub by_id: HashMap<String, Held>,
}

impl Reviews {
    /// Identifies this copy of a review without copying or hashing the
    /// thread in each frame. Compare only for the same review in this store.
    pub fn detail_revision(&self, id: &str) -> Option<u64> {
        let held = self.by_id.get(id)?;
        held.detail.as_ref().map(|_| held.detail_revision)
    }

    /// Whether review `id` may be read now: no read of it is on its way, and
    /// none was asked for within [`REREAD`].
    pub fn due(&self, id: &str) -> bool {
        !self
            .by_id
            .get(id)
            .is_some_and(|h| h.reading || h.asked.is_some_and(|at| at.elapsed() < REREAD))
    }

    /// Records a read of review `id` as under way.
    pub fn begin_read(&mut self, id: &str) {
        let held = self.by_id.entry(id.to_string()).or_default();
        held.reading = true;
        held.asked = Some(Instant::now());
    }

    /// Applies a read of review `id`; a review read before stays when it
    /// fails. Reports changes to the held review or its read status.
    pub fn apply_read(
        &mut self,
        id: String,
        result: Result<(Detail, Vec<String>), String>,
    ) -> bool {
        let held = self.by_id.entry(id.clone()).or_default();
        let ended = std::mem::take(&mut held.reading);
        let changed = match result {
            Ok((detail, unreadable)) => {
                for line in unreadable {
                    log_line!("reviews: skipped {line}");
                }
                let changed = held.replace_detail(detail);
                held.failed.take().is_some() || changed
            }
            Err(reason) => {
                log_line!("reviews: {id}: {reason}");
                if held.failed.as_ref() == Some(&reason) {
                    false
                } else {
                    held.failed = Some(reason);
                    true
                }
            }
        };
        ended || changed
    }

    /// Whether the files of code-change review `review` as of round `round`
    /// should be read at `now`: they are neither held for that round nor on
    /// their way, and a read of them that failed isn't pausing or refused for
    /// good. A code change, once stored for a round, does not change.
    pub fn wants_changes(&self, review: &str, round: u64, now: Instant) -> bool {
        self.by_id.get(review).is_none_or(|held| {
            let pause = held.changes_pause.as_ref();
            held.reading_changes.is_none()
                && held.changes.as_ref().is_none_or(|c| c.round != round)
                && pause.is_none_or(|pause| pause.round != round || pause.may_ask(now))
        })
    }

    /// How long each pause of a failed read of files still lasts at `now`,
    /// for the caller to wake the window then. A pause is returned only the
    /// first time, so that each gets one wake.
    pub fn changes_wakes(&mut self, now: Instant) -> Vec<Duration> {
        self.by_id
            .values_mut()
            .filter_map(|held| {
                let pause = held.changes_pause.as_mut()?;
                let asked = std::mem::replace(&mut pause.wake_asked, true);
                let left = pause.retry?.left(now);
                (!asked).then_some(left)
            })
            .collect()
    }

    /// The round and cursor of review `review`'s next page of files, if
    /// there is one and none is on its way.
    pub fn next_changes(&self, review: &str) -> Option<(u64, String)> {
        let held = self.by_id.get(review)?;
        if held.reading_changes.is_some() {
            return None;
        }
        held.changes
            .as_ref()
            .and_then(|c| Some((c.round, c.next.clone()?)))
    }

    /// Records a read of review `review`'s files as of `round` as under way.
    /// Why another round's couldn't be read says nothing of these.
    pub fn begin_changes(&mut self, review: &str, round: u64) {
        let held = self.by_id.entry(review.to_string()).or_default();
        held.reading_changes = Some(round);
        if held.changes_pause.take_if(|p| p.round != round).is_some() {
            held.changes_failed = None;
        }
    }

    /// Applies a page of review `review`'s files: a `later` page adds to the
    /// files held, a first page replaces them. Reports whether the files,
    /// cursor or read status changed, including when a pending read finished.
    pub fn apply_changes(
        &mut self,
        review: String,
        result: Result<Changes, Unread>,
        later: bool,
        now: Instant,
    ) -> bool {
        let held = self.by_id.entry(review.clone()).or_default();
        let round = held.reading_changes.take();
        let ended = round.is_some();
        let changed = match result {
            Ok(page) => {
                held.changes_pause = None;
                let recovered = held.changes_failed.take().is_some();
                merge(&mut held.changes, page, later) || recovered
            }
            Err(why) => {
                let reason = held.pause_changes((round.unwrap_or_default(), later), why, now);
                log_line!("reviews: {review}: {reason}");
                if held.changes_failed.as_ref() == Some(&reason) {
                    false
                } else {
                    held.changes_failed = Some(reason);
                    true
                }
            }
        };
        ended || changed
    }

    /// Takes the review as the answer to the person's round gave it, which
    /// shows what the round did before the next read. Reports whether it
    /// changed what is held.
    pub fn apply_sent(&mut self, detail: Detail) -> bool {
        let held = self.by_id.entry(detail.id.clone()).or_default();
        held.replace_detail(detail)
    }

    /// Puts `note` as Prefrontal now has it in place of the one held in
    /// review `review`, as a read that found it changed would.
    pub fn apply_note(&mut self, review: &str, note: Note) {
        if let Some(held) = self.by_id.get_mut(review)
            && let Some(detail) = &mut held.detail
            && let Some(old) = detail.notes.iter_mut().find(|n| n.id == note.id)
            && *old != note
        {
            *old = note;
            held.detail_revision += 1;
        }
    }
}

fn describe(error: &CallError) -> String {
    describe_for(error, None)
}

fn describe_for(error: &CallError, write: Option<Op>) -> String {
    let CallError::Module(refusal) = error else {
        return super::out_of_reach("prefrontal", error);
    };
    if let Some(op) = write {
        super::log_write_refusal("prefrontal", op.name(), refusal);
    }
    match refusal.code.as_str() {
        code if super::change_move::record_missing(code) => GONE.into(),
        "note_not_found" => "This note is gone.".into(),
        "too_large" => format!(
            "The reply is too long: {} takes up to {} bytes.",
            crate::module_names::PREFRONTAL,
            REPLY_MAX
        ),
        "reason_required" => "Say why it won\u{2019}t be fixed.".into(),
        _ if write.is_some() => {
            super::refusal_words(refusal.detail.as_ref(), "This computer refused it.").into()
        }
        _ => super::read_refusal(
            "prefrontal",
            "the review information",
            &refusal.code,
            &refusal.message,
            false,
            None,
        ),
    }
}

/// A `review.get` reply's body, as it arrives on the wire, read into the
/// review it holds and a line for each note this app could not read.
pub fn decode_detail(bytes: &[u8]) -> Result<(Detail, Vec<String>), String> {
    let value: Value =
        super::decode(bytes).map_err(|error| format!("a review this app cannot read: {error}"))?;
    detail(&value)
}

/// A `review.diff` reply's body, as it arrives on the wire, read into one
/// page of a code change's files.
pub fn decode_changes(bytes: &[u8]) -> Result<Changes, String> {
    let value: Value =
        super::decode(bytes).map_err(|error| format!("changes this app cannot read: {error}"))?;
    changes(&value)
}

/// Why a review or its files couldn't be read, in words for the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unread {
    /// The computer asked knows no such review. One the Fonso moved away from
    /// answers the same ([`super::review_moves`]).
    NoReview(String),
    /// The files of this round of a code change will never be read.
    ForGood(String),
    /// Prefrontal's store failed. For a while, or because the stored copy of
    /// a code change is missing on the disk: the answer doesn't say which.
    StoreError(String),
    Failed(String),
}

pub const GONE: &str = "This review is gone.";

impl Unread {
    pub fn words(self) -> String {
        match self {
            Self::NoReview(words)
            | Self::ForGood(words)
            | Self::StoreError(words)
            | Self::Failed(words) => words,
        }
    }
}

/// Why a read of a review was refused or never answered.
pub fn unread(error: &CallError) -> Unread {
    let words = describe(error);
    match error {
        CallError::Module(refusal) if super::change_move::record_missing(&refusal.code) => {
            Unread::NoReview(words)
        }
        _ => Unread::Failed(words),
    }
}

/// Why a read of a code change's files was refused or never answered, and
/// whether the same read can still succeed later.
pub fn changes_unread(error: &CallError) -> Unread {
    let CallError::Module(refusal) = error else {
        return unread(error);
    };
    let words = describe(error);
    match refusal.code.as_str() {
        "snapshot_missing" | "artifact_not_found" => Unread::ForGood(FILES_NOT_KEPT.into()),
        "round_not_found" | "not_a_diff" => Unread::ForGood(words),
        code if super::change_move::record_missing(code) => Unread::NoReview(words),
        "store_error" => Unread::StoreError(words),
        _ => Unread::Failed(words),
    }
}

/// Reads review `id` from Prefrontal on the computer `conn` reaches.
pub async fn fetch(conn: &Conn, id: &str) -> Result<(Detail, Vec<String>), Unread> {
    let params = serde_json::json!({ "review": id });
    let bytes = conn
        .call(Op::CoreReviewGet, &params, call_options())
        .await
        .map_err(|error| unread(&error))?;
    decode_detail(&bytes).map_err(Unread::Failed)
}

/// Reads a page of the files code-change review `review` touches as of
/// round `round`, from `cursor` or the first page.
pub async fn fetch_changes(
    conn: &Conn,
    review: &str,
    round: u64,
    cursor: Option<&str>,
) -> Result<Changes, Unread> {
    let params = diff_params(review, round, cursor);
    let bytes = conn
        .call(Op::CoreReviewDiff, &params, call_options())
        .await
        .map_err(|error| changes_unread(&error))?;
    decode_changes(&bytes).map_err(Unread::Failed)
}

/* ------------------------------------------------- the person's own notes */

/// What the person reviews: a file an agent pointed at, sent to that agent,
/// or an attachment of the question they opened it from, whose agent asked
/// it. `sha256` names the version the notes were written on.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Subject {
    File {
        path: String,
        sha256: String,
        agent: String,
    },
    Artifact {
        artifact: String,
        ask: String,
        sha256: String,
    },
    /// A review whose document this app can't name as a file or an
    /// attachment, such as a code change, by its id and its agent. The
    /// person's replies and marks on it wait under the review itself.
    Review { review: String, agent: String },
}

/// What kind of note the person writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    Comment,
    Question,
    /// A suggested change: the passage, and what to put in its place.
    Change,
}

impl Kind {
    /// The kind as Prefrontal names it.
    pub fn word(self) -> &'static str {
        match self {
            Kind::Comment => "comment",
            Kind::Question => "question",
            Kind::Change => "change",
        }
    }
}

/// The passage a note points at, in the version reviewed, as Prefrontal takes
/// it. A note on the whole document has none.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Passage {
    /// The text quoted.
    pub exact: String,
    /// The text just before and after it, which tells apart a quote that
    /// occurs more than once.
    pub prefix: Option<String>,
    pub suffix: Option<String>,
    /// Where it starts and ends in the document.
    pub start: Option<usize>,
    pub end: Option<usize>,
    pub start_line: u64,
    pub end_line: u64,
}

/// A note the person wrote and hasn't sent yet. `client_id` names it until
/// Prefrontal numbers it, and stays the same each time the round is sent again.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Draft {
    pub client_id: String,
    pub kind: Kind,
    pub passage: Option<Passage>,
    /// What the person wrote; a change may have none.
    pub text: String,
    /// A change's text to put in the passage's place.
    pub replacement: Option<String>,
}

/// A reply the person wrote in a sent note's thread and hasn't sent yet.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ReplyDraft {
    /// Names it on this computer until it is sent.
    pub id: String,
    /// The review it is on. Empty only in a file of an earlier version, which
    /// kept one review for all of a document's ([`super::notes::Notes::review`]).
    #[serde(default)]
    pub review: String,
    /// The sent note whose thread it joins.
    pub note: String,
    pub text: String,
    /// When the person wrote it, in milliseconds since the epoch.
    pub at: i64,
}

/// A state the person gave a sent note and hasn't sent yet.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Mark {
    /// The review it is on, as in [`ReplyDraft::review`].
    #[serde(default)]
    pub review: String,
    /// The sent note it is on.
    pub note: String,
    pub state: MarkState,
    /// Why the note won't be fixed; Prefrontal needs one for that state.
    pub reason: Option<String>,
}

impl Mark {
    /// Whether it is on note `note` of review `review`.
    pub fn is_on(&self, review: &str, note: &str) -> bool {
        self.review == review && self.note == note
    }
}

/// The states the person can give a sent note.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MarkState {
    Done,
    WontFix,
    /// Open again, after it was done or won't be fixed.
    Open,
}

impl MarkState {
    /// The state as Prefrontal names it.
    pub fn word(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::WontFix => "wont_fix",
            Self::Open => "open",
        }
    }
}

/// A draft as Prefrontal takes it: only the fields it has, and no empty text.
fn draft_value(draft: &Draft) -> Value {
    let mut value = serde_json::json!({
        "clientNoteId": draft.client_id,
        "kind": draft.kind.word(),
    });
    if !draft.text.is_empty() {
        value["text"] = Value::String(draft.text.clone());
    }
    if let Some(replacement) = &draft.replacement {
        value["replacement"] = Value::String(replacement.clone());
    }
    if let Some(passage) = &draft.passage {
        let mut anchor = serde_json::json!({
            "exact": passage.exact,
            "startLine": passage.start_line,
            "endLine": passage.end_line,
        });
        for (key, text) in [("prefix", &passage.prefix), ("suffix", &passage.suffix)] {
            if let Some(text) = text {
                anchor[key] = Value::String(text.clone());
            }
        }
        for (key, at) in [("start", passage.start), ("end", passage.end)] {
            if let Some(at) = at {
                anchor[key] = Value::from(at);
            }
        }
        value["anchor"] = anchor;
    }
    value
}

/// The params of `review.create`, opening a review of `subject` with
/// `drafts`, named by `send_id`.
pub fn create_params(subject: &Subject, drafts: &[Draft], send_id: &str) -> Value {
    let notes: Vec<Value> = drafts.iter().map(draft_value).collect();
    match subject {
        Subject::File {
            path,
            sha256,
            agent,
        } => serde_json::json!({
            "agent": agent,
            "notes": notes,
            "sendId": send_id,
            "subject": { "kind": "file", "path": path, "sha256": sha256 },
        }),
        // The question's agent receives it, so no agent is named.
        Subject::Artifact {
            artifact,
            ask,
            sha256,
        } => serde_json::json!({
            "notes": notes,
            "sendId": send_id,
            "subject": {
                "artifact": artifact,
                "ask": ask,
                "kind": "artifact",
                "sha256": sha256,
            },
        }),
        // A review already exists, so its round is never a new review
        // ([`round_request`]); this names it as `review.round` would.
        Subject::Review { review, .. } => serde_json::json!({
            "notes": notes,
            "review": review,
            "sendId": send_id,
        }),
    }
}

/// The params of `review.round`, adding `drafts` on version `sha256` to the
/// review `review`, with `replies` in sent notes' threads and `marks` on sent
/// notes, named by `send_id`. Each part goes only when it has something, and
/// the version only with notes, since only notes open a new round.
pub fn round_params(
    review: &str,
    sha256: &str,
    drafts: &[Draft],
    replies: &[ReplyDraft],
    marks: &[Mark],
    send_id: &str,
) -> Value {
    let mut params = serde_json::json!({
        "review": review,
        "sendId": send_id,
    });
    if !drafts.is_empty() {
        params["notes"] = drafts.iter().map(draft_value).collect();
        params["version"] = Value::String(sha256.to_string());
    }
    if !replies.is_empty() {
        params["replies"] = replies
            .iter()
            .map(|reply| serde_json::json!({ "note": reply.note, "text": reply.text }))
            .collect();
    }
    if !marks.is_empty() {
        params["states"] = marks
            .iter()
            .map(|mark| {
                let mut state =
                    serde_json::json!({ "note": mark.note, "state": mark.state.word() });
                if let Some(reason) = &mark.reason {
                    state["reason"] = Value::String(reason.clone());
                }
                state
            })
            .collect();
    }
    params
}

/// The params of `review.list` finding the reviews of `subject`, newest
/// first. Several Fonsos can each have a review of one file, so a file's are
/// asked for by the Fonso the notes go to.
pub fn reviews_of_params(subject: &Subject) -> Value {
    match subject {
        Subject::File { path, agent, .. } => serde_json::json!({
            "agent": agent,
            "subject": { "kind": "file", "path": path },
        }),
        Subject::Artifact { artifact, ask, .. } => serde_json::json!({
            "subject": { "artifact": artifact, "ask": ask, "kind": "artifact" },
        }),
        Subject::Review { review, .. } => serde_json::json!({
            "review": review,
        }),
    }
}

/// The newest review of `subject` a `review.list` reply holds, by its id. A
/// round wakes the Fonso its review belongs to, so a file's review counts
/// only when it names the Fonso the notes go to.
pub(super) fn newest_review(body: &[u8], subject: &Subject) -> Result<Option<String>, String> {
    let value: Value =
        super::decode(body).map_err(|error| format!("reviews this app cannot read: {error}"))?;
    let whose = |review: &&Value| match subject {
        Subject::File { agent, .. } => text(review, "agentId").as_ref() == Some(agent),
        Subject::Artifact { .. } | Subject::Review { .. } => true,
    };
    Ok(value
        .get("reviews")
        .and_then(Value::as_array)
        .and_then(|reviews| reviews.iter().find(whose))
        .and_then(|review| text(review, "id")))
}

/// What Prefrontal did with a round the person sent.
#[derive(Clone, Debug, PartialEq)]
pub struct Sent {
    pub review: String,
    /// Each draft's note, by the draft's `client_id`.
    pub notes: HashMap<String, String>,
    /// Each reply sent, as its note and the reply's new id, in the order sent.
    pub replies: Vec<(String, String)>,
    /// Each state set, as its note and the state, in the order sent.
    pub states: Vec<(String, String)>,
    /// The round the notes opened; none when the send carried no notes.
    pub round: Option<u64>,
    /// The same round had been sent before; Prefrontal sent nothing again.
    pub replayed: bool,
    /// The review as it stands after the send, when the answer holds it.
    pub detail: Option<Box<Detail>>,
}

/// A `review.create` or `review.round` reply's body, as it arrives on the
/// wire, read into what Prefrontal did with the round.
pub fn decode_sent(bytes: &[u8]) -> Result<Sent, String> {
    sent(bytes)
}

/// A `review.create` or `review.round` reply.
pub(super) fn sent(body: &[u8]) -> Result<Sent, String> {
    let value: Value = super::decode(body).map_err(|error| {
        format!(
            "{module}\u{2019}s answer could not be read: {error}",
            module = crate::module_names::PREFRONTAL
        )
    })?;
    let review = value
        .pointer("/review/id")
        .and_then(Value::as_str)
        .ok_or(concat!(
            crate::module_name!(PREFRONTAL),
            "\u{2019}s answer named no review."
        ))?
        .to_string();
    let notes = value
        .get("clientNoteIds")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(draft, note)| Some((draft.clone(), note.as_str()?.to_string())))
        .collect();
    let pairs = |part: &str, second: &str| -> Vec<(String, String)> {
        value
            .get(part)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|item| Some((text(item, "note")?, text(item, second)?)))
            .collect()
    };
    Ok(Sent {
        review,
        notes,
        replies: pairs("replies", "reply"),
        states: pairs("states", "state"),
        round: number(&value, "round"),
        replayed: value.get("replayed").and_then(Value::as_bool) == Some(true),
        detail: value
            .get("review")
            .and_then(|review| detail(review).ok())
            .map(|(detail, _)| Box::new(detail)),
    })
}

/// Finds the newest review of `subject` on the computer `conn` reaches,
/// which the person's next round joins, or none, when the round opens one.
/// None is an answer: the reviews of other Fonsos are never looked at instead.
pub async fn find_review(conn: &Conn, subject: &Subject) -> Result<Option<String>, String> {
    let params = reviews_of_params(subject);
    let bytes = conn
        .call(Op::CoreReviewList, &params, call_options())
        .await
        .map_err(|e| describe(&e))?;
    newest_review(&bytes, subject)
}

/// The request that sends the person's `drafts` on `subject`, with `replies`
/// and `marks` on its sent notes: a round of `review` when the document has
/// one, and otherwise a new review, which only notes can open. The app
/// builds it once and sends the same request on every retry, so a review
/// opened by an attempt whose answer was lost isn't sent a second round.
pub fn round_request(
    subject: &Subject,
    review: Option<&str>,
    drafts: &[Draft],
    replies: &[ReplyDraft],
    marks: &[Mark],
    send_id: &str,
) -> (Op, Value) {
    // A review named as the subject takes the round itself.
    let review = review.or(match subject {
        Subject::Review { review, .. } => Some(review.as_str()),
        _ => None,
    });
    match review {
        Some(review) => {
            let sha256 = match subject {
                Subject::File { sha256, .. } | Subject::Artifact { sha256, .. } => sha256,
                Subject::Review { .. } => "",
            };
            (
                Op::CoreReviewRound,
                round_params(review, sha256, drafts, replies, marks, send_id),
            )
        }
        None => (
            Op::CoreReviewCreate,
            create_params(subject, drafts, send_id),
        ),
    }
}

/// How sending a round ended, when it didn't go through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotSent {
    /// Prefrontal turned it down, with why, in words for the person.
    Refused(String),
    /// Prefrontal turned it down because of one item, which it names by its
    /// `part` ("notes", "replies" or "states") and its place in that part,
    /// counting from zero. Nothing of the send was saved.
    RefusedItem {
        part: String,
        index: usize,
        /// Prefrontal's code for the refusal, such as `note_not_found`.
        code: String,
        /// Why, in words for the person, as for any other refusal.
        reason: String,
    },
    /// It couldn't go for now, with why, in words for the person: it never
    /// left this computer, or Prefrontal was too busy to take anything of
    /// it. Nothing was saved, and the same notes may go on another press.
    NotNow(String),
    /// The Fonso is moving to another computer or has moved, with why, in
    /// words for the person. Nothing was saved. An earlier try of the same
    /// request can have been, and moved along, so the request stays as it
    /// was built and goes to where the Fonso lives on the next press.
    Moved(String),
    /// A refusal the caller can explain using the Fonso's name and, when
    /// known, the destination computer's name.
    MoveRefusal(super::change_move::Refusal, String),
    /// The computer knows no such review, with why, in words for the
    /// person. A computer the Fonso moved away from answers the same as one
    /// where the review never was, so only the answer of the computer it
    /// lives on is final. Whoever knows where that is decides
    /// ([`NotSent::Moved`]).
    NoReview(String),
    /// No answer came, so Prefrontal may have taken it. Sending the same
    /// request again takes it at most once.
    Unknown(String),
}

/// A round that didn't go through, in words for the person.
pub fn round_refusal(op: Op, error: &CallError) -> NotSent {
    let CallError::Module(refusal) = error else {
        return match error {
            error if super::maybe_sent(error) => NotSent::Unknown(describe(error)),
            error if super::waiting_helps(error) => NotSent::NotNow(describe(error)),
            _ => NotSent::Refused(describe(error)),
        };
    };
    if matches!(
        refusal.code.as_str(),
        "too_large" | "file_unreadable" | "attachment_digest_mismatch" | "invalid_subject"
    ) {
        super::log_write_refusal("prefrontal", op.name(), refusal);
    }
    let reason = match refusal.code.as_str() {
        "too_large" => {
            let limit = refusal
                .detail
                .as_ref()
                .and_then(|detail| detail.get("limit"))
                .and_then(Value::as_u64)
                .unwrap_or(REPLY_MAX as u64);
                format!("A note is too long: {} takes up to {limit} bytes.", crate::module_names::PREFRONTAL)
        }
        "file_unreadable" => {
            concat!(crate::module_name!(PREFRONTAL), " can\u{2019}t read this file, so the notes weren\u{2019}t sent.").into()
        }
        "attachment_digest_mismatch" => {
            concat!(crate::module_name!(PREFRONTAL), "'s copy of this file differs from the one shown. Your notes are kept; close the file and open it again.")
                .into()
        }
        "invalid_subject" => "Only text documents take notes.".into(),
        _ => describe_for(error, Some(op)),
    };
    if let Some(moved) = super::change_move::Refusal::from_error(error) {
        return NotSent::MoveRefusal(moved, reason);
    }
    // A refusal of one item names it, so the person can see which to fix.
    let item = refusal.detail.as_ref().and_then(|detail| {
        Some((
            detail.get("part")?.as_str()?.to_string(),
            usize::try_from(detail.get("index")?.as_u64()?).ok()?,
        ))
    });
    match item {
        Some((part, index)) => NotSent::RefusedItem {
            part,
            index,
            code: refusal.code.clone(),
            reason,
        },
        // The two answers that promise the request wrote nothing and may go
        // again ([`super::busy_wait`]).
        None if matches!(refusal.code.as_str(), "store_busy" | "catalog_read_pending") => {
            NotSent::NotNow(reason)
        }
        None if super::change_move::record_missing(&refusal.code) => NotSent::NoReview(reason),
        None => NotSent::Refused(reason),
    }
}

/// Sends a round as [`round_request`] built it, to the computer that
/// listed the review or the file it is of.
pub async fn send_round(write: &Write, op: Op, params: Value) -> Result<Sent, NotSent> {
    match write.call(op, &params, call_options()).await {
        Ok(bytes) => sent(&bytes).map_err(NotSent::Unknown),
        Err(error) => Err(round_refusal(op, &error)),
    }
}

#[cfg(any(test, feature = "test-support"))]
pub mod tests {
    use super::*;

    #[cfg(test)]
    fn vector(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    /// A `review.get` reply as the review it holds, for other modules' tests.
    pub fn detail_of(reply: &Value) -> Detail {
        detail(reply).unwrap().0
    }

    /// A sample's bare reply as it arrives on the wire, in `{"result": …}`.
    #[cfg(test)]
    fn body(reply: &Value) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({ "result": reply })).unwrap()
    }

    #[test]
    fn review_reads_report_only_changed_readings_and_status() {
        let mut reviews = Reviews::default();
        let exchange = vector(fixture!("reviews-v1/diff-review.json"));
        let detail = || decode_detail(&body(&exchange["create"]["reply"]["review"]));
        let files =
            || decode_changes(&body(&exchange["firstPage"]["reply"])).map_err(Unread::Failed);
        let id = || "review".to_string();
        let failed = || "offline".to_string();
        let now = Instant::now();
        assert!(reviews.apply_read(id(), detail()));
        assert!(!reviews.apply_read(id(), detail()));
        assert!(reviews.apply_read(id(), Err(failed())));
        assert!(!reviews.apply_read(id(), Err(failed())));
        assert!(reviews.apply_read(id(), detail()));
        let offline = || Err(Unread::Failed(failed()));
        assert!(reviews.apply_changes(id(), files(), false, now));
        assert!(!reviews.apply_changes(id(), files(), false, now));
        assert!(reviews.apply_changes(id(), offline(), false, now));
        assert!(!reviews.apply_changes(id(), offline(), false, now));
        assert!(reviews.apply_changes(id(), files(), false, now));
        assert!(reviews.apply_changes(id(), Ok(Changes::default()), false, now));
        assert!(!reviews.apply_changes(id(), Ok(Changes::default()), false, now));
    }

    /// How a read of files that `review.diff` refused with `code` ended.
    #[cfg(test)]
    fn refused(code: &str) -> Result<Changes, Unread> {
        let refusal = serde_json::json!({ "code": code, "message": "no" });
        let error = CallError::Module(serde_json::from_value(refusal).unwrap());
        Err(changes_unread(&error))
    }

    /// Asks for round `round`'s files at each second of `seconds` when they
    /// are wanted, each time refused with `code`. Returns when it asked.
    #[cfg(test)]
    fn asked_at(
        reviews: &mut Reviews,
        round: u64,
        code: &str,
        (start, seconds): (Instant, std::ops::Range<u64>),
    ) -> Vec<u64> {
        seconds
            .filter(|&second| {
                let now = start + Duration::from_secs(second);
                let wanted = reviews.wants_changes("review", round, now);
                if wanted {
                    reviews.begin_changes("review", round);
                    reviews.apply_changes("review".into(), refused(code), false, now);
                }
                wanted
            })
            .collect()
    }

    #[test]
    fn a_failed_read_of_files_is_asked_again_after_a_pause_that_grows_to_a_minute() {
        let start = Instant::now();
        let mut reviews = Reviews::default();
        let asked = asked_at(&mut reviews, 2, "module_warming", (start, 0..260));
        assert_eq!(asked, [0, 1, 3, 7, 15, 31, 63, 123, 183, 243]);
        let now = start + Duration::from_secs(243);
        assert_eq!(reviews.changes_wakes(now), [Retry::MOST], "to wake for");
        assert!(reviews.changes_wakes(now).is_empty(), "once");
        // Another round's files are another read.
        assert!(reviews.wants_changes("review", 3, now));
        reviews.begin_changes("review", 3);
        assert_eq!(reviews.by_id["review"].changes_failed, None);
    }

    #[test]
    fn files_refused_for_good_are_never_asked_for_again_in_that_round() {
        for (code, not_kept) in [
            ("snapshot_missing", true),
            ("artifact_not_found", true),
            ("round_not_found", false),
            ("not_a_diff", false),
            ("review_not_found", false),
        ] {
            let mut reviews = Reviews::default();
            let start = Instant::now();
            let asked = asked_at(&mut reviews, 1, code, (start, 0..4000));
            assert_eq!(asked, [0], "{code}");
            assert!(reviews.changes_wakes(start).is_empty(), "{code}");
            let said = reviews.by_id["review"].changes_failed.as_deref();
            assert_eq!(said == Some(FILES_NOT_KEPT), not_kept, "{code}: {said:?}");
            assert!(reviews.wants_changes("review", 2, start), "{code}");
        }
    }

    #[test]
    fn a_store_that_keeps_failing_says_the_files_werent_kept_and_goes_on_asking() {
        let start = Instant::now();
        let mut reviews = Reviews::default();
        let said = |reviews: &Reviews| reviews.by_id["review"].changes_failed.clone();
        let asked = asked_at(&mut reviews, 1, "store_error", (start, 0..15));
        assert_eq!(asked, [0, 1, 3, 7]);
        assert_ne!(said(&reviews).as_deref(), Some(FILES_NOT_KEPT));
        let asked = asked_at(&mut reviews, 1, "store_error", (start, 15..140));
        assert_eq!(
            asked,
            [15, 75, 135],
            "at the longest pause from the fifth on"
        );
        assert_eq!(said(&reviews).as_deref(), Some(FILES_NOT_KEPT));
    }

    #[test]
    fn the_persons_first_notes_on_a_file_open_a_review_as_core_recorded_it() {
        let exchange = vector(fixture!("reviews-v1/open-with-three-notes.json"));
        let sent_params = &exchange["open"]["request"]["params"];
        let subject = Subject::File {
            path: "<project-root>/plan.md".into(),
            sha256: "a".repeat(64),
            agent: "<head-agent-id>".into(),
        };
        let passage =
            |exact: &str, prefix: &str, suffix: &str, at: (usize, usize), lines: (u64, u64)| {
                Some(Passage {
                    exact: exact.into(),
                    prefix: Some(prefix.into()),
                    suffix: Some(suffix.into()),
                    start: Some(at.0),
                    end: Some(at.1),
                    start_line: lines.0,
                    end_line: lines.1,
                })
            };
        let drafts = [
            Draft {
                client_id: "c1".into(),
                kind: Kind::Comment,
                passage: None,
                text: "Good overview.".into(),
                replacement: None,
            },
            Draft {
                client_id: "c2".into(),
                kind: Kind::Question,
                passage: passage("three phases", "in ", ".", (10, 22), (3, 5)),
                text: "Why three?".into(),
                replacement: None,
            },
            Draft {
                client_id: "c3".into(),
                kind: Kind::Change,
                passage: passage("teh", "", "", (30, 33), (7, 7)),
                text: String::new(),
                replacement: Some("the".into()),
            },
        ];
        // No review of the file yet, so the round opens one.
        let (op, params) = round_request(&subject, None, &drafts, &[], &[], "send-open-1");
        assert_eq!(op, Op::CoreReviewCreate);
        assert_eq!(exchange["open"]["request"]["method"], op.name());
        assert_eq!(
            &params, sent_params,
            "the app sends what Prefrontal recorded"
        );
        let opened = sent(&body(&exchange["open"]["reply"])).unwrap();
        assert_eq!(opened.review, "<review-1>");
        assert_eq!(opened.notes["c2"], "n2");
        assert!(!opened.replayed);
        // The same round again is answered with the first review, sent once.
        assert!(sent(&body(&exchange["repeat"]["reply"])).unwrap().replayed);
    }

    #[test]
    fn notes_on_an_attachment_name_its_question_and_no_agent() {
        let exchange = vector(fixture!("reviews-v1/artifact-create.json"));
        let subject = Subject::Artifact {
            artifact: "<artifact-1>".into(),
            ask: "ask_attachment_design".into(),
            sha256: "43a0a2e15bb1fe51df3cc8e8c7a395019bf012c4b3443bd5ff18dffcfcfa0536".into(),
        };
        let drafts = [Draft {
            client_id: "a1".into(),
            kind: Kind::Question,
            passage: Some(Passage {
                exact: "First phase.".into(),
                start_line: 2,
                end_line: 2,
                ..Passage::default()
            }),
            text: "How long does the first phase take?".into(),
            replacement: None,
        }];
        let (_, params) = round_request(&subject, None, &drafts, &[], &[], "send-artifact-1");
        assert_eq!(&params, &exchange["create"]["request"]["params"]);
        assert_eq!(
            reviews_of_params(&subject),
            vector(fixture!("reviews-v1/list-by-artifact-ask.json"))["request"]["params"]
        );
    }

    /// Notes written on a file the question carried before it was revised
    /// open a review of that earlier file, as Prefrontal records it; a file the
    /// question never carried is refused.
    #[test]
    fn notes_on_an_earlier_attachment_name_that_file() {
        let case = vector(fixture!("reviews-v1/artifact-earlier-ask-revision.json"));
        for (version, artifact, sha256) in [
            (
                "earlierVersion",
                "<old-artifact>",
                "1126f48762b13b2841eca4131c40bf7f879ba639f04031d6344684d8ad0574fa",
            ),
            (
                "currentVersion",
                "<current-artifact>",
                "cd451beabbb89cb57c8bbd25f47a005a6a4e9e3f25104f67ff1727dc263f77d0",
            ),
        ] {
            let exchange = &case[version]["create"];
            let subject = Subject::Artifact {
                artifact: artifact.into(),
                ask: "ask_replaced_attachment".into(),
                sha256: sha256.into(),
            };
            let drafts = [Draft {
                client_id: "n".into(),
                kind: Kind::Comment,
                passage: None,
                text: "Sample review note on this version.".into(),
                replacement: None,
            }];
            let send_id = exchange["request"]["params"]["sendId"].as_str().unwrap();
            let (op, mut params) = round_request(&subject, None, &drafts, &[], &[], send_id);
            assert_eq!(op, Op::CoreReviewCreate);
            // The app names each note by its draft, so Prefrontal's answer maps
            // drafts to notes; this recording's request named none.
            for note in params["notes"].as_array_mut().unwrap() {
                note.as_object_mut().unwrap().remove("clientNoteId");
            }
            assert_eq!(&params, &exchange["request"]["params"], "{version}");
            let wire =
                serde_json::to_vec(&serde_json::json!({ "result": exchange["reply"] })).unwrap();
            assert_eq!(
                sent(&wire).unwrap().review,
                exchange["reply"]["review"]["id"]
            );
        }
        let refused = &case["neverAttached"]["error"];
        let error = CallError::Module(subc_protocol::ErrorBody::new(
            refused["code"].as_str().unwrap(),
            refused["message"].as_str().unwrap(),
        ));
        assert!(matches!(
            round_refusal(Op::CoreReviewRound, &error),
            NotSent::Refused(_)
        ));
    }

    #[test]
    fn a_document_already_reviewed_takes_a_round_on_its_newest_review() {
        let listed = vector(fixture!("reviews-v1/list-by-path.json"));
        let subject = Subject::File {
            path: "<project-root>/plan.md".into(),
            sha256: "b".repeat(64),
            agent: "<head-agent-id>".into(),
        };
        let mut asked = reviews_of_params(&subject);
        assert_eq!(
            asked.as_object_mut().unwrap().remove("agent"),
            Some("<head-agent-id>".into()),
            "only the reviews of the Fonso the notes go to"
        );
        assert_eq!(
            asked, listed["list"]["request"]["params"],
            "the app looks for the file's reviews as Prefrontal recorded it"
        );
        assert_eq!(
            newest_review(&body(&listed["list"]["reply"]), &subject)
                .unwrap()
                .as_deref(),
            Some("<review-2>"),
            "Prefrontal lists newest first"
        );
        let round = vector(fixture!("reviews-v1/second-round.json"));
        let drafts = [Draft {
            client_id: "c4".into(),
            kind: Kind::Comment,
            passage: None,
            text: "Clearer now.".into(),
            replacement: None,
        }];
        let (op, params) = round_request(
            &subject,
            Some("<review-1>"),
            &drafts,
            &[],
            &[],
            "send-round-2",
        );
        assert_eq!(op, Op::CoreReviewRound);
        assert_eq!(&params, &round["round"]["request"]["params"]);
        assert_eq!(
            sent(&body(&round["round"]["reply"])).unwrap().notes["c4"],
            "n4"
        );
        let none = serde_json::json!({ "nextCursor": null, "reviews": [] });
        assert_eq!(newest_review(&body(&none), &subject).unwrap(), None);
    }

    /// A round wakes the Fonso its review belongs to. So another Fonso's
    /// review of the same file is never the one to join, however new it is,
    /// and with no review of their own the notes open one.
    #[test]
    fn another_fonsos_review_of_the_file_is_never_joined() {
        let listed = vector(fixture!("reviews-v1/list-by-path.json"));
        let mut reply = listed["list"]["reply"].clone();
        reply["reviews"][0]["agentId"] = "agent_other".into();
        let subject = |agent: &str| Subject::File {
            path: "<project-root>/plan.md".into(),
            sha256: "b".repeat(64),
            agent: agent.into(),
        };
        let newest =
            |reply: &Value, agent: &str| newest_review(&body(reply), &subject(agent)).unwrap();
        assert_eq!(
            newest(&reply, "<head-agent-id>").as_deref(),
            Some("<review-1>")
        );
        assert_eq!(newest(&reply, "agent_other").as_deref(), Some("<review-2>"));
        let review = newest(&reply, "agent_third");
        assert_eq!(review, None);
        let drafts = [Draft {
            client_id: "d1".into(),
            kind: Kind::Comment,
            passage: None,
            text: "For the third.".into(),
            replacement: None,
        }];
        let (op, params) = round_request(
            &subject("agent_third"),
            review.as_deref(),
            &drafts,
            &[],
            &[],
            "send",
        );
        assert_eq!(op, Op::CoreReviewCreate);
        assert_eq!(params["agent"], "agent_third");
        // A row that doesn't say whose it is can't be told apart.
        reply["reviews"][0]
            .as_object_mut()
            .unwrap()
            .remove("agentId");
        reply["reviews"][1]
            .as_object_mut()
            .unwrap()
            .remove("agentId");
        assert_eq!(newest(&reply, "<head-agent-id>"), None);
    }

    #[test]
    fn a_refused_round_says_why_and_an_unanswered_one_may_have_gone() {
        let refusals = vector(fixture!("reviews-v1/refusals.json"));
        let refused = |error: &Value| {
            round_refusal(
                Op::CoreReviewRound,
                &CallError::Module(serde_json::from_value(error.clone()).unwrap()),
            )
        };
        assert_eq!(
            refused(&refusals["app_too_large"]["error"]),
            NotSent::Refused(
                "A note is too long: Agent Coordination takes up to 8192 bytes.".into()
            )
        );
        assert_eq!(
            refused(&refusals["file_unreadable"]["error"]),
            NotSent::Refused(
                "Agent Coordination can\u{2019}t read this file, so the notes weren\u{2019}t sent."
                    .into()
            )
        );
        let lost = CallError::OutcomeUnknown("read timed out".into());
        assert!(matches!(
            round_refusal(Op::CoreReviewRound, &lost),
            NotSent::Unknown(_)
        ));
    }

    /// Only a round that waiting helps reads as one that couldn't go for
    /// now: with no link, or while Prefrontal is busy. A refusal of what it
    /// carries, and a daemon too old for the app, stay final.
    #[test]
    fn a_round_that_waiting_helps_is_told_apart_from_one_refused_for_good() {
        let of = |error: CallError| round_refusal(Op::CoreReviewRound, &error);
        let answered =
            |code: &str| of(CallError::Module(subc_protocol::ErrorBody::new(code, "no")));
        assert!(matches!(
            of(crate::wire::no_link()),
            NotSent::NotNow(reason) if !reason.is_empty()
        ));
        for code in ["store_busy", "catalog_read_pending"] {
            assert!(matches!(answered(code), NotSent::NotNow(_)), "{code}");
        }
        for code in ["too_large", "invalid_subject", "store_error"] {
            assert!(matches!(answered(code), NotSent::Refused(_)), "{code}");
        }
        assert!(matches!(
            of(CallError::CapabilityAmbiguous {
                capability: "reviews".into(),
                claimants: Vec::new(),
            }),
            NotSent::Refused(_)
        ));
    }

    /// Core's recorded answers to a round sent while the Fonso moves and
    /// after: two of them say so, and the third is what a review that never
    /// was gets, too.
    #[test]
    fn a_round_refused_for_a_move_keeps_its_request_and_send_id() {
        use crate::wire::notes::{Last, Notes};
        for (name, text) in [
            ("moving", fixture!("reviews-v1/moving-refusal.json")),
            ("kept", fixture!("reviews-v1/moved-kept-refusal.json")),
            ("moved", fixture!("reviews-v1/moved-refusal.json")),
        ] {
            let exchange = vector(text);
            let params = &exchange["request"]["params"];
            let note = &params["notes"][0];
            let mut notes = Notes::new(Subject::File {
                path: "<project-root>/plan.md".into(),
                sha256: params["version"].as_str().unwrap().into(),
                agent: "<head-agent-id>".into(),
            });
            let id = notes.add(Kind::Comment, None);
            notes.edit(&id, Some(note["text"].as_str().unwrap().into()), None);
            notes.drafts[0].client_id = note["clientNoteId"].as_str().unwrap().into();
            let send = params["sendId"].as_str().unwrap();
            let round = notes.round_to_send(params["review"].as_str(), send);
            let round = round.unwrap();
            assert_eq!(&round.params, params, "{name}");

            let error = serde_json::from_value(exchange["error"].clone()).unwrap();
            let refusal = round_refusal(round.op(), &CallError::Module(error));
            let (NotSent::MoveRefusal(_, reason) | NotSent::NoReview(reason)) = &refusal else {
                panic!("{name}: {refusal:?}")
            };
            assert_eq!(matches!(refusal, NotSent::MoveRefusal(..)), name != "moved");
            assert!(
                !reason.contains('_') && !reason.contains("ddd"),
                "{name} reads {reason}"
            );
            let mut elsewhere = notes.clone();
            elsewhere.sent(Err(NotSent::Moved(reason.clone())), 1);
            assert_eq!(elsewhere.last, Some(Last::Refused(reason.clone())));
            assert!(elsewhere.refused_for_a_move());
            assert_eq!(elsewhere.round_to_send(None, "another"), Some(round));
            // From the computer the Fonso lives on it is final.
            notes.sent(Err(NotSent::NoReview(reason.clone())), 1);
            assert!(notes.round.is_none() && !notes.refused_for_a_move());
            assert_eq!(notes.drafts.len(), 1);
        }
    }

    #[test]
    fn a_note_that_is_too_long_is_named_and_a_round_on_a_watched_review_reads() {
        let refused = vector(fixture!("reviews-v1/note-too-large-refusal.json"));
        let error = serde_json::from_value(refused["error"].clone()).unwrap();
        assert_eq!(
            round_refusal(Op::CoreReviewRound, &CallError::Module(error)),
            NotSent::RefusedItem {
                part: "notes".into(),
                index: 1,
                code: "too_large".into(),
                reason: "A note is too long: Agent Coordination takes up to 8192 bytes.".into(),
            }
        );
        let round = &vector(fixture!("reviews-v1/watch-round-event.json"))["round"];
        let taken = sent(&body(&round["reply"])).unwrap();
        assert_eq!((taken.notes["cw1"].as_str(), taken.round), ("n5", Some(3)));
        // The state it was given just before shows in the review it returns.
        let set = &vector(fixture!("reviews-v1/watch-state-event.json"))["set"];
        let marked = &set["reply"]["note"];
        let detail = taken.detail.unwrap();
        let note = detail.notes.iter().find(|note| marked["id"] == note.id);
        assert_eq!(marked["state"], note.unwrap().state);
    }

    #[test]
    fn attachment_revision_refusals_and_unanswered_rounds_keep_drafts() {
        use crate::wire::notes::{Last, Notes};
        let subject = Subject::Artifact {
            artifact: "art_earlier".into(),
            ask: "ask_revised".into(),
            sha256: "a".repeat(64),
        };
        for code in [
            "invalid_request",
            "attachment_digest_mismatch",
            "unanswered",
        ] {
            let mut notes = Notes::new(subject.clone());
            let id = notes.add(Kind::Comment, None);
            notes.edit(&id, Some("Keep this review.".into()), None);
            let drafts = notes.drafts.clone();
            let round = notes.round_to_send(None, "first").unwrap();
            let error = if code == "unanswered" {
                CallError::OutcomeUnknown("read timed out".into())
            } else {
                CallError::Module(subc_protocol::ErrorBody::new(
                    code,
                    "failed the ask-association check",
                ))
            };
            let refusal = round_refusal(Op::CoreReviewRound, &error);
            if code == "attachment_digest_mismatch" {
                assert_eq!(refusal, NotSent::Refused("Agent Coordination's copy of this file differs from the one shown. Your notes are kept; close the file and open it again.".into()));
            }
            notes.sent(Err(refusal), 1);
            assert_eq!(notes.drafts, drafts, "{code} must keep every draft");
            assert_eq!(notes.subject, subject);
            if code == "unanswered" {
                assert!(matches!(notes.last, Some(Last::Unknown(_))));
                assert!(!notes.edit(&id, Some("Changed".into()), None));
                assert_eq!(notes.round_to_send(Some("rv_later"), "second"), Some(round));
            } else {
                assert!(matches!(notes.last, Some(Last::Refused(_))));
                assert!(notes.round.is_none());
                assert!(notes.edit(&id, Some("Edited after refusal".into()), None));
                let next = notes.round_to_send(None, "second").unwrap();
                assert_eq!(next.params["sendId"], "second");
                assert_eq!(next.params["notes"][0]["text"], "Edited after refusal");
            }
        }
    }

    #[test]
    fn only_a_change_to_this_reviews_contents_retires_its_revision() {
        let mut reviews = Reviews::default();
        let get = vector(fixture!("reviews-v1/artifact-get.json"));
        let (original, _) = detail(&get["reply"]).unwrap();
        let id = original.id.clone();
        reviews.begin_read(&id);
        assert_eq!(reviews.detail_revision(&id), None);
        assert!(reviews.apply_read(id.clone(), Ok((original.clone(), vec![]))));
        let first = reviews.detail_revision(&id).unwrap();
        let mut other = original.clone();
        other.id = "another-review".into();
        assert!(reviews.apply_sent(other));
        reviews.begin_read(&id);
        assert!(reviews.apply_read(id.clone(), Err("not reachable".into())));
        assert!(reviews.apply_read(id.clone(), Ok((original.clone(), vec![]))));
        assert!(!reviews.apply_sent(original.clone()));
        reviews.apply_note(&id, original.notes[0].clone());
        assert_eq!(reviews.detail_revision(&id), Some(first));

        let mut changed = original.clone();
        changed.notes[0].state = "done".into();
        reviews.apply_note(&id, changed.notes[0].clone());
        let marked = reviews.detail_revision(&id).unwrap();
        assert!(marked > first);
        assert!(reviews.apply_sent(original));
        let restored = reviews.detail_revision(&id).unwrap();
        assert!(restored > marked, "putting the note back is another edit");
        assert!(reviews.apply_read(id.clone(), Ok((changed, vec![]))));
        assert!(reviews.detail_revision(&id).unwrap() > restored);
    }

    #[test]
    fn a_review_reads_its_notes_rounds_and_document() {
        let get = vector(fixture!("reviews-v1/artifact-get.json"));
        assert_eq!(
            get["request"]["params"],
            serde_json::json!({ "review": "<artifact-review-1>" })
        );
        let (review, unreadable) = detail(&get["reply"]).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        assert_eq!(
            review.document,
            Document::Artifact {
                artifact: "<artifact-1>".into()
            }
        );
        // The review's own `askId` is null. The file's question is in its
        // subject, and without it nobody could answer a note.
        assert!(get["reply"]["askId"].is_null());
        let Some(Subject::Artifact { artifact, ask, .. }) = &review.subject else {
            panic!("{:?}", review.subject);
        };
        assert_eq!(
            (artifact.as_str(), ask.as_str()),
            ("<artifact-1>", "ask_attachment_design")
        );
        let first = &review.notes[0];
        assert_eq!(
            (first.kind.as_str(), first.round, first.state.as_str()),
            ("question", 1, "open")
        );
        let anchor = first.anchor.as_ref().unwrap();
        assert_eq!(
            (anchor.exact.as_deref(), anchor.start_line, anchor.end_line),
            (Some("First phase."), Some(2), Some(2))
        );
        assert!(
            review.notes[1].anchor.is_none(),
            "a note on the whole document has no anchor"
        );
        // The newest round's copy is the one the latest notes point into.
        assert_eq!(review.snapshot(), Some(("<artifact-1>", 47628, 2)));
    }

    #[test]
    fn a_rounds_copy_may_be_shared_too_large_or_missing() {
        let get = vector(fixture!("review-snapshots-v1/review-get.json"));
        let (review, _) = detail(&get["reply"]).unwrap();
        let copies: Vec<&Snapshot> = review.rounds.iter().map(|r| &r.snapshot).collect();
        assert_eq!(
            copies[0], copies[1],
            "an unchanged version reuses the first copy"
        );
        assert_eq!(copies[3], &Snapshot::TooLarge(20971521));
        assert_eq!(copies[4], &Snapshot::Unavailable("file_unreadable".into()));
        assert_eq!(
            review.document,
            Document::File {
                path: "<document-path>".into()
            }
        );
        // The newest stored copy, round 3's: rounds 4 and 5 kept none.
        assert_eq!(review.snapshot(), Some(("<snapshot-artifact-2>", 46, 3)));
    }

    #[test]
    fn a_reviews_versions_are_its_stored_copies_newest_first_each_with_its_rounds() {
        let get = vector(fixture!("review-snapshots-v1/review-get.json"));
        let (mut review, _) = detail(&get["reply"]).unwrap();
        assert_eq!(
            review.rounds[0].version, review.rounds[1].version,
            "rounds 1 and 2 were made on one version"
        );
        let versions = review.versions();
        let rounds: Vec<(&str, &[u64])> = versions
            .iter()
            .map(|v| (v.artifact.as_str(), v.rounds.as_slice()))
            .collect();
        assert_eq!(
            rounds,
            [
                ("<snapshot-artifact-2>", &[3][..]),
                ("<snapshot-artifact-1>", &[1, 2][..])
            ]
        );
        // A version's notes are those of the rounds made on it.
        let note = |id: &str, round: u64| Note {
            id: id.into(),
            kind: "comment".into(),
            round,
            anchor: None,
            text: String::new(),
            replacement: None,
            state: "open".into(),
            reason: None,
            replies: Vec::new(),
        };
        review.notes = vec![note("a", 1), note("b", 2), note("c", 3), note("d", 5)];
        let on = |v: &Version| {
            review
                .notes_on(v)
                .iter()
                .map(|n| n.id.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(on(&versions[1]), ["a", "b"]);
        assert_eq!(on(&versions[0]), ["c"]);
    }

    #[test]
    fn a_code_change_names_its_files_and_an_agents_reply_its_author() {
        let diff = vector(fixture!("reviews-v1/diff-review.json"));
        let subject = diff["create"]["reply"]["review"]["subject"].clone();
        let Document::Diff { files, base, .. } = document(&subject) else {
            panic!("a diff")
        };
        assert_eq!(base, "ed8aa699c029a0891bc531ef7a2018bf554fc268");
        assert_eq!(
            (files[1].confidence.as_str(), files[1].reason.as_deref()),
            ("low", Some("Adds a call on the hot path."))
        );
        let reply = vector(fixture!("reviews-v1/agent-reply.json"));
        let note = note(&reply["reply"]["result"]["note"]).unwrap();
        assert_eq!(note.replies.len(), 1);
        assert!(note.replies[0].agent);
        assert_eq!(note.replies[0].text, "Three is the minimum we need.");
    }

    #[test]
    fn the_wire_decoders_read_a_review_and_its_changes_from_their_wrapped_bodies() {
        let get = vector(fixture!("review-snapshots-v1/review-get.json"));
        let (detail, unreadable) = decode_detail(&body(&get["reply"])).unwrap();
        assert!(unreadable.is_empty());
        assert_eq!(detail, detail_of(&get["reply"]));
        assert_eq!(detail.versions().len(), 2);
        let diff = vector(fixture!("reviews-v1/diff-review.json"));
        let page = decode_changes(&body(&diff["firstPage"]["reply"])).unwrap();
        assert_eq!(page, changes(&diff["firstPage"]["reply"]).unwrap());
        assert_eq!((page.round, page.total), (1, 3));
        assert!(decode_changes(b"{\"result\": {}}").is_err());
    }

    #[test]
    fn a_code_changes_files_come_with_their_hunks_page_by_page() {
        let diff = vector(fixture!("reviews-v1/diff-review.json"));
        let page = &diff["firstPage"];
        assert_eq!(
            diff_params("<review-3>", 1, None),
            page["request"]["params"]
        );
        assert_eq!(diff_params("r", 2, Some("50"))["fileCursor"], "50");
        let changes = changes(&page["reply"]).unwrap();
        assert_eq!(
            (changes.round, changes.total, changes.next.as_deref()),
            (1, 3, None)
        );
        let a = &changes.files[0];
        assert_eq!(
            (a.path.as_str(), a.status.as_str(), a.confidence.as_str()),
            ("a.rs", "modified", "low")
        );
        assert!(a.hunks.starts_with("@@ -1 +1,3 @@\n-fn a() {}"));
        assert_eq!(
            (
                changes.files[2].status.as_str(),
                changes.files[2].hunks.as_str()
            ),
            ("renamed", "")
        );

        // A later page adds its files; a first page, such as a newer round's,
        // replaces what is held.
        let first = Changes {
            next: Some("2".into()),
            files: changes.files[..2].to_vec(),
            ..changes.clone()
        };
        let rest = Changes {
            next: None,
            files: changes.files[2..].to_vec(),
            ..changes.clone()
        };
        let mut held = Some(first.clone());
        merge(&mut held, rest, true);
        assert_eq!(
            held.as_ref().map(|c| (c.files.len(), c.next.clone())),
            Some((3, None))
        );
        let newer = Changes { round: 2, ..first };
        merge(&mut held, newer, false);
        assert_eq!(held.map(|c| (c.round, c.files.len())), Some((2, 2)));
    }
}
