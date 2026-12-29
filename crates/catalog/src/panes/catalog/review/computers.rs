//! What each of the person's computers says of an approved change: whether
//! the version saved for the fleet is ready there.
//!
//! Saving the choice is not proof that any computer has it ready. Each
//! computer that answers says so in its own installed list
//! (`catalog.installed`), read apart from the review. The package the
//! review was of and each other package it brought are found there by
//! their exact name and the exact version approved, never by which row is
//! the fleet's selection, so a computer still preparing the new version
//! reads as such even while it runs the previous one. The package and its
//! parts are reported apart: a part this computer can't run doesn't make
//! the package itself unavailable. A computer that isn't connected reads as
//! offline, not as unknown.

use crate::phrases::and_list;
use crate::wire::commands::module_name;
use crate::wire::projects::review::{Here, InstalledList, InstalledRow, PackageRef, PendingError};

use super::super::update_failed;
use super::{Attempt, AttemptOrigin, Operation};

/// What the app has of one computer's installed list.
#[derive(Clone, Copy, Debug)]
pub enum Reading<'a> {
    /// The computer's list, as it last answered over its connection.
    Rows(&'a InstalledList),
    /// The computer isn't connected now.
    Offline,
    /// Its list hasn't answered, or couldn't be read.
    Unread,
    /// The computer no longer shares its list with this app: nothing read
    /// from it before is reported.
    Unshared,
}

/// Whether one package version is ready on one computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ready {
    /// Ready to use.
    Ready,
    /// The exact version still needs a local approval.
    NeedsApproval,
    /// This computer can't run it; the choice still applies to the others.
    Unavailable,
    /// Not ready yet, waiting for the modules named (by id), when the
    /// computer names any.
    Waiting(Vec<String>),
    /// Not ready, and the computer's last attempt to build its packages
    /// failed for this reason. It tries again by itself.
    Failed(PendingError),
    /// The computer doesn't say, says it can't tell, or says something the
    /// app can't read.
    Unknown,
    /// The computer isn't connected.
    Offline,
}

/// The words for being ready to use.
pub const READY: &str = "Ready to use";
/// The words for a version that still needs local approval.
pub const NEEDS_APPROVAL: &str = "Needs approval";
/// The words for a version this computer can't run.
pub const UNAVAILABLE: &str = "Unavailable";
/// The words for a version still being prepared.
pub const NOT_READY: &str = "Not ready yet";
/// The words when the computer doesn't say.
pub const UNKNOWN: &str = "Status unknown";
/// The words for a computer that isn't connected.
pub const OFFLINE: &str = "Offline";
/// The quiet line of a computer that isn't connected.
pub const OFFLINE_ASIDE: &str = "Status will update when it reconnects.";

impl Ready {
    pub fn words(&self) -> &'static str {
        match self {
            Self::Ready => READY,
            Self::NeedsApproval => NEEDS_APPROVAL,
            Self::Unavailable => UNAVAILABLE,
            Self::Waiting(_) => NOT_READY,
            Self::Failed(_) => update_failed::COULDNT_UPDATE,
            Self::Unknown => UNKNOWN,
            Self::Offline => OFFLINE,
        }
    }

    /// Precedence when all reviewed releases contribute to one receipt's status.
    pub fn rank(&self) -> u8 {
        match self {
            Self::NeedsApproval => 6,
            Self::Unavailable => 5,
            // A known failure says more than a computer that can't tell.
            Self::Failed(_) => 4,
            Self::Unknown | Self::Offline => 3,
            Self::Waiting(_) => 2,
            Self::Ready => 1,
        }
    }

    /// Why, when the computer says: "Waiting for Automations." for a
    /// version that waits for modules the computer names, none for one that
    /// names none. Waiting alone never says which service is missing.
    pub fn reason(&self) -> Option<String> {
        match self {
            Self::Waiting(modules) => {
                let mut names: Vec<String> = Vec::new();
                for name in modules.iter().map(|module| module_name(module)) {
                    if !names.contains(&name) {
                        names.push(name);
                    }
                }
                (!names.is_empty()).then(|| format!("Waiting for {}.", and_list(&names)))
            }
            Self::Failed(error) => Some(update_failed::line(error)),
            Self::Offline => Some(OFFLINE_ASIDE.into()),
            _ => None,
        }
    }
}

/// One computer's report of an approved change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Computer {
    /// The package the review was of, at the version approved.
    pub root: Ready,
    /// Each other package the review brought, at its reviewed version, in
    /// the review's order.
    pub parts: Vec<(PackageRef, Ready)>,
}

impl Computer {
    /// Keep the root's fleet status unless it or one of its exact saved parts
    /// still needs local approval.
    pub fn fleet_status(&self) -> &Ready {
        self.parts
            .iter()
            .map(|(_, ready)| ready)
            .find(|ready| **ready == Ready::NeedsApproval)
            .unwrap_or(&self.root)
    }

    /// The parts this computer can't run, each reported on its own.
    pub fn unavailable_parts(&self) -> impl Iterator<Item = &PackageRef> {
        self.parts
            .iter()
            .filter(|(_, ready)| *ready == Ready::Unavailable)
            .map(|(part, _)| part)
    }

    /// Why a computer's row of a saved result says what it says. A row
    /// that needs approval names each release it still has to approve,
    /// "@example/flow-board-tidy · 1.0.0", whichever computer it is: each
    /// computer's own Review… approves them there.
    pub fn fleet_reasons(&self, reading: Reading<'_>, root: &PackageRef) -> Vec<String> {
        let releases = || {
            std::iter::once((root, &self.root))
                .chain(self.parts.iter().map(|(part, ready)| (part, ready)))
        };
        let mut lines: Vec<_> = self.root.reason().into_iter().collect();
        lines.extend(self.unavailable_parts().map(part_unavailable));
        for (part, ready) in &self.parts {
            let Some(reason) = ready.reason() else {
                continue;
            };
            match ready {
                Ready::Waiting(_) => {
                    lines.push(format!("{} {}: {reason}", part.package, part.version));
                }
                // One failed build stops every waiting version on the
                // computer alike: its reason is said once, of no version.
                Ready::Failed(_) if !lines.contains(&reason) => lines.push(reason),
                _ => {}
            }
        }
        if releases().all(|(_, ready)| *ready == Ready::Ready) {
            lines.push(
                all_ready(
                    reading,
                    releases()
                        .map(|(release, _)| release)
                        .collect::<Vec<_>>()
                        .as_slice(),
                )
                .into(),
            );
        }
        lines.extend(
            releases()
                .filter(|(_, ready)| **ready == Ready::NeedsApproval)
                .map(|(release, _)| approval_line(release)),
        );
        lines
    }
}

/// The one computer in a saved local approval, aggregating all reviewed
/// releases even when approval only covered a marked dependency.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt<'a> {
    pub name: &'a str,
    pub this_computer: bool,
    pub status: Ready,
    pub reasons: Vec<String>,
}

pub fn receipt<'a>(
    attempt: &'a Attempt,
    current: Option<&AttemptOrigin>,
    revision: u64,
    reading: Reading<'_>,
) -> Option<Receipt<'a>> {
    if attempt.tuple.operation != Operation::ApproveHere || !attempt.is_saved() {
        return None;
    }
    let mut receipt = Receipt {
        name: attempt.receipt_computer(current),
        this_computer: attempt.is_on(current),
        status: Ready::Unknown,
        reasons: Vec::new(),
    };
    let Reading::Rows(rows) = reading else {
        return Some(receipt);
    };
    if !attempt.receipt_inventory_is_current(current, revision) {
        return Some(receipt);
    }
    let releases = attempt.releases();
    let readiness: Vec<_> = releases
        .iter()
        .map(|release| (release, ready(rows, release)))
        .collect();
    let status = readiness
        .iter()
        .map(|(_, ready)| ready)
        .max_by_key(|ready| ready.rank())
        .expect("receipt has a subject");
    receipt.status = status.clone();
    receipt.reasons = match status {
        Ready::NeedsApproval => readiness
            .iter()
            .filter(|(_, ready)| *ready == Ready::NeedsApproval)
            .map(|(release, _)| needs_approval(release))
            .collect(),
        Ready::Unavailable => readiness
            .iter()
            .filter(|(_, ready)| *ready == Ready::Unavailable)
            .map(|(release, _)| part_unavailable(release))
            .collect(),
        // The failure is the computer's, not one release's: said once.
        Ready::Failed(_) => status.reason().into_iter().collect(),
        Ready::Waiting(_) => {
            let count = readiness
                .iter()
                .filter(|(_, ready)| matches!(ready, Ready::Waiting(_)))
                .count();
            readiness
                .iter()
                .filter_map(|(release, ready)| {
                    ready.reason().map(|reason| {
                        if count == 1 {
                            reason
                        } else {
                            format!("{} {}: {reason}", release.package, release.version)
                        }
                    })
                })
                .collect()
        }
        Ready::Ready => vec![all_ready(reading, &releases.iter().collect::<Vec<_>>()).into()],
        Ready::Unknown | Ready::Offline => Vec::new(),
    };
    Some(receipt)
}

/// A release a computer's row still has to approve, by its exact name and
/// version: "@example/flow-board-tidy · 1.0.0".
pub fn approval_line(release: &PackageRef) -> String {
    format!("{} \u{b7} {}", release.package, release.version)
}

/// The line for one release that still needs approval: "@example/flow-board-tidy
/// 1.0.0 needs approval."
pub fn needs_approval(release: &PackageRef) -> String {
    format!("{} {} needs approval.", release.package, release.version)
}

fn all_ready(reading: Reading<'_>, releases: &[&PackageRef]) -> &'static str {
    match releases {
        [_] => "This version is ready.",
        [a, b]
            if let Reading::Rows(listing) = reading
                && let (Some(a), Some(b)) =
                    (exact_row(&listing.rows, a), exact_row(&listing.rows, b))
                && matches!(
                    (a.kind.as_str(), b.kind.as_str()),
                    ("persona", "flow") | ("flow", "persona")
                ) =>
        {
            "The persona and its automation are ready."
        }
        _ => "All listed versions are ready.",
    }
}

/// What a computer says of a part it can't run, beside the package's own
/// status: "@example/flow-remind-at 1.0.0 can't run on this computer."
pub fn part_unavailable(part: &PackageRef) -> String {
    format!(
        "{} {} can\u{2019}t run on this computer.",
        part.package, part.version
    )
}

/// What `reading` says of `root` and of each of `parts`, each at its exact
/// version; none for a computer that no longer shares its list.
pub fn computer(reading: Reading<'_>, root: &PackageRef, parts: &[PackageRef]) -> Option<Computer> {
    if matches!(reading, Reading::Unshared) {
        return None;
    }
    let of = |one: &PackageRef| match reading {
        Reading::Rows(rows) => ready(rows, one),
        Reading::Offline => Ready::Offline,
        Reading::Unread | Reading::Unshared => Ready::Unknown,
    };
    Some(Computer {
        root: of(root),
        parts: parts.iter().map(|part| (part.clone(), of(part))).collect(),
    })
}

/// Whether `one` is ready, from the one row of exactly its name and
/// version. No row, or more than one, says nothing. A version still waiting
/// on a computer whose last build failed can't become ready until a build
/// succeeds, so it reads as failed; a version already ready stays ready,
/// since the failure is about the newer set the computer was building.
fn ready(listing: &InstalledList, one: &PackageRef) -> Ready {
    let Some(row) = exact_row(&listing.rows, one) else {
        return Ready::Unknown;
    };
    if row.selection.approval_here.is_some() {
        return Ready::NeedsApproval;
    }
    match row.here {
        Here::Active => Ready::Ready,
        Here::Skipped => Ready::Unavailable,
        Here::Waiting => match &listing.pending_error {
            Some(error) => Ready::Failed(error.clone()),
            None => Ready::Waiting(row.waiting_for.clone().unwrap_or_default()),
        },
        Here::Unknown | Here::Missing | Here::Unrecognized(_) => Ready::Unknown,
    }
}

fn exact_row<'a>(rows: &'a [InstalledRow], one: &PackageRef) -> Option<&'a InstalledRow> {
    let mut matching = rows
        .iter()
        .filter(|row| row.name == one.package && row.version == one.version);
    let (Some(row), None) = (matching.next(), matching.next()) else {
        return None;
    };
    Some(row)
}
