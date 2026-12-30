//! The artifacts and the reviews of them, from Prefrontal, and an
//! artifact's content.
//!
//! A list is one Alfonso's, or a [`Scope`]'s: every Alfonso's, or a
//! workspace's, narrowed to a project or an Alfonso. One Alfonso's list is
//! the first page of `artifact.list_for_user {agentId, limit}`, the list the
//! Artifacts place reads narrowed to that Alfonso, so both show the same
//! rows, and of `review.list {agent, limit}`: its reviews of a file, of a
//! diff, or of an artifact attached to an ask. `artifact.list_for_user` and
//! `review.list_for_user`, with optional `workspaceId`, `projectId` and
//! `agentId` filters, return a scope's the same way, each row naming its
//! Alfonso and, when it has one, its project, and continue page by page from
//! `nextCursor`. As in the iOS app, a review of an artifact stands in for that
//! artifact's own row, and a review whose ask still waits on the person is
//! left out: the ask shows it. Prefrontal's contract admits this app to these
//! lists as a local caller with no session of its own. A scope's list alone
//! in sight follows its first-page watches; several in sight share one pair
//! of watches of the unrestricted list, which only says when they may have
//! changed ([`place_watch`]). One Alfonso's list, a list with no watch of its
//! own and one whose watch is down fall back to reads every [`REREAD`].
//! Loaded older pages are re-read when a first page changes, up to
//! [`MAX_PAGES`].
//!
//! An artifact's bytes come from `artifact.stat` and `artifact.read_range`,
//! up to a megabyte a call; a link artifact has no bytes, only its URL. The
//! app reads an artifact only when it fits the read's limit. A
//! sealed artifact never changes, so verified bytes can be reused; one
//! still growing, or one whose read failed, is read again
//! every [`REREAD`] while it shows. Records are decoded as prefrontal's
//! `artifact-list-operator-v1`, `content-list-for-user-v1`,
//! `artifacts-list-v1`, `artifact-reader-v1`, `artifact-range-v1` and
//! `review-list-v1` vectors pin them. The app asks a scope's list without
//! `include`, so Prefrontal leaves out the copies it makes itself and folds
//! copies of one file into one row ([`Record::copies`]).

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

use serde::Deserialize;
use serde_json::Value;
use subc_client_rs::{CallError, SubcConsumer};

use super::conn::Conn;
#[cfg(test)]
use super::request;
use super::{Op, SnapshotEvent, SnapshotWatch, call_options};
use crate::reader_timing::ReadSpan;

mod place_reads;

pub use alfonso_chat::files::{Kind, bare, kind_for, kind_of_path};

pub use place_reads::{
    Changes, HintAsk, MAX_READS, PlaceAnswers, PlaceWatch, Start, WatchHints, place_watch,
};

/// How often a list that shows is read again.
pub const REREAD: Duration = Duration::from_secs(30);

/// The byte limit for ordinary reads and for files not opened in a preview.
pub const MAX_BYTES: u64 = 8 * 1024 * 1024;

/// The most `artifact.read_range` returns in one call.
const RANGE: u64 = 1024 * 1024;

/// The `limit` sent with each of the artifact and review list requests.
const PAGE: u64 = 50;

/// The most pages of a scope's list a re-read reads again, so a list the
/// person scrolled far down does not turn every re-read into a long one.
const MAX_PAGES: usize = 10;

/// Whose an artifact or review is, as a scope's list names it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Owner {
    pub agent: String,
    /// The registry's display name.
    pub name: String,
    /// The project it belongs to, when it has one.
    pub project: Option<String>,
    /// That project's first root folder.
    pub root: Option<String>,
}

/// What a scope's list holds: every Alfonso's artifacts, or a workspace's,
/// narrowed to a project or an Alfonso; the filters combine.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scope {
    pub workspace: Option<String>,
    pub project: Option<String>,
    pub agent: Option<String>,
}

impl Scope {
    /// The scope's key among the lists and picks. It starts with '@', which
    /// no agent id does, so one map holds both kinds of list. Each id is
    /// written with its '%', '|' and '@' escaped, so no id can split into
    /// two parts, and no scope's key starts with "@@": the Artifacts place
    /// names a union of scopes that way (`artifacts_list::plan`), and such a
    /// key is no scope's.
    pub fn key(&self) -> String {
        let part = |value: &Option<String>| escape(value.as_deref().unwrap_or_default());
        format!(
            "@{}|{}|{}",
            part(&self.workspace),
            part(&self.project),
            part(&self.agent)
        )
    }

    /// The scope a key names, when it names one.
    pub fn of_key(key: &str) -> Option<Scope> {
        let rest = key.strip_prefix('@')?;
        if rest.starts_with('@') {
            return None;
        }
        let mut parts = rest.splitn(3, '|');
        let mut next = || parts.next().filter(|part| !part.is_empty()).map(unescape);
        Some(Scope {
            workspace: next(),
            project: next(),
            agent: next(),
        })
    }

    /// The params of one page of a scope's list.
    pub fn params(&self, cursor: Option<&str>) -> Value {
        let mut params = serde_json::json!({ "limit": PAGE });
        for (key, value) in [
            ("workspaceId", &self.workspace),
            ("projectId", &self.project),
            ("agentId", &self.agent),
        ] {
            if let Some(value) = value {
                params[key] = value.clone().into();
            }
        }
        if let Some(cursor) = cursor {
            params["cursor"] = cursor.into();
        }
        params
    }
}

/// An id as one part of a scope's key: '%', '|' and '@' written as `%25`,
/// `%7C` and `%40`. An ordinary id, of letters, digits, '-' and '_', is
/// written as it is.
fn escape(id: &str) -> String {
    let mut written = String::with_capacity(id.len());
    for c in id.chars() {
        match c {
            '%' => written.push_str("%25"),
            '|' => written.push_str("%7C"),
            '@' => written.push_str("%40"),
            c => written.push(c),
        }
    }
    written
}

/// The id [`escape`] wrote as `part`, read from the start, so an escaped
/// '%' is never read as the start of another escape.
fn unescape(part: &str) -> String {
    let mut id = String::with_capacity(part.len());
    let mut rest = part;
    while let Some(at) = rest.find('%') {
        id.push_str(&rest[..at]);
        let escaped = &rest[at..];
        let (c, len) = match escaped.get(..3) {
            Some("%25") => ('%', 3),
            Some("%7C") => ('|', 3),
            Some("%40") => ('@', 3),
            _ => ('%', 1),
        };
        id.push(c);
        rest = &escaped[len..];
    }
    id.push_str(rest);
    id
}

/// The fields of Prefrontal's artifact record this view uses.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Record {
    pub artifact_id: String,
    pub title: String,
    pub mime: String,
    /// Null for a link, which has no bytes.
    pub byte_count: Option<u64>,
    /// "file" or "link" today; any other word is kept as it is.
    pub kind: String,
    pub created_at: i64,
    /// Only present for a file published by a module for an Alfonso.
    #[serde(default, rename = "madeBy")]
    pub made_by: Option<String>,
    /// A link's address.
    pub url: Option<String>,
    /// Whose it is: `artifact.list_for_user` names the Alfonso and its
    /// project; the older `artifact.list` did not, so these may be absent.
    #[serde(rename = "agentId", default)]
    pub owner_agent: Option<String>,
    #[serde(rename = "agentName", default)]
    pub owner_name: Option<String>,
    #[serde(rename = "projectId", default)]
    pub owner_project: Option<String>,
    #[serde(rename = "projectRoot", default)]
    pub owner_root: Option<String>,
    /// Why the artifact exists, as Prefrontal's list says it. Absent from a
    /// Prefrontal older than the `artifacts-list-v1` contract, which names no
    /// origin, so none is known.
    #[serde(default)]
    pub origin: Option<Origin>,
    /// Every copy of the same file this row stands for, newest first, once
    /// per question it is attached to. Empty where the list sends none (an
    /// older Prefrontal): no copies are known, and the row stands for itself
    /// alone.
    #[serde(default)]
    pub copies: Vec<Copied>,
}

/// Why an artifact exists, as Prefrontal reads it from what points at it.
/// The default list leaves out the copies Prefrontal makes itself (a page's
/// sealed bundle and the files in it, a review round's snapshot); a list
/// read with every origin can hold them.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(from = "String")]
pub enum Origin {
    /// Published by an agent.
    Published,
    /// Attached to a question.
    AskAttachment,
    /// The copy a review round shows.
    ReviewSnapshot,
    /// The manifest of a sealed page.
    PageBundle,
    /// A file copied into a sealed page.
    BundleMember,
    /// A word this app doesn't know, kept as it came rather than refusing
    /// the row; the contract says to treat it as listed, like `Published`.
    Other(String),
}

impl From<String> for Origin {
    fn from(word: String) -> Self {
        match word.as_str() {
            "published" => Origin::Published,
            "ask_attachment" => Origin::AskAttachment,
            "review_snapshot" => Origin::ReviewSnapshot,
            "page_bundle" => Origin::PageBundle,
            "bundle_member" => Origin::BundleMember,
            _ => Origin::Other(word),
        }
    }
}

/// One copy a collapsed row stands for: its artifact, and the question it
/// is attached to when it is attached to one.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Copied {
    #[serde(rename = "artifactId")]
    pub artifact: String,
    /// Absent for a copy attached to no question.
    #[serde(rename = "askId", default)]
    pub ask: Option<String>,
}

impl Record {
    /// How many different questions the row's copies are attached to.
    pub fn questions(&self) -> usize {
        let mut asks: Vec<&str> = self
            .copies
            .iter()
            .filter_map(|c| c.ask.as_deref())
            .collect();
        asks.sort_unstable();
        asks.dedup();
        asks.len()
    }

    fn owner(&self) -> Option<Owner> {
        Some(Owner {
            agent: self.owner_agent.clone()?,
            name: self.owner_name.clone()?,
            project: self.owner_project.clone(),
            root: self.owner_root.clone(),
        })
    }
}

#[derive(Deserialize)]
struct ArtifactPage {
    items: Vec<Value>,
    /// Where a scope's list continues; one Alfonso's list sends none.
    #[serde(rename = "nextCursor", default)]
    next: Option<String>,
}

/// The fields of a `review.list` row this view uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub id: String,
    pub title: String,
    pub subject: Subject,
    /// The ask the review answers, when one asked for it.
    pub ask: Option<String>,
    pub notes: u64,
    pub open_notes: u64,
    pub updated_at: i64,
    pub last_agent_reply_at: Option<i64>,
    /// Whose it is, when a scope's list names it.
    pub owner: Option<Owner>,
}

/// What a review is of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subject {
    File {
        path: String,
    },
    Diff,
    Artifact {
        artifact: String,
        /// Older review subjects don't say what type the attachment is.
        mime: Option<String>,
        /// Absent when the review doesn't report a size for the attachment.
        byte_count: Option<u64>,
    },
    /// A subject kind this app does not recognize.
    Other(String),
}

/// One row of the list: an artifact, or a review standing in for one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Unique in the list: the artifact's or the review's id.
    pub id: String,
    pub title: String,
    pub kind: Kind,
    /// "Markdown · 3.2 KB", "2 open notes", the host of a link.
    pub detail: String,
    /// What orders the row and says how recent it is: an artifact's creation
    /// time, or a review's latest update or reply from the agent.
    pub at: i64,
    /// The artifact to open, when the row has one.
    pub artifact: Option<Record>,
    /// The review the row is, when it is one.
    pub review: Option<Review>,
    /// Whose it is, when a scope's list names it.
    pub owner: Option<Owner>,
}

/// One list's rows from several lists of it, newest first as each list
/// orders its own, and one row per id: an id an earlier list holds is that
/// list's, so two computers' rows of one id never both show, and what opens
/// it goes to one computer. Each list may be a filtered view of one.
pub fn join_rows<'a, L: IntoIterator<Item = &'a Arc<Row>>>(
    lists: impl IntoIterator<Item = L>,
) -> Vec<Arc<Row>> {
    let mut seen = HashSet::new();
    let mut rows: Vec<Arc<Row>> = lists
        .into_iter()
        .flatten()
        .filter(|row| seen.insert(row.id.as_str()))
        .cloned()
        .collect();
    rows.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| b.id.cmp(&a.id)));
    rows
}

impl Row {
    /// Whether the row is, or opens, the artifact or review `id`.
    pub fn names(&self, id: &str) -> bool {
        self.id == id
            || self
                .artifact
                .as_ref()
                .is_some_and(|record| record.artifact_id == id)
            || self.review.as_ref().is_some_and(|review| {
                matches!(&review.subject, Subject::Artifact { artifact, .. } if artifact == id)
            })
    }
}

/// One Alfonso's list, or a scope's, as last read.
#[derive(Default)]
pub struct Listing {
    /// Shared, so that joining this list with others and drawing it copy no
    /// row.
    pub rows: Vec<Arc<Row>>,
    /// What the rows were merged from, kept to merge again when a page
    /// arrives.
    records: Vec<Record>,
    reviews: Vec<Review>,
    /// Where a scope's artifacts and reviews continue, while either does.
    next: (Option<String>, Option<String>),
    /// How many pages of a scope's list the person loaded.
    pages: usize,
    /// A read has answered, so an empty list is known to be empty.
    pub read: bool,
    /// Why the last read failed; the rows held stay.
    pub failed: Option<String>,
    asked: Option<Instant>,
    reading: bool,
    /// Both watches and combined reads use the artifact watch's arrival queue.
    pub watches: [SnapshotWatch<Page>; 2],
    /// The numbers of the place's reads whose answers wait in that queue, in
    /// the order they were sent ([`PlaceAnswers`]).
    answers: Arc<std::sync::Mutex<std::collections::VecDeque<u64>>>,
    /// For each watch, artifacts then reviews, the read its hints asked for
    /// while the list is in sight, and the newest hint since. Let go when the
    /// list leaves sight or the watch stops.
    hints: [place_reads::WatchHints; 2],
    first: (usize, usize),
    received: [bool; 2],
    refresh_pending: bool,
}

impl Listing {
    /// Whether either of its artifacts and its reviews has a page not read
    /// yet.
    pub fn continues(&self) -> bool {
        self.next.0.is_some() || self.next.1.is_some()
    }
}

/// An artifact's content, as far as it was read.
#[derive(Clone, Debug)]
pub enum Content {
    Reading,
    /// `sealed` once the artifact can no longer change.
    Bytes {
        mime: String,
        bytes: Arc<Vec<u8>>,
        sealed: bool,
        at: Instant,
    },
    /// Larger than the limit for this read.
    TooLarge {
        size: u64,
        limit: u64,
        preview: bool,
    },
    Failed {
        reason: String,
        at: Instant,
    },
}

impl Content {
    /// Whether this is all there is to read for now.
    fn current(&self) -> bool {
        match self {
            Content::Reading | Content::TooLarge { .. } | Content::Bytes { sealed: true, .. } => {
                true
            }
            Content::Bytes { at, .. } | Content::Failed { at, .. } => at.elapsed() < REREAD,
        }
    }
}

/// How many file bytes can be kept for reopening across all readers. The
/// reader also reads ahead the pictures beside the one picked, which land
/// here, and screenshots take up to a megabyte or so each.
pub const KEPT_BYTES: usize = 512 * 1024 * 1024;

/// Shared bytes, keyed by artifact identity rather than how it was read.
pub struct ContentCache {
    files: HashMap<String, CachedFile>,
    bytes: usize,
    limit: usize,
    used: u64,
}

struct CachedFile {
    content: Content,
    description: Option<Described>,
    original: Option<OriginalFile>,
    size: usize,
    used: u64,
}

impl Default for ContentCache {
    fn default() -> Self {
        Self::with_limit(KEPT_BYTES)
    }
}

impl ContentCache {
    fn with_limit(limit: usize) -> Self {
        Self {
            files: HashMap::new(),
            bytes: 0,
            limit,
            used: 0,
        }
    }

    pub fn get(&self, id: &str) -> Option<&Content> {
        Some(&self.files.get(id)?.content)
    }

    pub fn original(&self, id: &str) -> Option<&OriginalFile> {
        self.files.get(id)?.original.as_ref()
    }

    /// Opening a file makes it less likely to be dropped than other files.
    pub fn open(&mut self, id: &str) -> Option<(Content, Option<Described>)> {
        let file = self.files.get_mut(id)?;
        self.used += 1;
        file.used = self.used;
        Some((file.content.clone(), file.description.clone()))
    }

    /// An attachment can supply the bytes before another reader has its description.
    pub fn describe(&mut self, id: &str, description: Described) {
        if let Some(file) = self.files.get_mut(id) {
            file.description = Some(description);
        }
    }

    /// Returns whether newly available bytes can change a reader's display.
    pub fn remember(&mut self, read: &ReadContent, description: Option<Described>) -> bool {
        let (Some(id), Content::Bytes { bytes, .. }) = (&read.verified_id, &read.content) else {
            return false;
        };
        let size = bytes.len();
        if size > self.limit {
            return false;
        }
        if self.open(id).is_some() {
            if let Some(description) = description {
                self.describe(id, description);
            }
            return false;
        }
        while size > self.limit - self.bytes {
            let oldest = self
                .files
                .iter()
                .min_by_key(|(_, file)| file.used)
                .unwrap()
                .0
                .clone();
            self.bytes -= self.files.remove(&oldest).unwrap().size;
        }
        self.used += 1;
        self.bytes += size;
        self.files.insert(
            id.clone(),
            CachedFile {
                content: read.content.clone(),
                description,
                original: read.original.clone(),
                size,
                used: self.used,
            },
        );
        true
    }
}

#[derive(Default)]
pub struct Artifacts {
    pub by_agent: HashMap<String, Listing>,
    pub content: ContentCache,
    /// Display state for the artifact panes in sight, not for reopening.
    visible_content: HashMap<String, VisibleContent>,
    /// The files the artifact panes show now, as the last poll named them.
    in_sight: HashSet<String>,
    /// Files read ahead of a reader showing them, each with whether its
    /// read is still on its way. A file stays here while it is wanted
    /// ahead, so a read that kept nothing is not made again and again.
    ahead: HashMap<String, bool>,
    /// Which of the Artifacts place's lists are in sight, and which of
    /// their reads are under way.
    place: place_reads::PlaceReads,
}

struct VisibleContent {
    content: Content,
    read: Option<ReadSpan>,
    /// A read of it is on its way while `content` stays in sight.
    again: bool,
}

impl Artifacts {
    /// What a read of the list `key` names asks for: one agent's first page
    /// of each, or a scope's from its first page again for as many pages as
    /// the person loaded, up to [`MAX_PAGES`]. `None` while a read is on its
    /// way or one was asked for within [`REREAD`]. Changes nothing.
    pub fn read_request(&self, key: &str) -> Option<Fetch> {
        let listing = self.by_agent.get(key);
        if listing.is_some_and(|l| l.failed.is_none() && l.watches.iter().all(SnapshotWatch::live))
        {
            return None;
        }
        if listing.is_some_and(|l| l.reading || l.asked.is_some_and(|at| at.elapsed() < REREAD)) {
            return None;
        }
        Some(Fetch::Fresh(
            listing.map_or(1, |l| l.pages.clamp(1, MAX_PAGES)),
        ))
    }

    /// What a read of a scope's next page asks for, while its list continues
    /// and no read is on its way. Changes nothing.
    pub fn more_request(&self, key: &str) -> Option<Fetch> {
        let listing = self.by_agent.get(key)?;
        if listing.reading
            || Scope::of_key(key).is_none()
            || (listing.next.0.is_none() && listing.next.1.is_none())
        {
            return None;
        }
        let (artifacts, reviews) = listing.next.clone();
        Some(Fetch::Next(artifacts, reviews))
    }

    /// Whether the list `key` names has pages not read yet.
    pub fn continues(&self, key: &str) -> bool {
        self.by_agent.get(key).is_some_and(Listing::continues)
    }

    /// Makes every list held due for a fresh read at once, as when a watch
    /// of the computer they are read from says its lists changed. A read
    /// already on its way is left to land.
    pub fn read_again(&mut self) {
        for listing in self.by_agent.values_mut() {
            listing.asked = None;
        }
    }

    /// The connection these lists are read over was replaced. The rows and
    /// files that were read stay in sight, and every list is read again. No
    /// read or watch of the old connection is waited for any more.
    pub fn relink(&mut self) {
        for listing in self.by_agent.values_mut() {
            let was = std::mem::take(listing);
            *listing = Listing {
                rows: was.rows,
                records: was.records,
                reviews: was.reviews,
                next: was.next,
                pages: was.pages,
                read: was.read,
                failed: was.failed,
                first: was.first,
                received: was.received,
                ..Listing::default()
            };
        }
        self.visible_content
            .retain(|_, held| !matches!(held.content, Content::Reading));
        for held in self.visible_content.values_mut() {
            held.again = false;
        }
        self.ahead.clear();
        self.place.relink();
    }

    /// Records a read of the list `key` as under way.
    pub fn begin(&mut self, key: &str, fetch: &Fetch) {
        let listing = self.by_agent.entry(key.to_string()).or_default();
        listing.reading = true;
        if matches!(fetch, Fetch::Fresh(_)) {
            listing.asked = Some(Instant::now());
        }
    }

    /// Applies a read of the list `key`: a fresh read replaces the rows, a
    /// next page adds to them. `waiting` names the asks still waiting on the
    /// person, whose reviews stay out of the list. The rows held stay when it
    /// fails. Reports changes to the rows, cursors or status.
    pub fn apply_page(
        &mut self,
        key: &str,
        fresh: bool,
        result: Result<Page, String>,
        waiting: &[String],
    ) -> bool {
        self.apply_page_read(key, fresh, result, waiting, true)
    }

    fn apply_page_read(
        &mut self,
        key: &str,
        fresh: bool,
        result: Result<Page, String>,
        waiting: &[String],
        ends_read: bool,
    ) -> bool {
        let listing = self.by_agent.entry(key.to_string()).or_default();
        let ended_read = ends_read
            && result
                .as_ref()
                .map_or(true, |page| page.part == ListPart::Both)
            && std::mem::take(&mut listing.reading);
        let changed = match result {
            Ok(page) => {
                for line in &page.unreadable {
                    log_line!("artifacts: skipped {line}");
                }
                if fresh {
                    if page.part != ListPart::Reviews {
                        if page.part == ListPart::Artifacts {
                            let (records, first) = replace_head(
                                std::mem::take(&mut listing.records),
                                listing.first.0,
                                page.records,
                                |r| r.artifact_id.clone(),
                            );
                            listing.records = records;
                            listing.first.0 = first;
                        } else {
                            listing.records = page.records;
                            listing.first.0 = page.first.0;
                        }
                        listing.received[0] = true;
                    }
                    if page.part != ListPart::Artifacts {
                        if page.part == ListPart::Reviews {
                            let (reviews, first) = replace_head(
                                std::mem::take(&mut listing.reviews),
                                listing.first.1,
                                page.reviews,
                                |r| r.id.clone(),
                            );
                            listing.reviews = reviews;
                            listing.first.1 = first;
                        } else {
                            listing.reviews = page.reviews;
                            listing.first.1 = page.first.1;
                        }
                        listing.received[1] = true;
                    }
                    listing.pages = listing.pages.max(1);
                } else {
                    // Pages continue from a fixed boundary, but a re-read in
                    // between may already hold a row.
                    for record in page.records {
                        if !listing
                            .records
                            .iter()
                            .any(|r| r.artifact_id == record.artifact_id)
                        {
                            listing.records.push(record);
                        }
                    }
                    for review in page.reviews {
                        if !listing.reviews.iter().any(|r| r.id == review.id) {
                            listing.reviews.push(review);
                        }
                    }
                    listing.pages += 1;
                }
                let mut cursor_changed = false;
                if page.part == ListPart::Both || listing.pages == 1 {
                    if page.part != ListPart::Reviews {
                        cursor_changed |= listing.next.0 != page.next.0;
                        listing.next.0 = page.next.0;
                    }
                    if page.part != ListPart::Artifacts {
                        cursor_changed |= listing.next.1 != page.next.1;
                        listing.next.1 = page.next.1;
                    }
                }
                let rows = rows(listing.records.clone(), listing.reviews.clone(), waiting);
                let rows_changed = listing.rows != rows;
                if rows_changed {
                    listing.rows = rows;
                }
                let read = listing.received.iter().all(|read| *read);
                let first_or_unread = std::mem::replace(&mut listing.read, read) != read;
                listing.failed.take().is_some() || cursor_changed || rows_changed || first_or_unread
            }
            Err(reason) => {
                log_line!("artifacts: {reason}");
                if listing.failed.as_ref() == Some(&reason) {
                    false
                } else {
                    listing.failed = Some(reason);
                    true
                }
            }
        };
        ended_read || changed
    }

    /// Installs one arrival queue for the two lists a scope combines.
    pub fn receiver(
        &mut self,
        key: &str,
    ) -> Option<tokio::sync::mpsc::UnboundedReceiver<SnapshotEvent<Page>>> {
        let listing = self.by_agent.entry(key.to_string()).or_default();
        let receiver = listing.watches[0].receiver()?;
        let tx = listing.watches[0].sender();
        listing.watches[1].share_sender(tx);
        Some(receiver)
    }

    /// Applies snapshots with the read's decoder and merge path. Follow-up
    /// reads return to this queue, including refreshes of already loaded pages.
    /// Returns a follow-up separately from whether any visible reading changed.
    pub fn apply_event(
        &mut self,
        key: &str,
        event: SnapshotEvent<Page>,
        waiting: &[String],
    ) -> (Option<ListAction>, bool) {
        // The number a place read or a hint read sent with its answer
        // ([`PlaceAnswers`]), taken as the queue reaches the answer.
        let ticket = matches!(event, SnapshotEvent::Read(_) | SnapshotEvent::HintRead(..))
            .then(|| self.landed_ticket(key))
            .flatten();
        // A place read's answer counts only while its read is still the
        // list's when it lands.
        if matches!(event, SnapshotEvent::Read(_))
            && ticket.is_some_and(|ticket| !self.place_finish(key, ticket))
        {
            return (None, false);
        }
        let listing = self.by_agent.entry(key.to_string()).or_default();
        let mut changed = false;
        if let Some(op) = event.source() {
            let index = list_index(op);
            let hints = &mut listing.hints[index];
            let mut newer = None;
            match &event {
                // A hint read's answer counts only while it answers the read
                // under way: not one let go when the list left sight or the
                // watch stopped, nor one a full snapshot stood in for since,
                // and none of those ends the read under way now.
                SnapshotEvent::HintRead(_, digest, _) => match hints.landed(ticket, digest) {
                    Some(since) => newer = since,
                    None => return (None, false),
                },
                SnapshotEvent::Versioned(..) => hints.superseded(),
                SnapshotEvent::WatchStopped(_) | SnapshotEvent::WatchNotOffered(_) => {
                    *hints = Default::default()
                }
                _ => {}
            }
            let watch = &mut listing.watches[index];
            changed = match &event {
                SnapshotEvent::Versioned(_, _, _, digest) => !watch.has_digest(digest),
                SnapshotEvent::HintRead(_, digest, Ok(_)) => !watch.has_digest(digest),
                _ => false,
            };
            watch.status(&event);
            if let SnapshotEvent::Hint(_, digest) = &event {
                let held = watch.has_digest(digest);
                let place = &mut self.place;
                let ask = hints.hint(digest, held, || place.number());
                return (ask.map(|ask| ListAction::Hint(op, ask)), false);
            }
            // Hints came while the read that landed was under way: one fresh
            // read of the list catches it up to the newest.
            if newer.is_some_and(|newer| !watch.has_digest(&newer)) {
                listing.refresh_pending = true;
            }
        }
        if changed && listing.pages > 1 {
            listing.refresh_pending = true;
        }
        let visible = match event {
            SnapshotEvent::Read(result) => {
                let fresh = result.as_ref().is_ok_and(|(page, _)| page.fresh);
                self.apply_page(
                    key,
                    fresh,
                    result.map(|(mut page, unreadable)| {
                        page.unreadable.extend(unreadable);
                        page
                    }),
                    waiting,
                )
            }
            SnapshotEvent::HintRead(_, _, result) => self.apply_page_read(
                key,
                true,
                result.map(|(mut page, unreadable)| {
                    page.unreadable.extend(unreadable);
                    page
                }),
                waiting,
                false,
            ),
            SnapshotEvent::Versioned(_, mut page, unreadable, _)
            | SnapshotEvent::Notice(mut page, unreadable) => {
                page.unreadable.extend(unreadable);
                self.apply_page(key, true, Ok(page), waiting)
            }
            SnapshotEvent::WatchDown(_, Some(reason)) | SnapshotEvent::Down(Some(reason)) => {
                log_line!("artifacts: the watch ended: {reason}");
                false
            }
            _ => false,
        };
        let listing = self.by_agent.get_mut(key).unwrap();
        if listing.refresh_pending && !listing.reading {
            listing.refresh_pending = false;
            (
                Some(ListAction::Refresh(Fetch::Fresh(
                    listing.pages.clamp(1, MAX_PAGES),
                ))),
                visible,
            )
        } else {
            (None, visible)
        }
    }

    /// The pane can draw cached bytes even before its first poll.
    pub fn shown_content(&self, id: &str) -> Option<&Content> {
        self.content
            .get(id)
            .or_else(|| self.visible_content.get(id).map(|held| &held.content))
    }

    /// Keep a showing file on screen even if another read evicts it. Once
    /// it leaves sight, only a verified file still in the cache can reopen.
    pub fn showing_content(&mut self, ids: &[String]) {
        self.in_sight = ids.iter().cloned().collect();
        self.visible_content.retain(|id, _| ids.contains(id));
        for id in ids {
            if !self.visible_content.contains_key(id)
                && let Some((content, _)) = self.content.open(id)
            {
                self.visible_content.insert(
                    id.clone(),
                    VisibleContent {
                        content,
                        read: None,
                        again: false,
                    },
                );
            }
        }
    }

    pub fn visible_read(&self, id: &str) -> Option<ReadSpan> {
        self.visible_content.get(id)?.read
    }

    /// The files of `ids`, wanted ahead of a reader showing them, whose
    /// reads are due: neither held nor read ahead already while they have
    /// been wanted. Forgets the files no longer wanted ahead.
    pub fn ahead_due(&mut self, ids: &[String]) -> Vec<String> {
        self.ahead.retain(|id, _| ids.contains(id));
        ids.iter()
            .filter(|id| !self.ahead.contains_key(*id) && self.content_due(id))
            .cloned()
            .collect()
    }

    /// Records the read of `id` made ahead as on its way.
    pub fn begin_ahead(&mut self, id: &str) {
        self.ahead.insert(id.to_owned(), true);
    }

    /// Whether a read of `id` made ahead is on its way: a pane that comes
    /// to show it waits for that read rather than making its own.
    pub fn reading_ahead(&self, id: &str) -> bool {
        self.ahead.get(id).copied().unwrap_or(false)
    }

    /// Takes a read made ahead: its bytes are kept for reopening when
    /// verified ([`Artifacts::finish_content`]). Returns whether that
    /// changed what a pane in sight shows.
    pub fn finish_ahead(
        &mut self,
        id: String,
        result: Result<ReadContent, String>,
        read_span: ReadSpan,
    ) -> bool {
        if let Some(reading) = self.ahead.get_mut(&id) {
            *reading = false;
        }
        let shown = self.in_sight.contains(&id);
        self.finish_content(id, result, read_span) && shown
    }

    /// Whether the bytes at `id` should be read: what is held is not
    /// current and no read is on its way. Changes nothing.
    pub fn content_due(&self, id: &str) -> bool {
        !self.shown_content(id).is_some_and(Content::current)
            && !self.visible_content.get(id).is_some_and(|held| held.again)
    }

    /// Records the read of `id` for a pane that shows it as on its way, and
    /// returns whether that changed what the pane shows. A file that can
    /// still change is read again and again while it is open, so what is held
    /// of it stays in sight until the answer; only the first read says that
    /// the file is being read.
    pub fn begin_content(&mut self, id: String) -> bool {
        match self.visible_content.get_mut(&id) {
            Some(held) => {
                held.again = !matches!(held.content, Content::Reading);
                false
            }
            None => self.set_content(id, Content::Reading),
        }
    }

    /// A size refusal from a prefetch or comparison does not settle whether
    /// the same file can be opened as a PDF preview.
    pub fn preview_due(&self, id: &str) -> bool {
        self.content_due(id)
            || matches!(
                self.shown_content(id),
                Some(Content::TooLarge { preview: false, .. })
            )
    }

    /// Share a document's verified bytes with any pane showing the same file.
    pub fn keep_content(&mut self, read: &ReadContent, description: Option<Described>) -> bool {
        let kept = self.content.remember(read, description);
        if let Some(id) = &read.verified_id
            && let Some(shown) = self.visible_content.get_mut(id)
            && let Some(cached) = self.content.get(id)
        {
            shown.content = cached.clone();
        }
        kept
    }

    /// Keeps a file read before anybody asked to see it. Returns whether a
    /// pane in sight shows that file, and so has something new to draw.
    pub fn keep_unasked(&mut self, read: &ReadContent) -> bool {
        self.keep_content(read, None)
            && read
                .verified_id
                .as_ref()
                .is_some_and(|id| self.in_sight.contains(id))
    }

    /// Whether a file an artifact pane shows is still being read.
    pub fn reading_in_sight(&self) -> bool {
        self.visible_content
            .values()
            .any(|held| matches!(held.content, Content::Reading))
    }

    /// Holds a pane read's `content` only while a pane shows the file, and
    /// returns whether that changed what it shows. A read that lands after
    /// its pane left sight is dropped: holding it would bring back display
    /// state the next poll clears, and every repeat would count as a change.
    pub fn arrived_content(&mut self, id: String, content: Content) -> bool {
        self.in_sight.contains(&id) && self.set_content(id, content)
    }

    /// Applies a read to a pane only if it still shows the file.
    pub fn finish_content(
        &mut self,
        id: String,
        result: Result<ReadContent, String>,
        read_span: ReadSpan,
    ) -> bool {
        let (content, kept) = match result {
            Ok(read) => {
                let kept = self.content.remember(&read, None);
                (
                    self.content
                        .get(&id)
                        .cloned()
                        .unwrap_or_else(|| read.into_content()),
                    kept,
                )
            }
            Err(reason) => (
                Content::Failed {
                    reason,
                    at: Instant::now(),
                },
                false,
            ),
        };
        let read = matches!(content, Content::Bytes { .. }).then_some(read_span);
        let visible =
            self.visible_content.contains_key(&id) && self.set_visible_content(id, content, read);
        kept || visible
    }

    /// Holds `content` for a visible artifact pane, and returns
    /// whether it changed apart from when the next read can be made.
    pub fn set_content(&mut self, key: String, content: Content) -> bool {
        self.set_visible_content(key, content, None)
    }

    fn set_visible_content(
        &mut self,
        key: String,
        content: Content,
        read: Option<ReadSpan>,
    ) -> bool {
        if let Content::Failed { reason, .. } = &content {
            log_line!("artifacts: {key}: {reason}");
        }
        if let Some(held) = self.visible_content.get_mut(&key) {
            held.again = false;
            // A read that failed says nothing against the bytes in sight.
            if let (Content::Bytes { at, .. }, Content::Failed { at: failed, .. }) =
                (&mut held.content, &content)
            {
                *at = *failed;
                return false;
            }
            held.read = read;
            match (&mut held.content, &content) {
                (Content::Reading, Content::Reading) => return false,
                (
                    Content::TooLarge {
                        size: a,
                        limit: al,
                        preview: ap,
                    },
                    Content::TooLarge {
                        size: b,
                        limit: bl,
                        preview: bp,
                    },
                ) if *a == *b && *al == *bl && *ap == *bp => return false,
                (
                    Content::Failed { reason: a, at },
                    Content::Failed {
                        reason: b,
                        at: read,
                    },
                ) if a == b => {
                    *at = *read;
                    return false;
                }
                (
                    Content::Bytes {
                        mime: a,
                        bytes,
                        sealed,
                        at,
                    },
                    Content::Bytes {
                        mime: b,
                        bytes: read_bytes,
                        sealed: read_sealed,
                        at: read,
                    },
                ) if a == b && *sealed == *read_sealed && bytes == read_bytes => {
                    *at = *read;
                    return false;
                }
                _ => {}
            }
        }
        self.visible_content.insert(
            key,
            VisibleContent {
                content,
                read,
                again: false,
            },
        );
        true
    }
}

/// The row picked in the list, per Alfonso; none picks the first.
#[derive(Default)]
pub struct Picked {
    pub by_agent: HashMap<String, String>,
}

/* --------------------------------------------------------------- decode */

/// What an artifact holds: by its kind and type, else by its title, as the
/// iOS app decides it.
pub fn kind_of(record: &Record) -> Kind {
    kind_for(&record.kind, &record.mime, &record.title)
}

/// A kind in the words the Artifacts list shows: "Markdown", "PDF".
pub fn kind_word(kind: Kind) -> &'static str {
    match kind {
        Kind::Markdown => "Markdown",
        Kind::Page => "HTML page",
        Kind::Text => "Text",
        Kind::Code => "Code",
        Kind::Image => "Image",
        Kind::Pdf => "PDF",
        Kind::Video => "Video",
        Kind::Diff => "Diff",
        Kind::Link => "Link",
        Kind::Other => "File",
    }
}

/// A file's kind and, when known, its size in the Artifacts list and readers.
pub fn kind_detail(kind: Kind, bytes: Option<u64>) -> String {
    match bytes {
        Some(bytes) => format!("{} \u{b7} {}", kind_word(kind), crate::sizes::size(bytes)),
        None => kind_word(kind).to_owned(),
    }
}

/// A link's address in short: its host, then at most the last two parts of
/// its path, so a link an agent titled "58" reads "github.com/…/pull/58".
/// The scheme, any user name, the query and a leading "www." are left out.
/// "Link" when there is no host to show.
fn address(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    let host = host.strip_prefix("www.").unwrap_or(host);
    if host.is_empty() {
        return "Link".into();
    }
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    match parts.len() {
        0 => host.to_string(),
        1 | 2 => format!("{host}/{}", parts.join("/")),
        n => format!("{host}/\u{2026}/{}/{}", parts[n - 2], parts[n - 1]),
    }
}

fn artifact_row(record: Record) -> Row {
    let kind = kind_of(&record);
    let detail = match kind {
        Kind::Link => record
            .url
            .as_deref()
            .map_or_else(|| "Link".to_string(), address),
        _ => kind_detail(kind, record.byte_count),
    };
    Row {
        id: record.artifact_id.clone(),
        title: record.title.clone(),
        kind,
        detail,
        at: record.created_at,
        owner: record.owner(),
        artifact: Some(record),
        review: None,
    }
}

fn notes_detail(review: &Review) -> String {
    match (review.open_notes, review.notes) {
        (0, 0) => "No notes".into(),
        (0, 1) => "Done \u{b7} 1 note".into(),
        (0, notes) => format!("Done \u{b7} {notes} notes"),
        (1, _) => "1 open note".into(),
        (open, _) => format!("{open} open notes"),
    }
}

fn review_row(review: Review, artifact: Option<Record>) -> Row {
    let kind = match (&review.subject, &artifact) {
        (_, Some(record)) => kind_of(record),
        (Subject::File { path }, None) => kind_of_path(path),
        (Subject::Diff, None) => Kind::Diff,
        (
            Subject::Artifact {
                mime: Some(mime), ..
            },
            None,
        ) => kind_for("file", mime, &review.title),
        _ => Kind::Other,
    };
    let at = review
        .updated_at
        .max(review.last_agent_reply_at.unwrap_or(0));
    Row {
        id: review.id.clone(),
        title: review.title.clone(),
        kind,
        detail: notes_detail(&review),
        at,
        owner: review.owner.clone(),
        artifact,
        review: Some(review),
    }
}

/// One review row of `review.list`, or a line saying why it cannot be read.
pub fn review(value: &Value) -> Result<Review, String> {
    let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
    let number = |key: &str| value.get(key).and_then(Value::as_i64);
    let id = text("id").ok_or("a review without its id")?;
    let subject = value.get("subject").cloned().unwrap_or(Value::Null);
    let kind = subject.get("kind").and_then(Value::as_str).unwrap_or("");
    let subject = match kind {
        "file" => Subject::File {
            path: subject
                .get("path")
                .and_then(Value::as_str)
                .ok_or(format!("review {id}: a file without its path"))?
                .into(),
        },
        "diff" => Subject::Diff,
        "artifact" => Subject::Artifact {
            artifact: subject
                .get("artifact")
                .and_then(Value::as_str)
                .ok_or(format!(
                    "review {id}: an artifact review without its artifact"
                ))?
                .into(),
            mime: subject
                .get("mime")
                .and_then(Value::as_str)
                .map(str::to_string),
            byte_count: subject.get("byte_count").and_then(Value::as_u64),
        },
        other => Subject::Other(other.to_string()),
    };
    Ok(Review {
        title: text("title").unwrap_or_default(),
        subject,
        ask: text("askId"),
        notes: number("notes").unwrap_or(0).max(0) as u64,
        open_notes: number("openNotes").unwrap_or(0).max(0) as u64,
        updated_at: number("updatedAtMs").ok_or(format!("review {id}: no updatedAtMs"))?,
        last_agent_reply_at: number("lastAgentReplyAtMs"),
        // Only a scope's list names the Alfonso by name.
        owner: match (text("agentId"), text("agentName")) {
            (Some(agent), Some(name)) => Some(Owner {
                agent,
                name,
                project: text("projectId"),
                root: text("projectRoot"),
            }),
            _ => None,
        },
        id,
    })
}

/// A page of a list as decoded: its rows, where the list continues, and a
/// line for each row this app could not read.
type Decoded<T> = (Vec<T>, Option<String>, Vec<String>);

/// The artifacts of an `artifact.list` or `artifact.list_for_user` success
/// body, where it continues, and a line for each one this app could not read.
fn artifacts(body: &[u8]) -> Result<Decoded<Record>, String> {
    let page: ArtifactPage =
        super::decode(body).map_err(|error| format!("artifacts this app cannot read: {error}"))?;
    let mut records = Vec::new();
    let mut unreadable = Vec::new();
    for item in page.items {
        let id = item
            .get("artifact_id")
            .and_then(Value::as_str)
            .unwrap_or("?")
            .to_string();
        match serde_json::from_value::<Record>(item) {
            Ok(record) => records.push(record),
            Err(error) => unreadable.push(format!("artifact {id}: {error}")),
        }
    }
    Ok((records, page.next, unreadable))
}

/// The reviews of a `review.list` or `review.list_for_user` success body,
/// where it continues, and a line for each one this app could not read.
pub fn reviews(body: &[u8]) -> Result<Decoded<Review>, String> {
    let page: Value =
        super::decode(body).map_err(|error| format!("reviews this app cannot read: {error}"))?;
    let next = page
        .get("nextCursor")
        .and_then(Value::as_str)
        .map(str::to_string);
    let rows = page
        .get("reviews")
        .and_then(Value::as_array)
        .ok_or("a review list without its reviews")?;
    let mut reviews = Vec::new();
    let mut unreadable = Vec::new();
    for row in rows {
        match review(row) {
            Ok(review) => reviews.push(review),
            Err(line) => unreadable.push(line),
        }
    }
    Ok((reviews, next, unreadable))
}

/// Puts a newly read first part of a list in the place of the one held.
/// `held` is the list so far, whose first `held_first` rows came from the
/// earlier first part; the rows after them are older pages the person
/// loaded, and they stay. Returns the new list and how many rows at its head
/// are the new first part.
///
/// A row appears once, at its first place. The count returned is what the
/// new part holds after that, not what was sent: a part read as several
/// pages can name a row twice when the list changed between two of its
/// pages, and a count that includes the second mention would be more rows
/// than the list has when the next first part replaces this one. For the
/// same reason no more than the list holds is taken out of `held`.
fn replace_head<T>(
    mut held: Vec<T>,
    held_first: usize,
    fresh: Vec<T>,
    id: impl Fn(&T) -> String,
) -> (Vec<T>, usize) {
    held.drain(..held_first.min(held.len()));
    let mut seen = std::collections::HashSet::new();
    let mut rows: Vec<T> = fresh.into_iter().filter(|r| seen.insert(id(r))).collect();
    let first = rows.len();
    rows.extend(held.into_iter().filter(|r| seen.insert(id(r))));
    (rows, first)
}

/// The list's rows: a review of an artifact in the artifact's place, every
/// other review and artifact as itself, without reviews whose ask still
/// waits on the person, newest change first.
pub fn rows(records: Vec<Record>, reviews: Vec<Review>, waiting: &[String]) -> Vec<Arc<Row>> {
    let mut by_id: HashMap<String, Record> = records
        .iter()
        .map(|r| (r.artifact_id.clone(), r.clone()))
        .collect();
    let mut rows: Vec<Row> = Vec::new();
    for review in reviews {
        if review.ask.as_ref().is_some_and(|ask| waiting.contains(ask)) {
            continue;
        }
        let artifact = match &review.subject {
            Subject::Artifact { artifact, .. } => by_id.remove(artifact),
            _ => None,
        };
        rows.push(review_row(review, artifact));
    }
    rows.extend(
        records
            .into_iter()
            .filter(|r| by_id.contains_key(&r.artifact_id))
            .map(artifact_row),
    );
    rows.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| b.id.cmp(&a.id)));
    rows.into_iter().map(Arc::new).collect()
}

/* ----------------------------------------------------------------- read */

fn list_subject(op: Op) -> &'static str {
    if list_index(op) == 0 {
        "the artifacts"
    } else {
        "the reviews"
    }
}

/// What one read of a list brought: its artifacts and reviews, where each
/// continues, and a line for each row this app could not read.
#[derive(Default)]
pub struct Page {
    records: Vec<Record>,
    pub reviews: Vec<Review>,
    next: (Option<String>, Option<String>),
    unreadable: Vec<String>,
    first: (usize, usize),
    part: ListPart,
    pub fresh: bool,
}

#[derive(Default, PartialEq, Eq)]
enum ListPart {
    #[default]
    Both,
    Artifacts,
    Reviews,
}

pub enum ListAction {
    Hint(Op, HintAsk),
    Refresh(Fetch),
}

pub fn list_index(op: Op) -> usize {
    usize::from(matches!(op, Op::CoreReviewListForUserWatch))
}

pub const LIST_WATCH_OPS: [Op; 2] = [
    Op::CoreArtifactListForUserWatch,
    Op::CoreReviewListForUserWatch,
];

pub fn decode_artifact_list(bytes: &[u8]) -> Result<(Page, Vec<String>), String> {
    let (records, next, unreadable) = artifacts(bytes)?;
    let first = (records.len(), 0);
    Ok((
        Page {
            records,
            next: (next, None),
            first,
            part: ListPart::Artifacts,
            fresh: true,
            ..Page::default()
        },
        unreadable,
    ))
}

pub fn decode_review_list(bytes: &[u8]) -> Result<(Page, Vec<String>), String> {
    let (reviews, next, unreadable) = self::reviews(bytes)?;
    let first = (0, reviews.len());
    Ok((
        Page {
            reviews,
            next: (None, next),
            first,
            part: ListPart::Reviews,
            fresh: true,
            ..Page::default()
        },
        unreadable,
    ))
}

pub async fn fetch_hint(conn: &Conn, scope: &Scope, op: Op) -> Result<(Page, Vec<String>), String> {
    let (read, decoder) = if list_index(op) == 0 {
        (
            Op::CoreArtifactListForUser,
            decode_artifact_list as fn(&[u8]) -> _,
        )
    } else {
        (
            Op::CoreReviewListForUser,
            decode_review_list as fn(&[u8]) -> _,
        )
    };
    let bytes = conn
        .call(read, &scope.params(None), call_options())
        .await
        .map_err(|e| super::describe_core(&e, list_subject(op), false))?;
    decoder(&bytes)
}

pub async fn watch_list(
    consumer: Arc<SubcConsumer>,
    scope: Scope,
    op: Op,
    wanted: Arc<std::sync::atomic::AtomicI64>,
    tx: tokio::sync::mpsc::UnboundedSender<SnapshotEvent<Page>>,
) {
    let decoder = if list_index(op) == 0 {
        decode_artifact_list
    } else {
        decode_review_list
    };
    let describe: fn(&CallError) -> String = if list_index(op) == 0 {
        |error| super::describe_core(error, "the artifacts", true)
    } else {
        |error| super::describe_core(error, "the reviews", true)
    };
    super::watch_snapshot_params(
        consumer,
        op,
        scope.params(None),
        wanted,
        tx,
        decoder,
        describe,
    )
    .await;
}

/// Which pages a read asks for: a scope's list from its start again, for
/// this many pages, or the pages after the cursors held.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fetch {
    Fresh(usize),
    Next(Option<String>, Option<String>),
}

/// Reads the list `key` names, one Alfonso's by its agent id or a scope's by
/// [`Scope::key`], as `fetch` asks, from this computer.
pub async fn fetch_list(conn: Conn, key: &str, fetch: Fetch) -> Result<Page, String> {
    let fresh = matches!(fetch, Fetch::Fresh(_));
    let mut page = match Scope::of_key(key) {
        Some(scope) => read_scope(&conn, &scope, fetch).await,
        None if key.starts_with('@') => Err(unread_key(key)),
        None => read_agent(conn, key).await,
    }?;
    page.fresh = fresh;
    Ok(page)
}

/// Why a key that starts with '@' but names no scope, such as the key of a
/// union of scopes, is never sent: it is neither a scope nor an agent id.
fn unread_key(key: &str) -> String {
    format!("{key} names no list that can be read")
}

/// Reads the list `key` names from a paired computer, as `fetch` asks: a
/// scope's as on this computer, and one Alfonso's as the scope narrowed to
/// that Alfonso, which the paired computer's Prefrontal serves the app.
pub async fn fetch_list_there(conn: &Conn, key: &str, fetch: Fetch) -> Result<Page, String> {
    let fresh = matches!(fetch, Fetch::Fresh(_));
    if key.starts_with('@') && Scope::of_key(key).is_none() {
        return Err(unread_key(key));
    }
    let scope = Scope::of_key(key).unwrap_or_else(|| Scope {
        agent: Some(key.to_owned()),
        ..Scope::default()
    });
    let mut page = read_scope(conn, &scope, fetch).await?;
    page.fresh = fresh;
    Ok(page)
}

/// What one Alfonso's artifact list asks for: Prefrontal's list for the
/// person (`artifact.list_for_user`), narrowed to that Alfonso, so it gives
/// the same rows as the Artifacts place does (Prefrontal's own copies left
/// out, copies of one file folded into one row) with `agentId` and `limit`
/// alone, since the operation refuses keys it does not know.
fn agent_params(agent: &str) -> Value {
    Scope {
        agent: Some(agent.to_owned()),
        ..Scope::default()
    }
    .params(None)
}

/// The first page of one Alfonso's artifacts and of its reviews.
async fn read_agent(conn: Conn, agent: &str) -> Result<Page, String> {
    read_agent_with(agent, |op, params| {
        let conn = conn.clone();
        async move { conn.call(op, &params, call_options()).await }
    })
    .await
}

/// [`read_agent`] through `call`, which sends one operation with its
/// params, so a test can answer it with recorded replies.
async fn read_agent_with<F: Future<Output = Result<Vec<u8>, CallError>>>(
    agent: &str,
    mut call: impl FnMut(Op, Value) -> F,
) -> Result<Page, String> {
    let records = call(Op::CoreArtifactListForUser, agent_params(agent))
        .await
        .map_err(|e| super::describe_core(&e, "the artifacts", false))?;
    let (records, _, mut unreadable) = artifacts(&records)?;
    let reviews = call(
        Op::CoreReviewList,
        serde_json::json!({ "agent": agent, "limit": PAGE }),
    )
    .await
    .map_err(|e| super::describe_core(&e, "the reviews", false))?;
    let (reviews, _, more) = self::reviews(&reviews)?;
    unreadable.extend(more);
    Ok(Page {
        first: (records.len(), reviews.len()),
        records,
        reviews,
        next: (None, None),
        unreadable,
        ..Page::default()
    })
}

/// Pages of a scope's artifacts and reviews: from the start for as many
/// pages as asked, or the page after each cursor held. Each list stops where
/// it ends.
async fn read_scope(conn: &Conn, scope: &Scope, fetch: Fetch) -> Result<Page, String> {
    let (pages, mut next_artifacts, mut next_reviews, from_start) = match fetch {
        Fetch::Fresh(pages) => (pages, None, None, true),
        Fetch::Next(artifacts, reviews) => (1, artifacts, reviews, false),
    };
    let mut page = Page {
        records: Vec::new(),
        reviews: Vec::new(),
        next: (None, None),
        unreadable: Vec::new(),
        ..Page::default()
    };
    // Each list's turn: on a fresh read both start; after that, only one
    // with a cursor continues.
    let (mut artifacts_on, mut reviews_on) = (
        from_start || next_artifacts.is_some(),
        from_start || next_reviews.is_some(),
    );
    for _ in 0..pages {
        if artifacts_on {
            let bytes = conn
                .call(
                    Op::CoreArtifactListForUser,
                    &scope.params(next_artifacts.as_deref()),
                    call_options(),
                )
                .await
                .map_err(|e| super::describe_core(&e, "the artifacts", false))?;
            let (records, next, unreadable) = artifacts(&bytes)?;
            if from_start && page.records.is_empty() {
                page.first.0 = records.len();
            }
            page.records.extend(records);
            page.unreadable.extend(unreadable);
            artifacts_on = next.is_some();
            next_artifacts = next;
        }
        if reviews_on {
            let bytes = conn
                .call(
                    Op::CoreReviewListForUser,
                    &scope.params(next_reviews.as_deref()),
                    call_options(),
                )
                .await
                .map_err(|e| super::describe_core(&e, "the reviews", false))?;
            let (reviews, next, unreadable) = self::reviews(&bytes)?;
            if from_start && page.reviews.is_empty() {
                page.first.1 = reviews.len();
            }
            page.reviews.extend(reviews);
            page.unreadable.extend(unreadable);
            reviews_on = next.is_some();
            next_reviews = next;
        }
        if !artifacts_on && !reviews_on {
            break;
        }
    }
    page.next = (next_artifacts, next_reviews);
    Ok(page)
}

#[derive(Deserialize)]
struct Stat {
    size: u64,
    mime: String,
    sealed: bool,
    /// The whole file's SHA-256 once it is sealed; absent while it grows.
    #[serde(default)]
    sha256: Option<String>,
    #[serde(default, rename = "artifactId")]
    artifact: Option<String>,
}

/// How a read names what it reads: an artifact by its id, or a file
/// attached to a question by the question and the file's id, so Prefrontal
/// applies that question's access check. Never by the file's place in the
/// question: before Agent Coordination 0.1.16 a place could name an older
/// copy than the question shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Address {
    Artifact(String),
    Attachment {
        ask: String,
        index: usize,
        artifact: String,
    },
    /// A file a question carried earlier, by the question and the file's
    /// id, which Prefrontal still serves after the question was revised.
    AskArtifact {
        ask: String,
        artifact: String,
    },
}

impl Address {
    /// The immutable identity that all addresses of the same file share.
    pub fn artifact_id(&self) -> &str {
        match self {
            Address::Artifact(id) => id,
            Address::Attachment { artifact, .. } | Address::AskArtifact { artifact, .. } => {
                artifact
            }
        }
    }

    /// The name of this read in the log, including how the reader reached it.
    pub fn key(&self) -> String {
        match self {
            Address::Artifact(id) => id.clone(),
            Address::Attachment {
                ask,
                index,
                artifact,
            } => format!("{ask}#{index}/{artifact}"),
            Address::AskArtifact { ask, artifact } => format!("{ask}/{artifact}"),
        }
    }

    fn params(&self) -> Value {
        match self {
            Address::Artifact(id) => serde_json::json!({ "artifactId": id }),
            Address::Attachment { ask, artifact, .. } | Address::AskArtifact { ask, artifact } => {
                serde_json::json!({ "artifactId": artifact, "requestID": ask })
            }
        }
    }
}

fn check_identity(address: &Address, stat: &Stat) -> Result<(), String> {
    if stat
        .artifact
        .as_deref()
        .is_some_and(|id| id != address.artifact_id())
    {
        return Err("A newer version of this file exists.".into());
    }
    Ok(())
}

/// Plain wording for an access refusal, without claiming the file has notes.
pub const READ_DENIED: &str = concat!(
    crate::module_name!(PREFRONTAL),
    " won't let the app open this file."
);

/// Why a file's bytes could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadFailed {
    /// In words for the person.
    pub reason: String,
    /// The service or its computer couldn't be reached, was starting or busy,
    /// or took too long: the same read may go through later.
    pub waiting_helps: bool,
}

impl ReadFailed {
    fn of(error: &CallError) -> Self {
        Self {
            reason: content_refusal(error),
            waiting_helps: super::waiting_helps_a_read("prefrontal", error),
        }
    }
}

/// A reason that comes from the file itself, such as a newer version of it or
/// an answer this app can't read: the same read would only fail again.
impl From<String> for ReadFailed {
    fn from(reason: String) -> Self {
        Self {
            reason,
            waiting_helps: false,
        }
    }
}

impl From<ReadFailed> for String {
    fn from(failed: ReadFailed) -> Self {
        failed.reason
    }
}

/// Why an artifact's bytes could not be read, in words for the person.
fn content_refusal(error: &CallError) -> String {
    match error {
        CallError::Module(refusal) => match refusal.code.as_str() {
            "artifact_not_found" | "not_found" => "This artifact is gone.".into(),
            "artifact_not_byte_backed" => "This artifact is a link, with no file to show.".into(),
            "invalid_request" | "access_denied" | "permission_denied" => {
                log_line!(
                    "artifact read refused: {}: {}",
                    refusal.code,
                    refusal.message
                );
                READ_DENIED.into()
            }
            _ => super::read_refusal(
                "prefrontal",
                "this artifact",
                &refusal.code,
                &refusal.message,
                false,
                None,
            ),
        },
        other => super::out_of_reach("prefrontal", other),
    }
}

/// The params reading `length` bytes of `address` from `offset`.
fn range_params(address: &Address, offset: u64, length: u64) -> Value {
    let mut params = address.params();
    params["length"] = Value::from(length);
    params["offset"] = Value::from(offset);
    params
}

/// The bytes at `address`: their size first, then a megabyte at a time. A
/// sealed file must match the digest Prefrontal reports for it. `conn`
/// reaches the computer that listed the file.
pub async fn read_bytes(conn: Conn, address: &Address) -> Result<Content, ReadFailed> {
    read_at(conn, address, Purpose::Ordinary)
        .await
        .map(ReadContent::into_content)
}

/// A read that can be offered to the cache without assuming `sealed` alone
/// proves which file arrived or that all its bytes survived the transfer.
pub async fn read_content(conn: Conn, address: &Address) -> Result<ReadContent, String> {
    Ok(read_at(conn, address, Purpose::Ordinary).await?)
}

/// Read a file opened in a preview, with the name and declared type the
/// reader already has. The stat still supplies the size and read MIME type.
pub async fn read_preview(
    conn: Conn,
    address: &Address,
    name: &str,
    declared: Option<&str>,
) -> Result<ReadContent, String> {
    Ok(read_at(conn, address, Purpose::Preview(name, declared)).await?)
}

async fn read_at(
    conn: Conn,
    address: &Address,
    purpose: Purpose<'_>,
) -> Result<ReadContent, ReadFailed> {
    let key = address.key();
    read_at_with(address, purpose, |op, params| {
        let conn = conn.clone();
        let key = key.clone();
        async move { timed(&key, op.name(), conn.call(op, &params, call_options())).await }
    })
    .await
}

/// Sends one read and, when Prefrontal took [`SLOW_READ`] or longer to
/// answer it, logs how long, as this app saw it from send to reply. A file a
/// reader opens takes three reads one after another (what it is, its size,
/// its bytes), so a slow open can be matched, call by call, against
/// Prefrontal's own log. Quick reads go unlogged: a chat's pictures read
/// this way too, and would fill the log.
/// How long a file read may take before the log names it.
const SLOW_READ: std::time::Duration = std::time::Duration::from_millis(100);

async fn timed(
    key: &str,
    method: &str,
    call: impl Future<Output = Result<Vec<u8>, CallError>>,
) -> Result<Vec<u8>, CallError> {
    let sent = std::time::Instant::now();
    let reply = call.await;
    if sent.elapsed() < SLOW_READ {
        return reply;
    }
    crate::log_line!(
        "artifacts: {key}: {method} {} in {} ms",
        if reply.is_ok() { "answered" } else { "failed" },
        sent.elapsed().as_millis()
    );
    reply
}

/// Stream the complete sealed file into a verified, non-executable local
/// copy, from the computer `conn` reaches.
pub async fn save_file(
    conn: Conn,
    address: &Address,
    folder: &std::path::Path,
    title: &str,
    choice: super::download::CopyChoice,
) -> Result<super::download::SavedFile, String> {
    save_file_with(address, folder, title, choice, |op, params| {
        let conn = conn.clone();
        async move { conn.call(op, &params, call_options()).await }
    })
    .await
}

/// Read the file using the supplied call function for its stat and range requests.
pub async fn save_file_with<F: Future<Output = Result<Vec<u8>, CallError>>>(
    address: &Address,
    folder: &std::path::Path,
    title: &str,
    choice: super::download::CopyChoice,
    mut call: impl FnMut(Op, Value) -> F,
) -> Result<super::download::SavedFile, String> {
    use super::download::{CopyFile, NOT_INTACT, SavedFile, check_size, file_name};
    let body = call(Op::CoreArtifactStat, address.params())
        .await
        .map_err(|e| content_refusal(&e))?;
    let stat: Stat = super::decode(&body).map_err(|e| {
        format!(
            "{module}’s answer could not be read: {e}",
            module = crate::module_names::PREFRONTAL
        )
    })?;
    check_identity(address, &stat)?;
    check_size(stat.size)?;
    if !stat.sealed {
        return Err("This file is still being written. Try again when it is finished.".into());
    }
    let digest = stat.sha256.as_deref().ok_or(NOT_INTACT)?;
    let source = CopyFile::new(
        folder.join(file_name(title, &stat.mime)),
        Some(stat.size),
        digest,
    );
    let (path, download) = source.begin(choice)?;
    let Some(mut download) = download else {
        return Ok(SavedFile { path, source });
    };
    let mut offset = 0;
    while offset < stat.size {
        let length = RANGE.min(stat.size - offset);
        let chunk = call(Op::CoreArtifactRange, range_params(address, offset, length))
            .await
            .map_err(|e| content_refusal(&e))?;
        if chunk.is_empty() || chunk.len() as u64 > length {
            return Err(NOT_INTACT.into());
        }
        download.push(&chunk)?;
        offset += chunk.len() as u64;
    }
    Ok(SavedFile {
        path: download.finish()?,
        source,
    })
}

/// The bytes at `address` through `call`, which sends one operation with its
/// params. Pure of the daemon, so tests drive it with recorded replies.
pub async fn read_bytes_with<F: Future<Output = Result<Vec<u8>, CallError>>>(
    address: &Address,
    call: impl FnMut(Op, Value) -> F,
) -> Result<Content, String> {
    read_content_with(address, call)
        .await
        .map(ReadContent::into_content)
}

#[derive(Clone, Debug)]
pub struct ReadContent {
    content: Content,
    verified_id: Option<String>,
    original: Option<OriginalFile>,
}

/// The immutable original's size, type and digest, even when it is too large to preview.
#[derive(Clone, Debug)]
pub struct OriginalFile {
    pub size: u64,
    pub mime: String,
    pub digest: String,
}

/// Content whose bytes nobody checked against the artifact's digest, which
/// is therefore never kept for reopening.
impl From<Content> for ReadContent {
    fn from(content: Content) -> Self {
        Self {
            content,
            verified_id: None,
            original: None,
        }
    }
}

impl ReadContent {
    pub fn original(&self) -> Option<&OriginalFile> {
        self.original.as_ref()
    }

    pub fn verified(&self) -> bool {
        self.verified_id.is_some()
    }

    pub fn into_content(self) -> Content {
        self.content
    }
}

/// [`read_content`] through a supplied operation sender.
pub async fn read_content_with<F: Future<Output = Result<Vec<u8>, CallError>>>(
    address: &Address,
    call: impl FnMut(Op, Value) -> F,
) -> Result<ReadContent, String> {
    Ok(read_at_with(address, Purpose::Ordinary, call).await?)
}

/// [`read_bytes_with`] for a file of an HTML page, which may be as large as a
/// page's file may be.
pub(super) async fn read_page_file_with<F: Future<Output = Result<Vec<u8>, CallError>>>(
    address: &Address,
    call: impl FnMut(Op, Value) -> F,
) -> Result<Content, String> {
    Ok(read_at_with(address, Purpose::Page, call)
        .await?
        .into_content())
}

/// What a file is read for, which decides how large it may be.
#[derive(Clone, Copy)]
enum Purpose<'a> {
    /// A read that names no preview.
    Ordinary,
    /// The reader showing a file of this name, with the type it was declared.
    Preview(&'a str, Option<&'a str>),
    /// One file of an HTML page, which goes to the web view as it is.
    Page,
}

async fn read_at_with<F: Future<Output = Result<Vec<u8>, CallError>>>(
    address: &Address,
    purpose: Purpose<'_>,
    mut call: impl FnMut(Op, Value) -> F,
) -> Result<ReadContent, ReadFailed> {
    let stat = call(Op::CoreArtifactStat, address.params())
        .await
        .map_err(|e| ReadFailed::of(&e))?;
    let stat: Stat = super::decode(&stat).map_err(|error| {
        format!(
            "{module}\u{2019}s answer could not be read: {error}",
            module = crate::module_names::PREFRONTAL
        )
    })?;
    check_identity(address, &stat)?;
    let original = stat
        .sealed
        .then(|| OriginalFile {
            size: stat.size,
            mime: stat.mime.clone(),
            digest: stat.sha256.clone().unwrap_or_default(),
        })
        .filter(|file| !file.digest.is_empty());
    let limit = match purpose {
        Purpose::Ordinary => MAX_BYTES,
        Purpose::Preview(name, declared) => {
            crate::wire::preview::preview_limit(name, Some(&stat.mime), declared)
        }
        Purpose::Page => super::page::MAX_FILE_BYTES,
    };
    if stat.size > limit {
        return Ok(ReadContent {
            content: Content::TooLarge {
                size: stat.size,
                limit,
                preview: matches!(purpose, Purpose::Preview(..)),
            },
            verified_id: None,
            original,
        });
    }
    let mut bytes = Vec::with_capacity(stat.size as usize);
    let changed = "The file changed on its way to the app. Try again.";
    while (bytes.len() as u64) < stat.size {
        let offset = bytes.len() as u64;
        let length = RANGE.min(stat.size - offset);
        let chunk = call(Op::CoreArtifactRange, range_params(address, offset, length))
            .await
            .map_err(|e| ReadFailed::of(&e))?;
        if chunk.len() as u64 > length || (stat.sealed && chunk.is_empty()) {
            return Err(changed.to_owned().into());
        }
        // A growing file may end before its size said; what arrived is what
        // there is.
        if chunk.is_empty() {
            break;
        }
        bytes.extend_from_slice(&chunk);
    }
    let mut verified_id = None;
    if let (true, Some(sha256)) = (stat.sealed, &stat.sha256) {
        use sha2::Digest as _;
        if format!("{:x}", sha2::Sha256::digest(&bytes)) != *sha256 {
            return Err(changed.to_owned().into());
        }
        // A position in an ask can change: only its echoed id proves that
        // the bytes at that position are the version the reader opened.
        if stat.artifact.is_some() || !matches!(address, Address::Attachment { .. }) {
            verified_id = Some(address.artifact_id().to_owned());
        }
    }
    Ok(ReadContent {
        content: Content::Bytes {
            mime: bare(&stat.mime),
            bytes: Arc::new(bytes),
            sealed: stat.sealed,
            at: Instant::now(),
        },
        verified_id,
        original,
    })
}

/// What `artifact.get` says an artifact is.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Described {
    /// "file" or "link"; open.
    pub kind: String,
    pub title: String,
    pub mime: String,
    /// Only present for a file published by a module for an Alfonso.
    #[serde(default, rename = "madeBy")]
    pub made_by: Option<String>,
    /// A link's address.
    #[serde(default)]
    pub url: Option<String>,
    /// A file's size; absent for a link.
    #[serde(default)]
    pub byte_count: Option<u64>,
    /// Where Prefrontal read a disk-captured file. Bytes-only files, links and
    /// older Prefrontals omit it.
    #[serde(default, rename = "sourcePath")]
    pub source_path: Option<String>,
}

/// Reads what artifact `id` is, as the reader needs before showing it: a
/// link has no bytes, only its address.
pub async fn fetch_described(conn: &Conn, id: &str) -> Result<Described, String> {
    let params = serde_json::json!({ "artifact_id": id });
    let op = Op::CoreArtifactGet;
    let reply = timed(id, op.name(), conn.call(op, &params, call_options()))
        .await
        .map_err(|e| content_refusal(&e))?;
    super::decode::<Described>(&reply).map_err(|error| {
        format!(
            "{module}\u{2019}s answer could not be read: {error}",
            module = crate::module_names::PREFRONTAL
        )
    })
}

#[cfg(test)]
mod pdf_tests;

#[cfg(test)]
mod tests {
    async fn cache_read(
        address: &Address,
        bytes: &[u8],
        sealed: bool,
        digest: bool,
    ) -> ReadContent {
        use sha2::Digest as _;
        read_content_with(address, |op, _| {
            let reply = match op {
                Op::CoreArtifactStat => serde_json::to_vec(&serde_json::json!({"result": {
                    "artifactId": address.artifact_id(),
                    "mime": "text/plain",
                    "size": bytes.len(),
                    "sealed": sealed,
                    "sha256": digest.then(|| format!("{:x}", sha2::Sha256::digest(bytes))),
                }}))
                .unwrap(),
                Op::CoreArtifactRange => bytes.to_vec(),
                other => panic!("unexpected {other:?}"),
            };
            std::future::ready(Ok(reply))
        })
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn artifact_file_cache_evicts_the_least_recently_opened_within_the_byte_bound() {
        assert_eq!(ContentCache::default().limit, 512 * 1024 * 1024);
        let mut cache = ContentCache::with_limit(7);
        for (id, bytes) in [
            ("first", &b"one"[..]),
            ("second", &b"four"[..]),
            ("third", &b"last"[..]),
        ] {
            if id == "third" {
                assert!(cache.open("first").is_some());
            }
            let read = cache_read(&Address::Artifact(id.into()), bytes, true, true).await;
            assert!(cache.remember(&read, None));
        }
        assert!(
            cache.get("second").is_none(),
            "the least recently opened file must be evicted"
        );
        assert!(cache.get("first").is_some() && cache.get("third").is_some());
        assert_eq!(cache.bytes, 7);
    }

    /// A file read ahead of a reader showing it is kept for reopening, is
    /// read once while it stays wanted ahead, and holds back a pane's own
    /// read while it is on its way.
    #[tokio::test]
    async fn a_file_read_ahead_is_read_once_while_wanted_and_kept_for_its_reader() {
        let mut artifacts = Artifacts::default();
        let ids = vec!["ahead".to_owned(), "unsealed".to_owned()];
        assert_eq!(artifacts.ahead_due(&ids), ids);
        for id in &ids {
            artifacts.begin_ahead(id);
        }
        assert!(artifacts.reading_ahead("ahead"));
        assert!(artifacts.ahead_due(&ids).is_empty(), "on its way");
        let span = ReadSpan {
            sent: Instant::now(),
            received: Instant::now(),
        };
        for (id, sealed) in [("ahead", true), ("unsealed", false)] {
            let read = cache_read(&Address::Artifact(id.into()), b"bytes", sealed, true).await;
            assert!(
                !artifacts.finish_ahead(id.into(), Ok(read), span),
                "no pane shows {id}"
            );
        }
        assert!(!artifacts.reading_ahead("ahead"));
        assert!(
            artifacts.content.get("ahead").is_some(),
            "kept for reopening"
        );
        assert!(artifacts.content.get("unsealed").is_none());
        assert!(
            artifacts.ahead_due(&ids).is_empty(),
            "a file read ahead that kept nothing is not read again while wanted"
        );
        // No longer wanted, then wanted again: read again, as it isn't held.
        assert!(artifacts.ahead_due(&[]).is_empty());
        assert_eq!(artifacts.ahead_due(&ids), ["unsealed"]);
    }

    #[tokio::test]
    async fn artifact_file_cache_shows_a_file_over_the_bound_without_keeping_it() {
        let mut cache = ContentCache::with_limit(3);
        let read = cache_read(&Address::Artifact("held".into()), b"yes", true, true).await;
        assert!(cache.remember(&read, None));
        let read = cache_read(&Address::Artifact("large".into()), b"too large", true, true).await;
        cache.remember(&read, None);
        assert!(
            cache.get("large").is_none(),
            "an over-budget file must not be kept"
        );
        assert!(
            cache.get("held").is_some(),
            "an over-budget file must not evict a kept file"
        );
        assert!(
            matches!(read.into_content(), Content::Bytes { bytes, .. } if bytes.as_slice() == b"too large")
        );
    }

    #[tokio::test]
    async fn artifact_file_cache_keeps_only_sealed_digest_checked_bytes() {
        let mut cache = ContentCache::default();
        for (id, sealed, digest) in [("unsealed", false, true), ("no_digest", true, false)] {
            let read = cache_read(&Address::Artifact(id.into()), b"bytes", sealed, digest).await;
            cache.remember(&read, None);
            assert!(cache.get(id).is_none(), "{id} bytes must not be kept");
            assert!(matches!(read.into_content(), Content::Bytes { .. }));
        }
    }

    #[tokio::test]
    async fn artifact_file_cache_keeps_one_copy_across_addresses() {
        let mut cache = ContentCache::default();
        let address = Address::Attachment {
            ask: "ask_one".into(),
            index: 0,
            artifact: "file".into(),
        };
        let read = cache_read(&address, b"bytes", true, true).await;
        cache.remember(&read, None);
        let direct = Address::Artifact("file".into());
        let before = cache
            .open(direct.artifact_id())
            .expect("the direct address must reuse the attachment bytes");
        let read = cache_read(&direct, b"bytes", true, true).await;
        let description = Described {
            made_by: None,
            kind: "file".into(),
            title: "notes.txt".into(),
            mime: "text/plain".into(),
            url: None,
            byte_count: Some(5),
            source_path: None,
        };
        cache.remember(&read, Some(description.clone()));
        let after = cache.open(address.artifact_id()).unwrap();
        let (
            Content::Bytes { bytes: before, .. },
            Content::Bytes {
                bytes: after_bytes, ..
            },
        ) = (before.0, after.0)
        else {
            panic!("expected bytes")
        };
        assert!(
            Arc::ptr_eq(&before, &after_bytes),
            "the two addresses must share one allocation"
        );
        assert_eq!(after.1, Some(description));
        assert_eq!(cache.files.len(), 1);
        assert_eq!(cache.bytes, 5);
    }

    #[tokio::test]
    async fn attachment_revision_reads_check_named_identity_and_digest() {
        let address = Address::Attachment {
            ask: "ask_revised".into(),
            index: 0,
            artifact: "art_two".into(),
        };
        {
            for id in [None, Some("art_two"), Some("art_other")] {
                let mut ranges = 0;
                let result = read_bytes_with(&address, |op, params| {
                    assert_eq!(params["requestID"], "ask_revised");
                    assert_eq!(params["artifactId"], "art_two");
                    assert!(params.get("index").is_none());
                    let reply = match op {
                        Op::CoreArtifactStat => {
                            let mut stat = serde_json::json!({"size":3,"mime":"text/markdown","sealed":true,"sha256":"3fc4ccfe745870e2c0d99f71f30ff0656c8dedd41cc1d7d3d376b0dbe685e2f3"});
                            if let Some(id) = id { stat["artifactId"] = id.into(); }
                            serde_json::to_vec(&serde_json::json!({"result":stat})).unwrap()
                        }
                        Op::CoreArtifactRange => { ranges += 1; b"two".to_vec() }
                        other => panic!("unexpected {other:?}"),
                    };
                    std::future::ready(Ok(reply))
                }).await;
                if id == Some("art_other") {
                    assert_eq!(result.unwrap_err(), "A newer version of this file exists.");
                    assert_eq!(ranges, 0, "wrong identity must not fetch any bytes");
                } else {
                    let Content::Bytes { bytes, .. } = result.unwrap() else {
                        panic!("expected bytes")
                    };
                    assert_eq!(bytes.as_slice(), b"two");
                }
            }
        }
        let result = read_bytes_with(&address, |op, _| {
            std::future::ready(Ok(match op {
                Op::CoreArtifactStat => {
                    br#"{"result":{"size":3,"mime":"text/markdown","sealed":true,"sha256":"wrong"}}"#.to_vec()
                }
                Op::CoreArtifactRange => b"two".to_vec(),
                other => panic!("unexpected {other:?}"),
            }))
        })
        .await;
        assert_eq!(
            result.unwrap_err(),
            "The file changed on its way to the app. Try again."
        );
    }

    /// A file the question carried before it was revised is read by the
    /// question and the file's id, as Prefrontal's recording does, and
    /// Prefrontal's answer names that earlier file; the question's place alone
    /// now names the newer file. A refused read is said plainly.
    #[tokio::test]
    async fn an_earlier_attachment_is_read_by_the_ask_and_its_id() {
        let case = serde_json::from_str::<Value>(fixture!(
            "reviews-v1/artifact-earlier-ask-revision.json"
        ))
        .unwrap();
        let reads = case["reads"].as_array().unwrap();
        let earlier = Address::AskArtifact {
            ask: "ask_replaced_attachment".into(),
            artifact: "<old-artifact>".into(),
        };
        assert_eq!(earlier.params(), reads[1]["request"]["params"]);
        let range = &reads[4]["request"]["params"];
        let mut sent = range_params(&earlier, 0, RANGE);
        sent["length"] = range["length"].clone();
        assert_eq!(&sent, range);
        let content = read_bytes_with(&earlier, |op, params| {
            assert_eq!(params["artifactId"], "<old-artifact>");
            assert_eq!(params["requestID"], "ask_replaced_attachment");
            std::future::ready(Ok(match op {
                Op::CoreArtifactStat => serde_json::to_vec(&reads[1]["reply"]).unwrap(),
                Op::CoreArtifactRange => reads[4]["bytes"].as_str().unwrap().as_bytes().to_vec(),
                other => panic!("unexpected {other:?}"),
            }))
        })
        .await
        .unwrap();
        assert!(
            matches!(&content, Content::Bytes { bytes, .. } if bytes.as_slice() == b"Original design.\n"),
            "{content:?}"
        );
        // The question's place now holds the newer file. A reader still on
        // the earlier one asks for that one, and never shows another.
        let at_place = Address::Attachment {
            ask: "ask_replaced_attachment".into(),
            index: 0,
            artifact: "<old-artifact>".into(),
        };
        assert_eq!(at_place.params(), earlier.params());
        let failure = read_bytes_with(&at_place, |op, _| {
            std::future::ready(Ok(match op {
                Op::CoreArtifactStat => serde_json::to_vec(&reads[0]["reply"]).unwrap(),
                other => panic!("no bytes may be read: {other:?}"),
            }))
        })
        .await
        .unwrap_err();
        assert_eq!(failure, "A newer version of this file exists.");
        for code in ["invalid_request", "access_denied", "permission_denied"] {
            let failure = read_bytes_with(&earlier, |_, _| {
                std::future::ready(Err(CallError::Module(subc_protocol::ErrorBody::new(
                    code,
                    "failed the ask-association check",
                ))))
            })
            .await
            .unwrap_err();
            assert_eq!(failure, READ_DENIED);
        }
    }

    /// Which failed reads of a chat's picture go again by themselves: those
    /// that say nothing about the file.
    #[tokio::test]
    async fn a_failed_read_says_whether_waiting_can_help() {
        use super::super::conn::{PairedError, PairedFailure};
        let refused =
            |code: &str| CallError::Module(subc_protocol::ErrorBody::new(code, "in its words"));
        let failed = |error: CallError| async {
            let mut error = Some(error);
            let address = Address::Artifact("art_one".into());
            read_at_with(&address, Purpose::Ordinary, |_, _| {
                std::future::ready(Err(error.take().expect("one request")))
            })
            .await
            .unwrap_err()
        };
        for error in [
            super::super::no_link(),
            super::super::no_paired_link(),
            super::super::route_dead_for_test(),
            CallError::OutcomeUnknown("no answer in time".into()),
            PairedError::NotSent(PairedFailure::TimedOut).into(),
            PairedError::Failed(PairedFailure::CannotBeReached).into(),
            refused("module_reloading"),
            refused("module_warming"),
            refused("store_busy"),
        ] {
            let words = error.to_string();
            assert!(failed(error).await.waiting_helps, "{words}");
        }
        for error in [
            refused("artifact_not_found"),
            refused("artifact_not_byte_backed"),
            refused("access_denied"),
            PairedError::NotSent(PairedFailure::ReadNotShared).into(),
            PairedError::NotSent(PairedFailure::ComputerTooOld).into(),
        ] {
            let words = error.to_string();
            assert!(!failed(error).await.waiting_helps, "{words}");
        }
        // What the service sent can't be read, and won't be the next time.
        let address = Address::Artifact("art_one".into());
        let odd = read_at_with(&address, Purpose::Ordinary, |_, _| {
            std::future::ready(Ok(b"[]".to_vec()))
        });
        assert!(!odd.await.unwrap_err().waiting_helps);
    }

    #[tokio::test]
    async fn reader_file_streams_all_ranges_and_reuses_verified_copy() {
        use sha2::Digest as _;
        let folder = reader_file_test_folder("ranges");
        let bytes = vec![b'a'; RANGE as usize + 37];
        let digest = format!("{:x}", sha2::Sha256::digest(&bytes));
        let address = Address::Attachment {
            ask: "ask_test".into(),
            index: 2,
            artifact: "art_test".into(),
        };
        let mut offsets = Vec::new();
        use super::super::download::CopyChoice::Working;
        let path = save_file_with(&address, &folder.join("art_test"), "notes", Working, |op, params| {
            assert_eq!(params["requestID"], "ask_test");
            assert_eq!(params["artifactId"], "art_test");
            let reply = if op == Op::CoreArtifactStat {
                serde_json::to_vec(&serde_json::json!({"result":{"size":bytes.len(),"mime":"text/markdown","sealed":true,"sha256":digest}})).unwrap()
            } else {
                let offset = params["offset"].as_u64().unwrap() as usize;
                let length = params["length"].as_u64().unwrap() as usize;
                offsets.push(offset);
                bytes[offset..offset+length].to_vec()
            };
            std::future::ready(Ok(reply))
        }).await.unwrap().path;
        assert_eq!(path, folder.join("art_test/notes.md"));
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert_eq!(offsets, vec![0, RANGE as usize]);
        let before = std::fs::metadata(&path).unwrap().modified().unwrap();
        let reused = save_file_with(&address, &folder.join("art_test"), "notes", Working, |op, _| {
            assert_eq!(op, Op::CoreArtifactStat, "a matching copy must not request any ranges");
                std::future::ready(Ok(serde_json::to_vec(&serde_json::json!({"result":{"size":bytes.len(),"mime":"text/markdown","sealed":true,"sha256":digest}})).unwrap()))
        }).await.unwrap().path;
        assert_eq!(reused, path);
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().unwrap(),
            before
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o644
            );
        }
        std::fs::write(&path, b"my notes").unwrap();
        let changed = save_file_with(&address, &folder.join("art_test"), "notes", Working, |op, _| {
            assert_eq!(op, Op::CoreArtifactStat, "a changed copy must not request ranges either");
            std::future::ready(Ok(serde_json::to_vec(&serde_json::json!({"result":{"size":bytes.len(),"mime":"text/markdown","sealed":true,"sha256":digest}})).unwrap()))
        }).await.unwrap();
        assert_eq!(changed.path, path);
        assert!(changed.source.state().unwrap().changed());
        assert_eq!(std::fs::read(path).unwrap(), b"my notes");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[tokio::test]
    async fn reader_file_rejects_wrong_digest_without_publishing() {
        let folder = reader_file_test_folder("digest");
        let result = save_file_with(&Address::Artifact("art_test".into()), &folder, "note.txt", super::super::download::CopyChoice::Working, |op, _| {
            let reply = if op == Op::CoreArtifactStat {
                serde_json::to_vec(&serde_json::json!({"result":{"size":3,"mime":"text/plain","sealed":true,"sha256":"0000000000000000000000000000000000000000000000000000000000000000"}})).unwrap()
            } else { b"abc".to_vec() };
            std::future::ready(Ok(reply))
        }).await;
        assert_eq!(result.unwrap_err(), super::super::download::NOT_INTACT);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[tokio::test]
    async fn reader_file_over_cap_writes_nothing() {
        let folder = reader_file_test_folder("cap").join("not-created");
        let result = save_file_with(&Address::Artifact("art_test".into()), &folder, "huge", super::super::download::CopyChoice::Working, |op, _| {
            assert_eq!(op, Op::CoreArtifactStat, "over-cap files must not request ranges");
            std::future::ready(Ok(serde_json::to_vec(&serde_json::json!({"result":{"size":512_u64*1024*1024+1,"mime":"text/plain","sealed":true,"sha256":"0000000000000000000000000000000000000000000000000000000000000000"}})).unwrap()))
        }).await;
        assert_eq!(result.unwrap_err(), super::super::download::TOO_LARGE);
        assert!(!folder.exists());
        std::fs::remove_dir_all(folder.parent().unwrap()).unwrap();
    }

    fn reader_file_test_folder(name: &str) -> std::path::PathBuf {
        let folder =
            std::env::temp_dir().join(format!("alfonso-reader-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn a_link_shows_its_host_and_the_end_of_its_path() {
        use super::address;
        assert_eq!(
            address("https://github.com/example/notes/pull/58"),
            "github.com/\u{2026}/pull/58"
        );
        assert_eq!(
            address("https://www.example.com/docs/intro/"),
            "example.com/docs/intro"
        );
        assert_eq!(address("https://user@example.com/?q=1#top"), "example.com");
        assert_eq!(address("https://example.com"), "example.com");
        assert_eq!(address("not a url"), "not a url");
        assert_eq!(address(""), "Link");
    }

    use super::*;

    fn vector(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    /// A vector's reply as the daemon delivers it: the artifact vectors keep
    /// the encoded wire body as a string, and a bare reply is wrapped in
    /// `{"result": ...}`.
    fn wire_body(vector: &Value) -> Vec<u8> {
        match &vector["reply"] {
            Value::String(text) => text.as_bytes().to_vec(),
            bare => serde_json::to_vec(&serde_json::json!({ "result": bare })).unwrap(),
        }
    }

    /// A row of the older `artifact.list`, which the app no longer asks
    /// for, still reads: it names no cursor, no owner, no origin and no
    /// copies, as an older Prefrontal's rows may not.
    #[test]
    fn a_page_of_artifacts_reads_each_record() {
        let page = vector(fixture!("artifact-list-operator-v1/operator-page.json"));
        let (records, next, unreadable) = artifacts(&wire_body(&page)).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        assert_eq!(next, None, "the older list sends no cursor the app reads");
        assert_eq!(records[0].owner(), None, "nor whose each row is");
        let link = &records[0];
        assert_eq!(
            (link.kind.as_str(), link.byte_count, link.url.as_deref()),
            ("link", None, Some("https://example.com/document"))
        );
        assert_eq!(kind_of(link), Kind::Link);
        assert_eq!(artifact_row(link.clone()).detail, "example.com/document");
        // With no origin and no copies named, none is known, and the row
        // stands for itself.
        assert_eq!((link.origin.as_ref(), link.copies.len()), (None, 0));
    }

    /// One Alfonso's artifact list is Prefrontal's list for the person,
    /// narrowed to that Alfonso by `agentId`, with `limit` and no other key:
    /// the operation refuses keys it does not know.
    #[test]
    fn an_alfonsos_list_asks_the_persons_list_by_its_agent_id() {
        let sample = vector(fixture!(
            "content-list-for-user-v1/artifact-agent-filter.json"
        ));
        let agent = sample["request"]["params"]["agentId"].as_str().unwrap();
        let mut expected = sample["request"].clone();
        expected["params"]["limit"] = PAGE.into();
        let (_, _, body) = request(Op::CoreArtifactListForUser, &agent_params(agent));
        assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), expected);

        // The read the Alfonso's pane makes sends exactly that, then
        // review.list for the same Alfonso.
        let sent = std::cell::RefCell::new(Vec::new());
        let files = serde_json::to_vec(&sample["reply"]).unwrap();
        let reviews = wire_body(&vector(fixture!("review-list-v1/first-page.json")));
        let page = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(read_agent_with(agent, |op, params| {
                sent.borrow_mut().push((op, params));
                std::future::ready(Ok(match op {
                    Op::CoreArtifactListForUser => files.clone(),
                    _ => reviews.clone(),
                }))
            }))
            .unwrap();
        let sent = sent.into_inner();
        assert_eq!(sent[0].0, Op::CoreArtifactListForUser);
        assert_eq!(sent[0].1, expected["params"]);
        assert_eq!(sent[1].0, Op::CoreReviewList);
        assert_eq!(sent.len(), 2);
        assert!(!page.records.is_empty());
        let records = listed(fixture!(
            "content-list-for-user-v1/artifact-agent-filter.json"
        ));
        assert!(!records.is_empty());
        assert!(
            records
                .iter()
                .all(|r| r.owner_agent.as_deref() == Some(agent))
        );
    }

    fn listed(text: &str) -> Vec<Record> {
        let sample = vector(text);
        let (records, _, unreadable) =
            artifacts(&serde_json::to_vec(&sample["reply"]).unwrap()).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        records
    }

    /// Each row of a scope's list says why its artifact exists and which
    /// copies of the same file it stands for, newest first, once per
    /// question.
    #[test]
    fn a_scopes_row_names_its_origin_and_its_copies() {
        let default = listed(fixture!("artifacts-list-v1/list-default.json"));
        let ids = |r: &Record| -> Vec<(String, Option<String>)> {
            r.copies
                .iter()
                .map(|c| (c.artifact.clone(), c.ask.clone()))
                .collect()
        };
        assert_eq!(default[0].origin, Some(Origin::AskAttachment));
        assert_eq!(
            ids(&default[0]),
            [
                ("art_00000000000000a3".into(), Some("<ask:second>".into())),
                ("art_00000000000000a2".into(), Some("<ask:first>".into())),
            ]
        );
        // The row opens its newest copy, which is its own artifact.
        assert_eq!(default[0].artifact_id, default[0].copies[0].artifact);
        assert_eq!(default[0].questions(), 2);
        // A copy on no question names none.
        assert_eq!(default[1].origin, Some(Origin::Published));
        assert_eq!(ids(&default[1]), [("art_00000000000000a1".into(), None)]);
        assert_eq!(default[1].questions(), 0);

        let all = listed(fixture!("artifacts-list-v1/list-include-all.json"));
        let origins: Vec<Option<Origin>> = all.iter().map(|r| r.origin.clone()).collect();
        assert_eq!(
            origins,
            [
                Some(Origin::PageBundle),
                Some(Origin::BundleMember),
                Some(Origin::ReviewSnapshot),
                Some(Origin::AskAttachment),
                Some(Origin::Published),
            ]
        );

        let first = listed(fixture!("artifacts-list-v1/list-collapsed-first-page.json"));
        assert_eq!((first.len(), first[0].questions()), (1, 2));
        let next = listed(fixture!("artifacts-list-v1/list-next-page.json"));
        assert_eq!(next[0].artifact_id, "art_00000000000000a1");
        assert_eq!(next[0].origin, Some(Origin::Published));

        // A word this app doesn't know is kept, and the row still reads.
        let mut newer = vector(fixture!("artifacts-list-v1/list-default.json"));
        newer["reply"]["result"]["items"][1]["origin"] = "generated_preview".into();
        let (records, _, unreadable) =
            artifacts(&serde_json::to_vec(&newer["reply"]).unwrap()).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        assert_eq!(
            records[1].origin,
            Some(Origin::Other("generated_preview".into()))
        );
    }

    /// The re-recorded scope samples and the watch's carry the new fields;
    /// rows without them, as an older Prefrontal sends, still read, with no
    /// origin known and no copies.
    #[test]
    fn every_scope_sample_reads_with_or_without_origins() {
        for text in [
            fixture!("content-list-for-user-v1/artifact-agent-filter.json"),
            fixture!("content-list-for-user-v1/artifact-first-page.json"),
            fixture!("content-list-for-user-v1/artifact-next-page.json"),
            fixture!("content-list-for-user-v1/artifact-project-filter.json"),
            fixture!("content-list-for-user-v1/artifact-workspace-filter.json"),
        ] {
            for record in listed(text) {
                assert_eq!(record.origin, Some(Origin::Published), "{text}");
                assert_eq!(record.copies.len(), 1, "{text}");
                assert_eq!(record.copies[0].artifact, record.artifact_id);
                assert_eq!(record.questions(), 0);
            }
        }
        assert!(listed(fixture!("content-list-for-user-v1/artifact-empty.json")).is_empty());

        let watch = watch_sample(Op::CoreArtifactListForUserWatch);
        for read in [&watch["read"], &watch["changedRead"]] {
            let (records, _, unreadable) =
                artifacts(&serde_json::to_vec(&serde_json::json!({ "result": read })).unwrap())
                    .unwrap();
            assert!(unreadable.is_empty(), "{unreadable:?}");
            assert_eq!(records[0].origin, Some(Origin::Published));
            assert_eq!(records[0].copies[0].artifact, "art_0000000000000001");
        }

        let mut older = vector(fixture!("artifacts-list-v1/list-default.json"));
        for item in older["reply"]["result"]["items"].as_array_mut().unwrap() {
            let item = item.as_object_mut().unwrap();
            item.remove("origin");
            item.remove("copies");
        }
        let (records, _, unreadable) =
            artifacts(&serde_json::to_vec(&older["reply"]).unwrap()).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        assert_eq!(records.len(), 2);
        assert!(
            records
                .iter()
                .all(|r| r.origin.is_none() && r.copies.is_empty())
        );
    }

    #[test]
    fn a_review_list_reads_file_and_diff_reviews() {
        let first = vector(fixture!("review-list-v1/first-page.json"));
        let (reviews, _, unreadable) = reviews(&wire_body(&first)).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        assert_eq!(
            reviews[0].subject,
            Subject::File {
                path: "/documents/plan.md".into()
            }
        );
        assert_eq!(notes_detail(&reviews[0]), "1 open note");
        let diff = vector(fixture!("review-list-v1/diff-row.json"));
        let (reviews, _, _) = self::reviews(&wire_body(&diff)).unwrap();
        assert_eq!(review_row(reviews[0].clone(), None).kind, Kind::Diff);
    }

    #[test]
    fn scope_list_and_watch_read_an_artifact_reviews_type_without_a_size() {
        let list = vector(fixture!("content-list-for-user-v1/review-next-page.json"));
        let (page, unreadable) =
            decode_review_list(&serde_json::to_vec(&list["reply"]).unwrap()).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        let op = Op::CoreReviewListForUserWatch;
        let SnapshotEvent::Versioned(_, snapshot, unreadable, _) =
            watch_event(op, &watch_sample(op)["snapshot"])
        else {
            panic!("the sample is a watch snapshot");
        };
        assert!(unreadable.is_empty(), "{unreadable:?}");
        for (page, id) in [(page, "rev_01"), (snapshot, "rev_watch_1")] {
            let review = page.reviews.into_iter().find(|r| r.id == id).unwrap();
            assert_eq!(
                review.subject,
                Subject::Artifact {
                    artifact: "art_0000000000000001".into(),
                    mime: Some("text/html".into()),
                    byte_count: None,
                }
            );
            assert_eq!(review_row(review, None).kind, Kind::Page);
        }
    }

    fn scoped(name: &str) -> Value {
        let text = match name {
            "artifact-first-page" => {
                fixture!("content-list-for-user-v1/artifact-first-page.json")
            }
            "artifact-next-page" => {
                fixture!("content-list-for-user-v1/artifact-next-page.json")
            }
            "artifact-workspace-filter" => {
                fixture!("content-list-for-user-v1/artifact-workspace-filter.json")
            }
            "artifact-empty" => {
                fixture!("content-list-for-user-v1/artifact-empty.json")
            }
            "review-first-page" => {
                fixture!("content-list-for-user-v1/review-first-page.json")
            }
            "review-agent-filter" => {
                fixture!("content-list-for-user-v1/review-agent-filter.json")
            }
            other => panic!("no sample {other}"),
        };
        vector(text)
    }

    #[test]
    fn a_scopes_page_names_whose_each_row_is_and_where_it_continues() {
        let first = scoped("artifact-first-page");
        let (records, next, unreadable) =
            artifacts(&serde_json::to_vec(&first["reply"]).unwrap()).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        assert_eq!(
            next.as_deref(),
            first["reply"]["result"]["nextCursor"].as_str()
        );
        let ada = Owner {
            agent: "agent_aaaaaaaa".into(),
            name: "Ada".into(),
            project: Some("project-a".into()),
            root: Some("/projects/a".into()),
        };
        assert_eq!(records[0].owner(), Some(ada.clone()));
        assert_eq!(
            artifact_row(records[0].clone()).owner,
            Some(ada.clone()),
            "the row keeps whose it is"
        );
        // An Alfonso with no project still owns its row.
        let filtered = scoped("artifact-workspace-filter");
        let (records, _, _) = artifacts(&serde_json::to_vec(&filtered["reply"]).unwrap()).unwrap();
        let cy = records
            .iter()
            .find(|r| r.owner_name.as_deref() == Some("Cy"))
            .unwrap()
            .owner()
            .unwrap();
        assert_eq!((cy.project, cy.root), (None, None));
        let reviews_page = scoped("review-first-page");
        let (reviews, next, unreadable) =
            reviews(&serde_json::to_vec(&reviews_page["reply"]).unwrap()).unwrap();
        assert!(unreadable.is_empty() && next.is_some(), "{unreadable:?}");
        assert_eq!(reviews[0].owner, Some(ada));
        assert_eq!(
            review_row(reviews[0].clone(), None).owner.map(|o| o.name),
            Some("Ada".to_string())
        );
        let empty = scoped("artifact-empty");
        let (records, next, _) = artifacts(&serde_json::to_vec(&empty["reply"]).unwrap()).unwrap();
        assert!(
            records.is_empty() && next.is_none(),
            "a null cursor ends the list"
        );
    }

    #[test]
    fn a_scope_asks_with_only_its_filters_and_continues_from_the_cursor_held() {
        let workspace = Scope {
            workspace: Some("workspace-a".into()),
            ..Scope::default()
        };
        let sent = scoped("artifact-workspace-filter")["request"]["params"].clone();
        let params = workspace.params(None);
        for key in ["workspaceId", "projectId", "agentId", "cursor"] {
            assert_eq!(params.get(key), sent.get(key), "{key}");
        }
        let asked = scoped("review-agent-filter")["request"]["params"].clone();
        let agent = Scope {
            agent: asked["agentId"].as_str().map(str::to_string),
            ..Scope::default()
        };
        for key in ["workspaceId", "projectId", "agentId"] {
            assert_eq!(agent.params(None).get(key), asked.get(key), "{key}");
        }
        let next = scoped("artifact-next-page")["request"]["params"].clone();
        assert_eq!(
            Scope::default().params(next["cursor"].as_str())["cursor"],
            next["cursor"]
        );
        // A scope's key names it again, and an agent id names none.
        let full = Scope {
            workspace: Some("w".into()),
            project: Some("p".into()),
            agent: Some("a".into()),
        };
        assert_eq!(Scope::of_key(&full.key()), Some(full));
        assert_eq!(
            Scope::of_key(&Scope::default().key()),
            Some(Scope::default())
        );
        assert_eq!(Scope::of_key("agent_aaaaaaaa"), None);
    }

    fn record(id: &str, at: i64) -> Record {
        Record {
            artifact_id: id.into(),
            made_by: None,
            title: format!("{id}.md"),
            mime: "text/markdown; charset=utf-8".into(),
            byte_count: Some(3200),
            kind: "file".into(),
            created_at: at,
            url: None,
            owner_agent: None,
            owner_name: None,
            owner_project: None,
            owner_root: None,
            origin: None,
            copies: Vec::new(),
        }
    }

    fn reviewing(id: &str, artifact: &str, ask: Option<&str>, at: i64) -> Review {
        Review {
            id: id.into(),
            title: format!("{artifact}.md"),
            subject: Subject::Artifact {
                artifact: artifact.into(),
                mime: None,
                byte_count: None,
            },
            ask: ask.map(str::to_string),
            notes: 2,
            open_notes: 0,
            updated_at: at,
            last_agent_reply_at: None,
            owner: None,
        }
    }

    /// A new connection to the computer the lists are read from leaves them
    /// in sight, and reads them again. An answer of the old one is not taken.
    #[test]
    fn lists_stand_while_a_new_connection_reads_them_again() {
        let key = Scope::default().key();
        let shown = HashSet::from([key.clone()]);
        let page = |ids: &[&str]| Page {
            records: ids.iter().map(|id| record(id, 10)).collect(),
            ..Page::default()
        };
        let mut state = Artifacts::default();
        state.place_demand(&shown);
        let first = state.place_starts().remove(0);
        assert!(state.place_finish(&key, first.ticket));
        state.apply_page(&key, true, Ok(page(&["art_a"])), &[]);
        let rows = state.by_agent[&key].rows.clone();
        assert_eq!(rows.len(), 1);

        state.read_again();
        let old = state.place_starts().remove(0);
        state.relink();
        assert_eq!(state.by_agent[&key].rows, rows);
        assert!(state.by_agent[&key].read && !state.reading(&key));
        assert!(
            !state.place_finish(&key, old.ticket),
            "the old connection's read"
        );
        state.place_demand(&shown);
        let again = state.place_starts();
        assert_eq!(again.len(), 1, "it is read again at once");
        assert_ne!(again[0].ticket, old.ticket);
        assert_eq!(state.by_agent[&key].rows, rows);
    }

    #[test]
    fn a_review_of_an_artifact_stands_in_for_it_and_one_waiting_on_an_ask_is_left_out() {
        let records = vec![
            record("art_a", 10),
            record("art_b", 30),
            record("art_c", 20),
        ];
        let reviews = vec![
            reviewing("rv_a", "art_a", None, 40),
            reviewing("rv_c", "art_c", Some("ask_waiting"), 50),
        ];
        let rows = rows(records, reviews, &["ask_waiting".to_string()]);
        let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
        // rv_a replaces art_a and is newest; rv_c's ask still waits, so art_c
        // shows as itself.
        assert_eq!(ids, ["rv_a", "art_b", "art_c"]);
        assert_eq!(
            rows[0].artifact.as_ref().map(|a| a.artifact_id.as_str()),
            Some("art_a"),
            "the review opens its artifact"
        );
        assert_eq!(
            (rows[0].kind, rows[0].detail.as_str()),
            (Kind::Markdown, "Done \u{b7} 2 notes")
        );
        assert_eq!(rows[1].detail, "Markdown \u{b7} 3 KB");
    }

    #[test]
    fn a_standalone_artifact_review_without_mime_keeps_its_old_kind() {
        let review = reviewing("rv_a", "art_a", None, 40);
        assert_eq!(review_row(review, None).kind, Kind::Other);
    }

    #[test]
    fn a_kind_follows_the_type_then_the_title() {
        let mut file = record("x", 0);
        for (mime, title, kind) in [
            ("image/png", "shot", Kind::Image),
            ("application/pdf", "spec", Kind::Pdf),
            ("text/plain", "notes.md", Kind::Markdown),
            ("text/plain", "notes", Kind::Text),
            ("application/octet-stream", "data.json", Kind::Code),
            ("application/octet-stream", "blob", Kind::Other),
            // An HTML file opens as its page, whether its type or its name
            // says it is one.
            ("text/html", "Interactive mock", Kind::Page),
            ("application/octet-stream", "mock.html", Kind::Page),
        ] {
            file.mime = mime.into();
            file.title = title.into();
            assert_eq!(kind_of(&file), kind, "{mime} {title}");
        }
        assert_eq!(kind_word(Kind::Page), "HTML page");
    }

    #[test]
    fn a_range_read_asks_as_core_records_it() {
        let last = vector(fixture!("artifact-range-v1/full-range.json"));
        let sent = &last["request"]["params"];
        assert_eq!(
            range_params(&Address::Artifact("art_0000000000000001".into()), 0, RANGE),
            *sent
        );
        // A question's attachment is read through the question. The recording
        // names it by its place; the app names it by its id.
        let last = vector(fixture!("artifact-range-v1/last-range.json"));
        let mut by_id = last["request"]["params"].clone();
        by_id.as_object_mut().unwrap().remove("index").unwrap();
        by_id["artifactId"] = "art_0000000000000001".into();
        let attachment = Address::Attachment {
            ask: "ask_range_sealed".into(),
            index: 0,
            artifact: "art_0000000000000001".into(),
        };
        assert_eq!(range_params(&attachment, 1048576, RANGE), by_id);
        let stat = vector(fixture!("artifact-range-v1/stat-sealed.json"));
        let stat: Stat =
            super::super::decode(&serde_json::to_vec(&stat["reply"]).unwrap()).unwrap();
        assert_eq!(
            (stat.size, stat.mime.as_str(), stat.sealed),
            (1048613, "application/octet-stream", true)
        );
        assert_eq!(
            stat.sha256.as_deref(),
            Some("e0ab1f1008d53ce20fa9136b001344ea28f6a64f59bb05da38823a236be0250f")
        );
        for (file, kind, url) in [
            ("get-file", "file", None),
            ("get-link", "link", Some("https://example.test/reference")),
        ] {
            let got = vector(match file {
                "get-file" => fixture!("artifact-reader-v1/get-file.json"),
                _ => fixture!("artifact-reader-v1/get-link.json"),
            });
            let reply: Value = serde_json::from_str(got["reply"].as_str().unwrap()).unwrap();
            let described: Described =
                super::super::decode(&serde_json::to_vec(&reply).unwrap()).unwrap();
            assert_eq!(
                (described.kind.as_str(), described.url.as_deref()),
                (kind, url)
            );
        }
        let refused = vector(fixture!("artifact-reader-v1/refusal-not-byte-backed.json"));
        let error: Value = serde_json::from_str(refused["reply"].as_str().unwrap()).unwrap();
        let error = CallError::Module(subc_protocol::ErrorBody::new(
            error["error"]["code"].as_str().unwrap(),
            error["error"]["message"].as_str().unwrap(),
        ));
        assert_eq!(
            content_refusal(&error),
            "This artifact is a link, with no file to show."
        );
    }

    #[test]
    fn artifact_source_path_decodes_disk_bytes_only_and_link_samples() {
        for (sample, expected) in [
            (
                fixture!("artifact-reader-v1/get-source-file.json"),
                Some("/fixture/attached/source-note.txt"),
            ),
            (fixture!("artifact-reader-v1/get-file.json"), None),
            (fixture!("artifact-reader-v1/get-link.json"), None),
        ] {
            let described: Described = super::super::decode(&wire_body(&vector(sample))).unwrap();
            assert_eq!(described.source_path.as_deref(), expected);
        }
    }

    fn watch_sample(op: Op) -> Value {
        vector(if op == Op::CoreArtifactListForUserWatch {
            fixture!("app-read-watch-v1/artifact.list_for_user_watch-snapshot.json")
        } else {
            fixture!("app-read-watch-v1/review.list_for_user_watch-snapshot.json")
        })
    }

    fn watch_event(op: Op, frame: &Value) -> SnapshotEvent<Page> {
        super::super::read_snapshot(
            op,
            &serde_json::to_vec(frame).unwrap(),
            if list_index(op) == 0 {
                decode_artifact_list
            } else {
                decode_review_list
            },
        )
        .unwrap()
    }

    #[test]
    fn a_hint_read_cannot_roll_back_a_newer_complete_snapshot_on_the_same_watch() {
        let key = Scope::default().key();
        let op = Op::CoreArtifactListForUserWatch;
        let mut state = Artifacts::default();
        let part = |id| Page {
            records: vec![record(id, 1)],
            first: (1, 0),
            part: ListPart::Artifacts,
            ..Page::default()
        };
        state.place_demand(&HashSet::from([key.clone()]));
        let (action, _) = state.apply_event(&key, SnapshotEvent::Hint(op, "v1".into()), &[]);
        assert!(matches!(action, Some(ListAction::Hint(_, _))));
        state.apply_event(
            &key,
            SnapshotEvent::Versioned(op, part("v2"), vec![], "v2".into()),
            &[],
        );
        assert_eq!(state.by_agent[&key].records[0].artifact_id, "v2");
        state.apply_event(
            &key,
            SnapshotEvent::HintRead(op, "v1".into(), Ok((part("v1"), vec![]))),
            &[],
        );
        assert_eq!(
            state.by_agent[&key].records[0].artifact_id, "v2",
            "a late read undid the newer full snapshot"
        );
        assert!(state.by_agent[&key].watches[0].has_digest("v2"));
        let (action, _) = state.apply_event(&key, SnapshotEvent::Hint(op, "v3".into()), &[]);
        assert!(matches!(action, Some(ListAction::Hint(_, _))));
        state.apply_event(
            &key,
            SnapshotEvent::HintRead(op, "v3".into(), Ok((part("v3"), vec![]))),
            &[],
        );
        assert_eq!(state.by_agent[&key].records[0].artifact_id, "v3");
    }

    #[test]
    fn a_hint_already_in_flight_cannot_replace_the_new_visits_snapshot() {
        let key = Scope::default().key();
        let op = Op::CoreArtifactListForUserWatch;
        let mut state = Artifacts::default();
        let shown = HashSet::from([key.clone()]);
        let part = |id| Page {
            records: vec![record(id, 1)],
            first: (1, 0),
            part: ListPart::Artifacts,
            ..Page::default()
        };
        state.place_demand(&shown);
        let (action, _) = state.apply_event(&key, SnapshotEvent::Hint(op, "old".into()), &[]);
        assert!(matches!(action, Some(ListAction::Hint(_, _))));
        state.place_demand(&HashSet::new());
        state.apply_event(&key, SnapshotEvent::WatchStopped(op), &[]);
        state.place_demand(&shown);
        state.apply_event(
            &key,
            SnapshotEvent::Versioned(op, part("current"), vec![], "new".into()),
            &[],
        );
        assert_eq!(state.by_agent[&key].records[0].artifact_id, "current");
        state.apply_event(
            &key,
            SnapshotEvent::HintRead(op, "old".into(), Ok((part("obsolete"), vec![]))),
            &[],
        );
        assert_eq!(
            state.by_agent[&key].records[0].artifact_id, "current",
            "a retired hint read replaced the current list"
        );
        let (action, _) = state.apply_event(&key, SnapshotEvent::Hint(op, "fresh".into()), &[]);
        assert!(matches!(action, Some(ListAction::Hint(_, _))));
        state.apply_event(
            &key,
            SnapshotEvent::HintRead(op, "fresh".into(), Ok((part("latest"), vec![]))),
            &[],
        );
        assert_eq!(state.by_agent[&key].records[0].artifact_id, "latest");
    }

    /// For each watch: a hint read let go when the list left sight, still
    /// unanswered when the list is back and a newer hint's read is under
    /// way, neither ends that read nor changes the watch when its answer or
    /// its error lands, and the newer read's answer lands. A hint read let
    /// go when the watch stopped is dropped the same way, and one watch's
    /// hint read never holds up the other's.
    #[test]
    fn a_hint_read_let_go_never_touches_the_newer_hint_read_of_either_watch() {
        let key = Scope::default().key();
        let shown = HashSet::from([key.clone()]);
        for op in LIST_WATCH_OPS {
            let index = list_index(op);
            let other = LIST_WATCH_OPS[1 - index];
            let part = |id: &str| {
                if index == 0 {
                    Page {
                        records: vec![record(id, 1)],
                        first: (1, 0),
                        part: ListPart::Artifacts,
                        ..Page::default()
                    }
                } else {
                    Page {
                        reviews: vec![reviewing(id, "artifact", None, 1)],
                        first: (0, 1),
                        part: ListPart::Reviews,
                        ..Page::default()
                    }
                }
            };
            let first = |state: &Artifacts| {
                let listing = &state.by_agent[&key];
                if index == 0 {
                    listing.records[0].artifact_id.clone()
                } else {
                    listing.reviews[0].id.clone()
                }
            };
            let hint = |state: &mut Artifacts, op: Op, digest: &str| {
                let (action, _) =
                    state.apply_event(&key, SnapshotEvent::Hint(op, digest.into()), &[]);
                matches!(action, Some(ListAction::Hint(..)))
            };
            let land = |state: &mut Artifacts, digest: &str, result| {
                state.apply_event(
                    &key,
                    SnapshotEvent::HintRead(op, digest.into(), result),
                    &[],
                );
            };
            let mut state = Artifacts::default();
            state.place_demand(&shown);
            assert!(hint(&mut state, op, "old"));
            assert!(hint(&mut state, other, "other"), "{op:?} held up {other:?}");
            state.place_demand(&HashSet::new());
            state.place_demand(&shown);
            assert!(
                hint(&mut state, op, "new"),
                "the read let go held up the new visit's"
            );
            assert!(!hint(&mut state, op, "newer"), "hints coalesce");
            land(&mut state, "old", Err("late".into()));
            land(&mut state, "old", Ok((part("obsolete"), vec![])));
            let watch = &state.by_agent[&key].watches[index];
            assert!(watch.live(), "the old error stopped the watch");
            assert!(!watch.has_digest("old"), "the old answer took the digest");
            assert!(
                !hint(&mut state, op, "newest"),
                "the old answer ended the new read"
            );
            land(&mut state, "new", Ok((part("current"), vec![])));
            assert_eq!(first(&state), "current");
            assert!(state.by_agent[&key].watches[index].has_digest("new"));

            assert!(hint(&mut state, op, "after"));
            state.apply_event(&key, SnapshotEvent::WatchStopped(op), &[]);
            land(&mut state, "after", Ok((part("stopped"), vec![])));
            assert_eq!(first(&state), "current", "a read let go at the stop");
            assert!(hint(&mut state, op, "again"));
        }
    }

    /// A part of watch `op`'s list that holds the one row `id`.
    fn part_of(op: Op, id: &str) -> Page {
        if list_index(op) == 0 {
            Page {
                records: vec![record(id, 1)],
                first: (1, 0),
                part: ListPart::Artifacts,
                ..Page::default()
            }
        } else {
            Page {
                reviews: vec![reviewing(id, "artifact", None, 1)],
                first: (0, 1),
                part: ListPart::Reviews,
                ..Page::default()
            }
        }
    }

    /// The first row of watch `op`'s part of the list `key`.
    fn first_of(state: &Artifacts, op: Op, key: &str) -> Option<String> {
        let listing = &state.by_agent[key];
        if list_index(op) == 0 {
            listing
                .records
                .first()
                .map(|record| record.artifact_id.clone())
        } else {
            listing.reviews.first().map(|review| review.id.clone())
        }
    }

    type Queue = tokio::sync::mpsc::UnboundedReceiver<SnapshotEvent<Page>>;

    /// A list in sight whose hint reads answer through its arrival queue as
    /// the app's do: the list, its key, what sends the answers, and the
    /// queue's far end.
    fn hinted_list() -> (Artifacts, String, PlaceAnswers, Queue) {
        let key = Scope::default().key();
        let mut state = Artifacts::default();
        let queue = state.receiver(&key).expect("one queue");
        state.place_demand(&HashSet::from([key.clone()]));
        let answers = state.place_answers(&key).expect("its queue");
        (state, key, answers, queue)
    }

    /// A hint of `digest` on watch `op`: the read it asks for, if any.
    fn hint_on(state: &mut Artifacts, key: &str, op: Op, digest: &str) -> Option<HintAsk> {
        match state
            .apply_event(key, SnapshotEvent::Hint(op, digest.into()), &[])
            .0
        {
            Some(ListAction::Hint(_, ask)) => Some(ask),
            _ => None,
        }
    }

    /// Sends what the read `ask` of watch `op` answered, as the app does, and
    /// applies it as the queue delivers it. Returns what the list asks for
    /// next.
    fn land_hint(
        state: &mut Artifacts,
        key: &str,
        (answers, queue): (&PlaceAnswers, &mut Queue),
        (op, ask): (Op, HintAsk),
        result: Result<(Page, Vec<String>), String>,
    ) -> Option<ListAction> {
        assert!(answers.send_hint(op, ask, result));
        let event = queue.try_recv().expect("the answer is queued");
        state.apply_event(key, event, &[]).0
    }

    /// Hints that come while a watch's hint read is under way are not lost.
    /// Once the read lands, one fresh read of the list catches it up to the
    /// newest, however many came; none when the newest is the digest that
    /// landed, and none when a full snapshot came meanwhile, whose late
    /// read's error then leaves the watch as it is.
    #[test]
    fn hints_during_a_hint_read_make_one_catch_up_read_once_it_lands() {
        for op in LIST_WATCH_OPS {
            let (mut state, key, answers, mut queue) = hinted_list();
            let ask = hint_on(&mut state, &key, op, "d1").expect("a read of d1");
            assert!(hint_on(&mut state, &key, op, "d2").is_none());
            assert!(hint_on(&mut state, &key, op, "d3").is_none());
            let read = Ok((part_of(op, "d1"), vec![]));
            let next = land_hint(&mut state, &key, (&answers, &mut queue), (op, ask), read);
            assert!(matches!(next, Some(ListAction::Refresh(Fetch::Fresh(1)))));
            let down = SnapshotEvent::WatchDown(op, None);
            assert!(
                state.apply_event(&key, down, &[]).0.is_none(),
                "one catch-up"
            );

            let ask = hint_on(&mut state, &key, op, "e1").expect("a read of e1");
            assert!(hint_on(&mut state, &key, op, "e1").is_none());
            let read = Ok((part_of(op, "e1"), vec![]));
            let next = land_hint(&mut state, &key, (&answers, &mut queue), (op, ask), read);
            assert!(next.is_none(), "nothing newer came");

            let ask = hint_on(&mut state, &key, op, "f1").expect("a read of f1");
            assert!(hint_on(&mut state, &key, op, "f2").is_none());
            let snapshot = SnapshotEvent::Versioned(op, part_of(op, "f3"), vec![], "f3".into());
            assert!(state.apply_event(&key, snapshot, &[]).0.is_none());
            let late = Err("late".into());
            let next = land_hint(&mut state, &key, (&answers, &mut queue), (op, ask), late);
            assert!(next.is_none(), "no catch-up after a full snapshot");
            let watch = &state.by_agent[&key].watches[list_index(op)];
            assert!(watch.live(), "a late error stopped the watch");
            assert!(watch.has_digest("f3"));
            assert_eq!(first_of(&state, op, &key).as_deref(), Some("f3"));
        }
    }

    /// Reads asked for by hints of one digest on three visits to the list are
    /// told apart by their numbers: the first two visits' answer and error
    /// land after the third visit's read began, and neither ends that read
    /// nor changes the list or the watch; the third's answer lands.
    #[test]
    fn hint_reads_of_one_digest_on_earlier_visits_are_told_apart() {
        for op in LIST_WATCH_OPS {
            let (mut state, key, answers, mut queue) = hinted_list();
            let shown = HashSet::from([key.clone()]);
            let mut asks = Vec::new();
            for _ in 0..3 {
                state.place_demand(&HashSet::new());
                state.place_demand(&shown);
                asks.push(hint_on(&mut state, &key, op, "same").expect("a read each visit"));
            }
            let mut asks = asks.into_iter().map(|ask| (op, ask));
            let obsolete = Ok((part_of(op, "obsolete"), vec![]));
            let first = asks.next().unwrap();
            let next = land_hint(&mut state, &key, (&answers, &mut queue), first, obsolete);
            assert!(next.is_none());
            let second = asks.next().unwrap();
            let old = Err("old".into());
            let next = land_hint(&mut state, &key, (&answers, &mut queue), second, old);
            assert!(next.is_none());
            let watch = &state.by_agent[&key].watches[list_index(op)];
            assert!(watch.live(), "the old error stopped the watch");
            assert!(!watch.has_digest("same"), "an old read took the digest");
            assert_eq!(first_of(&state, op, &key), None, "an old read entered");
            let current = Ok((part_of(op, "current"), vec![]));
            let third = asks.next().unwrap();
            land_hint(&mut state, &key, (&answers, &mut queue), third, current);
            assert!(state.by_agent[&key].watches[list_index(op)].has_digest("same"));
            assert_eq!(first_of(&state, op, &key).as_deref(), Some("current"));
        }
    }

    #[test]
    fn a_first_part_that_names_a_row_twice_can_be_replaced_again() {
        // A first part read as two pages names a row twice when the list
        // changed between its pages. The list keeps the row once, and the
        // next first part must take out only the rows the list holds.
        let key = Scope::default().key();
        let mut state = Artifacts::default();
        let part = |ids: &[&str]| Page {
            records: ids.iter().map(|id| record(id, 1)).collect(),
            first: (ids.len(), 0),
            part: ListPart::Artifacts,
            ..Page::default()
        };
        let held = |state: &Artifacts| {
            state.by_agent[&key]
                .records
                .iter()
                .map(|r| r.artifact_id.clone())
                .collect::<Vec<_>>()
        };
        state.apply_page(&key, true, Ok(part(&["a", "b", "a"])), &[]);
        assert_eq!(held(&state), ["a", "b"]);
        assert_eq!(
            state.by_agent[&key].first.0, 2,
            "the head counts the rows kept, not the rows sent"
        );
        // An older page the person loaded stays behind the first part.
        state.apply_page(
            &key,
            false,
            Ok(Page {
                records: vec![record("older", 1)],
                ..Page::default()
            }),
            &[],
        );
        state.apply_page(&key, true, Ok(part(&["c", "a"])), &[]);
        assert_eq!(
            held(&state),
            ["c", "a", "older"],
            "the new first part took the place of the old one and nothing else"
        );
        // A count larger than the list is something no reply decodes to
        // today. If it ever happens it must not stop the app.
        let mut state = Artifacts::default();
        state.apply_page(
            &key,
            true,
            Ok(Page {
                records: vec![record("only", 1)],
                first: (5, 0),
                ..Page::default()
            }),
            &[],
        );
        state.apply_page(&key, true, Ok(part(&["new"])), &[]);
        assert_eq!(held(&state), ["new"]);
    }

    #[test]
    fn artifact_pages_and_reader_content_report_changes_without_losing_retry_state() {
        let mut state = Artifacts::default();
        let key = Scope::default().key();
        let page = || Page {
            records: vec![record("new", 1)],
            ..Page::default()
        };
        assert!(state.apply_page(&key, true, Ok(page()), &[]));
        assert!(!state.apply_page(&key, true, Ok(page()), &[]));
        assert!(state.apply_page(&key, true, Err("offline".into()), &[]));
        assert!(!state.apply_page(&key, true, Err("offline".into()), &[]));
        assert!(state.apply_page(&key, true, Ok(page()), &[]));
        assert!(state.apply_page(&key, true, Ok(Page::default()), &[]));
        assert!(!state.apply_page(&key, true, Ok(Page::default()), &[]));

        let content = |bytes: &[u8], at| Content::Bytes {
            mime: "text/plain".into(),
            bytes: Arc::new(bytes.to_vec()),
            sealed: false,
            at,
        };
        let address = Address::Artifact("art_replay".into());
        let earlier = Instant::now() - REREAD;
        assert!(state.set_content(address.key(), content(b"notes", earlier)));
        assert!(state.content_due(address.artifact_id()));
        assert!(!state.set_content(address.key(), content(b"notes", Instant::now())));
        assert!(!state.content_due(address.artifact_id()));
        let failed = || Content::Failed {
            reason: "offline".into(),
            at: Instant::now(),
        };
        // A read that fails leaves the bytes in sight, and the next read is
        // due no sooner than after an answer.
        assert!(!state.set_content(address.key(), failed()));
        assert!(!state.content_due(address.artifact_id()));
        assert!(!state.set_content(address.key(), content(b"notes", Instant::now())));
        assert!(state.set_content(address.key(), content(b"", Instant::now())));
        // With nothing in sight the failure is what there is to say.
        let other = Address::Artifact("art_other".into());
        assert!(state.set_content(other.key(), failed()));
        assert!(!state.set_content(other.key(), failed()));
        assert!(state.set_content(other.key(), content(b"notes", Instant::now())));
    }

    #[test]
    fn app_read_watch_replaces_first_page_and_refreshes_loaded_pages() {
        let key = Scope::default().key();
        let mut state = Artifacts::default();
        state.apply_page(
            &key,
            true,
            Ok(Page {
                records: vec![record("old-first", 2)],
                first: (1, 0),
                next: (Some("second".into()), None),
                ..Page::default()
            }),
            &[],
        );
        state.apply_page(
            &key,
            false,
            Ok(Page {
                records: vec![record("older", 1)],
                next: (Some("third".into()), None),
                ..Page::default()
            }),
            &[],
        );
        let op = Op::CoreArtifactListForUserWatch;
        let fixture = watch_sample(op);
        let event = watch_event(op, &fixture["snapshot"]);
        assert!(matches!(
            state.apply_event(&key, event, &[]),
            (Some(ListAction::Refresh(Fetch::Fresh(2))), true)
        ));
        let listing = &state.by_agent[&key];
        assert_eq!(
            listing
                .records
                .iter()
                .map(|r| r.artifact_id.as_str())
                .collect::<Vec<_>>(),
            ["art_0000000000000001", "older"]
        );
        assert_eq!(
            listing.next.0.as_deref(),
            Some("third"),
            "the older-page cursor stays until the refresh lands"
        );
        // A repeated first frame on reconnect has no changed page to refresh.
        let (repeat, changed) = state.apply_event(&key, watch_event(op, &fixture["snapshot"]), &[]);
        assert!(repeat.is_none());
        assert!(!changed);
        state.begin(&key, &Fetch::Fresh(2));
        let mut changed = fixture["changed"].clone();
        changed["digest"] = "another-change".into();
        assert!(
            state
                .apply_event(&key, watch_event(op, &changed), &[])
                .0
                .is_none(),
            "defer a refresh while an explicit read is in flight"
        );
        let (mut page, _) = decode_artifact_list(
            &serde_json::to_vec(&serde_json::json!({"result":fixture["changedRead"]})).unwrap(),
        )
        .unwrap();
        page.part = ListPart::Both;
        assert!(matches!(
            state
                .apply_event(&key, SnapshotEvent::Read(Ok((page, Vec::new()))), &[])
                .0,
            Some(ListAction::Refresh(Fetch::Fresh(2)))
        ));
        assert_eq!(
            state.by_agent[&key].records.len(),
            1,
            "a fresh read removes stale older rows"
        );
    }

    #[test]
    fn app_read_watch_fallback_and_failures_keep_last_good_rows() {
        let key = Scope::default().key();
        let mut state = Artifacts::default();
        for op in LIST_WATCH_OPS {
            state.apply_event(&key, watch_event(op, &watch_sample(op)["snapshot"]), &[]);
        }
        assert!(state.by_agent[&key].read);
        assert!(
            state.read_request(&key).is_none(),
            "live watches suppress timed reads"
        );
        let held = state.by_agent[&key].rows.clone();
        let op = Op::CoreReviewListForUserWatch;
        state.apply_event(
            &key,
            SnapshotEvent::WatchDown(op, Some("refused".into())),
            &[],
        );
        assert!(state.read_request(&key).is_some());
        assert_eq!(state.by_agent[&key].rows, held);
        state.apply_event(&key, SnapshotEvent::WatchStopped(op), &[]);
        assert!(state.by_agent[&key].watches[1].needs_start());
        state.begin(&key, &Fetch::Fresh(1));
        state.apply_event(
            &key,
            SnapshotEvent::HintRead(op, "missing".into(), Err("read failed".into())),
            &[],
        );
        assert!(
            state.by_agent[&key].reading,
            "hint errors do not complete an explicit read"
        );
        assert_eq!(state.by_agent[&key].rows, held);
        assert!(Artifacts::default().read_request("agent_legacy").is_some());
    }

    #[tokio::test]
    async fn app_read_watch_lists_and_explicit_reads_share_one_arrival_queue() {
        let key = Scope::default().key();
        let mut state = Artifacts::default();
        let mut rx = state.receiver(&key).unwrap();
        assert!(state.receiver(&key).is_none());
        let fixture = watch_sample(Op::CoreArtifactListForUserWatch);
        state.by_agent[&key].watches[0]
            .sender()
            .send(watch_event(
                Op::CoreArtifactListForUserWatch,
                &fixture["snapshot"],
            ))
            .ok()
            .unwrap();
        state.by_agent[&key].watches[1]
            .sender()
            .send(watch_event(
                Op::CoreReviewListForUserWatch,
                &watch_sample(Op::CoreReviewListForUserWatch)["snapshot"],
            ))
            .ok()
            .unwrap();
        let (mut page, unreadable) = decode_artifact_list(
            &serde_json::to_vec(&serde_json::json!({"result":fixture["changedRead"]})).unwrap(),
        )
        .unwrap();
        page.part = ListPart::Both;
        state.by_agent[&key].watches[0]
            .sender()
            .send(SnapshotEvent::Read(Ok((page, unreadable))))
            .ok()
            .unwrap();
        state.apply_event(&key, rx.recv().await.unwrap(), &[]);
        assert!(
            !state.by_agent[&key].read,
            "an unanswered second list is not known empty"
        );
        assert_eq!(state.by_agent[&key].rows[0].title, "First document");
        state.apply_event(&key, rx.recv().await.unwrap(), &[]);
        assert!(state.by_agent[&key].read);
        assert_eq!(state.by_agent[&key].rows[0].title, "Document revision 21");
        state.apply_event(&key, rx.recv().await.unwrap(), &[]);
        assert_eq!(state.by_agent[&key].rows[0].title, "Document revision 21");
        assert!(
            state.by_agent[&key].rows[0].review.is_none(),
            "the last arrival was the explicit replacement"
        );
    }

    #[test]
    fn app_read_watch_unreadable_rows_are_dropped_by_read_decoders() {
        for op in LIST_WATCH_OPS {
            let mut frame = watch_sample(op)["snapshot"].clone();
            let rows = if list_index(op) == 0 {
                "items"
            } else {
                "reviews"
            };
            frame["body"][rows]
                .as_array_mut()
                .unwrap()
                .push(serde_json::json!({"bad":"row"}));
            let event = watch_event(op, &frame);
            assert!(
                matches!(&event, SnapshotEvent::Versioned(_, _, unreadable, _) if unreadable.len() == 1)
            );
            let mut state = Artifacts::default();
            let key = Scope::default().key();
            state.apply_event(&key, event, &[]);
            assert_eq!(state.by_agent[&key].rows.len(), 1);
        }
    }
}

#[cfg(test)]
mod module_maker_tests;

#[cfg(test)]
mod join_tests {
    use super::*;

    /// Two computers' rows of one list join newest first, and an id both
    /// list shows once, as the first list holds it, so what opens it goes
    /// to one computer.
    #[test]
    fn two_computers_rows_join_newest_first_with_each_id_once() {
        let row = |id: &str, at: i64, title: &str| {
            Arc::new(Row {
                id: id.into(),
                title: title.into(),
                kind: Kind::Other,
                detail: String::new(),
                at,
                artifact: None,
                review: None,
                owner: None,
            })
        };
        let here = [row("b", 20, "here"), row("a", 10, "here")];
        let there = [row("c", 30, "there"), row("b", 25, "there")];
        let joined = join_rows([here.as_slice(), there.as_slice()]);
        assert_eq!(
            joined
                .iter()
                .map(|row| (row.id.as_str(), row.title.as_str()))
                .collect::<Vec<_>>(),
            [("c", "there"), ("b", "here"), ("a", "here")]
        );
    }

    /// A file that can still change is read again while a reader shows it.
    /// It stays in sight until the answer, whatever the answer is, and one
    /// read goes out at a time.
    #[test]
    fn a_shown_file_read_again_stays_in_sight() {
        let id = "art_open";
        let bytes = |words: &str, at| Content::Bytes {
            mime: "text/markdown".into(),
            bytes: Arc::new(words.as_bytes().to_vec()),
            sealed: false,
            at,
        };
        let shown = |held: &Artifacts| match held.shown_content(id) {
            Some(Content::Bytes { bytes, .. }) => String::from_utf8(bytes.to_vec()).unwrap(),
            other => panic!("not in sight: {other:?}"),
        };
        let long_ago = Instant::now().checked_sub(REREAD * 2).unwrap();
        let mut held = Artifacts::default();
        held.showing_content(&[id.into()]);
        assert!(held.content_due(id));
        assert!(held.begin_content(id.into()), "the first read says so");
        assert!(!held.content_due(id));
        assert!(held.set_content(id.into(), bytes("first", long_ago)));

        assert!(held.content_due(id));
        assert!(!held.begin_content(id.into()));
        assert_eq!(shown(&held), "first");
        assert!(!held.content_due(id), "one read at a time");
        let failed = |at| Content::Failed {
            reason: "timed out".into(),
            at,
        };
        assert!(!held.set_content(id.into(), failed(long_ago)));
        assert_eq!(shown(&held), "first", "a failed read says nothing new");

        assert!(held.content_due(id));
        assert!(!held.begin_content(id.into()));
        assert!(held.set_content(id.into(), bytes("second", Instant::now())));
        assert_eq!(shown(&held), "second");
        assert!(!held.content_due(id));
    }
}
