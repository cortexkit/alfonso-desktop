//! The dialog that updates this computer: what each of its pages says for
//! the plan and the run as they stand, its buttons, and what the window
//! says of a run outside it. `ck` does the update; the words here stand
//! around what it says.

use super::settings::updates::{Action, Row};
pub use super::settings::updates::{RUNNING, SHOW};
use crate::doctor::Completion;
use crate::gate::Operation;
use crate::phrases::capitalized;
use crate::setup::state::{Part, SetupState};
use crate::setup::upgrade::{
    CutOff, Ended, Finish, Last, Named, NeedsApproval, NoChange, Outcome, Planned, Preview,
    RunState,
};
use crate::setup::{Line, PartState, Phase, PlanPart};

use super::doctor::{CANT_START, NOT_FOUND, StartFailure};
use super::setup::{part_in_progress, size};

#[cfg(test)]
mod tests;

pub const REVIEW: &str = "Update this computer?";
pub const READING: &str = "Checking what an update would change\u{2026}";
pub const UNREADABLE: &str = "Alfonso couldn\u{2019}t read what an update would change.";
/// Above the plan when `ck` refused the one the person said yes to.
pub const NEWER: &str = "There is a newer version now. Please look again.";
/// The title while every part of the plan waits for the person's approval.
pub const NOTHING_NOW: &str = "Nothing can be updated right now";
/// Over the parts an update leaves as they are until the person approves
/// their new file.
pub const STAYS: &str = "Stays as it is";
pub const OPEN_SETTINGS: &str = "Open its settings";
pub const UP_TO_DATE: &str = "This computer is up to date";
pub const TOO_OLD: &str = "This computer\u{2019}s CortexKit is too old to update from Alfonso.";
/// Between them stands [`TOO_OLD_COMMAND`], drawn as code.
pub const TOO_OLD_NOTE: [&str; 2] = ["Run ", " in a terminal."];
pub const TOO_OLD_COMMAND: &str = "ck upgrade";
pub const STARTING: &str = "Starting\u{2026}";
pub const PROMPT_NOTE: &str = "The prompt comes from the computer, not from Alfonso. \
                               The update waits until you answer it.";
pub const GOES_ON: &str = "You can close this window. The update goes on.";
pub const LOST_SIGHT: &str =
    "Alfonso can\u{2019}t see how far the update is. It goes on by itself.";
pub const UPDATED: &str = "This computer is updated";
pub const PARTLY: &str = "Some parts weren\u{2019}t updated";
pub const NOTHING_CHANGED: &str = "Nothing was changed";
pub const EVERYTHING_CURRENT: &str = "Everything is up to date.";
pub const FAILED: &str = "The update failed";
pub const STOPPED_SHORT: &str = "The update stopped before it finished.";
pub const UNSEEN: &str = "Alfonso couldn\u{2019}t see how the update ended";
/// Under [`UNSEEN`] in the Updates page's row, whose button is Show.
pub const LOOKS_AGAIN: &str = "It may still be running. Show looks again.";
pub const UNSEEN_NOTE: &str =
    "Look at the Updates page again in a minute. It shows what is installed.";
pub const VERIFY: &str = "Verify it\u{2019}s you to update";
/// The same button on a computer that asks nobody before an update.
pub const UPDATE: &str = "Update";
pub const FINISH_LAST: &str = "Finish the last update?";
/// The plan of an update that was cut off isn't known, and so not whether
/// the person is asked.
pub const FINISH: &str = "Finish the update";
/// Under a plan whose approval ends with the service it restarts.
const ASKS_AGAIN: &str = "CortexKit asks \u{201c}Verify it\u{2019}s you\u{201d} twice: now, \
                          and once more after it has restarted. The second question waits two \
                          minutes.";
pub const CANCEL: &str = "Cancel";
pub const CLOSE: &str = "Close";
pub const TRY_AGAIN: &str = "Try again";
pub const SHOW_DETAILS: &str = "Show details";
/// The title bar's entry while an update runs.
pub const ENTRY: &str = "Updating\u{2026}";
const NO_BACKUP: &str = "A backup isn\u{2019}t possible right now, so you can\u{2019}t go back.";

/// The plan the dialog's first page shows, read each time it opens.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Plan {
    /// Nobody asked for it, or an update took it.
    #[default]
    None,
    Reading {
        note: Option<String>,
    },
    Read {
        planned: Planned,
        /// Why the person sees a plan again, above it.
        note: Option<String>,
    },
    /// `ck` couldn't be started.
    CantAsk(String),
}

impl Plan {
    /// Whether an update may start with `digest`, with or without a
    /// `backup`: only while the page shows exactly the plan it names, which
    /// has something to do, or the cut-off update it finishes. A press
    /// carries the digest it was drawn with, so one drawn for an older plan
    /// finds nothing here.
    pub fn may_start(&self, digest: &str, backup: bool) -> bool {
        let Self::Read { planned, .. } = self else {
            return false;
        };
        match planned {
            Planned::Ready(plan) => {
                plan.digest == digest
                    && !updated_parts(plan).is_empty()
                    && (plan.backup.possible || !backup)
            }
            Planned::CutOff(last) => last.digest.as_deref() == Some(digest) && backup,
            _ => false,
        }
    }
}

/// The words for a `ck` that couldn't be started.
pub fn cant_start(failure: StartFailure<'_>) -> &'static str {
    match failure {
        StartFailure::NotFound(_) => NOT_FOUND,
        StartFailure::CantStart(_) => CANT_START,
    }
}

/// What became of a run whose lines stopped without an end.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Lost {
    #[default]
    No,
    /// `ck` was asked once how the newest run stands.
    Asking,
    /// It goes on, and its lines were lost twice.
    OutOfSight,
    Told(Box<Last>),
    Unknown,
}

/// What the app does next after a run's lines stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    Nothing,
    /// Ask how the newest run stands, once.
    AskLast,
    /// Read the run's lines again from its first. It starts nothing.
    Follow(String),
}

/// One update as the app knows it, whoever started it.
#[derive(Debug, Default)]
pub struct Run {
    pub state: SetupState,
    /// The plan this app started it with, or the id it follows it by.
    digest: Option<String>,
    id: Option<String>,
    lost: Lost,
    /// The run's lines are read a second time: those already here are
    /// passed over, so nothing that happened before happens again.
    again: bool,
    cant_start: Option<&'static str>,
}

impl Run {
    pub fn started(digest: &str) -> Self {
        Self {
            digest: Some(digest.into()),
            ..Self::default()
        }
    }

    pub fn followed(id: &str) -> Self {
        Self {
            id: Some(id.into()),
            ..Self::default()
        }
    }

    pub fn id(&self) -> Option<&str> {
        let started = self.state.start.as_ref();
        started
            .and_then(|start| start.run_id.as_deref())
            .or(self.id.as_deref())
    }

    /// Whether nothing more comes of it, so that another may start.
    pub fn over(&self) -> bool {
        match self.lost {
            Lost::No => self.cant_start.is_some() || !self.state.running(),
            Lost::Asking | Lost::OutOfSight => false,
            Lost::Told(_) | Lost::Unknown => true,
        }
    }

    /// Whether it goes on, and its lines can't be read any more.
    pub fn out_of_sight(&self) -> bool {
        self.lost == Lost::OutOfSight
    }

    /// The run for the words about its restart. None once it is known that
    /// it failed, or how it ended can't be known.
    pub fn restart_state(&self) -> Option<&SetupState> {
        match &self.lost {
            Lost::Unknown => None,
            Lost::Told(last) if last.state != RunState::Succeeded => None,
            _ => Some(&self.state),
        }
    }

    /// Applies one line. Returns whether anything shown changed.
    pub fn apply(&mut self, line: Line) -> bool {
        let seen = self.again
            && line
                .as_ref()
                .is_ok_and(|line| line.seq <= self.state.last_seq());
        !seen && self.state.apply(line)
    }

    pub fn cant_start(&mut self, failure: StartFailure<'_>) {
        self.cant_start = Some(cant_start(failure));
    }

    /// The `ck` that printed the run's lines has ended, after its last line.
    /// Without an end that says nothing of the run itself.
    pub fn process_ended(&mut self, exit_code: Option<i32>) -> Next {
        self.state.process_ended(exit_code);
        if matches!(self.state.run.completion, Completion::Unknown { .. })
            && self.lost == Lost::No
            && self.plan_again().is_none()
        {
            self.lost = Lost::Asking;
            return Next::AskLast;
        }
        Next::Nothing
    }

    /// `ck` said how the newest run stands, or nothing the app can read.
    pub fn last_answered(&mut self, last: Option<Last>) -> Next {
        if self.lost != Lost::Asking {
            return Next::Nothing;
        }
        let this = last.filter(|last| match self.id() {
            Some(id) => id == last.run_id,
            // Lost before its first line: the newest run of the very plan
            // this app started is that one.
            None => self.digest.is_some() && last.plan_digest == self.digest,
        });
        match this {
            None => self.lost = Lost::Unknown,
            Some(last) if last.state == RunState::Running => {
                if self.again {
                    self.lost = Lost::OutOfSight;
                } else {
                    return self.follow_again(last.run_id);
                }
            }
            Some(last) if matches!(last.state, RunState::Other(_)) => self.lost = Lost::Unknown,
            Some(last) => self.lost = Lost::Told(Box::new(last)),
        }
        Next::Nothing
    }

    /// The person asked to see a run that is out of sight again.
    pub fn look_again(&mut self) -> Next {
        match (&self.lost, self.id().map(str::to_owned)) {
            (Lost::OutOfSight, Some(id)) => self.follow_again(id),
            _ => Next::Nothing,
        }
    }

    fn follow_again(&mut self, id: String) -> Next {
        self.lost = Lost::No;
        self.again = true;
        self.state.followed_again();
        self.id = Some(id.clone());
        Next::Follow(id)
    }

    /// Whether the run was refused before anything changed, for a reason a
    /// newly read plan shows, with the line that goes above that plan.
    pub fn plan_again(&self) -> Option<String> {
        use crate::setup::upgrade::{BACKUP_NOT_POSSIBLE, PLAN_STALE};
        let error = self
            .state
            .error
            .as_ref()
            .filter(|_| self.lost == Lost::No && !self.state.running())?;
        match error.code.as_deref()? {
            // It finished or undid the last update first, and says which.
            PLAN_STALE if error.recovered => Some(error.sentence.clone()),
            PLAN_STALE => Some(NEWER.into()),
            BACKUP_NOT_POSSIBLE => Some(error.sentence.clone()),
            _ => None,
        }
    }

    fn ended(&self) -> Option<&Ended> {
        self.state.upgrade.as_ref()
    }

    /// The version of Alfonso that waits for a restart, once the run is
    /// over.
    pub fn app_waits(&self) -> bool {
        let app = match &self.lost {
            Lost::Told(last) => last.app.as_ref(),
            _ => self.ended().and_then(|ended| ended.app.as_ref()),
        };
        app.is_some_and(|app| app.waits())
    }

    /// The parts the ended page lists. A run whose end was lost has none:
    /// what its rows said last is not what came of them.
    pub fn end_rows(&self) -> Vec<&Part> {
        if self.lost != Lost::No {
            return Vec::new();
        }
        let failed = |part: &&Part| part.state == Some(PartState::Failed);
        // A part that waits for approval stands in a group of its own.
        let parts = || {
            self.state
                .parts
                .iter()
                .filter(|part| !waits(self.stays(), part.plan.module_id.as_deref()))
        };
        parts()
            .filter(failed)
            .chain(parts().filter(|part| !failed(part)))
            .collect()
    }

    /// The parts the run left as they are until the person approves their
    /// new file. None while it runs, and once its end was lost.
    pub fn stays(&self) -> &[NeedsApproval] {
        if self.lost != Lost::No {
            return &[];
        }
        self.ended()
            .map_or(&[], |ended| ended.needs_approval.as_slice())
    }

    /// The Updates page's line for the run: what it does, and which part of
    /// how many it is at. None once the run is over or out of sight.
    pub fn outside_line(&self) -> Option<String> {
        if self.over() || self.out_of_sight() {
            return None;
        }
        if self.state.prompt.is_some() {
            return Some("Waiting for you to verify it\u{2019}s you".into());
        }
        let counted = |doing: &str| {
            part_in_progress(&self.state).map_or_else(
                || doing.to_owned(),
                |at| format!("{doing} {} of {}", at + 1, self.state.parts.len()),
            )
        };
        Some(match self.state.phase.as_ref().map(|(phase, _)| phase) {
            None => STARTING.into(),
            Some(Phase::Download) => counted("Downloading"),
            Some(Phase::Install) => counted("Installing"),
            Some(Phase::Backup) => "Backing up".into(),
            Some(Phase::Restart) => "Restarting".into(),
            Some(Phase::Check) => "Checking".into(),
            Some(Phase::Sharing | Phase::Other(_)) => "Updating".into(),
        })
    }
}

/// The Updates page's row for a run that didn't end well, or that the app
/// can't see any more: the dialog's title, and what the dialog says of it.
/// None while the run goes on in sight, and after a good end.
pub fn end_row(run: &Run) -> Option<Row> {
    let (title, detail) = match (run.plan_again(), page(&Plan::None, Some(run))) {
        (Some(note), _) => (NOTHING_CHANGED, note),
        (None, Page::Failed(why) | Page::CantPlan(why)) => (FAILED, why.to_owned()),
        (None, Page::TooOld) => (FAILED, TOO_OLD.to_owned()),
        (None, Page::Partly) => {
            let failed = (run.end_rows().into_iter())
                .find(|part| part.state == Some(PartState::Failed))
                .and_then(|part| Some(format!("{} \u{b7} {}", part.plan.name, end_line(part)?)));
            let stays = || run.stays().first().map(|part| part.sentence.clone());
            (PARTLY, failed.or_else(stays).unwrap_or_default())
        }
        (None, Page::NothingChanged { up_to_date: false }) => {
            let stays = run.stays().iter().map(|part| part.sentence.clone());
            let lines: Vec<_> = unchanged_lines(run).into_iter().chain(stays).collect();
            (NOTHING_CHANGED, lines.join(" "))
        }
        // The dialog's sentence for these sends the person to the very page
        // that this row stands on.
        (None, Page::Unseen | Page::OutOfSight) => (UNSEEN, LOOKS_AGAIN.to_owned()),
        _ => return None,
    };
    Some(Row {
        title: Some(title.into()),
        detail,
        action: Some((SHOW, Action::ShowUpdate)),
    })
}

/// What the dialog shows now.
#[derive(Debug, PartialEq)]
pub enum Page<'a> {
    Reading,
    /// No plan, for the reason given. Trying again only reads.
    CantPlan(&'a str),
    /// The last update was cut off and comes first.
    CutOff(&'a CutOff),
    TooOld,
    UpToDate,
    Review {
        plan: &'a Preview,
        note: Option<&'a str>,
    },
    /// Every part of the plan waits for the person's approval, so an update
    /// would change nothing.
    AllStay(&'a Preview),
    Running,
    /// It runs, and the app can't see how far it is.
    OutOfSight,
    Updated,
    Partly,
    NothingChanged {
        up_to_date: bool,
    },
    Failed(&'a str),
    /// How it ended isn't known. That is neither success nor failure.
    Unseen,
}

pub fn page<'a>(plan: &'a Plan, run: Option<&'a Run>) -> Page<'a> {
    let Some(run) = run else {
        return match plan {
            Plan::None | Plan::Reading { .. } => Page::Reading,
            Plan::CantAsk(why) => Page::CantPlan(why),
            Plan::Read { planned, note } => match planned {
                Planned::Refused(why) => Page::CantPlan(why),
                Planned::CutOff(last) => Page::CutOff(last),
                Planned::Unreadable => Page::CantPlan(UNREADABLE),
                Planned::TooOld => Page::TooOld,
                Planned::Ready(preview) if preview.parts.is_empty() => Page::UpToDate,
                Planned::Ready(preview) if updated_parts(preview).is_empty() => {
                    Page::AllStay(preview)
                }
                Planned::Ready(plan) => Page::Review {
                    plan,
                    note: note.as_deref(),
                },
            },
        };
    };
    if let Some(why) = run.cant_start {
        return Page::CantPlan(why);
    }
    match &run.lost {
        Lost::No => {}
        Lost::Asking => return Page::Running,
        Lost::OutOfSight => return Page::OutOfSight,
        Lost::Unknown => return Page::Unseen,
        Lost::Told(last) => {
            if last.result == Some(Outcome::NothingChanged) {
                return Page::NothingChanged {
                    up_to_date: last.reason == Some(NoChange::UpToDate),
                };
            }
            return match last.state {
                RunState::Succeeded => Page::Updated,
                _ => Page::Failed(last.sentence.as_deref().unwrap_or(STOPPED_SHORT)),
            };
        }
    }
    match run.state.run.completion {
        Completion::Running => return Page::Running,
        Completion::TooOld => return Page::TooOld,
        Completion::Ended { .. } | Completion::Unknown { .. } => {}
    }
    match run.ended().map(|ended| &ended.result) {
        Some(Outcome::Updated) => Page::Updated,
        Some(Outcome::Partly) => Page::Partly,
        Some(Outcome::NothingChanged) => Page::NothingChanged {
            up_to_date: run.state.no_change == Some(NoChange::UpToDate),
        },
        Some(Outcome::Failed | Outcome::Interrupted) | None => Page::Failed(why(&run.state)),
        // A newer `ck` can end in a way this app has no words for.
        Some(Outcome::Other(_)) => Page::Unseen,
    }
}

fn why(state: &SetupState) -> &str {
    let said = state.error.as_ref().map(|error| error.sentence.as_str());
    said.or_else(|| state.failed_part()?.text.as_deref())
        .unwrap_or(STOPPED_SHORT)
}

pub fn title(page: &Page<'_>) -> &'static str {
    match page {
        Page::Reading | Page::CantPlan(_) | Page::TooOld | Page::Review { .. } => REVIEW,
        Page::CutOff(last) if last.digest.is_some() => FINISH_LAST,
        Page::CutOff(_) => REVIEW,
        Page::UpToDate => UP_TO_DATE,
        Page::AllStay(_) => NOTHING_NOW,
        Page::Running | Page::OutOfSight => RUNNING,
        Page::Updated => UPDATED,
        Page::Partly => PARTLY,
        Page::NothingChanged { .. } => NOTHING_CHANGED,
        Page::Failed(_) => FAILED,
        Page::Unseen => UNSEEN,
    }
}

/// The line under the title while the update runs: `ck`'s own words for the
/// stage it is at.
pub fn stage(state: &SetupState) -> &str {
    state
        .phase
        .as_ref()
        .map_or(STARTING, |(_, text)| text.as_str())
}

/// "0.25.12 → 0.26.0", and when the change takes effect for Alfonso itself.
pub fn versions(part: &PlanPart) -> String {
    let mut line = match (part.from_version.as_deref(), part.version.as_deref()) {
        (Some(from), Some(to)) => format!("{from} \u{2192} {to}"),
        (Some(one), None) | (None, Some(one)) => one.into(),
        (None, None) => "\u{2014}".into(),
    };
    if part.finish == Some(Finish::AppRestart) {
        line.push_str(" \u{b7} restarts when you say so");
    }
    line
}

fn waits(stays: &[NeedsApproval], module: Option<&str>) -> bool {
    module.is_some_and(|module| stays.iter().any(|part| part.module_id == module))
}

/// The plan's parts that an update would change: those that wait for the
/// person's approval stay as they are, and stand under [`STAYS`].
pub fn updated_parts(plan: &Preview) -> Vec<&PlanPart> {
    plan.parts
        .iter()
        .filter(|part| !waits(&plan.needs_approval, part.module_id.as_deref()))
        .collect()
}

/// The parts the page shows under [`STAYS`].
pub fn stays<'a>(page: &Page<'a>, run: Option<&'a Run>) -> &'a [NeedsApproval] {
    match page {
        Page::Review { plan, .. } | Page::AllStay(plan) => &plan.needs_approval,
        Page::Updated | Page::Partly | Page::NothingChanged { .. } => run.map_or(&[], Run::stays),
        _ => &[],
    }
}

/// The sentences under the plan's parts.
pub fn review_lines(plan: &Preview) -> Vec<String> {
    let mut first = Vec::new();
    if plan.total_download_bytes > 0 {
        first.push(format!("{} to download.", size(plan.total_download_bytes)));
    }
    let restarts = |part: &PlanPart| part.finish == Some(Finish::ServiceRestart);
    if updated_parts(plan).into_iter().any(restarts) {
        first.push("Your Fonsos pause for about a minute while CortexKit restarts.".to_owned());
    }
    let mut lines = Vec::new();
    if !first.is_empty() {
        lines.push(first.join(" "));
    }
    lines.extend(named(
        &plan.stays_off,
        "stays off, as it is now.",
        "stay off, as they are now.",
    ));
    lines.extend(named(
        &plan.starts_again,
        "is off now and starts again.",
        "are off now and start again.",
    ));
    lines.extend(plan.asks_again.then(|| ASKS_AGAIN.to_owned()));
    lines
}

/// What the page says of a cut-off update: what helps, and how far it came.
pub fn cut_off_lines(last: &CutOff) -> Vec<String> {
    let came = last.installed.map(|(installed, of)| {
        let are = if installed == 1 { "is" } else { "are" };
        format!("{installed} of its {of} parts {are} installed, and they stay.")
    });
    std::iter::once(last.sentence.clone()).chain(came).collect()
}

/// A sentence for each part, or one that counts them from three on.
fn named(parts: &[Named], one: &str, many: &str) -> Vec<String> {
    if parts.len() >= 3 {
        return vec![format!("{} parts {many}", parts.len())];
    }
    parts
        .iter()
        .map(|part| format!("{} {one}", part.name))
        .collect()
}

/// The words beside the backup's box.
pub fn backup_line(plan: &Preview) -> String {
    let backup = &plan.backup;
    if !backup.possible {
        return backup.reason.clone().unwrap_or_else(|| NO_BACKUP.into());
    }
    let size = backup
        .bytes
        .map_or_else(String::new, |bytes| format!(" ({})", size(bytes)));
    format!("Back up first{size}. Without a backup you can\u{2019}t go back.")
}

/// What a part's row says once the run is over. None where `ck` never said
/// how the part ended.
pub fn end_line(part: &Part) -> Option<String> {
    part.text.as_deref().map(capitalized)
}

/// The service's own sentences to show on a page that changed nothing:
/// its `notice` lines and any part it left out, or, when its last lines were
/// lost and `--last` answered, the sentence in the placement's failure.
/// Empty when nothing more than "nothing changed" needs saying.
pub fn unchanged_lines(run: &Run) -> Vec<String> {
    let state = &run.state;
    let mut lines = state.notices.clone();
    for part in &state.parts {
        if part.state == Some(PartState::Skipped)
            && !waits(run.stays(), part.plan.module_id.as_deref())
            && let Some(text) = part.text.as_deref()
            && !lines.iter().any(|line| line == text)
        {
            lines.push(text.to_owned());
        }
    }
    if lines.is_empty()
        && let Lost::Told(last) = &run.lost
        && let Some(app) = &last.app
        && let Some(error) = &app.error
        && error.code == "app_needs_newer_system"
        && let Some(message) = error
            .message
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty())
    {
        lines.push(message.to_owned());
    }
    lines
}

/// What a press on one of the dialog's buttons does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Close,
    /// Starts an update of exactly the plan this names.
    Start {
        digest: String,
        backup: bool,
    },
    /// Reads the plan again.
    ReadPlan,
    /// Follows the running update again. It starts nothing.
    LookAgain,
    OpenLog,
    RestartAlfonso,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub label: &'static str,
    pub act: Act,
    pub main: bool,
}

/// The buttons, the main one last. `backup` is the box's tick; `log`
/// whether the run named a log to show.
pub fn buttons(page: &Page<'_>, run: Option<&Run>, backup: bool) -> Vec<Button> {
    let button = |label, act, main| Button { label, act, main };
    let close = button(CLOSE, Act::Close, false);
    match page {
        Page::Reading => vec![button(CANCEL, Act::Close, false)],
        Page::CantPlan(_) | Page::CutOff(CutOff { digest: None, .. }) => {
            vec![close, button(TRY_AGAIN, Act::ReadPlan, true)]
        }
        // Without room for the backup, the run says so before it changes
        // anything, and the new plan is shown.
        Page::CutOff(CutOff {
            digest: Some(digest),
            ..
        }) => vec![
            button(CANCEL, Act::Close, false),
            button(
                FINISH,
                Act::Start {
                    digest: digest.clone(),
                    backup: true,
                },
                true,
            ),
        ],
        Page::Review { plan, .. } => vec![
            button(CANCEL, Act::Close, false),
            button(
                if plan.asks { VERIFY } else { UPDATE },
                Act::Start {
                    digest: plan.digest.clone(),
                    backup: backup && plan.backup.possible,
                },
                true,
            ),
        ],
        Page::OutOfSight => vec![close, button(TRY_AGAIN, Act::LookAgain, true)],
        Page::TooOld
        | Page::UpToDate
        | Page::AllStay(_)
        | Page::Running
        | Page::NothingChanged { .. }
        | Page::Unseen => vec![close],
        Page::Updated => std::iter::once(close)
            .chain(
                run.is_some_and(Run::app_waits)
                    .then(|| button(super::settings::updates::RESTART, Act::RestartAlfonso, true)),
            )
            .collect(),
        Page::Partly | Page::Failed(_) => run
            .and_then(|run| run.state.log_path())
            .map(|_| button(SHOW_DETAILS, Act::OpenLog, false))
            .into_iter()
            .chain([close])
            .collect(),
    }
}

pub const START: &str = "update.start";

/// Starting an update, as a press names it to the input gate: exactly this
/// plan, with or without a backup.
pub fn start_operation(digest: &str, backup: bool) -> Operation {
    Operation {
        kind: START,
        target: digest.into(),
        choice: if backup { "backup" } else { "no_backup" }.into(),
    }
}
