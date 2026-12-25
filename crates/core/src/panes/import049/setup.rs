//! One page for each project the picks reach: its folder, the workspace its
//! Alfonsos share, which picked chat becomes the head (the others become
//! its hires), and for each Alfonso its name (also its tag, as on the hire
//! form), the model it starts on and its avatar. The page's Next stays off,
//! and its foot says why, until the workspace and every name are filled in.
//!
//! A project that already has a head shows that head, and the workspace it
//! sits in, as facts: every chat picked becomes a hire under that head, and
//! the import never moves the project. Only when it sits in no workspace
//! does the person pick one.
//!
//! A project that comes with its memories and notes alone has only its folder
//! and its workspace here: no Alfonso is made for it.

use std::collections::BTreeMap;

use crate::wire::harness_switch::ModelRef;
use crate::wire::import_run::NewAvatar;
use crate::wire::mc_import::Chat;
use crate::wire::model_names::Names;

use super::chats::{Group, GroupKey, Picks, key};
use super::found::{Off, off};
use super::programs::Stands;
use super::{ChatRef, Known, harness_words, no_model, runner_of};
use crate::panes::details_dialog::harness::{Label, Listing, Offered, label};
use crate::panes::hire::name_fits;
use crate::panes::paid_fold;

mod workspaces;
pub(super) use workspaces::same_name;

pub const FOLDER: &str = "Folder";
pub const WORKSPACE: &str = "Workspace";
pub const HEAD: &str = "Head";
pub const NAME: &str = "Name";
pub const RUNS: &str = "Runs";
pub const MODEL_MENU: &str = "Model";
pub const NEXT_PROJECT: &str = "Next project";
pub const REVIEW: &str = "Review";
pub const PICK_WORKSPACE: &str = "Pick a workspace\u{2026}";
pub const NEW_WORKSPACE: &str = "New workspace\u{2026}";
pub const NAME_WORKSPACE: &str = "Name the new workspace";
/// In the Workspace menu, where the others say how many projects they have,
/// for one the import makes.
pub const NEW: &str = "new";
pub const OTHERS_HIRES: &str = "The other chats become its hires.";
pub const SHARED: &str = "Its head and hires share this workspace.";
pub const PICK_OR_MAKE: &str = "Pick one, or make a new one. Its head and hires share it.";
pub const NEW_FOLDER: &str = "New project: it is added when the import runs";
/// Under the Workspace menu of a project that comes without a chat.
pub const PICK_OR_MAKE_ALONE: &str = "Pick one, or make a new one.";
pub const BELONGS: &str = "The project belongs to this workspace.";
/// The quiet line of such a project's page, while a chat of it can't come
/// yet, while its chats could come now, and when none is left to bring.
pub const ALONE_LATER: &str = "No Fonso is made here. When its chats can be brought over, import again, and they join these memories.";
pub const ALONE_NOW: &str = "No Fonso is made here. You can import again later with its chats, and they join these memories.";
pub const ALONE: &str = "No Fonso is made here.";
pub const READING_MODELS: &str = "Reading the models it can run\u{2026}";

/// The workspace a project's Alfonsos share.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Workspace {
    /// None picked yet: there is no default.
    Unpicked,
    /// One the registry lists, by id.
    Existing(String),
    /// One the import makes, by the project whose page named it. [`Setup`]
    /// holds its name, once for all projects that pick it.
    New(GroupKey),
}

/// One Alfonso as its project's page sets it up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alfonso {
    pub chat: ChatRef,
    pub name: String,
    /// The model the person picked; until they pick one, the first the
    /// hire form would offer on its harness.
    pub model: Option<ModelRef>,
    pub avatar: NewAvatar,
}

/// One project's choices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    pub key: GroupKey,
    pub workspace: Workspace,
    /// The chat that becomes the head. In a project that already has a head
    /// it is the first chat the page lists: the request still names it as
    /// the head, and Prefrontal makes it one only if the project has lost
    /// its head by the time the import starts.
    pub head: Option<ChatRef>,
    /// In the order the group lists its chats, newest first. Empty for a
    /// project that comes with its memories and notes alone.
    pub alfonsos: Vec<Alfonso>,
}

impl Project {
    /// Whether it comes without a chat, for its memories and notes.
    pub fn alone(&self) -> bool {
        self.alfonsos.is_empty()
    }

    /// The Alfonso whose chat becomes the head.
    pub fn head(&self) -> Option<&Alfonso> {
        let head = self.head.as_ref()?;
        self.alfonsos.iter().find(|one| one.chat == *head)
    }

    pub fn alfonso_mut(&mut self, chat: &ChatRef) -> Option<&mut Alfonso> {
        self.alfonsos.iter_mut().find(|one| one.chat == *chat)
    }

    /// The head first, then its hires in the order the group lists them.
    pub fn ordered(&self) -> Vec<&Alfonso> {
        let mut ordered: Vec<&Alfonso> = self.head().into_iter().collect();
        ordered.extend(
            self.alfonsos
                .iter()
                .filter(|one| Some(&one.chat) != self.head.as_ref()),
        );
        ordered
    }
}

/// Every project page's choices, kept while the person goes back and forth
/// and while the sheet is closed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Setup {
    pub projects: Vec<Project>,
    /// The name typed for each workspace the import makes, by the project
    /// whose page named it. One that nobody picks any more keeps its name for
    /// a return to it on that page.
    made: BTreeMap<GroupKey, String>,
}

impl Setup {
    /// Brings the pages in line with the picks: one project for each group
    /// holding a pick or ticked for its memories and notes, in the groups'
    /// order, and one Alfonso for each picked chat. What the person set for a project or a chat still picked stays;
    /// a new Alfonso gets an empty name and a new avatar from `avatar`. A
    /// project's head is its newest picked chat until the person picks
    /// another, and its workspace the one an existing project sits in.
    pub fn follow(
        &mut self,
        groups: &[Group],
        picks: &Picks,
        mut avatar: impl FnMut() -> NewAvatar,
    ) {
        let mut held = std::mem::take(&mut self.projects);
        for group in groups {
            let picked = group.picked(picks);
            if picked.is_empty() && !group.alone(picks) {
                continue;
            }
            let mut project = match held.iter().position(|one| one.key == group.key) {
                Some(at) => held.remove(at),
                None => Project {
                    key: group.key.clone(),
                    workspace: group
                        .project
                        .and_then(|project| project.workspace.clone())
                        .map_or(Workspace::Unpicked, Workspace::Existing),
                    head: None,
                    alfonsos: Vec::new(),
                },
            };
            let mut alfonsos = std::mem::take(&mut project.alfonsos);
            project.alfonsos = picked
                .iter()
                .map(|chat| {
                    let chat = key(chat);
                    match alfonsos.iter().position(|one| one.chat == chat) {
                        Some(at) => alfonsos.remove(at),
                        None => Alfonso {
                            chat,
                            name: String::new(),
                            model: None,
                            avatar: avatar(),
                        },
                    }
                })
                .collect();
            if project.head().is_none() {
                project.head = project.alfonsos.first().map(|one| one.chat.clone());
            }
            self.projects.push(project);
        }
        self.hand_on_names();
    }

    /// Takes out the Alfonsos whose chat `out` names. A project that loses
    /// its head takes its first chat left; one left without any goes too,
    /// unless `alone` says that its memories and notes come without a chat.
    /// Returns the chats taken out.
    pub fn leave_out(
        &mut self,
        out: impl Fn(&ChatRef) -> bool,
        alone: impl Fn(&GroupKey) -> bool,
    ) -> Vec<ChatRef> {
        let mut gone = Vec::new();
        self.projects.retain_mut(|project| {
            let came_alone = project.alone();
            project.alfonsos.retain(|one| {
                let leaves = out(&one.chat);
                if leaves {
                    gone.push(one.chat.clone());
                }
                !leaves
            });
            if project.head().is_none() {
                project.head = project.alfonsos.first().map(|one| one.chat.clone());
            }
            !project.alone() || came_alone || alone(&project.key)
        });
        self.hand_on_names();
        gone
    }

    /// Every name the import gives, for telling two equal ones apart.
    fn names(&self) -> Vec<String> {
        self.projects
            .iter()
            .flat_map(|project| project.alfonsos.iter())
            .map(|one| one.name.trim().to_lowercase())
            .collect()
    }
}

/// The head the project of `group` already has, by the name the fleet gives
/// it. Every chat picked for that project becomes a hire under it.
pub fn existing_head<'a>(group: &Group<'a>) -> Option<&'a str> {
    group.project.and_then(|project| project.head.as_deref())
}

/// The workspace a project that already has a head sits in, by id. An
/// import never moves such a project, so this workspace stands whatever
/// the page held before the registry showed the head.
pub fn kept_workspace<'a>(group: &Group<'a>) -> Option<&'a str> {
    group
        .project
        .filter(|project| project.head.is_some())
        .and_then(|project| project.workspace.as_deref())
}

/// The workspace a project's Alfonsos join: the one it keeps, else the one
/// picked on its page.
pub fn workspace_of(project: &Project, group: &Group) -> Workspace {
    kept_workspace(group).map_or_else(
        || project.workspace.clone(),
        |id| Workspace::Existing(id.to_owned()),
    )
}

/// Routing's model lists, by the harness an Alfonso runs on.
pub type Models = BTreeMap<String, Listing>;

/// A sign-in made away from the sheet can make a previously empty list
/// usable. Reopen just those reads on return, never on every frame. Keep a
/// good list (and its selection) or a read that's still in flight.
pub fn revisit_models(models: &mut Models) -> bool {
    let before = models.len();
    models.retain(|_, list| match list {
        Listing::Failed(_) => false,
        Listing::Read(rows) => !rows.is_empty(),
        Listing::InFlight | Listing::Queued => true,
    });
    models.len() != before
}

/// The models routing offers an Alfonso continuing a chat of `harness`.
fn offered<'a>(models: &'a Models, harness: &str) -> &'a [Offered] {
    match runner_of(harness).and_then(|(_, runs)| models.get(runs)) {
        Some(Listing::Read(offered)) => offered,
        _ => &[],
    }
}

/// The model an Alfonso starts on: the one picked while it is offered, else
/// the first the hire form starts on, the plan's models before those
/// paid per use.
pub fn model<'a>(models: &'a Models, alfonso: &'a Alfonso) -> Option<&'a ModelRef> {
    let offered = offered(models, &alfonso.chat.harness);
    place(offered, alfonso).map(|at| &offered[at].model)
}

/// Where [`model`] stands in routing's list for `alfonso`, found by provider
/// and model, never by the name shown.
fn place(offered: &[Offered], alfonso: &Alfonso) -> Option<usize> {
    alfonso
        .model
        .as_ref()
        .and_then(|picked| offered.iter().position(|one| one.model == *picked))
        .or_else(|| paid_fold::first(offered.len(), |at| offered[at].paid()))
}

/// The model an Alfonso starts on, as its Model field names it.
pub fn model_label(models: &Models, alfonso: &Alfonso, names: &Names) -> Option<Label> {
    let offered = offered(models, &alfonso.chat.harness);
    label(offered, place(offered, alfonso)?, names)
}

/// The routing harnesses whose model lists the pages need.
pub fn models_needed(setup: &Setup) -> Vec<&'static str> {
    let mut needed: Vec<&'static str> = Vec::new();
    for alfonso in setup.projects.iter().flat_map(|project| &project.alfonsos) {
        if let Some((_, runs)) = runner_of(&alfonso.chat.harness)
            && !needed.contains(&runs)
        {
            needed.push(runs);
        }
    }
    needed
}

/// The models offered to `alfonso`, in routing's order; none until the list
/// is read.
pub fn offers<'a>(models: &'a Models, alfonso: &Alfonso) -> &'a [Offered] {
    offered(models, &alfonso.chat.harness)
}

/// Whether the list of what `alfonso` may run was read, be it empty.
pub fn models_read(models: &Models, alfonso: &Alfonso) -> bool {
    runs_on(alfonso).is_some_and(|runs| matches!(models.get(runs), Some(Listing::Read(_))))
}

/// The harness `alfonso` will run on, by the name routing knows it by.
pub fn runs_on(alfonso: &Alfonso) -> Option<&'static str> {
    runner_of(&alfonso.chat.harness).map(|(_, runs)| runs)
}

/// Picks the model `wanted` names exactly for `alfonso`, while it is offered.
/// False when nothing changed.
pub fn pick_named(models: &Models, alfonso: &mut Alfonso, wanted: &ModelRef) -> bool {
    offers(models, alfonso)
        .iter()
        .position(|one| one.model == *wanted)
        .is_some_and(|at| pick_model(models, alfonso, at))
}

/// Picks the model at `at` of routing's list for `alfonso`.
pub fn pick_model(models: &Models, alfonso: &mut Alfonso, at: usize) -> bool {
    let Some(one) = offered(models, &alfonso.chat.harness).get(at) else {
        return false;
    };
    if alfonso.model.as_ref() == Some(&one.model) {
        return false;
    }
    alfonso.model = Some(one.model.clone());
    true
}

/// One choice of the Head row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeadChoice {
    pub chat: ChatRef,
    pub title: String,
    pub harness: String,
    pub on: bool,
}

/// One Alfonso's card on the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub chat: ChatRef,
    pub head: bool,
    /// "Head", or "Reports to ‹the head's name›".
    pub role: String,
    /// "Continues ‹the chat's title›".
    pub continues: String,
    pub harness: String,
}

/// What a project's page shows besides its fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// "Project 1 of 2".
    pub count: String,
    pub name: String,
    pub folder: String,
    pub folder_says: String,
    /// The line under the Workspace menu.
    pub workspace_says: &'static str,
    /// The workspace a project that already has a head keeps, by name: the
    /// page shows it in place of the menu.
    pub kept_workspace: Option<String>,
    /// The head the project already has, by name: the page shows it in
    /// place of the choices, which are then empty.
    pub head: Option<String>,
    pub heads: Vec<HeadChoice>,
    pub cards: Vec<Card>,
    /// For a project that comes without a chat, the line that says so: its
    /// page then has no Head row and no cards.
    pub alone: Option<&'static str>,
}

/// The chats of `group` by key, for their titles.
fn chat<'a>(group: &'a Group, chat: &ChatRef) -> Option<&'a Chat> {
    group.chats.iter().copied().find(|one| key(one) == *chat)
}

/// "Reports to ‹name›": the head the project already has, else the chat
/// picked as its head, or "Reports to the head" while that has no name.
pub fn reports_to(project: &Project, group: &Group) -> String {
    match existing_head(group)
        .or_else(|| project.head().map(|head| head.name.as_str()))
        .map(str::trim)
    {
        Some(name) if !name.is_empty() => format!("Reports to {name}"),
        _ => "Reports to the head".into(),
    }
}

/// The page of project `at` of `total`. A project that already has a head
/// offers no choice of head: every card reports to that head.
pub fn page(project: &Project, group: &Group, known: &Known, at: usize, total: usize) -> Page {
    let title = |chat_ref: &ChatRef| {
        chat(group, chat_ref).map_or_else(String::new, |one| super::chats::title_line(&one.title))
    };
    let existing = existing_head(group);
    let heads = project
        .alfonsos
        .iter()
        .filter(|_| existing.is_none())
        .map(|one| HeadChoice {
            chat: one.chat.clone(),
            title: title(&one.chat),
            harness: harness_words(&one.chat.harness),
            on: project.head.as_ref() == Some(&one.chat),
        })
        .collect();
    let reports = reports_to(project, group);
    let cards = project
        .ordered()
        .into_iter()
        .map(|one| {
            let head = existing.is_none() && project.head.as_ref() == Some(&one.chat);
            Card {
                chat: one.chat.clone(),
                head,
                role: if head { HEAD.into() } else { reports.clone() },
                continues: format!("Continues {}", title(&one.chat)),
                harness: harness_words(&one.chat.harness),
            }
        })
        .collect();
    Page {
        count: format!("Project {} of {total}", at + 1),
        name: group.name(),
        folder: group.folder.clone(),
        folder_says: group
            .project
            .map_or_else(|| NEW_FOLDER.into(), super::chats::already),
        workspace_says: match (
            workspace_of(project, group) == Workspace::Unpicked,
            project.alone(),
        ) {
            (true, false) => PICK_OR_MAKE,
            (false, false) => SHARED,
            (true, true) => PICK_OR_MAKE_ALONE,
            (false, true) => BELONGS,
        },
        kept_workspace: kept_workspace(group).map(|id| workspace_name(id, known)),
        head: existing.map(str::to_owned),
        heads,
        cards,
        alone: project.alone().then(|| alone_words(group)),
    }
}

/// What a project's page says when it comes without a chat.
fn alone_words(group: &Group) -> &'static str {
    let offs = || group.chats.iter().map(|chat| off(chat));
    if offs().any(|off| matches!(off, Some(Off::Unsupported(_)))) {
        ALONE_LATER
    } else if offs().any(|off| off.is_none()) {
        ALONE_NOW
    } else {
        ALONE
    }
}

/// A workspace the registry lists, by its name, or by its id while the
/// registry doesn't name it.
fn workspace_name(id: &str, known: &Known) -> String {
    known
        .workspace(id)
        .map_or_else(|| id.to_owned(), |space| space.name.clone())
}

/// The words of the workspace picked, or none while none is.
pub fn workspace_words(
    setup: &Setup,
    project: &Project,
    group: &Group,
    known: &Known,
) -> Option<String> {
    match workspace_of(project, group) {
        Workspace::Unpicked => None,
        Workspace::Existing(id) => Some(workspace_name(&id, known)),
        Workspace::New(key) => Some(setup.new_name(&key).to_owned()),
    }
}

/// The Workspace menu of page `at`: each workspace the registry lists with how
/// many projects sit in it, by name, then those that the pages before it make,
/// then New workspace….
pub fn workspace_menu(setup: &Setup, at: usize, known: &Known) -> Vec<(Workspace, String, String)> {
    let mut spaces: Vec<_> = known.workspaces.iter().collect();
    spaces.sort_by(|a, b| (a.name.to_lowercase(), &a.id).cmp(&(b.name.to_lowercase(), &b.id)));
    let made = setup
        .named_before(at)
        .into_iter()
        .map(|(key, name)| (Workspace::New(key), name, NEW.to_owned()));
    spaces
        .into_iter()
        .map(|space| {
            (
                Workspace::Existing(space.id.clone()),
                space.name.clone(),
                super::count(space.projects, "project", "projects"),
            )
        })
        .chain(made)
        .collect()
}

/// Why the page's Next is off, in words for its foot, or none when every
/// choice is made. `setup` holds every page, so two equal names anywhere in
/// the import are found. In a project that already has a head no chat is
/// the head, so an unnamed one asks for every name.
pub fn missing(
    project: &Project,
    group: &Group,
    setup: &Setup,
    models: &Models,
    stands: Stands,
) -> Option<String> {
    let workspace = match workspace_of(project, group) {
        Workspace::Unpicked => Some("pick a workspace"),
        Workspace::New(key) if setup.new_name(&key).is_empty() => Some("name the new workspace"),
        _ => None,
    };
    let existing = existing_head(group).is_some();
    let unnamed: Vec<bool> = project
        .alfonsos
        .iter()
        .filter(|one| one.name.trim().is_empty())
        .map(|one| !existing && project.head.as_ref() == Some(&one.chat))
        .collect();
    let names = match unnamed.as_slice() {
        [] => None,
        [true] => Some("name the head"),
        _ => Some("name every Fonso"),
    };
    let wanted: Vec<&str> = workspace.into_iter().chain(names).collect();
    if !wanted.is_empty() {
        return Some(format!("{}.", super::sentence(&wanted.join(" and "))));
    }
    if project.alfonsos.iter().any(|one| !name_fits(&one.name)) {
        return Some("Give each name 1 to 24 characters.".into());
    }
    let all = setup.names();
    if project.alfonsos.iter().any(|one| {
        all.iter()
            .filter(|name| **name == one.name.trim().to_lowercase())
            .count()
            > 1
    }) {
        return Some("Give each Fonso its own name.".into());
    }
    no_model::missing(project, models, stands)
}

/// The words of the page's Next: the next project's page, or the review
/// after the last.
pub fn next_words(at: usize, total: usize) -> &'static str {
    if at + 1 < total { NEXT_PROJECT } else { REVIEW }
}
