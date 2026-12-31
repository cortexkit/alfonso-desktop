//! Sends the preview's `persona.preview` calls over this computer's own
//! connection, off the window thread, and hands each answer back to the preview
//! that asked for it (`dialog::poll_agent_dialogs`). A preview only reads; an
//! answer that comes back after its preview closed, or for an ask made before
//! the latest, is dropped. A window drawn with no connection (a scene, a
//! script) sends nothing; the scenes stand the pinned recordings in for the
//! service's answers.

use alfonso_core::panes::persona_authoring::{OpeningToken, PreviewLanded, PreviewTicket};
use alfonso_core::panes::persona_template::condition::preview_title;
use alfonso_core::panes::persona_template::preview::{
    Pair, Setup, Subject, inputs, scene_sample, subjects,
};
use alfonso_core::wire::persona_authoring::private::FlatDraft;
use alfonso_core::wire::persona_authoring::{OptionDef, Slug};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{Opened, View, answered, dialog_mut, own};
use crate::dialog::Dialog;
use crate::dialog::persona_editor::{Opened as Editor, held_mut};
use crate::dialog::persona_instructions;
use crate::state::{App, WindowId};

/// One answer to one ticket of preview `serial` over opening `token`.
pub(crate) struct Reply {
    token: OpeningToken,
    serial: u64,
    ticket: PreviewTicket,
    answer: Result<Vec<u8>, CallError>,
}

fn reply(
    token: OpeningToken,
    serial: u64,
    ticket: PreviewTicket,
    answer: Result<Vec<u8>, CallError>,
) -> crate::source::agent_dialogs::Reply {
    crate::source::agent_dialogs::Reply::PersonaPreview(Box::new(Reply {
        token,
        serial,
        ticket,
        answer,
    }))
}

/// Sends `ticket`'s request for preview `serial` over opening `token` on
/// this computer's connection. False when there is none, when nothing can
/// leave the app.
pub(super) fn send(s: &mut App, token: OpeningToken, serial: u64, ticket: PreviewTicket) -> bool {
    let request = ticket.request();
    let (op, params) = (request.op(), request.params());
    #[cfg(test)]
    if let Some(calls) = &mut s.data.agent_dialogs.calls {
        let answer = calls(op, params);
        s.data
            .agent_dialogs
            .replies
            .push(reply(token, serial, ticket, answer));
        return true;
    }
    crate::source::agent_dialogs::read_here(s, op, params, move |answer| {
        reply(token, serial, ticket, answer)
    })
}

/// Whether `reply` answers the preview open as `dialog`.
pub(crate) fn sent(dialog: &Dialog, reply: &Reply) -> bool {
    match dialog {
        Dialog::PersonaPreview(opened) => {
            opened.token == reply.token && opened.serial == reply.serial
        }
        Dialog::PersonaInsert(opened) => opened.read.is_some_and(|read| {
            read.token == reply.token && read.serial == reply.serial && read.problem().is_none()
        }),
        _ => false,
    }
}

/// Gives `reply` to the editor under the preview that asked for it, when
/// that preview is still open on top of window `window`. True when what the
/// preview shows changed.
pub(crate) fn landed(s: &mut App, window: WindowId, reply: Reply) -> bool {
    if let Some(dialog @ Dialog::PersonaInsert(opened)) = s.windows.get(window).dialog.as_ref() {
        if !sent(dialog, &reply) {
            return false;
        }
        let mut read = opened
            .read
            .expect("only a waiting picker accepts a preview");
        let result = read.finish(s, window, &reply.ticket, reply.answer.as_deref());
        if let Err(why) = result {
            read.request = Err(why);
        }
        super::super::persona_insert::read_finished(s, window, read);
        return true;
    }
    let Reply {
        token,
        serial,
        ticket,
        answer,
    } = reply;
    if dialog_mut(s, window, token, serial).is_none() {
        return false;
    }
    if super::follow(s, window) {
        return true;
    }
    let Some(editor) = held_mut(s, window, token) else {
        return false;
    };
    let landed = editor.opening.preview_landed(&ticket, answer.as_deref());
    if landed != PreviewLanded::Shown {
        return false;
    }
    answered(s, window, token, serial);
    true
}

// --- Sample states ---

/// The v1.2 persona authoring recordings whose vocabularies name their
/// words; their preview replies stand in for the service's answers.
const NAMED: &str = include_str!("../../../fixtures/persona-authoring-v1.2/preview.json");

/// The name Reviewer is saved under in the sample.
const REVIEWER: &str = "persona-reviewer";

/// Reviewer's instructions as the service renders them with Answer length Brief
/// (and, with the sentence after them, Detailed): paragraphs whose lines the
/// box wraps.
const BRIEF: &str = "Review the proposed changes against the project guidelines. \
     Read the files you need. Do not edit them.\n\
     \n\
     Start with the most important finding. For each finding, name the file, \
     describe the effect and suggest a test.\n\
     If you find no issues, say so.";
const EXAMPLE: &str = "Include an example for each finding.";
/// The sentence that depends on web search being available.
const WEB_SEARCH: &str = "Check version numbers with web search.";

/// A recorded preview reply standing in for the service's answer for
/// Reviewer with `own` options: `instructions`, or the problems `errors`.
pub(super) fn stand_in(own: &[OptionDef], instructions: Option<&str>, errors: Value) -> Vec<u8> {
    let recordings: Value = serde_json::from_str(NAMED).expect("the pinned samples");
    let mut result = recordings["samples"]["selected-option"]["reply"]["result"].clone();
    result["vocabulary"] = recordings["vocabularies"]["head"].clone();
    // A private persona is named `local:persona-<its name>`.
    let origin = format!("local:persona-{REVIEWER}");
    result["options"] = own
        .iter()
        .map(|option| {
            json!({
                "declared_by": origin, "default": option.default, "default_from": origin,
                "id": option.id, "local": true, "title": option.title, "values": option.values,
            })
        })
        .collect();
    let ids: Vec<&str> = own.iter().map(|option| option.id.as_str()).collect();
    match instructions {
        Some(instructions) => {
            result["instructions"] = json!(instructions);
            result["referenced"] = json!(ids);
            result["unreferenced"] = json!([]);
            result["errors"] = json!([]);
        }
        None => {
            result["instructions"] = Value::Null;
            result["referenced"] = Value::Null;
            result["unreferenced"] = Value::Null;
            result["errors"] = errors;
        }
    }
    serde_json::to_vec(&json!({ "result": result })).expect("a reply encodes")
}

/// The editor on top of the first window, for a scene.
fn scene_editor(s: &mut App) -> Option<&mut Editor> {
    match s.windows.get_mut(s.windows.first_id()).dialog.as_mut() {
        Some(Dialog::PersonaEditor(opened)) => Some(&mut **opened),
        _ => None,
    }
}

/// Reviewer as the sample fills it in, with what the editor holds of its lists,
/// options and instructions: an edit's other parts aren't read in a scene.
fn scene_draft(editor: &Editor) -> Option<FlatDraft> {
    Some(FlatDraft {
        capabilities: editor.lists.capabilities()?.to_vec(),
        extends: None,
        flows: editor.lists.flows()?.to_vec(),
        options: editor.options.own()?.to_vec(),
        prompt: editor.instructions.rules.text()?.to_owned(),
        skills: editor.lists.skills()?.to_vec(),
        slug: Slug::parse(REVIEWER)?,
        summary: "Checks changes against project guidelines.".into(),
        title: "Reviewer".into(),
    })
}

/// Opens the preview over the editor on top of the first window, comparing
/// the first thing Compare offers that is `wanted`, and lands `answers`
/// (left, then right) as the service's.
fn preview_over(
    s: &mut App,
    wanted: impl Fn(&Subject) -> bool,
    answers: impl Fn(&[OptionDef]) -> [Vec<u8>; 2],
) {
    let window = s.windows.first_id();
    let Some(editor) = scene_editor(s) else {
        return;
    };
    let token = editor.token();
    let own = own(&editor.options).to_vec();
    let draft = scene_draft(editor);
    let mut opened = Opened::new(token, preview_title("Reviewer"));
    let setup = Setup::from_sample(scene_sample());
    opened.pair = subjects(&own, None, &setup.sample)
        .into_iter()
        .filter(|subject| wanted(subject))
        .find_map(|subject| Pair::first(subject, &own));
    let serial = opened.serial;
    opened.setup = Some(setup.clone());
    let dimension = opened.pair.as_ref().map(Pair::dimension);
    s.cover_with_reader(window, Dialog::PersonaPreview(Box::new(opened)), None);
    let (Some(draft), Some(dimension)) = (draft, dimension) else {
        return;
    };
    let Some(editor) = held_mut(s, window, token) else {
        return;
    };
    let Ok(asked) = inputs(draft, None, Some(&setup)) else {
        return;
    };
    editor.opening.set_preview(Some(asked));
    let Ok(tickets) = editor.opening.issue_comparison(dimension) else {
        return;
    };
    let [left, right] = answers(&own);
    for (ticket, answer) in [(tickets.left, left), (tickets.right, right)] {
        editor.opening.preview_landed(&ticket, Ok(&answer));
    }
    answered(s, window, token, serial);
}

/// The preview comparing Answer length's Brief and Detailed over Reviewer's
/// instructions with the last sentence in a condition.
pub(crate) fn preview_scene(s: &mut App) {
    persona_instructions::inserted_scene(s);
    preview_over(
        s,
        |subject| matches!(subject, Subject::Option { id, .. } if id == "length"),
        |own| {
            [
                stand_in(own, Some(BRIEF), Value::Null),
                stand_in(own, Some(&format!("{BRIEF}\n\n{EXAMPLE}")), Value::Null),
            ]
        },
    );
}

/// The preview comparing web search unavailable and available, over
/// instructions that check version numbers with it when it is there.
pub(crate) fn tool_preview_scene(s: &mut App) {
    persona_instructions::inserted_scene(s);
    if let Some(editor) = scene_editor(s) {
        let instructions = &mut editor.instructions;
        let text = format!(
            "{}\n\n{{% if tools.web_search %}}\n{WEB_SEARCH}\n{{% endif %}}",
            instructions.rules.text().unwrap_or_default()
        );
        instructions.type_for_scene(&text, 0..0);
    }
    preview_over(
        s,
        |subject| matches!(subject, Subject::Tool { key } if key == "web_search"),
        |own| {
            [
                stand_in(own, Some(BRIEF), Value::Null),
                stand_in(own, Some(&format!("{BRIEF}\n\n{WEB_SEARCH}")), Value::Null),
            ]
        },
    );
}

/// Preview settings open on the sample setup, over the editor showing the
/// condition.
pub(crate) fn context_scene(s: &mut App) {
    preview_scene(s);
    let window = s.windows.first_id();
    if let Some(Dialog::PersonaPreview(opened)) = s.windows.get_mut(window).dialog.as_mut() {
        opened.view = View::Settings(Box::new(opened.setup.clone().expect("the scene's sample")));
    }
}

/// Check the instructions over the editor whose condition misspells the option:
/// the service's problem points at line 7.
pub(crate) fn template_error_scene(s: &mut App) {
    persona_instructions::inserted_scene(s);
    if let Some(editor) = scene_editor(s) {
        let instructions = &mut editor.instructions;
        let text = instructions
            .rules
            .text()
            .unwrap_or_default()
            .replace("options.length", "options.lenght");
        instructions.type_for_scene(&text, 0..0);
    }
    let errors = json!([{
        "code": "persona_undeclared_option", "column": 7, "kind": "undeclared_option",
        "line": 7, "message": "The prompt uses option `lenght`, which the persona doesn’t declare.",
    }]);
    preview_over(
        s,
        |subject| matches!(subject, Subject::Option { id, .. } if id == "length"),
        |own| {
            [
                stand_in(own, None, errors.clone()),
                stand_in(own, None, errors.clone()),
            ]
        },
    );
}
