//! The review: what the one press on Import will do, project by project:
//! its workspace, its knowledge, and each Alfonso with its role, the chat it
//! continues and what it runs. The promise that the old setup stays as it is
//! sits above the button. A project that already has a head lists every
//! Alfonso as reporting to that head, with a note naming the one that would
//! take the head's place if the project has none when the import starts. A
//! project that comes without a chat says so, and lists no Alfonso.

use crate::wire::mc_import::projects::Counts;
use crate::wire::model_names::Names;

use super::chats::{Group, GroupKey, key};
use super::gone;
use super::memories::{self, of_projects};
use super::no_model;
use super::places::both_words;
use super::programs::Stands;
use super::setup::{
    HEAD, Models, Project, Setup, Workspace, existing_head, model_label, reports_to, workspace_of,
};
use super::{Known, count, harness_words};

pub const KNOWLEDGE: &str = "Its memories, notes, primers and indexed commits come along.";
pub const PROMISE: &str = "Nothing in your old setup is changed. The chats stay where they were and keep working with the 0.49 plugin; here each one continues as a copy, with every message, its summaries and its notes. No model is called during the import.";

/// On the card of a project that was added before the import stopped.
pub const ADDED: &str = "Added.";

/// The same promise where no chat comes.
pub const PROMISE_ALONE: &str = "Nothing in your old setup is changed. The chats, memories and notes stay where they were and keep working with the 0.49 plugin; here the memories and notes are a copy. No model is called during the import.";

/// One Alfonso's line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub chat: super::ChatRef,
    pub name: String,
    pub role: String,
    pub title: String,
    /// "OpenCode 2 · Claude Opus 4.7".
    pub runs: String,
    /// Under `runs`, the model's detail as its Model field gives it (see
    /// [`Label`](crate::panes::details_dialog::harness::Label)): "OpenAI
    /// Platform · Pay per token".
    pub detail: Option<String>,
}

/// One project's card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub name: String,
    /// Its workspace, and whether the project is new. That a workspace is new
    /// stands in the line over the cards ([`about`]).
    pub sub: String,
    /// What comes besides the chats.
    pub knowledge: String,
    pub lines: Vec<Line>,
    /// Under the lines of a project that already has a head: whom the new
    /// Alfonsos report to, and which one would become the head instead.
    pub note: Option<String>,
}

/// How many chats `setup` brings, in how many projects, and how many
/// projects come without one.
fn counts(setup: &Setup) -> (usize, usize, usize) {
    let chats = setup
        .projects
        .iter()
        .map(|project| project.alfonsos.len())
        .sum();
    let alone = setup.projects.iter().filter(|one| one.alone()).count();
    (chats, setup.projects.len() - alone, alone)
}

/// The line over the cards. A new workspace is named here once, however many
/// projects go into it, so that it doesn't look like one for each.
pub fn about(setup: &Setup, groups: &[Group]) -> String {
    let (alfonsos, projects, alone) = counts(setup);
    let (spaces, every) = setup.new_workspaces(groups);
    let spaces = match spaces.as_slice() {
        [] => None,
        [one] => Some(format!("the new workspace {one}")),
        many => Some(format!("{} new workspaces", many.len())),
    };
    if projects == 0 {
        let whose = count(alone, "project", "projects");
        return match spaces {
            None => {
                format!("Import brings the memories and notes of {whose}, and makes no Fonso.")
            }
            Some(spaces) if every => format!(
                "Import brings the memories and notes of {whose} into {spaces}, and makes no Fonso."
            ),
            Some(spaces) => format!(
                "Import brings the memories and notes of {whose}, and makes {spaces} and no Fonso."
            ),
        };
    }
    let makes = format!(
        "Import makes {} in {}",
        count(alfonsos, "Fonso", "Fonsos"),
        count(projects, "project", "projects"),
    );
    if let Some(spaces) = spaces {
        let more = if alone > 0 {
            format!(" It also brings the memories and notes of {alone} more.")
        } else {
            String::new()
        };
        return if every {
            format!("{makes}, in {spaces}.{more}")
        } else {
            // Another project goes into a workspace that is there already.
            format!("{makes}, and {spaces}.{more}")
        };
    }
    let whose = if projects == 1 {
        "the project's"
    } else {
        "each project's"
    };
    if alone == 0 {
        format!("{makes}, and brings {whose} knowledge.")
    } else {
        format!(
            "{makes} with {whose} knowledge, and brings the memories and notes of {alone} more."
        )
    }
}

/// The words of the button that imports: "Import 5 chats", "Import 5 chats
/// and the memories of 1 project" or "Import the memories of 2 projects".
pub fn import_words(setup: &Setup) -> String {
    let (chats, _, alone) = counts(setup);
    let chats = (chats > 0 || alone == 0).then(|| count(chats, "chat", "chats"));
    let alone = (alone > 0).then(|| of_projects(alone));
    let what: Vec<String> = chats.into_iter().chain(alone).collect();
    format!("Import {}", what.join(" and "))
}

/// Why Import is off for want of a model, for the review's foot. A list can
/// change while the review stands.
pub fn no_model_words(setup: &Setup, models: &Models, stands: Stands) -> Option<String> {
    setup
        .projects
        .iter()
        .find_map(|project| no_model::missing(project, models, stands))
}

/// The promise above the button.
pub fn promise(setup: &Setup) -> &'static str {
    if counts(setup).0 == 0 {
        PROMISE_ALONE
    } else {
        PROMISE
    }
}

fn sub(setup: &Setup, project: &Project, group: &Group, known: &Known) -> String {
    let made = if group.project.is_some() {
        "already a project"
    } else {
        "new project"
    };
    match workspace_of(project, group) {
        Workspace::Existing(id) => format!(
            "{} workspace \u{b7} {made}",
            known
                .workspace(&id)
                .map_or(id.as_str(), |space| &space.name)
        ),
        Workspace::New(key) => format!("{} workspace \u{b7} {made}", setup.new_name(&key)),
        Workspace::Unpicked => made.into(),
    }
}

/// What comes into `project` besides its chats.
fn knowledge(setup: &Setup, project: &Project, group: &Group, groups: &[Group]) -> String {
    let own = group.memories.and_then(|memories| memories.counts);
    if project.alone() {
        let olds = group.olds.iter().map(|old| old.counts);
        let sum = own.into_iter().chain(olds).reduce(|sum, one| Counts {
            memories: sum.memories.saturating_add(one.memories),
            notes: sum.notes.saturating_add(one.notes),
        });
        return match sum {
            Some(counts) => format!(
                "{} \u{b7} {}",
                memories::ONLY,
                super::counts::review_words(counts)
            ),
            None => memories::ONLY.into(),
        };
    }
    if group.left && group.all_from_elsewhere() {
        return gone::REMEMBERED.into();
    }
    // Two folders of one old project that become two projects here.
    let comes = |key: &GroupKey| setup.projects.iter().any(|one| one.key == *key);
    let shared = match &group.elsewhere {
        Some((home, _)) if comes(home) => groups
            .iter()
            .find(|one| one.key == *home)
            .and_then(|home| home.memories?.counts),
        Some(_) => None,
        None => own.filter(|_| {
            groups.iter().any(|other| {
                comes(&other.key)
                    && other
                        .elsewhere
                        .as_ref()
                        .is_some_and(|(home, _)| *home == group.key)
            })
        }),
    };
    let more = shared.map(both_words).or_else(|| {
        let olds = group.olds_words()?;
        Some(format!("So do {olds}."))
    });
    match more {
        Some(more) => format!("{KNOWLEDGE} {more}"),
        None => KNOWLEDGE.into(),
    }
}

/// One card per project, in the pages' order. Its lines go in the order the
/// import sends them: the chat named as the head first.
pub fn cards(
    setup: &Setup,
    groups: &[Group],
    known: &Known,
    models: &Models,
    names: &Names,
) -> Vec<Card> {
    setup
        .projects
        .iter()
        .filter_map(|project| {
            let group = groups.iter().find(|group| group.key == project.key)?;
            let existing = existing_head(group).is_some();
            let reports = reports_to(project, group);
            let lines: Vec<Line> = project
                .ordered()
                .into_iter()
                .map(|one| {
                    let title = group
                        .chats
                        .iter()
                        .find(|chat| key(chat) == one.chat)
                        .map_or_else(String::new, |chat| super::chats::title_line(&chat.title));
                    let title = match group.chat_from(&one.chat) {
                        Some(from) => format!("{title} \u{b7} {from}"),
                        None => title,
                    };
                    let harness = harness_words(&one.chat.harness);
                    let (runs, detail) = match model_label(models, one, names) {
                        Some(label) => (format!("{harness} \u{b7} {}", label.name), label.detail),
                        None => (harness, None),
                    };
                    Line {
                        chat: one.chat.clone(),
                        name: one.name.trim().to_owned(),
                        role: if !existing && project.head.as_ref() == Some(&one.chat) {
                            HEAD.into()
                        } else {
                            reports.clone()
                        },
                        title,
                        runs,
                        detail,
                    }
                })
                .collect();
            let note = lines.first().filter(|_| existing).map(|first| {
                format!(
                    "New Fonsos report to whoever heads the project at import. If it has no head then, {} takes that role.",
                    first.name
                )
            });
            Some(Card {
                name: group.name(),
                sub: sub(setup, project, group, known),
                knowledge: knowledge(setup, project, group, groups),
                lines,
                note,
            })
        })
        .collect()
}
