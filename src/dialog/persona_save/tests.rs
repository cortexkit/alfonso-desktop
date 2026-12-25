//! The save and deletion steps in a window: what each state shows, that each
//! write goes out once through the gate with exactly the operation core names,
//! that a lost answer gets one read and then only Check again, which reads, the
//! keyboard reaching every control, and presses and answers that reach a step
//! or an editor replaced since.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use alfonso_core::gate::Gate;
use alfonso_core::panes::persona_authoring::{ComputerId, OpeningToken};
use alfonso_core::panes::persona_editor::save::{
    ADDED_TO_INSTRUCTIONS, CHECK_AGAIN, DELETE_VERSION, SAVE_NEW_VERSION, TOOLS_CHANGED,
};
use alfonso_core::wire::Op;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{Opened, View, key};
use crate::dialog::Dialog;
use crate::dialog::details::tests::press;
use crate::panes::catalog::persona_scenes::{CODE, reviewer};
use crate::panes::catalog::personas::HERE;
use crate::screen_tests::buttons::scene;
use crate::screen_tests::settle;
use crate::state::{App, WindowId};

mod connection_ownership;
mod first_to_last;
mod renewals;

const SIZE: (f32, f32) = (1280., 800.);
/// The digest the stand-in service gives Reviewer's new version.
const NEWER: &str = "b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2";

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.text.as_deref() == Some(words) && !element.exiting)
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.focused && !element.exiting)
        .and_then(|element| element.key)
}

fn hit(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

fn window(rt: &Runtime<App>) -> WindowId {
    rt.state.windows.first_id()
}

fn step(rt: &Runtime<App>) -> Option<&Opened> {
    match rt.state.windows.first().dialog.as_ref() {
        Some(Dialog::PersonaSave(opened)) => Some(opened),
        _ => None,
    }
}

fn serial(rt: &Runtime<App>) -> u64 {
    step(rt).expect("a step is open").serial()
}

fn editor_open(rt: &Runtime<App>) -> bool {
    let window = rt.state.windows.first();
    window
        .dialog
        .iter()
        .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .any(|dialog| matches!(dialog, Dialog::PersonaEditor(_)))
}

fn editor_token(rt: &Runtime<App>) -> OpeningToken {
    let window = rt.state.windows.first();
    window
        .dialog
        .iter()
        .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .find_map(|dialog| match dialog {
            Dialog::PersonaEditor(opened) => Some(opened.token()),
            _ => None,
        })
        .expect("the editor is open")
}

/// The calls the stand-in service was given, by operation, in order.
type Sent = Rc<RefCell<Vec<(Op, Value)>>>;

/// The stand-in service's answers, in the order they are asked for; once
/// they run out, every call is answered as lost.
type Answers = Rc<RefCell<VecDeque<Result<Value, CallError>>>>;

fn lost() -> CallError {
    CallError::OutcomeUnknown("no answer came".into())
}

/// Stands a recording service in for this computer's connection, and lets
/// presses through the gate.
fn serving(rt: &mut Runtime<App>, answers: Vec<Result<Value, CallError>>) -> Sent {
    let sent: Sent = Rc::default();
    let answers: Answers = Rc::new(RefCell::new(answers.into()));
    let record = sent.clone();
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            // The editor's own read of what its lists name and offer is
            // answered apart, unrecorded and taking none of the queued
            // answers: these tests are about saves and deletions.
            if op == Op::CoreAgentConfiguration {
                return Err(lost());
            }
            record.borrow_mut().push((op, params.clone()));
            match answers.borrow_mut().pop_front() {
                Some(Ok(reply)) => Ok(serde_json::to_vec(&reply).unwrap()),
                Some(Err(error)) => Err(error),
                None => Err(lost()),
            }
        }));
    });
    let _ = crate::gate::take_authorized();
    sent
}

fn ops(sent: &Sent) -> Vec<Op> {
    sent.borrow().iter().map(|(op, _)| *op).collect()
}

/// This computer's list as the stand-in service gives it: Reviewer's
/// version 1, used by Mira and quick-session slot 0, and, when `newer`,
/// its version 2 as the latest.
fn list(newer: bool) -> Value {
    let row = |digest: &str, version: u64, latest: bool| {
        let name = "local:persona-reviewer";
        json!({
            "created_at_ms": 0, "updated_at_ms": 0,
            "description": "Checks changes against project guidelines.",
            "digest": digest, "id": name, "name": name, "latest": latest,
            "lineage": "<lineage>", "extends": null,
            "forked_from": {"name": CODE, "version": "2.0.0"},
            "selectable": true, "selector": {"package": name, "version": digest},
            "slot": format!("{name}@{digest}"), "source": {"digest": digest, "kind": "local"},
            "title": "Reviewer", "version": version,
            "used_by": {
                "agents": [{"agent_id": "mira", "name": "Mira", "version": 1}],
                "slots": [{"slot": 0, "version": 1}],
            },
        })
    };
    let first = reviewer().digest.as_str().to_owned();
    let mut rows = vec![row(&first, 1, !newer)];
    if newer {
        rows.push(row(NEWER, 2, true));
    }
    json!({"result": {"personas": rows}})
}

fn receipt() -> Value {
    json!({"result": {"digest": NEWER, "name": "local:persona-reviewer", "version": 2}})
}

fn done(write_reply: &Value) -> Value {
    json!({"result": {"state": "done", "reply": write_reply["result"]}})
}

fn in_use() -> CallError {
    CallError::Module(
        serde_json::from_value(json!({
            "code": "persona_in_use", "message": "in use",
            "detail": {"agents": ["mira"], "slots": [0]},
        }))
        .unwrap(),
    )
}

fn here_free(rt: &Runtime<App>) -> bool {
    crate::shown::Shown::peek(&rt.state.data.persona_list)
        .owner
        .is_free(&ComputerId::new(HERE))
}

/// Exercise the handoff itself: the review has released a write, but the
/// connection cannot even start a task. This is not a lost service reply.
#[test]
fn a_save_that_could_not_start_leaves_the_draft_and_no_unresolved_write() {
    use super::{Asked, Stage, dialog_mut, source};
    use crate::dialog::persona_editor::held_mut;
    use crate::source::persona_list::with_owner;

    let mut rt = scene("persona-editor-changes", SIZE);
    let (window, serial, token) = (window(&rt), serial(&rt), editor_token(&rt));
    rt.update(move |s, _| {
        assert!(s.live.is_none() && s.data.agent_dialogs.calls.is_none());
        let View::Review {
            reservation: Some(reservation),
            ..
        } = &dialog_mut(s, window, serial).unwrap().view
        else {
            panic!("the review must hold the edit")
        };
        let reservation = reservation.clone();
        let dispatch = with_owner(s, |s, owner| {
            held_mut(s, window, token)
                .unwrap()
                .opening
                .release(owner, &reservation)
                .unwrap()
        });
        assert_eq!(dispatch.write().op(), Op::CorePersonaSave);
        assert!(
            !s.data
                .persona_list
                .owner
                .is_free(dispatch.ticket().computer())
        );
        dialog_mut(s, window, serial).unwrap().view = View::Write {
            asked: Asked::NewVersion,
            persona: "Reviewer".into(),
            stage: Stage::Sent(dispatch.ticket().clone()),
            earlier: false,
        };
        source::send_write(s, window, serial, dispatch);
    });
    settle(&mut rt, 3);
    assert!(
        matches!(
            step(&rt).map(|opened| &opened.view),
            Some(View::Write {
                stage: Stage::NotSent,
                ..
            })
        ),
        "no task started, so the review must say the save was not sent"
    );
    assert!(here_free(&rt));
    assert_eq!(editor_token(&rt), token);
    assert!(shows(
        &rt,
        "The save didn\u{2019}t reach Studio. Nothing changed."
    ));
    assert!(!shows(&rt, CHECK_AGAIN));
}

// --- Sample states ---

#[test]
fn the_review_shows_what_changed_and_who_takes_the_new_version_and_sends_nothing() {
    let rt = scene("persona-editor-changes", SIZE);
    for words in [
        "Save a new version of Reviewer?",
        "Reviewer  \u{b7}  Private on Studio",
        ADDED_TO_INSTRUCTIONS,
        "\u{201c}Suggest a test for each finding.\u{201d}",
        TOOLS_CHANGED,
        "Added Ask questions as optional. No tools were removed.",
        SAVE_NEW_VERSION,
        "Cancel",
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    assert!(shows(
        &rt,
        "Mira will use this version with the next plan. New sessions that use Reviewer will \
         start with it. Open sessions keep their version."
    ));
    assert!(matches!(
        step(&rt).map(|opened| &opened.view),
        Some(View::Review {
            reservation: Some(_),
            ..
        })
    ));
    assert!(here_free(&rt), "a review sends nothing");
}

#[test]
fn the_delete_confirmation_names_the_computer_and_what_it_leaves() {
    let rt = scene("persona-editor-delete", SIZE);
    for words in [
        "Delete version 1 of Reviewer?",
        "Reviewer  \u{b7}  Private on Studio",
        "This is the last private version on Studio. The original persona (Code) and published versions in Catalog won’t change.",
        DELETE_VERSION,
        "Cancel",
    ] {
        assert!(shows(&rt, words), "{words}");
    }
}

#[test]
fn a_copy_in_use_names_what_still_uses_it() {
    let rt = scene("persona-editor-used", SIZE);
    for words in [
        "Reviewer is in use",
        "Mira and a quick-session slot still use Reviewer.",
        "Change Mira\u{2019}s persona and replace Reviewer in the session list before deleting \
         this private copy.",
        "Close",
    ] {
        assert!(shows(&rt, words), "{words}");
    }
}

// --- Saving a new version -------------------------------------------------------------

#[test]
fn save_new_version_sends_one_save_through_the_gate_and_closes_on_its_receipt() {
    let mut rt = scene("persona-editor-changes", SIZE);
    let sent = serving(&mut rt, vec![Ok(receipt())]);
    let serial = serial(&rt);
    press(&mut rt, &key(serial, "save"));
    assert_eq!(ops(&sent), [Op::CorePersonaSave]);
    let params = sent.borrow()[0].1.clone();
    assert_eq!(params["digest"], reviewer().digest.as_str());
    assert!(
        params["prompt"]
            .as_str()
            .unwrap()
            .ends_with("Suggest a test for each finding.")
    );
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(passed[0].kind, "persona.save");
    assert_eq!(passed[0].choice, "new version");
    settle(&mut rt, 4);
    assert!(step(&rt).is_none(), "the step closes");
    assert!(!editor_open(&rt), "and the editor with it");
    assert!(here_free(&rt));
    assert_eq!(ops(&sent), [Op::CorePersonaSave], "nothing more went out");
}

#[test]
fn a_lost_save_gets_one_read_and_then_check_again_only_reads() {
    let mut rt = scene("persona-editor-changes", SIZE);
    let sent = serving(
        &mut rt,
        vec![
            Err(lost()),
            Ok(json!({"result": {"state": "not_recorded"}})),
            Ok(done(&receipt())),
        ],
    );
    let serial = serial(&rt);
    press(&mut rt, &key(serial, "save"));
    settle(&mut rt, 4);
    assert_eq!(
        ops(&sent),
        [Op::CorePersonaSave, Op::CorePersonaRequestStatus]
    );
    assert!(shows(&rt, CHECK_AGAIN));
    assert!(!here_free(&rt), "the write still holds the computer");
    settle(&mut rt, 6);
    assert_eq!(sent.borrow().len(), 2, "nothing goes out by itself");

    // The original save committed after the first lookup.
    press(&mut rt, &key(serial, "check-again"));
    settle(&mut rt, 4);
    assert_eq!(
        ops(&sent),
        [
            Op::CorePersonaSave,
            Op::CorePersonaRequestStatus,
            Op::CorePersonaRequestStatus
        ],
        "Check again only reads"
    );
    let calls = sent.borrow();
    assert!(calls[0].1["request_key"].is_string());
    assert_eq!(
        calls[1].1,
        json!({"operation": "persona.save", "params": calls[0].1})
    );
    assert_eq!(calls[2], calls[1]);
    assert!(
        step(&rt).is_none(),
        "the lookup found the original save's receipt"
    );
    assert!(!editor_open(&rt));
    assert!(here_free(&rt));
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

#[test]
fn another_clients_matching_list_row_does_not_close_the_editor() {
    let mut rt = scene("persona-editor-changes", SIZE);
    let sent = serving(&mut rt, vec![Err(lost()), Ok(list(true))]);
    let serial = serial(&rt);
    press(&mut rt, &key(serial, "save"));
    settle(&mut rt, 6);
    assert!(editor_open(&rt) && shows(&rt, CHECK_AGAIN));
    assert!(!here_free(&rt));
    assert_eq!(
        ops(&sent),
        [Op::CorePersonaSave, Op::CorePersonaRequestStatus]
    );
}

#[test]
fn the_keyboard_reaches_save_new_version_and_return_sends_it() {
    let mut rt = scene("persona-editor-changes", SIZE);
    let sent = serving(&mut rt, vec![Ok(receipt())]);
    let target = key(serial(&rt), "save");
    for _ in 0..12 {
        if focused(&rt).as_deref() == Some(target.as_str()) {
            break;
        }
        hit(&mut rt, Key::Tab);
    }
    assert_eq!(focused(&rt).as_deref(), Some(target.as_str()));
    hit(&mut rt, Key::Enter);
    assert_eq!(ops(&sent), [Op::CorePersonaSave]);
}

#[test]
fn a_look_only_window_sends_no_save() {
    let mut rt = scene("persona-editor-changes", SIZE);
    let sent = serving(&mut rt, vec![Ok(receipt())]);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    let serial = serial(&rt);
    press(&mut rt, &key(serial, "save"));
    assert!(sent.borrow().is_empty());
    assert!(here_free(&rt));
}

// --- Deleting ------------------------------------------------------------------------

fn delete_control(rt: &Runtime<App>) -> String {
    let mut keys = rt
        .elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && !e.disabled
                && e.role == "button"
                && e.label.as_deref() == Some(DELETE_VERSION)
        })
        .filter_map(|e| e.key);
    let key = keys.next().expect("the enabled Delete version button");
    assert!(keys.next().is_none(), "only one Delete version button");
    key
}

/// Keep the version on the card fixed while the remaining versions change.
fn replace_versions(rt: &mut Runtime<App>, previous: Option<bool>) {
    let mut reply = list(true);
    let rows = reply["result"]["personas"].as_array_mut().unwrap();
    rows[0]["version"] = json!(2);
    rows[0]["latest"] = json!(true);
    if let Some(selectable) = previous {
        rows[1]["version"] = json!(1);
        rows[1]["latest"] = json!(false);
        rows[1]["selectable"] = json!(selectable);
    } else {
        rows.pop();
    }
    let list = alfonso_core::wire::persona_authoring::private::list_reply(Ok(&serde_json::to_vec(
        &reply,
    )
    .unwrap()))
    .unwrap();
    let (window, serial) = (window(rt), serial(rt));
    rt.update(move |s, _| {
        crate::source::persona_list::with_owner(s, |s, owner| {
            let opening = super::dialog_mut(s, window, serial)
                .unwrap()
                .own
                .as_deref_mut()
                .unwrap();
            let ticket = opening.issue_list(owner);
            opening.list_landed(&ticket, Ok(list));
        })
    });
    settle(rt, 3);
}

#[test]
fn a_held_delete_cannot_remove_a_version_under_a_changed_confirmation() {
    let mut rt = scene("persona-editor-delete", SIZE);
    let sent = serving(
        &mut rt,
        vec![Ok(json!({"result":{"digest":reviewer().digest.as_str()}}))],
    );
    replace_versions(&mut rt, Some(true));
    let first = delete_control(&rt);
    let [x, y, w, h] = rt
        .elements()
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(&first))
        .unwrap()
        .rect;
    rt.pointer_down(x + w / 2., y + h / 2.);
    replace_versions(&mut rt, Some(false));
    assert!(shows(&rt, "Delete version 2 of Reviewer?"));
    assert!(shows(
        &rt,
        "Version 1 will become current again, but it can’t be selected on Studio right now. The original persona (Code) and published versions in Catalog won’t change."
    ));
    rt.pointer_up(x + w / 2., y + h / 2.);
    settle(&mut rt, 3);
    assert!(ops(&sent).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    let fresh = delete_control(&rt);
    assert_ne!(first, fresh);
    press(&mut rt, &fresh);
    assert_eq!(ops(&sent), [Op::CorePersonaDelete]);
    assert_eq!(sent.borrow()[0].1["digest"], reviewer().digest.as_str());
}

#[test]
fn delete_sends_one_deletion_and_a_refusal_in_use_shows_what_uses_the_copy() {
    let mut rt = scene("persona-editor-delete", SIZE);
    let sent = serving(&mut rt, vec![Err(in_use())]);
    let button = delete_control(&rt);
    press(&mut rt, &button);
    settle(&mut rt, 4);
    // The deletion once, then a fresh read of the list it was refused on.
    assert_eq!(ops(&sent), [Op::CorePersonaDelete, Op::CorePersonaList]);
    assert_eq!(
        sent.borrow()[0].1["digest"],
        json!(reviewer().digest.as_str())
    );
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(passed[0].kind, "persona.delete");
    assert!(shows(&rt, "Reviewer is in use"));
    assert!(shows(
        &rt,
        "Mira and a quick-session slot still use Reviewer."
    ));
    assert!(here_free(&rt));
}

#[test]
fn a_confirmed_deletion_closes_the_confirmation() {
    let mut rt = scene("persona-editor-delete", SIZE);
    let deleted = json!({"result": {"digest": reviewer().digest.as_str()}});
    let sent = serving(&mut rt, vec![Ok(deleted)]);
    let button = delete_control(&rt);
    press(&mut rt, &button);
    settle(&mut rt, 4);
    assert_eq!(ops(&sent), [Op::CorePersonaDelete]);
    assert!(step(&rt).is_none());
}

#[test]
fn a_lost_deletion_checks_the_original_digest_and_key_not_the_list() {
    let mut rt = scene("persona-editor-delete", SIZE);
    let deleted = json!({"result": {"digest": reviewer().digest.as_str()}});
    let sent = serving(
        &mut rt,
        vec![
            Err(lost()),
            Ok(json!({"result": {"personas": []}})),
            Ok(done(&deleted)),
        ],
    );
    let serial = serial(&rt);
    let button = delete_control(&rt);
    press(&mut rt, &button);
    settle(&mut rt, 4);
    assert!(shows(&rt, CHECK_AGAIN) && !here_free(&rt));
    press(&mut rt, &key(serial, "check-again"));
    settle(&mut rt, 4);
    assert_eq!(
        ops(&sent),
        [
            Op::CorePersonaDelete,
            Op::CorePersonaRequestStatus,
            Op::CorePersonaRequestStatus
        ]
    );
    let calls = sent.borrow();
    assert!(calls[0].1["request_key"].is_string());
    assert_eq!(
        calls[1].1,
        json!({"operation": "persona.delete", "params": calls[0].1})
    );
    assert_eq!(calls[2], calls[1]);
    assert!(step(&rt).is_none() && here_free(&rt));
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

// --- Stale presses and answers ----------------------------------------------------------

#[test]
fn a_save_press_on_a_review_drawn_before_it_was_replaced_sends_nothing() {
    let mut rt = scene("persona-editor-changes", SIZE);
    let sent = serving(&mut rt, vec![Ok(receipt())]);
    let (window, stale) = (window(&rt), serial(&rt) + 1000);
    rt.update(move |s, tx| super::save_as_drawn(s, window, stale, tx));
    settle(&mut rt, 2);
    assert!(sent.borrow().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn a_delete_press_on_a_confirmation_drawn_before_it_was_replaced_sends_nothing() {
    let mut rt = scene("persona-editor-delete", SIZE);
    let sent = serving(&mut rt, vec![]);
    let (window, stale) = (window(&rt), serial(&rt) + 1000);
    rt.update(move |s, tx| super::delete_as_drawn(s, window, stale, tx));
    settle(&mut rt, 2);
    assert!(sent.borrow().is_empty());
}

#[test]
fn check_again_on_a_step_drawn_before_it_was_replaced_reads_nothing() {
    let mut rt = scene("persona-editor-changes", SIZE);
    let sent = serving(&mut rt, vec![Err(lost()), Err(lost())]);
    let serial = serial(&rt);
    press(&mut rt, &key(serial, "save"));
    settle(&mut rt, 4);
    let before = sent.borrow().len();
    let window = window(&rt);
    rt.update(move |s, _| super::check_again_as_drawn(s, window, serial + 1000));
    settle(&mut rt, 2);
    assert_eq!(sent.borrow().len(), before);
}

#[test]
fn a_main_press_on_an_editor_drawn_before_it_was_replaced_does_nothing() {
    let mut rt = scene("persona-editor-instructions", SIZE);
    let sent = serving(&mut rt, vec![]);
    let window = window(&rt);
    let stale = OpeningToken(editor_token(&rt).0 + 1000);
    rt.update(move |s, tx| super::main_pressed_as_drawn(s, window, stale, tx));
    settle(&mut rt, 2);
    assert!(step(&rt).is_none());
    assert!(sent.borrow().is_empty());
}

#[test]
fn an_answer_after_its_step_closed_settles_the_write_and_leaves_the_editor_alone() {
    let mut rt = scene("persona-editor-changes", SIZE);
    let sent = serving(&mut rt, vec![Ok(receipt())]);
    let (window, serial) = (window(&rt), serial(&rt));
    // The press sends, and the step closes before the answer is taken.
    rt.update(move |s, tx| {
        super::save_as_drawn(s, window, serial, tx);
        s.close_dialog(window);
    });
    settle(&mut rt, 4);
    // The one save, and then the editor left open reading what it rests on
    // again, since the save made a newer version.
    assert_eq!(
        ops(&sent),
        [
            Op::CorePersonaSave,
            Op::CorePersonaList,
            Op::CorePersonaRead
        ]
    );
    assert!(here_free(&rt), "the keeper of writes heard the answer");
    assert!(step(&rt).is_none());
    assert!(
        editor_open(&rt),
        "an answer for a closed step closes nothing else"
    );
}

/// Draws the changes, used and delete states at each of these sizes into
/// `$PERSONA_PICTURES/<state>-<width>`: the picture as PNG, and as JSON the
/// words and box, in points, of each piece of text, for a script to make
/// design-check's frames from. Then long words in every place a name goes, at
/// the narrowest size, to look at. Run by hand, on a computer with a graphics
/// device.
#[test]
#[ignore = "writes pictures for design-check; requires a headless graphics adapter"]
fn picture_each_save_state() {
    use crate::screen_tests::gpu::Pictures;
    use crate::screen_tests::window_at_scale;

    const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];
    const SCALE: f32 = 2.;
    let dir = std::path::PathBuf::from(
        std::env::var_os("PERSONA_PICTURES").expect("PERSONA_PICTURES names a folder"),
    );
    std::fs::create_dir_all(&dir).unwrap();
    let scene_named = |state: &str| {
        crate::dialog::persona_editor::scenes::SCENES
            .iter()
            .find(|(name, _)| *name == format!("persona-editor-{state}"))
            .map(|(_, scene)| *scene)
            .unwrap()
    };
    let write = |rt: &mut Runtime<App>, pictures: &mut Pictures, name: &str, size: (f32, f32)| {
        let rgba = pictures.capture(rt);
        rune::render::write_png(
            &dir.join(format!("{name}.png")),
            (size.0 * SCALE) as u32,
            (size.1 * SCALE) as u32,
            &rgba,
        )
        .unwrap();
        let words: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|element| !element.exiting)
            .filter_map(|element| {
                let text = element.text.clone()?;
                let [x, y, w, h] = element.visible;
                (w > 0. && h > 0.).then(|| json!({"text": text, "x": x, "y": y, "w": w, "h": h}))
            })
            .collect();
        std::fs::write(
            dir.join(format!("{name}.json")),
            serde_json::to_vec_pretty(&json!({
                "width": size.0, "height": size.1, "scale": SCALE, "words": words,
            }))
            .unwrap(),
        )
        .unwrap();
    };
    for (width, height) in SIZES {
        let mut pictures = Pictures::sized((width * SCALE) as u32, (height * SCALE) as u32);
        for state in ["changes", "used", "delete"] {
            let scene = scene_named(state);
            let mut rt = window_at_scale((width, height), SCALE);
            rt.update(|s, _| scene(s));
            settle(&mut rt, 4);
            write(
                &mut rt,
                &mut pictures,
                &format!("{state}-{width}"),
                (width, height),
            );
            if state == "delete" {
                for (case, prior) in [
                    ("previous", Some(true)),
                    ("unavailable", Some(false)),
                    ("last", None),
                ] {
                    replace_versions(&mut rt, prior);
                    write(
                        &mut rt,
                        &mut pictures,
                        &format!("{case}-{width}"),
                        (width, height),
                    );
                }
            }
        }
    }

    // Long words where a name goes, at the narrowest size: the persona's
    // title, the computer's name and a Fonso's name.
    let (width, height) = SIZES[0];
    let long =
        |what: &str| format!("{what} with a remarkably long name that keeps going past its row");
    let mut pictures = Pictures::sized((width * SCALE) as u32, (height * SCALE) as u32);
    for state in ["changes", "used", "delete"] {
        let mut rt = window_at_scale((width, height), SCALE);
        let (title, computer, fonso) = (long("A persona"), long("A computer"), long("A Fonso"));
        rt.update(move |s, _| {
            scene_named(state)(s);
            if let Some(Dialog::PersonaSave(opened)) = s.windows.first_mut().dialog.as_mut() {
                opened.title = title.clone();
                opened.computer = Some(computer.clone());
                if let View::InUse(in_use) = &mut opened.view {
                    *in_use = alfonso_core::panes::persona_editor::save::in_use(
                        &[Some(fonso.clone())],
                        2,
                        &title,
                    );
                }
            }
        });
        settle(&mut rt, 4);
        write(
            &mut rt,
            &mut pictures,
            &format!("long-{state}-980"),
            (width, height),
        );
    }
}
