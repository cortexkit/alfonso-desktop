//! The preparation in a window: what each state shows, that the publishers are
//! read once on opening and again only by Check again, that Prepare preview
//! sends one `persona.publish_prepare` through the gate with exactly the
//! operation core names, that a lost answer sends nothing by itself and a new
//! press of the same request reuses its key, the keyboard reaching every
//! control, and presses and answers that reach a dialog replaced since.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use alfonso_core::gate::Gate;
use alfonso_core::panes::persona_editor::save::CHECK_AGAIN;
use alfonso_core::panes::persona_publish::prepare::{
    Choice, FAILED_ADVICE, PREPARE_PREVIEW, Stage, UNCHANGED_ADVICE,
};
use alfonso_core::wire::Op;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{Field, Opened, key, source};
use crate::dialog::Dialog;
use crate::dialog::details::tests::press;
use crate::panes::catalog::persona_scenes::{COMPUTER, reviewer};
use crate::screen_tests::buttons::scene;
use crate::screen_tests::settle;
use crate::state::{App, WindowId};

const SIZE: (f32, f32) = (1280., 800.);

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

/// Presses Tab until the control `target` holds the keyboard.
fn tab_to(rt: &mut Runtime<App>, target: &str) {
    for _ in 0..16 {
        if focused(rt).as_deref() == Some(target) {
            return;
        }
        hit(rt, Key::Tab);
    }
    assert_eq!(focused(rt).as_deref(), Some(target));
}

fn window(rt: &Runtime<App>) -> WindowId {
    rt.state.windows.first_id()
}

fn dialog(rt: &Runtime<App>) -> Option<&Opened> {
    match rt.state.windows.first().dialog.as_ref() {
        Some(Dialog::PersonaPublish(opened)) => Some(opened),
        _ => None,
    }
}

fn serial(rt: &Runtime<App>) -> u64 {
    dialog(rt).expect("the dialog is open").serial()
}

fn stage(rt: &Runtime<App>) -> Stage {
    dialog(rt).unwrap().preparation.stage().clone()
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
/// presses through the gate. Returns what was sent and the queue of the
/// answers still to give, to add to.
fn serving(rt: &mut Runtime<App>, answers: Vec<Result<Value, CallError>>) -> (Sent, Answers) {
    let sent: Sent = Rc::default();
    let answers: Answers = Rc::new(RefCell::new(answers.into()));
    let (record, queue) = (sent.clone(), answers.clone());
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            record.borrow_mut().push((op, params.clone()));
            match queue.borrow_mut().pop_front() {
                Some(Ok(reply)) => Ok(serde_json::to_vec(&reply).unwrap()),
                Some(Err(error)) => Err(error),
                None => Err(lost()),
            }
        }));
    });
    let _ = crate::gate::take_authorized();
    (sent, answers)
}

fn ops(sent: &Sent) -> Vec<Op> {
    sent.borrow().iter().map(|(op, _)| *op).collect()
}

/// A later press of Prepare preview on dialog `serial`. Handed to the
/// press handler straight, since a second click at the same place within a
/// moment would be read as a double click, which the gate refuses.
fn press_again(rt: &mut Runtime<App>, serial: u64) {
    let window = window(rt);
    rt.update(move |s, tx| super::prepare_as_drawn(s, window, serial, tx));
    settle(rt, 4);
}

fn scopes(reply: &str) -> Value {
    serde_json::from_str(reply).unwrap()
}

/// The written folder the stand-in service answers a preparation of
/// Reviewer under `@example` at 1.0.0 with its two release notes.
fn prepared() -> Value {
    let mut value: Value = serde_json::from_str(source::SCENE_PREPARED).unwrap();
    value["result"]["preview"]
        .as_object_mut()
        .unwrap()
        .remove("forked_from");
    value
}

fn preview_params(prepared: &Value, scope: &str) -> Value {
    let result = &prepared["result"];
    let preview = &result["preview"];
    json!({
        "release_dir": result["path"],
        "scope": scope,
        "expect": {"files": [
            {"path": "ck.json", "json": preview},
            {"path": "PROMPT.md", "sha256": preview["files"][1]["sha256"]},
            {"path": "CHANGELOG.md", "sha256": preview["files"][0]["sha256"]},
        ]},
    })
}

fn unchanged() -> CallError {
    CallError::Module(
        serde_json::from_value(json!({
            "code": "release_unchanged",
            "message": "Nothing changed since the last release.",
        }))
        .unwrap(),
    )
}

/// Opens the dialog for Reviewer over the Catalog from its card, as
/// Publish… does, with the service answering `answers` in turn.
fn opened(answers: Vec<Result<Value, CallError>>) -> (Runtime<App>, Sent, Answers) {
    let mut rt = scene("persona-editor-private", SIZE);
    let (sent, queue) = serving(&mut rt, answers);
    rt.update(|s, _| {
        let window = s.windows.first_id();
        super::open(
            s,
            window,
            reviewer(),
            "Reviewer".into(),
            Some(COMPUTER.into()),
            "back".into(),
        );
    });
    settle(&mut rt, 4);
    (rt, sent, queue)
}

/// The prepare scene, its form filled in, with the service answering `answers`
/// in turn.
fn prepare_scene(answers: Vec<Result<Value, CallError>>) -> (Runtime<App>, Sent, Answers) {
    let mut rt = scene("persona-editor-prepare", SIZE);
    let (sent, queue) = serving(&mut rt, answers);
    (rt, sent, queue)
}

// --- Sample states ---

#[test]
fn one_verified_publisher_is_shown_not_typed() {
    let rt = scene("persona-editor-prepare", SIZE);
    for words in [
        "Prepare Reviewer for publication",
        "Publisher",
        "@example",
        "Verified on Studio",
        "Package",
        "persona-reviewer",
        "Version",
        "License",
        "Source",
        "What changed?",
        "Prepare preview creates a release folder on Studio. It does not publish anything.",
        "Cancel",
        PREPARE_PREVIEW,
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    assert!(
        rt.elements()
            .iter()
            .all(|element| element.key.as_deref() != Some(&*key(serial(&rt), "publisher"))),
        "one name is shown, not offered in a picker"
    );
}

#[test]
fn several_verified_publishers_are_offered_in_a_picker() {
    let rt = scene("persona-editor-publisher-pick", SIZE);
    assert!(
        rt.state.windows.first().menu.is_some(),
        "the picker is open"
    );
    for words in ["@example", "@example-studio", PREPARE_PREVIEW] {
        assert!(shows(&rt, words), "{words}");
    }
    assert!(!shows(&rt, "Verified on Studio"));
}

#[test]
fn no_publisher_shows_the_setup_note_and_saving_privately_still_works() {
    let rt = scene("persona-editor-publisher-none", SIZE);
    for words in [
        "No publisher is set up on Studio.",
        "Claim a publisher name and set up its signing key on Studio.",
        "You can still save and use Reviewer privately.",
        "Close",
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    assert!(!shows(&rt, CHECK_AGAIN));
    assert!(!shows(&rt, PREPARE_PREVIEW));
}

#[test]
fn a_failed_read_is_told_apart_from_none() {
    let rt = scene("persona-editor-publisher-error", SIZE);
    for words in [
        "Couldn\u{2019}t check publishers on Studio.",
        FAILED_ADVICE,
        "You can still save and use Reviewer privately.",
        "Close",
        CHECK_AGAIN,
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    assert!(!shows(&rt, "No publisher is set up on Studio."));
}

// --- Reading the publishers ------------------------------------------------------------

#[test]
fn opening_reads_the_publishers_once() {
    let (mut rt, sent, _) = opened(vec![Ok(scopes(source::SCENE_ONE))]);
    assert_eq!(ops(&sent), [Op::CatalogPublishableScopes]);
    assert_eq!(sent.borrow()[0].1, json!({}));
    assert!(shows(&rt, "Verified on Studio"));
    settle(&mut rt, 6);
    assert_eq!(sent.borrow().len(), 1, "nothing more goes out by itself");
}

#[test]
fn check_again_after_a_failed_read_only_reads() {
    let (mut rt, sent, _) = opened(vec![Err(lost()), Ok(scopes(source::SCENE_SEVERAL))]);
    assert!(shows(&rt, CHECK_AGAIN));
    settle(&mut rt, 6);
    assert_eq!(ops(&sent), [Op::CatalogPublishableScopes]);
    let at = key(serial(&rt), "check-again");
    press(&mut rt, &at);
    settle(&mut rt, 4);
    assert_eq!(
        ops(&sent),
        [Op::CatalogPublishableScopes, Op::CatalogPublishableScopes],
        "Check again only reads"
    );
    assert!(matches!(
        dialog(&rt).unwrap().preparation.choice(),
        Choice::Several { .. }
    ));
    assert!(
        crate::gate::take_authorized().is_empty(),
        "a read needs no gate"
    );
}

// --- Prepare preview -------------------------------------------------------------------

#[test]
fn prepare_preview_sends_one_preparation_through_the_gate_and_shows_the_manifest() {
    let (mut rt, sent, _) = prepare_scene(vec![Ok(prepared())]);
    let at = key(serial(&rt), "prepare");
    press(&mut rt, &at);
    settle(&mut rt, 4);
    assert_eq!(ops(&sent), [Op::CorePersonaPublishPrepare]);
    let params = sent.borrow()[0].1.clone();
    assert_eq!(params["digest"], reviewer().digest.as_str());
    assert_eq!(params["scope"], "example");
    assert_eq!(params["version"], "1.0.0");
    assert_eq!(params["license"], "MIT");
    assert_eq!(
        params["changes"],
        json!([
            "Checks project guidelines before reviewing a change.",
            "Points to the affected lines in each comment."
        ])
    );
    assert!(
        params.get("name").is_none(),
        "the service names the package"
    );
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(passed[0].kind, "persona.publish_prepare");
    assert!(matches!(stage(&rt), Stage::Prepared(_)));
    for words in [
        "The release folder is ready on Studio.",
        "@example/persona-reviewer",
        "1.0.0",
        "ck.json, CHANGELOG.md (112 bytes), PROMPT.md (20 bytes)",
        "/data/persona-releases/example/persona-reviewer/1.0.0",
        "Nothing is published yet.",
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    settle(&mut rt, 6);
    assert_eq!(sent.borrow().len(), 1, "nothing more went out");
}

#[test]
fn the_manifest_must_match_the_package_and_terms_the_person_prepared() {
    let mut accepted = Vec::new();
    for (field, different) in [
        ("name", "@example/persona-another"),
        ("source", "https://example.org/another"),
        ("license", "Apache-2.0"),
    ] {
        let mut answer = prepared();
        let value = &mut answer["result"]["preview"][field];
        assert_ne!(*value, different);
        *value = json!(different);
        let (mut rt, sent, _) = prepare_scene(vec![Ok(answer), Ok(prepared())]);
        let at = key(serial(&rt), "prepare");
        press(&mut rt, &at);
        settle(&mut rt, 4);
        assert_eq!(ops(&sent), [Op::CorePersonaPublishPrepare]);
        if stage(&rt) != Stage::Unreadable {
            accepted.push(field);
            continue;
        }
        assert!(!shows(&rt, "Review release"));
        assert_eq!(crate::gate::take_authorized().len(), 1);
        let opening = serial(&rt);
        press_again(&mut rt, opening);
        assert_eq!(crate::gate::take_authorized().len(), 1);
        assert!(matches!(stage(&rt), Stage::Prepared(_)));
        assert_eq!(ops(&sent), [Op::CorePersonaPublishPrepare; 2]);
        assert_eq!(sent.borrow()[0].1, sent.borrow()[1].1);
    }
    assert!(
        accepted.is_empty(),
        "mismatched fields accepted: {accepted:?}"
    );
}

#[test]
fn an_empty_version_lets_the_service_pick_it() {
    let (mut rt, sent, _) = prepare_scene(vec![Err(unchanged())]);
    rt.update(|s, _| {
        if let Some(Dialog::PersonaPublish(opened)) = s.windows.first_mut().dialog.as_mut() {
            *opened.fields.get_mut(Field::Version) = rune::TextEdit::new("");
        }
    });
    settle(&mut rt, 2);
    let at = key(serial(&rt), "prepare");
    press(&mut rt, &at);
    assert!(sent.borrow()[0].1.get("version").is_none());
}

#[test]
fn release_unchanged_is_shown_as_nothing_changed_not_as_a_failure() {
    let (mut rt, _, _) = prepare_scene(vec![Err(unchanged())]);
    let at = key(serial(&rt), "prepare");
    press(&mut rt, &at);
    settle(&mut rt, 4);
    assert_eq!(stage(&rt), Stage::Unchanged);
    assert!(shows(
        &rt,
        "Nothing changed in Reviewer since its last release."
    ));
    assert!(shows(&rt, UNCHANGED_ADVICE));
    assert!(
        rt.elements()
            .iter()
            .all(|element| element.role != "alert" || element.exiting),
        "not shown as a failure"
    );
}

#[test]
fn a_lost_answer_sends_nothing_by_itself_and_the_same_press_reuses_its_key() {
    let (mut rt, sent, _) = prepare_scene(vec![Err(lost())]);
    let serial = serial(&rt);
    press(&mut rt, &key(serial, "prepare"));
    settle(&mut rt, 6);
    assert_eq!(stage(&rt), Stage::Unknown);
    assert!(shows(
        &rt,
        "It isn\u{2019}t known whether the release was prepared on Studio. Prepare preview \
         again asks for the same release. Nothing is published."
    ));
    assert_eq!(
        ops(&sent),
        [Op::CorePersonaPublishPrepare],
        "no read, no resend"
    );

    // The same press asks for the same release under the same key.
    let _ = crate::gate::take_authorized();
    press_again(&mut rt, serial);
    let keys: Vec<Value> = sent
        .borrow()
        .iter()
        .map(|(_, params)| params["request_key"].clone())
        .collect();
    assert_eq!(keys.len(), 2);
    assert_eq!(keys[0], keys[1]);
    assert_eq!(
        crate::gate::take_authorized().len(),
        1,
        "a press of its own"
    );
}

#[test]
fn a_changed_press_after_a_lost_answer_takes_a_fresh_key() {
    let (mut rt, sent, _) = prepare_scene(vec![Err(lost())]);
    let serial = serial(&rt);
    press(&mut rt, &key(serial, "prepare"));
    settle(&mut rt, 4);
    rt.update(|s, _| {
        if let Some(Dialog::PersonaPublish(opened)) = s.windows.first_mut().dialog.as_mut() {
            *opened.fields.get_mut(Field::Version) = rune::TextEdit::new("1.0.1");
        }
    });
    settle(&mut rt, 2);
    press_again(&mut rt, serial);
    let sent = sent.borrow();
    assert_eq!(sent.len(), 2);
    assert_ne!(sent[0].1["request_key"], sent[1].1["request_key"]);
    assert_eq!(sent[1].1["version"], "1.0.1");
}

#[test]
fn a_version_that_isn_t_one_says_so_and_sends_nothing() {
    let (mut rt, sent, _) = prepare_scene(vec![]);
    rt.update(|s, _| {
        if let Some(Dialog::PersonaPublish(opened)) = s.windows.first_mut().dialog.as_mut() {
            *opened.fields.get_mut(Field::Version) = rune::TextEdit::new("v1");
        }
    });
    settle(&mut rt, 2);
    let at = key(serial(&rt), "prepare");
    press(&mut rt, &at);
    settle(&mut rt, 2);
    assert!(sent.borrow().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    assert!(shows(
        &rt,
        "Write the version as three numbers, such as 1.0.0, or leave it empty for the next one."
    ));
}

#[test]
fn a_look_only_window_sends_no_preparation() {
    let (mut rt, sent, _) = prepare_scene(vec![Ok(prepared())]);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    let at = key(serial(&rt), "prepare");
    press(&mut rt, &at);
    settle(&mut rt, 2);
    assert!(sent.borrow().is_empty());
    assert_eq!(stage(&rt), Stage::Ready);
}

// --- The keyboard ------------------------------------------------------------------------

#[test]
fn the_keyboard_reaches_every_field_and_return_sends_prepare_preview() {
    let (mut rt, sent, _) = prepare_scene(vec![Ok(prepared())]);
    let serial = serial(&rt);
    for part in [
        "version", "license", "source", "changes", "close", "prepare",
    ] {
        tab_to(&mut rt, &key(serial, part));
    }
    hit(&mut rt, Key::Enter);
    assert_eq!(ops(&sent), [Op::CorePersonaPublishPrepare]);
}

#[test]
fn release_notes_are_required_and_return_adds_a_line_without_preparing() {
    let (mut rt, sent, _) = prepare_scene(vec![]);
    let id = serial(&rt);
    tab_to(&mut rt, &key(id, "changes"));
    hit(&mut rt, Key::Enter);
    assert!(sent.borrow().is_empty());
    let window = window(&rt);
    for (text, words) in [
        ("", "Describe what changed in this version."),
        (
            "Plain.\nhttps://example.test/",
            "Line 2: Use plain text without links, images or tags.",
        ),
    ] {
        rt.update(move |s, _| {
            *super::prepare::field_as_drawn(s, window, id, Field::Changes).unwrap() =
                rune::TextEdit::new(text);
        });
        settle(&mut rt, 3);
        press(&mut rt, &key(id, "prepare"));
        settle(&mut rt, 4);
        assert!(shows(&rt, words));
        assert!(sent.borrow().is_empty());
    }
}

#[test]
fn the_keyboard_opens_the_publisher_picker_and_picks_a_name() {
    let mut rt = scene("persona-editor-publisher-pick", SIZE);
    rt.update(|s, _| *s.windows.first_mut().menu = None);
    settle(&mut rt, 2);
    let serial = serial(&rt);
    tab_to(&mut rt, &key(serial, "publisher"));
    hit(&mut rt, Key::Enter);
    assert!(rt.state.windows.first().menu.is_some(), "Return opens it");
    hit(&mut rt, Key::Down);
    hit(&mut rt, Key::Enter);
    assert_eq!(
        dialog(&rt).unwrap().preparation.publisher().unwrap().scope,
        "@example-studio"
    );
}

#[test]
fn check_again_is_reached_by_the_keyboard_and_escape_closes() {
    let (mut rt, sent, _) = opened(vec![Err(lost()), Err(lost())]);
    let at = key(serial(&rt), "check-again");
    tab_to(&mut rt, &at);
    hit(&mut rt, Key::Enter);
    assert_eq!(ops(&sent).len(), 2);
    hit(&mut rt, Key::Escape);
    assert!(dialog(&rt).is_none());
}

// --- Stale presses and answers ----------------------------------------------------------

#[test]
fn a_prepare_press_on_a_dialog_drawn_before_it_was_replaced_sends_nothing() {
    let (mut rt, sent, _) = prepare_scene(vec![Ok(prepared())]);
    let (window, stale) = (window(&rt), serial(&rt) + 1000);
    rt.update(move |s, tx| super::prepare_as_drawn(s, window, stale, tx));
    settle(&mut rt, 2);
    assert!(sent.borrow().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn a_prepare_press_after_the_connection_was_replaced_sends_nothing() {
    let (mut rt, sent, _) = prepare_scene(vec![Ok(prepared())]);
    let (window, serial) = (window(&rt), serial(&rt));
    rt.update(move |s, tx| {
        s.data.persona_list.generation += 1;
        super::prepare_as_drawn(s, window, serial, tx);
    });
    settle(&mut rt, 2);
    assert!(sent.borrow().is_empty());
    assert!(shows(
        &rt,
        "The connection to Studio changed since this opened. Close it and open it again."
    ));
}

#[test]
fn check_again_on_a_dialog_drawn_before_it_was_replaced_reads_nothing() {
    let (mut rt, sent, _) = opened(vec![Err(lost())]);
    let (window, stale) = (window(&rt), serial(&rt) + 1000);
    rt.update(move |s, _| super::check_again_as_drawn(s, window, stale));
    settle(&mut rt, 2);
    assert_eq!(sent.borrow().len(), 1);
}

#[test]
fn a_pick_from_a_menu_of_a_dialog_replaced_since_changes_nothing() {
    let mut rt = scene("persona-editor-publisher-pick", SIZE);
    let (window, serial) = (window(&rt), serial(&rt));
    rt.update(move |s, _| super::pick_as_drawn(s, window, serial + 1000, "@example-studio"));
    settle(&mut rt, 2);
    assert_eq!(
        dialog(&rt).unwrap().preparation.publisher().unwrap().scope,
        "@example"
    );
    // Nor is a name the list never verified ever picked.
    rt.update(move |s, _| super::pick_as_drawn(s, window, serial, "@typed"));
    settle(&mut rt, 2);
    assert_eq!(
        dialog(&rt).unwrap().preparation.publisher().unwrap().scope,
        "@example"
    );
}

#[test]
fn typing_into_a_dialog_replaced_since_reaches_none_of_its_fields() {
    let mut rt = scene("persona-editor-prepare", SIZE);
    let (window, serial) = (window(&rt), serial(&rt));
    rt.update(move |s, _| {
        assert!(super::prepare::field_as_drawn(s, window, serial + 1000, Field::Version).is_none());
        assert!(super::prepare::field_as_drawn(s, window, serial, Field::Version).is_some());
    });
}

#[test]
fn an_answer_after_its_dialog_closed_changes_nothing() {
    let (mut rt, sent, _) = prepare_scene(vec![Ok(prepared())]);
    let (window, serial) = (window(&rt), serial(&rt));
    rt.update(move |s, tx| {
        super::prepare_as_drawn(s, window, serial, tx);
        s.close_dialog(window);
    });
    settle(&mut rt, 4);
    assert_eq!(ops(&sent), [Op::CorePersonaPublishPrepare]);
    assert!(dialog(&rt).is_none());
    assert!(rt.state.data.agent_dialogs.replies.is_empty());
}

// --- Pictures for design-check ------------------------------------------------------

// --- The final review and Publish publicly ----------------------------------------------

mod release {
    //! The final review in a window: what the publish state shows, that Review
    //! release reads the folder once and Check again only reads, that Publish
    //! publicly sends one `catalog.publish_release` through the gate quoting the
    //! reviewed digest, that a lost answer sends nothing by itself and a new press
    //! of the same release reuses its key, the keyboard reaching every control, and
    //! presses that reach a dialog, a connection or a review replaced since.

    use alfonso_core::panes::persona_editor::save::CHECK_AGAIN;
    use alfonso_core::panes::persona_publish::release::{
        CONFIRM, PUBLISH_PUBLICLY, REVIEW_FAILED_ADVICE, REVIEW_FILES, REVIEW_RELEASE, Review,
        Stage,
    };
    use alfonso_core::wire::Op;
    use alfonso_core::wire::projects::release::Sha256;
    use rune::{Key, Runtime};
    use serde_json::{Value, json};
    use subc_client_rs::CallError;

    use super::super::View;
    use super::{
        SIZE, dialog, hit, key, lost, ops, prepare_scene, prepared, press, scene, serial, serving,
        settle, shows, tab_to, window,
    };
    use crate::dialog::Dialog;
    use crate::state::{App, WindowId};

    /// The release digest of the scene's stand-in review.
    const SCENE_DIGEST: &str = "9c8b7a6f5e4d3c2b1a0f9e8d7c6b5a4f3e2d1c0b9a8f7e6d5c4b3a2f1e0d9c8b";

    fn sha(digest: &str) -> Sha256 {
        serde_json::from_value(json!(digest)).unwrap()
    }

    /// The release digest of the scene's stand-in review, as a press of
    /// the review is drawn with it.
    pub(super) fn scene_digest() -> Sha256 {
        sha(SCENE_DIGEST)
    }

    /// The scene's release published, shaped as the pinned
    /// catalog-release-v1 publications.
    pub(super) fn published() -> Value {
        json!({"result": {"packages": [
            {"name": "@example/persona-reviewer", "status": "published", "version": "1.0.0"},
        ]}})
    }

    /// The scene's release refused by the registry, shaped as the refused
    /// package of the pinned `publish.json`.
    pub(super) fn partly() -> Value {
        json!({"result": {"packages": [{
            "code": "storage_limit", "field": "archive",
            "message": "registry storage limit; repeat the identical publish to retry",
            "name": "@example/persona-reviewer", "status": "refused", "version": "1.0.0",
        }]}})
    }

    fn module(code: &str) -> CallError {
        CallError::Module(
            serde_json::from_value(json!({"code": code, "detail": null, "message": "refused"}))
                .unwrap(),
        )
    }

    /// The pinned `paired-refusals.json` declined prompt.
    pub(super) fn declined() -> CallError {
        module("operator_declined")
    }

    /// The pinned `paired-refusals.json` refusal of an unpaired route.
    pub(super) fn route_refused() -> CallError {
        module("write_not_permitted")
    }

    /// The scene's review confirming the prepared files.
    fn reviewed() -> Value {
        serde_json::from_str(super::source::SCENE_REVIEW).unwrap()
    }

    /// A press of Publish publicly on dialog `serial`, drawn with the
    /// scene's digest. Handed to the press handler straight, since a second
    /// click at the same place within a moment would be read as a double
    /// click, which the gate refuses.
    pub(super) fn publish_press(s: &mut App, window: WindowId, serial: u64, tx: &mut rune::Tx) {
        super::super::publish_as_drawn(s, window, serial, &sha(SCENE_DIGEST), tx);
    }

    fn publish_again(rt: &mut Runtime<App>, serial: u64) {
        let window = window(rt);
        rt.update(move |s, tx| publish_press(s, window, serial, tx));
        settle(rt, 4);
    }

    fn view(rt: &Runtime<App>) -> View {
        dialog(rt).unwrap().view
    }

    fn stage(rt: &Runtime<App>) -> Stage {
        dialog(rt)
            .unwrap()
            .release
            .as_ref()
            .unwrap()
            .stage()
            .clone()
    }

    fn reviewed_now(rt: &Runtime<App>) -> bool {
        dialog(rt)
            .and_then(|opened| opened.release.as_ref())
            .is_some_and(|release| matches!(release.review(), Review::Ready(_)))
    }

    /// The publish scene with the service answering `answers` in turn.
    fn publish_scene(answers: Vec<Result<Value, CallError>>) -> (Runtime<App>, super::Sent) {
        let mut rt = scene("persona-editor-publish", SIZE);
        let (sent, _) = serving(&mut rt, answers);
        (rt, sent)
    }

    /// The prepare scene pressed through to the written folder's manifest,
    /// with the service answering the review's reads with `reads`.
    fn manifest(reads: Vec<Result<Value, CallError>>) -> (Runtime<App>, super::Sent) {
        let mut answers = vec![Ok(prepared())];
        answers.extend(reads);
        let (mut rt, sent, _) = prepare_scene(answers);
        let (window, serial) = (window(&rt), serial(&rt));
        rt.update(move |s, tx| super::super::prepare_as_drawn(s, window, serial, tx));
        settle(&mut rt, 4);
        let _ = crate::gate::take_authorized();
        assert!(shows(&rt, REVIEW_RELEASE));
        (rt, sent)
    }

    // --- Sample state ---

    #[test]
    fn the_final_review_shows_the_exact_release() {
        let rt = scene("persona-editor-publish", SIZE);
        for words in [
            "Publish Reviewer to Catalog?",
            "Anyone will be able to download this persona.",
            "Check the instructions and files for private information before publishing.",
            "@example/persona-reviewer \u{b7} 1.0.0",
            "Publish to https://catalog.example.org",
            "MIT \u{b7} https://example.org/reviewer",
            "Copy of @cortexkit/persona-code 2.0.0",
            REVIEW_FILES,
            CONFIRM,
            "Back",
            PUBLISH_PUBLICLY,
        ] {
            assert!(shows(&rt, words), "{words}");
        }
        assert_eq!(view(&rt), View::Review);
    }

    #[test]
    fn review_files_shows_the_files_and_the_digests_the_service_gave() {
        let mut rt = scene("persona-editor-publish", SIZE);
        let at = key(serial(&rt), "review-files");
        press(&mut rt, &at);
        settle(&mut rt, 3);
        assert_eq!(view(&rt), View::Files);
        for words in [
            "Files in the release of Reviewer",
            "ck.json, CHANGELOG.md (112 bytes), PROMPT.md (20 bytes)",
            "@example/persona-reviewer 1.0.0",
            "6b1f0c2d9e8a7b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d5e6f708192a3b4",
            SCENE_DIGEST,
            "/data/persona-releases/example/persona-reviewer/1.0.0",
        ] {
            assert!(shows(&rt, words), "{words}");
        }
    }

    // --- Review release ---------------------------------------------------------------

    #[test]
    fn review_release_reads_the_written_folder_once_without_the_gate() {
        let (mut rt, sent) = manifest(vec![Ok(reviewed())]);
        let at = key(serial(&rt), "review-release");
        press(&mut rt, &at);
        settle(&mut rt, 4);
        assert_eq!(
            ops(&sent),
            [Op::CorePersonaPublishPrepare, Op::CatalogPreviewRelease]
        );
        assert_eq!(
            sent.borrow()[1].1,
            super::preview_params(&prepared(), "@example")
        );
        assert!(
            crate::gate::take_authorized().is_empty(),
            "a read needs no gate"
        );
        assert!(reviewed_now(&rt));
        assert!(shows(&rt, "Publish Reviewer to Catalog?"));

        // Back to the manifest and on again shows the same review, unread.
        let serial = serial(&rt);
        let window = window(&rt);
        rt.update(move |s, _| super::super::back_as_drawn(s, window, serial, View::Review));
        settle(&mut rt, 3);
        assert_eq!(view(&rt), View::Prepare);
        rt.update(move |s, _| super::super::review_release_as_drawn(s, window, serial));
        settle(&mut rt, 6);
        assert_eq!(view(&rt), View::Review);
        assert_eq!(sent.borrow().len(), 2, "nothing more goes out by itself");
    }

    #[test]
    fn a_failed_review_offers_check_again_which_only_reads() {
        let (mut rt, sent) = manifest(vec![Err(lost()), Ok(reviewed())]);
        let serial = serial(&rt);
        press(&mut rt, &key(serial, "review-release"));
        settle(&mut rt, 4);
        assert!(shows(
            &rt,
            "Couldn\u{2019}t check the release folder on Studio."
        ));
        assert!(shows(&rt, REVIEW_FAILED_ADVICE));
        assert!(!shows(&rt, PUBLISH_PUBLICLY));
        settle(&mut rt, 6);
        assert_eq!(sent.borrow().len(), 2, "nothing is read again by itself");
        tab_to(&mut rt, &key(serial, "check-again"));
        hit(&mut rt, Key::Enter);
        settle(&mut rt, 4);
        assert_eq!(
            ops(&sent),
            [
                Op::CorePersonaPublishPrepare,
                Op::CatalogPreviewRelease,
                Op::CatalogPreviewRelease
            ],
            "Check again only reads"
        );
        assert!(reviewed_now(&rt));
        assert!(crate::gate::take_authorized().is_empty());
    }

    #[test]
    fn a_refused_review_says_why() {
        let (mut rt, _) = manifest(vec![Err(route_refused())]);
        let at = key(serial(&rt), "review-release");
        press(&mut rt, &at);
        settle(&mut rt, 4);
        assert!(shows(
            &rt,
            "Only Studio itself, or a device paired with it, can publish its releases. Nothing \
             was published."
        ));
        assert!(shows(&rt, CHECK_AGAIN));
    }

    // --- Publish publicly ---------------------------------------------------------------

    #[test]
    fn publish_publicly_sends_one_publication_through_the_gate_quoting_the_review() {
        let (mut rt, sent) = publish_scene(vec![Ok(published())]);
        let at = key(serial(&rt), "publish");
        press(&mut rt, &at);
        settle(&mut rt, 4);
        assert_eq!(ops(&sent), [Op::CatalogPublishRelease]);
        let params = sent.borrow()[0].1.clone();
        assert_eq!(params["release_digest"], SCENE_DIGEST);
        assert_eq!(params["scope"], "@example");
        assert_eq!(params["registry"], "https://catalog.example.org");
        assert!(params.get("expect").is_none());
        assert_eq!(
            params["release_dir"],
            "/data/persona-releases/example/persona-reviewer/1.0.0"
        );
        let passed = crate::gate::take_authorized();
        assert_eq!(passed.len(), 1);
        assert_eq!(passed[0].kind, "catalog.publish_release");
        assert!(stage(&rt).done());
        assert!(shows(&rt, "Reviewer is published in Catalog."));
        assert!(shows(&rt, "@example/persona-reviewer 1.0.0 is published."));
        assert!(!shows(&rt, PUBLISH_PUBLICLY), "only Close is left");
        settle(&mut rt, 6);
        assert_eq!(sent.borrow().len(), 1, "nothing more went out");
    }

    #[test]
    fn a_lost_publication_sends_nothing_by_itself_and_the_same_press_reuses_its_key() {
        let (mut rt, sent) = publish_scene(vec![Err(lost())]);
        let serial = serial(&rt);
        press(&mut rt, &key(serial, "publish"));
        settle(&mut rt, 6);
        assert_eq!(stage(&rt), Stage::Unknown);
        assert!(shows(
            &rt,
            "It isn\u{2019}t known whether Reviewer was published. Publish publicly again asks \
             for the same release, and it can\u{2019}t be published twice."
        ));
        assert!(!shows(&rt, CHECK_AGAIN), "no read can settle it");
        assert_eq!(
            ops(&sent),
            [Op::CatalogPublishRelease],
            "no read, no resend"
        );

        let _ = crate::gate::take_authorized();
        publish_again(&mut rt, serial);
        let keys: Vec<Value> = sent
            .borrow()
            .iter()
            .map(|(_, params)| params["request_key"].clone())
            .collect();
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[0], keys[1]);
        assert_eq!(
            crate::gate::take_authorized().len(),
            1,
            "a press of its own"
        );
    }

    #[test]
    fn a_declined_confirmation_publishes_nothing_and_a_new_press_takes_a_fresh_key() {
        let (mut rt, sent) = publish_scene(vec![Err(declined())]);
        let serial = serial(&rt);
        press(&mut rt, &key(serial, "publish"));
        settle(&mut rt, 4);
        assert!(shows(
            &rt,
            "Verifying it\u{2019}s you didn\u{2019}t complete. Nothing was published."
        ));
        publish_again(&mut rt, serial);
        let sent = sent.borrow();
        assert_eq!(sent.len(), 2);
        assert_ne!(sent[0].1["request_key"], sent[1].1["request_key"]);
    }

    #[test]
    fn a_partly_refused_publication_is_asked_again_under_its_key() {
        let (mut rt, sent) = publish_scene(vec![Ok(partly()), Ok(published())]);
        let serial = serial(&rt);
        press(&mut rt, &key(serial, "publish"));
        settle(&mut rt, 4);
        assert!(shows(&rt, "Reviewer wasn\u{2019}t published."));
        assert!(shows(
            &rt,
            "@example/persona-reviewer 1.0.0 wasn\u{2019}t published."
        ));
        assert!(shows(&rt, PUBLISH_PUBLICLY));
        publish_again(&mut rt, serial);
        let keys: Vec<Value> = sent
            .borrow()
            .iter()
            .map(|(_, params)| params["request_key"].clone())
            .collect();
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[0], keys[1]);
        assert!(stage(&rt).done());
    }

    #[test]
    fn a_look_only_window_sends_no_publication() {
        let (mut rt, sent) = publish_scene(vec![Ok(published())]);
        rt.update(|s, _| s.windows.first_mut().gate.look_only());
        let at = key(serial(&rt), "publish");
        press(&mut rt, &at);
        settle(&mut rt, 2);
        assert!(sent.borrow().is_empty());
        assert_eq!(stage(&rt), Stage::Ready);
    }

    // --- The keyboard ---------------------------------------------------------------------

    #[test]
    fn the_keyboard_reaches_review_files_back_and_publish_publicly() {
        let (mut rt, sent) = publish_scene(vec![Ok(published())]);
        let serial = serial(&rt);
        tab_to(&mut rt, &key(serial, "review-files"));
        hit(&mut rt, Key::Enter);
        assert_eq!(view(&rt), View::Files);
        tab_to(&mut rt, &key(serial, "back"));
        hit(&mut rt, Key::Enter);
        assert_eq!(view(&rt), View::Review);
        tab_to(&mut rt, &key(serial, "back"));
        tab_to(&mut rt, &key(serial, "publish"));
        hit(&mut rt, Key::Enter);
        assert_eq!(ops(&sent), [Op::CatalogPublishRelease]);
    }

    #[test]
    fn the_keyboard_goes_back_from_the_review_to_the_manifest_and_on_again() {
        let (mut rt, _) = manifest(vec![Ok(reviewed())]);
        let serial = serial(&rt);
        tab_to(&mut rt, &key(serial, "review-release"));
        hit(&mut rt, Key::Enter);
        assert_eq!(view(&rt), View::Review);
        tab_to(&mut rt, &key(serial, "back"));
        hit(&mut rt, Key::Enter);
        assert_eq!(view(&rt), View::Prepare);
        assert!(shows(&rt, "The release folder is ready on Studio."));
    }

    // --- Stale presses -------------------------------------------------------------------

    #[test]
    fn a_publish_press_on_a_dialog_drawn_before_it_was_replaced_sends_nothing() {
        let (mut rt, sent) = publish_scene(vec![Ok(published())]);
        let (window, stale) = (window(&rt), serial(&rt) + 1000);
        rt.update(move |s, tx| publish_press(s, window, stale, tx));
        settle(&mut rt, 2);
        assert!(sent.borrow().is_empty());
        assert!(crate::gate::take_authorized().is_empty());
    }

    #[test]
    fn a_publish_press_drawn_with_another_digest_sends_nothing() {
        let (mut rt, sent) = publish_scene(vec![Ok(published())]);
        let (window, serial) = (window(&rt), serial(&rt));
        rt.update(move |s, tx| {
            super::super::publish_as_drawn(s, window, serial, &sha(&"0".repeat(64)), tx)
        });
        settle(&mut rt, 2);
        assert!(sent.borrow().is_empty());
        assert!(crate::gate::take_authorized().is_empty());
        assert!(shows(
            &rt,
            "What was shown has changed since. Nothing was sent."
        ));
    }

    #[test]
    fn a_publish_press_after_the_connection_was_replaced_sends_nothing() {
        let (mut rt, sent) = publish_scene(vec![Ok(published())]);
        let (window, serial) = (window(&rt), serial(&rt));
        rt.update(move |s, tx| {
            s.data.persona_list.generation += 1;
            publish_press(s, window, serial, tx);
        });
        settle(&mut rt, 2);
        assert!(sent.borrow().is_empty());
        assert!(shows(
            &rt,
            "The connection to Studio changed since this opened. Close it and open it again."
        ));
    }

    #[test]
    fn review_release_on_a_dialog_drawn_before_it_was_replaced_reads_nothing() {
        let (mut rt, sent) = manifest(vec![Ok(reviewed())]);
        let (window, stale) = (window(&rt), serial(&rt) + 1000);
        rt.update(move |s, _| super::super::review_release_as_drawn(s, window, stale));
        settle(&mut rt, 2);
        assert_eq!(sent.borrow().len(), 1);
        assert_eq!(view(&rt), View::Prepare);
    }

    #[test]
    fn check_again_on_a_dialog_drawn_before_it_was_replaced_reads_nothing() {
        let (mut rt, sent) = manifest(vec![Err(lost())]);
        let (window, serial) = (window(&rt), serial(&rt));
        rt.update(move |s, _| super::super::review_release_as_drawn(s, window, serial));
        settle(&mut rt, 4);
        assert_eq!(sent.borrow().len(), 2);
        rt.update(move |s, _| super::super::check_review_again_as_drawn(s, window, serial + 1000));
        settle(&mut rt, 2);
        assert_eq!(sent.borrow().len(), 2);
    }

    #[test]
    fn back_and_review_files_on_a_dialog_drawn_before_it_was_replaced_change_nothing() {
        let mut rt = scene("persona-editor-publish", SIZE);
        let (window, stale) = (window(&rt), serial(&rt) + 1000);
        rt.update(move |s, _| {
            super::super::review_files_as_drawn(s, window, stale, &sha(SCENE_DIGEST))
        });
        settle(&mut rt, 2);
        assert_eq!(view(&rt), View::Review);
        rt.update(move |s, _| super::super::back_as_drawn(s, window, stale, View::Review));
        settle(&mut rt, 2);
        assert_eq!(view(&rt), View::Review);
    }

    #[test]
    fn back_waits_while_a_publication_waits_for_its_answer() {
        let mut rt = scene("persona-editor-publish", SIZE);
        let (window, serial) = (window(&rt), serial(&rt));
        rt.update(move |s, _| {
            if let Some(Dialog::PersonaPublish(opened)) = s.windows.get_mut(window).dialog.as_mut()
                && let Some(release) = opened.release.as_mut()
            {
                let request = release.request(&sha(SCENE_DIGEST), "k1").unwrap();
                release.sent(request);
            }
            super::super::back_as_drawn(s, window, serial, View::Review);
        });
        settle(&mut rt, 2);
        assert_eq!(view(&rt), View::Review);
    }
}

// --- After a lost or late answer, and presses that arrive late ---------------------------

mod lost_and_late;
