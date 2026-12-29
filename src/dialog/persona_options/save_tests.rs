//! Changing a persona's options and saving them, the whole way in a window
//! over a service that answers as Agent Coordination does: for one of the
//! person's own personas, a new one built on Fonso base, and a copy. The
//! service alone says whether an option is the base's.

use std::cell::RefCell;
use std::rc::Rc;

use alfonso_core::gate::Gate;
use alfonso_core::panes::persona_authoring::{ComputerId, OpeningToken};
use alfonso_core::panes::persona_editor::draft::{Field, alfonso_base};
use alfonso_core::panes::persona_editor::{Entry, FONSO_BASE_PACKAGE, Origin, Start, Tab};
use alfonso_core::wire::Op;
use alfonso_core::wire::persona_authoring::private::ForkedFrom;
use alfonso_core::wire::persona_authoring::{ExactVersion, PackageName};
use alfonso_core::wire::projects::kinds::{self, Answer};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::{add_key, edit_key, key};
use crate::dialog::Dialog;
use crate::dialog::details::tests::press;
use crate::dialog::persona_editor::{ACTION_KEY, Opened as Editor, held_mut, pick_tab};
use crate::panes::catalog::persona_scenes::{CODE, reviewer};
use crate::panes::catalog::personas::HERE;
use crate::screen_tests::buttons::scene;
use crate::screen_tests::settle;
use crate::state::{App, WindowId};

const SIZE: (f32, f32) = (1280., 800.);
/// The digest the stand-in service gives what it saves.
const NEWER: &str = "b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2";

/// The saves the stand-in service was given, by their parameters.
type Saves = Rc<RefCell<Vec<Value>>>;

/// The one option each persona starts with.
fn length() -> Value {
    json!({
        "default": "brief", "id": "length", "title": "Length",
        "values": [
            {"id": "brief", "title": "Brief"},
            {"id": "detailed", "title": "Detailed"},
            {"id": "full", "title": "Full"},
        ],
    })
}

/// What [`work_on_options`] makes of it: another title, another default and
/// one choice fewer, and a second option.
fn changed_options() -> Value {
    json!([
        {
            "default": "detailed", "id": "length", "title": "Length of replies",
            "values": [
                {"id": "brief", "title": "Brief"},
                {"id": "detailed", "title": "Detailed"},
            ],
        },
        {
            "default": "calm", "id": "tone", "title": "Tone",
            "values": [
                {"id": "calm", "title": "Calm"},
                {"id": "warm", "title": "Warm"},
            ],
        },
    ])
}

fn reviewer_list() -> Value {
    let name = "local:persona-reviewer";
    let digest = reviewer().digest.as_str().to_owned();
    json!({"result": {"personas": [{
        "created_at_ms": 0, "updated_at_ms": 0, "description": "Checks changes.",
        "digest": digest, "id": name, "name": name, "latest": true,
        "lineage": "<lineage>", "extends": null, "forked_from": null,
        "selectable": true, "selector": {"package": name, "version": digest},
        "slot": format!("{name}@{digest}"), "source": {"digest": digest, "kind": "local"},
        "title": "Reviewer", "version": 1, "used_by": {"agents": [], "slots": []},
    }]}})
}

/// Reviewer, built on Fonso base, as `persona.read` gives it.
fn reviewer_read() -> Value {
    json!({"result": {
        "body": {
            "capabilities": [], "extends": FONSO_BASE_PACKAGE, "flows": [],
            "options": [length()], "prompt": "prompt.md", "skills": [],
        },
        "created_at_ms": 0, "digest": reviewer().digest.as_str(), "edited_from": null,
        "extends": FONSO_BASE_PACKAGE, "forked_from": null, "latest": true,
        "lineage": "<lineage>", "message_tool_snapshot": {}, "name": "local:persona-reviewer",
        "prompt": "Check it.", "requires": {"packages": {FONSO_BASE_PACKAGE: "2.0.0"}},
        "summary": "Checks changes.", "title": "Reviewer", "updated_at_ms": 0, "version": 1,
    }})
}

/// Code 2.0.0 as `persona.read` gives a Catalog persona.
fn code_read() -> Value {
    json!({"result": {
        "body": {
            "capabilities": [], "flows": [], "options": [length()], "prompt": "PROMPT.md",
            "skills": [],
        },
        "extends": null, "message_tool_snapshot": {}, "name": CODE,
        "prompt": "Work with the files.", "requires": {"packages": {}},
        "summary": "Works with files.", "title": "Code", "version": "2.0.0",
    }})
}

/// Fonso base and Code as the Catalog lists them, both installed here at
/// 2.0.0. A copy is only made of an installed version.
fn catalog_installed(s: &mut App) {
    let personas = [(FONSO_BASE_PACKAGE, "Fonso base"), (CODE, "Code")];
    let record = json!({"result": {"packages": personas.map(|(name, _)| json!({
        "kind": "persona", "name": name, "version": "2.0.0",
        "publisher": {"scope": "@cortexkit", "first_party": true},
        "used_by": {"agents": [], "projects": []},
    }))}});
    let held = &mut *s.data.cloud_catalog;
    let packages = held.packages.get_or_insert_with(Vec::new);
    packages.retain(|package| personas.iter().all(|(name, _)| package.name != *name));
    packages.extend(personas.map(|(name, title)| {
        serde_json::from_value(json!({
            "name": name, "title": title, "kind": "persona", "latest_version": "2.0.0",
            "first_party": true, "published_at": "2026-12-10T09:00:00Z",
            "summary": "What a Fonso starts from.",
        }))
        .unwrap()
    }));
    held.installed = Some(Answer::Read(
        kinds::installed_reply(&serde_json::to_vec(&record).unwrap()).unwrap(),
    ));
}

/// Opens the editor on `start` over the stand-in service, which makes every
/// save, or answers it with `refusal`.
fn opened(start: Start, refusal: Option<ErrorBody>) -> (Runtime<App>, Saves) {
    let mut rt = scene("persona-editor-update", SIZE);
    let saves: Saves = Rc::default();
    let record = saves.clone();
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        catalog_installed(s);
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            let reply = match op {
                Op::CorePersonaList => reviewer_list(),
                Op::CorePersonaRead if params.get("digest").is_some() => reviewer_read(),
                Op::CorePersonaRead => code_read(),
                Op::CorePersonaSave => {
                    let name = params["slug"].as_str().unwrap_or("reviewer").to_owned();
                    let version = if params.get("slug").is_some() { 1 } else { 2 };
                    record.borrow_mut().push(params);
                    if let Some(refusal) = &refusal {
                        return Err(CallError::Module(refusal.clone()));
                    }
                    json!({"result": {
                        "digest": NEWER, "name": format!("local:persona-{name}"),
                        "version": version,
                    }})
                }
                _ => return Err(CallError::OutcomeUnknown("no answer came".into())),
            };
            Ok(serde_json::to_vec(&reply).unwrap())
        }));
        let entry = Entry {
            start,
            computer: ComputerId::new(HERE),
            generation: s.data.persona_list.generation,
            origin: Origin::Catalog,
        };
        let window = s.windows.first_id();
        crate::dialog::persona_editor::open(s, window, entry, Some("Studio".into()), String::new());
    });
    let _ = crate::gate::take_authorized();
    settle(&mut rt, 6);
    let (window, token) = (window(&rt), token(&rt));
    rt.update(move |s, _| {
        pick_tab(s, window, token, Tab::Advanced);
        held_mut(s, window, token).unwrap().open_options();
    });
    settle(&mut rt, 4);
    (rt, saves)
}

fn window(rt: &Runtime<App>) -> WindowId {
    rt.state.windows.first_id()
}

/// The editor, on top or under a step.
fn editor(rt: &Runtime<App>) -> Option<&Editor> {
    let window = rt.state.windows.first();
    window
        .dialog
        .iter()
        .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .find_map(|dialog| match dialog {
            Dialog::PersonaEditor(opened) => Some(&**opened),
            _ => None,
        })
}

fn token(rt: &Runtime<App>) -> OpeningToken {
    editor(rt).expect("the editor is open").token()
}

fn hit(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

/// Types `words` at the end of the option dialog's field `field`.
fn type_in(rt: &mut Runtime<App>, field: &str, words: &str) {
    let control = key(token(rt), field);
    rt.update(move |_, tx| crate::ui::focus(tx, control));
    settle(rt, 2);
    hit(rt, Key::End);
    hit(rt, Key::Text(words.into()));
}

/// Adds the option `id` with `choices` through Add option….
fn add_option(rt: &mut Runtime<App>, title: &str, id: &str, choices: &[(&str, &str)]) {
    let token = token(rt);
    press(rt, &add_key(token));
    type_in(rt, "title", title);
    type_in(rt, "id", id);
    for (serial, (title, id)) in choices.iter().enumerate() {
        if serial >= 2 {
            press(rt, &key(token, "add-choice"));
        }
        type_in(rt, &format!("choice-{serial}-title"), title);
        type_in(rt, &format!("choice-{serial}-id"), id);
    }
    press(rt, &key(token, "submit"));
}

/// Renames the option `length`, removes its last choice, makes the second
/// the default, and adds the option `tone`, all through the option dialog.
fn work_on_options(rt: &mut Runtime<App>) {
    let token = token(rt);
    press(rt, &edit_key(token, "length"));
    type_in(rt, "title", " of replies");
    press(rt, &key(token, "choice-2-remove"));
    let default = key(token, "default");
    rt.update(move |_, tx| crate::ui::focus(tx, default));
    settle(rt, 2);
    hit(rt, Key::Text(" ".into()));
    hit(rt, Key::Down);
    hit(rt, Key::Enter);
    press(rt, &key(token, "submit"));
    add_option(rt, "Tone", "tone", &[("Calm", "calm"), ("Warm", "warm")]);
    let own = editor(rt).unwrap().options.own().unwrap();
    assert_eq!(serde_json::to_value(own).unwrap(), changed_options());
}

fn name_it(rt: &mut Runtime<App>) {
    let (window, token) = (window(rt), token(rt));
    rt.update(move |s, _| {
        let editor = held_mut(s, window, token).unwrap();
        assert!(editor.draft.set_text(Field::Title, "My code"));
    });
    settle(rt, 3);
}

/// The one save that went out.
fn only(saves: &Saves) -> Value {
    let saves = saves.borrow();
    assert_eq!(saves.len(), 1, "one save");
    saves[0].clone()
}

fn edit_reviewer() -> Start {
    Start::Edit {
        slot: reviewer(),
        title: "Reviewer".into(),
    }
}

/// Opens the review of the edit and presses Save new version.
fn save_new_version(rt: &mut Runtime<App>) {
    press(rt, ACTION_KEY);
    settle(rt, 4);
    let Some(Dialog::PersonaSave(step)) = rt.state.windows.first().dialog.as_ref() else {
        panic!("the review is open");
    };
    let save = crate::dialog::persona_save::key(step.serial(), "save");
    press(rt, &save);
    settle(rt, 6);
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.text.as_deref() == Some(words) && !element.exiting)
}

#[test]
fn a_changed_option_of_an_own_persona_is_saved() {
    let (mut rt, saves) = opened(edit_reviewer(), None);
    work_on_options(&mut rt);
    save_new_version(&mut rt);
    let save = only(&saves);
    assert_eq!(save["digest"], reviewer().digest.as_str());
    assert_eq!(save["body"]["options"], changed_options());
    assert!(editor(&rt).is_none(), "the new version was made");
}

#[test]
fn the_options_of_a_new_persona_on_a_base_are_saved() {
    let (mut rt, saves) = opened(Start::New, None);
    let (window, token) = (window(&rt), token(&rt));
    rt.update(move |s, _| {
        let editor = held_mut(s, window, token).unwrap();
        editor.draft.set_builds_on(Some(alfonso_base()));
        assert!(editor.draft.set_text(Field::Summary, "Mine."));
        assert!(editor.instructions.rules.set_text("Work carefully."));
    });
    name_it(&mut rt);
    add_option(
        &mut rt,
        "Length",
        "length",
        &[
            ("Brief", "brief"),
            ("Detailed", "detailed"),
            ("Full", "full"),
        ],
    );
    work_on_options(&mut rt);
    press(&mut rt, ACTION_KEY);
    settle(&mut rt, 6);
    let save = only(&saves);
    assert_eq!(save["extends"], FONSO_BASE_PACKAGE);
    assert_eq!(save["options"], changed_options());
    assert!(editor(&rt).is_none(), "the persona was made");
}

#[test]
fn a_changed_option_of_a_copy_is_saved() {
    let start = Start::ForkCatalog {
        release: ForkedFrom {
            name: PackageName::parse(CODE).unwrap(),
            version: ExactVersion::parse("2.0.0").unwrap(),
        },
        title: "Code".into(),
    };
    let (mut rt, saves) = opened(start, None);
    name_it(&mut rt);
    work_on_options(&mut rt);
    press(&mut rt, ACTION_KEY);
    settle(&mut rt, 6);
    let save = only(&saves);
    assert_eq!(save["from"], json!({"name": CODE, "version": "2.0.0"}));
    assert_eq!(save["body"]["options"], changed_options());
    assert!(editor(&rt).is_none(), "the copy was made");
}

/// The service knows whose option it is. Its refusal names the option, and
/// the editor under it keeps every change.
#[test]
fn a_refused_option_is_named_and_the_changes_stay() {
    let mut refusal = ErrorBody::new("persona_option_changed", "changed");
    refusal.detail = Some(json!({"option": "length"}));
    let (mut rt, saves) = opened(edit_reviewer(), Some(refusal));
    work_on_options(&mut rt);
    save_new_version(&mut rt);
    only(&saves);
    assert!(shows(
        &rt,
        "The option \u{201c}length\u{201d} differs from the one Reviewer builds on."
    ));
    let own = editor(&rt).unwrap().options.own().unwrap();
    assert_eq!(serde_json::to_value(own).unwrap(), changed_options());
}
