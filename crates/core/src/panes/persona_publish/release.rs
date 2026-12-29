//! The Catalog's final review of a prepared release folder, and its one
//! publication, as rules that hold without a window.
//!
//! - Once `persona.publish_prepare` has written the folder and the person
//!   has read its manifest, one `catalog.preview_release` of that folder,
//!   under the publisher it was prepared for, gives the final review: each
//!   package at its version with its archive's digest, and one digest for
//!   the whole release. It is a read; when it fails, Check again only reads
//!   it again.
//! - Publish publicly is a separate, final press. It sends one
//!   `catalog.publish_release` quoting the digest the review gave, so only
//!   what the person reviewed can be published. The app never works out a
//!   digest or a version itself.
//! - Nothing is sent again by itself. No read can tell whether a
//!   publication whose answer was lost reached the Catalog: the review reads
//!   the folder, which is the same either way. So the dialog says it isn't
//!   known, and only a new press of Publish publicly asks again. That press
//!   reuses the lost request's key when it would send exactly the same
//!   request, and the service answers a repeated key with the first
//!   outcome, so a release is never published twice; any change takes a
//!   fresh key. A publication some of whose packages were refused is asked
//!   again the same way, since the service resumes it under the same key.
//! - A publication whose outcome isn't settled stays unsettled until an
//!   answer gives its packages' outcomes. An answer the recordings don't
//!   show (a lost or unreadable one, or an unknown refusal code) settles
//!   nothing. Nor does a later press that failed in any way, even one that
//!   never left or was refused: the service may still have published the
//!   earlier one. So no words after such a press say nothing was published,
//!   and the packages an earlier answer confirmed stay shown.
//! - Only an explicit registry refusal establishes that the upload failed,
//!   and only if all previous attempts are accounted for. A press under the same key may
//!   upload a package an earlier answer refused, so once one may have
//!   reached the registry without an answer, the refused packages are
//!   unconfirmed; a later refusal doesn't make them refused again. A
//!   package an answer confirmed published stays confirmed.

use serde_json::Value;

use crate::gate::Operation;
use crate::panes::persona_authoring::ComputerId;
use crate::wire::persona_authoring::publish::PreparedRelease;
use crate::wire::persona_authoring::{ExactVersion, PackageName};
use crate::wire::projects::publishers::Publisher;
use crate::wire::projects::release::{
    PackageOutcome, PackageStatus, Published, Refusal, ReleaseFolder, ReleaseReview, Reply, Sha256,
};

// --- Words -----------------------------------------------------------------------

/// The press on the prepared release's manifest that asks for the final
/// review.
pub const REVIEW_RELEASE: &str = "Review release";
/// The final press, and the presses beside it.
pub const PUBLISH_PUBLICLY: &str = "Publish publicly";
pub const REVIEW_FILES: &str = "Review files\u{2026}";
pub const BACK: &str = "Back";
/// The warning over the final review.
pub const ANYONE: &str = "Anyone will be able to download this persona.";
pub const CHECK_PRIVATE: &str =
    "Check the instructions and files for private information before publishing.";
/// What needs the person's approval besides the press: the computer asks
/// them to confirm the publication. The asking computer is the one the
/// person is at, whichever computer holds the folder.
pub const CONFIRM: &str = "This computer asks you to verify it\u{2019}s you.";
/// Under a review that couldn't be read.
pub const REVIEW_FAILED_ADVICE: &str =
    "Catalog didn\u{2019}t answer. Try checking again before publishing.";
/// The labels of the rows of Review files.
pub const FILES: &str = "Files";
pub const FOLDER: &str = "Folder";
pub const PACKAGE_DIGEST: &str = "Archive digest";
pub const RELEASE_DIGEST: &str = "Release digest";

/// A computer's name as a sentence uses it, for one whose name isn't known.
const THIS_COMPUTER: &str = "this computer";

/// The computer's name in a sentence: its own name when it has one worth
/// showing, otherwise "this computer".
fn at(computer: Option<&str>) -> &str {
    computer
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(THIS_COMPUTER)
}

/// The title of the final review of `title`'s release.
pub fn publish_title(title: &str) -> String {
    format!("Publish {title} to Catalog?")
}

/// One package of the release: "@example/persona-reviewer · 1.0.0".
pub fn package_line(name: &str, version: &str) -> String {
    format!("{name} \u{b7} {version}")
}

/// Where the release goes: the publisher's registry.
pub fn publish_to(registry: &str) -> String {
    format!("Publish to {registry}")
}

/// The license and the source the release names.
pub fn license_line(license: &str, source: &str) -> String {
    format!("{license} \u{b7} {source}")
}

/// The Catalog persona the release was copied from.
pub fn fork_of(name: &str, version: &str) -> String {
    format!("Copy of {name} {version}")
}

/// While the folder is being checked.
pub fn checking(computer: Option<&str>) -> String {
    format!("Checking the release folder on {}\u{2026}", at(computer))
}

/// When the folder couldn't be checked.
pub fn review_failed_headline(computer: Option<&str>) -> String {
    format!(
        "Couldn\u{2019}t check the release folder on {}.",
        at(computer)
    )
}

/// The title of the view that lists the release's files and digests.
pub fn files_title(title: &str) -> String {
    format!("Files in the release of {title}")
}

/// What a refusal of the review or of the publication says. Each recorded
/// refusal is given before anything is signed or uploaded.
pub fn refused(refusal: &Refusal, publisher: &Publisher, computer: Option<&str>) -> String {
    let at = at(computer);
    match refusal {
        Refusal::PublisherKeyMissing => format!(
            "{at} has no signing key for {}. Nothing was published.",
            publisher.scope
        ),
        Refusal::OperatorDeclined => {
            "Verifying it\u{2019}s you didn\u{2019}t complete. Nothing was published.".to_owned()
        }
        Refusal::WriteNotPermitted => format!(
            "Only {at} itself, or a device paired with it, can publish its releases. Nothing was \
             published."
        ),
        Refusal::CallerForbidden | Refusal::Other(_) => {
            format!("Catalog on {at} refused the release. Nothing was published.")
        }
    }
}

/// Where one package of a publication stands, after every answer to the
/// presses under its key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// An answer said the package was uploaded.
    Published,
    /// An answer said the registry already held this exact version.
    AlreadyPublished,
    /// The registry answered with a refusal that proves the package wasn't
    /// uploaded by that press, and no other press under the same
    /// key may have uploaded it.
    NotPublished,
    /// Whether the package was published isn't known: its refusal proves
    /// nothing, or another press under the same key may have uploaded it.
    Unconfirmed,
}

impl Standing {
    /// Whether an answer confirmed the package is in the Catalog.
    pub fn confirmed(self) -> bool {
        matches!(self, Standing::Published | Standing::AlreadyPublished)
    }
}

/// Examples only. Catalog passes registry codes through, so this cannot be
/// an allowlist for deciding whether the registry answered.
#[cfg(test)]
pub(super) const REGISTRY_REFUSALS: [&str; 26] = [
    "kind_retired",
    "registry_hiccup",
    "version_exists",
    "scope_unknown",
    "signature_invalid",
    "key_unknown",
    "key_revoked",
    "key_not_valid",
    "archive_too_large",
    "manifest_too_large",
    "record_invalid",
    "name_invalid",
    "name_not_canonical",
    "name_kind_mismatch",
    "record_mismatch",
    "archive_invalid",
    "manifest_invalid",
    "role_contract_unknown",
    "role_capability_refused",
    "files_mismatch",
    "flow_id_mismatch",
    "flow_version_not_increasing",
    "id_bound",
    "storage_limit",
    "rate_limited",
    "publish_unavailable",
];

/// The words for one package of a publication's answer that stands at
/// `standing`.
pub fn outcome_words(outcome: &PackageOutcome, standing: Standing) -> String {
    let package = format!("{} {}", outcome.name.as_str(), outcome.version.as_str());
    match standing {
        Standing::Published => format!("{package} is published."),
        Standing::AlreadyPublished => format!("{package} was already published."),
        Standing::NotPublished => format!("{package} wasn\u{2019}t published."),
        Standing::Unconfirmed => format!("Publication of {package} isn\u{2019}t confirmed."),
    }
}

/// Over the answer of the publication of `title` whose packages stand at
/// `standings`.
pub fn published_headline(title: &str, standings: &[Standing]) -> String {
    if standings.contains(&Standing::Unconfirmed) {
        format!("Publication of {title} isn\u{2019}t confirmed.")
    } else if standings == [Standing::NotPublished] {
        format!("{title} wasn’t published.")
    } else if standings.contains(&Standing::NotPublished) {
        format!("Part of {title} wasn\u{2019}t published.")
    } else {
        format!("{title} is published in Catalog.")
    }
}

/// Under a publication some of whose packages aren't confirmed published.
pub const PARTLY_ADVICE: &str =
    "Publish publicly again asks for the same release, and it can\u{2019}t be published twice.";

/// What is known of one package before an answer to a press under its key.
#[derive(Clone, Copy)]
enum Before<'a> {
    /// No other press went out under the key.
    Nothing,
    /// An earlier press under the key may have uploaded it, and no answer
    /// gave its outcome.
    Unknown,
    /// An earlier answer gave this outcome, which stands at the standing.
    Answered(&'a PackageOutcome, Standing),
}

/// The outcome to keep for one package of an answer and where it stands,
/// given what was known `before`. A confirmed publication stays confirmed,
/// and only the registry's explicit refusal to a key's only upload says it
/// wasn't published.
fn standing_of(answer: PackageOutcome, before: Before<'_>) -> (PackageOutcome, Standing) {
    let refused = match &answer.status {
        PackageStatus::Published => return (answer, Standing::Published),
        PackageStatus::AlreadyPublished => return (answer, Standing::AlreadyPublished),
        PackageStatus::Refused { .. } => true,
        PackageStatus::Unconfirmed => false,
    };
    match before {
        Before::Answered(earlier, standing) if standing.confirmed() => (earlier.clone(), standing),
        Before::Nothing | Before::Answered(_, Standing::NotPublished) if refused => {
            (answer, Standing::NotPublished)
        }
        _ => (answer, Standing::Unconfirmed),
    }
}

// --- The review ------------------------------------------------------------------

/// One read of the release folder. Only the newest read's answer is heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReviewTicket(u64);

/// One send of a publication. Only the answer to the send the release
/// waits on is heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PublishTicket(u64);

/// Why the review couldn't be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReviewFailure {
    /// The service refused to check the folder.
    Refused(Refusal),
    /// No answer, or one that isn't the shape recorded.
    NoAnswer,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Read {
    Unread,
    Reading(ReviewTicket),
    Failed(ReviewFailure),
    Reviewed(ReleaseReview),
}

/// What the final review shows of the folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Review<'a> {
    /// The folder isn't checked yet.
    Reading,
    /// The check failed. Check again reads once more.
    Failed(&'a ReviewFailure),
    /// The service checked it: what a publication would upload.
    Ready(&'a ReleaseReview),
}

// --- The publication -------------------------------------------------------------

/// One publication of a reviewed release, under the key of the press that
/// asked for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishRequest {
    review: ReleaseReview,
    key: String,
}

impl PublishRequest {
    pub fn review(&self) -> &ReleaseReview {
        &self.review
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    /// The request as it goes out: the review's folder, publisher and
    /// digest, under this press's key.
    pub fn request(&self) -> crate::wire::projects::Request {
        self.review.publish(&self.key)
    }

    /// The request's parameters without its key: what makes two presses
    /// the same request.
    fn without_key(&self) -> Value {
        let mut params = self.request().params().clone();
        if let Some(members) = params.as_object_mut() {
            members.remove("request_key");
        }
        params
    }
}

/// Why Publish publicly sends nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// The folder isn't checked, so there is no digest to quote.
    NotReviewed,
    /// An earlier press is still waiting for its answer.
    Waiting,
    /// The review the press was drawn with isn't the one held now.
    Changed,
    /// Every package is published already.
    Done,
}

impl Problem {
    pub fn words(self) -> &'static str {
        match self {
            Problem::NotReviewed => "The release folder isn\u{2019}t checked yet.",
            Problem::Waiting => "The release is still being published.",
            Problem::Changed => "What was shown has changed since. Nothing was sent.",
            Problem::Done => "The release is already published.",
        }
    }
}

/// Where a publication stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Nothing is sent, or what was sent has settled and the person may
    /// press again.
    Ready,
    /// `request` went out under `ticket`, and its answer hasn't come.
    Sent {
        ticket: PublishTicket,
        request: Box<PublishRequest>,
    },
    /// The service answered, package by package. Each package keeps the
    /// last outcome an answer gave it, but a confirmed publication is never
    /// replaced by a later refusal; [`Release::outcome`] says where each
    /// stands.
    Published(Published),
    /// The service refused it before signing or uploading anything.
    Refused(Refusal),
    /// It proved never to have left the app.
    NotSent,
    /// Its answer was lost, so whether it was published isn't known.
    Unknown,
    /// An answer came that couldn't be read, so what was published isn't
    /// known either.
    Unreadable,
}

impl Stage {
    /// Whether the stage waits for an answer, so neither Publish publicly
    /// nor Back to the written folder's manifest acts.
    pub fn waiting(&self) -> bool {
        matches!(self, Stage::Sent { .. })
    }

    /// Whether every package is published, so only Close is left.
    pub fn done(&self) -> bool {
        matches!(self, Stage::Published(published) if !published.packages.is_empty() && published.packages.iter().all(|p| matches!(p.status, PackageStatus::Published | PackageStatus::AlreadyPublished)))
    }

    /// Whether the stage's words tell of something that went wrong.
    pub fn alert(&self) -> bool {
        matches!(
            self,
            Stage::Refused(_) | Stage::NotSent | Stage::Unknown | Stage::Unreadable
        )
    }

    /// What the review says under its rows at this stage, for the
    /// publication of `title` under `publisher` from `computer`. Nothing
    /// before a press, and nothing for a publication's answer, which shows
    /// a view of its own.
    pub fn words(
        &self,
        title: &str,
        publisher: &Publisher,
        computer: Option<&str>,
    ) -> Option<String> {
        let at = at(computer);
        Some(match self {
            Stage::Ready | Stage::Published(_) => return None,
            Stage::Sent { .. } => format!("Publishing {title}\u{2026}"),
            Stage::Refused(refusal) => refused(refusal, publisher, computer),
            Stage::NotSent => {
                format!("The publication didn\u{2019}t reach {at}. Nothing was published.")
            }
            Stage::Unknown => format!(
                "It isn\u{2019}t known whether {title} was published. Publish publicly again asks \
                 for the same release, and it can\u{2019}t be published twice."
            ),
            Stage::Unreadable => format!(
                "The answer from {at} couldn\u{2019}t be read. Publish publicly again asks for the \
                 same release, and it can\u{2019}t be published twice."
            ),
        })
    }
}

/// The final review of one prepared folder and where its one publication
/// stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    folder: ReleaseFolder,
    /// Prepare writes one persona. Its dependencies are references in its
    /// manifest, never more packages to publish alongside it.
    name: PackageName,
    version: ExactVersion,
    read: Read,
    stage: Stage,
    /// The publication whose outcome isn't settled: its answer was lost,
    /// unreadable or refused with a code the recordings don't show, or some
    /// packages aren't confirmed published. A press that would send exactly
    /// the same request sends it under the same key.
    unresolved: Option<Unresolved>,
    /// Where each package of the last answer with packages stands, in that
    /// answer's order. Empty before such an answer.
    standings: Vec<Standing>,
    /// The count of tickets handed out, so no two share a number.
    tickets: u64,
}

/// A publication whose outcome isn't settled, and the stage that tells
/// where it stands: [`Stage::Unknown`], [`Stage::Unreadable`], or the
/// packages an answer gave, some not confirmed published.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Unresolved {
    request: PublishRequest,
    stage: Stage,
}

impl Release {
    /// The final review of the folder `prepared` wrote, to publish under
    /// `publisher`, the verified publisher it was prepared for.
    pub fn new(prepared: &PreparedRelease, publisher: &Publisher) -> Self {
        Self {
            folder: ReleaseFolder::from_prepared(prepared, publisher),
            name: prepared.manifest().name.clone(),
            version: prepared.manifest().version.clone(),
            read: Read::Unread,
            stage: Stage::Ready,
            unresolved: None,
            standings: Vec::new(),
            tickets: 0,
        }
    }

    pub fn folder(&self) -> &ReleaseFolder {
        &self.folder
    }

    fn next_ticket(&mut self) -> u64 {
        self.tickets += 1;
        self.tickets
    }

    /// Starts the read of the folder: the first one, or Check again after
    /// a failed one. None while a read is out or once the review is read.
    pub fn issue_read(&mut self) -> Option<ReviewTicket> {
        if !matches!(self.read, Read::Unread | Read::Failed(_)) {
            return None;
        }
        let ticket = ReviewTicket(self.next_ticket());
        self.read = Read::Reading(ticket);
        Some(ticket)
    }

    /// The read `ticket` answered with `reply`. False when it isn't the
    /// read this release waits on, and nothing changed.
    pub fn read_landed(&mut self, ticket: ReviewTicket, reply: Reply<ReleaseReview>) -> bool {
        if self.read != Read::Reading(ticket)
            || matches!(&reply, Reply::Read(review) if review.folder() != &self.folder)
        {
            return false;
        }
        self.read = match reply {
            Reply::Read(review)
                if matches!(review.packages(), [package]
                    if package.kind == "persona" && package.name == self.name && package.version == self.version
                    && package.name.as_str().split_once('/').is_some_and(|(scope,_)|scope==self.folder.publisher().scope)) =>
            {
                Read::Reviewed(review)
            }
            Reply::Read(_) => Read::Failed(ReviewFailure::NoAnswer),
            Reply::Refused(refusal) => Read::Failed(ReviewFailure::Refused(refusal)),
            Reply::Unreadable(_) | Reply::NoAnswer(_) => Read::Failed(ReviewFailure::NoAnswer),
        };
        true
    }

    /// What the dialog shows of the folder.
    pub fn review(&self) -> Review<'_> {
        match &self.read {
            Read::Unread | Read::Reading(_) => Review::Reading,
            Read::Failed(failure) => Review::Failed(failure),
            Read::Reviewed(review) => Review::Ready(review),
        }
    }

    /// Whether Check again is offered: only after a failed read.
    pub fn may_check_again(&self) -> bool {
        matches!(self.read, Read::Failed(_))
    }

    pub fn stage(&self) -> &Stage {
        &self.stage
    }

    /// Holds `review` as the folder's review in place of the one read, so
    /// a test can show that a press of another release takes a fresh key.
    #[cfg(test)]
    pub(crate) fn reviewed_as(&mut self, review: ReleaseReview) {
        self.read = Read::Reviewed(review);
    }

    /// The publication a press of Publish publicly sends, quoting `drawn`,
    /// the release digest the review showed when the press was drawn,
    /// under `fresh` or, when it would send exactly the request whose
    /// outcome isn't settled, under that request's key.
    pub fn request(&self, drawn: &Sha256, fresh: &str) -> Result<PublishRequest, Problem> {
        if self.stage.waiting() {
            return Err(Problem::Waiting);
        }
        if self.stage.done() {
            return Err(Problem::Done);
        }
        let Read::Reviewed(review) = &self.read else {
            return Err(Problem::NotReviewed);
        };
        if review.digest() != drawn {
            return Err(Problem::Changed);
        }
        let request = PublishRequest {
            review: review.clone(),
            key: fresh.to_owned(),
        };
        Ok(match &self.unresolved {
            Some(earlier) if earlier.request.without_key() == request.without_key() => {
                earlier.request.clone()
            }
            _ => request,
        })
    }

    /// `request` went out: the release waits for its answer.
    pub fn sent(&mut self, request: PublishRequest) -> PublishTicket {
        let ticket = PublishTicket(self.next_ticket());
        self.stage = Stage::Sent {
            ticket,
            request: Box::new(request),
        };
        ticket
    }

    /// The request sent under `ticket`, when it is the send this release
    /// waits on.
    fn waited(&self, ticket: PublishTicket) -> Option<PublishRequest> {
        match &self.stage {
            Stage::Sent {
                ticket: waited,
                request,
            } if *waited == ticket => Some(request.as_ref().clone()),
            _ => None,
        }
    }

    /// The send `ticket` proved never to have left the app. False when it
    /// isn't the send this release waits on, and nothing changed.
    pub fn never_left(&mut self, ticket: PublishTicket) -> bool {
        if self.waited(ticket).is_none() {
            return false;
        }
        // An earlier unsettled publication is still where things stand: this
        // press proves nothing about it.
        self.stage = match &self.unresolved {
            Some(earlier) => earlier.stage.clone(),
            None => Stage::NotSent,
        };
        true
    }

    /// The send `ticket` was answered with `reply`. False when it isn't
    /// the send this release waits on, and nothing changed.
    pub fn answered(&mut self, ticket: PublishTicket, reply: Reply<Published>) -> bool {
        let Some(request) = self.waited(ticket) else {
            return false;
        };
        let unsettled = |request, stage: Stage| {
            let held = Unresolved {
                request,
                stage: stage.clone(),
            };
            (stage, Some(held))
        };
        let (stage, unresolved) = match (reply, self.unresolved.take()) {
            (Reply::Read(answer), earlier) => {
                let published = self.record(answer, earlier.as_ref().map(|held| &held.stage));
                if self.standings.iter().all(|standing| standing.confirmed()) {
                    (Stage::Published(published), None)
                } else {
                    // The service resumes a publication some of whose
                    // packages it didn't publish when the same key is asked
                    // again.
                    unsettled(request, Stage::Published(published))
                }
            }
            // A later press that gave no package's outcome settles nothing
            // of the earlier one, which the service may have published. One
            // that may have reached the registry leaves no earlier refusal
            // standing, since it may have uploaded what was refused; one
            // that never left, or was refused before anything was uploaded,
            // leaves the earlier answer as it was. A lost or unreadable
            // answer to a press whose earlier answer gave no packages says
            // so; any other failure leaves the earlier words.
            (reply, Some(earlier)) => {
                let uploaded_nothing = matches!(&reply, Reply::NoAnswer(error)
                    if !crate::wire::maybe_sent(error))
                    || matches!(&reply, Reply::Refused(refusal)
                        if !matches!(refusal, Refusal::Other(_)));
                let stage = match (&earlier.stage, &reply) {
                    (Stage::Published(_), _) => {
                        if !uploaded_nothing {
                            self.unconfirm_refusals();
                        }
                        earlier.stage.clone()
                    }
                    (_, Reply::NoAnswer(error)) if crate::wire::maybe_sent(error) => Stage::Unknown,
                    (_, Reply::Unreadable(_)) => Stage::Unreadable,
                    _ => earlier.stage.clone(),
                };
                unsettled(earlier.request, stage)
            }
            // A code the recordings don't show proves nothing, so whether it
            // was published isn't known.
            (Reply::Refused(Refusal::Other(_)), None) => unsettled(request, Stage::Unknown),
            // A refusal the recordings show comes before anything is signed
            // or uploaded, so it settles the publication as not made.
            (Reply::Refused(refusal), None) => (Stage::Refused(refusal), None),
            (Reply::NoAnswer(error), None) if !crate::wire::maybe_sent(&error) => {
                (Stage::NotSent, None)
            }
            (Reply::NoAnswer(_), None) => unsettled(request, Stage::Unknown),
            (Reply::Unreadable(_), None) => unsettled(request, Stage::Unreadable),
        };
        self.stage = stage;
        self.unresolved = unresolved;
        true
    }

    /// Records `answer`, the packages' outcomes of a press under a key whose
    /// earlier press, when there was one, stood at `earlier`: where each
    /// package stands now, and the outcome kept for it, which is the
    /// earlier one when an earlier answer confirmed it published.
    fn record(&mut self, answer: Published, earlier: Option<&Stage>) -> Published {
        let mut standings = Vec::with_capacity(answer.packages.len());
        let known = &self.standings;
        let packages = answer
            .packages
            .into_iter()
            .map(|package| {
                let before = match earlier {
                    None => Before::Nothing,
                    Some(Stage::Published(earlier)) => earlier
                        .packages
                        .iter()
                        .zip(known)
                        .find(|(one, _)| one.name == package.name && one.version == package.version)
                        .map_or(Before::Unknown, |(one, standing)| {
                            Before::Answered(one, *standing)
                        }),
                    Some(_) => Before::Unknown,
                };
                let (kept, standing) = standing_of(package, before);
                standings.push(standing);
                kept
            })
            .collect();
        self.standings = standings;
        Published { packages }
    }

    /// A later press may have uploaded every package an earlier answer
    /// refused, so none of those refusals says it wasn't published any
    /// more.
    fn unconfirm_refusals(&mut self) {
        for standing in &mut self.standings {
            if *standing == Standing::NotPublished {
                *standing = Standing::Unconfirmed;
            }
        }
    }

    /// Where each package of the last answer with packages stands, in that
    /// answer's order.
    pub fn standings(&self) -> &[Standing] {
        &self.standings
    }

    /// The headline over the publication's answer and the words for each
    /// of its packages, for the publication of `title`. None before an
    /// answer gave the packages' outcomes.
    pub fn outcome(&self, title: &str) -> Option<(String, Vec<String>)> {
        let Stage::Published(published) = &self.stage else {
            return None;
        };
        let lines = published
            .packages
            .iter()
            .zip(&self.standings)
            .map(|(outcome, standing)| outcome_words(outcome, *standing))
            .collect();
        Some((published_headline(title, &self.standings), lines))
    }

    /// Whether a publication may have reached the Catalog: one is waiting
    /// for its answer, was answered with packages, or its outcome isn't
    /// settled. False before any press, and after a first press the
    /// recordings show was refused or that never left.
    pub fn may_be_published(&self) -> bool {
        self.unresolved.is_some()
            || !matches!(
                self.stage,
                Stage::Ready | Stage::Refused(_) | Stage::NotSent
            )
    }
}

/// What the written folder's manifest says under its rows of `title`'s
/// publication from `computer`, and whether it tells of something that
/// went wrong. That nothing is published yet only while no publication of
/// `release` may have reached the Catalog; otherwise where the publication
/// stands, or the headline of its answer.
pub fn manifest_note(
    release: Option<&Release>,
    title: &str,
    computer: Option<&str>,
) -> (String, bool) {
    let Some(release) = release.filter(|release| release.may_be_published()) else {
        return (
            crate::panes::persona_publish::prepare::PREPARED_NOTE.to_owned(),
            false,
        );
    };
    let unknown = Stage::Unknown;
    let stage = match &release.stage {
        Stage::Published(_) => return (published_headline(title, &release.standings), false),
        // Words that say nothing was published never stand for a
        // publication that may have been made.
        Stage::Ready | Stage::Refused(_) | Stage::NotSent => &unknown,
        stage => stage,
    };
    let words = stage
        .words(title, release.folder.publisher(), computer)
        .unwrap_or_default();
    (words, stage.alert())
}

// --- The input gate ------------------------------------------------------------------

/// The operation a press of Publish publicly that sends `request` to
/// `computer` authorises at the input gate: the publication of exactly that
/// folder, under that publisher, at that digest, with every member the
/// request sends but its key.
pub fn operation(computer: &ComputerId, request: &PublishRequest) -> Operation {
    let built = request.request();
    Operation {
        kind: built.op().name(),
        target: format!(
            "{}:{}",
            computer.as_str(),
            request.review.folder().release_dir()
        ),
        choice: request.without_key().to_string(),
    }
}

// --- Review files ------------------------------------------------------------------

/// One row of Review files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub label: &'static str,
    pub value: String,
}

/// The files the folder holds, from the manifest `prepared` gave: its
/// `ck.json` and each file the manifest names, with its size.
pub fn files_words(prepared: &PreparedRelease) -> String {
    let mut files = vec!["ck.json".to_owned()];
    files.extend(prepared.manifest().files.iter().map(|file| {
        let size = match file.bytes {
            1 => "1 byte".to_owned(),
            n => format!("{n} bytes"),
        };
        format!("{} ({size})", file.path)
    }));
    files.join(", ")
}

/// Every row of Review files: the folder's files, each package the review
/// names at its version with its archive's digest, the digest of the whole
/// release that a publication quotes, and the folder.
pub fn file_lines(prepared: &PreparedRelease, review: &ReleaseReview) -> Vec<Line> {
    let line = |label, value: String| Line { label, value };
    let mut lines = vec![line(FILES, files_words(prepared))];
    for package in review.packages() {
        lines.push(line(
            crate::panes::persona_publish::prepare::PACKAGE,
            format!("{} {}", package.name.as_str(), package.version.as_str()),
        ));
        lines.push(line(
            PACKAGE_DIGEST,
            package.archive_sha256.as_str().to_owned(),
        ));
    }
    lines.push(line(RELEASE_DIGEST, review.digest().as_str().to_owned()));
    lines.push(line(FOLDER, review.folder().release_dir().to_owned()));
    lines
}
