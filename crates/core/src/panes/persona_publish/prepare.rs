//! Preparing a release of one kept version of a private persona for the
//! Catalog, as rules that hold without a window.
//!
//! - The publisher is chosen, never typed, from the Catalog service's list
//!   of verified publishers (`catalog.publishable_scopes`). One verified
//!   name is shown as it is; several are offered to pick from; none shows
//!   how to set one up; and a read that failed is told apart from finding
//!   none. Check again after a failure only reads the list again.
//! - Prepare preview sends one `persona.publish_prepare` for the kept
//!   version at its exact digest, under the chosen publisher, at the
//!   version the person typed or, when they typed none, the one the service
//!   picks. The app never works out a digest or a version itself.
//! - Nothing is sent again by itself. When the answer is lost, no read can
//!   tell whether the folder was written, so the dialog says so, and only
//!   a new press of Prepare preview asks again. That press reuses the lost
//!   request's key when it would send exactly the same request, so the
//!   service answers with the folder it may already have written rather
//!   than writing another; any change takes a fresh key.
//! - The service's answer that nothing changed since the last release is
//!   an outcome of its own, never a failure.
//! - The form stands only until the preparation is sent: while it waits
//!   for its answer, and once a folder is written or found unchanged, no
//!   publisher is picked and no preparation is sent. The written folder
//!   stays tied to the verified publisher its request was sent under,
//!   whatever was picked later.

use serde_json::Value;

use crate::gate::Operation;
use crate::panes::persona_authoring::ComputerId;
use crate::panes::persona_editor::NONE;
use crate::panes::persona_editor::draft::builds_on_words;
use crate::phrases::{and_list, capitalized};
use crate::wire::persona_authoring::private::RequestKey;
use crate::wire::persona_authoring::publish::{
    ChangeProblem, Notes, PrepareFailure, PrepareRefusal, PrepareRelease, Prepared, PreparedRelease,
};
use crate::wire::persona_authoring::{Digest, ExactVersion, Slug};
use crate::wire::projects::publishers::{Publisher, Publishers};

// --- Words -----------------------------------------------------------------------

/// The labels of the preparation's rows.
pub const PUBLISHER: &str = "Publisher";
pub const PACKAGE: &str = "Package";
pub const VERSION: &str = "Version";
pub const LICENSE: &str = "License";
pub const SOURCE: &str = "Source";
pub const CHANGES: &str = "What changed?";
pub const CHANGES_HINT: &str =
    "One change per line. Use plain text, up to 10 lines of 200 characters each.";
/// The press that sends the preparation.
pub const PREPARE_PREVIEW: &str = "Prepare preview";
/// What the empty Version field shows: with no version typed, the service
/// picks the next one.
pub const NEXT_VERSION: &str = "Next version";
/// Under a failed read of the publishers.
pub const FAILED_ADVICE: &str =
    "Catalog didn\u{2019}t answer. Try checking again before publishing.";
/// Under a release that nothing changed since.
pub const UNCHANGED_ADVICE: &str =
    "Its last release stays as it is, so there is nothing new to publish.";
/// Under the manifest of a prepared release.
pub const PREPARED_NOTE: &str = "Nothing is published yet.";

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

/// Beside the one verified publisher's name: "Verified on Studio".
pub fn verified_on(computer: Option<&str>) -> String {
    format!("Verified on {}", at(computer))
}

/// The note under the preparation's fields.
pub fn prepare_note(computer: Option<&str>) -> String {
    format!(
        "Prepare preview creates a release folder on {}. It does not publish anything.",
        at(computer)
    )
}

/// While the list of verified publishers is being read.
pub fn checking(computer: Option<&str>) -> String {
    format!("Checking publishers on {}\u{2026}", at(computer))
}

/// When the computer has no verified publisher.
pub fn none_headline(computer: Option<&str>) -> String {
    format!("No publisher is set up on {}.", at(computer))
}

/// How to set a publisher up.
pub fn none_advice(computer: Option<&str>) -> String {
    format!(
        "Claim a publisher name and set up its signing key on {}.",
        at(computer)
    )
}

/// When the list of verified publishers couldn't be read.
pub fn failed_headline(computer: Option<&str>) -> String {
    format!("Couldn\u{2019}t check publishers on {}.", at(computer))
}

/// Saving privately never needs a publisher.
pub fn still_private(title: &str) -> String {
    format!("You can still save and use {title} privately.")
}

/// The package name shown for the private persona of slug `slug`: its own
/// name without the `local:` that marks it private (`persona-reviewer`).
/// The service names the release this way under the chosen publisher's
/// scope; the app only shows it and never sends it.
pub fn package_shown(slug: &Slug) -> String {
    slug.package_name()
}

/// Over a release that nothing changed since.
pub fn unchanged_headline(title: &str) -> String {
    format!("Nothing changed in {title} since its last release.")
}

/// Why a press sends nothing once the connection to the computer the
/// dialog opened over was replaced: what it showed may no longer hold.
pub fn reconnected(computer: Option<&str>) -> String {
    format!(
        "The connection to {} changed since this opened. Close it and open it again.",
        at(computer)
    )
}

/// Over the manifest of a prepared release.
pub fn prepared_headline(computer: Option<&str>) -> String {
    format!("The release folder is ready on {}.", at(computer))
}

// --- The publishers -----------------------------------------------------------------

/// One read of the verified publishers. Only the newest read's answer is
/// heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadTicket(u64);

/// One send of a preparation. Only the answer to the send the preparation
/// waits on is heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SendTicket(u64);

/// Where the read of the verified publishers stands.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Read {
    Unread,
    Reading(ReadTicket),
    Failed,
    Verified(Vec<Publisher>),
}

/// What the dialog shows of the publishers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice<'a> {
    /// The list isn't read yet.
    Reading,
    /// The read failed: no answer, an answer that isn't the shape
    /// recorded, or the service saying it can't tell now. Check again reads
    /// once more.
    Failed,
    /// The service verified no publisher on this computer.
    None,
    /// One verified publisher, shown as it is.
    One(&'a Publisher),
    /// Several, to pick from, and the one picked.
    Several {
        publishers: &'a [Publisher],
        picked: &'a Publisher,
    },
}

// --- The preparation ------------------------------------------------------------------

/// What the person typed for the release.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Form {
    /// Empty to let the service pick the next version.
    pub version: String,
    pub license: String,
    pub source: String,
    pub changes: String,
}

/// Why Prepare preview sends nothing as the form stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// No verified publisher is picked.
    NoPublisher,
    /// An earlier press is still waiting for its answer.
    Waiting,
    /// The version typed isn't one exact version.
    Version,
    License,
    Source,
    Changes(ChangeProblem),
    /// The preparation was answered with a written folder or with nothing
    /// changed, so the form it was sent from no longer stands.
    Settled,
}

impl Problem {
    pub fn words(self) -> &'static str {
        match self {
            Problem::NoPublisher => "Choose a publisher first.",
            Problem::Waiting => "The release is still being prepared.",
            Problem::Version => {
                "Write the version as three numbers, such as 1.0.0, or leave it empty for the \
                 next one."
            }
            Problem::License => "Give the license the release is shared under, such as MIT.",
            Problem::Source => "Give the web address where the persona\u{2019}s source is kept.",
            Problem::Changes(ChangeProblem::Missing) => "Describe what changed in this version.",
            Problem::Changes(ChangeProblem::TooMany) => "Give at most 10 changes.",
            Problem::Changes(ChangeProblem::Entry(_)) => {
                "Use 1 to 200 characters on each line. Remove blank lines."
            }
            Problem::Changes(ChangeProblem::NotPlain(_)) => {
                "Use plain text without links, images or tags."
            }
            Problem::Settled => "What was shown has changed since. Nothing was sent.",
        }
    }
}

/// Where a preparation stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Nothing is sent, or what was sent has settled and the person may
    /// press again.
    Ready,
    /// `request` went out under `ticket`, and its answer hasn't come.
    Sent {
        ticket: SendTicket,
        request: PrepareRelease,
    },
    /// The folder is written; the dialog shows its manifest.
    Prepared(Box<PreparedRelease>),
    /// Nothing changed since the persona's last release, so no folder was
    /// written. Not a failure.
    Unchanged,
    /// The service refused it.
    Refused(PrepareRefusal),
    /// It proved never to have left the app.
    NotSent,
    /// Its answer was lost, so whether the folder was written isn't known.
    Unknown,
    /// An answer came that couldn't be read, so what was written isn't
    /// known either.
    Unreadable,
}

impl Stage {
    /// Whether the stage waits for an answer, so Prepare preview doesn't
    /// act.
    pub fn waiting(&self) -> bool {
        matches!(self, Stage::Sent { .. })
    }

    /// Whether the stage's words tell of something that went wrong.
    pub fn alert(&self) -> bool {
        matches!(
            self,
            Stage::Refused(_) | Stage::NotSent | Stage::Unknown | Stage::Unreadable
        )
    }

    /// What the dialog says under the form at this stage, for the
    /// preparation of `title` on `computer`. Nothing when the form stands
    /// alone, and nothing for the stages that show a view of their own.
    pub fn words(&self, title: &str, computer: Option<&str>) -> Option<String> {
        let at = at(computer);
        Some(match self {
            Stage::Ready | Stage::Prepared(_) | Stage::Unchanged => return None,
            Stage::Sent { .. } => format!("Preparing the release of {title}\u{2026}"),
            Stage::Refused(refusal) => refused(refusal, title, computer),
            Stage::NotSent => format!("The preparation didn\u{2019}t reach {at}. Nothing changed."),
            Stage::Unknown => format!(
                "It isn\u{2019}t known whether the release was prepared on {at}. Prepare \
                 preview again asks for the same release. Nothing is published."
            ),
            Stage::Unreadable => format!(
                "The answer from {at} couldn\u{2019}t be read. Prepare preview again asks for \
                 the same release. Nothing is published."
            ),
        })
    }
}

/// What the refusal of a preparation of `title` says, in plain words.
pub fn refused(refusal: &PrepareRefusal, title: &str, computer: Option<&str>) -> String {
    let at = at(computer);
    match refusal {
        PrepareRefusal::Changes(issue) => change_message(*issue),
        PrepareRefusal::LocalSkills { skills } => {
            let words = "This persona uses skills from folders on this computer. Take them out to publish it.";
            if skills.is_empty() {
                words.into()
            } else {
                format!("{words} {}.", and_list(skills))
            }
        }
        PrepareRefusal::Invalid { field } if field == "version" => {
            Problem::Version.words().to_owned()
        }
        PrepareRefusal::Invalid { field } if field == "license" => {
            "That license can\u{2019}t be used. Give another, such as MIT.".into()
        }
        PrepareRefusal::Invalid { field } if field == "source" => {
            "That source can\u{2019}t be used. Give the web address where it is kept.".into()
        }
        PrepareRefusal::Invalid { .. } => {
            format!("Part of {title} can\u{2019}t be released as it is.")
        }
        PrepareRefusal::BuiltinBase => format!(
            "{title} builds on a persona built into Alfonso, which can\u{2019}t be released. \
             Build it on a Catalog persona first."
        ),
        PrepareRefusal::VersionExists { version, .. } => {
            format!("{title} {version} is already released. Choose another version.")
        }
        PrepareRefusal::InProgress { .. } => {
            format!("Another release of {title} is being prepared. Try again once it has finished.")
        }
        PrepareRefusal::WriteFailed => {
            format!("The release folder couldn\u{2019}t be written on {at}.")
        }
        PrepareRefusal::DependencyMissing { package, .. } => {
            format!("{package} isn\u{2019}t installed on {at}.")
        }
        PrepareRefusal::PrivateMissing { .. } => format!("{title} is no longer kept on {at}."),
        PrepareRefusal::RequestKeyConflict
        | PrepareRefusal::CallerNotAdmitted
        | PrepareRefusal::Malformed { .. }
        | PrepareRefusal::Other { .. } => format!("The preparation was refused by {at}."),
    }
}

/// One preparation: the publishers read for it, the one picked, and where
/// its one write stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preparation {
    read: Read,
    /// The picked publisher's scope, kept across a fresh read while the
    /// list still verifies it.
    picked: Option<String>,
    stage: Stage,
    /// The request whose answer was lost or unreadable: a press that would
    /// send exactly the same request sends it under the same key.
    unresolved: Option<PrepareRelease>,
    /// The verified publisher the last request went out under. A written
    /// folder is reviewed and published under this one, never under a name
    /// picked after it was sent.
    sent_under: Option<Publisher>,
    /// The count of tickets handed out, so no two share a number.
    tickets: u64,
}

impl Default for Preparation {
    fn default() -> Self {
        Self::new()
    }
}

impl Preparation {
    pub fn new() -> Self {
        Self {
            read: Read::Unread,
            picked: None,
            stage: Stage::Ready,
            unresolved: None,
            sent_under: None,
            tickets: 0,
        }
    }

    fn next_ticket(&mut self) -> u64 {
        self.tickets += 1;
        self.tickets
    }

    /// Starts a read of the verified publishers: the first one, or Check
    /// again after a failed one. None while a read is out or once the list
    /// is read.
    pub fn issue_read(&mut self) -> Option<ReadTicket> {
        if !matches!(self.read, Read::Unread | Read::Failed) {
            return None;
        }
        let ticket = ReadTicket(self.next_ticket());
        self.read = Read::Reading(ticket);
        Some(ticket)
    }

    /// The read `ticket` answered with `read`, or with an error when no
    /// usable answer came. False when it isn't the read this preparation
    /// waits on, and nothing changed.
    pub fn read_landed(&mut self, ticket: ReadTicket, read: Result<Publishers, ()>) -> bool {
        if self.read != Read::Reading(ticket) {
            return false;
        }
        self.read = match read {
            Ok(Publishers::Ready(publishers)) => {
                let kept = self
                    .picked
                    .as_ref()
                    .is_some_and(|scope| publishers.iter().any(|p| &p.scope == scope));
                if !kept {
                    self.picked = publishers.first().map(|p| p.scope.clone());
                }
                Read::Verified(publishers)
            }
            Ok(Publishers::Unavailable { .. }) | Err(()) => Read::Failed,
        };
        true
    }

    /// What the dialog shows of the publishers.
    pub fn choice(&self) -> Choice<'_> {
        match &self.read {
            Read::Unread | Read::Reading(_) => Choice::Reading,
            Read::Failed => Choice::Failed,
            Read::Verified(publishers) => match (publishers.as_slice(), self.publisher()) {
                ([], _) | (_, None) => Choice::None,
                ([one], _) => Choice::One(one),
                (publishers, Some(picked)) => Choice::Several { publishers, picked },
            },
        }
    }

    /// Whether Check again is offered: only after a failed read.
    pub fn may_check_again(&self) -> bool {
        self.read == Read::Failed
    }

    /// The picked publisher, always one of the verified list.
    pub fn publisher(&self) -> Option<&Publisher> {
        let Read::Verified(publishers) = &self.read else {
            return None;
        };
        let scope = self.picked.as_ref()?;
        publishers.iter().find(|p| &p.scope == scope)
    }

    /// Whether the form still stands: nothing waits for an answer, and no
    /// answer wrote a folder or found nothing changed. Only then is a
    /// publisher picked or a preparation sent.
    pub fn editable(&self) -> bool {
        !matches!(
            self.stage,
            Stage::Sent { .. } | Stage::Prepared(_) | Stage::Unchanged
        )
    }

    /// Picks the verified publisher of `scope`. False, and nothing changes,
    /// when the list doesn't verify it or the form no longer stands: a
    /// press waits for its answer, or the folder is written.
    pub fn pick(&mut self, scope: &str) -> bool {
        let Read::Verified(publishers) = &self.read else {
            return false;
        };
        if !self.editable() || !publishers.iter().any(|p| p.scope == scope) {
            return false;
        }
        self.picked = Some(scope.to_owned());
        true
    }

    pub fn stage(&self) -> &Stage {
        &self.stage
    }

    /// The written folder and the verified publisher its request went out
    /// under: what the final review checks and publishes. None until a
    /// folder is written.
    pub fn prepared(&self) -> Option<(&PreparedRelease, &Publisher)> {
        match (&self.stage, &self.sent_under) {
            (Stage::Prepared(written), Some(publisher)) => Some((&**written, publisher)),
            _ => None,
        }
    }

    /// The verified publisher `request` names.
    fn publisher_of(&self, request: &PrepareRelease) -> Option<Publisher> {
        let Read::Verified(publishers) = &self.read else {
            return None;
        };
        let params = request.params();
        let scope = params["scope"].as_str()?;
        publishers
            .iter()
            .find(|p| p.scope.strip_prefix('@') == Some(scope))
            .cloned()
    }

    /// The request a press of Prepare preview sends for the kept version
    /// `digest`, from `form`, under `fresh` or, when it would send exactly
    /// the request whose answer was lost, under that request's key.
    pub fn request(
        &self,
        digest: &Digest,
        form: &Form,
        fresh: RequestKey,
    ) -> Result<PrepareRelease, Problem> {
        if self.stage.waiting() {
            return Err(Problem::Waiting);
        }
        if !self.editable() {
            return Err(Problem::Settled);
        }
        let publisher = self.publisher().ok_or(Problem::NoPublisher)?;
        let version = match form.version.trim() {
            "" => None,
            typed => Some(ExactVersion::parse(typed).ok_or(Problem::Version)?),
        };
        let license = form.license.trim();
        if license.is_empty() {
            return Err(Problem::License);
        }
        let source = form.source.trim();
        if source.is_empty() {
            return Err(Problem::Source);
        }
        let notes = Notes::from_lines(&form.changes).map_err(Problem::Changes)?;
        let request = PrepareRelease::new(
            digest.clone(),
            publisher,
            version,
            license.to_owned(),
            source.to_owned(),
            fresh,
        )
        .ok_or(Problem::NoPublisher)?
        .with_changes(notes);
        Ok(match &self.unresolved {
            Some(lost) if same_release(lost, &request) => lost.clone(),
            _ => request,
        })
    }

    /// `request` went out: the preparation waits for its answer, and a
    /// folder it writes belongs to the publisher the request names.
    pub fn sent(&mut self, request: PrepareRelease) -> SendTicket {
        let ticket = SendTicket(self.next_ticket());
        self.sent_under = self.publisher_of(&request);
        self.stage = Stage::Sent { ticket, request };
        ticket
    }

    /// The send `ticket` was answered with `outcome`. False when it isn't
    /// the send this preparation waits on, and nothing changed.
    pub fn answered(
        &mut self,
        ticket: SendTicket,
        outcome: Result<Prepared, PrepareFailure>,
    ) -> bool {
        let Stage::Sent {
            ticket: waited,
            request,
        } = &self.stage
        else {
            return false;
        };
        if *waited != ticket {
            return false;
        }
        let request = request.clone();
        let (stage, unresolved) = match outcome {
            Ok(Prepared::Release(release)) => (Stage::Prepared(release), None),
            Ok(Prepared::Unchanged) => (Stage::Unchanged, None),
            Err(PrepareFailure::Refused(refusal)) => (Stage::Refused(refusal), None),
            Err(PrepareFailure::Unanswered { maybe_sent: false }) => {
                // It never left, so an earlier lost request is still the one
                // whose outcome isn't known.
                (Stage::NotSent, self.unresolved.take())
            }
            Err(PrepareFailure::Unanswered { maybe_sent: true }) => (Stage::Unknown, Some(request)),
            Err(PrepareFailure::Malformed) => (Stage::Unreadable, Some(request)),
        };
        self.stage = stage;
        self.unresolved = unresolved;
        true
    }
}

fn change_message(issue: ChangeProblem) -> String {
    let words = Problem::Changes(issue).words();
    match issue {
        ChangeProblem::Entry(index) | ChangeProblem::NotPlain(index) => {
            format!("Line {}: {words}", index + 1)
        }
        _ => words.into(),
    }
}

impl Problem {
    pub fn message(self) -> String {
        match self {
            Self::Changes(issue) => change_message(issue),
            other => other.words().into(),
        }
    }
}

/// Whether two requests would send the same bytes but for their keys.
fn same_release(a: &PrepareRelease, b: &PrepareRelease) -> bool {
    without_key(a.params()) == without_key(b.params())
}

fn without_key(mut params: Value) -> Value {
    if let Some(members) = params.as_object_mut() {
        members.remove("request_key");
    }
    params
}

// --- The input gate ------------------------------------------------------------------

/// The operation a press of Prepare preview that sends `request` to
/// `computer` authorises at the input gate: the preparation of exactly
/// that kept version, with every detail the request sends but its key.
pub fn operation(computer: &ComputerId, request: &PrepareRelease) -> Operation {
    Operation {
        kind: request.op().name(),
        target: format!("{}:{}", computer.as_str(), request.digest().as_str()),
        choice: without_key(request.params()).to_string(),
    }
}

// --- The prepared release's manifest -------------------------------------------------

/// One row of the prepared release's manifest as the dialog shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub label: &'static str,
    pub value: String,
}

/// Every member of the manifest `release` was written with, in plain
/// rows, and the folder it was written to: what the person reads before
/// the Catalog's final review of the folder.
pub fn manifest_lines(release: &PreparedRelease) -> Vec<Line> {
    let manifest = release.manifest();
    let line = |label, value: String| Line { label, value };
    let mut lines = vec![
        line(PACKAGE, manifest.name.as_str().to_owned()),
        line(VERSION, manifest.version.as_str().to_owned()),
        line("Title", manifest.title.clone()),
        line("Summary", manifest.summary.clone()),
        line(LICENSE, manifest.license.clone()),
        line(SOURCE, manifest.source.clone()),
    ];
    if let Some(notes) = release.changes() {
        lines.push(line(CHANGES, notes.lines().join("\n")));
    }
    if let Some(original) = &manifest.forked_from {
        lines.push(line(
            "Copied from",
            format!("{} {}", original.name.as_str(), original.version.as_str()),
        ));
    }
    let body = &manifest.body;
    lines.push(line(
        "Builds on",
        builds_on_words(Some(body.extends.as_ref())),
    ));
    lines.push(line(
        "Includes",
        includes(
            body.capabilities.len(),
            body.skills.len(),
            body.flows.len(),
            body.options.len(),
        ),
    ));
    let mut needs: Vec<String> = manifest
        .requires
        .packages
        .0
        .iter()
        .map(|(name, requirement)| format!("{} {requirement}", name.as_str()))
        .collect();
    // Every recording lists no capability, so their shape isn't known: each
    // is shown as the service wrote it.
    needs.extend(manifest.requires.capabilities.iter().map(Value::to_string));
    lines.push(line(
        "Needs",
        if needs.is_empty() {
            NONE.to_owned()
        } else {
            needs.join(", ")
        },
    ));
    let mut files = vec!["ck.json".to_owned()];
    files.extend(
        manifest
            .files
            .iter()
            .map(|file| format!("{} ({})", file.path, bytes(file.bytes))),
    );
    lines.push(line("Files", files.join(", ")));
    lines.push(line("Folder", release.path().to_owned()));
    lines
}

/// "2 tool groups, 1 skill, no flows and 1 option".
fn includes(tools: usize, skills: usize, flows: usize, options: usize) -> String {
    let count = |n: usize, one: &str, many: &str| match n {
        0 => format!("no {many}"),
        1 => format!("1 {one}"),
        n => format!("{n} {many}"),
    };
    let parts = [
        count(tools, "tool group", "tool groups"),
        count(skills, "skill", "skills"),
        count(flows, "automation", "automations"),
        count(options, "option", "options"),
    ];
    capitalized(&and_list(&parts))
}

/// A file's size as the manifest gives it, in bytes.
fn bytes(n: u64) -> String {
    match n {
        1 => "1 byte".into(),
        n => format!("{n} bytes"),
    }
}
