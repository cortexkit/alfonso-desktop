//! Settings' Safety level page: how careful CortexKit is on this computer,
//! the four levels, what the picked one would change here, and its Apply
//! and Undo.
//!
//! The page reads `config.safety_levels` and `config.safety_question` while
//! it is in sight, and again whenever a setting changes. Picking a level
//! changes nothing. Apply passes the input gate as one operation: applying
//! exactly the plans shown, including those that write down matching defaults.
//! An older service makes its plans after the press (`config.plan_level`);
//! they must make exactly the changes the page listed. In either case the
//! plans apply in order. Undo puts back each setting the level wrote
//! with one ordinary plan (`config.plan`, then `config.apply`; undoing a
//! tightening loosens, so Subconscious asks for this computer's check). It
//! is offered only while the level is still the newest settings change, and
//! never after the app starts again: the applied plans it is made from are
//! kept in memory only.

use std::collections::BTreeSet;

use serde_json::Value;
use subc_client_rs::CallError;

use crate::gate::Operation;
use crate::panes::computer_check::{self, VERIFY, VERIFY_MID};
use crate::panes::settings::state::SettingsState;
use crate::phrases::and_list;
use crate::wire::health::ModuleNames;
use crate::wire::maybe_sent;
use crate::wire::settings::safety::{Direction, Entry, Levels, Question, SafetyLevel};
use crate::wire::settings::{Edit, EditAction, PlanView, refusal_sentence, said};

use super::{NOT_SET, module_own_name, module_row, module_title, rows, text_of, words};

#[path = "safety_press.rs"]
mod press;
pub use press::{
    APPLY_ALL_KIND, APPLY_KIND, Answer, Planned, Request, Safety, UNDO_KIND, UndoView,
};
#[path = "safety_review.rs"]
mod review;
pub use review::{RefusedPart, Review, ReviewField};

/* ---------------------------------------------------------------- words */

pub const TITLE: &str = "Safety level";
pub const ABOUT: &str = "How careful CortexKit is on this computer. A level sets many settings \
     at once. After that they are ordinary settings: change any of them on its module\u{2019}s page.";
/// What the page says on a computer whose CortexKit has no safety levels.
pub const OLD: &str = "This computer\u{2019}s CortexKit has no safety levels yet. Update \
     CortexKit to choose one.";
pub const READING: &str = "Reading the safety levels\u{2026}";
pub const READING_REVIEW: &str = "Reading what Apply would write\u{2026}";
pub const REVIEW_NO_REPLY: &str =
    "The service didn\u{2019}t answer. Choose a level to read the review again.";
pub const THIS_COMPUTER: &str = "THIS COMPUTER";
pub const LEVELS: &str = "LEVELS";
/// The spoken name of the four level cards together.
pub const LEVELS_SPOKEN: &str = "Levels";
pub const CUSTOM: &str = "Custom";
pub const MATCHES: &str = "Your settings match this level.";
pub const YOUR_LEVEL: &str = "Your level";
pub const CLOSEST: &str = "Closest to yours";
pub const THE_DEFAULT: &str = "The default";
pub const LOOSER: &str = "Looser";
pub const NEVER_CHANGES: &str = "What never changes, at any level";
pub const STAYS_AS_IT_IS: &str = "STAYS AS IT IS";
/// The same for a screen reader, which would spell capitals out.
pub const STAYS_SPOKEN: &str = "Stays as it is";

pub fn nothing_can_change(level: SafetyLevel) -> String {
    format!("Nothing can be changed to {} right now.", level.name())
}

/// Why Undo did nothing: another setting changed since the level, which
/// Undo would take back too.
pub const UNDO_GONE: &str = "Undo is no longer available: another setting changed since.";

/// Why Apply and Undo wait while the Catalog changes the settings of the
/// programs this computer runs as MCP servers: saving a new one, or changing
/// the sandbox of an installed one.
pub const PROGRAM_SAVING: &str =
    "A local server\u{2019}s settings are being saved. Apply and Undo wait.";

/// The level new installs start at, from a daemon that doesn't say.
const CARRIED_DEFAULT: SafetyLevel = SafetyLevel::Balanced;
/// What holds at every level, from a daemon that doesn't say: the lines
/// that daemons give for their safety levels since core 0.25.66.
const CARRIED_NEVER: [&str; 7] = [
    "Deleting backups, retiring a Fonso, a secret\u{2019}s first use, a bot\u{2019}s \
     permissions, adding a device or a computer, and moving keys always need your approval.",
    "Secrets and keys live only in the vault, never in a file.",
    "Only you answer an approval, and silence never approves anything.",
    "Backups are encrypted before they leave your computer.",
    "Fonsos post on GitHub as their own bot, never as you.",
    "Fonsos can\u{2019}t change CortexKit\u{2019}s settings with their file tools.",
    "A project can only tighten its own rules, never loosen them.",
];
/// What Open gives up, shown while Open is picked.
pub const OPEN_GIVES_UP: &str = "At Open, your Fonsos\u{2019} shell commands have no limits \
     and settings changes apply at once. So a Fonso\u{2019}s command can change \
     CortexKit\u{2019}s settings, and the change takes effect without asking you. Open is for a \
     computer where you watch what your Fonsos do.";

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// The level new installs start at: the question's own, or the daemon's
/// default where the reply doesn't say.
pub fn default_level(question: Option<&Question>) -> SafetyLevel {
    question
        .and_then(|question| question.default)
        .unwrap_or(CARRIED_DEFAULT)
}

/// What never changes at any level: the question's own lines, or the
/// daemon's lines where the reply doesn't give them.
pub fn never_changes(question: Option<&Question>) -> Vec<String> {
    match question.and_then(|question| question.never_changes.as_ref()) {
        Some(lines) if !lines.is_empty() => lines.clone(),
        _ => CARRIED_NEVER.map(str::to_owned).to_vec(),
    }
}

/// The heading over the picked level's lines: "BALANCED IN SHORT".
pub fn in_short(level: SafetyLevel) -> String {
    format!("{} IN SHORT", level.name().to_uppercase())
}

/// The heading over what the picked level would change: "WHAT BALANCED
/// CHANGES ON THIS COMPUTER · 4".
pub fn changes_heading(level: SafetyLevel, n: usize) -> String {
    format!(
        "WHAT {} CHANGES ON THIS COMPUTER \u{b7} {n}",
        level.name().to_uppercase()
    )
}

/// The heading over what the computer's own level sets: "WHAT BALANCED SETS".
pub fn sets_heading(level: SafetyLevel) -> String {
    format!("WHAT {} SETS", level.name().to_uppercase())
}

/// The fold over the settings the picked level would leave as they are.
pub fn already(level: SafetyLevel, n: usize) -> String {
    format!("Already as {} sets them \u{b7} {n}", level.name())
}

pub fn written_down(n: usize) -> String {
    if n == 1 {
        "1 setting already matches and is written down, too".into()
    } else {
        format!("{n} settings already match and are written down, too")
    }
}

pub fn only_written_down(level: SafetyLevel) -> String {
    format!(
        "Everything already matches {}. Apply writes it down, so that an update can\u{2019}t change it.",
        level.name()
    )
}

/// A level card's quiet line: "Changes 4 settings here".
pub fn changes_here(n: usize) -> String {
    format!("Changes {} here", plural(n, "setting", "settings"))
}

/// The line under a setting the level would change: what it is set to now.
pub fn now(words: &str) -> String {
    format!("Now: {words}")
}

/// The foot's button.
pub fn apply_button(level: SafetyLevel, check: Check) -> String {
    match check {
        Check::Asks(_) => format!("{VERIFY} to apply {}", level.name()),
        Check::None | Check::MayAsk => format!("Apply {}", level.name()),
    }
}

/// What the foot says the picked level would do.
pub fn foot_words(level: SafetyLevel, n: usize, check: Check) -> String {
    let name = level.name();
    let settings = plural(n, "setting", "settings");
    match check {
        Check::Asks(looser) => format!(
            "{name} changes {settings}. It loosens {looser} of them, so this computer asks you \
             to {VERIFY_MID}."
        ),
        Check::MayAsk => {
            format!("{name} changes {settings}. This computer may ask you to {VERIFY_MID}.")
        }
        Check::None => format!(
            "{name} changes {settings}. It only makes rules stricter, so it applies without asking."
        ),
    }
}

/// While this computer's check is open.
pub fn waiting() -> &'static str {
    computer_check::WAITING
}

/// After the person declined this computer's check.
pub const DECLINED: &str = concat!(
    "Nothing changed. ",
    computer_check::verify_its_you!(did_not_complete),
    "."
);

/// The Undo button.
pub fn undo_button() -> String {
    computer_check::verify_to("Undo")
}

/// What the first card says beside Undo: "Changed from Custom just now."
pub fn changed_from(from: &str, ago: &str) -> String {
    format!("Changed from {from} {ago}.")
}

/// Some modules' settings changed and others didn't.
pub fn partly(changed: &[String], unchanged: &[String], why: &str, level: SafetyLevel) -> String {
    format!(
        "{} changed. {} didn\u{2019}t: {why}. Apply {} again to finish.",
        and_list(changed),
        and_list(unchanged),
        level.name()
    )
}

/// Why a module's settings didn't change: a settings file changed after
/// the plan was made.
pub fn file_changed(unchanged: usize) -> &'static str {
    if unchanged == 1 {
        "its settings changed while this was applying"
    } else {
        "some settings changed while this was applying"
    }
}

/// The status card's title and the sentence under it.
pub fn status(levels: &Levels) -> (String, String) {
    match (levels.matches, levels.nearest) {
        (Some(level), _) => (level.name().to_owned(), MATCHES.to_owned()),
        (None, Some(nearest)) => {
            let n = changes(levels, nearest).len();
            let differ = if n == 1 {
                "1 of them differs".to_owned()
            } else {
                format!("{n} of them differ")
            };
            (
                CUSTOM.to_owned(),
                format!(
                    "Your settings are closest to {}. {differ} from it.",
                    nearest.name()
                ),
            )
        }
        (None, None) => (CUSTOM.to_owned(), String::new()),
    }
}

/* ---------------------------------------------------------------- rules */

/// Whether applying a level takes this computer's check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    /// Every setting it changes gets stricter: it applies without asking.
    None,
    /// It loosens this many settings, so the check comes.
    Asks(usize),
    /// Which way some setting moves can't be told, so the check may come.
    MayAsk,
}

/// The settings `level` would change: the ones it sets that aren't at it.
pub fn changes(levels: &Levels, level: SafetyLevel) -> Vec<&Entry> {
    levels
        .entries
        .iter()
        .filter(|entry| entry.at(level).is_some() && !entry.matched.contains(&level))
        .collect()
}

/// The settings `level` sets that are already as it sets them.
pub fn same(levels: &Levels, level: SafetyLevel) -> Vec<&Entry> {
    levels
        .entries
        .iter()
        .filter(|entry| entry.at(level).is_some() && entry.matched.contains(&level))
        .collect()
}

/// Which way `level` moves `entry`: Subconscious's word, or from a daemon
/// too old to say, what the levels the setting is at now tell. A setting at
/// no level can't be told.
pub fn direction(entry: &Entry, level: SafetyLevel) -> Direction {
    if let Some(direction) = entry.at(level).and_then(|value| value.direction) {
        return direction;
    }
    let at = &entry.matched;
    if at.contains(&level) {
        Direction::Same
    } else if at.is_empty() {
        Direction::Unknown
    } else if at.iter().all(|at| *at > level) {
        Direction::Loosens
    } else if at.iter().all(|at| *at < level) {
        Direction::Tightens
    } else {
        Direction::Unknown
    }
}

/// Whether applying `level` takes this computer's check. A level only
/// tightens when every setting it changes tightens.
pub fn check(levels: &Levels, level: SafetyLevel) -> Check {
    let changes = changes(levels, level);
    let looser = changes
        .iter()
        .filter(|entry| direction(entry, level) == Direction::Loosens)
        .count();
    if looser > 0 {
        Check::Asks(looser)
    } else if changes
        .iter()
        .all(|entry| direction(entry, level) == Direction::Tightens)
    {
        Check::None
    } else {
        Check::MayAsk
    }
}

/// What a setting is set to now, in its module's sentence: the line of a
/// level it is at, "Not set" where nothing sets it, and otherwise its value
/// in plain words.
pub fn now_words(entry: &Entry) -> String {
    if let Some(line) = entry
        .matched
        .iter()
        .find_map(|level| entry.at(*level))
        .map(|value| value.line.clone())
    {
        return line;
    }
    match &entry.current {
        Value::Null => NOT_SET.to_owned(),
        Value::Bool(true) => "On".to_owned(),
        Value::Bool(false) => "Off".to_owned(),
        Value::String(_) => rows::choice_name(&entry.current),
        other => text_of(other),
    }
}

/// The module's name as Settings' list names it.
pub fn module_name(state: &SettingsState, names: &ModuleNames, entry: &Entry) -> String {
    match module_row(state, &entry.module_id) {
        Some(row) => module_title(row, names),
        None => names
            .display_name(&entry.module_id)
            .map(str::to_owned)
            .or_else(|| {
                Some(entry.display_name.clone())
                    .filter(|name| !name.trim().is_empty() && *name != entry.module_id)
            })
            .unwrap_or_else(|| module_own_name(&entry.module_id)),
    }
}

pub fn refused_part_name(state: &SettingsState, names: &ModuleNames, part: &RefusedPart) -> String {
    part.display_name
        .clone()
        .unwrap_or_else(|| super::file_change::module_name(state, names, &part.module_id))
}

/// `entries` by module, in the order the reply first names each module.
pub fn by_module<'a>(entries: &[&'a Entry]) -> Vec<Vec<&'a Entry>> {
    let mut groups: Vec<Vec<&Entry>> = Vec::new();
    for entry in entries.iter().copied() {
        match groups
            .iter_mut()
            .find(|group| group[0].module_id == entry.module_id)
        {
            Some(group) => group.push(entry),
            None => groups.push(vec![entry]),
        }
    }
    groups
}

/// What a card says at its end.
pub fn aside(
    levels: &Levels,
    question: Option<&Question>,
    level: SafetyLevel,
) -> Option<&'static str> {
    if levels.matches == Some(level) {
        Some(YOUR_LEVEL)
    } else if levels.matches.is_none() && levels.nearest == Some(level) {
        Some(CLOSEST)
    } else if default_level(question) == level {
        Some(THE_DEFAULT)
    } else {
        None
    }
}

/// A card's quiet line: how many settings the level would change, for a
/// level the computer isn't at.
pub fn card_note(levels: &Levels, level: SafetyLevel) -> Option<String> {
    let n = changes(levels, level).len();
    (levels.matches != Some(level) && n > 0).then(|| changes_here(n))
}

/// The changes `level` would make, as the gate and the plans are checked
/// against them: each setting and the value the level gives it, in the
/// page's order.
fn listed(levels: &Levels, level: SafetyLevel) -> Vec<Listed> {
    changes(levels, level)
        .into_iter()
        .filter_map(|entry| {
            Some(Listed {
                module_id: entry.module_id.clone(),
                path: entry.path.clone(),
                value: entry.at(level)?.value.clone(),
            })
        })
        .collect()
}

/// One change the page lists.
#[derive(Clone, Debug, PartialEq)]
struct Listed {
    module_id: String,
    path: String,
    value: Value,
}

/// Whether `plans` make exactly the `listed` changes, every one applicable:
/// each listed setting once, to the listed value, and nothing else.
fn plans_match(plans: &[PlanView], listed: &[Listed]) -> bool {
    let mut made = Vec::new();
    for plan in plans {
        // A plan that left out a part that doesn't run, or says nothing is
        // left to approve, isn't one of the level's plans.
        if !plan.can_apply() || plan.nothing_to_approve || !plan.waiting_modules.is_empty() {
            return false;
        }
        for field in &plan.fields {
            if field.project_id.is_some() {
                return false;
            }
            made.push((
                field.module_id.as_str(),
                field.path.as_str(),
                field.new.as_ref(),
            ));
        }
    }
    let unique: BTreeSet<(&str, &str)> = made.iter().map(|(m, p, _)| (*m, *p)).collect();
    unique.len() == made.len()
        && made.len() == listed.len()
        && listed.iter().all(|change| {
            made.iter().any(|(module, path, value)| {
                *module == change.module_id && *path == change.path && *value == Some(&change.value)
            })
        })
}

/// The modules a plan changes, in the order its fields name them.
fn plan_modules(plan: &PlanView) -> Vec<String> {
    let mut modules: Vec<String> = Vec::new();
    for field in &plan.fields {
        if !modules.contains(&field.module_id) {
            modules.push(field.module_id.clone());
        }
    }
    modules
}

/// The edits that put back each setting `plans` changed, as it was before
/// the first plan that changed it: the person's own value set again, or,
/// where the value came from a lower layer, the person's own taken out so
/// that layer shows through. None where Subconscious didn't show an old
/// value (`redacted`), or a change wasn't to the person's own settings:
/// then there is nothing Undo can put back exactly.
fn reverse_edits(plans: &[PlanView]) -> Option<Vec<Edit>> {
    let mut edits: Vec<Edit> = Vec::new();
    for plan in plans {
        let fields = plan
            .raw
            .get("plan")?
            .get("changeset")?
            .get("fields")?
            .as_array()?;
        for field in fields {
            let module_id = field.get("module_id")?.as_str()?;
            let path = field.get("path")?.as_str()?;
            if !field.get("project_id").is_none_or(Value::is_null) {
                return None;
            }
            let old = field.get("old")?;
            let kind = old.get("kind").and_then(Value::as_str);
            if kind == Some("redacted") {
                return None;
            }
            if edits
                .iter()
                .any(|edit| edit.module_id == module_id && edit.path == path)
            {
                continue;
            }
            let own = field.get("old_source").and_then(Value::as_str) == Some("user");
            let action = if own {
                if kind != Some("value") {
                    return None;
                }
                EditAction::Set(old.get("value")?.clone())
            } else {
                EditAction::Remove
            };
            edits.push(Edit {
                module_id: module_id.to_owned(),
                layer: "user".to_owned(),
                path: path.to_owned(),
                workspace_id: None,
                project_id: None,
                action,
            });
        }
    }
    Some(edits)
}

/// Whether applying `plan` may open this computer's check: a sealed
/// install asks unless the plan only tightens rules.
pub fn plan_asks(plan: &PlanView) -> bool {
    plan.asks()
}

/// How Subconscious answered one apply. One that may have reached it is
/// lost, an answer the app couldn't read included.
pub fn apply_answer(result: Result<u64, &CallError>) -> Answer {
    match result {
        Ok(generation) => Answer::Applied(generation),
        Err(CallError::Module(body)) if body.code == "operator_declined" => Answer::Declined,
        Err(CallError::Module(body)) if body.code == "config_changed_since_review" => {
            Answer::Changed
        }
        Err(error) if maybe_sent(error) => Answer::Lost,
        Err(error) => Answer::Failed(said(error)),
    }
}

/// Whether a refusal says this daemon has no safety levels at all.
pub fn no_levels(error: &CallError) -> bool {
    matches!(
        error,
        CallError::Module(body) if crate::wire::not_offered(&body.code)
    )
}

/// What a read of the page found: the levels, or why they couldn't be read.
#[derive(Clone, Debug, PartialEq)]
pub enum Read {
    Levels(Box<Levels>),
    /// This computer's CortexKit has no safety levels.
    Old,
    Failed(String),
}

/// What the foot says after a press ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    Declined,
    /// Some plans applied and the rest didn't.
    Partly {
        level: SafetyLevel,
        changed: Vec<String>,
        unchanged: Vec<String>,
        why: Why,
    },
    /// Nothing applied, in words for the person.
    Refused(String),
}

/// Why the rest of a level's plans didn't apply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// A settings file changed after the plans were made.
    FileChanged,
    /// The person declined this computer's check.
    Declined,
    /// Subconscious refused, in words for the person.
    Said(String),
}

impl Said {
    /// The words, with module ids named by `name`.
    pub fn words(&self, name: &dyn Fn(&str) -> String) -> String {
        match self {
            Self::Declined => DECLINED.to_owned(),
            Self::Partly {
                level,
                changed,
                unchanged,
                why,
            } => {
                let changed: Vec<String> = changed.iter().map(|id| name(id)).collect();
                let unchanged: Vec<String> = unchanged.iter().map(|id| name(id)).collect();
                let why = match why {
                    Why::FileChanged => file_changed(unchanged.len()).to_owned(),
                    Why::Declined => {
                        computer_check::verify_its_you!(did_not_complete_mid).to_owned()
                    }
                    Why::Said(said) => said.trim_end_matches('.').to_owned(),
                };
                partly(&changed, &unchanged, &why, *level)
            }
            Self::Refused(why) => why.clone(),
        }
    }

    /// Whether the words are a fault, drawn in the danger colour.
    pub fn fault(&self) -> bool {
        !matches!(self, Self::Declined)
    }
}

/// What a refusal says when nothing applied because a file changed.
fn changed_since() -> String {
    refusal_sentence("config_changed_since_review")
        .unwrap_or(words::PLAN_BASE_CHANGED)
        .to_owned()
}

#[cfg(test)]
#[path = "safety_tests.rs"]
mod tests;
