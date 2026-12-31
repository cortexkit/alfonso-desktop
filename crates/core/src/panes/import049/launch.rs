//! What the one press on Import sends: first the registry changes each
//! project needs (a new project registered for its folder, a project moved
//! into the workspace picked, a new workspace made), with the operations the
//! Projects place uses for the same changes, or all new projects in one
//! request where this computer has one for that ([`together`]); then
//! Prefrontal's `import.start` with every pick. The press authorises all of it as one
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
use crate::wire::mc_import::Chat;
use crate::wire::projects::{
    self as registry, CheckedCall, CheckedStop, Failure, Listing, NewProject, NewWorkspace,
    Pending, Write,
};
use crate::wire::settings::lifecycle::OperatorPrompt;

use super::ChatRef;
use super::chats::{Group, GroupKey};
use super::setup::{Models, Project, Setup, Workspace, model, same_name, workspace_of};
use crate::computer_check::VERIFY;
use crate::panes::projects::{id_part, new_project_id, new_workspace_id};

pub mod together;
use together::{Entry, Together};

/// Everything one press on Import sends, and how far it has gone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    /// The start's request key, which also names the press.
    pub key: String,
    /// Keep generated project and workspace ids stable on a retry, even for
    /// names that have no letters the registry can use in an id.
    own: String,
    /// The registry changes that go by themselves, in order.
    writes: Vec<Pending>,
    /// The new projects that are registered in one request, and how many of
    /// `writes` go before it.
    together: Option<Together>,
    first: usize,
    /// The workspaces such requests made, by id and name.
    spaces: Vec<(String, String)>,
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
            .or_else(|| self.together.as_ref()?.listed(listing, folder))
    }

    /// The id that an earlier press registered `folder` under.
    fn receipt(&self, folder: &str) -> Option<&str> {
        self.writes
            .iter()
            .filter_map(Pending::registered)
            .find(|saved| {
                let roots = saved.roots.iter().flatten();
                roots.into_iter().any(|root| root == folder)
            })
            .map(|saved| saved.project_id.as_str())
    }

    /// Two projects can share the new workspace made by one assignment.
    pub fn created_workspace_id<'a>(&'a self, listing: &Listing, name: &str) -> Option<&'a str> {
        let spaces = listing.workspaces.as_ref()?;
        let open = self.together.iter().flat_map(Together::may_have_made);
        let together = self
            .spaces
            .iter()
            .chain(open)
            .map(|(id, name)| (id.as_str(), name.as_str()));
        self.writes
            .iter()
            .filter_map(Pending::created_workspace)
            .chain(together)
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
    /// `served` is what this computer's modules take of it.
    pub fn from_review(
        setup: &Setup,
        groups: &[Group],
        listing: &Listing,
        models: &Models,
        mut key: impl FnMut() -> String,
        previous: Option<&Self>,
        served: Served,
    ) -> Option<Self> {
        let own = previous
            .map(|old| old.own.clone())
            .unwrap_or_else(|| id_part(&key()));
        // A request without an answer goes again as it was, also while the
        // registry, which may be starting anew, doesn't list it.
        let lost = previous
            .and_then(|old| old.together.as_ref())
            .is_some_and(Together::lost);
        let served = Served {
            together: served.together || lost,
            ..served
        };
        let review = Review {
            setup,
            groups,
            listing,
            models,
        };
        let mut next = build(review, key, &own, served, previous)?;
        if let Some(old) = previous {
            next.spaces.clone_from(&old.spaces);
            if let Some(together) = &mut next.together {
                together.resume(old.together.as_ref());
            }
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
        self.first = self.writes.len();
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
        let (before, after) = self.writes.split_at(self.first);
        let one = |write: &Pending| write.operation();
        choice.extend(
            before
                .iter()
                .filter_map(one)
                .chain(self.together.iter().map(Together::operation))
                .chain(after.iter().filter_map(one))
                .map(|operation| operation.choice),
        );
        choice.push(self.start.operation().choice);
        Operation {
            kind: Op::CoreImportStart.name(),
            target: self.key.clone(),
            choice: choice.join("\n"),
        }
    }

    /// The registry changes that go by themselves.
    pub fn writes(&self) -> &[Pending] {
        &self.writes
    }

    /// Sends the registry changes still to make through `call`, in the order
    /// [`Self::operation`] names them. One that stops keeps the rest back, and
    /// what went through isn't sent again.
    pub async fn register<F, Fut>(&mut self, call: F) -> Result<(), Refusal>
    where
        F: Fn(registry::Request) -> Fut,
        Fut: Future<Output = Result<Vec<u8>, CheckedCall>>,
    {
        let first = self.first;
        send(&mut self.writes[..first], &call, &self.projects).await?;
        if let Some(mut together) = self.together.take() {
            let answer = together.send(&call).await;
            let added = match answer {
                Ok(added) => added,
                Err(stop) => {
                    let refusal = Refusal::of_all(&stop, together.count());
                    self.together = Some(together);
                    return Err(refusal);
                }
            };
            self.spaces.extend(added.spaces);
            self.first += added.projects.len();
            self.writes.splice(first..first, added.projects);
            if !added.refused.is_empty() {
                return Err(Refusal::of_some(added.refused, &self.projects));
            }
        }
        let first = self.first;
        send(&mut self.writes[first..], &call, &self.projects).await
    }

    pub fn start(&self) -> &Request {
        &self.start
    }
}

/// Sends each of `writes` through `call`, until one stops.
async fn send<F, Fut>(
    writes: &mut [Pending],
    call: &F,
    projects: &BTreeMap<String, String>,
) -> Result<(), Refusal>
where
    F: Fn(registry::Request) -> Fut,
    Fut: Future<Output = Result<Vec<u8>, CheckedCall>>,
{
    for write in writes {
        if let Err(stop) = write.send_with(call).await {
            return Err(Refusal::of_write(write, &stop, projects));
        }
    }
    Ok(())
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
        "chat_already_imported" => "A chat you picked was imported meanwhile.".into(),
        "too_many_chats" => "Pick up to 21 chats per project and 50 in all.".into(),
        "invalid_params" => "The import details weren’t accepted.".into(),
        "request_key_conflict" => "The earlier attempt had different details.".into(),
        "projects_unavailable" => {
            "The project list can’t be read right now, so nothing was started. Try again in a moment."
                .into()
        }
        "project_not_found" => "One of the chosen projects no longer exists.".into(),
        "operator_required" => "Only the desktop app on this computer can import chats.".into(),
        "operator_declined" | registry::PRESENCE_UNAVAILABLE => NOT_CONFIRMED.into(),
        "operator_confirmation_busy" => registry::presence_words(code).unwrap_or(AGAIN).into(),
        _ => AGAIN.into(),
    }
}

/// Why the press on Import didn't start the import, and which projects the
/// refusal is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// For the review's foot, the line beside its buttons.
    pub words: String,
    /// Over the cards, when all new projects stopped for one reason.
    over: Option<String>,
    /// What the cards of single projects say.
    pub cards: Vec<Stopped>,
    /// A registry change before the start stopped: the review says why in
    /// full, and the foot in short.
    write: bool,
    /// This computer can't ask the person anything, so the review also gives
    /// the advice the settings have for that.
    pub cannot_ask: bool,
    /// The chats have to be scanned again: another press on Import would send
    /// the same ones and be refused for the same reason.
    pub scan_is_old: bool,
}

/// What the card of a project that stopped the import says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stopped {
    /// The project's id.
    pub project: String,
    pub words: String,
    /// For the foot, when no other project stopped.
    foot: String,
    /// The project's folder is gone, for which its card offers a way on.
    folder_gone: bool,
    cannot_ask: bool,
}

/// Ends the words of a stop that another press on Import goes on from.
/// Nothing that went through is sent again.
const GO_ON: &str = "Press Import again to go on; it asks only for what\u{2019}s left.";

/// The longest words the review's foot has room for beside its buttons.
const FOOT_ROOM: usize = 72;

/// What is said of a registry change that stopped.
struct Said {
    /// For the foot.
    short: String,
    full: String,
}

/// `whom` is the project the check was about, as in " for shop", or nothing.
/// `undone` says what wasn't done, and `unanswered` what no answer came about.
fn said(
    stop: &CheckedStop,
    whom: &str,
    undone: impl FnOnce() -> String,
    unanswered: impl FnOnce() -> String,
) -> Said {
    // Only a check that came to no answer has a reason.
    let reason = stop.reason.as_deref();
    let goes_on = |short: String| Said {
        full: format!("{short} {GO_ON}"),
        short,
    };
    match reason {
        _ if code(stop) == "operator_declined" => {
            goes_on(format!("You declined \u{201c}{VERIFY}\u{201d}{whom}."))
        }
        Some("declined" | "person") => {
            goes_on(format!("You declined \u{201c}{VERIFY}\u{201d}{whom}."))
        }
        None | Some("timeout") if stop.failure == Failure::NotVerified => goes_on(format!(
            "\u{201c}{VERIFY}\u{201d}{whom} wasn\u{2019}t answered in time."
        )),
        _ if stop.failure == Failure::Unanswered => goes_on(unanswered()),
        _ => {
            let what = undone();
            let why = match reason {
                // Another program's question is on the screen.
                Some("queue_wait" | "queue_full") => {
                    registry::presence_words("operator_confirmation_busy")
                        .unwrap_or_else(|| stop.failure.words())
                }
                _ => stop.failure.words(),
            };
            let full = format!("{what} {why}");
            Said {
                short: if full.chars().count() <= FOOT_ROOM {
                    full.clone()
                } else {
                    what
                },
                full,
            }
        }
    }
}

fn code(stop: &CheckedStop) -> &str {
    match &stop.failure {
        Failure::Refusal(code) => code,
        _ => "",
    }
}

impl Stopped {
    /// The change to the project `id`, whose name is `name`, stopped.
    fn of(
        stop: &CheckedStop,
        id: String,
        name: &str,
        undone: impl FnOnce() -> String,
        unanswered: impl FnOnce() -> String,
    ) -> Self {
        let folder_gone = code(stop) == "root_not_found";
        let said = if folder_gone {
            Said {
                short: super::gone::foot(name),
                full: undone(),
            }
        } else {
            said(stop, &format!(" for {name}"), undone, unanswered)
        };
        Self {
            project: id,
            words: said.full,
            foot: said.short,
            folder_gone,
            cannot_ask: stop.failure.cannot_ask(),
        }
    }
}

impl Refusal {
    /// One that only the foot says.
    fn saying(words: String) -> Self {
        Self {
            words,
            over: None,
            cards: Vec::new(),
            write: false,
            cannot_ask: false,
            scan_is_old: false,
        }
    }

    /// Prefrontal refused the start, or no answer came.
    pub fn of(failure: &StartFailure, projects: &BTreeMap<String, String>) -> Self {
        let words = refusal(failure, projects);
        let cannot_ask = matches!(
            failure,
            StartFailure::Refused {
                cannot_ask: true,
                ..
            }
        );
        let cards = match failure {
            StartFailure::Refused {
                code,
                project: Some(project),
                ..
            } => vec![Stopped {
                project: project.clone(),
                words: match code.as_str() {
                    "project_not_found" => "This project no longer exists.".into(),
                    _ => words.clone(),
                },
                foot: words.clone(),
                folder_gone: false,
                cannot_ask,
            }],
            _ => Vec::new(),
        };
        Self {
            cards,
            cannot_ask,
            scan_is_old: matches!(
                failure,
                StartFailure::Refused { code, .. } if code == "chat_already_imported"
            ),
            ..Self::saying(words)
        }
    }

    /// Nothing left this app, which has no connection.
    pub fn unsent() -> Self {
        Self::saying(super::NOT_CONNECTED.into())
    }

    /// The registry change `write` stopped, before the start could go.
    pub fn of_write(
        write: &Pending,
        stop: &CheckedStop,
        projects: &BTreeMap<String, String>,
    ) -> Self {
        let id = write.target();
        let name = projects.get(id).map_or(id, String::as_str);
        let card = Stopped::of(
            stop,
            id.to_owned(),
            name,
            || undone(write, name),
            || unanswered(write, name),
        );
        Self {
            write: true,
            cannot_ask: stop.failure.cannot_ask(),
            cards: vec![card.clone()],
            ..Self::saying(card.foot)
        }
    }

    /// Whether the project `id` stopped because its folder is gone.
    pub fn folder_gone(&self, id: Option<&str>) -> bool {
        self.cards
            .iter()
            .any(|card| card.folder_gone && id == Some(card.project.as_str()))
    }

    /// The same once the person changed the project `id`: what it says of the
    /// others that stopped, or none when that was all.
    pub fn without(mut self, id: Option<&str>) -> Option<Self> {
        if self.cards.len() < 2 {
            return None;
        }
        self.cards.retain(|card| id != Some(card.project.as_str()));
        self.cannot_ask = self.cards.iter().any(|card| card.cannot_ask);
        self.count_cards();
        Some(self)
    }

    /// Once the computer can ask, only other outstanding stops still matter.
    pub fn after_operator_setup(mut self) -> Option<Self> {
        if !self.cannot_ask {
            return Some(self);
        }
        self.cards.retain(|card| !card.cannot_ask);
        if self.cards.is_empty() {
            return None;
        }
        self.cannot_ask = false;
        self.count_cards();
        Some(self)
    }

    /// The foot counts the projects when it can't name the one.
    fn count_cards(&mut self) {
        self.words = match self.cards.as_slice() {
            [one] => one.foot.clone(),
            many => format!(
                "{} weren\u{2019}t added.",
                super::count(many.len(), "project", "projects")
            ),
        };
    }

    /// What the card of `project`, whose id is `id`, says when it is one of
    /// those refused. A start refused for a project with chats says it in the
    /// foot alone.
    pub fn on_card_of(
        &self,
        project: &super::setup::Project,
        id: Option<&str>,
        prompt: Option<&OperatorPrompt>,
    ) -> Option<Cow<'_, str>> {
        let card = self.card_of(project, id)?;
        Some(if card.cannot_ask {
            registry::cannot_ask_words(&card.words, prompt)
        } else {
            Cow::Borrowed(&card.words)
        })
    }

    fn card_of(&self, project: &super::setup::Project, id: Option<&str>) -> Option<&Stopped> {
        let card = self
            .cards
            .iter()
            .find(|card| id == Some(card.project.as_str()))?;
        (self.write || project.alone()).then_some(card)
    }

    /// What did not go through, before the shared notice about setup. An
    /// import that couldn't start may already have registered its projects.
    pub fn setup_first(&self) -> Option<&str> {
        self.cannot_ask.then_some(if self.write {
            &self.words
        } else {
            super::programs::NOTHING_IMPORTED
        })
    }

    pub fn setup_on_card_of(
        &self,
        project: &super::setup::Project,
        id: Option<&str>,
    ) -> Option<&str> {
        let card = self.card_of(project, id)?;
        card.cannot_ask.then_some(if self.write {
            &card.foot
        } else {
            super::programs::NOTHING_IMPORTED
        })
    }

    /// What stands over the cards.
    pub fn over_cards(&self, prompt: Option<&OperatorPrompt>) -> Option<Cow<'_, str>> {
        self.over
            .as_deref()
            .map(|words| self.advised(words, prompt))
    }

    fn advised<'a>(&self, words: &'a str, prompt: Option<&OperatorPrompt>) -> Cow<'a, str> {
        if self.cannot_ask {
            registry::cannot_ask_words(words, prompt)
        } else {
            Cow::Borrowed(words)
        }
    }

    /// Whether the foot says it although the review above it does.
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
        (Some(Op::ProjectAssignWorkspace), Some(space)) => not_made(space, name),
        (Some(Op::ProjectAssignWorkspace), None) => {
            format!("{name} wasn\u{2019}t moved to its workspace.")
        }
        _ => not_added(name),
    }
}

fn not_added(name: &str) -> String {
    format!("{name} wasn\u{2019}t added.")
}

fn not_made(space: &str, name: &str) -> String {
    format!("The workspace {space} wasn\u{2019}t made for {name}.")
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

const AGAIN: &str = "The import couldn’t start. Try again in a moment.";

/// The person declined the computer's check, or it ran out of time or couldn't
/// be asked for: the refusal's code doesn't tell these apart.
const NOT_CONFIRMED: &str = concat!(
    crate::panes::computer_check::verify_its_you!(did_not_complete),
    ", so nothing was imported. Try again."
);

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

/// What this computer's modules take of an import's start, by what they
/// declare.
#[derive(Clone, Copy, Default)]
pub struct Served {
    /// Several projects are registered in one request.
    pub together: bool,
    /// An old project's memories come by its id ([`super::places::offered`]).
    pub old_projects: bool,
}

/// The review that a launch is made from.
#[derive(Clone, Copy)]
struct Review<'a> {
    setup: &'a Setup,
    groups: &'a [Group<'a>],
    listing: &'a Listing,
    models: &'a Models,
}

/// The launch of `setup`, or none while a page still lacks a choice, a
/// project page's group is gone, or the registry's list isn't read. `key`
/// makes each request key; `own` is the random part of new ids.
pub fn launch(
    setup: &Setup,
    groups: &[Group],
    listing: &Listing,
    models: &Models,
    key: impl FnMut() -> String,
    own: &str,
) -> Option<Launch> {
    let review = Review {
        setup,
        groups,
        listing,
        models,
    };
    build(review, key, own, Served::default(), None)
}

/// Names in `starts` the old projects that the picked chats were in, whose
/// memories no folder may lead to any more. An import takes each in one project
/// only: the one that gets most of its chats, and the first of several with as
/// many. One that a folder's row already brings stays there.
fn bring_old_projects(starts: &mut [ProjectStart], setup: &Setup, groups: &[Group]) {
    let mut olds: Vec<(&str, Vec<usize>)> = Vec::new();
    for (at, project) in setup.projects.iter().enumerate() {
        let group = groups.iter().find(|group| group.key == project.key);
        for id in group
            .into_iter()
            .flat_map(|group| came_from(project, group))
        {
            if starts
                .iter()
                .any(|start| start.old_projects.iter().any(|old| old == id))
            {
                continue;
            }
            match olds.iter_mut().find(|(old, _)| *old == id) {
                Some((_, chats)) => chats.push(at),
                None => olds.push((id, vec![at])),
            }
        }
    }
    for (id, chats) in olds {
        let count = |at: usize| chats.iter().filter(|one| **one == at).count();
        // `max_by_key` gives the last of equals, so the first comes last.
        let most = (0..starts.len()).rev().max_by_key(|at| count(*at));
        if let Some(start) = most.and_then(|at| starts.get_mut(at)) {
            start.old_projects.push(id.to_owned());
        }
    }
}

/// The old projects of the chats picked for `project`, once for each chat that
/// was in one.
pub(super) fn came_from<'a>(
    project: &'a Project,
    group: &'a Group,
) -> impl Iterator<Item = &'a str> {
    let picked = |chat: &&&Chat| {
        let chat = super::chats::key(chat);
        project.alfonsos.iter().any(|one| one.chat == chat)
    };
    let chats = group.chats.iter().filter(picked);
    chats.flat_map(|chat| chat.old_projects.iter().map(String::as_str))
}

/// The same, with the new projects in one request where `served` says so,
/// after what `before` already registered and made.
fn build(
    review: Review<'_>,
    mut key: impl FnMut() -> String,
    own: &str,
    served: Served,
    before: Option<&Launch>,
) -> Option<Launch> {
    let Review {
        setup,
        groups,
        listing,
        models,
    } = review;
    let receipt = |folder: &str| before.and_then(|old| old.receipt(folder));
    let new = setup.projects.iter().filter(
        |project| matches!(&project.key, GroupKey::Folder(folder) if receipt(folder).is_none()),
    );
    let together = served.together && together::fits(new.count());
    let start_key = key();
    let mut writes = Vec::new();
    let mut entries = Vec::new();
    let mut spaces = Vec::new();
    let mut starts = Vec::new();
    let mut names = BTreeMap::new();
    let mut avatars = BTreeMap::new();
    let mut ids = Vec::new();
    // Another folder never gets an id that one already has.
    let mut project_ids: Vec<String> = before
        .iter()
        .flat_map(|old| old.writes.iter().filter_map(Pending::registered))
        .map(|saved| saved.project_id.clone())
        .collect();
    let there = before.map_or(&[][..], |old| &old.spaces);
    let mut workspace_ids: Vec<String> = there.iter().map(|(id, _)| id.clone()).collect();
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
                if let Some((id, _)) = there.iter().find(|(_, name)| same_name(name, words)) {
                    made.insert(words.to_owned(), id.clone());
                }
                match made.get(words) {
                    Some(id) => (id.clone(), None),
                    None => {
                        let id = unique(new_workspace_id(listing, words, own)?, &mut workspace_ids);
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
                let before = receipt(folder);
                let id = match before {
                    Some(id) => id.to_owned(),
                    None => unique(new_project_id(listing, &name, own)?, &mut project_ids),
                };
                if together && before.is_none() {
                    spaces.extend(new_name.map(|words| (workspace_id.clone(), words)));
                    entries.push(Entry {
                        id: id.clone(),
                        name: name.clone(),
                        folder: folder.clone(),
                        workspace: workspace_id,
                    });
                } else {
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
                }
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
                model: model(models, one)?,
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
            old_projects: group.olds.iter().map(|old| old.id.clone()).collect(),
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
    if served.old_projects {
        bring_old_projects(&mut starts, setup, groups);
    }
    let together = Together::new(entries, spaces, key);
    let first = match &together {
        Some(_) => together::makers_first(&mut writes),
        None => writes.len(),
    };
    Some(Launch {
        start: wire::start(&start_key, &starts),
        key: start_key,
        own: own.to_owned(),
        writes,
        together,
        first,
        spaces: Vec::new(),
        ids,
        added: BTreeSet::new(),
        projects: names,
        avatars,
        accepted: false,
    })
}
