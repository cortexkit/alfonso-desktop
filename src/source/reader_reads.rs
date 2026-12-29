//! What the artifacts reader reads, when it shows it and not before: the
//! bytes of a stored file, the review it shows, and a code change's files.
//! The review whose notes stand beside an open document is read here too.
//! Core says when each is due (`Artifacts::content_due`, `Reviews::due`,
//! `Reviews::wants_changes`): a file that can no longer change, which
//! Prefrontal marks as sealed, is read once while the app holds its bytes,
//! and one still being written again after a while; a review is read again
//! every half minute while it shows, and a code change's files once for its
//! newest round.

use std::sync::Arc;
use std::time::Instant;

use alfonso_core::panes::reader_timing::{DecodeSpan, OpenTiming, ReadSpan};
use alfonso_core::wire::artifacts::{self, Address, Described, ReadContent};
use alfonso_core::wire::reviews::{self, REREAD};

use super::{Data, Live};
use crate::panes::reader::pictures::Watch;

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_TIME: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}

/// Elapsed time across threads must not depend on corrections to the wall clock.
pub(crate) fn reader_time() -> Instant {
    #[cfg(test)]
    if let Some(at) = TEST_TIME.get() {
        return at;
    }
    Instant::now()
}

pub(crate) struct ReadReply<T> {
    pub value: T,
    pub span: Option<ReadSpan>,
}

/// A pending open can outlive a build: a poll after the image cache wakes
/// the window makes the decoded picture visible.
pub(crate) struct VisibleFile {
    pub id: String,
    timing: OpenTiming,
    /// The picture shown and the stamps of its decode, when they are
    /// watched, until it is drawn.
    image: Option<(rune::Image, Option<Arc<Watch>>)>,
    /// The picture was seen decoded, with the stamps of its decode: the
    /// open is logged once the frame that draws it has drawn
    /// ([`VisibleFile::frame_drawn`]), or by the next poll where the window
    /// reports no frame drawn.
    seen: Option<Option<DecodeSpan>>,
    pub read: Option<ReadSpan>,
}

impl VisibleFile {
    pub fn new(id: String, at: Instant) -> Self {
        Self {
            id,
            timing: OpenTiming::new(at),
            image: None,
            seen: None,
            read: None,
        }
    }

    pub fn picture(&mut self, decodes: &crate::pictures::Decodes, image: &rune::Image) {
        self.show_picture(decodes, image, None);
    }

    /// [`VisibleFile::picture`] for a picture whose decode `watch` stamps,
    /// which the timing log then divides.
    pub fn watched_picture(
        &mut self,
        decodes: &crate::pictures::Decodes,
        image: &rune::Image,
        watch: &Arc<Watch>,
    ) {
        self.show_picture(decodes, image, Some(watch));
    }

    fn show_picture(
        &mut self,
        decodes: &crate::pictures::Decodes,
        image: &rune::Image,
        watch: Option<&Arc<Watch>>,
    ) {
        if self.timing.pending() && self.seen.is_none() {
            self.image = Some((image.clone(), watch.cloned()));
            self.look(decodes);
        }
    }

    /// A poll ran: logs an open seen at an earlier poll whose frame was not
    /// reported drawn, and looks whether the picture has decoded.
    pub fn poll_picture(&mut self, decodes: &crate::pictures::Decodes) {
        self.frame_drawn();
        self.look(decodes);
    }

    fn look(&mut self, decodes: &crate::pictures::Decodes) {
        if let Some((image, watch)) = &self.image
            && decodes.published(image)
        {
            if image.size().is_some() {
                let mut decode = watch.as_ref().map(|watch| watch.span());
                if let Some(decode) = &mut decode {
                    decode.seen = Some(reader_time());
                }
                self.image = None;
                self.seen = Some(decode);
            } else if image.error().is_some() {
                self.image = None;
            }
        }
    }

    /// The window's frame has drawn: an open whose picture was seen decoded
    /// before it is logged as drawn now.
    pub fn frame_drawn(&mut self) {
        if let Some(decode) = self.seen.take() {
            self.log(decode);
        }
    }

    pub fn drawn(&mut self) {
        self.image = None;
        self.seen = None;
        self.log(None);
    }

    /// Whether the open waits for its picture to be seen decoded.
    pub fn waits(&self) -> bool {
        self.timing.pending()
    }

    /// Whether the open waits to be seen drawn.
    #[cfg(test)]
    pub fn pending(&self) -> bool {
        self.timing.pending()
    }

    fn log(&mut self, decode: Option<DecodeSpan>) {
        if self.timing.pending() {
            self.timing
                .drawn(&self.id, reader_time(), self.read, decode);
        }
    }
}

/// What the readers in sight show, and so need read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Wants {
    /// Stored files shown, by artifact id.
    pub content: Vec<String>,
    /// Stored files the reader shows as PDF previews, with their names.
    pub pdfs: Vec<StoredPdf>,
    /// The reviews shown, each once, by the id the list holds it under.
    pub reviews: Vec<String>,
    /// The code changes shown, each once: its review's id and the round whose
    /// files show.
    pub changes: Vec<(String, u64)>,
}

impl Wants {
    /// Adds review `id`, unless it is among them.
    pub fn add_review(&mut self, id: &str) {
        if !self.reviews.iter().any(|held| held == id) {
            self.reviews.push(id.to_owned());
        }
    }

    /// Adds the files of review `id` as of round `round`, unless files of it
    /// are among them: the app holds one round's files of a review.
    pub fn add_changes(&mut self, id: &str, round: u64) {
        if !self.changes.iter().any(|(held, _)| held == id) {
            self.changes.push((id.to_owned(), round));
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct StoredPdf {
    pub id: String,
    pub title: String,
}

/// The reads due now for `wants`, and for `more_files`, a code change whose
/// next files the person asked for.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Due {
    pub content: Vec<Address>,
    pub reviews: Vec<String>,
    /// Each a review, its round, and where its next page of files starts, for
    /// a page after the first.
    pub changes: Vec<(String, u64, Option<String>)>,
}

pub(crate) fn due(data: &Data, wants: &Wants, more_files: Option<&str>) -> Due {
    let content = wants
        .content
        .iter()
        .filter(|id| {
            // A read made ahead and still on its way brings these bytes.
            !data.artifacts.reading_ahead(id)
                && if wants.pdfs.iter().any(|pdf| pdf.id.as_str() == id.as_str()) {
                    data.artifacts.preview_due(id)
                } else {
                    data.artifacts.content_due(id)
                }
        })
        .map(|id| Address::Artifact(id.clone()))
        .collect();
    let reviews = wants
        .reviews
        .iter()
        .filter(|id| data.reviews.due(id))
        .cloned()
        .collect();
    let now = Instant::now();
    let mut changes: Vec<_> = wants
        .changes
        .iter()
        .filter(|(review, round)| data.reviews.wants_changes(review, *round, now))
        .map(|(review, round)| (review.clone(), *round, None))
        .collect();
    if let Some(review) = more_files
        && changes.iter().all(|(first, ..)| first != review)
        && let Some((round, cursor)) = data.reviews.next_changes(review)
    {
        changes.push((review.to_owned(), round, Some(cursor)));
    }
    Due {
        content,
        reviews,
        changes,
    }
}

/// Records each read in `due` as under way, so a later poll asks for none
/// of them again.
pub(crate) fn begin(data: &mut Data, due: &Due) {
    for address in &due.content {
        crate::shown::Shown::apply(&mut data.artifacts, |held| {
            held.begin_content(address.artifact_id().to_owned())
        });
    }
    for id in &due.reviews {
        data.reviews.begin_read(id);
    }
    for (review, round, _) in &due.changes {
        data.reviews.begin_changes(review, *round);
    }
}

/// The reads due now for `wants` and `more_files` ([`due`]), recorded as
/// under way ([`begin`]); none when nothing is due.
#[cfg(test)]
pub(crate) fn take_due(data: &mut Data, wants: &Wants, more_files: Option<&str>) -> Option<Due> {
    let due = due(data, wants, more_files);
    if due == Due::default() {
        return None;
    }
    begin(data, &due);
    Some(due)
}

impl Data {
    #[cfg(test)]
    pub(crate) fn apply_reader_content(&mut self, id: String, content: artifacts::Content) {
        crate::shown::Shown::apply(&mut self.artifacts, |held| {
            held.arrived_content(id, content)
        });
    }

    pub(crate) fn keep_document_content(
        &mut self,
        read: &ReadContent,
        description: Option<Described>,
    ) {
        crate::shown::Shown::apply(&mut self.artifacts, |held| {
            held.keep_content(read, description)
        });
    }

    pub(crate) fn apply_review(
        &mut self,
        id: String,
        result: Result<(reviews::Detail, Vec<String>), String>,
    ) {
        self.first_reads
            .artifact_review_answered(&id, result.is_ok());
        crate::shown::Shown::apply(&mut self.reviews, |held| held.apply_read(id, result));
    }

    pub(crate) fn apply_review_changes(
        &mut self,
        review: String,
        result: Result<reviews::Changes, reviews::Unread>,
        later: bool,
    ) {
        crate::shown::Shown::apply(&mut self.reviews, |held| {
            held.apply_changes(review, result, later, Instant::now())
        });
    }
}

/// Warms just the review of the row the untouched Artifacts reader picks.
/// Its files and lists from other computers still depend on what is shown.
pub(super) fn opening_review(data: &mut Data) -> Option<String> {
    use super::first_reads::Place::Artifacts;
    use alfonso_core::artifacts_list;

    if !data.first_reads.may_open_artifact_review() {
        return None;
    }
    let key = super::artifact_reads::opening_list();
    let listing = data.artifacts.by_agent.get(&key).filter(|list| list.read)?;
    let rows = artifacts_list::rows(&key, &listing.rows, &data.seen_reviews);
    let picked = artifacts_list::picked(&rows, None);
    data.first_reads
        .artifact_row(picked.map(|row| row.id.as_str()));
    let Some(review) = picked.and_then(|row| row.review.as_ref()) else {
        data.first_reads.answered(Artifacts, true);
        return None;
    };
    let held = data.reviews.by_id.get(&review.id);
    if held.is_some_and(|held| held.detail.is_some()) {
        data.first_reads.answered(Artifacts, true);
        return None;
    }
    let selected = data.first_reads.artifact_review(&review.id);
    (selected && !held.is_some_and(|held| held.is_reading())).then(|| review.id.clone())
}

impl Live {
    /// Keep a completed read even if the person stepped to another file
    /// while the first one was on its way.
    pub(crate) fn keep_document_read(
        &self,
    ) -> impl FnOnce(ReadContent, Option<Described>) + Send + use<> {
        let out = self.out.clone();
        move |read, description| {
            out.change(move |data| data.keep_document_content(&read, description));
        }
    }

    /// Reads the file at `address`, which ask `ask` names, from the computer
    /// that listed that ask. The answer goes to the store of stored
    /// pictures, which hands bytes that were checked on to the reader's.
    pub(crate) fn read_ask_file(
        &self,
        data: &Data,
        ask: &str,
        address: Address,
    ) -> Option<std::sync::mpsc::Receiver<ReadReply<Result<ReadContent, String>>>> {
        let conn = self.files_conn(data, data.ask_computer(ask))?;
        Some(self.document_task(async move {
            let sent = Instant::now();
            let value = artifacts::read_content(conn, &address).await;
            let received = Instant::now();
            ReadReply {
                value,
                span: Some(ReadSpan { sent, received }),
            }
        }))
    }

    /// Starts the reads the readers in sight need: `wants`, and the next
    /// files of `more_files` when the person asked for them. Returns the
    /// stored files whose reads it started, or none with no connection yet.
    pub(crate) fn read_reader(
        &self,
        data: &mut Data,
        wants: &Wants,
        more_files: Option<&str>,
    ) -> Option<Vec<String>> {
        crate::shown::Shown::quiet(&mut data.artifacts).showing_content(&wants.content);
        for wait in crate::shown::Shown::quiet(&mut data.reviews).changes_wakes(Instant::now()) {
            self.wake_in(wait);
        }
        // A file or review is read from the computer that listed it, or the
        // one its Fonso took it to. One
        // whose computer can't be reached now waits for it, rather than
        // being asked of another computer.
        let here = self.consumer.get().is_some();
        let reachable = |data: &Data, computer: Option<&str>| match computer {
            None => here,
            Some(computer) => data.computer_bindings.get(computer).is_some(),
        };
        let mut wants = wants.clone();
        wants
            .content
            .retain(|id| reachable(data, data.artifact_computer(id)));
        wants
            .reviews
            .retain(|id| reachable(data, data.review_computer(id)));
        wants
            .changes
            .retain(|(id, _)| reachable(data, data.review_computer(id)));
        if !here && wants == Wants::default() {
            return None;
        }
        let mut due = due(data, &wants, more_files);
        let visible_due = due != Due::default();
        if let Some(review) = opening_review(data)
            && !due.reviews.contains(&review)
        {
            if reachable(data, data.review_computer(&review)) {
                due.reviews.push(review);
            } else {
                data.first_reads.artifact_review_answered(&review, false);
            }
        }
        if due == Due::default() {
            return Some(Vec::new());
        }
        begin(data, &due);
        let started: Vec<String> = due
            .content
            .iter()
            .map(|address| address.artifact_id().to_owned())
            .collect();
        // A review is read again after REREAD while it shows, and a file
        // still growing too; nothing else draws a frame then.
        if visible_due {
            self.wake_in(REREAD);
        }
        for address in due.content {
            let Some(conn) = self.files_conn(data, data.address_computer(&address)) else {
                continue;
            };
            let pdf = wants
                .pdfs
                .iter()
                .find(|pdf| pdf.id == address.artifact_id())
                .cloned();
            let out = self.out.clone();
            self.runtime.spawn(async move {
                let sent = Instant::now();
                let result = if let Some(pdf) = pdf {
                    artifacts::read_preview(conn, &address, &pdf.title, Some("application/pdf"))
                        .await
                } else {
                    artifacts::read_content(conn, &address).await
                };
                let received = Instant::now();
                let id = address.artifact_id().to_owned();
                out.change(move |data| {
                    crate::shown::Shown::apply(&mut data.artifacts, |held| {
                        held.finish_content(id, result, ReadSpan { sent, received })
                    });
                });
            });
        }
        for id in due.reviews {
            let computer = data.review_computer(&id).map(str::to_owned);
            if let Some(conn) = self.files_conn(data, computer.as_deref()) {
                self.read_review(conn, computer, id);
            }
        }
        for files in due.changes {
            let computer = data.review_computer(&files.0).map(str::to_owned);
            if let Some(conn) = self.files_conn(data, computer.as_deref()) {
                self.read_review_files(conn, computer, files);
            }
        }
        Some(started)
    }

    /// Starts the reads of the files of `ahead` that a reader may show next
    /// and that are not held ([`alfonso_core::wire::artifacts::Artifacts::ahead_due`]).
    /// Each is read from the computer that listed it, as a reader's own read
    /// is.
    pub(crate) fn read_ahead(&self, data: &mut Data, ahead: &[String]) {
        let due = crate::shown::Shown::quiet(&mut data.artifacts).ahead_due(ahead);
        for id in due {
            let Some(conn) = self.files_conn(data, data.artifact_computer(&id)) else {
                continue;
            };
            crate::shown::Shown::quiet(&mut data.artifacts).begin_ahead(&id);
            let out = self.out.clone();
            self.runtime.spawn(async move {
                let address = Address::Artifact(id.clone());
                let sent = Instant::now();
                let result = artifacts::read_content(conn, &address).await;
                let received = Instant::now();
                out.change(move |data| {
                    crate::shown::Shown::apply(&mut data.artifacts, |held| {
                        held.finish_ahead(id, result, ReadSpan { sent, received })
                    });
                });
            });
        }
    }
}
