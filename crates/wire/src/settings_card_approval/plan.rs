//! What a settings card asks for, read strictly from the card as Approvals
//! served it. A signature covers the whole plan by its digest, so the plan
//! counts as one this computer may approve only when every part of it is
//! something the card shows. One member this app doesn't know is enough to
//! keep Approve off.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::{Map, Value, json};

mod change_key;
mod parts;
pub(super) use change_key::ChangeKey;
pub use parts::{File, FileOperation, FileScope, Level, LevelChange, OwnChange, Parts, Replaced};

/// The kind of card that asks for a change of a computer's settings.
pub const KIND: &str = "config_plan";

/// The principal of Connected Devices, the only one that files these cards.
pub(crate) const FILER: &str = "reserved:callosum";

/// The plan's members this app knows and the card accounts for.
const PLAN: [&str; 9] = [
    "affected_projects",
    "apply",
    "base_revision",
    "changes",
    "files",
    "plan_digest",
    "policy_changes",
    "replaces_unreadable_settings",
    "safety_level",
];
const CHANGE: [&str; 8] = [
    "apply",
    "module_id",
    "new",
    "new_source",
    "old",
    "old_source",
    "path",
    "project_id",
];
const APPLY: [&str; 4] = ["modules", "operation", "review", "rollback_to"];

const MODULE: [&str; 7] = [
    "deferred_live_fields",
    "explanation",
    "module_id",
    "transition",
    "waits_for_daemon_restart",
    "waits_for_next_start",
    "whole_generation",
];

/// When a module's changes take effect, for each way the card has words
/// for: the name a plan gives it, whether it waits for Subconscious to
/// restart, and what Subconscious says of it. The card says the same in its
/// own words, so a plan that says anything else has something unshown.
const TAKES_EFFECT: [(&str, bool, &str); 3] = [
    ("live", false, AFTER_CHECKS),
    ("module_restart", false, AFTER_CHECKS),
    (
        "daemon_restart",
        true,
        "The complete generation takes effect when the daemon next restarts. Approval does not restart the daemon or interrupt running modules.",
    ),
];
const AFTER_CHECKS: &str = "The complete generation activates only after every required transition and readiness check finishes.";

/// Members that would add something to answer, choose or read before an
/// approval, or widen what it covers. A settings card carries none of them.
const FOREIGN: [&str; 6] = [
    "appliesTo",
    "cardPicks",
    "inputs",
    "picksDigest",
    "secretUse",
    "transientPreview",
];

/// Why a settings card can't be approved on this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unreadable {
    /// The card around the plan: its filer, its choices, its default, or a
    /// member that belongs to another kind of card.
    Card,
    /// The plan has a part this app doesn't know.
    Plan,
    Digest,
    BaseRevision,
    /// No change, or one with a part this app doesn't know.
    Change,
    /// A value the card can't show for what it is.
    Value,
    /// Where a value comes from isn't given, isn't known, or is a workspace.
    Source,
    /// A step of applying the plan beyond the changes themselves.
    Apply,
    /// A project or workspace this app can't name, or can't tell from
    /// another by name.
    Project,
    /// The settings files the plan writes or accepts: a row this app doesn't
    /// know, or a second one for a file.
    File,
    SafetyLevel,
    /// The change of CortexKit's own settings file, or another change of its
    /// kind.
    OwnSettings,
    /// The settings file the plan replaces because it can't be read.
    Replaced,
}

/// Each project and workspace a plan names, by id, with the name the card
/// shows for it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Names {
    projects: BTreeMap<String, String>,
    workspaces: BTreeMap<String, String>,
}

/// The parts of a readable plan a signature names, and the projects and
/// workspaces it is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Signable {
    pub(super) digest: String,
    pub(super) base_revision: String,
    projects: BTreeSet<String>,
    workspaces: BTreeSet<String>,
    /// How each module the plan says it affects takes its changes, all of
    /// them together. A plan that names none changes its settings at once.
    transitions: BTreeMap<String, String>,
}

/// A settings card's plan as Approvals served it. Two are equal only when
/// every byte of meaning in them is, known to this app or not.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    served: Value,
    parts: Parts,
    signable: Result<Signable, Unreadable>,
    /// What declining does, from the approval card. It can change
    /// the review, never the material to sign.
    pub answer_note: Option<&'static str>,
    /// Only the service that requested approval can say what declining does.
    pub decline_does: phone_approval::NoDoes,
}

impl Plan {
    /// The plan of `card`, the card's own object, whether it can be approved
    /// here or not; none for any other kind of card.
    pub(crate) fn read(card: &Value) -> Option<Arc<Self>> {
        (card.get("kind").and_then(Value::as_str) == Some(KIND)).then(|| {
            let served = card.get("configPlan").cloned().unwrap_or(Value::Null);
            let (parts, told) = served
                .as_object()
                .map_or_else(|| (Parts::default(), Ok(())), Parts::read);
            let signable = around(card).and_then(|()| signable(&served, &parts, told));
            let answer_note = answer_note(card);
            use phone_approval::NoDoes;
            let decline_does = match card.get("declineDoes") {
                Some(effect) if effect == "restores_the_file" => NoDoes::PutsBack,
                Some(effect) if effect == "leaves_the_file" => NoDoes::LeavesTheFile,
                None if answer_note.is_some() => NoDoes::LeavesTheFile,
                None if card.get("answerNote").is_none() => NoDoes::NotSaid,
                _ => NoDoes::NotKnown,
            };
            Arc::new(Self {
                served,
                parts,
                signable,
                answer_note,
                decline_does,
            })
        })
    }

    pub(super) fn signable(&self) -> Result<&Signable, Unreadable> {
        self.signable.as_ref().map_err(|why| *why)
    }

    /// The local file review and a delivered card can name one decision.
    /// This is for navigation only. An answer still needs the entire review,
    /// the delivering computer, the card ID and its current round.
    pub fn for_change(&self, digest: &str, revision: u64) -> bool {
        self.answer_note.is_none()
            && self.signable().is_ok_and(|plan| {
                plan.digest == digest && plan.base_revision.parse::<u64>() == Ok(revision)
            })
    }

    pub fn has_digest(&self, digest: &str) -> bool {
        self.signable().is_ok_and(|plan| plan.digest == digest)
    }

    /// What the settings watch may name for this card's waiting plan.
    pub(super) fn listed_digest(&self) -> Option<&str> {
        self.served["plan_digest"].as_str()
    }

    /// A card can point to the local file review even when the card itself
    /// can't say enough to approve. The card's digest and revision are only
    /// a link; the file review reads its own plan before offering a write.
    pub fn points_to_file_change(&self, digest: &str, revision: u64) -> bool {
        self.answer_note.is_none()
            && self.served["plan_digest"].as_str() == Some(digest)
            && self.served["base_revision"]
                .as_str()
                .and_then(|value| value.parse().ok())
                == Some(revision)
    }

    /// What the plan asks for besides its changes, as far as it reads.
    pub fn parts(&self) -> &Parts {
        &self.parts
    }

    /// The names of the projects and workspaces the plan is for, when
    /// everything in the plan can be shown; otherwise why it can't. Two
    /// projects of one name would read as one, so they count as unnamed, and
    /// so do two workspaces.
    pub fn shown_in_full(
        &self,
        project_name: &dyn Fn(&str) -> Option<String>,
        workspace_name: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Names, Unreadable> {
        let signable = self.signable()?;
        Ok(Names {
            projects: named(&signable.projects, project_name)?,
            workspaces: named(&signable.workspaces, workspace_name)?,
        })
    }

    /// How `module`'s changes in the plan take effect, once the plan can be
    /// shown: all of them wait for the slowest one.
    pub fn takes_effect(&self, module: &str) -> Option<&str> {
        let signable = self.signable.as_ref().ok()?;
        signable.transitions.get(module).map(String::as_str)
    }

    /// Whether the plan names a project or a workspace, whose name the card
    /// has to show.
    pub fn needs_names(&self) -> bool {
        self.signable
            .as_ref()
            .is_ok_and(|plan| !(plan.projects.is_empty() && plan.workspaces.is_empty()))
    }
}

/// Earlier cards have the explanation but not the effect code. Never use
/// a free-form note, or the absence of a code alone, to describe a decline.
fn answer_note(card: &Value) -> Option<&'static str> {
    const LEAVES: &str =
        "If you keep the approved ones, the file stays as it is and its new values have no effect.";
    let keeps = card.get("options")?.as_array()?.iter().any(|option| {
        option["id"] == "decline"
            && option["effect"] == "decline"
            && option["label"] == "Keep the approved ones"
    });
    let leaves = match card.get("declineDoes") {
        Some(effect) => effect == "leaves_the_file",
        None => card["answerNote"] == LEAVES,
    };
    (keeps && leaves).then_some(LEAVES)
}

/// The name of each of `ids`, all of them different.
fn named(
    ids: &BTreeSet<String>,
    name_of: &dyn Fn(&str) -> Option<String>,
) -> Result<BTreeMap<String, String>, Unreadable> {
    let mut names = BTreeMap::new();
    for id in ids {
        let name = name_of(id)
            .filter(|name| plain(name) && !name.trim().is_empty())
            .ok_or(Unreadable::Project)?;
        if names.values().any(|other| *other == name) {
            return Err(Unreadable::Project);
        }
        names.insert(id.clone(), name);
    }
    Ok(names)
}

/// The card around the plan: Connected Devices filed it, silence declines
/// it, and it offers exactly Approve and Decline.
fn around(card: &Value) -> Result<(), Unreadable> {
    let text = |name: &str| card.get(name).and_then(Value::as_str);
    let settled = text("requesterLabel") == Some(FILER)
        && text("default") == Some("decline")
        && text("onExpiry") == Some("deny")
        && FOREIGN
            .iter()
            .all(|name| card.get(*name).is_none_or(Value::is_null));
    let choices: Option<BTreeSet<_>> = card
        .get("options")
        .and_then(Value::as_array)
        .filter(|options| options.len() == 2)
        .and_then(|options| options.iter().map(choice).collect());
    let both = BTreeSet::from([(super::APPROVE, "choose"), ("decline", "decline")]);
    (settled && choices == Some(both))
        .then_some(())
        .ok_or(Unreadable::Card)
}

fn choice(option: &Value) -> Option<(&str, &str)> {
    let option = option.as_object()?;
    let text = |name: &str| option.get(name).and_then(Value::as_str);
    text("label").filter(|label| plain(label) && !label.trim().is_empty())?;
    (option.len() == 3).then_some((text("id")?, text("effect")?))
}

/// What a signature names of `plan`, whose `parts` beside its changes read
/// as `told` says.
fn signable(
    plan: &Value,
    parts: &Parts,
    told: Result<(), Unreadable>,
) -> Result<Signable, Unreadable> {
    let plan = known(plan, &PLAN).ok_or(Unreadable::Plan)?;
    let digest = plan
        .get("plan_digest")
        .and_then(Value::as_str)
        .filter(|digest| is_digest(digest))
        .ok_or(Unreadable::Digest)?;
    let base_revision = plan
        .get("base_revision")
        .and_then(Value::as_str)
        .filter(|revision| {
            (1..=20).contains(&revision.len()) && revision.bytes().all(|b| b.is_ascii_digit())
        })
        .ok_or(Unreadable::BaseRevision)?;
    told?;
    // A change of CortexKit's own settings file always starts, stops or
    // restarts modules to match, and the card says so beside that change.
    // It has no words for any other review, or for a way back, so a plan
    // with either would be approved with something unsaid.
    let review = match parts.own {
        Some(_) => json!({"supervisor_reconcile": true}),
        None => Value::Null,
    };
    let apply = plan
        .get("apply")
        .and_then(|apply| known(apply, &APPLY))
        .filter(|apply| {
            apply.get("operation").and_then(Value::as_str) == Some("change")
                && apply.get("review") == Some(&review)
                && apply.get("rollback_to") == Some(&Value::Null)
        })
        .ok_or(Unreadable::Apply)?;
    let transitions = apply
        .get("modules")
        .and_then(Value::as_array)
        .and_then(|modules| transitions(modules))
        .filter(|transitions| parts.own.is_none() || transitions.is_empty())
        .ok_or(Unreadable::Apply)?;
    let changes = plan
        .get("changes")
        .and_then(Value::as_array)
        .filter(|changes| !changes.is_empty() || parts.ask_for_something())
        .ok_or(Unreadable::Change)?;
    let ids = |scope| parts.ids(scope).map(str::to_owned).collect();
    let mut projects: BTreeSet<String> = ids(FileScope::Project);
    let mut touched = BTreeSet::new();
    for one in changes {
        let one = change(one)?;
        projects.extend(one.project.map(str::to_owned));
        touched.insert(one.module);
        // A change can only wait as its module does. A plan that names no
        // module says nothing of a wait.
        let waits = match transitions.get(one.module) {
            Some(transition) => transition,
            None if transitions.is_empty() => "live",
            None => return Err(Unreadable::Apply),
        };
        if one.apply != "live" && one.apply != waits {
            return Err(Unreadable::Apply);
        }
    }
    // A module affected without a change of its own on the card.
    if transitions
        .keys()
        .any(|module| !touched.contains(module.as_str()))
    {
        return Err(Unreadable::Apply);
    }
    Ok(Signable {
        digest: digest.to_owned(),
        base_revision: base_revision.to_owned(),
        projects,
        workspaces: ids(FileScope::Workspace),
        transitions,
    })
}

/// How each affected module takes its changes; none when any of it is
/// something the card has no words for.
fn transitions(modules: &[Value]) -> Option<BTreeMap<String, String>> {
    let mut found = BTreeMap::new();
    for module in modules {
        let module = known(module, &MODULE)?;
        let text = |name: &str| module.get(name).and_then(Value::as_str);
        let id = text("module_id").filter(|id| plain(id) && !id.trim().is_empty())?;
        let (transition, waits, says) = TAKES_EFFECT
            .into_iter()
            .find(|(name, ..)| text("transition") == Some(name))?;
        let as_known = module.get("waits_for_daemon_restart") == Some(&Value::Bool(waits))
            && module.get("waits_for_next_start") == Some(&Value::Bool(false))
            && module.get("whole_generation") == Some(&Value::Bool(true))
            && module.get("deferred_live_fields") == Some(&Value::Array(Vec::new()))
            && text("explanation") == Some(says);
        if !as_known || found.insert(id.to_owned(), transition.to_owned()).is_some() {
            return None;
        }
    }
    Some(found)
}

/// What one readable change is of.
struct Change<'a> {
    module: &'a str,
    project: Option<&'a str>,
    apply: &'a str,
}

/// One change, once everything it says can be shown.
fn change(change: &Value) -> Result<Change<'_>, Unreadable> {
    let change = known(change, &CHANGE).ok_or(Unreadable::Change)?;
    let named = |name: &str| {
        change
            .get(name)
            .and_then(Value::as_str)
            .filter(|text| plain(text) && !text.trim().is_empty())
    };
    let module = named("module_id").ok_or(Unreadable::Change)?;
    named("path").ok_or(Unreadable::Change)?;
    let apply = named("apply")
        .filter(|apply| TAKES_EFFECT.iter().any(|(name, ..)| name == apply))
        .ok_or(Unreadable::Change)?;
    let project = match change.get("project_id") {
        None | Some(Value::Null) => None,
        Some(_) => Some(named("project_id").ok_or(Unreadable::Project)?),
    };
    let hidden = hidden_sides(change.get("old"), change.get("new"));
    // The same hidden value on both sides changes nothing a card could say.
    if hidden == [Some(Hidden::One); 2] {
        return Err(Unreadable::Value);
    }
    let sides = [("old", "old_source"), ("new", "new_source")];
    for ((value, source), hidden) in sides.into_iter().zip(hidden) {
        let source = named(source).ok_or(Unreadable::Source)?;
        let layer = match source {
            "default" | "user" => true,
            "project" => project.is_some(),
            _ => false,
        };
        if !layer {
            return Err(Unreadable::Source);
        }
        match change.get(value).filter(|value| !value.is_null()) {
            Some(value) => {
                if hidden.is_none() && !readable(value) {
                    return Err(Unreadable::Value);
                }
            }
            // Nothing set there reads as the module's own default. Anywhere
            // else the card would have to say what takes its place, and
            // doesn't.
            None if source == "default" => {}
            None => return Err(Unreadable::Value),
        }
    }
    Ok(Change {
        module,
        project,
        apply,
    })
}

/// A side of a change as the settings service hides it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hidden {
    /// A hidden value, with nothing hidden to compare it with.
    One,
    /// The new side, where another hidden value stood before.
    Different,
}

/// Which sides of a change are hidden values, as far as a card can say of
/// them. The digests standing in for two of them only tell whether they
/// differ, and are never shown.
pub fn hidden_sides(old: Option<&Value>, new: Option<&Value>) -> [Option<Hidden>; 2] {
    let (old, new) = (old.and_then(hidden_digest), new.and_then(hidden_digest));
    let changed = match (old, new) {
        (Some(old), Some(new)) if old != new => Hidden::Different,
        _ => Hidden::One,
    };
    [old.map(|_| Hidden::One), new.map(|_| changed)]
}

/// The digest standing in for a value the settings service hides.
fn hidden_digest(value: &Value) -> Option<&str> {
    let value = known(value, &["digest", "kind", "redacted"])?;
    let stands_in = value.get("kind").and_then(Value::as_str) == Some("redacted")
        && value.get("redacted") == Some(&Value::Bool(true));
    let digest = value.get("digest").and_then(Value::as_str)?;
    (stands_in && is_digest(digest)).then_some(digest)
}

fn is_digest(text: &str) -> bool {
    text.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    })
}

/// `value` as an object holding only members in `names`.
fn known<'a>(value: &'a Value, names: &[&str]) -> Option<&'a Map<String, Value>> {
    value
        .as_object()
        .filter(|object| object.keys().all(|name| names.contains(&name.as_str())))
}

/// Whether the card can show `value` for what it is: not a text of nothing
/// but space, which would show as no value, and not the settings service's
/// stand-in for a value it hides.
fn readable(value: &Value) -> bool {
    match value {
        Value::String(text) => plain(text) && !text.trim().is_empty(),
        other => whole(other),
    }
}

fn whole(value: &Value) -> bool {
    match value {
        Value::String(text) => plain(text),
        Value::Array(items) => items.iter().all(whole),
        Value::Object(members) => {
            !members.contains_key("redacted")
                && members
                    .iter()
                    .all(|(name, value)| plain(name) && whole(value))
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => true,
    }
}

/// Whether `text` holds no character that is invisible or reorders the
/// words around it. A line break in a value is drawn as one.
fn plain(text: &str) -> bool {
    text.split(['\n', '\t'])
        .all(|line| line.chars().all(crate::visible_text::shows))
}
