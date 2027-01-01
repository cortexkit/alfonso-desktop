//! Settings' Updates page and the title bar's Updates entry: what is known
//! about updates to this computer's own software and to the packages the
//! catalog lists, in the words the page shows, and the action each row
//! offers.
//!
//! The facts arrive whole and are never changed here. Each of the page's
//! two sections stands on its own facts: one that could not be read says
//! so, and never reads as up to date, while the other still shows what it
//! knows.

use crate::app_update::Placement;
use crate::clock::Zone;
use crate::setup::upgrade::{Fix, StillToDo};

mod served_words;
use crate::versions::newer;
use serde::Deserialize;
pub use served_words::without_command;

/// The page's title, its entry in the list of Settings pages, and the
/// title bar's entry.
pub const TITLE: &str = "Updates";
/// The button at the end of the page's title.
pub const CHECK_AGAIN: &str = "Check again";
/// What a section says while its facts can't be read.
pub const UNAVAILABLE: &str = "Update information is unavailable.";
/// What a section says during the first check, before any answer.
pub const CHECKING: &str = "Checking for updates\u{2026}";
/// The heading over the updates to this computer's own software.
pub const THIS_COMPUTER: &str = "This computer";
/// The heading over the updates to the packages the catalog lists.
pub const CATALOG: &str = "Catalog";
/// The line under the Catalog heading while it lists one update. With more,
/// they can be reviewed together, which the button there says.
pub const CATALOG_CAPTION: &str =
    "Review each package separately. Your choices apply across your computers.";
/// The title of a section that has nothing to update.
pub const UP_TO_DATE: &str = "Up to date";
/// The line under This computer's Up to date.
pub const COMPUTER_CURRENT: &str = "Alfonso and the installed modules have no updates.";
/// The line under Catalog's Up to date.
pub const CATALOG_CURRENT: &str = "There are no updates for your installed packages.";
/// The link beside an update whose changes aren't available in the app.
pub const RELEASE_NOTES: &str = "Release notes";
pub const EARLIER_CHANGES: &str = "Earlier changes are on GitHub.";
/// Under a version whose notes the service had to cut.
pub const REST_ON_GITHUB: &str = "The rest is on GitHub.";
pub const CHANGES_WITH_CORTEXKIT: &str = "Its changes stand under CortexKit.";
/// The button at the end of This computer's heading, which starts all its
/// updates.
pub const UPDATE_THIS_COMPUTER: &str = "Update this computer\u{2026}";
/// The title of This computer's one row after its last update was cut off, by
/// a power cut for example.
pub const CUT_OFF: &str = "The last update stopped before it finished";
/// The title bar's entry then.
pub const NOT_FINISHED: &str = "Update not finished";
/// The button at the end of the heading over that row. It opens the window
/// that asks first.
pub const FINISH_UPDATE: &str = "Finish the update\u{2026}";
/// Whether the live page offers [`UPDATE_THIS_COMPUTER`]. The press needs a
/// `ck` that knows `ck upgrade --stream`, with `--plan`, `--follow` and
/// `--last`, and the plan in `ck --json upgrade --dry-run`. An older one is
/// told from its answer, and the dialog then says that this computer's
/// CortexKit is too old for it and names the command for a terminal.
pub const UPDATE_FROM_APP: bool = true;
/// The button beside an update that waits for Alfonso to restart. It opens
/// the question [`crate::app_update`] words.
pub const RESTART: &str = "Restart Alfonso\u{2026}";
/// The line under an update that waits for Alfonso to restart.
pub const RESTART_LATER: &str = "Restart now or finish the update the next time you open Alfonso.";
/// The line under a waiting version that a restart wouldn't put in place.
pub const BY_HAND: &str = "It\u{2019}s placed when you update by hand.";
/// The button beside each package update in the catalog.
pub const REVIEW_UPDATE: &str = "Review update\u{2026}";
/// The button at the end of the Catalog heading's line, which reviews every
/// listed package in one review.
pub const UPDATE_ALL: &str = "Update all\u{2026}";
/// The line that ends the Catalog's card when its check couldn't reach
/// every package, under the updates it could confirm.
pub const UNCHECKED: &str = "Some packages couldn\u{2019}t be checked.";
/// The heading over the software an update leaves as it is, while there is
/// an update to install.
pub const NOT_INCLUDED: &str = "Not included in this update";
/// The heading over the software a check left as it is, while there is no
/// update to install.
pub const SKIPPED: &str = "Skipped";
/// The heading over what an update couldn't finish by itself.
pub const STILL_TO_DO: &str = "Still to do";
pub const STILL_TO_COME: &str = "Still to come";
pub const AUTOMATIC_LEFTOVERS: &str = "CortexKit does this by itself.";
pub const OPEN_SETUP: &str = "Open Setup";

pub fn leftover_setup(row: &StillToDo) -> Option<&str> {
    row.part.as_deref().filter(|_| row.fix == Some(Fix::Setup))
}

pub fn unfinished_words(name: &str) -> String {
    format!("{name} isn’t finished yet.")
}

pub fn leftover_words(row: &StillToDo) -> String {
    let words = without_command(row.message.as_deref().unwrap_or(&row.sentence));
    if words.is_empty() {
        if row.code.as_deref() == Some("chrome_extension") {
            "The extension for your own Chrome doesn’t have its new version yet.".into()
        } else {
            unfinished_words(&row.name)
        }
    } else {
        words
    }
}

pub fn automatic_leftover(row: &StillToDo) -> Option<&'static str> {
    (row.fix == Some(Fix::Upgrade)).then_some(AUTOMATIC_LEFTOVERS)
}

/// Put what the person might need to do before what CortexKit will do.
pub fn leftovers_in_order(rows: &[StillToDo]) -> impl Iterator<Item = &StillToDo> {
    rows.iter()
        .filter(|row| automatic_leftover(row).is_none())
        .chain(rows.iter().filter(|row| automatic_leftover(row).is_some()))
}

/// What the facts say about one of the page's sections.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Section<T> {
    /// Nothing reliable is known: the facts couldn't be read, or what came
    /// back was failed or stale.
    Unavailable,
    /// The same, with what kept the check from finding anything out and what
    /// helps. Only This computer says so.
    Failed(&'static str),
    /// The first check is under way and nothing has answered yet.
    Checking,
    /// The last update was cut off, and nothing can be said of new versions
    /// until it is finished. The words say what helps. Only This computer
    /// can say so.
    CutOff(String),
    /// What a successful check found.
    Known(T),
    /// What a check that couldn't reach everything still confirmed. It
    /// never shows as up to date, and never counts as a successful check
    /// of the whole page. Only the Catalog section has such checks; This
    /// computer shows one as unavailable.
    Incomplete(T),
}

impl<T: PartialEq> Section<T> {
    /// Takes what a check says now, and returns whether that changed what
    /// is shown. A check that only runs, or one that couldn't be read, says
    /// nothing new about updates, so what the last good check found stays
    /// until another finds something: the title bar's entry and the page's
    /// rows would otherwise go and come back with every check. For the same
    /// reason, a section that couldn't be read says so until one is.
    pub fn take(&mut self, now: Self) -> bool {
        let news = matches!(
            (&*self, &now),
            (_, Self::Known(_) | Self::Incomplete(_) | Self::CutOff(_))
                | (Self::Checking, _)
                | (Self::Unavailable | Self::Failed(_), Self::Failed(_))
        );
        if !news || *self == now {
            return false;
        }
        *self = now;
        true
    }
}

/// Everything the Updates page and the title bar's entry show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Updates {
    /// When both sections were last checked successfully together, in
    /// milliseconds since the epoch. None when that isn't known; the page
    /// then says nothing about when it last checked.
    pub checked_at: Option<i64>,
    /// What the check found for Alfonso and its modules on this computer.
    pub computer: Section<Computer>,
    /// What happened to the new version already downloaded for Alfonso.
    pub own: Own,
    /// The catalog's packages that have an update, in the order to list
    /// them. Empty when none has, or, for an incomplete check, when none
    /// could be confirmed.
    pub catalog: Section<Vec<PackageUpdate>>,
}

/// Alfonso's own id in the facts.
pub const ALFONSO: &str = "alfonso-desktop";
/// Alfonso's own name on the page.
pub const ALFONSO_NAME: &str = "Alfonso";

/// What a successful check found for this computer's software.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Computer {
    /// Updates that can be installed, in the order to list them.
    pub pending: Vec<Pending>,
    /// Software the check leaves as it is, each with the reason, in the
    /// order to list them. A program can be here and among the updates
    /// too, when the update leaves some of its parts as they are.
    pub skipped: Vec<Skipped>,
    /// What the last update couldn't finish by itself, each with what to do.
    /// The software is current all the same.
    pub still_to_do: Vec<StillToDo>,
}

/// The installation of a new version of Alfonso does not depend on the
/// service being able to check the published list of releases.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Own {
    /// The last installed version reported by the service, which rules out
    /// failures for versions that are already installed or superseded.
    pub installed: Option<String>,
    /// A new version of Alfonso that couldn't be put in place, while it is
    /// still the version to install ([`Own::with_placement`]).
    pub failed: Option<Failed>,
    /// The version in `restart` waits for something other than Alfonso
    /// closing, so no restart is offered for it.
    pub by_hand: bool,
    /// An update that waits to be put in place when Alfonso closes.
    pub restart: Option<Ready>,
}

/// One update to this computer's software that can be installed.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Pending {
    /// What the update is to, as the source of the facts names it; the
    /// release notes action carries it back.
    pub id: String,
    /// Its name as the person reads it: "Alfonso", "Voice & Media".
    pub name: String,
    /// The check can name a release without a version to compare it to.
    pub from: Option<String>,
    /// The version the update installs.
    pub to: String,
    /// What finishing it takes.
    pub finish: Finish,
    /// The release the report links to, not a guess from the version.
    pub notes: Option<Notes>,
    /// Changes supplied with this update; absent is not a claim of no changes.
    pub changes: Option<Changes>,
}

impl Pending {
    pub fn release_notes(&self) -> Option<Action> {
        Some(Action::ReleaseNotes {
            id: self.id.clone(),
            from: self.from.clone(),
            to: self.to.clone(),
            notes: self.notes.clone()?,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Changes {
    Listed(Changelog),
    WithCortexKit,
}

/// The publisher's changes, newest version first, for this update only.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct Changelog {
    pub entries: Vec<ReleaseNote>,
    /// Omitted when the service has no earlier gap to report.
    #[serde(default)]
    pub earlier_missing: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct ReleaseNote {
    pub version: String,
    /// The publisher's date is optional; unreadable dates never hide notes.
    #[serde(default, deserialize_with = "published_at")]
    pub published_at: Option<String>,
    pub notes: String,
    #[serde(default)]
    pub truncated: bool,
}

fn published_at<'de, D: serde::Deserializer<'de>>(value: D) -> Result<Option<String>, D::Error> {
    Ok(serde_json::Value::deserialize(value)?
        .as_str()
        .map(str::to_owned))
}

impl Changelog {
    pub(super) fn read(value: &serde_json::Value, from: Option<&str>, to: &str) -> Option<Self> {
        let log = Self::deserialize(value).ok()?;
        (log.entries.len() <= 10
            && log.entries.first().is_some_and(|entry| entry.version == to)
            && log
                .entries
                .windows(2)
                .all(|pair| newer(&pair[0].version, &pair[1].version))
            && log.entries.iter().all(|entry| {
                !entry.version.trim().is_empty()
                    && from.is_none_or(|installed| {
                        entry.version != installed && !newer(installed, &entry.version)
                    })
                    && entry.notes.len() <= 16 * 1024
                    && !entry.notes.trim().is_empty()
                    && !entry
                        .notes
                        .contains(|c: char| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
            }))
        .then_some(log)
    }
}

pub const RUNNING: &str = "Updating this computer";

/// The button beside the Updates page's one row while an update runs.
pub const SHOW: &str = "Show";

/// A link to one release in CortexKit's GitHub organization.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Notes(String);

impl Notes {
    /// Check the exact text before a browser can normalize it. In particular,
    /// a dot segment would navigate away from the named release.
    pub fn from_url(url: &str) -> Option<Self> {
        let (repository, tag) = url
            .strip_prefix("https://github.com/cortexkit/")?
            .split_once("/releases/tag/")?;
        let segment = |s: &str, plus: bool| {
            !matches!(s, "" | "." | "..")
                && s.bytes().all(|b| {
                    b.is_ascii_alphanumeric()
                        || matches!(b, b'_' | b'.' | b'-')
                        || (plus && b == b'+')
                })
        };
        (segment(repository, false) && segment(tag, true)).then(|| Self(url.to_owned()))
    }

    pub fn url(&self) -> &str {
        &self.0
    }
}

/// What finishing an update to this computer's software takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Finish {
    /// Alfonso itself restarts.
    RestartAlfonso,
    /// The module restarts on its own.
    ModuleRestarts,
    /// The background service restarts on its own.
    ServiceRestarts,
    /// The source of the facts doesn't say.
    Unknown,
}

/// Software a check leaves as it is, or that still needs something from the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    /// Its name as the person reads it.
    pub name: String,
    /// Why it is left as it is, or what to do, as a sentence the person reads.
    pub reason: String,
}

/// A downloaded update waiting for Alfonso to close.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ready {
    /// Its name as the person reads it.
    pub name: String,
    /// The version that runs after the restart.
    pub version: String,
}

/// A version of Alfonso whose installation failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed {
    pub version: String,
    /// Why, as a sentence the person reads.
    pub message: String,
}

impl Own {
    /// Adds how the last installation of Alfonso's own version ended,
    /// using the last known list of updates. A failure is said only of the
    /// version still to install: not once that version runs, and not once a
    /// later one waits or is listed in its place.
    pub(super) fn with_placement(mut self, placement: Placement, listed: Option<&Pending>) -> Self {
        let (version, why) = match placement {
            Placement::Failed { version, why, .. } => (version, why),
            Placement::ByHand { version } => {
                self.by_hand = self
                    .restart
                    .as_ref()
                    .is_some_and(|ready| ready.version == version);
                return self;
            }
            Placement::None => return self,
        };
        let over = self
            .installed
            .as_deref()
            .is_some_and(|installed| installed == version || newer(installed, &version));
        let replaced = self
            .restart
            .iter()
            .map(|ready| &ready.version)
            .chain(listed.map(|update| &update.to))
            .any(|other| *other != version);
        if !over && !replaced {
            self.failed = Some(Failed {
                version,
                message: why.into(),
            });
        }
        self
    }

    fn restarts_into(&self) -> Option<&str> {
        self.restart
            .as_ref()
            .filter(|_| !self.by_hand)
            .map(|ready| ready.version.as_str())
    }

    fn row(&self) -> Option<Row> {
        let action = self
            .restarts_into()
            .map(|_| (RESTART, Action::RestartAlfonso));
        match (&self.failed, &self.restart) {
            (Some(failed), _) => Some(Row {
                title: Some(format!(
                    "{ALFONSO_NAME} {} couldn\u{2019}t be installed",
                    failed.version
                )),
                detail: failed.message.clone(),
                action,
            }),
            (None, Some(ready)) => Some(Row {
                title: Some(format!("{} {} is ready", ready.name, ready.version)),
                detail: if self.by_hand { BY_HAND } else { RESTART_LATER }.into(),
                action,
            }),
            (None, None) => None,
        }
    }

    /// A version already waiting for restart doesn't need installing again.
    fn already_waiting(&self, update: &Pending) -> bool {
        update.id == ALFONSO
            && self
                .restart
                .as_ref()
                .is_some_and(|ready| ready.version == update.to)
    }
}

/// One catalog package that has an update.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PackageUpdate {
    /// Its name as the person reads it: "CTO persona"; its exact name when
    /// nothing gives it a title.
    pub name: String,
    /// The package's exact name: "@cortexkit/persona-cto".
    pub package: String,
    /// The version installed now.
    pub from: String,
    /// The version the update installs.
    pub to: String,
}

/// What a press on the page asks for. Each names exactly what it acts on,
/// so whoever carries it out never has to work that out again from what
/// the page shows by then.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    /// Check both sections again.
    Check,
    /// Show the release notes of one update to this computer's software.
    ReleaseNotes {
        id: String,
        from: Option<String>,
        to: String,
        notes: Notes,
    },
    /// Install every update listed for this computer.
    UpdateThisComputer,
    /// Show the update of this computer that runs now. It starts nothing.
    ShowUpdate,
    OpenSetup(String),
    /// Restart Alfonso to finish an installed update.
    RestartAlfonso,
    /// Review one catalog package's update.
    ReviewUpdate {
        package: String,
        from: String,
        to: String,
    },
    /// Review the updates of all these packages together, in this order.
    UpdateAll(Vec<PackageUpdate>),
}

/// One row of a section's card.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Row {
    /// The row's title. None for a line that stands without one: a
    /// section that can only say it has nothing to show, or the line that
    /// ends the Catalog's card after an incomplete check.
    pub title: Option<String>,
    /// The line under the title, or the row's one line. Empty for a title
    /// that stands alone.
    pub detail: String,
    /// The button at the row's end, with what it asks for.
    pub action: Option<(&'static str, Action)>,
}

/// One section of the page as it draws it: its heading with the button for
/// the whole section, the line under it and the rows on its card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub heading: &'static str,
    /// The button at the end of the heading's line, which acts on the whole
    /// section.
    pub all: Option<(&'static str, Action)>,
    pub caption: Option<&'static str>,
    pub rows: Vec<Row>,
    /// The software updates, in the same order as the last rows of the card.
    /// A status such as an interrupted update can take their place.
    pub pending: Vec<Pending>,
}

impl Shown {
    pub fn pending_at(&self, index: usize) -> Option<&Pending> {
        self.pending
            .get(index.checked_sub(self.rows.len() - self.pending.len())?)
    }
}

impl Updates {
    /// Whether the title bar shows its Updates entry: only while the facts
    /// say for certain that an update can be installed, waits for a restart,
    /// couldn't be put in place or was cut off. Software the check left as
    /// it is and what is still to do never show it. A catalog update that an incomplete check
    /// confirmed shows it like any other.
    pub fn title_entry(&self) -> bool {
        let computer = matches!(
            &self.computer,
            Section::Known(found) if !found.pending.is_empty()
        ) || matches!(&self.computer, Section::CutOff(_));
        let catalog = matches!(
            &self.catalog,
            Section::Known(packages) | Section::Incomplete(packages) if !packages.is_empty()
        );
        self.own.restart.is_some() || self.own.failed.is_some() || computer || catalog
    }

    /// The words of that entry. An update that was cut off is named: the dot
    /// alone would only say that there is something new.
    pub fn title_words(&self) -> &'static str {
        match &self.computer {
            Section::CutOff(_) => NOT_FINISHED,
            _ => TITLE,
        }
    }

    /// What Check again says about when both sections were last checked,
    /// in words that change with the clock. None while that time isn't known.
    pub fn checked_line(&self, now: i64, zone: Zone) -> Option<String> {
        self.checked_at.map(|at| {
            format!(
                "Last checked {}",
                crate::model::last_activity(now, at, zone)
            )
        })
    }

    /// The This computer section: Alfonso's own version first when it
    /// waits for a restart or couldn't be put in place,
    /// then what the check found. An interrupted update takes the whole
    /// card, because it must be finished first. Software the check left as
    /// it is has its own list ([`Updates::skipped`]).
    pub fn computer(&self) -> Shown {
        let own = if matches!(self.computer, Section::CutOff(_)) {
            None
        } else {
            self.own.row()
        };
        let mut displayed = Vec::new();
        let (mut rows, all) = match &self.computer {
            Section::Unavailable | Section::Incomplete(_) => (vec![lone(UNAVAILABLE)], None),
            Section::Failed(why) => (vec![lone(why)], None),
            Section::Checking => (vec![lone(CHECKING)], None),
            Section::CutOff(helps) => (
                vec![Row {
                    title: Some(CUT_OFF.into()),
                    detail: helps.clone(),
                    action: None,
                }],
                Some((FINISH_UPDATE, Action::UpdateThisComputer)),
            ),
            Section::Known(found)
                if found.pending.is_empty() && found.skipped.is_empty() && own.is_none() =>
            {
                (vec![current(COMPUTER_CURRENT)], None)
            }
            Section::Known(found) => {
                let mut pending = found
                    .pending
                    .iter()
                    .filter(|update| !self.own.already_waiting(update))
                    .peekable();
                let all = pending
                    .peek()
                    .is_some()
                    .then_some((UPDATE_THIS_COMPUTER, Action::UpdateThisComputer));
                // A failed installation takes the place of the listing for
                // that version, even if it needs downloading again.
                displayed = pending
                    .filter(|update| {
                        update.id != ALFONSO
                            || self
                                .own
                                .failed
                                .as_ref()
                                .is_none_or(|failed| failed.version != update.to)
                    })
                    .cloned()
                    .collect();
                displayed.sort_by_cached_key(|part| {
                    let order = match part.id.as_str() {
                        "core" => 0,
                        ALFONSO => 1,
                        _ => 2,
                    };
                    (order, part.name.to_lowercase(), part.id.clone())
                });
                let rows = displayed.iter().map(pending_row).collect();
                (rows, all)
            }
        };
        if let Some(own) = own {
            rows.insert(0, own);
        }
        Shown {
            heading: THIS_COMPUTER,
            all,
            caption: None,
            rows,
            pending: displayed,
        }
    }

    /// The live page's This computer: its button only where the app can
    /// update (`updates`, [`UPDATE_FROM_APP`]).
    pub fn computer_report(&self, updates: bool) -> Shown {
        let mut report = self.computer();
        if !updates {
            report.all = None;
        }
        report
    }

    /// The version that Restart Alfonso… restarts into, while the facts
    /// offer it.
    pub fn restarts_into(&self) -> Option<&str> {
        if matches!(self.computer, Section::CutOff(_)) {
            None
        } else {
            self.own.restarts_into()
        }
    }

    /// The software the check left as it is, under This computer's
    /// updates, each with its reason and nothing to press. None while there
    /// is none, or while This computer's facts aren't known.
    pub fn skipped(&self) -> Option<Shown> {
        let Section::Known(found) = &self.computer else {
            return None;
        };
        if found.skipped.is_empty() {
            return None;
        }
        Some(Shown {
            heading: if found
                .pending
                .iter()
                .any(|update| !self.own.already_waiting(update))
            {
                NOT_INCLUDED
            } else {
                SKIPPED
            },
            all: None,
            caption: None,
            pending: Vec::new(),
            rows: found.skipped.iter().map(left_row).collect(),
        })
    }

    /// What the last update couldn't finish by itself. None while there is nothing.
    pub fn still_to_do(&self) -> Option<Shown> {
        let Section::Known(found) = &self.computer else {
            return None;
        };
        (!found.still_to_do.is_empty()).then(|| Shown {
            heading: if found
                .still_to_do
                .iter()
                .all(|row| automatic_leftover(row).is_some())
            {
                STILL_TO_COME
            } else {
                STILL_TO_DO
            },
            all: None,
            caption: None,
            pending: Vec::new(),
            rows: leftovers_in_order(&found.still_to_do)
                .map(|left| Row {
                    title: Some(left.name.clone()),
                    detail: leftover_words(left),
                    action: leftover_setup(left)
                        .map(|part| (OPEN_SETUP, Action::OpenSetup(part.into()))),
                })
                .collect(),
        })
    }

    pub fn leftover_captions(&self) -> Vec<Option<&'static str>> {
        let Section::Known(computer) = &self.computer else {
            return Vec::new();
        };
        leftovers_in_order(&computer.still_to_do)
            .map(automatic_leftover)
            .collect()
    }

    /// The Catalog section. An incomplete check lists the updates it could
    /// confirm, each with its button, and ends the card with a line saying
    /// that some packages couldn't be checked, in place of Up to date.
    pub fn catalog(&self) -> Shown {
        let rows = match &self.catalog {
            Section::Unavailable | Section::Failed(_) | Section::CutOff(_) => {
                vec![lone(UNAVAILABLE)]
            }
            Section::Checking => vec![lone(CHECKING)],
            Section::Known(packages) if packages.is_empty() => vec![current(CATALOG_CURRENT)],
            Section::Known(packages) => packages.iter().map(package_row).collect(),
            Section::Incomplete(packages) => packages
                .iter()
                .map(package_row)
                .chain([lone(UNCHECKED)])
                .collect(),
        };
        let packages = match &self.catalog {
            Section::Known(packages) | Section::Incomplete(packages) => packages.as_slice(),
            Section::Unavailable | Section::Failed(_) | Section::Checking | Section::CutOff(_) => {
                &[]
            }
        };
        Shown {
            heading: CATALOG,
            // One package is reviewed from its own row.
            all: (packages.len() > 1).then(|| (UPDATE_ALL, Action::UpdateAll(packages.to_vec()))),
            caption: (packages.len() == 1).then_some(CATALOG_CAPTION),
            rows,
            pending: Vec::new(),
        }
    }
}

/// This computer's section while an update runs: one row that says how far
/// it is, in place of the updates it installs.
pub fn running(line: &str) -> Shown {
    Shown {
        heading: THIS_COMPUTER,
        all: None,
        caption: None,
        pending: Vec::new(),
        rows: vec![Row {
            title: Some(RUNNING.into()),
            detail: line.into(),
            action: Some((SHOW, Action::ShowUpdate)),
        }],
    }
}

/// A line with no title and nothing to press: a section's one line alone
/// on its card, or the line that ends the Catalog's card after an
/// incomplete check.
fn left_row(left: &Skipped) -> Row {
    Row {
        title: Some(left.name.clone()),
        detail: left.reason.clone(),
        action: None,
    }
}

fn lone(words: &str) -> Row {
    Row {
        title: None,
        detail: words.into(),
        action: None,
    }
}

fn current(detail: &str) -> Row {
    Row {
        title: Some(UP_TO_DATE.into()),
        detail: detail.into(),
        action: None,
    }
}

/// "0.1.0 → 0.1.1", the versions an update goes between.
fn versions(from: &str, to: &str) -> String {
    format!("{from} \u{2192} {to}")
}

/// An update's versions and a fallback link when its changes aren't supplied.
fn pending_row(update: &Pending) -> Row {
    let versions = update
        .from
        .as_deref()
        .map_or_else(|| update.to.clone(), |from| versions(from, &update.to));
    Row {
        title: Some(update.name.clone()),
        detail: versions,
        action: update
            .release_notes()
            .filter(|_| update.changes.is_none())
            .map(|action| (RELEASE_NOTES, action)),
    }
}

/// A package's row: its name over its versions. Its exact name says nothing
/// more to the person; the review that opens from the row has it.
fn package_row(update: &PackageUpdate) -> Row {
    Row {
        title: Some(update.name.clone()),
        detail: versions(&update.from, &update.to),
        action: Some((
            REVIEW_UPDATE,
            Action::ReviewUpdate {
                package: update.package.clone(),
                from: update.from.clone(),
                to: update.to.clone(),
            },
        )),
    }
}

#[cfg(test)]
#[path = "updates_tests.rs"]
mod tests;
