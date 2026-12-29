//! The persona editor's Tools, Skills and Flows tabs, and the Add picker
//! that adds tool groups, skills or flows to the draft.
//!
//! Each tab ([`tab`], drawn by `rows`) lists what the persona declares,
//! each entry with its requirement, its delivery when it has one, and a
//! remove button, under the list's heading and its Add button. The Add
//! picker ([`Opened`], drawn by `pick`) opens over the editor and offers
//! what this computer serves that the draft doesn't list; Add selected
//! changes the draft, never the saved persona, and Back changes nothing.
//! The rules of what may change are core's
//! (`alfonso_core::panes::persona_editor::lists`).
//!
//! Every press acts only on the opening it was drawn for: a menu pick, a
//! remove or Add selected that reaches an editor opened again since
//! changes nothing.
//!
//! The names the tabs show and what the Add picker offers are read from
//! the service for the persona the editor is about ([`source`]).

mod pick;
mod rows;
mod skills;
pub(crate) mod source;
#[cfg(test)]
tests_in! { persona: mod source_tests; }
#[cfg(test)]
tests_in! { persona: mod tests; }

use alfonso_core::panes::persona_authoring::OpeningToken;
use alfonso_core::panes::persona_editor::lists::{Inputs, Kind, Picking, Served, ServedLists};
use alfonso_core::wire::persona_authoring::{
    Body, Capability, Delivery, Flow, Need, PackageName, Skill, SkillDelivery, SkillSource, Want,
};
use rune::TextEdit;

pub(super) use pick::draw;
pub(crate) use rows::tab;
pub(crate) use skills::finish_install;
pub(super) use skills::key_pressed;

use super::Dialog;
use super::persona_editor::Opened as Editor;
use crate::state::{App, WindowId};

/// The Add picker as it is open: which list it adds to, for which opening
/// of the editor, what is ticked and what is typed in its search field.
pub struct Opened {
    kind: Kind,
    token: OpeningToken,
    picking: Picking,
    search: TextEdit,
    /// The search field's words as the offer is narrowed by them, taken
    /// from the field on each change to its text.
    query: String,
    install: Option<skills::Install>,
}

impl Opened {
    pub(super) fn holds_changes(&self) -> bool {
        !self.picking.chosen().is_empty()
    }
}

impl Opened {
    pub(crate) fn new(kind: Kind, token: OpeningToken) -> Self {
        Self {
            kind,
            token,
            picking: Picking::default(),
            search: TextEdit::default(),
            query: String::new(),
            install: None,
        }
    }
}

/// The key of the control `control` of list `kind` of opening `token`.
fn key(token: OpeningToken, kind: Kind, control: &str) -> String {
    format!("persona-lists-{}-{}-{control}", token.0, kind.heading())
}

/// The key of the Add button of list `kind`.
fn add_key(token: OpeningToken, kind: Kind) -> String {
    key(token, kind, "add")
}

/// The editor of opening `token` when it is the dialog open on top of
/// window `window`, as it is while its tabs hold the keyboard.
fn editor_on_top(s: &App, window: WindowId, token: OpeningToken) -> Option<&Editor> {
    match s.windows.get(window).dialog.as_ref() {
        Some(Dialog::PersonaEditor(opened)) if opened.token() == token => Some(opened),
        _ => None,
    }
}

/// The Add picker of list `kind` for opening `token`, when it is the
/// dialog open on top of window `window`.
fn picker_mut(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    kind: Kind,
) -> Option<&mut Opened> {
    match s.windows.get_mut(window).dialog.as_mut() {
        Some(Dialog::PersonaLists(opened)) if opened.token == token && opened.kind == kind => {
            Some(&mut **opened)
        }
        _ => None,
    }
}

/// Opens the Add picker of list `kind` over the editor of opening `token`
/// in window `window`, when that editor is on top and its lists may
/// change. Closing the picker gives the keyboard back to the Add button.
fn open_add(s: &mut App, window: WindowId, token: OpeningToken, kind: Kind) {
    if !editor_on_top(s, window, token).is_some_and(|editor| editor.lists.editable()) {
        return;
    }
    s.cover_with_reader(
        window,
        Dialog::PersonaLists(Box::new(Opened::new(kind, token))),
        Some(add_key(token, kind)),
    );
}

// --- Sample ---

fn served(id: &str, title: &str, summary: &str) -> Served {
    Served {
        id: id.into(),
        title: title.into(),
        summary: Some(summary.into()),
        github: None,
        local: false,
    }
}

/// Reviewer's sample tool groups, skills and flows, and the names and offer the
/// service would give for them, for the editor's scenes. The tags and packages
/// are the sample's own.
pub(crate) fn reviewer_sample() -> (Body, Inputs) {
    let package = |name| PackageName::parse(name).expect("a package name");
    let capability = |tag, want| Capability::new(tag, want).expect("a tag");
    let body = Body {
        capabilities: vec![
            capability("files.read/v1", Want::Mandatory),
            capability("files.search/v1", Want::Recommended(Delivery::Direct)),
            capability("chat.ask/v1", Want::Optional(Delivery::Direct)),
        ],
        extends: None,
        flows: vec![Flow {
            flow: package("@cortexkit/flow-tidy-board"),
            need: Need::Optional,
        }],
        options: Vec::new(),
        prompt: "prompt.md".into(),
        skills: vec![Skill::new(
            SkillSource::Package(package("@cortexkit/skill-review-changes")),
            Want::Recommended(SkillDelivery::Pinned),
        )],
        unshown: Default::default(),
    };
    let offered = ServedLists {
        capabilities: vec![
            served(
                "review.files/v1",
                "Review files",
                "Leave notes on files and changes.",
            ),
            served("board/v1", "Board", "Read and update the work board."),
            served("rooms/v1", "Rooms", "Read and post in rooms."),
            served(
                "say/v1",
                "Send messages (say)",
                "Send a message in chat while working.",
            ),
        ],
        flows: Vec::new(),
        skills: Vec::new(),
    };
    let mut names = ServedLists {
        capabilities: vec![
            served(
                "files.read/v1",
                "Read files",
                "Read project files and folders.",
            ),
            served(
                "files.search/v1",
                "Search files",
                "Search by text or file name.",
            ),
            served(
                "chat.ask/v1",
                "Ask questions",
                "Ask for a decision in a Fonso chat.",
            ),
        ],
        flows: vec![served(
            "@cortexkit/flow-tidy-board",
            "Tidy the board",
            "Keep a Fonso\u{2019}s board up to date.",
        )],
        skills: vec![served(
            "@cortexkit/skill-review-changes",
            "Review changes",
            "Look for missing checks and unintended changes.",
        )],
    };
    names
        .capabilities
        .extend(offered.capabilities.iter().cloned());
    (
        body,
        Inputs {
            inherited: ServedLists::default(),
            names,
            offered,
            ..Inputs::default()
        },
    )
}

/// The Add tools picker open over the editor on top of the first window, with
/// its first offer ticked.
pub(crate) fn pick_scene(s: &mut App) {
    let window = s.windows.first_id();
    let Some(editor) = s
        .windows
        .get(window)
        .dialog
        .as_ref()
        .and_then(|dialog| match dialog {
            Dialog::PersonaEditor(opened) => Some(opened),
            _ => None,
        })
    else {
        return;
    };
    let token = editor.token();
    let first = editor
        .lists
        .offered(Kind::Tools, &editor.inputs.offered)
        .first()
        .map(|served| served.id.clone());
    open_add(s, window, token, Kind::Tools);
    if let (Some(picker), Some(first)) = (picker_mut(s, window, token, Kind::Tools), first) {
        picker.picking.toggle(&first);
    }
}

/// A picture of the skills picker, including a search after one skill has
/// already been added to the draft.
pub(crate) fn skill_scene(s: &mut App, query: &str) {
    use alfonso_core::panes::persona_editor::served;
    use alfonso_core::wire::agent_configuration::for_new;
    use serde_json::json;

    let window = s.windows.first_id();
    let Some(Dialog::PersonaEditor(editor)) = s.windows.get_mut(window).dialog.as_mut() else {
        return;
    };
    let token = editor.token();
    let rows = json!({"result":{"capabilities":[], "flows":[], "skills":[], "other":{
        "capabilities":[], "flows":[], "skills":[
            {"id":"@cortexkit/skill-meeting-notes", "title":"Take meeting notes", "summary":"Summarize decisions and who will do what.",
                "need":"optional", "checked":true, "locked":false, "delivery":"search", "deliveries":["off","search","pinned"]},
            {"id":"writing-notes-on-this-computer", "title":"Writing notes", "local":true, "pin":{"skill":"writing-notes"},
                "need":"optional", "checked":true, "locked":false, "delivery":"search", "deliveries":["off","search","pinned"]}
        ]}
    }});
    let read = for_new(&serde_json::to_vec(&rows).unwrap()).unwrap();
    let existing_names = std::mem::take(&mut editor.inputs.names.skills);
    editor.draft.set_builds_on(None);
    let about = served::about(editor.draft.builds_on());
    editor.inputs_read.follow(about, &mut editor.inputs);
    let ticket = editor
        .inputs_read
        .issue()
        .expect("the sample persona has no base");
    editor
        .inputs_read
        .landed(&ticket, Ok(read), &mut editor.inputs);
    editor.inputs.names.skills.extend(existing_names);
    if query == "notes" {
        editor.lists.add(
            Kind::Skills,
            &["@cortexkit/skill-meeting-notes".into()],
            &editor.inputs.offered,
        );
    }
    let page = json!({"schema": "ck-catalog-browse/v1", "next_cursor": null, "packages": [
        {"name": "@cortexkit/skill-review", "title": "Review changes", "kind": "skill", "latest_version": "2.0.0", "first_party": true,
            "published_at": "2026-12-10T09:00:00Z", "summary": "Check a change against the project’s guidelines."},
        {"name": "@cortexkit/skill-release", "title": "Prepare a release", "kind": "skill", "latest_version": "2.0.0", "first_party": true,
            "published_at": "2026-12-10T09:00:00Z", "summary": "Check the release notes and package list."}
    ]});
    let packages =
        alfonso_core::wire::cloud_catalog::browse::decode(&serde_json::to_vec(&page).unwrap())
            .unwrap()
            .packages;
    let held = &mut *s.data.cloud_catalog;
    let catalog = held.packages.get_or_insert_with(Vec::new);
    catalog
        .retain(|package| package.kind != alfonso_core::wire::cloud_catalog::browse::Kind::Skill);
    catalog.extend(packages);
    open_add(s, window, token, Kind::Skills);
    if let Some(picker) = picker_mut(s, window, token, Kind::Skills) {
        picker.query = query.into();
        picker.search.text = query.into();
    }
}
