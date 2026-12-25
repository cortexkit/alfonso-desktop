//! The persona editor's states, each a scene of its own named
//! `persona-editor-<state>`. The Catalog behind them is the persona sample of
//! `panes::catalog::persona_scenes`; what a dialog shows beyond its frame is
//! drawn by the part of the editor that fills it.

use alfonso_core::panes::persona_authoring::ComputerId;
use alfonso_core::panes::persona_editor::draft::{Field, alfonso_base};
use alfonso_core::panes::persona_editor::{Entry, Origin, Start, Tab};
use alfonso_core::wire::persona_authoring::private::ForkedFrom;
use alfonso_core::wire::persona_authoring::{ExactVersion, PackageName};

use super::{Opened, discard, opened_over};
use crate::dialog::{
    Dialog, persona_insert, persona_instructions, persona_lists, persona_options, persona_preview,
    persona_publish, persona_save,
};
use crate::panes::catalog::persona_scenes::{self as catalog, COMPUTER, reviewer};
use crate::panes::catalog::personas::HERE;
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("persona-editor-update", catalog::update),
    ("persona-editor-fork", |s| {
        editor(s, fork(), Tab::Overview, |opened| {
            opened
                .typed(Field::Title, "Reviewer")
                .typed(Field::Name, "persona-reviewer")
        })
    }),
    ("persona-editor-created", |s| {
        editor(s, Start::New, Tab::Overview, reviewer_typed)
    }),
    ("persona-editor-extended", |s| {
        editor(s, Start::New, Tab::Overview, |opened| {
            reviewer_typed(opened).building_on(Some(alfonso_base()))
        })
    }),
    ("persona-editor-discard-new", |s| {
        editor(s, Start::New, Tab::Instructions, reviewer_typed);
        discard_prompt(s);
    }),
    ("persona-editor-discard-fork", |s| {
        editor(s, fork(), Tab::Overview, reviewer_typed);
        show_discard(s);
    }),
    ("persona-editor-discard-edit", |s| {
        edit(s, Tab::Instructions);
        discard_prompt(s);
    }),
    ("persona-editor-instructions", |s| {
        edit(s, Tab::Instructions)
    }),
    ("persona-editor-tools", |s| edit(s, Tab::Tools)),
    ("persona-editor-pick", |s| {
        edit(s, Tab::Tools);
        persona_lists::pick_scene(s);
    }),
    ("persona-editor-skills", |s| edit(s, Tab::Skills)),
    ("persona-editor-flows", |s| edit(s, Tab::Flows)),
    ("persona-editor-options", |s| edit(s, Tab::Options)),
    ("persona-editor-option-edit", |s| {
        edit(s, Tab::Options);
        persona_options::option_edit_scene(s);
    }),
    ("persona-editor-unused", |s| {
        edit(s, Tab::Options);
        persona_options::unused_scene(s);
    }),
    ("persona-editor-select", |s| {
        edit(s, Tab::Instructions);
        persona_instructions::select_scene(s);
    }),
    ("persona-editor-condition", |s| {
        edit(s, Tab::Instructions);
        persona_instructions::condition_scene(s);
    }),
    ("persona-editor-inserted", |s| {
        edit(s, Tab::Instructions);
        persona_instructions::inserted_scene(s);
    }),
    ("persona-editor-preview", |s| {
        edit(s, Tab::Instructions);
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
        edit(s, Tab::Instructions);
        persona_preview::tool_preview_scene(s);
    }),
    ("persona-editor-context", |s| {
        edit(s, Tab::Instructions);
        persona_preview::context_scene(s);
    }),
    ("persona-editor-vocabulary", |s| {
        edit_served(s);
        persona_insert::vocabulary_scene(s);
    }),
    ("persona-editor-template-error", |s| {
        edit(s, Tab::Instructions);
        persona_preview::template_error_scene(s);
    }),
    ("persona-editor-inherited", |s| {
        edit(s, Tab::Options);
        persona_options::inherited_scene(s);
    }),
    ("persona-editor-private", catalog::private),
    ("persona-editor-changes", |s| {
        edit(s, Tab::Instructions);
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
        .typed(Field::Name, "persona-reviewer")
        .typed(Field::Summary, "Checks changes against project guidelines.")
}

fn discard_prompt(s: &mut App) {
    let window = s.windows.get_mut(s.windows.first_id());
    if let Some(Dialog::PersonaEditor(editor)) = window.dialog.as_mut() {
        let text = format!(
            "{}\n\nBefore handing back the review, note which checks you ran and which you couldn't run.",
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

/// The editor open on Reviewer at its Instructions, with what a preview of
/// the sample setup serves of the template's inputs.
fn edit_served(s: &mut App) {
    let start = Start::Edit {
        slot: reviewer(),
        title: "Reviewer".into(),
    };
    let (body, inputs) = persona_lists::reviewer_sample();
    editor(s, start, Tab::Instructions, |opened| {
        opened
            .with_lists(&body, inputs)
            .with_instructions(persona_instructions::REVIEWER_PROMPT)
            .with_served(persona_insert::served_sample())
    });
}
