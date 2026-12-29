//! Pictures of a project made with no folder in the Projects place: the
//! form with "This project has no folder" ticked, for a project and for a
//! new workspace's first one, the same once the kinds offer the personal
//! kind, its refusals, and the page of such a project. Nothing here sends.

use alfonso_core::panes::projects::no_folder as words;
use alfonso_core::wire::projects::{
    Failure, PackRead, PackState,
    kinds::{Answer, Kind},
};
use serde_json::json;

use super::*;

/// Registered in `scene_table.rs`.
pub(crate) const NO_FOLDER_SCENES: &[crate::Scene] = &[
    ("projects-adding-nofolder", |s| adding(s, false)),
    ("projects-adding-workspace-nofolder", |s| adding(s, true)),
    ("projects-adding-nofolder-personal", personal),
    ("projects-adding-nofolder-old", |s| {
        refused(
            s,
            Failure::PeerTooOld(vec!["7e1d2c3b4a5968778695a4b3c2d1e0f1".into()]),
            &["Test VM".into()],
        )
    }),
    ("projects-adding-nofolder-taken", |s| {
        refused(s, Failure::Refusal("project_id_occupied".into()), &[])
    }),
    ("projects-nofolder-page", page),
];

/// The form with the tick on: a new project in Side projects named
/// Reading list, or a new workspace Home whose first project is Personal.
fn adding(s: &mut App, workspace: bool) {
    super::scene(
        s,
        if workspace {
            "adding-workspace"
        } else {
            "adding"
        },
    );
    if !workspace {
        let own = &mut *s.windows.scene_mut().panes.projects;
        own.cursor = Some(Pick::Workspace("side".into()));
        own.opened = true;
    }
    let Some(form) = s.panes.projects.form.as_mut() else {
        return;
    };
    if workspace {
        form.workspace_name = TextEdit::new("Home");
        form.project_name = TextEdit::new("Personal");
    } else {
        form.kind = FormKind::Project {
            workspace: "side".into(),
            name: "Side projects".into(),
        };
        form.project_name = TextEdit::new("Reading list");
    }
    form.project_folder = None;
    form.git = None;
    form.no_folder = true;
}

/// The same form once the kinds Entorhinal gives offer the personal kind.
fn personal(s: &mut App) {
    adding(s, false);
    let kinds: Vec<Kind> = [rules::SOFTWARE, words::PERSONAL]
        .into_iter()
        .map(|domain| {
            serde_json::from_value(json!({"domain": domain, "sources": ["signed_default"]}))
                .expect("a scene's kind")
        })
        .collect();
    s.data.projects.kinds = Some(Answer::Read(kinds));
}

/// The form after Entorhinal refused the project, worded with
/// `computers` as the computers' names.
fn refused(s: &mut App, failure: Failure, computers: &[String]) {
    adding(s, false);
    let Some(number) = s.panes.projects.form.as_ref().map(|form| form.number) else {
        return;
    };
    let words = words::form_refusal(&failure, "Reading list", None, computers)
        .expect("a refusal of a project with no folder");
    s.panes.projects.feedback.insert(
        Target::Form(number),
        Feedback {
            detail_agent: None,
            words,
            retry: None,
            cannot_ask_first: None,
        },
    );
}

/// The page of Personal, a project made with no folder in the workspace
/// Home, picked among the cards.
fn page(s: &mut App) {
    super::scene(s, "cards");
    if let Some(list) = s.data.projects.registry.as_mut() {
        if let Some(workspaces) = list.workspaces.as_mut() {
            workspaces.insert(
                0,
                serde_json::from_value(
                    json!({"workspaceId": "home", "name": "Home", "root": null}),
                )
                .expect("a scene's workspace"),
            );
        }
        if let Some(projects) = list.projects.as_mut() {
            projects.push(
                serde_json::from_value(json!({"projectId": "personal", "name": "Personal",
                    "workspaceId": "home", "roots": [], "rootRecords": [], "rootless": true}))
                .expect("a scene's project"),
            );
        }
    }
    let facts = &mut s.data.projects.facts;
    facts.domains.insert("personal".into(), None);
    facts.packs.insert(
        "personal".into(),
        PackRead {
            project_id: "personal".into(),
            state: PackState::Unset,
            local: None,
            status: None,
            pack: None,
        },
    );
    let own = &mut *s.windows.scene_mut().panes.projects;
    own.cursor = Some(Pick::Project("personal".into()));
    own.opened = true;
}
