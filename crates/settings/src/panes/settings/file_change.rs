//! A change someone made in a module's settings file outside this app. On a
//! computer where settings changes need approval, Subconscious doesn't let
//! such an edit take effect: it holds the edit as a change that waits, files
//! an approval card for it on the phone, and the module keeps its approved
//! settings until the change is approved, here or on the phone, or undone.
//!
//! This holds what the app knows of that change, which a read of
//! `config.status` and then `config.plan_get` gives, and the one write the
//! person has sent for it: Approve, which is `config.apply` of the plan and
//! asks for the computer's own check, or Undo the changes, which is
//! `config.revert` of the plan and writes the approved settings back into the
//! files. It also holds the words the Settings page, the review dialog and
//! the title bar's Approvals list say about it.
//!
//! File authorship is separate from the plan a person approves. In particular,
//! a command description isn't a reason for changing a setting.

use std::collections::{BTreeMap, BTreeSet};

use subc_client_rs::CallError;

use crate::gate::Operation;
use crate::panes::settings::state::SettingsState;
use crate::settings_card_approval::{Hidden, Plan, Said, hidden_sides};
use crate::wire::health::ModuleNames;
use crate::wire::maybe_sent;
use crate::wire::settings::authors::Attribution;
use crate::wire::settings::file_change::programs;
use crate::wire::settings::file_change::{
    ChangedFile, Loosened, NoCardCode, RefusedFile, WaitingProjectFile, capture_files,
    changed_files, loosened, refused_files, skipped_files,
};
use crate::wire::settings::safety::Direction;
use crate::wire::settings::{
    ChangedField, Field, Level, ModuleRow, PlanView, Status, refusal_sentence, said,
};

use super::review::{UNTOLD, change_label};
use super::{apply_label, module_own_name, module_title, text_of, words};

pub mod program_review;
pub mod writers;

/// Why the change can be reviewed here but did not reach another device.
pub(super) fn no_card_sentence(code: NoCardCode) -> &'static str {
    match code {
        NoCardCode::NoApprovingDevice => "No other device may approve this yet.",
        NoCardCode::OnlyThisComputer => "This can only be approved on this computer.",
        NoCardCode::TooManyChanges => "Too many changes for a phone. Review them here.",
    }
}

/// The button that approves the change. It opens the computer's own check.
pub const APPROVE: &str = "Approve";
/// The button that writes the approved settings back into the files.
pub const UNDO: &str = "Undo the changes";
const UNDO_ONE: &str = "Undo the change";
/// Undo the changes while Subconscious puts the approved settings back.
pub const UNDOING: &str = "Undoing\u{2026}";
/// Shows the whole of a reason that was cut.
pub const SHOW_ALL: &str = "Show all";
/// How many lines of a reason show before [`SHOW_ALL`].
pub const REASON_LINES: usize = 3;
/// Under a change that takes a protection away or makes it weaker.
pub const LOOSENS: &str = "Loosens a protection";
/// Labels for the two values, whether drawn or read aloud.
pub const BEFORE: &str = "Before";
pub const AFTER: &str = "After";
/// Under a change that adds a protection or makes it stronger, on a card that
/// asks the person to approve a plan. The review of a file change says nothing.
pub const TIGHTENS: &str = "Tightens a protection";
/// What changed where no setting's value is known to have.
pub(super) const A_FILE: &str = "Settings were changed outside Alfonso";
/// The button that reads the change again after a write was refused.
pub const REVIEW_AGAIN: &str = "Review again";
/// What the foot says while Approve waits for the computer's own check.
pub const CHECKING: &str = crate::panes::computer_check::WAITING;
/// Why Approve or Undo did nothing: a file changed again after the review.
pub const CHANGED_AGAIN: &str =
    "The settings were changed again after this review, so your answer didn’t count.";
/// What the review says while it reads the change.
pub const READING: &str = "Reading the change\u{2026}";
/// What a write whose reply never came says.
pub const NO_REPLY: &str = words::APPLY_NO_REPLY;
const INCOMPLETE_CAPTURE: &str = "This version of Alfonso can’t show all of this change. Run “ck config plan” in a terminal to read it.";

/// The note on a module's page while a change to its settings file waits.
/// These words never name the file: the person approves settings, and nothing
/// here asks them to open it.
pub const BANNER_TITLE: &str = "A change made outside Alfonso waits for approval";
/// The note's button, which opens the review.
pub const BANNER_REVIEW: &str = "Review\u{2026}";
/// What the mark beside a module in the list down the left says aloud.
pub const LIST_MARK: &str = "A change waiting";
/// What the title bar's Approvals list names the change's sender.
pub const ROW_WHO: &str = "Settings";
/// What kind of approval the Approvals list says the change is.
pub const ROW_KIND: &str = "Settings change";
/// Where the Approvals list's row takes the person.
pub const ROW_LINK: &str = "Review in Settings";

/// The words under the note's title, for the module named `module`.
pub fn banner_body(module: &str) -> String {
    format!(
        "{module} keeps the settings shown here until the change is approved, here or on your \
         phone."
    )
}

/// The note on a project's page of a module while its settings file holds a
/// change nobody approved.
pub const PROJECT_TITLE: &str = "A change for this project waits for approval";
/// The words under that title.
pub const PROJECT_BODY: &str = "It was made outside Alfonso and doesn\u{2019}t count yet: this page \
    shows what counts. To read and approve it, run \u{201C}ck config \
    plan\u{201D} in a terminal, then \u{201C}ck config apply\u{201D} with the code it gives. Or \
    set the value here.";

/// The words under the title on the page that counts everywhere.
pub const OF_PROJECTS_BODY: &str = "It doesn\u{2019}t count until then. Pick the project at the top \
    of this page to see how to approve it.";
const PROJECT_REVIEW_BODY: &str = "It was made outside Alfonso and doesn’t count yet: this page \
    shows what counts.";
const OF_PROJECTS_REVIEW_BODY: &str = "It doesn’t count until then.";

pub struct ProjectNote {
    pub title: String,
    pub body: &'static str,
    pub review: bool,
}

/// The note over module `module`'s page at `level` for the projects whose
/// settings files hold a change nobody approved: its title and its body. The
/// page that counts everywhere names those projects by `name_of`.
pub fn project_note(
    state: &SettingsState,
    files: &[WaitingProjectFile],
    module: &str,
    level: &Level,
    name_of: &dyn Fn(&str) -> Option<String>,
) -> Option<ProjectNote> {
    let rows = state.modules.as_ref().and_then(|rows| rows.as_ref().ok());
    let named = files.iter().filter(|file| file.module_id == module);
    let mut waiting: Vec<String> = rows
        .into_iter()
        .flat_map(|rows| &rows.projects)
        .filter(|row| row.module_id == module && row.status == Status::PendingProposal)
        .filter_map(|row| row.project_id.clone())
        .collect();
    for file in named.clone() {
        if !waiting.contains(&file.project_id) {
            waiting.push(file.project_id.clone());
        }
    }
    match level {
        Level::Project(project) if waiting.contains(project) => {
            let review = named.clone().any(|file| file.project_id == *project);
            Some(ProjectNote {
                title: PROJECT_TITLE.into(),
                body: if review {
                    PROJECT_REVIEW_BODY
                } else {
                    PROJECT_BODY
                },
                review,
            })
        }
        Level::User if !waiting.is_empty() => {
            let names = super::project_names(&waiting, name_of);
            let title = if waiting.len() == 1 {
                format!("A change for {names} waits for approval")
            } else {
                format!("Changes for {names} wait for approval")
            };
            let review = named.count() > 0;
            Some(ProjectNote {
                title,
                body: if review {
                    OF_PROJECTS_REVIEW_BODY
                } else {
                    OF_PROJECTS_BODY
                },
                review,
            })
        }
        _ => None,
    }
}

/// The line under a setting the waiting change touches, saying the value
/// its file holds now.
pub fn file_says(value: Option<&str>) -> String {
    match value {
        Some(value) => format!("A change to {value} waits for approval."),
        None => "Removing this value waits for approval.".into(),
    }
}

fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// Who made a waiting change and why. Everything in it is optional: a change
/// without it reads as one nobody is known to have made.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Origin {
    /// The Fonsos that changed something, in the order to name them.
    pub authors: Vec<Author>,
    /// How many changes came in since the change that waited before this one.
    /// None where that isn't known: then nobody can say what is new in the
    /// list, and the person opens the review anew.
    pub came_in: Option<usize>,
}

/// One Fonso that changed settings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Author {
    pub name: String,
    /// Its id, which finds its creature.
    pub agent: Option<String>,
    /// Why it made the changes, in its own words.
    pub reason: Option<String>,
    /// The settings it changed, by module id and path.
    pub changed: BTreeSet<(String, String)>,
}

/// The authors by name, as a sentence begins with them.
fn who(authors: &[Author]) -> Option<String> {
    Some(match authors {
        [] => return None,
        [one] => one.name.clone(),
        [one, other] => format!("{} and {}", one.name, other.name),
        more => format!("{} Fonsos", more.len()),
    })
}

/// "By Cedar", where somebody is known.
pub(super) fn by(authors: &[Author]) -> Option<String> {
    who(authors).map(|who| format!("By {who}"))
}

/// What the change is, as the review and the Approvals list title it.
fn title(authors: &[Author], settings: usize) -> String {
    match (who(authors), settings) {
        (Some(who), 0) => format!("{who} changed settings"),
        (Some(who), 1) => format!("{who} changed a setting"),
        (Some(who), n) => format!("{who} changed {n} settings"),
        (None, 0) => A_FILE.to_owned(),
        (None, 1) => "A setting was changed outside Alfonso".to_owned(),
        (None, n) => format!("{n} settings were changed outside Alfonso"),
    }
}

/// What the change means until somebody answers.
fn until_approved(settings: usize) -> &'static str {
    if settings > 1 {
        "They don\u{2019}t count until you approve them."
    } else {
        "It doesn\u{2019}t count until you approve it."
    }
}

/// Who hears of the answer.
fn told(authors: &[Author]) -> Option<String> {
    who(authors).map(|who| match authors.len() {
        1 => format!("{who} is told your answer."),
        2 => format!("{who} are told your answer."),
        _ => format!("The {who} are told your answer."),
    })
}

/// The line over a list that grew while the person had it open.
fn came_in(changes: usize) -> String {
    format!(
        "{} came in. Please look again.",
        plural(changes, "more change", "more changes")
    )
}

/// Which of the review's two writes a press asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Approve,
    Undo,
}

/// One write as it goes to Subconscious: the act, and the digest of the
/// plan the person reviewed. The digest is the request's identity: a retry
/// the person makes after a refusal sends this same request again, so
/// Subconscious only ever sees that one plan approved or undone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub act: Act,
    pub digest: String,
}

/// What a read of `config.status` and then `config.plan_get` found.
#[derive(Clone)]
pub enum Read {
    /// No change waits in the settings files.
    Nothing,
    /// The plan of the change that waits.
    Plan(Box<PlanView>),
    /// The read failed, in words for the person.
    Failed(String),
}

/// What Subconscious answered a write.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    /// Approved, or the approved settings were written back.
    Done,
    /// A file changed after the review was read, so nothing changed.
    Changed,
    /// The change no longer waits: approved elsewhere, undone or replaced.
    Gone,
    /// Undo the changes left these files as they were, each for its own
    /// reason.
    Files(Vec<RefusedFile>),
    /// Refused for another reason, in words for the person.
    Refused(String),
    /// The reply never came, so whether it was done is unknown.
    Lost,
}

/// How `config.apply` answered Approve. An answer that came but couldn't be
/// read reaches the app as `NotSent`, though the write may have been done, so
/// [`maybe_sent`] decides which failures are [`Answer::Lost`].
pub fn apply_answer(result: Result<(), &CallError>) -> Answer {
    match result {
        Ok(()) => Answer::Done,
        Err(CallError::Module(body)) if body.code == "config_changed_since_review" => {
            Answer::Changed
        }
        Err(CallError::Module(body)) if gone(&body.code) => Answer::Gone,
        Err(error) if maybe_sent(error) => Answer::Lost,
        Err(error) => Answer::Refused(said(error)),
    }
}

pub fn program_apply_answer(result: Result<(), &CallError>) -> Answer {
    match result {
        Err(CallError::Module(body)) if body.code == "plan_stale" => Answer::Changed,
        // The service's free-form text is not part of the program review:
        // it can contain a value the person hasn't chosen to show.
        Err(CallError::Module(body))
            if !matches!(
                body.code.as_str(),
                "config_changed_since_review" | "unknown_plan" | "plan_unknown"
            ) =>
        {
            Answer::Refused(
                refusal_sentence(&body.code)
                    .unwrap_or("CortexKit couldn’t approve this change.")
                    .into(),
            )
        }
        Err(error) if !maybe_sent(error) && !matches!(error, CallError::Module(_)) => {
            Answer::Refused("CortexKit couldn’t approve this change.".into())
        }
        _ => apply_answer(result),
    }
}

impl Waiting {
    pub fn applies_programs(&self) -> bool {
        self.review
            .as_ref()
            .and_then(|review| review.change.as_ref())
            .is_some_and(Change::reviews_programs)
    }
}

/// How `config.revert` answered Undo the changes, with a lost answer told as
/// [`apply_answer`] tells it. A refused file carries its
/// own reason, which is said as Subconscious gave it: a file left as it
/// was need not have changed again.
pub fn revert_answer(result: Result<(), &CallError>) -> Answer {
    match result {
        Ok(()) => Answer::Done,
        Err(CallError::Module(body)) => {
            let files = refused_files(body.detail.as_ref().and_then(|detail| detail.get("files")));
            if !files.is_empty() {
                Answer::Files(files)
            } else if gone(&body.code) {
                Answer::Gone
            } else if body.code == "config_changed_since_review" {
                Answer::Changed
            } else {
                Answer::Refused(refusal_sentence(&body.code).map_or_else(
                    || format!("CortexKit refused: {}", body.message),
                    str::to_owned,
                ))
            }
        }
        Err(error) if maybe_sent(error) => Answer::Lost,
        Err(error) => Answer::Refused(said(error)),
    }
}

/// `config.plan_get` and `config.revert` name a plan that no longer waits
/// one way, `config.apply` the other.
fn gone(code: &str) -> bool {
    matches!(code, "unknown_plan" | "plan_unknown" | "plan_stale")
}

/// The change that waits: its plan, and the files the plan's view groups it
/// by.
#[derive(Clone, PartialEq)]
pub struct Change {
    pub plan: PlanView,
    no_card_code: Option<NoCardCode>,
    attribution: Option<Attribution>,
    pub files: Vec<ChangedFile>,
    pub origin: Origin,
    /// The settings whose new value loosens a protection.
    loosened: Vec<Loosened>,
    /// The Approvals list's row for it.
    row: ApprovalRow,
    programs: Option<Box<Result<programs::Capture, programs::Incomplete>>>,
}

impl std::fmt::Debug for Change {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("Change")
            .field("digest", &self.plan.digest)
            .field("base_revision", &self.plan.base_revision)
            .field("reviews_programs", &self.reviews_programs())
            .finish_non_exhaustive()
    }
}

impl Change {
    fn new(plan: PlanView, files: Vec<ChangedFile>, origin: Origin) -> Self {
        let programs = programs::applies(&plan).then(|| Box::new(programs::read(&plan)));
        let files = match programs.as_deref() {
            Some(Ok(capture)) => capture.settings_files.clone(),
            Some(Err(_)) => programs::ordinary_files(&plan).unwrap_or_default(),
            None => files,
        };
        let mut change = Self {
            loosened: loosened(&plan),
            attribution: Attribution::from_plan(&plan),
            plan,
            no_card_code: None,
            files,
            origin,
            row: ApprovalRow::default(),
            programs,
        };
        let settings = change.settings().len();
        change.row = ApprovalRow {
            digest: change.plan.digest.clone(),
            question: change.programs().map_or_else(
                || title(&change.origin.authors, settings),
                program_review::title,
            ),
            about: until_approved(settings),
            agent: change.agent(),
        };
        change
    }

    fn programs(&self) -> Option<&programs::Capture> {
        self.programs.as_deref()?.as_ref().ok()
    }

    pub fn reviews_programs(&self) -> bool {
        self.programs.is_some()
    }

    pub fn program_title(&self) -> Option<&str> {
        self.reviews_programs().then_some(&self.row.question)
    }

    pub fn covers_program(&self, name: &str) -> bool {
        self.programs()
            .is_some_and(|capture| capture.programs.iter().any(|program| program.name == name))
    }

    fn same_review(&self, other: &Self) -> bool {
        self.plan.digest == other.plan.digest
            && self.plan.base_revision == other.plan.base_revision
            && self.programs == other.programs
    }

    /// The Fonso whose creature stands beside the title: the only one that
    /// changed something.
    fn agent(&self) -> Option<String> {
        match self.origin.authors.as_slice() {
            [only] => only.agent.clone(),
            _ => None,
        }
    }

    /// Who changed the setting at `path` of `module`, where several Fonsos
    /// changed something; one alone is named in the title.
    fn changed_by(&self, module: &str, path: &str) -> Option<String> {
        if self.origin.authors.len() < 2 {
            return None;
        }
        let changed: Vec<Author> = self
            .origin
            .authors
            .iter()
            .filter(|author| {
                author
                    .changed
                    .iter()
                    .any(|(id, at)| id == module && at == path)
            })
            .cloned()
            .collect();
        by(&changed)
    }

    fn loosens(&self, field: &ChangedField) -> bool {
        self.loosened.iter().any(|row| {
            row.module_id == field.module_id
                && row.path == field.path
                && row.project_id == field.project_id
        })
    }

    /// Whether `field` is for one project alone. A workspace file's value
    /// reaches every project that takes it, and is listed once for them all.
    fn one_project<'a>(&self, field: &'a ChangedField) -> Option<&'a str> {
        let project = field.project_id.as_deref()?;
        let shared = self.files.iter().any(|file| {
            file.layer == "workspace"
                && file.module_id == field.module_id
                && file.affected_projects.iter().any(|id| id == project)
        });
        (!shared).then_some(project)
    }

    /// The settings the change touches: one per module and path, however
    /// many projects take a workspace file's value.
    fn settings(&self) -> BTreeSet<(&str, &str)> {
        self.plan
            .fields
            .iter()
            .map(|field| (field.module_id.as_str(), field.path.as_str()))
            .collect()
    }

    /// The modules the change touches, in the order the plan's view lists
    /// their files, then any whose settings change without a file named.
    fn modules(&self) -> Vec<&str> {
        let mut modules: Vec<&str> = Vec::new();
        let named = self.files.iter().map(|file| file.module_id.as_str());
        let changed = self
            .plan
            .fields
            .iter()
            .map(|field| field.module_id.as_str());
        for module in named.chain(changed) {
            if !modules.contains(&module) {
                modules.push(module);
            }
        }
        modules
    }

    fn touches(&self, module: &str) -> bool {
        self.modules().contains(&module)
            || self.programs().is_some_and(|capture| {
                capture
                    .programs
                    .iter()
                    .any(|program| program.name == module)
            })
    }

    /// Whether the app has words for when each change takes effect. A
    /// change it can't say that of is never approved here: the person would
    /// approve without knowing when it takes effect.
    fn told(&self) -> bool {
        self.plan
            .fields
            .iter()
            .all(|field| apply_label(&field.apply, &field.module_id).is_some())
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Found {
    Nothing,
    Change(Box<Change>),
}

/// Why the open review's writes stopped, until the person reviews again.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Outcome {
    Changed,
    Gone,
    Lost,
    Files(Vec<RefusedFile>),
    Said(String),
}

#[derive(Clone, Copy)]
enum ReviewSource {
    Card,
    Capture { due: bool },
}

struct Review {
    source: ReviewSource,
    /// What the review shows and its writes act on: the change as it was
    /// read when the review opened or was read again. None once nothing
    /// waits.
    change: Option<Change>,
    /// The number of the list that shows. Another list has another one, so a
    /// press that began on a button of the last list never ends on one of
    /// this list.
    list: u64,
    /// How many changes came into the list since the person last pressed or
    /// opened it.
    came_in: usize,
    /// Waiting for a read before the change shows.
    awaiting: bool,
    outcome: Option<Outcome>,
    end_seen: bool,
}

struct Sent {
    request: Request,
    capture_list: Option<u64>,
    /// Once the reply was lost: the serial of the last read begun before.
    /// The write stays locked until a read begun after that answers.
    lost_after: Option<u64>,
}

/// The waiting change, the review of it and the write sent for it. One for
/// the whole app: every window shows the same change.
#[derive(Default)]
pub struct Waiting {
    /// The digest each module's row names for its waiting change.
    pending: BTreeMap<String, String>,
    due: bool,
    reading: Option<u64>,
    serial: u64,
    found: Option<Found>,
    failed: Option<String>,
    /// The approval feed changed before Settings told us whether the old
    /// file still waits. Keep its description, not its authority to write.
    checking_delivery: bool,
    project_files: Vec<WaitingProjectFile>,
    review: Option<Review>,
    /// Counts the lists the review has shown ([`Review::list`]).
    lists: u64,
    sent: Option<Sent>,
}

impl Waiting {
    pub fn project_files(&self) -> &[WaitingProjectFile] {
        &self.project_files
    }

    /// Only a current status reply can replace the last known list.
    pub fn take_project_files(&mut self, serial: u64, files: Vec<WaitingProjectFile>) -> bool {
        if self.reading != Some(serial) || self.project_files == files {
            return false;
        }
        self.project_files = files;
        true
    }

    /// Reads `config.status` and then `config.plan_get` again: the one
    /// place every reason to look again goes through. Returns whether a
    /// read was not already due.
    pub fn recheck(&mut self) -> bool {
        !std::mem::replace(&mut self.due, true)
    }

    /// A vanished card may mean a decision elsewhere, a replacement, or a
    /// file that still waits without a card. Only a *later* status can tell.
    pub fn delivery_changed(&mut self) {
        self.reading = None;
        self.checking_delivery = self.change().is_some();
        // Even if the same file comes back before the next frame, a press
        // begun on the earlier review must not finish on the new buttons.
        if let Some(review) = self.review.as_mut()
            && matches!(review.source, ReviewSource::Card)
        {
            self.lists += 1;
            review.list = self.lists;
        }
        self.recheck();
    }

    /// Takes the module rows a watch of the module list holds, after a
    /// resync (`resync`) or a change to one row. Reads again on a resync,
    /// and when a row's waiting change appears, changes or clears.
    pub fn take_rows(&mut self, rows: &[ModuleRow], resync: bool) -> bool {
        let pending: BTreeMap<String, String> = rows
            .iter()
            .filter(|row| row.project_id.is_none() && row.status == Status::PendingProposal)
            .filter_map(|row| Some((row.module_id.clone(), row.pending_plan.clone()?)))
            .collect();
        let changed = pending != self.pending;
        self.pending = pending;
        if changed || resync {
            self.recheck();
        }
        changed || resync
    }

    /// Starts the read that is due, if none is under way, and gives the
    /// serial its answer must carry.
    pub fn begin_read(&mut self) -> Option<u64> {
        if !self.due || self.reading.is_some() {
            return None;
        }
        self.due = false;
        self.serial += 1;
        self.reading = Some(self.serial);
        Some(self.serial)
    }

    /// Whether a read is due or under way.
    pub fn reading(&self) -> bool {
        self.due || self.reading.is_some()
    }

    /// Takes the answer of the read `serial`. An answer to a read that
    /// isn't the one under way is dropped.
    pub fn read_answered(&mut self, serial: u64, read: Read) -> bool {
        self.read_told(serial, read, Origin::default())
    }

    /// [`Self::read_answered`], with who made the change and why.
    pub fn read_told(&mut self, serial: u64, read: Read, origin: Origin) -> bool {
        self.finish_read(serial, read, origin, None)
    }

    /// Takes the plan and the delivery status from the same read.
    pub fn read_with_card_code(
        &mut self,
        serial: u64,
        read: Read,
        code: Option<NoCardCode>,
    ) -> bool {
        self.finish_read(serial, read, Origin::default(), code)
    }

    fn finish_read(
        &mut self,
        serial: u64,
        read: Read,
        origin: Origin,
        no_card_code: Option<NoCardCode>,
    ) -> bool {
        if self.reading != Some(serial) {
            return false;
        }
        self.reading = None;
        let found = match read {
            Read::Nothing => Ok(Found::Nothing),
            Read::Plan(plan) if programs::is_waiting_change(&plan) => Ok(Found::Change(Box::new(
                Change::new(*plan, Vec::new(), origin),
            ))),
            Read::Plan(plan) => match changed_files(&plan) {
                Ok(Some(files)) => Ok(Found::Change(Box::new(Change::new(*plan, files, origin)))),
                // A plan whose only changes sit in parts that don't run has
                // no file grouping to approve; its waiting parts still show.
                Ok(None) if plan.nothing_to_approve => Ok(Found::Change(Box::new(Change::new(
                    *plan,
                    Vec::new(),
                    origin,
                )))),
                // Only a capture of edits made in the files belongs in this
                // review.
                Ok(None) => Ok(Found::Nothing),
                Err(error) => {
                    crate::log_line!("settings: an unreadable waiting change: {error}");
                    Err(crate::wire::settings::lifecycle::UNREADABLE.to_owned())
                }
            },
            Read::Failed(why) => Err(why),
        };
        match found {
            Ok(mut found) => {
                if let Found::Change(change) = &mut found {
                    change.no_card_code = no_card_code;
                }
                self.failed = None;
                self.checking_delivery = false;
                self.found = Some(found);
            }
            // A failed read keeps what the last good one found, so a row the
            // person sees doesn't flicker away.
            Err(why) => self.failed = Some(why),
        }
        let unlocked = self
            .sent
            .as_ref()
            .is_some_and(|sent| sent.lost_after.is_some_and(|after| serial > after));
        // A failed check still holds the old change for display. It says
        // nothing about whether the lost write reached the service.
        if unlocked && self.failed.is_none() {
            self.sent = None;
        }
        if let Some(review) = &mut self.review
            && matches!(review.source, ReviewSource::Card)
            && review.awaiting
        {
            review.awaiting = false;
            review.outcome = self.failed.clone().map(Outcome::Said);
            review.change = match &self.found {
                Some(Found::Change(change)) => Some((**change).clone()),
                _ => None,
            };
            self.lists += 1;
            review.list = self.lists;
            review.end_seen = false;
            review.came_in = 0;
        } else {
            self.check_review();
        }
        true
    }

    /// Applying another plan can withdraw this file change. Never infer
    /// approval from its disappearance or put a replacement behind the
    /// buttons the person was about to press. A sent request has its own
    /// answer; check again when it releases the review.
    ///
    /// A list that is known to have only grown shows at once, with a line
    /// saying so. Its buttons are new ones, for the new list alone.
    fn check_review(&mut self) {
        let Some(review) = self.review.as_mut() else {
            return;
        };
        if !matches!(review.source, ReviewSource::Card) {
            return;
        }
        let Some(shown) = &review.change else { return };
        if self.sent.is_some() || matches!(review.outcome, Some(Outcome::Files(_))) {
            return;
        }
        if let Some(Found::Change(current)) = &self.found
            && current.plan.digest != shown.plan.digest
            && !current.reviews_programs()
            && !shown.reviews_programs()
            && let Some(more) = current.origin.came_in
        {
            self.lists += 1;
            review.list = self.lists;
            review.came_in += more;
            review.outcome = None;
            review.change = Some((**current).clone());
            return;
        }
        if matches!(review.outcome, Some(Outcome::Changed | Outcome::Gone)) {
            return;
        }
        match &self.found {
            Some(Found::Nothing) => {
                review.change = None;
                review.came_in = 0;
                review.outcome = Some(Outcome::Gone);
            }
            Some(Found::Change(current)) if !current.same_review(shown) => {
                review.came_in = 0;
                review.outcome = Some(if current.reviews_programs() || shown.reviews_programs() {
                    Outcome::Changed
                } else {
                    Outcome::Gone
                });
            }
            Some(Found::Change(current))
                if current.attribution != shown.attribution
                    || current.no_card_code != shown.no_card_code =>
            {
                // New information can rearrange the review without changing
                // the plan. A press begun on the old layout must not land on
                // a button in the new one.
                self.lists += 1;
                review.list = self.lists;
                review.end_seen = false;
                review.change = Some((**current).clone());
            }
            _ => {}
        }
    }

    /// The change that waits, as the last good read found it.
    pub fn change(&self) -> Option<&Change> {
        match &self.found {
            Some(Found::Change(change)) => Some(change),
            _ => None,
        }
    }

    /// Opens the review on the change as it was last read; before any read
    /// has answered, it reads first.
    pub fn open_review(&mut self) {
        if self.review.is_some() {
            return;
        }
        let awaiting = self.found.is_none();
        if awaiting {
            self.recheck();
        }
        self.lists += 1;
        self.review = Some(Review {
            source: ReviewSource::Card,
            change: self.change().cloned(),
            list: self.lists,
            came_in: 0,
            awaiting,
            outcome: None,
            end_seen: false,
        });
    }

    /// Capture has no card. Keep its plan in the dialog that asked for it.
    pub fn open_capture(&mut self) -> bool {
        if self.review.is_some() || self.project_files().is_empty() {
            return false;
        }
        self.lists += 1;
        self.review = Some(Review {
            source: ReviewSource::Capture { due: true },
            change: None,
            list: self.lists,
            came_in: 0,
            awaiting: true,
            outcome: None,
            end_seen: false,
        });
        true
    }

    pub fn begin_capture(&mut self) -> Option<u64> {
        let review = self.review.as_mut()?;
        let ReviewSource::Capture { due: true } = review.source else {
            return None;
        };
        review.source = ReviewSource::Capture { due: false };
        Some(review.list)
    }

    pub fn capture_answered(&mut self, list: u64, read: Read) -> bool {
        let Some(review) = self.review.as_mut() else {
            return false;
        };
        if !matches!(review.source, ReviewSource::Capture { due: false })
            || !review.awaiting
            || review.list != list
        {
            return false;
        }
        review.awaiting = false;
        match read {
            Read::Nothing => review.outcome = Some(Outcome::Gone),
            Read::Failed(why) => review.outcome = Some(Outcome::Said(why)),
            Read::Plan(plan) if programs::applies(&plan) => {
                review.change = Some(Change::new(*plan, Vec::new(), Origin::default()));
            }
            Read::Plan(plan) => match capture_files(&plan) {
                Ok(files) => review.change = Some(Change::new(*plan, files, Origin::default())),
                Err(error) => {
                    crate::log_line!("settings: cannot show the whole capture: {error}");
                    review.outcome = Some(Outcome::Said(INCOMPLETE_CAPTURE.into()));
                }
            },
        }
        true
    }

    /// Closes the review. A write already sent goes on: the computer's own
    /// check isn't stopped by closing the dialog, and the review shows it
    /// again when it opens.
    pub fn close_review(&mut self) -> bool {
        self.review.take().is_some()
    }

    pub fn review_open(&self) -> bool {
        self.review.is_some()
    }

    /// A late card must not replace the file under a press. A review opened
    /// from a project file has its own plan, not this personal file change.
    pub fn reviewing_change(&self) -> bool {
        self.review.as_ref().is_some_and(|review| {
            matches!(review.source, ReviewSource::Card)
                && review
                    .change
                    .as_ref()
                    .zip(self.change())
                    .is_some_and(|(shown, current)| shown.same_review(current))
        })
    }

    /// An unanswered Approve or Undo in Settings holds the matching approval
    /// card too, even if the person closes Settings during confirmation.
    pub fn awaiting_file_result(&self, plan: &Plan) -> bool {
        self.sent.as_ref().is_some_and(|sent| {
            sent.capture_list.is_none() && plan.has_digest(&sent.request.digest)
        })
    }

    pub fn capture_open(&self) -> bool {
        self.review
            .as_ref()
            .is_some_and(|review| matches!(review.source, ReviewSource::Capture { .. }))
    }

    /// Only a new read is allowed after losing both a write's answer and
    /// the check of it. Closing the window does not settle either one.
    fn failed_check(&self) -> Option<&str> {
        self.sent.as_ref()?.lost_after?;
        self.failed.as_deref()
    }

    /// Shows the change as the newest read found it, after a write was
    /// refused; waits for a read that is due or under way.
    pub fn review_again(&mut self) -> bool {
        let retry_read = self.failed_check().is_some()
            || (self.checking_delivery && !self.capture_open() && self.failed.is_some());
        let reading = self.reading() || retry_read;
        let change = self.change().cloned();
        let Some(review) = self.review.as_mut() else {
            return false;
        };
        if self.sent.is_some() && !retry_read {
            return false;
        }
        if matches!(review.source, ReviewSource::Capture { .. }) {
            if !retry_read && !review.awaiting {
                self.lists += 1;
                review.list = self.lists;
                review.end_seen = false;
                review.change = None;
                review.outcome = None;
                review.awaiting = true;
                review.source = ReviewSource::Capture { due: true };
            }
            return retry_read || review.awaiting;
        }
        review.outcome = None;
        if reading {
            review.awaiting = true;
        } else {
            review.change = change;
            self.lists += 1;
            review.list = self.lists;
            review.end_seen = false;
            review.came_in = 0;
        }
        true
    }

    /// Marks just the list whose last line a drawn frame put in sight.
    pub fn saw_end(&mut self, list: u64) -> bool {
        let Some(review) = self.review.as_mut() else {
            return false;
        };
        if review.list != list || review.end_seen {
            return false;
        }
        review.end_seen = true;
        true
    }

    pub fn reading_programs(&self) -> Option<u64> {
        let review = self.review.as_ref()?;
        (!review.awaiting
            && !review.end_seen
            && review.outcome.is_none()
            && review
                .change
                .as_ref()
                .is_some_and(|change| change.programs().is_some()))
        .then_some(review.list)
    }

    /// The write a press of `act` authorizes at the input gate, while the
    /// review shows a change it can take.
    pub fn operation(&self, act: Act) -> Option<Operation> {
        let review = self.review.as_ref()?;
        let change = review.change.as_ref()?;
        if review.awaiting
            || (self.checking_delivery && matches!(review.source, ReviewSource::Card))
            || (change.reviews_programs()
                && matches!(review.source, ReviewSource::Card)
                && (self.reading() || self.failed.is_some()))
            || self.sent.is_some()
            || matches!(&review.outcome, Some(outcome) if !matches!(outcome, Outcome::Said(_)))
            || match act {
                Act::Approve => {
                    (change.reviews_programs() && !review.end_seen)
                        || !can_approve(
                            change,
                            matches!(review.source, ReviewSource::Capture { .. }),
                        )
                }
                Act::Undo => !can_undo(
                    change,
                    matches!(review.source, ReviewSource::Capture { .. }),
                ),
            }
        {
            return None;
        }
        Some(operation(act, change))
    }

    /// Records the write a press sent, once the input gate let it through
    /// for exactly `operation`. Gives the request to send, at most once.
    pub fn send(&mut self, act: Act, operation: &Operation) -> Option<Request> {
        if self.operation(act).as_ref() != Some(operation) {
            return None;
        }
        let request = Request {
            act,
            digest: operation.target.clone(),
        };
        self.sent = Some(Sent {
            request: request.clone(),
            capture_list: self
                .review
                .as_ref()
                .filter(|review| matches!(review.source, ReviewSource::Capture { .. }))
                .map(|review| review.list),
            lost_after: None,
        });
        if let Some(review) = self.review.as_mut() {
            review.outcome = None;
            // The person has looked at the list with everything in it.
            review.came_in = 0;
        }
        Some(request)
    }

    /// The write that is sent and not answered yet.
    pub fn sending(&self) -> Option<&Request> {
        self.sent
            .as_ref()
            .filter(|sent| sent.lost_after.is_none())
            .map(|sent| &sent.request)
    }

    /// Every plan this review names: the change the last read found, the
    /// one its dialog shows, and the write it sent (answered or not). They
    /// are this review's own; the Settings pages' review neither approves
    /// nor drops them.
    pub fn named(&self) -> BTreeSet<String> {
        self.change()
            .into_iter()
            .chain(
                self.review
                    .as_ref()
                    .and_then(|review| review.change.as_ref()),
            )
            .map(|change| change.plan.digest.clone())
            .chain(self.sent.as_ref().map(|sent| sent.request.digest.clone()))
            .collect()
    }

    /// Takes Subconscious's answer to `request`. Returns whether the
    /// review closes: once the change is approved or undone, nothing is left
    /// to review.
    pub fn answered(&mut self, request: &Request, answer: Answer) -> bool {
        if self.sending() != Some(request) {
            return false;
        }
        let capture_list = self.sent.as_ref().and_then(|sent| sent.capture_list);
        if capture_list.is_some() {
            // Status may have been taken before the write finished, including
            // when only some files could be restored.
            self.reading = None;
            self.recheck();
        }
        // A read already in flight can still return the old plan. A newer
        // plan that has already arrived belongs to a different review.
        if capture_list.is_none() && matches!(answer, Answer::Done | Answer::Gone) {
            self.reading = None;
            if self
                .change()
                .is_some_and(|c| c.plan.digest == request.digest)
            {
                self.found = Some(Found::Nothing);
            }
            self.recheck();
        }
        let same_review = self
            .review
            .as_ref()
            .filter(|review| match review.source {
                ReviewSource::Card => capture_list.is_none(),
                ReviewSource::Capture { .. } => capture_list == Some(review.list),
            })
            .and_then(|r| r.change.as_ref())
            .is_some_and(|c| c.plan.digest == request.digest);
        let outcome = match answer {
            Answer::Done => {
                self.sent = None;
                if same_review {
                    self.review = None;
                }
                return same_review;
            }
            // The write may have been done: it stays locked until a read
            // begun after now says whether the change still waits.
            Answer::Lost => {
                let after = self.serial;
                self.failed = None;
                if let Some(sent) = self.sent.as_mut() {
                    sent.lost_after = Some(after);
                }
                self.recheck();
                if capture_list.is_some() {
                    Outcome::Lost
                } else {
                    Outcome::Said(NO_REPLY.into())
                }
            }
            Answer::Refused(why) => {
                self.sent = None;
                Outcome::Said(why)
            }
            Answer::Changed => {
                self.sent = None;
                self.recheck();
                Outcome::Changed
            }
            Answer::Gone => {
                self.sent = None;
                Outcome::Gone
            }
            Answer::Files(files) => {
                self.sent = None;
                self.recheck();
                Outcome::Files(files)
            }
        };
        if same_review && let Some(review) = self.review.as_mut() {
            review.outcome = Some(outcome);
        }
        self.check_review();
        false
    }
}

/// Whether `plan` has settings this review could approve or undo. False
/// when it says `nothing_to_approve` or names no changed field — which a
/// live reply also reads as before `subc-control` carries that member.
fn has_changes(plan: &PlanView) -> bool {
    !plan.nothing_to_approve && !plan.fields.is_empty()
}

fn has_review_changes(change: &Change, capture: bool) -> bool {
    change.reviews_programs()
        || has_changes(&change.plan)
        || (capture && !change.plan.nothing_to_approve && !change.files.is_empty())
}

/// Whether Approve may be offered for `change`: no refusal, something to
/// approve ([`has_changes`]), and words for when each change takes effect.
fn can_approve(change: &Change, capture: bool) -> bool {
    let programs_shown = !change.reviews_programs()
        || change.programs().is_some_and(|capture| {
            capture
                .programs
                .iter()
                .all(|program| !program.unchecked_file)
        });
    change.plan.can_apply()
        && !change.plan.nothing_to_approve
        && has_review_changes(change, capture)
        && change.told()
        && programs_shown
}

fn can_undo(change: &Change, capture: bool) -> bool {
    if change.reviews_programs() {
        !change.files.is_empty() && !change.plan.nothing_to_approve
    } else {
        has_review_changes(change, capture)
    }
}

fn waiting_part_lines(plan: &PlanView) -> Vec<String> {
    plan.waiting_modules
        .iter()
        .map(|part| part.message.clone())
        .collect()
}

/// What a press of `act` authorizes: exactly the plan of `change`.
fn operation(act: Act, change: &Change) -> Operation {
    let (kind, choice) = match act {
        Act::Approve => ("config.apply", APPROVE),
        Act::Undo => ("config.revert", undo_label(change)),
    };
    Operation {
        kind,
        target: change.plan.digest.clone(),
        choice: choice.into(),
    }
}

fn undo_label(change: &Change) -> &'static str {
    if !change.reviews_programs() && change.settings().len() == 1 {
        UNDO_ONE
    } else {
        UNDO
    }
}

/// What the review says when nothing waits any more.
pub fn gone_words() -> &'static str {
    refusal_sentence("unknown_plan").unwrap_or("This change is no longer waiting.")
}

/// One changed setting as the review lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The setting's title, or its path where the schema gives none.
    pub label: String,
    pub path: String,
    /// The approved value, which the change replaces.
    pub old: String,
    /// The value the file holds now.
    pub new: String,
    /// Whether `old` and `new` keep the files' own spelling and are shown in
    /// code letters.
    pub code: [bool; 2],
    /// When the change takes effect, where it isn't at once.
    pub takes_effect: Option<String>,
    /// The one project the change is for, where it is for one alone.
    pub place: Option<String>,
    /// Who made the change, where the changes listed have several authors.
    pub by: Option<String>,
    /// Matched before grouping, sorting or collapsing inherited values.
    pub writers: Option<crate::wire::settings::authors::Writers>,
    /// The change in the words its card has for it, with `label` the title
    /// that goes with them. `path`, `old` and `new` stay what the person
    /// approves, so a drawing that shows these keeps those in reach.
    pub worded: Option<Worded>,
    /// Whether the new value loosens a protection ([`LOOSENS`]).
    pub loosens: bool,
    /// Whether the new value tightens one ([`TIGHTENS`]).
    pub tightens: bool,
    /// The row read aloud.
    pub spoken: String,
}

impl Row {
    /// The setting's title, where its schema gives one.
    pub fn title(&self) -> Option<&str> {
        (self.label != self.path).then_some(&self.label)
    }
}

/// The two values of a change in a card's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worded {
    pub from: String,
    pub to: String,
    /// The change's place in the card's plan.
    pub at: usize,
}

/// One module's changes, under its name and its file's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub module_id: String,
    pub name: String,
    /// The module's icon, as the daemon's catalog names it.
    pub icon: Option<String>,
    /// The names of the module's files the change was made in.
    pub files: String,
    /// Full file paths when the review covers both personal and project files.
    pub file_lines: Vec<String>,
    pub rows: Vec<Row>,
}

/// A button of the review: its words, and what a press authorizes; none
/// while it is shown but can't be pressed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub label: &'static str,
    pub operation: Option<Operation>,
}

/// The review dialog's words and buttons.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewView {
    pub title: String,
    /// What the change means until it is approved, once one shows.
    pub about: Option<&'static str>,
    pub no_card: Option<&'static str>,
    /// The Fonso whose creature stands beside the title.
    pub agent: Option<String>,
    /// That the list grew while it was open.
    pub came_in: Option<String>,
    pub reasons: Vec<Reason>,
    pub groups: Vec<Group>,
    pub program_blocks: Vec<program_review::Block>,
    pub program_writers: Option<crate::wire::settings::authors::Writers>,
    pub program_review: bool,
    pub approve_name: Option<String>,
    pub read_to_end: bool,
    pub undo_note: Option<&'static str>,
    /// The service's sentences for parts that don't run whose changed
    /// settings this plan leaves out. Drawn quietly under `groups`, and
    /// alone (with no buttons, change cards or other lines) when nothing is
    /// left to approve: never approved by this review's Approve.
    pub waiting_parts: Vec<String>,
    /// The number of the list these buttons are for.
    pub list: u64,
    /// Who hears of the answer.
    pub told: Option<String>,
    /// A line in place of the changes: reading, or that nothing waits.
    pub notice: Option<String>,
    /// Why the last write did nothing, one line each.
    pub failures: Vec<String>,
    /// Why Approve isn't offered for a change the app can't fully say.
    pub untold: Option<&'static str>,
    /// What the foot says while a write waits for its answer.
    pub waiting: Option<&'static str>,
    pub undo: Option<Button>,
    pub approve: Option<Button>,
    /// Whether the review offers to read the change again instead.
    pub review_again: bool,
}

/// Why one Fonso made its changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reason {
    /// "Cedar's reason".
    pub heading: String,
    /// The Fonso's own words, in quotation marks.
    pub words: String,
}

/// The title bar's Approvals list's row for the change.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ApprovalRow {
    /// The plan's digest, which keeps the keyboard's place on the row.
    pub digest: String,
    pub question: String,
    pub about: &'static str,
    /// The Fonso whose creature stands beside it.
    pub agent: Option<String>,
}

/// The note on a module's page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Banner {
    pub title: &'static str,
    pub body: String,
    pub review: &'static str,
}

/// A module's name as Settings titles it, also for a module it doesn't list.
pub(super) fn module_name(state: &SettingsState, names: &ModuleNames, module: &str) -> String {
    super::module_row(state, module).map_or_else(
        || {
            names
                .display_name(module)
                // A setup review can arrive before either the module list
                // or the catalog. Keep known names readable on that first visit.
                .or_else(|| crate::module_names::plain(module))
                .map_or_else(|| module_own_name(module), str::to_owned)
        },
        |row| module_title(row, names),
    )
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn groups(
    change: &Change,
    state: &SettingsState,
    names: &ModuleNames,
    project_name: &dyn Fn(&str) -> Option<String>,
    capture: bool,
) -> Vec<Group> {
    let mut groups: Vec<Group> = change
        .modules()
        .into_iter()
        .map(|module| {
            let mut files: Vec<&str> = Vec::new();
            let named = change.files.iter().filter(|file| file.module_id == module);
            for file in named.clone().filter(|_| !capture) {
                let file = file_name(&file.path);
                if !files.contains(&file) {
                    files.push(file);
                }
            }
            let mut group = group(
                module,
                &change.plan.fields,
                files.join(", "),
                state,
                names,
                Listing::Files {
                    change,
                    project_name,
                    capture,
                },
            );
            if capture {
                group.file_lines = named
                    .map(|file| match file.project_id.as_deref() {
                        Some(project) if file.layer == "project" => {
                            let name = project_name(project).unwrap_or_else(|| "A project".into());
                            format!("{name} · {}", file.path)
                        }
                        _ => file.path.clone(),
                    })
                    .collect();
            }
            group
        })
        .collect();
    // What loosens a protection comes first, so it isn't found last, or not
    // at all, in a long list. The sorts keep every other order.
    for group in &mut groups {
        group.rows.sort_by_key(|row| !row.loosens);
    }
    groups.sort_by_key(|group| !group.rows.iter().any(|row| row.loosens));
    groups
}

/// The changes of a settings plan a card asks the person to approve, one
/// group per module in the order the plan first names it, as the review of
/// a settings file change lists them. A plan names no files.
///
/// Unlike there, the person approves exactly these rows, so each says which
/// project it is for, by the name `project_name` gives it, and no two are
/// ever listed as one. When a module's changes take effect is `plan`'s to
/// say, since they do so together. A change the card has words for in `said`,
/// at the same place as in `fields`, goes by them.
/// Only plans from this computer can use the schemas held here.
pub fn plan_groups(
    fields: &[ChangedField],
    said: &[Said],
    plan: Option<&Plan>,
    state: &SettingsState,
    names: &ModuleNames,
    project_name: &dyn Fn(&str) -> Option<String>,
    here: bool,
) -> Vec<Group> {
    let listing = Listing::Card {
        plan,
        said,
        project_name,
        page_words: false,
        schema_here: here,
    };
    module_groups(fields, listing, state, names)
}

/// The changes that count once the settings' protection is off, listed as
/// [`plan_groups`] lists a card's, with each value as its module's page says
/// it.
pub(super) fn waiting_groups(
    fields: &[ChangedField],
    state: &SettingsState,
    names: &ModuleNames,
    project_name: &dyn Fn(&str) -> Option<String>,
) -> Vec<Group> {
    let listing = Listing::Card {
        plan: None,
        said: &[],
        project_name,
        page_words: true,
        schema_here: true,
    };
    module_groups(fields, listing, state, names)
}

fn module_groups(
    fields: &[ChangedField],
    listing: Listing<'_>,
    state: &SettingsState,
    names: &ModuleNames,
) -> Vec<Group> {
    let mut modules: Vec<&str> = Vec::new();
    for field in fields {
        if !modules.contains(&field.module_id.as_str()) {
            modules.push(&field.module_id);
        }
    }
    modules
        .into_iter()
        .map(|module| group(module, fields, String::new(), state, names, listing))
        .collect()
}

/// Which review lists the changes, and what it adds to them.
#[derive(Clone, Copy)]
enum Listing<'a> {
    /// The review of a change made in the files.
    Files {
        change: &'a Change,
        project_name: &'a dyn Fn(&str) -> Option<String>,
        capture: bool,
    },
    /// A card's own plan.
    Card {
        plan: Option<&'a Plan>,
        /// What the card says of each change, by its place in the plan.
        said: &'a [Said],
        project_name: &'a dyn Fn(&str) -> Option<String>,
        /// Whether a switch says "On", as on its page, rather than the value
        /// the file holds.
        page_words: bool,
        schema_here: bool,
    },
}

/// A card's words for a value the settings service hides, such as which
/// saved key a setting uses, and for the new side where that is another one.
/// The phone's cards say the same.
pub(super) const HIDDEN: &str = "a hidden value";
pub(super) const OTHER_HIDDEN: &str = "a different hidden value";

/// `value` with each part the settings service hides named as hidden, so no
/// digest standing in for one is ever shown.
pub(super) fn veiled(value: &serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match value {
        Value::Object(members) if members.contains_key("redacted") => HIDDEN.into(),
        Value::Object(members) => members
            .iter()
            .map(|(name, value)| (name.clone(), veiled(value)))
            .collect(),
        Value::Array(items) => items.iter().map(veiled).collect(),
        other => other.clone(),
    }
}

/// When a card's change takes effect. What approving it restarts is said
/// too, since the person decides just that; a change that applies at once
/// says nothing.
fn card_takes_effect(apply: &str, module: &str) -> Option<String> {
    match apply {
        "live" => None,
        "module_restart" => Some(format!("{module} restarts to use it")),
        "daemon_restart" => {
            Some("Applies when CortexKit next restarts. Approving restarts nothing.".to_owned())
        }
        other => apply_label(other, module),
    }
}

/// The value a setting has while nothing sets it, on a card that asks the
/// person to approve taking a value away.
const DEFAULT: &str = "Default";

/// Whom a change is for, when that is one project alone.
pub(super) fn only_in(project: Option<String>) -> String {
    match project {
        Some(name) => format!("Only in {name}"),
        None => "Only in one project".into(),
    }
}

/// Module `module`'s changes among `fields`, under its name and `files`, as
/// `listing` lists them.
fn group(
    module: &str,
    fields: &[ChangedField],
    files: String,
    state: &SettingsState,
    names: &ModuleNames,
    listing: Listing<'_>,
) -> Group {
    let card = matches!(listing, Listing::Card { .. });
    let page_words = matches!(
        listing,
        Listing::Card {
            page_words: true,
            ..
        }
    );
    let of_card = |at: usize| match listing {
        Listing::Card { said, .. } => said.get(at).cloned().unwrap_or_default(),
        Listing::Files { .. } => Said::default(),
    };
    let changes = fields
        .iter()
        .enumerate()
        .filter(|(_, f)| f.module_id == module);
    // The card's words come with the name their module goes by.
    let name = changes
        .clone()
        .find_map(|(at, _)| of_card(at).words)
        .map_or_else(
            || module_name(state, names, module),
            |words| words.module_name,
        );
    let schema = if matches!(
        listing,
        Listing::Card {
            schema_here: false,
            ..
        }
    ) {
        None
    } else {
        state
            .schemas
            .get(module)
            .and_then(|schema| schema.as_ref().ok())
    };
    let mut rows: Vec<Row> = Vec::new();
    for (at, field) in changes {
        let Said {
            words,
            direction,
            writers,
        } = of_card(at);
        let (title, worded) = words.map_or((None, None), |words| {
            let (from, to) = (words.from, words.to);
            (Some(words.title), Some(Worded { from, to, at }))
        });
        let label = title
            .or_else(|| schema.and_then(|schema| change_label(schema, &field.path)))
            .unwrap_or_else(|| field.path.clone());
        let known: Option<&Field> =
            schema.and_then(|schema| super::editing::known_field(schema, &field.path));
        let hidden = hidden_sides(field.old.as_ref(), field.new.as_ref());
        let value =
            |value: Option<&serde_json::Value>, hidden: Option<Hidden>| match (value, card, hidden)
            {
                (_, true, Some(Hidden::One)) => (HIDDEN.to_owned(), false),
                (_, true, Some(Hidden::Different)) => (OTHER_HIDDEN.to_owned(), false),
                (None, true, None) => (DEFAULT.to_owned(), false),
                (Some(value), true, None) => page_words
                    .then(|| super::approval::page_words(value, known))
                    .flatten()
                    .unwrap_or_else(|| (text_of(&veiled(value)), false)),
                (Some(value), false, _) => super::approval::page_words(value, known)
                    .unwrap_or_else(|| (text_of(value), false)),
                (None, false, _) => (super::NOT_SET.to_owned(), false),
            };
        let (old, old_code) = value(field.old.as_ref(), hidden[0]);
        let (new, new_code) = value(field.new.as_ref(), hidden[1]);
        // A change that applies at once says nothing more.
        let (place, by, takes_effect, loosens) = match listing {
            Listing::Card {
                plan, project_name, ..
            } => {
                let together = plan.and_then(|plan| plan.takes_effect(module));
                (
                    field
                        .project_id
                        .as_deref()
                        .map(|project| only_in(project_name(project))),
                    None,
                    card_takes_effect(together.unwrap_or(&field.apply), &name),
                    direction == Some(Direction::Loosens),
                )
            }
            Listing::Files {
                change,
                project_name,
                capture,
            } => (
                (if capture {
                    field.project_id.as_deref()
                } else {
                    change.one_project(field)
                })
                .map(|project| only_in(project_name(project))),
                change.changed_by(module, &field.path),
                (field.apply != "live")
                    .then(|| apply_label(&field.apply, &name))
                    .flatten(),
                change.loosens(field),
            ),
        };
        let tightens = direction == Some(Direction::Tightens);
        let [from, to] = worded
            .as_ref()
            .map_or([&old, &new], |worded| [&worded.from, &worded.to]);
        let mut spoken = if card && worded.is_none() && label != field.path {
            format!("{label}, {}: {from} to {to}", field.path)
        } else {
            format!("{label}: {from} to {to}")
        };
        let protection = [loosens.then_some(LOOSENS), tightens.then_some(TIGHTENS)];
        for line in protection.into_iter().flatten().chain(
            [&by, &place, &takes_effect]
                .into_iter()
                .flatten()
                .map(String::as_str),
        ) {
            spoken.push_str(". ");
            spoken.push_str(line);
        }
        let row = Row {
            label,
            writers: match listing {
                Listing::Files { change, .. } => change
                    .attribution
                    .as_ref()
                    .and_then(|notes| writers::at(notes, at)),
                Listing::Card { .. } => writers,
            },
            path: field.path.clone(),
            old,
            new,
            code: [old_code, new_code],
            takes_effect,
            place,
            by,
            worded,
            loosens,
            tightens,
            spoken,
        };
        // A workspace file's value reaches each project that takes it: the
        // same change, listed once.
        if card || matches!(listing, Listing::Files { capture: true, .. }) || !rows.contains(&row) {
            rows.push(row);
        }
    }
    Group {
        module_id: module.to_owned(),
        name,
        icon: names.icon_name(module).map(str::to_owned),
        files,
        file_lines: Vec::new(),
        rows,
    }
}

impl Waiting {
    /// The review dialog's contents, while it is open.
    pub fn review(
        &self,
        state: &SettingsState,
        names: &ModuleNames,
        project_name: &dyn Fn(&str) -> Option<String>,
    ) -> Option<ReviewView> {
        let review = self.review.as_ref()?;
        let capture = matches!(review.source, ReviewSource::Capture { .. });
        let change = review.change.as_ref().filter(|_| !review.awaiting);
        let program_review = change.is_some_and(Change::reviews_programs);
        let programs = change.and_then(Change::programs);
        let authors = change.map_or(&[][..], |change| change.origin.authors.as_slice());
        let mut view = ReviewView {
            // Before a change shows, only what kind of approval it is.
            title: change.map_or_else(|| ROW_KIND.to_owned(), |change| change.row.question.clone()),
            about: change
                .filter(|change| !program_review || !change.files.is_empty())
                .map(|change| change.row.about),
            no_card: None,
            agent: change.and_then(|change| change.row.agent.clone()),
            came_in: (review.came_in > 0).then(|| came_in(review.came_in)),
            reasons: authors
                .iter()
                .filter_map(|author| {
                    let words = author.reason.as_deref()?.trim();
                    (!words.is_empty()).then(|| Reason {
                        heading: format!("{}\u{2019}s reason", author.name),
                        words: format!("\u{201c}{words}\u{201d}"),
                    })
                })
                .collect(),
            groups: change.map_or_else(Vec::new, |change| {
                groups(
                    change,
                    state,
                    names,
                    project_name,
                    capture || program_review,
                )
            }),
            program_blocks: programs.map_or_else(Vec::new, program_review::blocks),
            program_writers: change
                .filter(|_| program_review)
                .and_then(|change| change.attribution.as_ref()?.program_writers()),
            program_review,
            approve_name: programs.map(program_review::approve_name),
            read_to_end: false,
            undo_note: None,
            waiting_parts: Vec::new(),
            list: review.list,
            told: None,
            notice: None,
            failures: Vec::new(),
            untold: change
                .filter(|change| change.plan.can_apply() && !change.told())
                .map(|_| UNTOLD),
            waiting: None,
            undo: None,
            approve: None,
            review_again: false,
        };
        if review.awaiting {
            view.notice = Some(READING.into());
            return Some(view);
        }
        if let Some(why) = self.failed_check() {
            view.failures = vec![NO_REPLY.to_owned(), why.to_owned()];
            view.review_again = true;
            return Some(view);
        }
        if self.checking_delivery && !capture && self.sent.is_none() {
            if let Some(why) = &self.failed
                && !self.reading()
            {
                view.failures.push(why.clone());
                view.review_again = true;
            } else {
                view.notice = Some(READING.into());
            }
            return Some(view);
        }
        let Some(change) = change else {
            view.notice = Some(
                match &review.outcome {
                    Some(Outcome::Said(why)) => why.as_str(),
                    _ => gone_words(),
                }
                .to_owned(),
            );
            return Some(view);
        };
        if program_review
            && !capture
            && !self.reading()
            && let Some(why) = &self.failed
        {
            view.failures.push(why.clone());
            view.review_again = true;
            return Some(view);
        }
        if !capture && !program_review && !has_changes(&change.plan) {
            // The service keeps no plan here to approve or undo. Only its
            // sentences for what still waits in parts that don't run show.
            view.about = None;
            view.came_in = None;
            view.reasons = Vec::new();
            view.groups = Vec::new();
            view.told = None;
            view.notice = None;
            view.failures = Vec::new();
            view.untold = None;
            view.waiting = None;
            view.undo = None;
            view.approve = None;
            view.review_again = false;
            view.waiting_parts = waiting_part_lines(&change.plan);
            return Some(view);
        }
        view.waiting_parts = waiting_part_lines(&change.plan);
        if capture {
            view.waiting_parts
                .extend(skipped_files(&change.plan).into_iter().map(|file| {
                    let module = module_name(state, names, &file.module_id);
                    let mut name = match file.project_id.as_deref() {
                        Some(project) => format!(
                            "{module} · {}",
                            project_name(project).unwrap_or_else(|| "A project".into())
                        ),
                        None => module,
                    };
                    if !file.path.is_empty() {
                        name.push_str(" · ");
                        name.push_str(&file.path);
                    }
                    let reason = match file.code.as_str() {
                        "config_unavailable" => "This file’s folder couldn’t be reached.",
                        "project_registry_unavailable" => "The list of projects couldn’t be read.",
                        code => refusal_sentence(code).unwrap_or("This file couldn’t be read."),
                    };
                    format!("{name}: {reason}")
                }));
        }
        view.failures = match &review.outcome {
            None => Vec::new(),
            Some(Outcome::Changed) if program_review => vec![program_review::PLAN_CHANGED.into()],
            Some(Outcome::Changed) => vec![CHANGED_AGAIN.into()],
            Some(Outcome::Gone) => vec![gone_words().into()],
            Some(Outcome::Lost) => vec![NO_REPLY.into()],
            Some(Outcome::Said(why)) => vec![why.clone()],
            Some(Outcome::Files(files)) => files
                .iter()
                .map(|file| format!("{}: {}", file_name(&file.path), file.message))
                .collect(),
        };
        if program_review && programs.is_none() {
            view.untold = Some(INCOMPLETE_CAPTURE);
        }
        view.failures
            .extend(change.plan.refusals.iter().map(|refusal| {
                refusal_sentence(&refusal.code).map_or_else(
                    || {
                        if program_review {
                            INCOMPLETE_CAPTURE.into()
                        } else {
                            refusal.message.clone()
                        }
                    },
                    str::to_owned,
                )
            }));
        if matches!(
            review.outcome,
            Some(Outcome::Changed | Outcome::Gone | Outcome::Lost | Outcome::Files(_))
        ) {
            view.review_again = true;
            return Some(view);
        }
        if !has_review_changes(change, capture) {
            if view.waiting_parts.is_empty() {
                view.notice = Some(gone_words().into());
            }
            return Some(view);
        }
        view.no_card = change.no_card_code.map(no_card_sentence);
        view.told = told(authors);
        let sending = self.sent.as_ref().map(|sent| sent.request.act);
        view.waiting = match sending {
            Some(Act::Approve) => Some(CHECKING),
            _ => None,
        };
        let undo = can_undo(change, capture);
        if program_review {
            view.undo_note = if undo {
                Some(
                    if programs.is_some_and(|review| review.programs.is_empty()) {
                        program_review::MIXED_POLICY_UNDO
                    } else {
                        program_review::MIXED_UNDO
                    },
                )
            } else if let Some(programs) = programs {
                Some(if programs.policy_changed {
                    program_review::UNDO_POLICY
                } else {
                    program_review::UNDO_FILE
                })
            } else {
                None
            };
        }
        view.undo = undo.then(|| Button {
            label: if sending == Some(Act::Undo) {
                UNDOING
            } else {
                undo_label(change)
            },
            operation: self.operation(Act::Undo),
        });
        view.approve = can_approve(change, capture).then(|| Button {
            label: APPROVE,
            operation: self.operation(Act::Approve),
        });
        view.read_to_end = view.approve.is_some() && self.reading_programs().is_some();
        Some(view)
    }

    /// The file is the decision. When its card has reached this computer,
    /// Settings and Approvals open the same review. Until the card arrives
    /// (or if no device can receive one), the file has its own local review.
    pub fn decision<'a>(
        &'a self,
        cards: &'a crate::wire::consent::Approvals,
        now: i64,
    ) -> Option<Decision<'a>> {
        let change = self.change()?;
        let row = self.approval()?;
        let attached = cards.cards.values().find(|card| {
            card.state == "pending"
                && card.expires_at.is_none_or(|end| end > now)
                && cards.computer_of(&card.id).is_none()
                && card.plan.as_ref().is_some_and(|plan| {
                    if change.reviews_programs() {
                        plan.points_to_file_change(&row.digest, change.plan.base_revision)
                    } else {
                        plan.for_change(&row.digest, change.plan.base_revision)
                    }
                })
        });
        Some(match attached {
            Some(card) => Decision::Card(&card.id),
            None => Decision::File(row),
        })
    }

    /// The local change's summary, independent of how it can be answered.
    pub fn approval(&self) -> Option<&ApprovalRow> {
        self.change()
            .filter(|change| has_review_changes(change, false))
            .map(|change| &change.row)
    }

    /// The modules a waiting change touches, which the list down the left
    /// marks.
    pub fn modules(&self) -> BTreeSet<String> {
        self.modules_in_order().into_iter().collect()
    }

    /// Whether a waiting change with settings to approve touches `module`.
    pub fn touches(&self, module: &str) -> bool {
        self.change()
            .is_some_and(|change| has_review_changes(change, false) && change.touches(module))
    }

    /// The modules a waiting change touches, in the order its review lists
    /// them.
    pub fn modules_in_order(&self) -> Vec<String> {
        self.change().map_or_else(Vec::new, |change| {
            change.modules().into_iter().map(str::to_owned).collect()
        })
    }

    /// The note on `module`'s page, while a waiting change that can be
    /// approved touches it.
    pub fn banner(&self, module: &str, name: &str) -> Option<Banner> {
        self.change()
            .filter(|change| has_review_changes(change, false) && change.touches(module))
            .map(|_| Banner {
                title: BANNER_TITLE,
                body: banner_body(name),
                review: BANNER_REVIEW,
            })
    }

    /// The line under each setting of `module` the waiting change touches,
    /// by path, on a page of the level `level`: the person's own settings,
    /// a workspace's or a project's.
    pub fn marks(&self, module: &str, level: &Level) -> BTreeMap<String, String> {
        let Some(change) = self.change() else {
            return BTreeMap::new();
        };
        change
            .plan
            .fields
            .iter()
            .filter(|field| field.module_id == module)
            .filter(|field| match (level, field.project_id.as_deref()) {
                (Level::User, project) => project.is_none(),
                (Level::Project(id), Some(project)) => id == project,
                (Level::Workspace(id), Some(project)) => change.files.iter().any(|file| {
                    file.module_id == module
                        && file.workspace_id.as_deref() == Some(id.as_str())
                        && file.affected_projects.iter().any(|p| p == project)
                }),
                _ => false,
            })
            .map(|field| {
                (
                    field.path.clone(),
                    file_says(field.new.as_ref().map(text_of).as_deref()),
                )
            })
            .collect()
    }
}

pub enum Decision<'a> {
    Card(&'a str),
    File(&'a ApprovalRow),
}

#[cfg(test)]
#[path = "file_change_tests.rs"]
mod tests;
