//! Removing an installed package, as the Catalog side asks and does it.
//!
//! "Remove…" reads what removing the package from everything would do
//! (Entorhinal's preview: the uses it detaches, the projects that go back
//! to their kind's default memory pack, and the plan's digest), and the
//! side shows that in a box with one action: removing it from every user
//! and uninstalling it, in one press. For a persona that is moving its
//! Alfonsos to the standard Alfonso persona, which Prefrontal does itself
//! when Entorhinal detaches the persona's use. A use Entorhinal can't
//! detach, such as a kind of project whose default the pack is, leaves no
//! action, only why.
//!
//! The press passes the input gate and names the plan's digest, so
//! Entorhinal removes exactly what the box showed, or refuses when anything
//! changed; then the preview is read again and the person confirms the new
//! plan. A retry of the same plan keeps its request key.

use std::collections::HashMap;

use super::used_by::{Group, all_of, groups, number, users};
use crate::gate::Operation;
use crate::phrases::{and_list, capitalized};
use crate::wire::Op;
use crate::wire::cloud_catalog::browse::{Kind, Package};
use crate::wire::projects::catalog_remove::{Leaving, Plan, PlanAnswer, RemoveAnswer};
use crate::wire::projects::catalog_uses::{Use, User, UserKind};

pub const REMOVE: &str = "Remove\u{2026}";
pub const READING: &str = "Reading what uses it\u{2026}";
pub const CANCEL: &str = "Cancel";
pub const CLOSE: &str = "Close";
pub const REMOVING: &str = "Removing\u{2026}";
pub const STALE: &str = "What uses it changed since you looked. Check it again.";
pub const UNINSTALLS: &str = "Removing it uninstalls it from all your computers.";
pub const NOTHING: &str = "Nothing uses it.";
pub const INCOMPLETE: &str = "The removal list is incomplete. Check that the main computer is online, then open Remove again.";
pub const UNCONFIRMED: &str =
    "The main computer didn’t confirm the removal. Check that it’s online, then check the Catalog.";

/// How a line of the box reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// The box's own words.
    Text,
    /// The quieter line under them.
    Quiet,
    /// A refusal or a change since the person looked.
    Notice,
}

/// What the box shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoveBox {
    pub title: String,
    pub groups: Vec<Group>,
    pub lines: Vec<(Tone, String)>,
    /// The one action, when there is one, and whether it can be pressed.
    pub button: Option<(String, bool)>,
    /// Cancel beside an action, Close without one.
    pub close: &'static str,
}

/// Where a removal's write stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    Removing,
    Removed,
    Unconfirmed,
    /// Refused, in Entorhinal's words; the same plan can be confirmed again
    /// under the same key.
    Failed(&'static str),
    CannotAsk(&'static str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Write {
    pub key: String,
    /// The digest of the plan the person confirmed.
    pub digest: String,
    pub stage: Stage,
}

/// One package's removal.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Removing {
    /// The preview; none while its read is out.
    pub plan: Option<PlanAnswer>,
    plan_out: bool,
    pub write: Option<Write>,
    /// The plan was read again because the one confirmed had changed.
    pub stale: bool,
    /// The person asked to see every package that goes along.
    all_leaving: bool,
}

impl Removing {
    /// The plan the box confirms, once read.
    pub fn plan(&self) -> Option<&Plan> {
        match self.plan.as_ref()? {
            PlanAnswer::Plan(plan) => Some(plan),
            PlanAnswer::Blocked(_) | PlanAnswer::Refused(_) => None,
        }
    }
}

/// The removals asked for while the app runs, and the request key of each
/// package and plan, so a retry goes out under its key.
#[derive(Clone, Debug, Default)]
pub struct Removals {
    keys: HashMap<(String, String), String>,
    packages: HashMap<String, Removing>,
}

impl Removals {
    pub fn clear_cannot_ask(&mut self, package: &str) -> bool {
        let Some(removing) = self.packages.get_mut(package) else {
            return false;
        };
        let Some(write) = removing
            .write
            .as_ref()
            .filter(|write| matches!(write.stage, Stage::CannotAsk(_)))
        else {
            return false;
        };
        // The service remembers the refusal under the old request key.
        self.keys.remove(&(package.into(), write.digest.clone()));
        removing.write = None;
        true
    }

    pub fn of(&self, package: &str) -> Option<&Removing> {
        self.packages.get(package)
    }

    /// Has the box name every package that goes along with `package`.
    pub fn show_all_leaving(&mut self, package: &str) {
        if let Some(removing) = self.packages.get_mut(package) {
            removing.all_leaving = true;
        }
    }

    /// Whether `package`'s removal is out.
    pub fn out(&self, package: &str) -> bool {
        self.of(package)
            .and_then(|removing| removing.write.as_ref())
            .is_some_and(|write| write.stage == Stage::Removing)
    }

    /// `package`'s plan is read, at "Remove…": true unless that read or the
    /// removal is already out. What an earlier removal came to is left
    /// behind.
    pub fn previewing(&mut self, package: &str) -> bool {
        if self.out(package) {
            return false;
        }
        let removing = self.packages.entry(package.to_owned()).or_default();
        if removing.plan_out {
            return false;
        }
        *removing = Removing {
            plan_out: true,
            ..Removing::default()
        };
        true
    }

    /// `package`'s plan answered; true when what is drawn changed.
    pub fn planned(&mut self, package: &str, answer: PlanAnswer) -> bool {
        let Some(removing) = self.packages.get_mut(package) else {
            return false;
        };
        removing.plan_out = false;
        removing.plan = Some(answer);
        true
    }

    /// The key the removal of `package` by the plan `digest` goes out
    /// under: the one it had when the person retries it, or `fresh`.
    pub fn key(&mut self, package: &str, digest: &str, fresh: impl FnOnce() -> String) -> String {
        self.keys
            .entry((package.to_owned(), digest.to_owned()))
            .or_insert_with(fresh)
            .clone()
    }

    /// The removal of `package` by the plan `digest` went out under `key`.
    pub fn removing(&mut self, package: &str, digest: &str, key: String) {
        if let Some(removing) = self.packages.get_mut(package) {
            removing.stale = false;
            removing.write = Some(Write {
                key,
                digest: digest.to_owned(),
                stage: Stage::Removing,
            });
        }
    }

    /// The removal that went out under `key` ended with `answer`.
    pub fn answered(&mut self, key: &str, answer: RemoveAnswer) -> Answered {
        let Some((package, removing)) = self.packages.iter_mut().find(|(_, removing)| {
            removing
                .write
                .as_ref()
                .is_some_and(|write| write.key == key && write.stage == Stage::Removing)
        }) else {
            return Answered::default();
        };
        let package = package.clone();
        let mut done = Answered {
            changed: true,
            ..Answered::default()
        };
        match answer {
            RemoveAnswer::Removed => {
                if let Some(write) = removing.write.as_mut() {
                    write.stage = Stage::Removed;
                }
                done.finished = Some(package);
            }
            // The plan is read again, and the person confirms the new one.
            RemoveAnswer::Stale => {
                removing.write = None;
                removing.stale = true;
                removing.plan = None;
                removing.plan_out = true;
                done.preview = Some(package);
            }
            RemoveAnswer::Unconfirmed => {
                // Retire the plan to disarm even a press that was queued
                // before this reply. Keep the request key for the same plan.
                removing.plan = None;
                if let Some(write) = removing.write.as_mut() {
                    write.stage = Stage::Unconfirmed;
                }
            }
            RemoveAnswer::Refused(words) => {
                if let Some(write) = removing.write.as_mut() {
                    write.stage = Stage::Failed(words);
                }
            }
            RemoveAnswer::CannotAsk(words) => {
                if let Some(write) = removing.write.as_mut() {
                    write.stage = Stage::CannotAsk(words);
                }
            }
        }
        done
    }
}

/// What a removal's answer changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answered {
    pub changed: bool,
    /// The package whose plan is read again.
    pub preview: Option<String>,
    /// The package now removed, whose record and uses are read again.
    pub finished: Option<String>,
}

/// The gate's operation for removing `package` by the plan whose digest is
/// `digest`, under `key`: the press authorizes that plan only.
pub fn remove_operation(package: &str, digest: &str, key: &str) -> Operation {
    Operation {
        kind: Op::CatalogRemoveFromAll.name(),
        target: format!("{}:{package}", package.len()),
        choice: format!("{}:{key}{digest}", key.len()),
    }
}

/// The box for `package`'s removal as it stands. `name` names a user (an
/// Alfonso, a project, a computer or a kind of project) as the app knows
/// it; `short` names a package by its short name.
pub fn removal_box(
    package: &Package,
    removing: &Removing,
    plugin: PluginConsequences<'_>,
    name: impl Fn(&User) -> String,
    short: impl Fn(&str) -> String,
) -> RemoveBox {
    let title = format!("Remove {}?", package.short_name());
    if removing
        .write
        .as_ref()
        .is_some_and(|write| write.stage == Stage::Removed)
    {
        return RemoveBox {
            title: format!("{} is removed", package.short_name()),
            groups: Vec::new(),
            lines: vec![(
                Tone::Text,
                "It\u{2019}s uninstalled from all your computers.".into(),
            )],
            button: None,
            close: CLOSE,
        };
    }
    let mut built = match removing.plan.as_ref() {
        None => RemoveBox {
            title,
            groups: Vec::new(),
            lines: vec![(Tone::Quiet, READING.into())],
            button: None,
            close: CANCEL,
        },
        Some(PlanAnswer::Refused(words)) => RemoveBox {
            title,
            groups: Vec::new(),
            lines: vec![(Tone::Notice, (*words).into())],
            button: None,
            close: CLOSE,
        },
        Some(PlanAnswer::Blocked(uses)) => blocked(package, uses, &name),
        Some(PlanAnswer::Plan(plan)) => {
            if let Some(count) = missing_users(package, plan, plugin.enabled_here) {
                return RemoveBox {
                    title,
                    groups: Vec::new(),
                    lines: vec![
                        (Tone::Text, super::used_by::local_count(count)),
                        (Tone::Notice, INCOMPLETE.into()),
                    ],
                    button: None,
                    close: CLOSE,
                };
            }
            let mut shown = planned(package, plan, &name, &short);
            if package.kind == Kind::Plugin {
                if plugin.connected {
                    shown.lines.push((
                        Tone::Quiet,
                        "What you allowed or blocked for its tools is deleted, too.".into(),
                    ));
                }
                if let Some(name) = plugin.signed_in {
                    shown.lines.push((
                        Tone::Quiet,
                        format!(
                            "You stay signed in to {name} until you remove it in Sign-ins & keys."
                        ),
                    ));
                }
            }
            shown
        }
    };
    if removing.stale {
        built.lines.insert(0, (Tone::Notice, STALE.into()));
    }
    match removing.write.as_ref().map(|write| &write.stage) {
        Some(Stage::Removing) => {
            if let Some((words, enabled)) = built.button.as_mut() {
                *words = REMOVING.into();
                *enabled = false;
            }
        }
        Some(Stage::Unconfirmed) => {
            built.title = "Removal not confirmed".into();
            built.lines = vec![(Tone::Notice, UNCONFIRMED.into())];
            built.close = CLOSE;
        }
        Some(Stage::Failed(words)) => built.lines.push((Tone::Notice, (*words).into())),
        Some(Stage::Removed | Stage::CannotAsk(_)) | None => {}
    }
    built
}

/// Which effects Service Connections and the vault can establish from their
/// lists, apart from what the catalog's own uninstall plan names.
#[derive(Clone, Copy, Default)]
pub struct PluginConsequences<'a> {
    pub connected: bool,
    pub enabled_here: Option<u64>,
    /// The plugin's name, while it uses a known sign-in rather than a key.
    pub signed_in: Option<&'a str>,
}

/// The press and the review both need this check: local access can change
/// without changing the digest of the main computer’s removal plan.
pub fn missing_users(package: &Package, plan: &Plan, enabled_here: Option<u64>) -> Option<u64> {
    if package.kind != Kind::Plugin {
        return None;
    }
    super::used_by::unreported(&package.name, &plan.uses, enabled_here)
}

/// How many packages that go along the box names before it counts the rest.
const LEAVING_SHOWN: usize = 3;

/// The box's quiet line about the packages that go along.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Also {
    /// All of them by name.
    Whole(String),
    /// The first few by name, then a button that shows them all, then the end
    /// of the sentence.
    Cut {
        start: String,
        more: String,
        end: &'static str,
    },
}

/// What removing `package` uninstalls besides it: the packages it brought
/// along that nothing else needs, which the plan the person confirms holds as
/// well. None when only the package itself goes, and before the plan is read.
/// `title` names a package by its title.
pub fn also_removed(
    package: &str,
    removing: &Removing,
    title: impl Fn(&Leaving) -> String,
) -> Option<Also> {
    const END: &str = "which nothing else uses.";
    let removed = |write: &Write| write.stage == Stage::Removed;
    if removing.write.as_ref().is_some_and(removed) {
        return None;
    }
    let names: Vec<String> = removing
        .plan()?
        .leaving
        .iter()
        .filter(|leaving| leaving.name != package)
        .map(title)
        .collect();
    if names.is_empty() {
        return None;
    }
    let rest = names.len().saturating_sub(LEAVING_SHOWN);
    Some(if rest == 0 || removing.all_leaving {
        Also::Whole(format!("Also removes {}, {END}", and_list(&names)))
    } else {
        Also::Cut {
            start: format!("Also removes {}", names[..LEAVING_SHOWN].join(", ")),
            more: format!("and {rest} more"),
            end: END,
        }
    })
}

/// The box for a package a use Entorhinal can't detach keeps.
fn blocked(package: &Package, uses: &[Use], name: &impl Fn(&User) -> String) -> RemoveBox {
    let title = format!("{} can\u{2019}t be removed", package.short_name());
    let kinds: Vec<String> = uses
        .iter()
        .filter(|one| one.user.kind == UserKind::Kind)
        .map(|one| name(&one.user))
        .collect();
    if !kinds.is_empty() {
        return RemoveBox {
            title,
            groups: Vec::new(),
            lines: vec![(
                Tone::Text,
                format!(
                    "It\u{2019}s the default memory pack for {}, so it can\u{2019}t be removed.",
                    and_list(&kinds)
                ),
            )],
            button: None,
            close: CLOSE,
        };
    }
    let who = users(package.kind, uses);
    let subject = if who.len() == 1 {
        format!("{} uses", name(&who[0]))
    } else {
        "They use".into()
    };
    RemoveBox {
        title,
        groups: groups(package.kind, uses),
        lines: vec![(
            Tone::Text,
            format!(
                "{subject} it in a way that can\u{2019}t be ended from here, so it can\u{2019}t be removed."
            ),
        )],
        button: None,
        close: CLOSE,
    }
}

/// The box for a plan Entorhinal can carry out.
fn planned(
    package: &Package,
    plan: &Plan,
    name: &impl Fn(&User) -> String,
    short: &impl Fn(&str) -> String,
) -> RemoveBox {
    let title = format!("Remove {}?", package.short_name());
    let who = users(package.kind, &plan.uses);
    if who.is_empty() {
        return RemoveBox {
            title,
            groups: Vec::new(),
            lines: vec![
                (Tone::Text, NOTHING.into()),
                (Tone::Quiet, UNINSTALLS.into()),
            ],
            button: Some(("Uninstall".into(), true)),
            close: CANCEL,
        };
    }
    let names: Vec<String> = who.iter().map(name).collect();
    let one = (names.len() == 1).then(|| names[0].clone());
    // "both", "all three", or the one user's name.
    let all = one.clone().unwrap_or_else(|| all_of(names.len()));
    let everyone = and_list(&names);
    let agents_only = who.iter().all(|user| user.kind == UserKind::Agent);
    let projects_only = who.iter().all(|user| user.kind == UserKind::Project);
    let mut groups = groups(package.kind, &plan.uses);
    let (lines, button) = match package.kind {
        Kind::Skill if agents_only => {
            let (pins, them) = match &one {
                Some(one) => (format!("{one} pins"), one.clone()),
                None => ("they pin".into(), "them".into()),
            };
            let plan_change = if one.is_some() {
                format!("{everyone} gets a plan change")
            } else {
                "each gets a plan change".into()
            };
            (
                vec![
                    (
                        Tone::Text,
                        format!(
                            "It can\u{2019}t be removed while {pins} it. You can unpin it from {them} first, or do both here."
                        ),
                    ),
                    (
                        Tone::Quiet,
                        format!(
                            "Removing from {all} unpins it from {everyone} ({plan_change}), then uninstalls it from all your computers."
                        ),
                    ),
                ],
                format!("Remove from {all} and uninstall"),
            )
        }
        Kind::Persona if agents_only => (
            vec![(
                Tone::Text,
                format!(
                    "A Fonso always runs on a persona. Removing {} moves {everyone} to the standard Fonso persona, then uninstalls it from all your computers.",
                    package.short_name()
                ),
            )],
            format!("Move {all} and uninstall"),
        ),
        Kind::Flow if agents_only => {
            let (has, them) = match &one {
                Some(one) => (format!("{one} has"), one.clone()),
                None => ("they have".into(), "each of them".into()),
            };
            (
                vec![
                    (
                        Tone::Text,
                        format!("It can\u{2019}t be removed while {has} it on."),
                    ),
                    (
                        Tone::Quiet,
                        format!(
                            "Removing from {all} turns it off for {them}, then uninstalls it from all your computers."
                        ),
                    ),
                ],
                format!("Remove from {all} and uninstall"),
            )
        }
        Kind::MemoryProfile if projects_only => {
            // The projects are named in the words, so no row of them.
            groups.clear();
            let count = capitalized(&number(names.len()));
            let (uses, they, each, their) = match &one {
                Some(_) => ("project uses", "it does", "the project", "Its"),
                None => ("projects use", "they do", "each project", "Their"),
            };
            let defaults: Vec<Option<&str>> = plan
                .project_resets
                .iter()
                .map(|reset| reset.package.as_deref())
                .collect();
            let back = match defaults.first() {
                Some(Some(first)) if defaults.iter().all(|one| *one == Some(*first)) => {
                    format!(
                        "puts {each} back on its kind\u{2019}s default pack ({})",
                        short(first)
                    )
                }
                Some(None) if defaults.iter().all(Option::is_none) => {
                    format!("leaves {each} without a memory pack")
                }
                _ => format!(
                    "puts {each} back on its kind\u{2019}s default pack, or none where its kind has no default"
                ),
            };
            (
                vec![
                    (
                        Tone::Text,
                        format!(
                            "{count} {uses} it: {everyone}. It can\u{2019}t be removed while {they}."
                        ),
                    ),
                    (
                        Tone::Quiet,
                        format!(
                            "Removing it from {all} {back}. {their} memories stay; {}\u{2019}s categories are no longer kept up.",
                            package.short_name()
                        ),
                    ),
                ],
                format!("Remove from {all} and uninstall"),
            )
        }
        _ => {
            let (uses, each) = match &one {
                Some(one) => (format!("{one} uses"), "that use"),
                None => ("they use".into(), "each use"),
            };
            (
                vec![
                    (
                        Tone::Text,
                        format!("It can\u{2019}t be removed while {uses} it."),
                    ),
                    (
                        Tone::Quiet,
                        format!(
                            "Removing from {all} ends {each}, then uninstalls it from all your computers."
                        ),
                    ),
                ],
                format!("Remove from {all} and uninstall"),
            )
        }
    };
    RemoveBox {
        title,
        groups,
        lines,
        button: Some((button, true)),
        close: CANCEL,
    }
}

#[cfg(test)]
mod tests;
