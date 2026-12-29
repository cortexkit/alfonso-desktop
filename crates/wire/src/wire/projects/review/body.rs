//! A review as the service sends it: in the answer to a prepare or a read,
//! and inside the refusal that says the review changed.
//!
//! The recordings are the service's recorded exchanges in
//! `fixtures/catalog-review-v2/`. Each member they show is kept, and kept
//! typed. A member the service leaves out on some reviews is optional here
//! with its reason; every other member is required, so a review missing one
//! is malformed, never read with a stand-in. Every object of the review is
//! read strictly: a member the recordings don't show could be a new decision
//! the person would never see, so a review with one is malformed rather than
//! read without it. The one exception is a module's fact of a kind no
//! recording shows yet, which is kept whole as [`FactBody::Unrecognized`];
//! unrecognized uses, a plugin's unrecognized access changes and the parts
//! of a flow whose shape no recording shows (its extra rows and access
//! changes) are kept whole as [`Unrecorded`].
//! Either way the review rules can hold approval on them
//! instead of guessing what they mean.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer};
use serde_json::Value;

use super::super::catalog_uses::{Detach, UserKind};
use super::super::decode;
use super::super::kinds::{ApprovalHere, supplied};
use super::choices::{Need, Picks};
use super::connector::ConnectorFact;
use super::incomplete::Incomplete;
use super::{Failure, ReviewDigest, ReviewId, SourceRef};
use crate::wire::persona_authoring::GithubSkill;

/// What a review shows, read from the service's reply.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Review {
    /// Always `review`: a reply in any other state isn't a review.
    state: InReview,
    pub review_id: ReviewId,
    pub review_digest: ReviewDigest,
    pub change: ReviewedChange,
    /// Whether every module that uses the packages answered for them.
    pub complete: bool,
    /// What kept the review from being complete, in the service's order
    /// (by package, version, then module). Only an incomplete review names
    /// any; a complete one, or one from a service that doesn't say, leaves
    /// the member out.
    #[serde(default, deserialize_with = "super::incomplete::member")]
    pub incomplete: Vec<Incomplete>,
    expires_at_ms: ServiceExpiry,
    pub subject: Subject,
    pub packages: Vec<Package>,
    pub sections: Vec<Section>,
    /// The scripts the facts name, each with the package and version it
    /// belongs to.
    pub sources: Vec<Source>,
    /// Only an update review names the archives it moves each package
    /// between; a review that adds a package leaves the member out.
    #[serde(default)]
    pub update: Option<Update>,
    /// Only a review Agent Coordination prepared for a hiring proposal
    /// names the Alfonso that asked. Such a review can be read here but is
    /// approved on the proposal, never applied as an install.
    #[serde(default)]
    pub requested_by: Option<RequestedBy>,
    /// The services its packages need connected. Left out when none does.
    #[serde(default)]
    pub needs: Vec<Need>,
    /// The lists the person picks from before approving. Left out when the
    /// packages offer none.
    #[serde(default)]
    pub picks: Option<Picks>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum InReview {
    Review,
}

/// When the service will stop accepting a review or one of its reads, in
/// its own milliseconds. Every review and every range of a script carries
/// it, so it must be there, as a whole number; but it is not kept. The
/// service decides when a review has expired and says so by refusing with
/// `review_expired`; the app never compares this with its own clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ServiceExpiry;

impl<'de> Deserialize<'de> for ServiceExpiry {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        u64::deserialize(deserializer).map(|_| Self)
    }
}

/// The change a review was prepared for, as the service repeats it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "RawChange")]
pub enum ReviewedChange {
    Add {
        name: String,
        /// A hiring proposal's review names no version for the package it
        /// adds (its package rows carry the version); every review this app
        /// prepares names one.
        version: Option<String>,
    },
    Update {
        name: String,
        version: String,
    },
    /// Several packages updated by one approval, all of them or none, in
    /// the order the request named them.
    Updates(Vec<PackageRef>),
    /// Approves an already selected release on the answering computer only.
    ApproveHere {
        name: String,
        version: String,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum RawChange {
    Add {
        name: String,
        /// The member is required, and may be null.
        #[serde(deserialize_with = "nullable")]
        version: Option<String>,
    },
    Update(RawUpdate),
    ApproveHere {
        name: String,
        version: String,
    },
}

/// The service repeats the form the request had: one package, a skill moved
/// to a commit on GitHub, or a list.
#[derive(Deserialize)]
#[serde(untagged)]
enum RawUpdate {
    One(RawRelease),
    Pinned(RawPin),
    Many(Vec<RawRelease>),
}

/// A skill on GitHub is named with the commit and the digest of its files
/// in place of a version. This app never asks for such an update itself.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPin {
    name: String,
    commit: String,
    content_sha256: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRelease {
    name: String,
    version: String,
}

impl TryFrom<RawChange> for ReviewedChange {
    type Error = &'static str;

    fn try_from(raw: RawChange) -> Result<Self, Self::Error> {
        Ok(match raw {
            RawChange::Add { name, version } => Self::Add { name, version },
            RawChange::Update(RawUpdate::One(RawRelease { name, version })) => {
                Self::Update { name, version }
            }
            RawChange::Update(RawUpdate::Pinned(pin)) => {
                GithubSkill::new(&pin.name, &pin.commit, &pin.content_sha256)
                    .map_err(|_| "an update to a commit that names no skill on GitHub")?;
                Self::Update {
                    name: pin.name,
                    version: pin.commit,
                }
            }
            RawChange::Update(RawUpdate::Many(list)) if list.is_empty() => {
                return Err("an update of no package");
            }
            RawChange::Update(RawUpdate::Many(list)) => Self::Updates(
                list.into_iter()
                    .map(|one| PackageRef {
                        package: one.name,
                        version: one.version,
                    })
                    .collect(),
            ),
            RawChange::ApproveHere { name, version } => Self::ApproveHere { name, version },
        })
    }
}

/// The package the review is of.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Subject {
    pub kind: String,
    pub name: String,
    pub version: String,
    /// The package's own title, from its manifest. A manifest without one
    /// leaves the member out; when it is there, it is text.
    #[serde(default, deserialize_with = "subject_title")]
    pub title: Option<String>,
    pub summary: String,
}

/// One package the change brings, keeps or moves, for the whole fleet.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Package {
    pub kind: String,
    pub name: String,
    pub version: String,
    /// What the change does to this package across the fleet. Only this,
    /// with `from_version`, says what changes; a module's facts don't.
    pub status: PackageStatus,
    /// Only the releases that still need this computer's approval are
    /// marked. The subject can already be approved while a dependency isn't.
    #[serde(default, deserialize_with = "supplied")]
    pub approval_here: Option<ApprovalHere>,
    /// The version an updated package moves from. Only an `updated` package
    /// names one; every other row leaves the member out.
    #[serde(default)]
    pub from_version: Option<String>,
    /// The packages that bring this one in; empty for the package the
    /// review is of.
    pub parents: Vec<String>,
    /// Who published a package of a catalog. A skill pinned on GitHub comes
    /// from no catalog and has `source` in its place, never both.
    #[serde(default, deserialize_with = "supplied")]
    pub publisher: Option<Publisher>,
    /// `github` on such a skill. Its version is the commit it's pinned to,
    /// and its name spells its repository.
    #[serde(default, deserialize_with = "supplied")]
    source: Option<String>,
    /// The digest of that skill's files; only with `source`.
    #[serde(default, deserialize_with = "supplied")]
    content_sha256: Option<String>,
    pub summary: String,
    /// Only plugins with skill files list them. An explicit empty list or
    /// null isn't the service's way of saying there are no files.
    #[serde(default, deserialize_with = "supplied")]
    pub bundled_skills: Option<Vec<BundledSkill>>,
    /// Only a review that asked for publisher notes may carry them. Older
    /// archives and packages that are already installed omit this member.
    #[serde(default, deserialize_with = "supplied")]
    pub changelog: Option<Changelog>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Changelog {
    pub source: NoteSource,
    pub entries: Vec<ReleaseNote>,
    pub earlier_missing: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteSource {
    Publisher,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseNote {
    pub version: String,
    pub changes: Vec<String>,
}

/// A skill inside this package, not an additional package to install.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundledSkill {
    pub name: String,
    pub path: String,
}

impl Package {
    /// A row says who published its package, or that it's a skill pinned on
    /// GitHub, in full.
    fn valid_origin(&self) -> bool {
        match (&self.publisher, &self.source, &self.content_sha256) {
            (Some(_), None, None) => true,
            (None, Some(source), Some(digest)) => {
                source == "github"
                    && self.kind == "skill"
                    && GithubSkill::new(&self.name, &self.version, digest).is_ok()
            }
            _ => false,
        }
    }

    fn valid_changelog(&self) -> bool {
        let Some(log) = &self.changelog else {
            return true;
        };
        // A single note is shown under the package's own version without
        // repeating that number. It must describe that exact release.
        let mut versions = std::collections::HashSet::new();
        self.publisher.is_some()
            && match self.status {
                PackageStatus::Added => log.entries.len() == 1 && !log.earlier_missing,
                PackageStatus::Updated => log.entries.len() <= 20,
                _ => false,
            }
            && log
                .entries
                .first()
                .is_some_and(|entry| entry.version == self.version)
            && log.entries.iter().all(|entry| {
                !entry.version.trim().is_empty()
                    && versions.insert(&entry.version)
                    && Some(&entry.version) != self.from_version.as_ref()
                    && (1..=10).contains(&entry.changes.len())
                    && entry.changes.iter().all(|line| {
                        (1..=200).contains(&line.chars().count())
                            && !line.trim().is_empty()
                            && !line.contains(char::is_control)
                    })
            })
    }

    fn valid_skills(&self) -> bool {
        let Some(skills) = &self.bundled_skills else {
            return true;
        };
        // The entire folder must fit the archive's 155-byte ustar prefix:
        // splitting before a longer skill name would overflow the shorter
        // filename field too. The archive also disallows case collisions.
        let mut seen = std::collections::HashSet::new();
        self.kind == "plugin"
            && self.status != PackageStatus::Removed
            && (1..=64).contains(&skills.len())
            && skills.windows(2).all(|pair| pair[0].path < pair[1].path)
            && skills.iter().all(|skill| {
                !matches!(skill.name.as_str(), "" | "." | "..")
                    && skill.name.len() <= 155 - "skills/".len()
                    && skill
                        .name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
                    && skill
                        .path
                        .strip_prefix("skills/")
                        .and_then(|path| path.strip_suffix("/SKILL.md"))
                        == Some(skill.name.as_str())
                    && seen.insert(skill.name.to_ascii_lowercase())
            })
    }
}

/// What a change does to one package, in the service's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackageStatus {
    Added,
    Updated,
    Removed,
    /// Already installed at this version; the change keeps it.
    Present,
    /// A word the recordings don't show, kept for the log. A review with
    /// one can't be approved.
    Unrecognized(String),
}

impl<'de> Deserialize<'de> for PackageStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let word = String::deserialize(deserializer)?;
        Ok(match word.as_str() {
            "added" => Self::Added,
            "updated" => Self::Updated,
            "removed" => Self::Removed,
            "present" => Self::Present,
            _ => Self::Unrecognized(word),
        })
    }
}

/// Who published one package, as the service checked it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Publisher {
    /// The publisher's scope with its `@`, such as `@example`.
    pub scope: String,
    pub fingerprint: String,
    /// Present only on a package the service certifies as CortexKit's own,
    /// and only on that package: its dependencies carry their own.
    #[serde(default)]
    pub first_party: Option<bool>,
}

impl Publisher {
    /// Whether the service certifies this exact package as CortexKit's own.
    /// A missing member means it does not.
    pub fn first_party(&self) -> bool {
        self.first_party == Some(true)
    }
}

/// One module's part of a review: its typed facts about the packages it
/// uses, or its plain report.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "RawSection")]
pub struct Section {
    pub module_id: String,
    pub label: String,
    pub body: SectionBody,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SectionBody {
    /// The module's facts, one per package and version it checked.
    Facts(Vec<Fact>),
    /// The plain report of a module that sends no typed facts, and the
    /// packages it covers.
    Text {
        text: String,
        packages: Vec<PackageRef>,
    },
}

/// A section as sent: either `facts`, or `text` with `packages`. The
/// members are optional only here, to tell the two forms apart; a section
/// with neither form, or parts of both, is malformed.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSection {
    module_id: String,
    label: String,
    #[serde(default)]
    facts: Option<Vec<Fact>>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    packages: Option<Vec<PackageRef>>,
}

impl TryFrom<RawSection> for Section {
    type Error = String;

    fn try_from(raw: RawSection) -> Result<Self, String> {
        let body = match (raw.facts, raw.text, raw.packages) {
            (Some(facts), None, None) => SectionBody::Facts(facts),
            (None, Some(text), Some(packages)) => SectionBody::Text { text, packages },
            _ => {
                return Err(format!(
                    "section {} is neither facts nor text with its packages",
                    raw.module_id
                ));
            }
        };
        Ok(Self {
            module_id: raw.module_id,
            label: raw.label,
            body,
        })
    }
}

/// One exact package version.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackageRef {
    pub package: String,
    pub version: String,
}

/// One module's facts about one package version.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "RawFact")]
pub struct Fact {
    pub package: String,
    pub version: String,
    /// The module's own view of the package on this computer (such as
    /// `added` or `present`). It is local to the module and is never
    /// compared with the package's fleet status. A flow's fact always says
    /// it; a plugin's never does.
    pub status: Option<String>,
    pub body: FactBody,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FactBody {
    /// What a flow reads, changes and runs, and its script.
    Flow(Box<Flow>),
    /// The service a plugin connects to, and what it may do there.
    Connector(Box<ConnectorFact>),
    /// A fact of a kind the recordings don't show yet, kept whole by its
    /// member names. A review with one can't be approved.
    Unrecognized(BTreeMap<String, Value>),
}

#[derive(Deserialize)]
struct RawFact {
    package: String,
    version: String,
    #[serde(default)]
    status: Option<String>,
    #[serde(flatten)]
    body: BTreeMap<String, Value>,
}

impl TryFrom<RawFact> for Fact {
    type Error = String;

    fn try_from(mut raw: RawFact) -> Result<Self, String> {
        let at = format!("the fact for {}@{}", raw.package, raw.version);
        let body = if let Some(flow) = raw.body.remove("flow") {
            if !raw.body.is_empty() {
                let others: Vec<_> = raw.body.keys().collect();
                return Err(format!("{at} has a flow and also {others:?}"));
            }
            if raw.status.is_none() {
                return Err(format!("{at} is a flow with no status"));
            }
            FactBody::Flow(serde_json::from_value(flow).map_err(|error| format!("{at}: {error}"))?)
        } else if raw.body.contains_key("connector") {
            // A plugin's fact is read whole and strictly, and has no status
            // of its own.
            if raw.status.is_some() {
                return Err(format!("{at} is a plugin with a status"));
            }
            let members = raw.body.into_iter().collect::<serde_json::Map<_, _>>();
            FactBody::Connector(
                serde_json::from_value(Value::Object(members))
                    .map_err(|error| format!("{at}: {error}"))?,
            )
        } else if raw.body.is_empty() {
            return Err(format!("{at} says nothing"));
        } else {
            FactBody::Unrecognized(raw.body)
        };
        Ok(Self {
            package: raw.package,
            version: raw.version,
            status: raw.status,
            body,
        })
    }
}

/// A flow, as Automations describes it for the review. A member the
/// recordings don't show could name more access, so a flow with one is
/// malformed rather than shown without it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Flow {
    pub title: String,
    pub purpose: String,
    pub explanation: String,
    pub runs: String,
    pub can_read: Vec<String>,
    pub can_change: Vec<String>,
    /// Keep each fact whole so the review can distinguish a display row
    /// from an unfamiliar request without losing the rest of the card.
    pub extra: Vec<Unrecorded>,
    pub warnings: Vec<String>,
    pub source: FlowSource,
    /// Only a flow in an update review says what changes from the flow
    /// Automations already has; a flow being added leaves the member out.
    #[serde(default)]
    pub update: Option<FlowUpdate>,
}

/// The script a flow runs, as the flow's module declares it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlowSource {
    pub source_ref: SourceRef,
    pub sha256: String,
    pub bytes: u64,
    pub language: String,
}

/// What Automations says changes in a flow it already has.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlowUpdate {
    /// Omitted if Automations did not provide a comparison. An empty set
    /// of display rows is not evidence that access stayed the same.
    #[serde(default, deserialize_with = "read_access")]
    pub access: Option<FlowAccess>,
    /// Automations' own revision number of the flow it has, such as `1`;
    /// not a package version, and never compared with one.
    pub from_version: u64,
    /// Display comparisons are separate from permission changes.
    pub rows: Vec<Unrecorded>,
    /// The author's note, or null. Preserve unfamiliar shapes for review.
    #[serde(deserialize_with = "nullable")]
    pub changes: Option<Unrecorded>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlowAccess {
    pub wider: bool,
    pub growth: Vec<Growth>,
    pub clears_values: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Growth {
    pub kind: String,
    pub item: String,
    /// What the operation does, in the words of the service it belongs to.
    /// Automations adds it to an operation's entry, and only for an app that
    /// says that it reads it.
    #[serde(default)]
    pub text: Option<String>,
}

fn read_access<'de, D: Deserializer<'de>>(input: D) -> Result<Option<FlowAccess>, D::Error> {
    let access = FlowAccess::deserialize(input)?;
    let empty = |s: &str| {
        s.chars()
            .all(|c| c.is_whitespace() || crate::code_text::is_invisible(c))
    };
    if access.wider == access.growth.is_empty()
        || access
            .growth
            .iter()
            .any(|g| empty(&g.kind) || empty(&g.item) || g.text.as_deref().is_some_and(empty))
    {
        return Err(serde::de::Error::custom(
            "inconsistent automation access comparison",
        ));
    }
    Ok(Some(access))
}

/// One script the review names, declared by the package and version it
/// belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub source_ref: SourceRef,
    pub package: String,
    pub version: String,
    pub sha256: String,
    pub bytes: u64,
    pub language: String,
}

/// The archives an update review moves its packages between, and what
/// uses them.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Update {
    pub package: String,
    pub rows: Vec<UpdateRow>,
    /// The list of uses is cut short; `used_by_total` counts them all.
    pub truncated: bool,
    pub used_by: Vec<ReviewUse>,
    pub used_by_total: u64,
}

/// Unlike a general Catalog listing, a review must name the exact package
/// used and cannot silently omit an unfamiliar member of a use.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum ReviewUse {
    Listed {
        package: String,
        owner: String,
        detach: Detach,
        user: ReviewUser,
    },
    Unrecognized(Unrecorded),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewUser {
    pub kind: UserKind,
    pub id: String,
}

/// One package an update moves, between the two contents it names.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateRow {
    pub package: String,
    pub from: Archive,
    pub to: Archive,
}

/// One side of an update: a version with the digest of its content. A
/// package of a catalog has an archive. A skill on GitHub has none, and its
/// version is a commit, named with the digest of the skill's files.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Archive {
    pub version: String,
    #[serde(default, deserialize_with = "supplied")]
    pub archive_sha256: Option<String>,
    #[serde(default, deserialize_with = "supplied")]
    pub content_sha256: Option<String>,
}

/// The Alfonso whose hiring proposal a review belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestedBy {
    pub agent_id: String,
}

/// A value whose shape no recording shows yet, kept exactly as sent.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct Unrecorded(pub Value);

/// A member that must be present and may be null. Without this, a missing
/// optional member would read as null.
pub(super) fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    de: D,
) -> Result<Option<T>, D::Error> {
    Option::deserialize(de)
}

/// A review requires text if a title is supplied. As in the list, a
/// title unsuitable for display leaves the exact package name in place.
fn subject_title<'de, D: Deserializer<'de>>(de: D) -> Result<Option<String>, D::Error> {
    let title = String::deserialize(de)?;
    Ok(crate::wire::catalog_title::valid(&title).then_some(title))
}

/// A review from an answer's body.
pub(super) fn review(bytes: &[u8]) -> Result<Review, Failure> {
    checked(decode(bytes).map_err(Failure::malformed)?)
}

/// A review from a refusal's detail.
pub(super) fn review_value(value: Value) -> Result<Review, Failure> {
    checked(serde_json::from_value(value).map_err(Failure::malformed)?)
}

/// Direct replies and reviews carried by a refusal must agree on what the
/// package contains and what the person is being asked to approve.
fn checked(review: Review) -> Result<Review, Failure> {
    if !review.packages.iter().all(Package::valid_skills) {
        return Err(Failure::malformed("inconsistent bundled skills"));
    }
    if !review.packages.iter().all(Package::valid_origin) {
        return Err(Failure::malformed("inconsistent package origin"));
    }
    if !review.packages.iter().all(Package::valid_changelog) {
        return Err(Failure::malformed("inconsistent publisher notes"));
    }
    // A local approval neither selects releases nor changes a package's
    // version. A marker on another review would be an extra decision.
    let local = matches!(review.change, ReviewedChange::ApproveHere { .. });
    let marked = review.packages.iter().any(|p| p.approval_here.is_some());
    if local != marked
        || local
            && (review.requested_by.is_some()
                || review.update.is_some()
                || review
                    .packages
                    .iter()
                    .any(|p| p.status != PackageStatus::Present || p.from_version.is_some()))
    {
        return Err(Failure::malformed("inconsistent local approval"));
    }
    Ok(review)
}
