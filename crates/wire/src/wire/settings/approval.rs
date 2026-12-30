//! What Subconscious says about settings approval: whether a person's
//! approval is needed before a settings file or a program file is used
//! (`config.status`), whether this Subconscious keeps updates working while
//! it is on (`config.program_check` without modules), what an update brought
//! to a module's settings (`notes`), and the review of turning it on or off
//! (`config.stamp`, `config.unstamp`). One decoder reads each reply, whether
//! it is one recorded under `fixtures/` or a live one.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer};
use serde_json::Value;
use subc_control::config::{ConfigControlResponse, ConfigDifference, ConfigStatus};

use super::file_change::NoCardCode;
use super::{ChangedField, FileError, PlanView, member, optional, reencoded};

/// What an update did to one setting, in Subconscious's own sentence.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Note {
    /// What kind of note it is ([`Note::kind`]). Open: more can follow.
    pub code: String,
    /// A finished sentence for the person.
    pub message: String,
    /// The setting's JSON pointer.
    pub path: String,
    /// The module's version that brought it. Absent where the note isn't
    /// about one version, which the tag beside a new setting then leaves out.
    #[serde(default)]
    pub version: Option<String>,
    /// The value the new version suggests instead of the one that stays.
    /// Absent on every other note, and where the version suggests none.
    #[serde(default)]
    pub suggested: Option<Value>,
}

/// The notes this app does something with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteKind {
    /// The value from before the update stays, and the version suggests
    /// another.
    Kept,
    /// The version brought the setting.
    New,
    /// The version doesn't take the value from before any more.
    Replaced,
    /// A line in the person's settings file that isn't used before it is
    /// approved.
    Waiting,
    /// A note from a newer Subconscious: its sentence is shown, and nothing
    /// is offered for it.
    Other,
}

impl Note {
    pub fn kind(&self) -> NoteKind {
        match self.code.as_str() {
            "kept" => NoteKind::Kept,
            "new" => NoteKind::New,
            "replaced" => NoteKind::Replaced,
            "waiting" => NoteKind::Waiting,
            _ => NoteKind::Other,
        }
    }
}

/// The notes of a `config.show` reply or of one module in `config.status`.
/// One that can't be read is left out: the settings themselves still show.
pub(super) fn notes<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Note>, D::Error> {
    Ok(readable(Vec::<Value>::deserialize(deserializer)?))
}

fn readable(rows: Vec<Value>) -> Vec<Note> {
    rows.into_iter()
        .filter_map(|row| match serde_json::from_value(row) {
            Ok(note) => Some(note),
            Err(error) => {
                crate::log_line!("settings: skipping an unreadable note: {error}");
                None
            }
        })
        .collect()
}

/// A module whose program file Subconscious won't start as it is now.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct WaitingProgram {
    pub module_id: String,
    /// Why, as a code. Open: more can follow.
    pub code: String,
    /// Why, as a finished sentence for the person.
    pub message: String,
}

impl WaitingProgram {
    /// Whether it waits for the person's approval of the program file.
    /// Another code, such as a version that was withdrawn, has another
    /// remedy, which its sentence names.
    pub fn needs_approval(&self) -> bool {
        self.code == NEEDS_APPROVAL
    }
}

/// The code of a program file that no signed release list names.
pub const NEEDS_APPROVAL: &str = "needs_approval";

/// A module's settings file that can't be read now.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct UnreadableFile {
    pub module_id: String,
    /// The project whose file it is. Absent for the person's own file.
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(flatten)]
    pub error: FileError,
}

/// What `config.status` says of settings approval.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ApprovalStatus {
    /// Whether approval is on. None when Subconscious names a state this app
    /// doesn't know, which is then not known rather than guessed.
    pub on: Option<bool>,
    /// A file edit can be waiting without a card or a reviewable plan.
    /// The count is of proposals, not individual settings.
    pub waiting_without_card: Option<u64>,
    /// Why the service sent no card, if it gives a code this app knows.
    pub no_card_code: Option<NoCardCode>,
    /// When it was turned on or off. None where the service doesn't say.
    pub since_ms: Option<i64>,
    /// Whether the service says that it was never turned on or off here. A
    /// service that says nothing of when doesn't say this either.
    pub never_changed: bool,
    pub waiting_programs: Vec<WaitingProgram>,
    /// What updates did to each module's settings, by module id, without the
    /// new settings.
    pub notes: BTreeMap<String, Vec<Note>>,
    pub unreadable: Vec<UnreadableFile>,
}

/// The status's own member about approval, which a later service sends.
#[derive(Deserialize)]
struct Approval {
    on: bool,
    /// Null, or absent, when the service doesn't know when it was changed.
    #[serde(default)]
    since_ms: Option<i64>,
}

/// `config.status` as the typed call reads it.
pub fn approval_of(status: ConfigStatus) -> Result<ApprovalStatus, serde_json::Error> {
    // The published types leave `setting_notes` out, so a status read through
    // them has no notes until they carry it.
    decode_approval(&reencoded(&ConfigControlResponse::Status { status }))
}

/// A `config.status` reply body: `{"op": "config.status", "status": {...}}`.
pub fn decode_approval(body: &[u8]) -> Result<ApprovalStatus, serde_json::Error> {
    let reply: Value = serde_json::from_slice(body)?;
    let status: Value = member(&reply, "status")?;
    let state: String = member(&status, "state")?;
    // Absent from a service that doesn't say since when; `state` then tells
    // alone whether approval is on.
    let approval: Option<Approval> = optional(&status, "approval")?;
    let has_card = optional::<String>(&status, "pending_settings_card")?.is_some();
    let waiting_without_card = match optional::<String>(&status, "pending_settings_card_reason")? {
        Some(why) if !has_card && !why.trim().is_empty() => {
            optional::<u64>(&status, "pending_proposals")?.filter(|count| *count > 0)
        }
        _ => None,
    };
    Ok(ApprovalStatus {
        waiting_without_card,
        no_card_code: NoCardCode::from_status(&status, has_card)?,
        on: match (&approval, state.as_str()) {
            (Some(approval), _) => Some(approval.on),
            (None, "stamped") => Some(true),
            (None, "unstamped") => Some(false),
            (None, _) => None,
        },
        never_changed: approval
            .as_ref()
            .is_some_and(|approval| approval.since_ms.is_none()),
        since_ms: approval.and_then(|approval| approval.since_ms),
        // Absent when no program waits, and from an older Subconscious.
        waiting_programs: optional(&status, "waiting_programs")?.unwrap_or_default(),
        // Absent when no update left a note, and from an older Subconscious.
        notes: optional::<BTreeMap<String, Vec<Value>>>(&status, "setting_notes")?
            .unwrap_or_default()
            .into_iter()
            .map(|(module, rows)| (module, readable(rows)))
            .collect(),
        // Absent when every file reads.
        unreadable: optional(&status, "file_errors")?.unwrap_or_default(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Stopped {
    pub code: String,
    /// A finished sentence for the person.
    pub message: String,
}

/// Which of the two plans a review of settings approval is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    On,
    Off,
}

/// Whether `plan` is the plan that turns approval `turn`, by the operation
/// its digest covers. Any other plan must never be offered under those
/// words.
pub fn turns(plan: &PlanView, turn: Turn) -> bool {
    apply_plan(plan)
        .and_then(|plan| plan.get("operation"))
        .and_then(Value::as_str)
        == Some(match turn {
            Turn::On => "stamp",
            Turn::Off => "unstamp",
        })
}

fn changeset(plan: &PlanView) -> Option<&Value> {
    plan.raw.pointer("/plan/changeset")
}

fn apply_plan(plan: &PlanView) -> Option<&Value> {
    changeset(plan)?.get("apply_plan")
}

/// A missing comparison is not a clean installation. In that case the full
/// review must stay in sight, including any differences we can still read.
pub struct Installation {
    pub compared: bool,
    pub level: Option<super::safety::SafetyLevel>,
    pub differences: Vec<ConfigDifference>,
}

pub fn installation(plan: &PlanView) -> Installation {
    let standard = plan.raw.get("standard").and_then(Value::as_bool);
    let level = plan
        .raw
        .get("safety_level")
        .and_then(Value::as_str)
        .and_then(super::safety::SafetyLevel::of);
    let rows = optional::<Vec<ConfigDifference>>(&plan.raw, "not_standard").map_err(|error| {
        crate::log_line!("settings: unreadable installation differences in a plan: {error}");
    });
    let readable = rows.is_ok();
    let mut differences = rows.ok().flatten().unwrap_or_default();
    let compared = readable
        && match standard {
            Some(true) => differences.is_empty(),
            Some(false) => {
                !differences.is_empty()
                    && differences.iter().all(|row| !row.message.trim().is_empty())
            }
            None => false,
        };
    if standard == Some(true) {
        // A contradictory response still opens the full list, but must
        // not present an exception that the service says does not apply.
        differences.clear();
    }
    Installation {
        compared,
        level,
        differences,
    }
}

/// Where a program file comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Origin {
    /// A CortexKit release.
    Release,
    /// Built on this computer, for working on CortexKit.
    Development,
    /// Neither, not said, or a word this app doesn't know: the person is
    /// shown the program by name.
    #[default]
    Other,
}

impl<'de> Deserialize<'de> for Origin {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let word = Option::<String>::deserialize(deserializer)?;
        Ok(match word.as_deref() {
            Some("release") => Self::Release,
            Some("development") => Self::Development,
            _ => Self::Other,
        })
    }
}

/// Who signed a program file, as the computer's system finds it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Signer {
    Signed {
        name: String,
    },
    Unsigned,
    /// There is a signature, and it isn't one of this file.
    Invalid,
    /// This system has no such check, or a later service says something this
    /// app doesn't know.
    #[serde(other)]
    NotChecked,
}

/// A program that counts as approved with a plan.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Program {
    pub module_id: String,
    /// Where the file is. Absent where the service doesn't say.
    #[serde(default)]
    pub path: Option<String>,
    /// Absent where the service doesn't say: the program is then named.
    #[serde(default)]
    pub origin: Origin,
    /// Absent where the service doesn't say.
    #[serde(default)]
    pub signer: Option<Signer>,
}

/// The programs that count as approved with `plan`, by module id and path. A
/// module can have several.
///
/// The view's `programs` rows say where each file is and comes from. Every
/// module the plan's digest covers gives a program here: one without a
/// readable row, which is each of them while the service sends no rows, is a
/// program of unknown origin.
pub fn programs(plan: &PlanView) -> Vec<Program> {
    let mut found: Vec<Program> = plan
        .raw
        .get("programs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| match Program::deserialize(row) {
            Ok(program) => Some(program),
            Err(error) => {
                crate::log_line!("settings: an unreadable program in a plan: {error}");
                None
            }
        })
        .collect();
    let covered = apply_plan(plan)
        .and_then(|plan| plan.get("reviewed_programs"))
        .and_then(Value::as_object);
    for module in covered.into_iter().flat_map(|programs| programs.keys()) {
        if !found.iter().any(|program| program.module_id == *module) {
            found.push(Program {
                module_id: module.clone(),
                ..Program::default()
            });
        }
    }
    found.sort_by(|a, b| (&a.module_id, &a.path).cmp(&(&b.module_id, &b.path)));
    found
}

/// `plan`'s changed settings, with a value Subconscious hides, such as which
/// saved key a setting uses, kept as the marker it sent. [`PlanView::fields`]
/// has no value there, which would read as a setting that isn't set.
pub fn fields_with_hidden(plan: &PlanView) -> Vec<ChangedField> {
    let raw = changeset(plan)
        .and_then(|changes| changes.get("fields"))
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    plan.fields
        .iter()
        .enumerate()
        .map(|(at, field)| {
            let hidden = |side: &str| {
                raw.get(at)?
                    .get(side)
                    .filter(|value| value.get("redacted") == Some(&Value::Bool(true)))
                    .cloned()
            };
            let mut field = field.clone();
            field.old = field.old.or_else(|| hidden("old"));
            field.new = field.new.or_else(|| hidden("new"));
            field
        })
        .collect()
}

#[cfg(test)]
#[path = "approval_tests.rs"]
mod tests;
