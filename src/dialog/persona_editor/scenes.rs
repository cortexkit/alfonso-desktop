//! The persona editor's states, each a scene of its own named
//! `persona-editor-<state>`. The Catalog behind them is the persona sample of
//! `panes::catalog::persona_scenes`; what a dialog shows beyond its frame is
//! drawn by the part of the editor that fills it.

use alfonso_core::panes::persona_authoring::ComputerId;
use alfonso_core::panes::persona_editor::draft::{Field, alfonso_base};
use alfonso_core::panes::persona_editor::lists::{Inputs, Served, ServedLists};
use alfonso_core::panes::persona_editor::{Entry, Origin, Start, Tab};
use alfonso_core::wire::persona_authoring::private::{ForkedFrom, read_original_reply};
use alfonso_core::wire::persona_authoring::{ExactVersion, PackageName};

use super::{Opened, opened_over};
use crate::dialog::discard;
use crate::dialog::{
    Dialog, persona_insert, persona_instructions, persona_lists, persona_options, persona_preview,
    persona_publish, persona_save,
};
use crate::panes::catalog::persona_scenes::{self as catalog, COMPUTER, reviewer};
use crate::panes::catalog::personas::HERE;
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("persona-copy", |s| assistant(s, Tab::Persona, "Assistant")),
    ("persona-copy-tools", |s| {
        assistant(s, Tab::Tools, "Assistant")
    }),
    ("persona-copy-advanced", |s| {
        assistant(s, Tab::Advanced, "Assistant")
    }),
    ("persona-copy-saved", persona_save::saved_scene),
    ("persona-copy-long", |s| {
        assistant(
            s,
            Tab::Persona,
            "AssistantForPlanningInternationalConferencesHouseholdDecisionsAndImportantDeadlines",
        )
    }),
    ("persona-editor-update", catalog::update),
    ("persona-editor-fork", |s| {
        editor(s, fork(), Tab::Persona, |opened| opened)
    }),
    ("persona-editor-created", |s| {
        editor(s, Start::New, Tab::Advanced, reviewer_typed)
    }),
    ("persona-editor-extended", |s| {
        editor(s, Start::New, Tab::Advanced, |opened| {
            reviewer_typed(opened).building_on(Some(alfonso_base()))
        })
    }),
    ("persona-editor-discard-new", |s| {
        editor(s, Start::New, Tab::Advanced, reviewer_typed);
        discard_prompt(s);
    }),
    ("persona-editor-discard-fork", |s| {
        editor(s, fork(), Tab::Persona, reviewer_typed);
        show_discard(s);
    }),
    ("persona-editor-discard-edit", |s| {
        edit(s, Tab::Advanced);
        discard_prompt(s);
    }),
    ("persona-editor-instructions", |s| edit(s, Tab::Advanced)),
    ("persona-editor-tools", |s| edit(s, Tab::Tools)),
    ("persona-editor-pick", |s| {
        edit(s, Tab::Tools);
        persona_lists::pick_scene(s);
    }),
    ("persona-editor-skills", |s| edit(s, Tab::Skills)),
    ("persona-add-skill-full", |s| {
        add_skill_scene(s, "");
    }),
    ("persona-add-skill-search", |s| {
        add_skill_scene(s, "notes");
    }),
    ("persona-add-skill-empty", |s| {
        add_skill_scene(s, "no-such-skill");
    }),
    ("catalog-personas-list", catalog::grouped),
    ("persona-editor-flows", |s| edit(s, Tab::Flows)),
    ("persona-editor-options", |s| edit_options(s)),
    ("persona-editor-option-edit", |s| {
        edit_options(s);
        persona_options::option_edit_scene(s);
    }),
    ("persona-editor-unused", |s| {
        edit_options(s);
        persona_options::unused_scene(s);
    }),
    ("persona-editor-select", |s| {
        edit(s, Tab::Advanced);
        persona_instructions::select_scene(s);
    }),
    ("persona-editor-condition", |s| {
        edit(s, Tab::Advanced);
        persona_instructions::condition_scene(s);
    }),
    ("persona-editor-inserted", |s| {
        edit(s, Tab::Advanced);
        persona_instructions::inserted_scene(s);
    }),
    ("persona-editor-preview", |s| {
        edit(s, Tab::Advanced);
        persona_preview::preview_scene(s);
    }),
    ("persona-editor-values", |s| {
        edit_served(s);
        persona_insert::values_scene(s);
    }),
    ("persona-editor-optional", |s| {
        edit_served(s);
        persona_insert::optional_scene(s);
    }),
    ("persona-editor-model-condition", |s| {
        edit_served(s);
        persona_insert::model_condition_scene(s);
    }),
    ("persona-editor-tool-condition", |s| {
        edit_served(s);
        persona_insert::tool_condition_scene(s);
    }),
    ("persona-editor-tool-preview", |s| {
        edit(s, Tab::Advanced);
        persona_preview::tool_preview_scene(s);
    }),
    ("persona-editor-context", |s| {
        edit(s, Tab::Advanced);
        persona_preview::context_scene(s);
    }),
    ("persona-editor-vocabulary", |s| {
        edit_served(s);
        persona_insert::vocabulary_scene(s);
    }),
    ("persona-editor-template-error", |s| {
        edit(s, Tab::Advanced);
        persona_preview::template_error_scene(s);
    }),
    ("persona-editor-inherited", |s| {
        edit_options(s);
        persona_options::inherited_scene(s);
    }),
    ("persona-editor-private", catalog::private),
    ("persona-editor-changes", |s| {
        edit(s, Tab::Advanced);
        persona_save::changes_scene(s);
    }),
    ("persona-editor-used", persona_save::used_scene),
    ("persona-editor-delete", persona_save::delete_scene),
    ("persona-editor-prepare", persona_publish::prepare_scene),
    (
        "persona-editor-publisher-pick",
        persona_publish::publisher_pick_scene,
    ),
    (
        "persona-editor-publisher-none",
        persona_publish::publisher_none_scene,
    ),
    (
        "persona-editor-publisher-error",
        persona_publish::publisher_error_scene,
    ),
    // The final review that publishes comes with its own dialog; until
    // then its scene is the Catalog it opens over.
    ("persona-editor-publish", persona_publish::publish_scene),
];

fn add_skill_scene(s: &mut App, query: &str) {
    editor(s, Start::New, Tab::Skills, reviewer_typed);
    persona_lists::skill_scene(s, query);
}

fn assistant(s: &mut App, tab: Tab, title: &str) {
    let Start::ForkCatalog { release, .. } = fork() else {
        unreachable!()
    };
    let summary = "Helps me plan the day and keep track of decisions.";
    let prompt = "Start each morning with the three things that need my attention.\n\n\
        When I ask for a decision, recommend an option and say why. Keep a note of what we decide.\n\n\
        Ask before sending an email or changing a calendar event.";
    let reply = serde_json::json!({"result": {
        "name": release.name.as_str(), "version": release.version.as_str(),
        "title": title, "summary": summary, "prompt": prompt, "extends": "base",
        "body": {"capabilities": [], "extends": "base", "flows": [], "options": [], "prompt": "PROMPT.md", "skills": []},
        "message_tool_snapshot": {}, "requires": {"packages": {}}
    }}).to_string();
    let source = read_original_reply(&release.name, &release.version, Ok(reply.as_bytes()))
        .expect("sample body");
    let start = Start::ForkCatalog {
        release,
        title: title.into(),
    };
    let inherited = ServedLists {
        capabilities: [
            ("files", "Files", "Read and change files in the project."),
            ("commands", "Commands", "Run commands on the computer."),
            (
                "web_search",
                "Web search",
                "Look for information on the web.",
            ),
        ]
        .map(|(id, title, summary)| Served {
            id: id.into(),
            title: title.into(),
            summary: Some(summary.into()),
            github: None,
            local: false,
        })
        .into(),
        ..ServedLists::default()
    };
    editor(s, start, tab, |mut opened| {
        opened.draft.load_source(&source);
        opened.baseline.overview.load_source(&source);
        opened.show_draft();
        opened.unread = None;
        opened
            .with_lists(
                source.body(),
                Inputs {
                    names: inherited.clone(),
                    inherited,
                    ..Inputs::default()
                },
            )
            .with_instructions(prompt)
    });
}

/// Code 2.0.0, the installed release Reviewer is based on.
fn fork() -> Start {
    Start::ForkCatalog {
        release: ForkedFrom {
            name: PackageName::parse(catalog::CODE).expect("a package name"),
            version: ExactVersion::parse("2.0.0").expect("a version"),
        },
        title: "Code".into(),
    }
}

/// A new persona filled in as Reviewer.
fn reviewer_typed(opened: Opened) -> Opened {
    opened
        .typed(Field::Title, "Reviewer")
        .typed(Field::Summary, "Checks changes against project guidelines.")
}

fn discard_prompt(s: &mut App) {
    let window = s.windows.get_mut(s.windows.first_id());
    if let Some(Dialog::PersonaEditor(editor)) = window.dialog.as_mut() {
        let text = format!(
            "{}\n\nBefore handing back the review, note which checks you ran and which you couldn’t run.",
            persona_instructions::REVIEWER_PROMPT
        );
        let end = text.len();
        editor.instructions.type_for_scene(&text, end..end);
    }
    show_discard(s);
}

fn show_discard(s: &mut App) {
    assert!(discard::show(s, s.windows.first_id(), None));
}

/// The editor open on `start` at tab `tab`, over the Catalog with Code
/// picked for a new persona or a copy, and with Reviewer picked otherwise,
/// with `fill` typed into it.
fn editor(s: &mut App, start: Start, tab: Tab, fill: impl FnOnce(Opened) -> Opened) {
    if matches!(start, Start::Edit { .. }) {
        catalog::private(s);
    } else {
        catalog::update(s);
    }
    let entry = Entry {
        start,
        computer: ComputerId::new(HERE),
        generation: s.data.persona_list.generation,
        origin: Origin::Catalog,
    };
    let window = s.windows.first_id();
    let opened = fill(opened_over(s, window, entry, Some(COMPUTER.into()), String::new()).on(tab));
    s.open_dialog(window, Dialog::PersonaEditor(Box::new(opened)));
}

/// The editor open on Reviewer at tab `tab`, with its tool groups, skills,
/// flows and instructions filled in from the sample.
fn edit(s: &mut App, tab: Tab) {
    let start = Start::Edit {
        slot: reviewer(),
        title: "Reviewer".into(),
    };
    let (body, inputs) = persona_lists::reviewer_sample();
    editor(s, start, tab, |opened| {
        opened
            .with_lists(&body, inputs)
            .with_instructions(persona_instructions::REVIEWER_PROMPT)
    });
}

fn edit_options(s: &mut App) {
    edit(s, Tab::Advanced);
    if let Some(Dialog::PersonaEditor(editor)) = s.windows.scene_mut().dialog.as_mut() {
        editor.open_options();
    }
}

/// The editor open on Reviewer at its Instructions, with what a preview of
/// the sample setup serves of the template's inputs.
fn edit_served(s: &mut App) {
    let start = Start::Edit {
        slot: reviewer(),
        title: "Reviewer".into(),
    };
    let (body, inputs) = persona_lists::reviewer_sample();
    editor(s, start, Tab::Advanced, |opened| {
        opened
            .with_lists(&body, inputs)
            .with_instructions(persona_instructions::REVIEWER_PROMPT)
            .with_served(persona_insert::served_sample())
    });
}
