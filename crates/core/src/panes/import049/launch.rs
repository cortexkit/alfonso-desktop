//! What the one press on Import sends: first the registry changes each
//! project needs (a new project registered for its folder, a project moved
//! into the workspace picked, a new workspace made), with the operations the
//! Projects place uses for the same changes; then Prefrontal's
//! `import.start` with every pick. The press authorises all of it as one
//! operation matching the Review page, and so does installing the programs
//! the chats run in, which goes before everything else. After a failure the person can
//! change the picks. Only unchanged steps keep their request keys.
//!
//! An existing project with a head keeps its workspace if it has one.
//! The request names the first chat on the Review page as `head`, the rest
//! as `hires`. If the project has a head when the import starts, Prefrontal
//! makes all the picks hires under that head. A project that comes without a
//! chat is named by its id alone.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;

use crate::gate::Operation;
use crate::wire::Op;
use crate::wire::agent_details::Request;
use crate::wire::import_run::{
    self as wire, NewAlfonso, NewAvatar, ProjectChats, ProjectStart, StartFailure,
};
use crate::wire::projects::{
    self as registry, CheckedStop, Failure, Listing, NewProject, NewWorkspace,
    PRESENCE_UNAVAILABLE, Pending, Write,
};
use crate::wire::settings::lifecycle::OperatorPrompt;

use super::ChatRef;
use super::chats::{Group, GroupKey};
use super::setup::{Models, Setup, Workspace, model, same_name, workspace_of};
use crate::computer_check::VERIFY;
use crate::panes::projects::{new_project_id, new_workspace_id};

/// Everything one press on Import sends, and how far it has gone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    /// The start's request key, which also names the press.
    pub key: String,
    /// Keep generated project and workspace ids stable on a retry, even for
    /// names that have no letters the registry can use in an id.
    fallback: String,
    writes: Vec<Pending>,
    /// The id each project of the review has or gets.
    ids: Vec<(GroupKey, String)>,
    /// The projects that this import added to the registry, by id, also at an
    /// earlier press that then stopped.
    added: BTreeSet<String>,
    start: Request,
    /// Each project's name by its id, for the run's groups.
    pub projects: BTreeMap<String, String>,
    /// Each Alfonso's avatar by its chat, for the run's rows.
    pub avatars: BTreeMap<ChatRef, NewAvatar>,
    /// Its start was accepted. Prefrontal answers that key with the same run
    /// again, so the next start needs a new one.
    accepted: bool,
}

impl Launch {
    /// A folder can become a project between a refused start and the next
    /// Review. Keep the person's choices only for the exact registration
    /// that succeeded, not a different project that now covers this path.
    pub fn registered_id<'a>(&'a self, listing: &Listing, folder: &str) -> Option<&'a str> {
        self.writes
            .iter()
            .filter_map(Pending::registered)
            .find_map(|saved| {
                let id = saved.project_id.as_str();
                let listed = listing.project(id)?;
                (saved.roots.as_ref()?.iter().any(|root| root == folder)
                    && crate::panes::projects::folders(listed)
                        .iter()
                        .any(|root| root.path == folder))
                .then_some(id)
            })
    }

    /// Two projects can share the new workspace made by one assignment.
    pub fn created_workspace_id<'a>(&'a self, listing: &Listing, name: &str) -> Option<&'a str> {
        let spaces = listing.workspaces.as_ref()?;
        self.writes
            .iter()
            .filter_map(Pending::created_workspace)
            .find_map(|(id, made)| {
                (same_name(made, name)
                    && spaces
                        .iter()
                        .any(|space| space.workspace_id.as_deref() == Some(id)))
                .then_some(id)
            })
    }

    /// Build from the current Review page even after a refusal. A lost
    /// answer is recovered by repeating the same start under its first key;
    /// the key must never be reused for a different set of chats or choices.
    pub fn from_review(
        setup: &Setup,
        groups: &[Group],
        listing: &Listing,
        models: &Models,
        mut key: impl FnMut() -> String,
        previous: Option<&Self>,
    ) -> Option<Self> {
        let fallback = previous
            .map(|old| old.fallback.clone())
            .unwrap_or_else(&mut key);
        let mut next = launch(setup, groups, listing, models, key, &fallback)?;
        if let Some(old) = previous {
            next.added.clone_from(&old.added);
            next.added.extend(
                old.writes
                    .iter()
                    .filter(|write| write.registered().is_some() && write.next_op().is_none())
                    .map(|write| write.target().to_owned()),
            );
            for write in &mut next.writes {
                write.resume_import(&old.writes);
            }
            if !old.accepted && next.start.params()["projects"] == old.start.params()["projects"] {
                next.key.clone_from(&old.key);
                next.start.clone_from(&old.start);
            }
        }
        Some(next)
    }

    /// The same launch once its start was accepted, for a Review that follows
    /// a run which made nothing.
    pub fn accepted(mut self) -> Self {
        self.accepted = true;
        self
    }

    /// The id of the project `key` of the review.
    pub fn id_of<'a>(&'a self, key: &'a GroupKey) -> Option<&'a str> {
        match key {
            GroupKey::Project(id) => Some(id),
            GroupKey::Folder(_) => self
                .ids
                .iter()
                .find(|(one, _)| one == key)
                .map(|(_, id)| id.as_str()),
        }
    }

    /// Whether this import added the project `key`, with its workspace.
    pub fn added(&self, key: &GroupKey) -> bool {
        self.id_of(key).is_some_and(|id| {
            let before = self.added.contains(id);
            match self.writes.iter().find(|write| write.target() == id) {
                Some(write) => {
                    write.next_op().is_none() && (before || write.registered().is_some())
                }
                None => before,
            }
        })
    }

    /// Whether the folder `key` still has to be registered as a project,
    /// which this computer asks about.
    pub fn registers(&self, key: &GroupKey) -> bool {
        self.id_of(key).is_none_or(|id| {
            !self.added.contains(id)
                && self
                    .writes
                    .iter()
                    .all(|write| write.target() != id || write.registered().is_none())
        })
    }

    /// The same launch with the projects `ids` added, for a picture of an
    /// import that stopped after them.
    pub fn having_added(mut self, ids: impl IntoIterator<Item = String>) -> Self {
        self.added.extend(ids);
        self.writes
            .retain(|write| !self.added.contains(write.target()));
        self
    }

    /// What one press authorises: every registry change still to send, then
    /// the start, each with every argument, under the start's key.
    pub fn operation(&self) -> Operation {
        self.operation_after(&[])
    }

    /// The same, for a press that first installs each program in `installs`,
    /// in that order.
    pub fn operation_after(&self, installs: &[&str]) -> Operation {
        let mut choice: Vec<String> = installs
            .iter()
            .map(|program| {
                json!({
                    "method": Op::HarnessInstall.name(),
                    "params": {"harness": program},
                })
                .to_string()
            })
            .collect();
        choice.extend(
            self.writes
                .iter()
                .filter_map(|write| write.operation())
                .map(|operation| operation.choice),
        );
        choice.push(self.start.operation().choice);
        Operation {
            kind: Op::CoreImportStart.name(),
            target: self.key.clone(),
            choice: choice.join("\n"),
        }
    }

    /// The registry changes, in the order they go.
    pub fn writes_mut(&mut self) -> &mut [Pending] {
        &mut self.writes
    }

    pub fn start(&self) -> &Request {
        &self.start
    }
}

/// Why the press on Import didn't start the import, in words for the
/// review's foot: Prefrontal's refusal of the start by its code. An unknown
/// refusal code gets the same generic sentence as no answer.
/// `projects` names each project by id.
pub fn refusal(failure: &StartFailure, projects: &BTreeMap<String, String>) -> String {
    let StartFailure::Refused { code, project, .. } = failure else {
        return AGAIN.into();
    };
    let project = |or: &'static str| {
        project
            .as_ref()
            .and_then(|id| projects.get(id))
            .map_or(or, String::as_str)
    };
    match code.as_str() {
        "import_in_progress" => {
            "Another import is running. Open it from Settings or Projects.".into()
        }
        "project_head_pending" => format!(
            "An earlier import is still making a head for {}. Open it from Settings or Projects.",
            project("a project")
        ),
        "chat_already_imported" => "A chat you picked was imported meanwhile. Scan again.".into(),
        "too_many_chats" => "Pick up to 21 chats per project and 50 in all.".into(),
        "invalid_params" => "The import details weren't accepted.".into(),
        "request_key_conflict" => "The earlier attempt had different details.".into(),
        "projects_unavailable" => {
            "The project list can't be read right now, so nothing was started. Try again in a moment."
                .into()
        }
        "project_not_found" => "One of the chosen projects no longer exists.".into(),
        "operator_required" => "Only the desktop app on this computer can import chats.".into(),
        _ => AGAIN.into(),
    }
}

/// Why the press on Import didn't start the import, and the project a
/// refusal names, by id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// For the review's foot.
    pub words: String,
    pub project: Option<String>,
    /// For the card of `project`.
    pub on_card: String,
    /// A registry change before the start stopped: its project's card says
    /// why in full, and the foot in short.
    write: bool,
    /// The project's folder is gone, for which its card offers a way on.
    pub folder_gone: bool,
    /// This computer can't ask the person anything, so the card also gives
    /// the advice the settings have for that.
    pub cannot_ask: bool,
}

/// Ends the words of a stop that another press on Import goes on from.
/// Nothing that went through is sent again.
const GO_ON: &str = "Press Import again to go on; it asks only for what\u{2019}s left.";

/// The longest words the review's foot has room for beside its buttons.
const FOOT_ROOM: usize = 72;

impl Refusal {
    /// Prefrontal refused the start, or no answer came.
    pub fn of(failure: &StartFailure, projects: &BTreeMap<String, String>) -> Self {
        let words = refusal(failure, projects);
        let (code, project) = match failure {
            StartFailure::Refused { code, project, .. } => (code.as_str(), project.clone()),
            StartFailure::Unanswered => ("", None),
        };
        Self {
            on_card: match code {
                "project_not_found" => "This project no longer exists.".into(),
                _ => words.clone(),
            },
            words,
            project,
            write: false,
            folder_gone: false,
            cannot_ask: false,
        }
    }

    /// Nothing left this app, which has no connection.
    pub fn unsent() -> Self {
        Self {
            words: super::NOT_CONNECTED.into(),
            project: None,
            on_card: String::new(),
            write: false,
            folder_gone: false,
            cannot_ask: false,
        }
    }

    /// The registry change `write` stopped, before the start could go.
    pub fn of_write(
        write: &Pending,
        stop: &CheckedStop,
        projects: &BTreeMap<String, String>,
    ) -> Self {
        let id = write.target();
        let name = projects.get(id).map_or(id, String::as_str);
        let code = match &stop.failure {
            Failure::Refusal(code) => code.as_str(),
            // The reason says what became of the check.
            Failure::NotVerified => PRESENCE_UNAVAILABLE,
            _ => "",
        };
        let reason = stop.reason.as_deref();
        let folder_gone = code == "root_not_found";
        // Another program's question is on the screen.
        let busy =
            code == PRESENCE_UNAVAILABLE && matches!(reason, Some("queue_wait" | "queue_full"));
        let (words, on_card) = match (code, reason) {
            _ if folder_gone => (super::gone::foot(name), undone(write, name)),
            ("operator_declined", _) | (PRESENCE_UNAVAILABLE, Some("declined" | "person")) => {
                let words = format!("You declined \u{201c}{VERIFY}\u{201d} for {name}.");
                (words.clone(), format!("{words} {GO_ON}"))
            }
            _ if stop.failure == Failure::NotVerified && !busy => {
                let words =
                    format!("\u{201c}{VERIFY}\u{201d} for {name} wasn\u{2019}t answered in time.");
                (words.clone(), format!("{words} {GO_ON}"))
            }
            _ if stop.failure == Failure::Unanswered => {
                let words = unanswered(write, name);
                (words.clone(), format!("{words} {GO_ON}"))
            }
            _ => {
                let what = undone(write, name);
                let why = busy
                    .then(|| registry::presence_words("operator_confirmation_busy"))
                    .flatten()
                    .unwrap_or_else(|| stop.failure.words());
                let both = format!("{what} {why}");
                let short = if both.chars().count() <= FOOT_ROOM {
                    both.clone()
                } else {
                    what
                };
                (short, both)
            }
        };
        Self {
            words,
            project: Some(id.to_owned()),
            on_card,
            write: true,
            folder_gone,
            cannot_ask: stop.failure.cannot_ask()
                && !matches!(
                    reason,
                    Some("timeout" | "queue_wait" | "queue_full" | "declined" | "person")
                ),
        }
    }

    /// What the card of `project`, whose id is `id`, says when it is the one
    /// refused. A start refused for a project with chats says it in the foot
    /// alone.
    pub fn on_card_of(
        &self,
        project: &super::setup::Project,
        id: Option<&str>,
        prompt: Option<&OperatorPrompt>,
    ) -> Option<Cow<'_, str>> {
        let refused = id.is_some() && id == self.project.as_deref();
        (refused && (self.write || project.alone())).then(|| {
            if self.cannot_ask {
                registry::cannot_ask_words(&self.on_card, prompt)
            } else {
                Cow::Borrowed(self.on_card.as_str())
            }
        })
    }

    /// Whether the foot says it although a card does.
    pub fn in_both(&self) -> bool {
        self.write
    }
}

/// The name of the workspace that the next step of `write` makes, if it
/// makes one.
fn makes(write: &Pending) -> Option<&str> {
    write
        .params_of(Op::ProjectAssignWorkspace)?
        .get("workspaceName")?
        .as_str()
}

/// What a refused step of `write` leaves undone for the project `name`.
fn undone(write: &Pending, name: &str) -> String {
    let added = write.registered().is_some();
    match (write.next_op(), makes(write)) {
        (Some(Op::ProjectAssignWorkspace), Some(space)) if added => {
            format!("{name} was added, but the workspace {space} wasn\u{2019}t made.")
        }
        (Some(Op::ProjectAssignWorkspace), None) if added => {
            format!("{name} was added, but not put into its workspace.")
        }
        (Some(Op::ProjectAssignWorkspace), Some(space)) => {
            format!("The workspace {space} wasn\u{2019}t made for {name}.")
        }
        (Some(Op::ProjectAssignWorkspace), None) => {
            format!("{name} wasn\u{2019}t moved to its workspace.")
        }
        _ => format!("{name} wasn\u{2019}t added."),
    }
}

/// The same for a step without an answer, which may have been taken.
fn unanswered(write: &Pending, name: &str) -> String {
    match write.next_op() {
        Some(Op::ProjectAssignWorkspace) => {
            format!("No answer came about the workspace of {name}.")
        }
        _ => format!("No answer came about adding {name}."),
    }
}

const AGAIN: &str = "The import couldn't start. Try again in a moment.";

/// An id that is `id`, or `id` with a number when an earlier project or
/// workspace of the same import took it.
fn unique(id: String, taken: &mut Vec<String>) -> String {
    let id = if taken.contains(&id) {
        (2..)
            .map(|n| format!("{id}-{n}"))
            .find(|one| !taken.contains(one))
            .expect("a free number")
    } else {
        id
    };
    taken.push(id.clone());
    id
}

/// The launch of `setup`, or none while a page still lacks a choice, a
/// project page's group is gone, or the registry's list isn't read. `key`
/// makes each request key; `fallback` names an id whose name has no
/// letters.
pub fn launch(
    setup: &Setup,
    groups: &[Group],
    listing: &Listing,
    models: &Models,
    mut key: impl FnMut() -> String,
    fallback: &str,
) -> Option<Launch> {
    let start_key = key();
    let mut writes = Vec::new();
    let mut starts = Vec::new();
    let mut names = BTreeMap::new();
    let mut avatars = BTreeMap::new();
    let mut ids = Vec::new();
    let mut project_ids: Vec<String> = Vec::new();
    let mut workspace_ids: Vec<String> = Vec::new();
    // A workspace the import makes, by its name: two projects naming the
    // same new workspace share it.
    let mut made: BTreeMap<String, String> = BTreeMap::new();
    for project in &setup.projects {
        let group = groups.iter().find(|group| group.key == project.key)?;
        let name = group.name();
        let workspace = match workspace_of(project, group) {
            Workspace::Unpicked => return None,
            Workspace::Existing(id) => (id, None),
            Workspace::New(key) => {
                let words = setup.new_name(&key);
                if words.is_empty() {
                    return None;
                }
                match made.get(words) {
                    Some(id) => (id.clone(), None),
                    None => {
                        let id = unique(
                            new_workspace_id(listing, words, fallback)?,
                            &mut workspace_ids,
                        );
                        made.insert(words.to_owned(), id.clone());
                        (id, Some(words.to_owned()))
                    }
                }
            }
        };
        let (workspace_id, new_name) = workspace;
        let project_id = match &group.key {
            GroupKey::Project(id) => {
                let placed = group.project.and_then(|known| known.workspace.as_deref());
                match &new_name {
                    Some(name) => writes.push(Pending::new_workspace_for(
                        id,
                        NewWorkspace {
                            id: &workspace_id,
                            name,
                            key: &key(),
                            folder: None,
                        },
                    )),
                    None if placed != Some(workspace_id.as_str()) => writes.push(Pending::one(
                        Write::assign(id, &workspace_id, Some(&key()))?,
                    )),
                    None => {}
                }
                id.clone()
            }
            GroupKey::Folder(folder) => {
                let id = unique(new_project_id(listing, &name, fallback)?, &mut project_ids);
                let new = NewProject {
                    id: &id,
                    name: &name,
                    folder: Some(folder),
                    key: &key(),
                };
                writes.push(match &new_name {
                    Some(words) => Pending::add_workspace(
                        new,
                        NewWorkspace {
                            id: &workspace_id,
                            name: words,
                            key: &key(),
                            folder: None,
                        },
                    ),
                    None => Pending::add_project(new, &workspace_id, None),
                });
                id
            }
        };
        // Each Alfonso names the project's own folder around its chat's. It
        // works there either way, and Prefrontal refuses the whole start for
        // a folder that is gone, as a chat's worktree often is.
        let folder = |chat: &ChatRef| {
            let own = group
                .chats
                .iter()
                .find(|one| super::chats::key(one) == *chat)
                .map(|one| one.folder.as_str())?;
            let root = match &group.key {
                GroupKey::Folder(folder) => Some(folder.as_str()),
                GroupKey::Project(_) => group.project.and_then(|known| known.root_of(own)),
            };
            Some(root.unwrap_or(own).to_owned())
        };
        let alfonso = |one: &super::setup::Alfonso| {
            Some(NewAlfonso {
                chat: one.chat.clone(),
                folder: folder(&one.chat)?,
                name: one.name.trim().to_owned(),
                model: model(models, one)?.clone(),
                avatar: one.avatar.clone(),
            })
        };
        let ordered = project.ordered();
        let chats = match ordered.split_first() {
            Some((head, hires)) => {
                project.head()?;
                Some(ProjectChats {
                    head: alfonso(head)?,
                    hires: hires
                        .iter()
                        .map(|one| alfonso(one))
                        .collect::<Option<_>>()?,
                })
            }
            None => None,
        };
        starts.push(ProjectStart {
            project_id: project_id.clone(),
            chats,
        });
        for one in &ordered {
            avatars.insert(one.chat.clone(), one.avatar.clone());
        }
        ids.push((group.key.clone(), project_id.clone()));
        names.insert(project_id, name);
    }
    if starts.is_empty() {
        return None;
    }
    Some(Launch {
        start: wire::start(&start_key, &starts),
        key: start_key,
        fallback: fallback.to_owned(),
        writes,
        ids,
        added: BTreeSet::new(),
        projects: names,
        avatars,
        accepted: false,
    })
}
