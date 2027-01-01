//! The run: one row for each project's knowledge and for each chat, grouped
//! by project, each with its step in words and a chat's reported steps as
//! dots. A failed row stops alone with its reason, and with Try again where
//! that can help; the others go on. For a rejected name or tag, the row
//! offers the fields that Try again can replace. At the end each ready
//! Alfonso has Open, and so has a project that came without a chat, which
//! opens its memories.
//!
//! Under each Alfonso's name stands its role as the run reports it, never
//! as the Review page predicted: Prefrontal may make every pick a hire under a
//! head the project gained since. A hire's supervisor is named by the agent
//! id the run gives, or by its project's head row when it reports to a head
//! this import makes.

use std::collections::BTreeMap;

use crate::wire::import_run::{
    Brought, Converting, RetryFailure, Role, Row, RowKind, RowState, Run, RunState, Stopped,
};

use super::found::{ATTACHMENT_REASON, EXTERNAL_ATTACHMENT};
use super::{ChatRef, TRY_AGAIN, count, thousands};

pub const KNOWLEDGE: &str = "Knowledge";
pub const STARTING: &str = "Starting the import\u{2026}";
pub const AFTER: &str = "You can close this. The import goes on, and Import from Legacy Magic Context\u{2026} in Settings or Projects shows it again.";
pub const KNOWLEDGE_DONE: &str = "Memories, notes, primers and commits are in";
/// A project's knowledge is in, and Prefrontal gives no counts.
pub const HERE: &str = "Its memories and notes are here.";
pub const NOTHING_REMEMBERED: &str = "Nothing was remembered for this project.";
pub const READY: &str = "Ready";
pub const READY_ENDED: &str = "Ready \u{b7} its chat continues here";
pub const PICK_ANOTHER: &str = "Pick another name, then Try again.";
pub const PICK_ANOTHER_TAG: &str = "Pick another tag, then Try again.";
/// Making the Fonso waits for its persona's package, which this computer is
/// installing; nobody has to press anything.
pub const INSTALLING_PERSONA: &str = "Installing its persona first";
pub const WAITS: &str = "Waits its turn";
pub const WAITS_KNOWLEDGE: &str = "Waits for the project’s knowledge";
/// A hire's role while its supervisor's name can't be found.
pub const HIRE: &str = "Hire";
pub const HEAD_GONE: &str = "The project head was retired. Import this chat again.";
/// The code Prefrontal stops a row's `create` step with when another
/// Alfonso already holds its name; Try again may then carry a new one.
const NAME_CONFLICT: &str = "name_conflict";
const INVALID_NAME: &str = "invalid_name";
const INVALID_TAG: &str = "invalid_tag";
/// The code Prefrontal stops a hire with when the head it was to report to
/// was retired before the hire was made. The stop is final: the chat has to
/// be imported again.
const SUPERVISOR_GONE: &str = "import_supervisor_gone";
/// The code Prefrontal stops a row with when its persona's package couldn't
/// be installed. Its `detail.reason` says what stopped the install and its
/// `detail.package` names the package, with no version (the Catalog offers
/// its newest).
const PERSONA_INSTALL_FAILED: &str = "persona_install_failed";
/// The `persona_install_failed` reasons the Catalog can resolve: the person
/// gives trust to the publisher or picks or reviews the package there, then
/// comes back to Try again.
const CATALOG_REASONS: [&str; 5] = [
    "publisher_trust_required",
    "publisher_not_trusted",
    "hire_catalog_pick_required",
    "pick_invalid",
    "review_too_large",
];

/// A step as the row says it while it runs, and as its failure names it.
pub fn step_words(step: &str) -> (String, String) {
    let (running, failed) = match step {
        "knowledge" => (
            "Bringing memories and notes",
            "bring its memories and notes",
        ),
        "create" => ("Making the Fonso", "make the Fonso"),
        "scope" => ("Getting its folder ready", "get its folder ready"),
        "check" => ("Checking the chat", "check the chat"),
        "prepare" => ("Preparing the chat", "prepare the chat"),
        "install" => ("Copying the chat", "copy the chat"),
        "code_history" => ("Copying its undo history", "copy its undo history"),
        "history" => (
            "Bringing its Legacy Magic Context history",
            "bring its Legacy Magic Context history",
        ),
        "first_view" => ("Preparing its first view", "prepare its first view"),
        "adopt" => ("Starting it", "start it"),
        // A step this app doesn't know shows its own name.
        other => return (other.to_owned(), other.to_owned()),
    };
    (running.to_owned(), failed.to_owned())
}

/// A stop's reason in this app's words, by Prefrontal's code, or none for a
/// code it has none for: the row then reads "Couldn't ‹step›." with
/// Prefrontal's own sentence under it (see `why`). Name and tag stops have
/// sentences of their own (see `says`).
pub fn reason(stopped: &Stopped) -> Option<String> {
    match stopped.code.as_str() {
        "already_imported" => Some("another Fonso already continues this chat".into()),
        "unresolved_workspace" => Some("its project’s workspace couldn’t be found".into()),
        // The chat was put into another folder than the one it was made in,
        // and its program doesn't start it there.
        "session_moving" => Some("the program it runs in still looks for its old folder".into()),
        _ => None,
    }
}

/// A stop can have a code and a message without a reason this app can show.
pub const NO_REASON: &str =
    "Alfonso couldn’t explain why the import stopped. See the Alfonso log for details.";
const INTERRUPTED_CHAT: &str = "This chat was cut off on its way here. Try again.";

/// Under a row whose persona is from a publisher this computer doesn't trust.
pub const UNTRUSTED_PERSONA: &str = "This computer doesn’t trust the publisher of its persona yet. You can decide that in the Catalog.";
/// In place of a sentence that names the persona by its package.
pub const PERSONA_NOT_INSTALLED: &str = "Its persona couldn’t be installed.";

/// Whether the row stopped because its persona's publisher isn't trusted.
fn untrusted_persona(stop: &Stopped) -> bool {
    let reason = stop
        .detail
        .as_ref()
        .and_then(|detail| detail.reason.as_deref());
    stop.code == PERSONA_INSTALL_FAILED
        && matches!(
            reason,
            Some("publisher_trust_required" | "publisher_not_trusted")
        )
}

/// Whether `message` names a package, as in "@example/persona-writer". A
/// person knows the persona by its title, never by that name.
fn names_a_package(message: &str) -> bool {
    message.split_whitespace().any(|word| {
        word.trim_start_matches(|c: char| !c.is_alphanumeric() && c != '@')
            .strip_prefix('@')
            .is_some_and(|name| name.contains('/'))
    })
}

/// Whether `message` names a code in brackets, as in "This chat's import
/// stopped (not_found).". Prefrontal writes such a sentence when it has no
/// words for a stop, and it says nothing to a person.
fn names_a_code(message: &str, code: &str) -> bool {
    message.split('(').skip(1).any(|rest| {
        rest.split_once(')').is_some_and(|(inside, _)| {
            inside == code
                || (inside.contains('_')
                    && inside
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'))
        })
    })
}

/// Whether a chat stopped over an attachment that can't be imported.
fn stopped_over_attachment(row: &Row) -> bool {
    row.kind == RowKind::Chat
        && row.stopped.as_ref().is_some_and(|stop| {
            stop.code == "unsupported"
                && stop.detail.as_ref().and_then(|d| d.code.as_deref()) == Some(EXTERNAL_ATTACHMENT)
        })
}

/// The second line of a failed row: Prefrontal's own sentence for a stop this
/// app has no words for, but never one with a package's name in it. None for
/// every other row.
fn why(row: &Row, names: Supervisors) -> Option<String> {
    let stop = row
        .stopped
        .as_ref()
        .filter(|_| row.state == RowState::Failed)?;
    if stop.retry_model {
        return stop
            .detail
            .as_ref()
            .and_then(|detail| detail.model.as_ref())
            .zip(row.chat.as_ref())
            .map(|(model, chat)| {
                let program =
                    super::runner_of(&chat.harness).map_or(chat.harness.as_str(), |(_, runs)| runs);
                let model_name = (names.model_name)(program, model);
                let program = super::harness_words(program);
                match model.variant.as_deref() {
                    Some(effort) => {
                        let effort = crate::panes::model_dialog::Options::Effort.words(effort);
                        format!("{program} can’t use {model_name} with effort {effort}.")
                    }
                    None => format!("{program} can’t use {model_name}."),
                }
            })
            .or_else(|| {
                stop.message
                    .as_deref()
                    .map(|message| message.replace('\'', "’"))
            });
    }
    // The import creates the agent before copying the chat's summaries.
    // Agent Coordination can offer another try after an upgrade even if
    // the version that stopped the import marked this row as final.
    if row.kind == RowKind::Chat && row.failed() == Some("history") && stop.code == "list_mismatch"
    {
        let mut why =
            "The summaries don’t match the messages in this chat. The original chat is unchanged."
                .to_owned();
        if row.agent_id.as_deref().is_some_and(|id| !id.is_empty()) {
            why.push_str(" The Fonso stays.");
        }
        why.push_str(if offers_again(row) {
            " Try again continues from this step."
        } else {
            " This version of Agent Coordination can’t resume the import."
        });
        return Some(why);
    }
    let worded = matches!(
        stop.code.as_str(),
        NAME_CONFLICT | INVALID_NAME | INVALID_TAG | SUPERVISOR_GONE
    ) || reason(stop).is_some()
        || stopped_over_attachment(row)
        || super::programs::missing_of(row).is_some();
    if worded {
        return None;
    }
    if untrusted_persona(stop) {
        return Some(UNTRUSTED_PERSONA.into());
    }
    let message = stop.message.as_deref().map_or("", str::trim);
    // For this cause Prefrontal's sentence says only that the step failed,
    // which the row's first line says already.
    let repeats = stop
        .causes
        .first()
        .is_some_and(|cause| cause.code == "import_project_memories_stopped");
    Some(
        if message.is_empty() || repeats || names_a_code(message, &stop.code) {
            if row.kind == RowKind::Chat && stop.retryable == Some(true) {
                INTERRUPTED_CHAT.into()
            } else {
                NO_REASON.into()
            }
        } else if stop.code == PERSONA_INSTALL_FAILED && names_a_package(message) {
            PERSONA_NOT_INSTALLED.into()
        } else {
            message.to_owned()
        },
    )
}

/// Whether a failed row offers Try again: a row whose name is taken always
/// does, since a new name can help; a row whose supervisor was retired
/// never does; any other row unless Prefrontal marks its stop as not
/// retryable (a stop that doesn't say offers it).
fn offers_again(row: &Row) -> bool {
    row.state == RowState::Failed
        && row.stopped.as_ref().is_none_or(|stopped| {
            stopped.code == NAME_CONFLICT
                || (stopped.code != SUPERVISOR_GONE && stopped.retryable != Some(false))
        })
}

/// The persona package a failed row's "Open the Catalog" opens, when its
/// persona's install stopped for one of the reasons the Catalog resolves and
/// the stop names the package. Carried apart from `button` so Return and the
/// foot's hint keep meaning Try again.
fn catalog_package(row: &Row) -> Option<String> {
    if row.state != RowState::Failed {
        return None;
    }
    let stop = row.stopped.as_ref()?;
    if stop.code != PERSONA_INSTALL_FAILED {
        return None;
    }
    let detail = stop.detail.as_ref()?;
    let reason = detail.reason.as_deref()?;
    if !CATALOG_REASONS.contains(&reason) {
        return None;
    }
    named(detail.package.as_deref()).map(str::to_owned)
}

/// A stopped import can outlive the window that started it. Use the same
/// eligibility as the row buttons, including retries of project knowledge.
pub fn resumable(run: &Run) -> bool {
    run.state == RunState::Stopped && !run.import_id.is_empty() && run.rows.iter().any(offers_again)
}

pub fn resume_label(run: &Run, zone: crate::clock::Zone) -> String {
    let when = run.started_at_ms.and_then(|ms| zone.at(ms)).map_or_else(
        || "Stopped import".to_owned(),
        |d| d.format("%e %b %Y, %H:%M").to_string().trim().to_owned(),
    );
    let chats = run
        .rows
        .iter()
        .filter(|r| r.kind != RowKind::Project && r.state == RowState::Failed)
        .count();
    match chats {
        0 => format!("{when} · Project knowledge couldn’t be copied"),
        1 => format!("{when} · 1 chat failed"),
        _ => format!("{when} · {chats} chats failed"),
    }
}

/// Whether the row stopped because its supervisor was retired.
fn supervisor_gone(row: &Row) -> bool {
    row.state == RowState::Failed
        && row
            .stopped
            .as_ref()
            .is_some_and(|stopped| stopped.code == SUPERVISOR_GONE)
}

/// The fields Prefrontal lets a retry replace. Use the same rule for
/// drawing them and for ignoring edits left over from an earlier stop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RetryEdits {
    pub name: bool,
    pub tag: bool,
    pub model: bool,
}

fn retry_edits(row: &Row) -> RetryEdits {
    if row.kind != RowKind::Chat || !offers_again(row) {
        return RetryEdits::default();
    }
    let code = row.stopped.as_ref().map(|stop| stop.code.as_str());
    RetryEdits {
        name: matches!(code, Some(NAME_CONFLICT | INVALID_NAME)),
        tag: matches!(code, Some(NAME_CONFLICT | INVALID_NAME | INVALID_TAG)),
        model: row.stopped.as_ref().is_some_and(|stop| stop.retry_model),
    }
}

/// What a row's mark shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Pending,
    Running,
    Done,
    Failed,
}

/// One dot of a chat row's steps.
pub type Dot = Mark;

/// What a row's button does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Button {
    /// Opens the Alfonso, by id.
    Open(String),
    /// Opens the memories of the project, by id.
    Memories(String),
    TryAgain,
}

/// One row as the sheet draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub row: String,
    pub knowledge: bool,
    /// The step that installs a program before the import, which no row of
    /// the run stands for.
    pub program: bool,
    pub chat: Option<ChatRef>,
    pub agent: Option<String>,
    pub name: String,
    /// Under the name: "Head", "Reports to ‹name›" or "Hire". None for a
    /// project's knowledge and for a row whose supervisor was retired.
    pub role: Option<String>,
    pub tag: Option<String>,
    pub mark: Mark,
    pub says: String,
    /// Under what a failed row says: why it stopped, in the service's words.
    pub why: Option<String>,
    /// One dot per reported chat step; none for a project's knowledge.
    pub dots: Option<Vec<Dot>>,
    pub button: Option<Button>,
    /// The persona package the row's "Open the Catalog" button opens, when it
    /// has that second button beside `button`.
    pub catalog_package: Option<String>,
    pub retry_edits: RetryEdits,
}

/// One project's rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub name: String,
    pub lines: Vec<Line>,
}

/// The run as the sheet shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    /// "Importing · 1 of 7 done", or at the end how many Alfonsos are ready
    /// and how many projects without a chat are done.
    pub line: String,
    /// How much is done, from 0 to 1, while it runs.
    pub progress: Option<f32>,
    pub groups: Vec<Group>,
    pub ended: bool,
}

fn mark(state: &RowState) -> Mark {
    match state {
        RowState::Done => Mark::Done,
        RowState::Failed => Mark::Failed,
        RowState::Running => Mark::Running,
        RowState::Pending | RowState::Waiting | RowState::Other(_) => Mark::Pending,
    }
}

/// Older runs created a Fonso before checking the chat. Each run carries
/// its own order, including any steps this app doesn't yet know by name.
fn dots(row: &Row) -> Vec<Dot> {
    row.steps.iter().map(|step| mark(&step.state)).collect()
}

/// A row's name: its Alfonso's, or the knowledge's.
fn name(row: &Row) -> String {
    match row.kind {
        RowKind::Project => KNOWLEDGE.into(),
        _ => row.name.clone().unwrap_or_default(),
    }
}

/// Whether `row` is a project that came without a chat, for its memories
/// and notes.
pub(super) fn without_chats(row: &Row, rows: &[Row]) -> bool {
    row.kind == RowKind::Project
        && !rows
            .iter()
            .any(|one| one.kind != RowKind::Project && one.project_id == row.project_id)
}

/// What a project holds once its knowledge is in, also from before: "812
/// memories and 14 notes are here now.", of the counts Prefrontal gives, or [`HERE`] without any.
fn here(brought: Option<Brought>) -> String {
    let Brought { memories, notes } = brought.unwrap_or_default();
    if memories == Some(0) && notes == Some(0) {
        return NOTHING_REMEMBERED.into();
    }
    let some = |n: Option<u64>| n.filter(|n| *n > 0).map(|n| n as usize);
    match (some(memories), some(notes)) {
        (None, None) => HERE.into(),
        (memories, notes) => {
            let counted: Vec<String> = [
                memories.map(|n| count(n, "memory", "memories")),
                notes.map(|n| count(n, "note", "notes")),
            ]
            .into_iter()
            .flatten()
            .collect();
            let one = memories.unwrap_or(0) + notes.unwrap_or(0) == 1;
            format!(
                "{} {} here now.",
                counted.join(" and "),
                if one { "is" } else { "are" }
            )
        }
    }
}

/// What a row says.
fn says(row: &Row, rows: &[Row], ended: bool, names: Supervisors) -> String {
    match &row.state {
        RowState::Done
            if row.kind == RowKind::Project && (names.counts || without_chats(row, rows)) =>
        {
            here(row.brought)
        }
        RowState::Done if row.kind == RowKind::Project => KNOWLEDGE_DONE.into(),
        RowState::Done if ended => READY_ENDED.into(),
        RowState::Done => READY.into(),
        RowState::Failed => {
            if let Some(program) = super::programs::missing_of(row) {
                return super::programs::missing_words(program, (names.installable)(program));
            }
            if stopped_over_attachment(row) {
                // Retryability is independent of whether Create already ran.
                return match row.agent_id.as_deref() {
                    Some(id) if !id.is_empty() => {
                        format!("{ATTACHMENT_REASON} The Fonso was created and will stay.")
                    }
                    None if row.failed() == Some("prepare") => {
                        format!("{ATTACHMENT_REASON} No Fonso was created.")
                    }
                    _ => ATTACHMENT_REASON.into(),
                };
            }
            match row.stopped.as_ref().map(|stop| stop.code.as_str()) {
                Some(NAME_CONFLICT) => {
                    return format!(
                        "Another Fonso is already called {}.",
                        row.name.as_deref().unwrap_or_default()
                    );
                }
                Some(INVALID_NAME) => return "This name isn’t allowed.".into(),
                Some(INVALID_TAG) => return "This tag isn’t allowed.".into(),
                Some(SUPERVISOR_GONE) => {
                    return supervisor_last(row, rows, names).map_or_else(
                        || HEAD_GONE.into(),
                        |name| format!("{name} was retired. Import this chat again."),
                    );
                }
                _ => {}
            }
            let (_, step) = step_words(row.failed().unwrap_or("create"));
            match row.stopped.as_ref().and_then(reason) {
                Some(reason) => format!("Couldn’t {step}: {reason}."),
                None => format!("Couldn’t {step}."),
            }
        }
        RowState::Waiting | RowState::Pending => match row
            .waiting_on
            .as_ref()
            .and_then(|on| rows.iter().find(|one| one.row_id == *on))
        {
            Some(on) if on.kind == RowKind::Project => WAITS_KNOWLEDGE.into(),
            Some(on) => format!("Waits for {}", name(on)),
            None => WAITS.into(),
        },
        RowState::Running if row.installing => INSTALLING_PERSONA.into(),
        RowState::Running if row.converting.is_some() => converts(row.converting),
        RowState::Running | RowState::Other(_) => row
            .current()
            .map_or_else(String::new, |step| step_words(step).0),
    }
}

/// What a row says while its chat is converted: "Preparing the chat · 12,400
/// of 88,000 messages". Without counts, or for a chat with no messages, the
/// step alone.
fn converts(converting: Option<Converting>) -> String {
    let step = step_words("prepare").0;
    match converting.unwrap_or_default() {
        Converting {
            done: Some(done),
            all: Some(all @ 1..),
        } => format!(
            "{step} \u{b7} {} of {}",
            thousands(done.min(all)),
            count(all as usize, "message", "messages")
        ),
        _ => step,
    }
}

/// Where a run's rows find what the run itself doesn't hold: their
/// supervisors' names, by agent id, whether CortexKit can install a program,
/// and how this app's sheet stands. Only the supervisors the rows name are looked up.
#[derive(Clone, Copy)]
pub struct Supervisors<'a> {
    /// An Alfonso's name in the fleet as it stands now, by agent id.
    pub now: &'a dyn Fn(&str) -> Option<&'a str>,
    /// The last name this import saw for each id (see [`remember`]), which
    /// still names a supervisor the fleet dropped when it was retired.
    pub seen: &'a BTreeMap<String, String>,
    /// Whether CortexKit can install a program a stopped chat needs.
    pub installable: &'a dyn Fn(&str) -> bool,
    /// Whether the sheet takes projects without a chat. A project's row
    /// above its chats then counts what is there, as one without chats does.
    pub counts: bool,
    pub model_name: &'a dyn Fn(&str, &crate::wire::import_run::RetryModel) -> String,
}

/// A name that has words.
fn named(name: Option<&str>) -> Option<&str> {
    name.filter(|name| !name.trim().is_empty())
}

/// The head row of the project `row` belongs to, in this run.
fn head_row<'a>(row: &Row, rows: &'a [Row]) -> Option<&'a Row> {
    rows.iter().find(|one| {
        one.row_id != row.row_id
            && one.kind != RowKind::Project
            && one.role == Some(Role::Head)
            && one.project_id == row.project_id
    })
}

/// The name a hire's supervisor has now. A supervisor the run names by id
/// is looked up by that id only: in the fleet, else among the rows of this
/// run that made it. A hire the run names no supervisor for reports to its
/// project's head row.
fn supervisor_now<'o, 'r: 'o, 'n: 'o>(
    row: &Row,
    rows: &'r [Row],
    names: Supervisors<'n>,
) -> Option<&'o str> {
    match row.supervisor_agent_id.as_deref() {
        Some(id) => {
            let now: Option<&'o str> = named((names.now)(id));
            now.or_else(|| {
                rows.iter()
                    .filter(|one| one.agent_id.as_deref() == Some(id))
                    .find_map(|one| named(one.name.as_deref()))
            })
        }
        None => head_row(row, rows).and_then(|head| named(head.name.as_deref())),
    }
}

/// The name of the supervisor a stopped row says was retired: the fleet's
/// while it still holds that id, else the last name this import saw for it,
/// else as [`supervisor_now`] finds it.
fn supervisor_last<'o, 'r: 'o, 'n: 'o>(
    row: &Row,
    rows: &'r [Row],
    names: Supervisors<'n>,
) -> Option<&'o str> {
    let last: Option<&'o str> = row.supervisor_agent_id.as_deref().and_then(|id| {
        named((names.now)(id)).or_else(|| named(names.seen.get(id).map(String::as_str)))
    });
    last.or_else(|| supervisor_now(row, rows, names))
}

/// What stands under a chat row's name: its role as the run reports it.
fn role(row: &Row, rows: &[Row], names: Supervisors) -> Option<String> {
    if row.kind == RowKind::Project || supervisor_gone(row) {
        return None;
    }
    match row.role.as_ref()? {
        Role::Head => Some(super::setup::HEAD.into()),
        Role::Hire => Some(
            supervisor_now(row, rows, names)
                .map_or_else(|| HIRE.into(), |name| format!("Reports to {name}")),
        ),
        Role::Other(_) => None,
    }
}

/// Notes the name the fleet gives each supervisor the rows of `run` name by
/// id, as the last name seen for that id in this import, so a row whose
/// supervisor is retired later can still name it. `fleet` names an Alfonso
/// by id while the fleet holds it. Returns whether a name was new or
/// changed.
pub fn remember<'a>(
    seen: &mut BTreeMap<String, String>,
    run: &Run,
    fleet: impl Fn(&str) -> Option<&'a str>,
) -> bool {
    let mut changed = false;
    for id in run
        .rows
        .iter()
        .filter_map(|row| row.supervisor_agent_id.as_deref())
    {
        if let Some(name) = named(fleet(id))
            && seen.get(id).map(String::as_str) != Some(name)
        {
            seen.insert(id.to_owned(), name.to_owned());
            changed = true;
        }
    }
    changed
}

/// The run's rows, grouped by project in the order the run first names
/// each project, each project's knowledge first, then its head, then its
/// hires in the run's order. `projects` names each project by id, and
/// `names` each supervisor by agent id.
pub fn view(run: &Run, projects: &BTreeMap<String, String>, names: Supervisors) -> View {
    let ended = run.state.ended();
    // While CortexKit can't install the program a chat needs, trying again
    // can only stop at the same place.
    let offers_again = |row: &Row| {
        offers_again(row)
            && super::programs::missing_of(row).is_none_or(|program| (names.installable)(program))
    };
    let mut order: Vec<Option<&str>> = Vec::new();
    for row in &run.rows {
        let project = row.project_id.as_deref();
        if !order.contains(&project) {
            order.push(project);
        }
    }
    let rank = |row: &Row| match (&row.kind, &row.role) {
        (RowKind::Project, _) => 0,
        (_, Some(Role::Head)) => 1,
        _ => 2,
    };
    let groups = order
        .into_iter()
        .map(|project| {
            let mut rows: Vec<&Row> = run
                .rows
                .iter()
                .filter(|row| row.project_id.as_deref() == project)
                .collect();
            rows.sort_by_key(|row| rank(row));
            let lines = rows
                .into_iter()
                .map(|row| {
                    let button = match &row.state {
                        RowState::Done if row.kind != RowKind::Project => {
                            row.agent_id.clone().map(Button::Open)
                        }
                        // With nothing remembered there is no page to see.
                        RowState::Done
                            if without_chats(row, &run.rows)
                                && here(row.brought) != NOTHING_REMEMBERED =>
                        {
                            row.project_id.clone().map(Button::Memories)
                        }
                        RowState::Failed if offers_again(row) => Some(Button::TryAgain),
                        _ => None,
                    };
                    Line {
                        row: row.row_id.clone(),
                        knowledge: row.kind == RowKind::Project,
                        program: false,
                        chat: row.chat.clone(),
                        agent: row.agent_id.clone(),
                        name: name(row),
                        role: role(row, &run.rows, names),
                        tag: row.tag.clone(),
                        mark: mark(&row.state),
                        says: says(row, &run.rows, ended, names),
                        why: why(row, names),
                        dots: (row.kind != RowKind::Project).then(|| dots(row)),
                        button,
                        catalog_package: catalog_package(row),
                        retry_edits: retry_edits(row),
                    }
                })
                .collect();
            Group {
                name: project
                    .and_then(|id| projects.get(id).cloned())
                    .unwrap_or_else(|| "A project".into()),
                lines,
            }
        })
        .collect();
    let total = run.rows.len();
    let done = run
        .rows
        .iter()
        .filter(|row| row.state == RowState::Done)
        .count();
    let (line, progress) = if ended {
        let alfonsos = run
            .rows
            .iter()
            .filter(|row| row.kind != RowKind::Project)
            .count();
        let ready = run
            .rows
            .iter()
            .filter(|row| row.kind != RowKind::Project && row.state == RowState::Done)
            .count();
        // A failed row Try again can't help is counted apart, so the line
        // never asks for a Try again the row doesn't offer.
        let failed = |again: bool| {
            run.rows
                .iter()
                .filter(|row| row.state == RowState::Failed && offers_again(row) == again)
                .count()
        };
        let (again, lost) = (failed(true), failed(false));
        let whole = (again, lost) == (0, 0);
        // Projects that came without a chat are counted beside the Alfonsos.
        let alone = || run.rows.iter().filter(|row| without_chats(row, &run.rows));
        let projects = alone().count();
        let done = alone().filter(|row| row.state == RowState::Done).count();
        // Where none of them is done, what the line says of the failures
        // says it of them, too.
        let says = projects > 0 && (alfonsos == 0 || done > 0);
        let projects_line = says.then(|| {
            let noun = match (alfonsos > 0, projects) {
                (false, 1) => "project is",
                (false, _) => "projects are",
                (true, 1) => "more project is",
                (true, _) => "more projects are",
            };
            if whole && alfonsos == 0 && projects == 2 {
                format!("Both {noun} done")
            } else if whole {
                let all = if alfonsos == 0 && projects > 2 {
                    "All "
                } else {
                    ""
                };
                format!("{all}{projects} {noun} done")
            } else {
                format!("{done} of {projects} {noun} done")
            }
        });
        let join = |fonsos: String| match &projects_line {
            Some(projects) if alfonsos == 0 => projects.clone(),
            Some(projects) => format!("{fonsos} \u{b7} {projects}"),
            None => fonsos,
        };
        let line = match (again, lost) {
            (0, 0) if alfonsos == 1 => join("1 Fonso is ready".into()),
            (0, 0) => join(format!("All {alfonsos} Fonsos are ready")),
            _ => {
                let mut line = join(format!(
                    "{ready} of {alfonsos} {} ready",
                    if alfonsos == 1 {
                        "Fonso is"
                    } else {
                        "Fonsos are"
                    }
                ));
                if again > 0 {
                    let needs = if again == 1 { "needs" } else { "need" };
                    line.push_str(&format!(" \u{b7} {again} {needs} Try again"));
                }
                if lost > 0 {
                    line.push_str(&format!(" \u{b7} {lost} couldn’t come"));
                }
                line
            }
        };
        (line, None)
    } else {
        (
            format!("Importing \u{b7} {done} of {total} done"),
            Some(if total == 0 {
                0.
            } else {
                done as f32 / total as f32
            }),
        )
    };
    View {
        line,
        progress,
        groups,
        ended,
    }
}

/// Try again on a stopped row, keeping only allowed replacements and
/// returning the operation its one press authorises.
pub fn retry(
    import: &str,
    row: &Row,
    name: Option<&str>,
    tag: Option<&str>,
    original: Option<&crate::wire::import_run::RetryModel>,
    picked: Option<&crate::wire::import_run::RetryModel>,
) -> Option<(crate::gate::Operation, crate::wire::agent_details::Request)> {
    if !offers_again(row) {
        return None;
    }
    let edits = retry_edits(row);
    let name = name.map(str::trim).filter(|name| {
        edits.name && Some(*name) != row.name.as_deref() && crate::panes::hire::name_fits(name)
    });
    let tag = tag.map(str::trim).filter(|tag| {
        edits.tag && (1..=256).contains(&tag.len()) && Some(*tag) != row.tag.as_deref()
    });
    let model = picked.filter(|model| edits.model && Some(*model) != original);
    let request = crate::wire::import_run::retry(import, &row.row_id, name, tag, model);
    Some((request.operation(), request))
}

/// What a row says while a read finds out what became of its Try again, whose
/// answer got lost.
pub const CHECKING: &str = "Checking whether it goes on\u{2026}";

/// What a refused Try again says in its row. The server's message is not
/// written for the sheet, so choose the sentence by code.
pub fn retry_words(failure: &RetryFailure) -> &'static str {
    let code = match failure {
        RetryFailure::Refused { code, .. } => code.as_str(),
        RetryFailure::Unanswered => "",
    };
    match code {
        "import_in_progress" => {
            "An import is already running. Wait for it to finish, then try again."
        }
        "import_not_found" => "This import couldn’t be found.",
        "row_not_found" => "This chat isn’t in the import any more.",
        "row_not_failed" => "That row hasn’t stopped, so there’s nothing to try again.",
        "row_not_retryable" => "That row stopped for a reason trying again can’t fix.",
        "name_not_allowed" => "You can’t change the name for this retry.",
        "tag_not_allowed" => "You can’t change the tag for this retry.",
        "model_not_allowed" => {
            "Another model can only be chosen when the chat’s program didn’t start."
        }
        "operator_required" => "Only the desktop app on this computer can import chats.",
        _ => "Try again didn’t go through. Try again in a moment.",
    }
}

/// What the foot says Return does on the run's page: while the run goes
/// on, a failed row's Try again comes first; once it has ended, a ready
/// row's Open does.
pub fn foot_return(view: &View) -> Option<&'static str> {
    let lines = || view.groups.iter().flat_map(|group| &group.lines);
    let open =
        || lines().find(|line| matches!(line.button, Some(Button::Open(_) | Button::Memories(_))));
    let again = || lines().find(|line| line.button == Some(Button::TryAgain));
    let first = if view.ended {
        open().or_else(again)
    } else {
        again().or_else(open)
    };
    first.and_then(return_does)
}

/// What Return does on a row, as the foot names it.
pub fn return_does(line: &Line) -> Option<&'static str> {
    match line.button {
        Some(Button::Open(_) | Button::Memories(_)) => Some(super::OPEN_ALFONSO),
        Some(Button::TryAgain) => Some(TRY_AGAIN),
        None => None,
    }
}
