//! Save program: what one press on the review approves, the keys it keeps in
//! the vault, the settings plan it makes and checks against the reviewed
//! entry ([`super::entry::Entry`]), and what became of the save.
//!
//! One press authorises, in this order and each once: a create for every new
//! secret variable, one `config.plan` of exactly the reviewed entry against
//! the settings the form read, and one `config.apply` of that plan. The
//! settings calls are the ones the Safety level page makes
//! ([`safety::Request`]), sent by Settings' own driver, so nothing here
//! writes settings a second way.
//!
//! - [`review`] is what the person reviews: the checked form with its
//!   variables, or what stops it.
//! - [`Saves`] are the presses out now, one hold for each server's slug,
//!   apart from any dialog. It says what is sent next and judges each
//!   answer. Every step but the first goes only while the opening that
//!   pressed still shows exactly what the press approved.
//! - [`Saving`] is Save program as one opening of the dialog has it: whether
//!   it can be pressed, and what its last press came to.
//!
//! A plan is applied only when its rows together make exactly the reviewed
//! entry and nothing else ([`makes_entry`]). Any other plan is discarded.
//!
//! An answer that never came is a lost one, and so is every answer after the
//! daemon link changed. A lost create or plan means that no apply went, so
//! the program wasn't saved. After a lost apply the settings are read once,
//! on the link there is then: only the whole reviewed entry in the person's
//! own settings and in effect says that the program was saved
//! ([`holds_reviewed`]). Nothing any of these reads says leads to a write.
//!
//! The plan's digest is kept in memory alone. After a link change it says
//! whether the plan still waits for the person to confirm it. After the app
//! starts again nothing is known of it, and nothing is claimed. The
//! `pending_plan` of a settings read is never this app's own plan: it names
//! a change made in the settings file.
//!
//! # Joining it to the window
//!
//! - A press on Save program takes [`Saving::approval`] through the input
//!   gate, then [`Saves::start`] with a copy of the text in the protected
//!   field of each row of [`Reviewed::new_keys`]. The fields stay as they
//!   are, so a save that stopped can be pressed again.
//! - Each [`Step`] is sent at once, and its answer handed to the method the
//!   step names, however the call ends. [`Saves::not_sent`] takes the place
//!   of an answer when the call never left this computer.
//! - A create's and a plan's answer come with what the opening that pressed
//!   shows then ([`Saving::shows`]), or none when it closed.
//! - Closing the dialog, or moving it to another window, calls
//!   [`Saves::closed`]. Nothing of that press is sent from then on.
//! - When the daemon link changes or goes, [`Saves::link_changed`] is called
//!   before anything is read on the new link, together with the form's and
//!   the variables' own.
//! - A read of the form's settings answers through
//!   [`Saving::settings_answered`].

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde_json::{Map, Value, json};
use sha2::{Digest as _, Sha256};
use subc_client_rs::CallError;

use super::super::field;
use super::super::receipt::{self, Saved, Stop};
use super::Asked;
use super::entry::{self, Entry, EnvValue};
use super::form::{self, Checked, Form};
use super::variables::{self, KeyFate, RowId, Source, Variable, Variables};
use crate::gate::Operation;
use crate::panes::settings::safety::{self, Answer, Planned, Request};
use crate::panes::spending::declined;
use crate::wire::connectors::Connector;
use crate::wire::login::create::{self, KeyRequest, KeyText};
use crate::wire::maybe_sent;
use crate::wire::mcp_adapter::MODULE_ID;
use crate::wire::settings::{Level, PlanView, Show, refusal_sentence, said};

/// The gate's kind for a press that writes the entry alone: the plan and its
/// apply.
pub const SAVE: &str = "config.plan+config.apply";
/// The gate's kind for a press that first keeps new keys in the vault.
pub const CREATE_AND_SAVE: &str = "apikey.create+config.plan+config.apply";

/// The review's last line where this computer asks before settings change.
pub const ASKS: &str = "This computer asks you to verify it\u{2019}s you. Next, choose which Fonsos can use the server.";
/// The same where it doesn't, or where that isn't known.
pub const NEXT: &str = "Next, choose which Fonsos can use the server.";
/// What a save that stopped says. What became of each key stands at its
/// variable.
pub const NOT_SAVED: &str = "The program wasn\u{2019}t saved.";
pub const DECLINED: &str = "You declined on this computer. The program wasn\u{2019}t saved.";
pub const CHANGED: &str =
    "The settings changed, so the program wasn\u{2019}t saved. Check it and save it again.";
pub const EDITED: &str =
    "You changed the program while it was being saved, so it wasn\u{2019}t saved.";
pub const MISMATCH: &str = "The change this computer prepared isn\u{2019}t the one you reviewed, so the program wasn\u{2019}t saved.";
/// While the settings are read after an apply whose answer was lost.
pub const CHECKING: &str = "No answer says whether the program was saved. Checking this computer\u{2019}s settings\u{2026}";
/// When that read doesn't tell. [`CHECK_AGAIN`] reads once more.
pub const CANT_TELL: &str = "Couldn\u{2019}t tell whether the program was saved.";
/// When it found that the change still waits for the person.
pub const STILL_ASKING: &str = "The program isn\u{2019}t saved yet. This computer is still waiting for you to verify it\u{2019}s you.";
pub const CHECK_AGAIN: &str = "Check again";
/// Why Save program waits while another window saves the same name.
pub const HELD: &str = "A program with this name is being saved. Save program waits.";

/// Why it waits while Settings changes this computer's safety level: the two
/// never change settings at the same time.
pub const LEVEL_CHANGING: &str = "The safety level is being changed. Save program waits.";

/// The review's last line. It says that this computer asks only when that is
/// known.
pub fn next_line(variables: &Variables) -> &'static str {
    if variables.approval_on() == Some(true) {
        ASKS
    } else {
        NEXT
    }
}

/// The program with its arguments as one line of the review. A part that is
/// empty or holds a space stands in quotes, so the person sees where it
/// starts and ends.
pub fn program_line(program: &str, args: &[String]) -> String {
    std::iter::once(program)
        .chain(args.iter().map(String::as_str))
        .map(|part| {
            if part.is_empty() || part.contains(char::is_whitespace) {
                format!("\u{201c}{part}\u{201d}")
            } else {
                part.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/* --------------------------------------------------------------- review */

/// What the person reviews. Two equal ones write the same entry with the
/// same keys, against the same settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reviewed {
    /// The form, whose entry has no environment variables yet.
    pub checked: Checked,
    /// The variables, in row order.
    pub variables: Vec<Variable>,
}

/// What the form and its variables come to, or what stops Review… and, once
/// on the review, Save program.
pub fn review(form: &Form, variables: &Variables) -> Result<Reviewed, Blocked> {
    let checked = form.check().map_err(Blocked::Form)?;
    let none = Map::new();
    let servers = form.settings().map_or(&none, form::Settings::servers);
    let variables = variables
        .check(&checked.slug, servers)
        .map_err(Blocked::Variables)?;
    Ok(Reviewed { checked, variables })
}

impl Reviewed {
    /// The rows whose text the press keeps in the vault, in the order it
    /// keeps them.
    pub fn new_keys(&self) -> impl Iterator<Item = RowId> {
        self.variables
            .iter()
            .filter(|variable| matches!(variable.source, Source::New { .. }))
            .map(|variable| variable.row)
    }

    /// The entry with every variable's value in place, a new key's from the
    /// receipt of that same key's create. None while a create hasn't given
    /// one.
    fn entry(&self, keys: &[KeyFate]) -> Option<Entry> {
        let env = self
            .variables
            .iter()
            .map(|variable| {
                let receipt = match &variable.source {
                    Source::Plain(value) => {
                        return Some((variable.name.clone(), EnvValue::Plain(value.clone())));
                    }
                    Source::New { .. } => keys
                        .iter()
                        .find(|key| (key.row, key.revision) == (variable.row, variable.revision))?
                        .receipt
                        .as_ref()?,
                    Source::Kept { receipt, .. } => receipt,
                };
                let id = receipt.credential_id().to_owned();
                Some((variable.name.clone(), EnvValue::Vault(id)))
            })
            .collect::<Option<_>>()?;
        Some(Entry {
            env,
            ..self.checked.entry.clone()
        })
    }

    /// What is known of each secret's key as the press goes out.
    fn keys(&self) -> Vec<KeyFate> {
        self.variables
            .iter()
            .filter_map(|variable| {
                let (vault_name, saved, receipt) = match &variable.source {
                    Source::Plain(_) => return None,
                    Source::New { vault_name } => (vault_name, Saved::Nothing, None),
                    Source::Kept {
                        vault_name,
                        receipt,
                    } => (vault_name, Saved::NotUsed, Some(receipt.clone())),
                };
                Some(KeyFate {
                    row: variable.row,
                    revision: variable.revision,
                    vault_name: vault_name.clone(),
                    saved,
                    receipt,
                })
            })
            .collect()
    }
}

/// The gate's operation for `reviewed`: the module, the slug, the settings
/// it is written against and the exact entry, every text with its length
/// before it. A new key stands as its create, by the vault's name for it and
/// the revision of its row's text, never the text. A key kept before stands
/// as its id and incarnation.
fn operation(reviewed: &Reviewed) -> Operation {
    fn list<'a>(out: &mut String, label: &str, texts: impl ExactSizeIterator<Item = &'a String>) {
        field(out, label);
        field(out, &texts.len().to_string());
        for text in texts {
            field(out, text);
        }
    }

    let Checked {
        slug,
        generation,
        entry,
        ..
    } = &reviewed.checked;
    let mut target = String::new();
    field(&mut target, MODULE_ID);
    field(&mut target, slug);
    let mut choice = String::new();
    field(&mut choice, &generation.to_string());
    field(&mut choice, "command");
    field(&mut choice, &entry.command);
    list(&mut choice, "args", entry.args.iter());
    field(&mut choice, "env");
    field(&mut choice, &reviewed.variables.len().to_string());
    for variable in &reviewed.variables {
        field(&mut choice, &variable.name);
        match &variable.source {
            Source::Plain(value) => {
                field(&mut choice, "value");
                field(&mut choice, value);
            }
            Source::New { vault_name } => {
                field(&mut choice, "new key");
                field(&mut choice, vault_name);
                field(&mut choice, &variable.revision.to_string());
            }
            Source::Kept { receipt, .. } => {
                field(&mut choice, "kept key");
                field(&mut choice, receipt.credential_id());
                field(&mut choice, receipt.incarnation());
            }
        }
    }
    field(&mut choice, "access");
    field(&mut choice, entry.access.word());
    list(&mut choice, "folders", entry.folders.iter());
    list(&mut choice, "cwd", entry.cwd.as_slice().iter());
    // The limits the person changed, by their names as the review says them.
    for (label, value) in entry.limits.lines() {
        field(&mut choice, label);
        field(&mut choice, &value);
    }
    Operation {
        kind: if reviewed.new_keys().next().is_some() {
            CREATE_AND_SAVE
        } else {
            SAVE
        },
        target,
        choice,
    }
}

/// One press's approval: the opening and the daemon link it was made on,
/// what the person reviewed, and the gate's operation for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approval {
    pub opening: u64,
    pub link: u64,
    pub reviewed: Reviewed,
    pub operation: Operation,
}

/* ----------------------------------------------------------- plan check */

/// Whether the settings `show` read hold the whole reviewed `entry` as the
/// server `slug`: the person's own settings exactly that, and the settings
/// in effect the same with nothing beside it but the defaults the adapter's
/// schema gives the members it leaves out. An entry under the same slug with
/// any other member says no.
pub fn holds_reviewed(show: &Show, slug: &str, entry: &Entry) -> bool {
    let at = entry::path(slug);
    let reviewed = entry.value();
    let own = Level::User
        .document(show)
        .and_then(|document| document.pointer(&at));
    let (Some(held), Some(members)) = (
        show.value_at(&at).and_then(Value::as_object),
        reviewed.as_object(),
    ) else {
        return false;
    };
    own == Some(&reviewed)
        && members
            .iter()
            .all(|(member, value)| held.get(member) == Some(value))
        && held
            .iter()
            .filter(|(member, _)| !members.contains_key(*member))
            .all(|(member, value)| {
                says_nothing(member, value)
                    && show.source_of(&format!("{at}/{member}")) == Some("default")
            })
}

/// Whether `value` may be the default of a member the entry leaves out: one
/// that gives the program no argument, variable or folder and leaves it on.
fn says_nothing(member: &str, value: &Value) -> bool {
    match member {
        "args" | "folders" => value.as_array().is_some_and(Vec::is_empty),
        "env" => value.as_object().is_some_and(Map::is_empty),
        "disabled" => value == &Value::Bool(false),
        // Never a value a plan hides, which it writes as an object.
        _ => !value.is_object(),
    }
}

/// The members of an entry the adapter's schema has a default for. `access`
/// has one too, but an entry always sets it.
const DEFAULTED: [&str; 8] = [
    "args",
    "env",
    "folders",
    "disabled",
    "cache_tools_list",
    "deadline_ms",
    "frame_ceiling_bytes",
    "idle_ttl_ms",
];

/// Whether `plan` makes exactly `entry` as the new server `slug`, in the
/// person's own settings of the adapter and nowhere else. Subconscious lists
/// a new entry member by member, down to single values, and beside them:
///
/// - the defaults of the members the entry leaves out, each a row that names
///   `default` as its source;
/// - for the first server on a computer, the whole list of servers, which
///   goes from empty to exactly this one;
/// - a vault reference as the digest of its value, never the id. The digest
///   must be the one of the reviewed reference.
///
/// Every row must be one of these, nothing may have been there before, and
/// together the rows must show the whole entry.
fn makes_entry(plan: &PlanView, slug: &str, entry: &Entry) -> bool {
    rows_make(plan, slug, &entry.value()).unwrap_or(false)
}

fn rows_make(plan: &PlanView, slug: &str, entry: &Value) -> Option<bool> {
    let raw = plan
        .raw
        .pointer("/plan/changeset/fields")?
        .as_array()
        .filter(|raw| raw.len() == plan.fields.len())?;
    if !plan.can_apply()
        || plan.nothing_to_approve
        || !plan.waiting_modules.is_empty()
        || !writes_only_own_file(&plan.raw)
    {
        return Some(false);
    }
    let at = entry::path(slug);
    let members = entry.as_object()?;
    let mut seen = BTreeSet::new();
    let mut shown: Vec<&str> = Vec::new();
    let mut defaults: BTreeMap<&str, &Value> = BTreeMap::new();
    let mut wholes = Vec::new();
    for (row, raw) in plan.fields.iter().zip(raw) {
        let first = row.path == SERVERS;
        let new = written(raw.get("new")?)?;
        if row.module_id != MODULE_ID
            || row.project_id.is_some()
            || !seen.insert(row.path.as_str())
            || !nothing(raw.get("old")?, first)
        {
            return Some(false);
        }
        if first {
            let servers = new.as_object().filter(|servers| servers.len() == 1)?;
            wholes.push(servers.get(slug)?.as_object()?);
            continue;
        }
        let below = row.path.strip_prefix(&at)?;
        if below.is_empty() {
            wholes.push(new.as_object()?);
            continue;
        }
        let below = below.strip_prefix('/')?;
        let source = row.new_source.as_deref();
        match find(entry, below) {
            Some(value) => {
                // Only a row for a single value says whose value it is.
                let single = !value.is_object() || reference(value);
                if !shows(new, value) || (single && source != Some("user")) {
                    return Some(false);
                }
                shown.push(below);
            }
            None => {
                if source != Some("default")
                    || !DEFAULTED.contains(&below)
                    || !says_nothing(below, new)
                {
                    return Some(false);
                }
                defaults.insert(below, new);
            }
        }
    }
    let all_shown = !wholes.is_empty()
        || leaves(entry, String::new())
            .iter()
            .all(|leaf| shown.iter().any(|path| covers(path, leaf)));
    Some(
        all_shown
            && wholes.iter().all(|whole| {
                members
                    .iter()
                    .all(|(member, value)| whole.get(member).is_some_and(|new| shows(new, value)))
                    && whole
                        .iter()
                        .filter(|(member, _)| !members.contains_key(*member))
                        .all(|(member, new)| defaults.get(member.as_str()) == Some(&new))
            }),
    )
}

/// Where the settings keep every local server.
const SERVERS: &str = "/servers";

/// Whether the plan writes the person's own settings file of the adapter and
/// no other file.
fn writes_only_own_file(raw: &Value) -> bool {
    let Some(apply) = raw.pointer("/plan/changeset/apply_plan") else {
        return false;
    };
    let own = apply
        .pointer("/edit_plan/write_back")
        .and_then(Value::as_array)
        .is_some_and(|files| {
            matches!(files.as_slice(), [file]
                if file.get("module_id").and_then(Value::as_str) == Some(MODULE_ID))
        });
    let others = match apply.get("project_file_approvals") {
        None | Some(Value::Null) => false,
        Some(files) => files.as_array().is_none_or(|files| !files.is_empty()),
    };
    own && !others
}

/// A row's new value as the plan writes it: the value, or for a hidden one
/// the record of its digest. None for a kind this app doesn't know.
fn written(side: &Value) -> Option<&Value> {
    match side.get("kind")?.as_str()? {
        "value" => side.get("value"),
        "redacted" => Some(side),
        _ => None,
    }
}

/// Whether a row's old side says that nothing was there. The list of servers
/// was there and empty.
fn nothing(old: &Value, servers: bool) -> bool {
    old.get("kind").and_then(Value::as_str) == Some("value")
        && old.get("value").is_some_and(|value| {
            value.is_null() || (servers && value.as_object().is_some_and(Map::is_empty))
        })
}

/// Whether `value` names a key in the vault, which the settings take as one
/// value. A variable may itself be called `vault_ref`, but holds an object.
fn reference(value: &Value) -> bool {
    value.as_object().is_some_and(|object| {
        object.len() == 1 && object.get("vault_ref").is_some_and(Value::is_string)
    })
}

/// Whether `new`, as a plan writes it, is exactly `value`. A vault reference
/// may stand as its digest, at any depth.
fn shows(new: &Value, value: &Value) -> bool {
    if reference(value)
        && let Some("redacted") = new.get("kind").and_then(Value::as_str)
    {
        let digest = new.get("digest").and_then(Value::as_str);
        return digest.is_some() && digest == reference_digest(value).as_deref();
    }
    match (new, value) {
        (Value::Object(new), Value::Object(value)) => {
            new.len() == value.len()
                && value
                    .iter()
                    .all(|(name, value)| new.get(name).is_some_and(|new| shows(new, value)))
        }
        _ => new == value,
    }
}

/// The digest Subconscious shows in place of a vault reference: SHA-256 of
/// the canonical JSON (RFC 8785) of the reference in the envelope its
/// settings use for any value.
fn reference_digest(reference: &Value) -> Option<String> {
    let envelope = json!({ "domain": "subc-config/value", "value": reference, "version": 1 });
    let canonical = serde_jcs::to_vec(&envelope).ok()?;
    Some(format!("sha256:{:x}", Sha256::digest(canonical)))
}

/// The value at `path` (a JSON pointer without its first slash) inside the
/// entry, through its objects alone: a list is one value.
fn find<'a>(entry: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('/').try_fold(entry, |value, name| {
        value
            .as_object()?
            .get(&name.replace("~1", "/").replace("~0", "~"))
    })
}

/// The paths of the single values in `value`, each as [`find`] takes it.
fn leaves(value: &Value, at: String) -> Vec<String> {
    match value.as_object() {
        Some(object) if !object.is_empty() && !reference(value) => object
            .iter()
            .flat_map(|(name, value)| {
                let name = name.replace('~', "~0").replace('/', "~1");
                let at = if at.is_empty() {
                    name
                } else {
                    format!("{at}/{name}")
                };
                leaves(value, at)
            })
            .collect(),
        _ => vec![at],
    }
}

/// Whether the value at `path` holds the one at `leaf`.
fn covers(path: &str, leaf: &str) -> bool {
    leaf.strip_prefix(path)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Whether applying `plan` opens this computer's check: only one that makes
/// rules stricter, or a computer where approval is off, doesn't.
fn asks(plan: &PlanView) -> bool {
    plan.asks()
}

/* ------------------------------------------------------------- answers */

/// How Subconscious answered `config.plan`. A call that may have been
/// answered without the answer reaching this app is lost.
pub fn plan_answer(reply: Result<PlanView, &CallError>) -> Planned {
    match reply {
        Ok(plan) => Planned::Plans(vec![plan]),
        Err(CallError::Module(body)) if body.code == "config_changed_since_review" => {
            Planned::Changed
        }
        Err(error) if maybe_sent(error) => Planned::Lost,
        Err(error) => Planned::Failed(said(error)),
    }
}

/// How it answered `config.apply`, with the settings generation it gave. One
/// that may have reached it is lost, and may have been applied.
pub fn apply_answer(reply: Result<u64, &CallError>) -> Answer {
    match reply {
        Err(error) if declined(error) => Answer::Declined,
        Err(error) if maybe_sent(error) => Answer::Lost,
        reply => safety::apply_answer(reply),
    }
}

/// Whether `config.plan_get` still found the plan, or none when it couldn't
/// say.
pub fn plan_stands(reply: Result<(), &CallError>) -> Option<bool> {
    match reply {
        Ok(()) => Some(true),
        Err(CallError::Module(body))
            if matches!(body.code.as_str(), "unknown_plan" | "plan_unknown") =>
        {
            Some(false)
        }
        Err(_) => None,
    }
}

/// What the settings read after a lost apply says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Found {
    /// The whole reviewed entry is there.
    Saved,
    /// Nothing is there under its slug.
    Nothing,
    /// Anything else, a failed read included.
    Unclear,
}

fn found(shows: &Result<BTreeMap<String, Show>, String>, slug: &str, entry: &Entry) -> Found {
    let Some(show) = shows
        .as_ref()
        .ok()
        .and_then(|shows| shows.get(MODULE_ID))
        .filter(|show| {
            show.module_id == MODULE_ID && show.project_id.is_none() && show.through.is_none()
        })
    else {
        return Found::Unclear;
    };
    if holds_reviewed(show, slug, entry) {
        return Found::Saved;
    }
    let at = entry::path(slug);
    let own = Level::User.document(show);
    let absent = show.value_at(&at).is_none()
        && own.is_none_or(|document| document.pointer(&at).is_none())
        // The settings shown are then older than the file.
        && show.file_error.is_none();
    if absent {
        Found::Nothing
    } else {
        Found::Unclear
    }
}

/* --------------------------------------------------------------- saves */

/// What the runtime sends next, in order.
#[derive(Debug)]
pub enum Step {
    /// The create of one new key. Its answer goes to [`Saves::created`].
    Create { attempt: u64, request: KeyRequest },
    /// One of the settings calls Settings' driver sends, by the numbers it
    /// carries: the plan's answer goes to [`Saves::planned`], the apply's to
    /// [`Saves::applied`], a read's to [`Saves::shown`]. A discard's isn't
    /// needed.
    Settings(Request),
    /// `config.plan_get`: whether the plan `digest` still waits. Its answer
    /// goes to [`Saves::plan_read`].
    PlanStands { serial: u64, digest: String },
    /// Tell the opening that pressed ([`Saving::report`]).
    Report(Report),
}

/// What one press came to, for the opening that pressed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub opening: u64,
    pub attempt: u64,
    pub what: What,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// The program is in the settings, exactly as reviewed.
    Saved(Program),
    /// It isn't, and nothing more of the press goes. `keys` is what became
    /// of each secret variable's key, in row order.
    Stopped { why: Why, keys: Vec<KeyFate> },
}

/// A program the settings hold now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    /// Its name, exactly as typed.
    pub name: String,
    pub slug: String,
    /// The whole entry, with the vault's ids in place.
    pub entry: Entry,
}

/// Why a press saved nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// A key couldn't be kept, or no answer says that it was. No plan went.
    Key,
    /// The opening no longer showed what the press approved.
    Edited,
    /// The answer to the plan was lost, so no apply went.
    PlanLost,
    /// The plan makes something else than the reviewed entry.
    Mismatch,
    /// The settings changed since the form read them, so nothing is planned
    /// again until the person presses again.
    Changed,
    /// The person declined this computer's check.
    Declined,
    /// Subconscious refused, or the call never left this computer: the
    /// words say why.
    Refused(String),
    /// The answer to the apply was lost, and the settings hold nothing.
    NotSaved,
}

impl Why {
    pub fn words(&self) -> &str {
        match self {
            Self::Key | Self::PlanLost | Self::NotSaved => NOT_SAVED,
            Self::Edited => EDITED,
            Self::Mismatch => MISMATCH,
            Self::Changed => CHANGED,
            Self::Declined => DECLINED,
            Self::Refused(words) => words,
        }
    }
}

/// How far a press is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// A new key is being kept.
    KeepingKeys,
    Planning,
    /// `asks` when this computer is asking the person to confirm. The words
    /// for that are the Safety level page's ([`safety::waiting`]).
    Applying {
        asks: bool,
    },
    /// The apply's answer was lost, and the settings are being read
    /// ([`CHECKING`]).
    Checking,
    /// The read didn't tell. Check again reads once more. `waiting` when the
    /// change still waits for the person ([`STILL_ASKING`]), otherwise there
    /// is no telling ([`CANT_TELL`]).
    Unsure {
        waiting: bool,
    },
}

/// Why a press started nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Another press holds the slug.
    Busy,
    /// The keys handed over aren't exactly the ones the approval names.
    Keys,
}

/// The new keys' texts still to be sent, in order. They erase themselves,
/// and only how many there are ever prints.
#[derive(Default)]
struct Keys(VecDeque<KeyText>);

impl std::fmt::Debug for Keys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Keys({} hidden)", self.0.len())
    }
}

/// Where the reads after a lost apply stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Looking {
    /// To be sent as soon as there is a link.
    Due,
    /// The plan is asked for, as this read.
    Plan(u64),
    /// The settings are read, as this read. `plan` is what the read before
    /// said of the plan, when the link had changed.
    Settings { serial: u64, plan: Option<Stands> },
    /// Answered without telling. Only Check again reads once more.
    Done { waiting: bool },
}

/// What a read said of the plan after a link change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stands {
    Waiting,
    Gone,
    Unknown,
}

#[derive(Debug)]
enum Stage {
    /// The create of the variable at this place in the review is out.
    Creating(usize),
    Planning,
    Applying {
        digest: String,
        asks: bool,
    },
    Settling {
        digest: String,
        /// The link the apply went on is gone, so whether the plan still
        /// waits is asked first.
        relinked: bool,
        /// The apply itself hasn't ended yet.
        out: bool,
        looking: Looking,
    },
}

#[derive(Debug)]
struct Hold {
    attempt: u64,
    approval: Approval,
    keys: Keys,
    fates: Vec<KeyFate>,
    stage: Stage,
    /// The press ended for its opening, which closed or was told. The slug
    /// stays held until the request that is out ends, and its answer changes
    /// nothing.
    over: bool,
}

impl Hold {
    fn slug(&self) -> &str {
        &self.approval.reviewed.checked.slug
    }

    /// Whether a request that may write is out.
    fn out(&self) -> bool {
        match &self.stage {
            Stage::Creating(_) | Stage::Planning | Stage::Applying { .. } => true,
            Stage::Settling { out, .. } => *out,
        }
    }

    /// The reviewed entry with every key's id in place.
    fn entry(&self) -> Entry {
        self.approval
            .reviewed
            .entry(&self.fates)
            .expect("no plan goes before every create gave its receipt")
    }

    /// The next write from the variable at `from` on: the next new key's
    /// create, or once every key is kept, the plan.
    fn advance(&mut self, from: usize) -> Step {
        let variables = &self.approval.reviewed.variables;
        for (at, variable) in variables.iter().enumerate().skip(from) {
            if let Source::New { vault_name } = &variable.source
                && let Some(key) = self.keys.0.pop_front()
            {
                let request = create::apikey_request(vault_name, key, None);
                self.stage = Stage::Creating(at);
                return Step::Create {
                    attempt: self.attempt,
                    request,
                };
            }
        }
        self.stage = Stage::Planning;
        let checked = &self.approval.reviewed.checked;
        Step::Settings(Request::UndoPlan {
            press: self.attempt,
            bases: BTreeMap::from([(MODULE_ID.to_owned(), checked.generation)]),
            edits: vec![self.entry().edit(&checked.slug)],
        })
    }

    fn report(&self, what: What) -> Step {
        Step::Report(Report {
            opening: self.approval.opening,
            attempt: self.attempt,
            what,
        })
    }

    /// The press ends for its opening without a program saved.
    fn stop(&mut self, why: Why) -> Step {
        self.over = true;
        self.keys = Keys::default();
        self.report(What::Stopped {
            why,
            keys: self.fates.clone(),
        })
    }

    /// The press ends with the program saved.
    fn save(&mut self) -> Step {
        self.over = true;
        let Checked { name, slug, .. } = &self.approval.reviewed.checked;
        self.report(What::Saved(Program {
            name: name.clone(),
            slug: slug.clone(),
            entry: self.entry(),
        }))
    }

    /// The next read after a lost apply, numbered `serial`: of the plan
    /// first when the link changed since it was made. The settings are read
    /// after it, so a plan applied in between shows in them.
    fn look(&mut self, serial: u64) -> Option<Step> {
        let Stage::Settling {
            digest,
            relinked,
            looking,
            ..
        } = &mut self.stage
        else {
            return None;
        };
        if *relinked {
            *looking = Looking::Plan(serial);
            return Some(Step::PlanStands {
                serial,
                digest: digest.clone(),
            });
        }
        *looking = Looking::Settings { serial, plan: None };
        Some(read_settings(serial))
    }

    /// Those reads ended without telling.
    fn looked(&mut self, waiting: bool) {
        if let Stage::Settling { looking, .. } = &mut self.stage {
            *looking = Looking::Done { waiting };
        }
    }
}

/// The one read of the adapter's settings for this person, in no project.
fn read_settings(serial: u64) -> Step {
    Step::Settings(Request::Shows {
        serial,
        modules: vec![MODULE_ID.to_owned()],
    })
}

/// Every press on Save program out now, at most one for each slug. The
/// runtime keeps them apart from any dialog, so a request that is out holds
/// its slug in every window until it ends.
#[derive(Debug, Default)]
pub struct Saves {
    holds: Vec<Hold>,
    /// Numbers the presses and the reads alike.
    numbers: u64,
}

impl Saves {
    fn number(&mut self) -> u64 {
        self.numbers += 1;
        self.numbers
    }

    /// Whether a press, from any opening, holds `slug`.
    pub fn held(&self, slug: &str) -> bool {
        self.holds.iter().any(|hold| hold.slug() == slug)
    }

    /// Whether any press has a request out that may write, or that the next
    /// write follows.
    pub fn busy(&self) -> bool {
        self.holds.iter().any(Hold::out)
    }

    /// How far the press `attempt` is, until its opening is told what it
    /// came to.
    pub fn progress(&self, attempt: u64) -> Option<Progress> {
        let hold = self
            .holds
            .iter()
            .find(|hold| hold.attempt == attempt && !hold.over)?;
        Some(match &hold.stage {
            Stage::Creating(_) => Progress::KeepingKeys,
            Stage::Planning => Progress::Planning,
            Stage::Applying { asks, .. } => Progress::Applying { asks: *asks },
            Stage::Settling { looking, .. } => match looking {
                Looking::Done { waiting } => Progress::Unsure { waiting: *waiting },
                _ => Progress::Checking,
            },
        })
    }

    /// The press `approval` was let through: holds its slug and gives its
    /// first write, with the press's number. `keys` are the texts of the
    /// rows the approval names as new, in its order.
    pub fn start(
        &mut self,
        approval: &Approval,
        keys: Vec<(RowId, KeyText)>,
    ) -> Result<(u64, Step), Refused> {
        if self.held(&approval.reviewed.checked.slug) {
            return Err(Refused::Busy);
        }
        let exact = keys
            .iter()
            .map(|(row, _)| *row)
            .eq(approval.reviewed.new_keys())
            && keys.iter().all(|(_, key)| !key.is_blank());
        if !exact {
            return Err(Refused::Keys);
        }
        let attempt = self.number();
        let mut hold = Hold {
            attempt,
            fates: approval.reviewed.keys(),
            approval: approval.clone(),
            keys: Keys(keys.into_iter().map(|(_, key)| key).collect()),
            stage: Stage::Planning,
            over: false,
        };
        let step = hold.advance(0);
        self.holds.push(hold);
        Ok((attempt, step))
    }

    /// The hold of the press `attempt` whose request ended. A press that is
    /// over only waited for that: its slug is free now, and none comes back.
    fn ended(&mut self, attempt: u64) -> Option<&mut Hold> {
        let at = self.holds.iter().position(|hold| hold.attempt == attempt)?;
        if let Stage::Settling { out, .. } = &mut self.holds[at].stage {
            *out = false;
        }
        if self.holds[at].over {
            self.holds.remove(at);
            return None;
        }
        Some(&mut self.holds[at])
    }

    /// Lets go of the presses that are over with no request out.
    fn release(&mut self) {
        self.holds.retain(|hold| !hold.over || hold.out());
    }

    /// Ends the press `attempt`, whose request has ended, with `last` steps
    /// before its opening is told why.
    fn stop(&mut self, attempt: u64, why: Why, mut last: Vec<Step>) -> Vec<Step> {
        if let Some(at) = self.holds.iter().position(|hold| hold.attempt == attempt) {
            let mut hold = self.holds.remove(at);
            last.push(hold.stop(why));
        }
        last
    }

    /// The create out for the press `attempt` answered with `reply`. `held`
    /// is the vault's list the app holds now, and `shown` what the opening
    /// that pressed shows now, none when it closed. Only the receipt of
    /// exactly this key, while exactly the approved review still shows, lets
    /// the next write go.
    pub fn created(
        &mut self,
        attempt: u64,
        reply: Result<&[u8], &CallError>,
        held: Option<&[Connector]>,
        shown: Option<&Approval>,
    ) -> Vec<Step> {
        let Some(hold) = self.ended(attempt) else {
            return Vec::new();
        };
        let Stage::Creating(at) = hold.stage else {
            return Vec::new();
        };
        let row = hold.approval.reviewed.variables[at].row;
        let Some(fate) = hold.fates.iter_mut().find(|fate| fate.row == row) else {
            return Vec::new();
        };
        let why = match receipt::check(reply, &variables::vault_id(&fate.vault_name), held) {
            Ok(receipt) => {
                fate.saved = Saved::NotUsed;
                fate.receipt = Some(receipt);
                if shown == Some(&hold.approval) {
                    return vec![hold.advance(at + 1)];
                }
                Why::Edited
            }
            Err(stop) => {
                fate.saved = stop.saved();
                Why::Key
            }
        };
        self.stop(attempt, why, Vec::new())
    }

    /// The plan of the press `attempt` answered. It is applied only when it
    /// makes exactly the reviewed entry, while exactly the approved review
    /// still shows (`shown`, as for [`Saves::created`]). Any other plan is
    /// discarded.
    pub fn planned(
        &mut self,
        attempt: u64,
        answer: Planned,
        shown: Option<&Approval>,
    ) -> Vec<Step> {
        let Some(hold) = self.ended(attempt) else {
            return Vec::new();
        };
        if !matches!(hold.stage, Stage::Planning) {
            return Vec::new();
        }
        let (why, plans) = match answer {
            Planned::Plans(plans) => {
                let current = shown == Some(&hold.approval);
                if let [plan] = plans.as_slice()
                    && current
                    && makes_entry(plan, hold.slug(), &hold.entry())
                {
                    hold.stage = Stage::Applying {
                        digest: plan.digest.clone(),
                        asks: asks(plan),
                    };
                    return vec![Step::Settings(Request::Apply {
                        press: attempt,
                        digest: plan.digest.clone(),
                    })];
                }
                let why = if !current {
                    Why::Edited
                } else if plans.iter().any(|plan| !plan.can_apply()) {
                    Why::Refused(
                        refusal_sentence("plan_refused")
                            .unwrap_or(NOT_SAVED)
                            .to_owned(),
                    )
                } else {
                    Why::Mismatch
                };
                (why, plans)
            }
            Planned::Changed => (Why::Changed, Vec::new()),
            Planned::Failed(words) => (Why::Refused(words), Vec::new()),
            Planned::Lost => (Why::PlanLost, Vec::new()),
        };
        let discards = plans
            .into_iter()
            .map(|plan| Step::Settings(Request::Discard(plan.digest)))
            .collect();
        self.stop(attempt, why, discards)
    }

    /// The apply of the plan `digest` ended for the press `attempt`. A lost
    /// answer reads the settings once. A plan that wasn't applied is
    /// discarded, so it doesn't stay behind to be confirmed later.
    pub fn applied(&mut self, attempt: u64, digest: &str, answer: Answer) -> Vec<Step> {
        let serial = self.number();
        let Some(hold) = self.ended(attempt) else {
            return Vec::new();
        };
        if !matches!(&hold.stage, Stage::Applying { digest: out, .. } if out == digest) {
            return Vec::new();
        }
        let why = match answer {
            Answer::Applied(_) => {
                let saved = hold.save();
                self.holds.retain(|hold| hold.attempt != attempt);
                return vec![saved];
            }
            Answer::Lost => {
                hold.stage = Stage::Settling {
                    digest: digest.to_owned(),
                    relinked: false,
                    out: false,
                    looking: Looking::Due,
                };
                return hold.look(serial).into_iter().collect();
            }
            Answer::Declined => Why::Declined,
            Answer::Changed => Why::Changed,
            Answer::Failed(words) => Why::Refused(words),
        };
        let discard = Step::Settings(Request::Discard(digest.to_owned()));
        self.stop(attempt, why, vec![discard])
    }

    /// The press's hold whose read numbered `serial` is out.
    fn looking(&mut self, serial: u64) -> Option<&mut Hold> {
        self.holds
            .iter_mut()
            .filter(|hold| !hold.over)
            .find(|hold| {
                matches!(
                    hold.stage,
                    Stage::Settling {
                        looking: Looking::Plan(out) | Looking::Settings { serial: out, .. },
                        ..
                    } if out == serial
                )
            })
    }

    /// The read `serial` of the plan answered: whether it still waits, or
    /// none when that couldn't be read ([`plan_stands`]). The settings are
    /// read next.
    pub fn plan_read(&mut self, serial: u64, stands: Option<bool>) -> Vec<Step> {
        let next = self.number();
        let Some(Hold {
            stage: Stage::Settling { looking, .. },
            ..
        }) = self.looking(serial)
        else {
            return Vec::new();
        };
        if *looking != Looking::Plan(serial) {
            return Vec::new();
        }
        *looking = Looking::Settings {
            serial: next,
            plan: Some(match stands {
                Some(true) => Stands::Waiting,
                Some(false) => Stands::Gone,
                None => Stands::Unknown,
            }),
        };
        vec![read_settings(next)]
    }

    /// The read `serial` of the settings answered, or failed. It settles the
    /// lost apply only when it finds the whole reviewed entry, or nothing
    /// under its slug and no plan that may still be applied.
    pub fn shown(
        &mut self,
        serial: u64,
        shows: &Result<BTreeMap<String, Show>, String>,
    ) -> Vec<Step> {
        let Some(hold) = self.looking(serial) else {
            return Vec::new();
        };
        let Stage::Settling {
            looking: Looking::Settings { plan, .. },
            ..
        } = hold.stage
        else {
            return Vec::new();
        };
        let step = match (found(shows, hold.slug(), &hold.entry()), plan) {
            (Found::Saved, _) => hold.save(),
            (Found::Nothing, None | Some(Stands::Gone)) => hold.stop(Why::NotSaved),
            (found, plan) => {
                let waiting = found == Found::Nothing && plan == Some(Stands::Waiting);
                hold.looked(waiting);
                return Vec::new();
            }
        };
        self.release();
        vec![step]
    }

    /// Check again on a save there is no telling of: the same reads once
    /// more, while none is out.
    pub fn check_again(&mut self, attempt: u64) -> Vec<Step> {
        let serial = self.number();
        self.holds
            .iter_mut()
            .find(|hold| {
                hold.attempt == attempt
                    && !hold.over
                    && matches!(
                        hold.stage,
                        Stage::Settling {
                            looking: Looking::Done { .. },
                            ..
                        }
                    )
            })
            .and_then(|hold| hold.look(serial))
            .into_iter()
            .collect()
    }

    /// The create, plan or apply out for the press `attempt` never left this
    /// computer; `words` say why. Nothing was written by it.
    pub fn not_sent(&mut self, attempt: u64, words: String) -> Vec<Step> {
        let Some(hold) = self.ended(attempt) else {
            return Vec::new();
        };
        if let Stage::Creating(at) = hold.stage {
            let row = hold.approval.reviewed.variables[at].row;
            for fate in hold.fates.iter_mut().filter(|fate| fate.row == row) {
                fate.saved = Stop::NotSent.saved();
            }
        }
        if matches!(hold.stage, Stage::Settling { .. }) {
            return Vec::new();
        }
        self.stop(attempt, Why::Refused(words), Vec::new())
    }

    /// The read `serial` couldn't be sent: there is no link. It goes once
    /// there is one.
    pub fn read_not_sent(&mut self, serial: u64) {
        if let Some(Hold {
            stage: Stage::Settling { looking, .. },
            ..
        }) = self.looking(serial)
        {
            *looking = Looking::Due;
        }
    }

    /// The opening closed, or moved to another window. Nothing more of its
    /// press is sent, and a request that is out holds the slug until it
    /// ends.
    pub fn closed(&mut self, opening: u64) {
        for hold in self
            .holds
            .iter_mut()
            .filter(|hold| hold.approval.opening == opening)
        {
            hold.over = true;
            hold.keys = Keys::default();
        }
        self.release();
    }

    /// The daemon link changed (`linked`) or went. The answer to whatever
    /// was out counts as lost: a create's key may have been kept, a plan was
    /// never applied, and after an apply the plan and the settings are read
    /// on the new link, once. The slug stays held until the request itself
    /// ends.
    pub fn link_changed(&mut self, linked: bool) -> Vec<Step> {
        let mut steps = Vec::new();
        let mut number = self.numbers;
        for hold in self.holds.iter_mut().filter(|hold| !hold.over) {
            match &mut hold.stage {
                Stage::Creating(at) => {
                    let row = hold.approval.reviewed.variables[*at].row;
                    for fate in hold.fates.iter_mut().filter(|fate| fate.row == row) {
                        fate.saved = Stop::Lost.saved();
                    }
                    steps.push(hold.stop(Why::Key));
                    continue;
                }
                Stage::Planning => {
                    steps.push(hold.stop(Why::PlanLost));
                    continue;
                }
                Stage::Applying { digest, .. } => {
                    hold.stage = Stage::Settling {
                        digest: std::mem::take(digest),
                        relinked: true,
                        out: true,
                        looking: Looking::Due,
                    };
                }
                Stage::Settling {
                    relinked, looking, ..
                } => {
                    *relinked = true;
                    // A read lost with the link isn't sent again by itself.
                    if matches!(looking, Looking::Plan(_) | Looking::Settings { .. }) {
                        *looking = Looking::Done { waiting: false };
                    }
                }
            }
            let due = matches!(
                hold.stage,
                Stage::Settling {
                    looking: Looking::Due,
                    ..
                }
            );
            if linked && due {
                number += 1;
                steps.extend(hold.look(number));
            }
        }
        self.numbers = number;
        steps
    }
}

/* -------------------------------------------------------------- saving */

/// Why Save program can't be pressed now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked {
    /// This opening's own press is still out, or there is no telling yet
    /// what it came to.
    Pending,
    /// This opening saved its program.
    Saved,
    /// A press from another opening holds the slug.
    Held,
    /// Settings is changing this computer's safety level. The window says so,
    /// since [`Saves`] knows only its own presses.
    LevelChanging,
    /// The settings changed, and the form reads them again.
    Rechecking,
    /// No link to the daemon.
    NoLink,
    /// The form stops it.
    Form(form::Blocked),
    /// The variables stop it.
    Variables(variables::Blocked),
}

impl Blocked {
    pub fn words(self) -> Option<&'static str> {
        match self {
            Self::Pending | Self::Saved | Self::Rechecking | Self::NoLink => None,
            Self::Held => Some(HELD),
            Self::LevelChanging => Some(LEVEL_CHANGING),
            Self::Form(blocked) => blocked.words(),
            Self::Variables(blocked) => blocked.words(),
        }
    }
}

/// The reads a press that stopped leaves to be sent: the form's settings
/// ([`Saving::settings_answered`]) and the vault's list
/// ([`Variables::vault_answered`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reads {
    pub settings: Option<Asked>,
    pub vault: Option<Asked>,
}

/// Save program as one opening of the dialog has it.
#[derive(Debug, Default)]
pub struct Saving {
    /// The press that is out.
    attempt: Option<u64>,
    /// Why the last press saved nothing.
    said: Option<Why>,
    /// The settings changed, and only an answer to this read of them, or to
    /// a later one, lets the person press again.
    recheck: Option<Asked>,
    program: Option<Program>,
}

impl Saving {
    /// The press that is out, for [`Saves::progress`].
    pub fn attempt(&self) -> Option<u64> {
        self.attempt
    }

    /// Why the last press saved nothing.
    pub fn said(&self) -> Option<&Why> {
        self.said.as_ref()
    }

    /// The program this opening saved, which can be installed next.
    pub fn program(&self) -> Option<&Program> {
        self.program.as_ref()
    }

    /// The approval of what the opening shows now, whether or not it can be
    /// pressed: what an answer to its press is judged by.
    pub fn shows(
        opening: u64,
        form: &Form,
        variables: &Variables,
        link: Option<u64>,
    ) -> Result<Approval, Blocked> {
        let reviewed = review(form, variables)?;
        Ok(Approval {
            opening,
            link: link.ok_or(Blocked::NoLink)?,
            operation: operation(&reviewed),
            reviewed,
        })
    }

    /// What Save program approves now, or why it can't be pressed.
    pub fn approval(
        &self,
        opening: u64,
        saves: &Saves,
        form: &Form,
        variables: &Variables,
        link: Option<u64>,
    ) -> Result<Approval, Blocked> {
        if self.attempt.is_some() {
            return Err(Blocked::Pending);
        }
        if self.program.is_some() {
            return Err(Blocked::Saved);
        }
        let approval = Self::shows(opening, form, variables, link)?;
        if self.recheck.is_some() {
            return Err(Blocked::Rechecking);
        }
        if saves.held(&approval.reviewed.checked.slug) {
            return Err(Blocked::Held);
        }
        Ok(approval)
    }

    /// The press went out as `attempt`.
    pub fn pressed(&mut self, attempt: u64, variables: &mut Variables) {
        self.attempt = Some(attempt);
        self.said = None;
        variables.pressed();
    }

    /// What this opening's press came to. Everything the person filled in
    /// stays; what comes back are the reads to send now. A report of another
    /// press changes nothing.
    pub fn report(&mut self, report: &Report, form: &mut Form, variables: &mut Variables) -> Reads {
        let mut reads = Reads::default();
        if self.attempt != Some(report.attempt) {
            return reads;
        }
        self.attempt = None;
        match &report.what {
            What::Saved(program) => self.program = Some(program.clone()),
            What::Stopped { why, keys } => {
                variables.stopped(keys);
                if variables.needs_vault() {
                    reads.vault = Some(variables.ask_vault());
                }
                if matches!(why, Why::Changed | Why::Mismatch) {
                    reads.settings = Some(form.ask_settings());
                    self.recheck = reads.settings;
                }
                self.said = Some(why.clone());
            }
        }
        reads
    }

    /// A read of the form's settings answered: hands it to the form
    /// ([`Form::settings_answered`]). After the settings changed, Save
    /// program can be pressed again only once the form holds what a read
    /// sent since then found; after a failed one the form itself waits. True
    /// when anything shown changed.
    pub fn settings_answered(
        &mut self,
        form: &mut Form,
        asked: Asked,
        show: Option<&Show>,
    ) -> bool {
        let changed = form.settings_answered(asked, show);
        let held = show.zip(form.settings()).is_some_and(|(show, held)| {
            let servers = show.effective.get("servers").and_then(Value::as_object);
            held.generation() == show.base_generation
                && servers.map_or(held.servers().is_empty(), |servers| {
                    servers == held.servers()
                })
        });
        let again = self
            .recheck
            .take_if(|since| held && asked.0 >= since.0)
            .is_some();
        changed || again
    }
}

#[cfg(test)]
mod tests;
