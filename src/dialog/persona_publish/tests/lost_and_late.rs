//! What the dialog shows and sends once a publication's answer is lost or
//! late, which publisher a written folder is reviewed and published under,
//! and what a press does when it reaches the dialog after the view it was
//! drawn on, or the connection the dialog opened over, has changed.
//!
//! Each case presses through the dialog with a stand-in service that
//! records every call. Some answers are held back after the press that
//! asked for them and handed over later, as a slow service's answer would
//! arrive, so a test can act while a publication or a preparation is still
//! out. A press a window could deliver late, drawn before the view
//! changed, is handed to the press's own handler, which is all a late event
//! would run.

use alfonso_core::panes::persona_editor::save::CHECK_AGAIN;
use alfonso_core::panes::persona_publish::prepare::{PREPARED_NOTE, Stage as Preparing};
use alfonso_core::panes::persona_publish::release::{
    PARTLY_ADVICE, PUBLISH_PUBLICLY, REVIEW_RELEASE, Stage, Standing,
};
use alfonso_core::wire::Op;
use alfonso_core::wire::projects::release::Sha256;
use rune::{Key, Runtime, Tx};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::super::View;
use super::release::{declined, partly, publish_press, published, scene_digest};
use super::stage as preparation;
use super::{
    SIZE, Sent, dialog, hit, key, lost, ops, prepare_scene, prepared, press, scene, serial,
    serving, settle, shows, tab_to, unchanged, window,
};
use crate::screen_tests::{click, rect_of};
use crate::state::App;

/// The publisher the scenes' folder is written under, and the second one
/// the picker offers.
const FIRST: &str = "@example";
const SECOND: &str = "@example-studio";
/// The folders the stand-in service writes for each publisher.
const FIRST_FOLDER: &str = "/data/persona-releases/example/persona-reviewer/1.0.0";
const SECOND_FOLDER: &str = "/data/persona-releases/example-studio/persona-reviewer/1.0.0";
/// Where a publication stands, in the words the dialog shows.
const PUBLISHING: &str = "Publishing Reviewer\u{2026}";
const PUBLISHED: &str = "Reviewer is published in Catalog.";
const UNKNOWN: &str = "It isn\u{2019}t known whether Reviewer was published. Publish publicly \
                       again asks for the same release, and it can\u{2019}t be published twice.";
/// The written folder's manifest's headline.
const READY: &str = "The release folder is ready on Studio.";
/// Why a press sends nothing once the connection was replaced.
const RECONNECTED: &str =
    "The connection to Studio changed since this opened. Close it and open it again.";

/// Answers the dialog was given but hasn't heard yet.
type Held = Vec<crate::source::agent_dialogs::Reply>;

fn sha(digest: &str) -> Sha256 {
    serde_json::from_value(json!(digest)).unwrap()
}

/// A failure that proves the call never left this computer.
fn never_left() -> CallError {
    CallError::DaemonTooOld {
        daemon_ver: "0.38.0".into(),
    }
}

/// A refusal with a code the recordings don't show.
fn unknown_code() -> CallError {
    CallError::Module(
        serde_json::from_value(json!({
            "code": "registry_hiccup", "detail": null, "message": "refused",
        }))
        .unwrap(),
    )
}

/// The scene's review confirming the first publisher's prepared files.
fn reviewed() -> Value {
    serde_json::from_str(super::source::SCENE_REVIEW).unwrap()
}

/// A well-formed Catalog review is not necessarily the package that
/// Prepare wrote. The final dialog cannot mix two different releases.
#[test]
fn the_review_has_to_name_just_the_prepared_persona() {
    let mut extra = reviewed();
    let mut other = extra["result"]["packages"][0].clone();
    other["name"] = json!("@example/persona-zebra");
    extra["result"]["packages"]
        .as_array_mut()
        .unwrap()
        .push(other);
    let mut missing = reviewed();
    missing["result"]["packages"] = json!([]);
    let mut cases = vec![("second package", extra), ("no package", missing)];
    for (field, value) in [
        ("kind", "skill"),
        ("name", "@example/persona-other"),
        ("version", "1.1.0"),
    ] {
        let mut reply = reviewed();
        reply["result"]["packages"][0][field] = json!(value);
        cases.push((field, reply));
    }
    let mut wrong_scope = reviewed();
    wrong_scope["result"]["packages"][0]["name"] = json!("@other/persona-reviewer");
    cases.push(("scope", wrong_scope));
    let mut wrong = vec![];
    for (change, response) in cases {
        let (mut rt, sent) = written(vec![Ok(response), Ok(reviewed()), Ok(published())]);
        let (window, serial) = (window(&rt), serial(&rt));
        press(&mut rt, &key(serial, "review-release"));
        assert_eq!(
            ops(&sent),
            [Op::CorePersonaPublishPrepare, Op::CatalogPreviewRelease]
        );
        let ready = shows(&rt, PUBLISH_PUBLICLY);
        rt.update(move |s, tx| publish_press(s, window, serial, tx));
        settle(&mut rt, 4);
        if ready || !gate_asked().is_empty() || sent.borrow().len() != 2 {
            wrong.push((change, ready, ops(&sent)));
            continue;
        }
        assert!(shows(&rt, CHECK_AGAIN));
        press(&mut rt, &key(serial, "check-again"));
        assert!(shows(&rt, PUBLISH_PUBLICLY));
        rt.update(move |s, tx| publish_press(s, window, serial, tx));
        settle(&mut rt, 4);
        assert_eq!(gate_asked(), ["catalog.publish_release"]);
        assert_eq!(
            ops(&sent),
            [
                Op::CorePersonaPublishPrepare,
                Op::CatalogPreviewRelease,
                Op::CatalogPreviewRelease,
                Op::CatalogPublishRelease
            ]
        );
        assert!(publication(&rt).done());
    }
    assert!(
        wrong.is_empty(),
        "wrong package was available to publish: {wrong:?}"
    );
}

fn wait_for_text(rt: &mut Runtime<App>, text: &str) {
    for _ in 0..60 {
        if shows(rt, text) {
            return;
        }
        settle(rt, 1);
    }
    assert!(shows(rt, text), "expected {text}");
}

#[test]
fn physical_publish_does_nothing_until_a_fresh_preview_confirms_the_files() {
    let ready = scene("persona-editor-publish", SIZE);
    let [x, y, width, height] = rect_of(&ready, &key(serial(&ready), "publish")).unwrap();
    let [foot_x, foot_y, ..] = rect_of(&ready, crate::dialog::FOOT).unwrap();
    let publish_offset = [x - foot_x + width / 4., y - foot_y + height / 2.];
    drop(ready);
    let stale = CallError::Module(
        serde_json::from_value(json!({
            "code": "operator_approval_stale", "message": "The file check failed.",
            "detail": {"path": "PROMPT.md", "reason": "changed"},
        }))
        .unwrap(),
    );
    let mut no_proof = reviewed();
    no_proof["result"]
        .as_object_mut()
        .unwrap()
        .remove("expect_matched");
    let (mut rt, sent) = written(vec![
        Ok(no_proof),
        Err(stale),
        Ok(reviewed()),
        Ok(published()),
    ]);
    let (window, serial) = (window(&rt), serial(&rt));
    let publish_key = key(serial, "publish");
    let check_key = key(serial, "check-again");
    press(&mut rt, &key(serial, "review-release"));
    wait_for_text(&mut rt, CHECK_AGAIN);
    assert!(rect_of(&rt, &publish_key).is_none());
    assert_eq!(sent.borrow().len(), 2);

    press(&mut rt, &check_key);
    wait_for_text(&mut rt, CHECK_AGAIN);
    assert!(rect_of(&rt, &publish_key).is_none());
    assert_eq!(
        sent.borrow().len(),
        3,
        "stale files do not cause another call"
    );

    let held = held_back(&mut rt, move |s, _| {
        super::super::check_review_again_as_drawn(s, window, serial);
    });
    assert_eq!(held.len(), 1);
    assert!(rect_of(&rt, &publish_key).is_none());
    // Use the footer as the origin: the shorter checking dialog is centered
    // differently from the confirmed one.
    let [x, y, ..] = rect_of(&rt, crate::dialog::FOOT).unwrap();
    click(
        &mut rt,
        [x + publish_offset[0], y + publish_offset[1], 0., 0.],
    );
    assert_eq!(view(&rt), View::Review);
    assert!(
        gate_asked().is_empty(),
        "the physical click cannot ask to publish without proof"
    );
    assert_eq!(sent.borrow().len(), 4);
    let expected = super::preview_params(&prepared(), FIRST);
    for (op, params) in &sent.borrow()[1..] {
        assert_eq!((*op, params), (Op::CatalogPreviewRelease, &expected));
    }
    hand_over(&mut rt, held);
    wait_for_text(&mut rt, PUBLISH_PUBLICLY);
    assert_eq!(sent.borrow().len(), 4);
    press(&mut rt, &publish_key);
    wait_for_text(&mut rt, PUBLISHED);
    assert_eq!(gate_asked(), ["catalog.publish_release"]);
    let sent = sent.borrow();
    assert_eq!(sent.len(), 5);
    assert_eq!(sent[4].0, Op::CatalogPublishRelease);
    assert!(sent[4].1.get("expect").is_none());
}

/// The folder, its review and its publication under the second publisher,
/// shaped as the first publisher's stand-ins.
fn prepared_under_second() -> Value {
    let mut answer = prepared();
    answer["result"]["path"] = json!(SECOND_FOLDER);
    answer["result"]["preview"]["name"] = json!("@example-studio/persona-reviewer");
    answer
}

fn second_digest() -> String {
    "b".repeat(64)
}

fn reviewed_under_second() -> Value {
    json!({"result": {
        "expect_matched": true,
        "packages": [{
            "archive_sha256": "c".repeat(64), "kind": "persona",
            "name": "@example-studio/persona-reviewer", "version": "1.0.0",
        }],
        "release_digest": second_digest(),
    }})
}

fn published_under_second() -> Value {
    json!({"result": {"packages": [
        {"name": "@example-studio/persona-reviewer", "status": "published", "version": "1.0.0"},
    ]}})
}

/// The final review of the scene's release with the service answering
/// `answers` in turn, and the gate's records cleared.
fn publish_scene(answers: Vec<Result<Value, CallError>>) -> (Runtime<App>, Sent) {
    let mut rt = scene("persona-editor-publish", SIZE);
    let (sent, _) = serving(&mut rt, answers);
    gate_cleared();
    (rt, sent)
}

/// The prepare scene pressed through to the written folder's manifest,
/// with the service answering what comes after with `later`, and the
/// gate's records cleared.
fn written(later: Vec<Result<Value, CallError>>) -> (Runtime<App>, Sent) {
    let mut answers = vec![Ok(prepared())];
    answers.extend(later);
    let (mut rt, sent, _) = prepare_scene(answers);
    let (window, serial) = (window(&rt), serial(&rt));
    rt.update(move |s, tx| super::super::prepare_as_drawn(s, window, serial, tx));
    settle(&mut rt, 4);
    assert!(
        shows(&rt, REVIEW_RELEASE),
        "control: the manifest offers Review release"
    );
    gate_cleared();
    (rt, sent)
}

/// The picker scene with its menu closed, the service answering `answers`,
/// and the gate's records cleared.
fn picker_scene(answers: Vec<Result<Value, CallError>>) -> (Runtime<App>, Sent) {
    let mut rt = scene("persona-editor-publisher-pick", SIZE);
    rt.update(|s, _| *s.windows.first_mut().menu = None);
    settle(&mut rt, 2);
    let (sent, _) = serving(&mut rt, answers);
    gate_cleared();
    (rt, sent)
}

/// Forgets every press the gate was asked about, so a later check sees
/// only the presses after this.
fn gate_cleared() {
    let _ = crate::gate::take_attempted();
    let _ = crate::gate::take_authorized();
}

/// The operations presses asked the gate for since it was last cleared,
/// let through or not, by kind.
fn gate_asked() -> Vec<&'static str> {
    let _ = crate::gate::take_authorized();
    crate::gate::take_attempted()
        .into_iter()
        .map(|operation| operation.kind)
        .collect()
}

/// Runs `act` and keeps back every answer it was given, as if each were
/// still on its way.
fn held_back(rt: &mut Runtime<App>, act: impl FnOnce(&mut App, &mut Tx)) -> Held {
    let mut held = Held::new();
    rt.update(|s, tx| {
        act(s, tx);
        held = std::mem::take(&mut s.data.agent_dialogs.replies);
    });
    settle(rt, 2);
    held
}

/// Hands the answers kept back to the dialog, as they would arrive late.
fn hand_over(rt: &mut Runtime<App>, held: Held) {
    rt.update(move |s, _| s.data.agent_dialogs.replies.extend(held));
    settle(rt, 4);
}

fn view(rt: &Runtime<App>) -> View {
    dialog(rt).expect("the dialog is open").view
}

/// Where the publication stands.
fn publication(rt: &Runtime<App>) -> Stage {
    dialog(rt)
        .and_then(|opened| opened.release.as_ref())
        .expect("the final review is made")
        .stage()
        .clone()
}

/// The scope of the publisher picked in the form.
fn picked(rt: &Runtime<App>) -> String {
    let opened = dialog(rt).expect("the dialog is open");
    opened.preparation.publisher().unwrap().scope.clone()
}

fn request_keys(sent: &Sent) -> Vec<Value> {
    sent.borrow()
        .iter()
        .map(|(_, params)| params["request_key"].clone())
        .collect()
}

/// Words in sight that say nothing was, or is, published: true only while
/// no publication may have reached the Catalog.
fn says_nothing_published(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .filter(|element| !element.exiting)
        .filter_map(|element| element.text)
        .find(|words| {
            let words = words.to_lowercase();
            [
                "nothing was published",
                "nothing is published",
                "not publish anything",
            ]
            .iter()
            .any(|claim| words.contains(claim))
        })
}

/// Goes from the view in sight to the final review with the press that
/// view offers: Back from Review files, Review release from the manifest.
fn to_review(rt: &mut Runtime<App>, serial: u64) {
    match view(rt) {
        View::Files => press(rt, &key(serial, "back")),
        View::Prepare => press(rt, &key(serial, "review-release")),
        View::Review => {}
    }
}

// --- A lost answer, and what is said after it ------------------------------------------

/// The release may be in the Catalog once Publish publicly's answer is
/// lost, so Back to the manifest says where the publication stands, never
/// that nothing is published.
#[test]
fn back_after_a_lost_publication_shows_where_it_stands() {
    let (mut rt, sent) = publish_scene(vec![Err(lost())]);
    let serial = serial(&rt);
    press(&mut rt, &key(serial, "publish"));
    assert_eq!(publication(&rt), Stage::Unknown);
    assert_eq!(ops(&sent), [Op::CatalogPublishRelease]);
    assert_eq!(gate_asked(), ["catalog.publish_release"]);
    assert!(shows(&rt, UNKNOWN));
    assert_eq!(says_nothing_published(&rt), None);

    press(&mut rt, &key(serial, "back"));
    assert_eq!(view(&rt), View::Prepare);
    assert!(shows(&rt, READY));
    assert!(
        shows(&rt, UNKNOWN),
        "the manifest says the publication isn't known"
    );
    assert!(!shows(&rt, PREPARED_NOTE));
    assert_eq!(says_nothing_published(&rt), None);
    assert_eq!(
        ops(&sent),
        [Op::CatalogPublishRelease],
        "Back reads and sends nothing"
    );
    assert!(gate_asked().is_empty());
}

/// A later press that never left, or was refused with any code, settles
/// nothing of the earlier press whose answer was lost: the service may
/// have published that one. The review and the manifest go on saying it
/// isn't known, and the next press asks under the lost key again.
#[test]
fn a_failed_retry_after_a_lost_publication_keeps_it_unknown_under_its_key() {
    for (how, failure) in [
        ("never left", never_left()),
        ("declined", declined()),
        ("an unknown code", unknown_code()),
    ] {
        let (mut rt, sent) = publish_scene(vec![Err(lost()), Err(failure), Ok(published())]);
        let (window, serial) = (window(&rt), serial(&rt));
        press(&mut rt, &key(serial, "publish"));
        assert_eq!(publication(&rt), Stage::Unknown, "{how}");
        gate_cleared();

        rt.update(move |s, tx| publish_press(s, window, serial, tx));
        settle(&mut rt, 4);
        let keys = request_keys(&sent);
        assert_eq!(keys.len(), 2, "{how}");
        assert_eq!(keys[0], keys[1], "{how}: the retry asks under the lost key");
        assert_eq!(
            gate_asked(),
            ["catalog.publish_release"],
            "{how}: a press of its own"
        );
        assert_eq!(
            publication(&rt),
            Stage::Unknown,
            "{how}: the lost publication still isn't known"
        );
        assert!(shows(&rt, UNKNOWN), "{how}");
        assert_eq!(says_nothing_published(&rt), None, "{how}");

        press(&mut rt, &key(serial, "back"));
        assert_eq!(view(&rt), View::Prepare, "{how}");
        assert!(shows(&rt, UNKNOWN), "{how}: the manifest says the same");
        assert_eq!(says_nothing_published(&rt), None, "{how}");
        assert_eq!(sent.borrow().len(), 2, "{how}: nothing more went out");

        // The next press of the same review, made on purpose, still asks
        // under the lost key, and its answer settles the publication.
        press(&mut rt, &key(serial, "review-release"));
        assert_eq!(view(&rt), View::Review, "{how}");
        rt.update(move |s, tx| publish_press(s, window, serial, tx));
        settle(&mut rt, 4);
        let keys = request_keys(&sent);
        assert_eq!(keys.len(), 3, "{how}");
        assert_eq!(keys[2], keys[0], "{how}");
        assert!(publication(&rt).done(), "{how}");
        assert!(shows(&rt, PUBLISHED), "{how}");
    }
}

/// Positive control: Back and Review release after a lost answer read
/// nothing, and the next press asks for the same release under the lost
/// key, which the service answers once.
#[test]
fn back_and_review_release_after_a_lost_publication_keep_its_key() {
    let (mut rt, sent) = publish_scene(vec![Err(lost()), Ok(published())]);
    let (window, serial) = (window(&rt), serial(&rt));
    press(&mut rt, &key(serial, "publish"));
    assert_eq!(publication(&rt), Stage::Unknown);
    press(&mut rt, &key(serial, "back"));
    assert_eq!(view(&rt), View::Prepare);
    assert!(shows(&rt, UNKNOWN));
    rt.update(move |s, _| super::super::review_release_as_drawn(s, window, serial));
    settle(&mut rt, 3);
    assert_eq!(view(&rt), View::Review);
    assert!(shows(&rt, UNKNOWN));
    gate_cleared();

    rt.update(move |s, tx| publish_press(s, window, serial, tx));
    settle(&mut rt, 4);
    assert_eq!(
        ops(&sent),
        [Op::CatalogPublishRelease, Op::CatalogPublishRelease],
        "Back and Review release read nothing"
    );
    let keys = request_keys(&sent);
    assert_eq!(keys[0], keys[1]);
    assert_eq!(gate_asked(), ["catalog.publish_release"]);
    assert!(publication(&rt).done());
    assert!(shows(&rt, PUBLISHED));
}

// --- While a publication is out ----------------------------------------------------

/// Review files stays open to the keyboard while a publication waits for
/// its answer, and its Back goes back to the review, which says the
/// publication is out. The review's own Back stays put until the answer
/// comes, so where the publication stands stays in sight.
#[test]
fn review_files_while_a_publication_is_out_goes_back_to_where_it_stands() {
    let (mut rt, sent) = publish_scene(vec![Ok(published())]);
    let (window, serial) = (window(&rt), serial(&rt));
    let held = held_back(&mut rt, move |s, tx| publish_press(s, window, serial, tx));
    assert_eq!(ops(&sent), [Op::CatalogPublishRelease]);
    assert_eq!(gate_asked(), ["catalog.publish_release"]);
    assert!(publication(&rt).waiting());
    assert!(shows(&rt, PUBLISHING));

    tab_to(&mut rt, &key(serial, "review-files"));
    hit(&mut rt, Key::Enter);
    assert_eq!(view(&rt), View::Files);
    tab_to(&mut rt, &key(serial, "back"));
    hit(&mut rt, Key::Enter);
    assert_eq!(
        view(&rt),
        View::Review,
        "Back leaves Review files while the publication is out"
    );
    assert!(shows(&rt, PUBLISHING));

    rt.update(move |s, _| super::super::back_as_drawn(s, window, serial, View::Review));
    settle(&mut rt, 2);
    assert_eq!(
        view(&rt),
        View::Review,
        "the review stays while the publication is out"
    );
    assert!(shows(&rt, PUBLISHING));

    hand_over(&mut rt, held);
    assert!(publication(&rt).done());
    assert!(shows(&rt, PUBLISHED));
    assert_eq!(ops(&sent), [Op::CatalogPublishRelease]);
    assert!(gate_asked().is_empty());
}

/// Positive control: an answer that lands while Review files is shown is
/// one press of Back away, and claims nothing it shouldn't.
#[test]
fn a_publication_answered_while_review_files_is_shown_is_one_back_away() {
    let (mut rt, _) = publish_scene(vec![Ok(published())]);
    let (window, serial) = (window(&rt), serial(&rt));
    let held = held_back(&mut rt, move |s, tx| publish_press(s, window, serial, tx));
    press(&mut rt, &key(serial, "review-files"));
    assert_eq!(view(&rt), View::Files);
    hand_over(&mut rt, held);
    assert!(publication(&rt).done());
    let said = says_nothing_published(&rt);
    assert!(said.is_none(), "the {:?} view says {said:?}", view(&rt));
    to_review(&mut rt, serial);
    assert_eq!(view(&rt), View::Review);
    assert!(shows(&rt, PUBLISHED));
    assert!(!shows(&rt, PUBLISH_PUBLICLY));
}

/// Positive control: Back does nothing while a publication is out, and
/// the answer that lands after it shows in the review.
#[test]
fn a_publication_answered_after_back_was_pressed_shows_its_answer() {
    let (mut rt, _) = publish_scene(vec![Ok(published())]);
    let (window, serial) = (window(&rt), serial(&rt));
    let held = held_back(&mut rt, move |s, tx| publish_press(s, window, serial, tx));
    press(&mut rt, &key(serial, "back"));
    assert_eq!(view(&rt), View::Review);
    hand_over(&mut rt, held);
    assert!(publication(&rt).done());
    assert_eq!(says_nothing_published(&rt), None);
    assert!(shows(&rt, PUBLISHED));
}

// --- Presses drawn on a view no longer shown -----------------------------------------

/// A press of Publish publicly drawn on the review can reach its handler
/// after the person moved on to Review files. It sends nothing and asks
/// nothing of the gate, and Publish publicly on the review still works.
#[test]
fn a_publish_press_drawn_before_review_files_sends_nothing() {
    let (mut rt, sent) = publish_scene(vec![Ok(published())]);
    let (window, serial) = (window(&rt), serial(&rt));
    press(&mut rt, &key(serial, "review-files"));
    assert_eq!(view(&rt), View::Files);
    rt.update(move |s, tx| publish_press(s, window, serial, tx));
    settle(&mut rt, 4);
    assert!(sent.borrow().is_empty());
    assert!(gate_asked().is_empty());
    assert_eq!(view(&rt), View::Files);
    assert_eq!(publication(&rt), Stage::Ready);
    assert_eq!(dialog(&rt).unwrap().problem, None);

    tab_to(&mut rt, &key(serial, "back"));
    hit(&mut rt, Key::Enter);
    assert_eq!(view(&rt), View::Review);
    tab_to(&mut rt, &key(serial, "publish"));
    hit(&mut rt, Key::Enter);
    assert_eq!(ops(&sent), [Op::CatalogPublishRelease]);
    assert_eq!(gate_asked(), ["catalog.publish_release"]);
    assert!(shows(&rt, PUBLISHED));
}

/// The same late press after Back to the written folder's manifest sends
/// nothing, so the manifest truly says nothing is published yet; Review
/// release and Publish publicly then publish once.
#[test]
fn a_publish_press_drawn_before_back_sends_nothing() {
    let (mut rt, sent) = publish_scene(vec![Ok(published())]);
    let (window, serial) = (window(&rt), serial(&rt));
    press(&mut rt, &key(serial, "back"));
    assert_eq!(view(&rt), View::Prepare);
    rt.update(move |s, tx| publish_press(s, window, serial, tx));
    settle(&mut rt, 4);
    assert!(sent.borrow().is_empty());
    assert!(gate_asked().is_empty());
    assert_eq!(view(&rt), View::Prepare);
    assert_eq!(publication(&rt), Stage::Ready);
    assert!(shows(&rt, PREPARED_NOTE));

    tab_to(&mut rt, &key(serial, "review-release"));
    hit(&mut rt, Key::Enter);
    assert_eq!(view(&rt), View::Review);
    assert!(sent.borrow().is_empty(), "the review is read already");
    tab_to(&mut rt, &key(serial, "publish"));
    hit(&mut rt, Key::Enter);
    assert_eq!(ops(&sent), [Op::CatalogPublishRelease]);
    assert_eq!(gate_asked(), ["catalog.publish_release"]);
    assert!(shows(&rt, PUBLISHED));
}

/// Back and Review files act only on the view they were drawn on, and
/// Review files only for the review it was drawn with.
#[test]
fn back_and_review_files_drawn_on_another_view_do_nothing() {
    let (mut rt, sent) = publish_scene(vec![]);
    let (window, serial) = (window(&rt), serial(&rt));
    rt.update(move |s, _| super::super::back_as_drawn(s, window, serial, View::Files));
    settle(&mut rt, 2);
    assert_eq!(
        view(&rt),
        View::Review,
        "Back drawn on Review files leaves the review"
    );
    let other = sha(&"0".repeat(64));
    rt.update(move |s, _| super::super::review_files_as_drawn(s, window, serial, &other));
    settle(&mut rt, 2);
    assert_eq!(
        view(&rt),
        View::Review,
        "Review files drawn with another review"
    );

    let digest = scene_digest();
    rt.update(move |s, _| super::super::review_files_as_drawn(s, window, serial, &digest));
    settle(&mut rt, 2);
    assert_eq!(view(&rt), View::Files);
    rt.update(move |s, _| super::super::back_as_drawn(s, window, serial, View::Review));
    settle(&mut rt, 2);
    assert_eq!(
        view(&rt),
        View::Files,
        "the review's Back leaves Review files"
    );
    rt.update(move |s, _| super::super::back_as_drawn(s, window, serial, View::Files));
    settle(&mut rt, 2);
    assert_eq!(view(&rt), View::Review);
    assert!(sent.borrow().is_empty());
    assert!(gate_asked().is_empty());
}

/// A press of Prepare preview drawn on the form does nothing once the
/// folder is written: no request, no gate, no words.
#[test]
fn a_prepare_press_drawn_before_the_folder_was_written_sends_nothing() {
    let (mut rt, sent) = written(vec![]);
    let (window, serial) = (window(&rt), serial(&rt));
    rt.update(move |s, tx| super::super::prepare_as_drawn(s, window, serial, tx));
    settle(&mut rt, 4);
    assert_eq!(ops(&sent), [Op::CorePersonaPublishPrepare]);
    assert!(gate_asked().is_empty());
    assert!(matches!(preparation(&rt), Preparing::Prepared(_)));
    assert_eq!(dialog(&rt).unwrap().problem, None);
    assert!(shows(&rt, READY));
    assert!(shows(&rt, PREPARED_NOTE));
}

/// The same once the service found nothing changed since the last release.
#[test]
fn a_prepare_press_drawn_before_nothing_changed_was_answered_sends_nothing() {
    let (mut rt, sent, _) = prepare_scene(vec![Err(unchanged())]);
    let (window, serial) = (window(&rt), serial(&rt));
    press(&mut rt, &key(serial, "prepare"));
    assert_eq!(preparation(&rt), Preparing::Unchanged);
    gate_cleared();
    rt.update(move |s, tx| super::super::prepare_as_drawn(s, window, serial, tx));
    settle(&mut rt, 4);
    assert_eq!(ops(&sent), [Op::CorePersonaPublishPrepare]);
    assert!(gate_asked().is_empty());
    assert_eq!(preparation(&rt), Preparing::Unchanged);
    assert_eq!(dialog(&rt).unwrap().problem, None);
}

// --- The publisher of a written folder -------------------------------------------------

/// While the preparation is out, the publisher picker opens no menu, and
/// a pick, then or once the folder is written, changes nothing: the
/// folder is reviewed and published under the publisher it was written
/// for.
#[test]
fn a_late_publisher_pick_never_sends_the_written_folder_under_another_publisher() {
    let (mut rt, sent) = picker_scene(vec![Ok(prepared()), Ok(reviewed()), Ok(published())]);
    let (window, serial) = (window(&rt), serial(&rt));
    let held = held_back(&mut rt, move |s, tx| {
        super::super::prepare_as_drawn(s, window, serial, tx)
    });
    assert!(preparation(&rt).waiting());
    assert_eq!(sent.borrow()[0].1["scope"], "example");
    assert_eq!(gate_asked(), ["persona.publish_prepare"]);

    press(&mut rt, &key(serial, "publisher"));
    assert!(
        rt.state.windows.first().menu.is_none(),
        "no menu of names opens while the preparation is out"
    );
    rt.update(move |s, _| super::super::pick_as_drawn(s, window, serial, SECOND));
    settle(&mut rt, 2);
    assert_eq!(picked(&rt), FIRST);

    hand_over(&mut rt, held);
    assert!(matches!(preparation(&rt), Preparing::Prepared(_)));
    rt.update(move |s, _| super::super::pick_as_drawn(s, window, serial, SECOND));
    settle(&mut rt, 2);
    assert_eq!(picked(&rt), FIRST);

    press(&mut rt, &key(serial, "review-release"));
    rt.update(move |s, tx| publish_press(s, window, serial, tx));
    settle(&mut rt, 4);
    assert_eq!(
        ops(&sent),
        [
            Op::CorePersonaPublishPrepare,
            Op::CatalogPreviewRelease,
            Op::CatalogPublishRelease
        ]
    );
    let sent = sent.borrow();
    assert_eq!(sent[1].1, super::preview_params(&prepared(), FIRST));
    assert_eq!(sent[2].1["scope"], FIRST);
    assert_eq!(sent[2].1["release_dir"], FIRST_FOLDER);
    assert_eq!(gate_asked(), ["catalog.publish_release"]);
    assert!(publication(&rt).done());
}

/// The same with the keyboard: Return and Space on the picker open no
/// menu while the preparation is out, and once the folder is written the
/// keyboard goes on to the review of that folder under its own publisher.
#[test]
fn the_keyboard_opens_no_publisher_menu_while_the_preparation_is_out() {
    let (mut rt, sent) = picker_scene(vec![Ok(prepared()), Ok(reviewed())]);
    let (window, serial) = (window(&rt), serial(&rt));
    let held = held_back(&mut rt, move |s, tx| {
        super::super::prepare_as_drawn(s, window, serial, tx)
    });
    assert!(preparation(&rt).waiting());
    tab_to(&mut rt, &key(serial, "publisher"));
    hit(&mut rt, Key::Enter);
    assert!(
        rt.state.windows.first().menu.is_none(),
        "Return opens no menu while the preparation is out"
    );
    hit(&mut rt, Key::Text(" ".into()));
    assert!(rt.state.windows.first().menu.is_none(), "nor does Space");
    assert_eq!(picked(&rt), FIRST);
    assert_eq!(ops(&sent), [Op::CorePersonaPublishPrepare]);

    hand_over(&mut rt, held);
    assert!(matches!(preparation(&rt), Preparing::Prepared(_)));
    assert!(rt.state.windows.first().menu.is_none());
    tab_to(&mut rt, &key(serial, "review-release"));
    hit(&mut rt, Key::Enter);
    assert_eq!(view(&rt), View::Review);
    assert_eq!(
        ops(&sent),
        [Op::CorePersonaPublishPrepare, Op::CatalogPreviewRelease]
    );
    assert_eq!(
        sent.borrow()[1].1,
        super::preview_params(&prepared(), FIRST)
    );
}

/// A menu of names left open when Prepare preview sends closes, and a
/// pick from it changes nothing.
#[test]
fn a_publisher_menu_left_open_closes_when_the_preparation_is_sent() {
    let mut rt = scene("persona-editor-publisher-pick", SIZE);
    let (sent, _) = serving(&mut rt, vec![Ok(prepared())]);
    gate_cleared();
    assert!(
        rt.state.windows.first().menu.is_some(),
        "control: the scene shows the menu open"
    );
    let (window, serial) = (window(&rt), serial(&rt));
    let held = held_back(&mut rt, move |s, tx| {
        super::super::prepare_as_drawn(s, window, serial, tx)
    });
    assert_eq!(ops(&sent), [Op::CorePersonaPublishPrepare]);
    assert!(
        rt.state.windows.first().menu.is_none(),
        "sending the preparation closes the menu"
    );
    rt.update(move |s, _| super::super::pick_as_drawn(s, window, serial, SECOND));
    settle(&mut rt, 2);
    assert_eq!(picked(&rt), FIRST);
    hand_over(&mut rt, held);
    let opened = dialog(&rt).unwrap();
    let under = opened
        .preparation
        .prepared()
        .map(|(_, under)| under.scope.as_str());
    assert_eq!(under, Some(FIRST));
}

/// Positive control: the second publisher picked before Prepare preview
/// has its own folder prepared, reviewed and published under it.
#[test]
fn a_publisher_picked_before_preparing_is_the_one_reviewed_and_published() {
    let (mut rt, sent) = picker_scene(vec![
        Ok(prepared_under_second()),
        Ok(reviewed_under_second()),
        Ok(published_under_second()),
    ]);
    let (window, serial) = (window(&rt), serial(&rt));
    rt.update(move |s, tx| {
        super::super::pick_as_drawn(s, window, serial, SECOND);
        super::super::prepare_as_drawn(s, window, serial, tx);
    });
    settle(&mut rt, 4);
    assert!(matches!(preparation(&rt), Preparing::Prepared(_)));
    press(&mut rt, &key(serial, "review-release"));
    let digest = sha(&second_digest());
    rt.update(move |s, tx| super::super::publish_as_drawn(s, window, serial, &digest, tx));
    settle(&mut rt, 4);
    assert_eq!(
        ops(&sent),
        [
            Op::CorePersonaPublishPrepare,
            Op::CatalogPreviewRelease,
            Op::CatalogPublishRelease
        ]
    );
    assert_eq!(
        gate_asked(),
        ["persona.publish_prepare", "catalog.publish_release"]
    );
    let sent = sent.borrow();
    assert_eq!(sent[0].1["scope"], "example-studio");
    assert_eq!(
        sent[1].1,
        super::preview_params(&prepared_under_second(), SECOND)
    );
    let publication_params = &sent[2].1;
    assert_eq!(publication_params["scope"], SECOND);
    assert_eq!(publication_params["release_dir"], SECOND_FOLDER);
    assert_eq!(publication_params["registry"], "https://registry.example");
    assert_eq!(publication_params["release_digest"], second_digest());
    assert!(publication(&rt).done());
    assert!(shows(&rt, PUBLISHED));
}

// --- A reconnection --------------------------------------------------------------------

/// Review release after the connection the dialog opened over was
/// replaced reads nothing over the new one, stays on the manifest and says
/// why, as Prepare preview and Publish publicly do.
#[test]
fn review_release_after_a_reconnection_reads_nothing_and_says_why() {
    let (mut rt, sent) = written(vec![Ok(reviewed())]);
    let serial = serial(&rt);
    rt.update(|s, _| s.data.persona_list.generation += 1);
    settle(&mut rt, 2);
    press(&mut rt, &key(serial, "review-release"));
    assert_eq!(
        ops(&sent),
        [Op::CorePersonaPublishPrepare],
        "Review release after a reconnection read the folder over the new connection"
    );
    assert_eq!(view(&rt), View::Prepare);
    assert!(dialog(&rt).unwrap().release.is_none());
    assert!(shows(&rt, RECONNECTED));
    assert!(shows(&rt, PREPARED_NOTE));
    assert!(gate_asked().is_empty());
}

/// Positive control: whatever Review release does after a reconnection,
/// Publish publicly then sends nothing and asks nothing of the gate.
#[test]
fn publish_after_a_reconnection_before_review_release_sends_nothing() {
    let (mut rt, sent) = written(vec![Ok(reviewed()), Ok(published())]);
    let (window, serial) = (window(&rt), serial(&rt));
    rt.update(|s, _| s.data.persona_list.generation += 1);
    settle(&mut rt, 2);
    press(&mut rt, &key(serial, "review-release"));
    rt.update(move |s, tx| publish_press(s, window, serial, tx));
    settle(&mut rt, 4);
    assert_eq!(ops(&sent), [Op::CorePersonaPublishPrepare]);
    assert!(gate_asked().is_empty());
}

/// Check again under a review that couldn't be read reads nothing once
/// the connection was replaced, and says why.
#[test]
fn check_again_after_a_reconnection_reads_nothing_and_says_why() {
    let (mut rt, sent) = written(vec![Err(lost()), Ok(reviewed())]);
    let serial = serial(&rt);
    press(&mut rt, &key(serial, "review-release"));
    assert_eq!(
        ops(&sent),
        [Op::CorePersonaPublishPrepare, Op::CatalogPreviewRelease]
    );
    assert!(shows(&rt, CHECK_AGAIN));
    rt.update(|s, _| s.data.persona_list.generation += 1);
    settle(&mut rt, 2);
    tab_to(&mut rt, &key(serial, "check-again"));
    hit(&mut rt, Key::Enter);
    assert_eq!(
        ops(&sent),
        [Op::CorePersonaPublishPrepare, Op::CatalogPreviewRelease],
        "Check again read the folder over the new connection"
    );
    assert_eq!(view(&rt), View::Review);
    assert!(shows(&rt, RECONNECTED));
    assert!(gate_asked().is_empty());
}

/// Once the connection was replaced the publisher picker opens no menu
/// and a pick changes nothing; the form says why.
#[test]
fn a_publisher_pick_after_a_reconnection_changes_nothing_and_says_why() {
    let (mut rt, sent) = picker_scene(vec![]);
    let (window, serial) = (window(&rt), serial(&rt));
    rt.update(|s, _| s.data.persona_list.generation += 1);
    settle(&mut rt, 2);
    tab_to(&mut rt, &key(serial, "publisher"));
    hit(&mut rt, Key::Enter);
    assert!(rt.state.windows.first().menu.is_none());
    assert!(shows(&rt, RECONNECTED));
    rt.update(move |s, _| super::super::pick_as_drawn(s, window, serial, SECOND));
    settle(&mut rt, 2);
    assert_eq!(picked(&rt), FIRST);
    assert!(sent.borrow().is_empty());
    assert!(gate_asked().is_empty());
}

// --- Moving between the views ------------------------------------------------------

/// Positive control: the keyboard goes from the review to Review files,
/// back, back to the manifest and on to the review again, and none of it
/// reads, sends or asks anything of the gate.
#[test]
fn moving_between_the_views_reads_and_sends_nothing() {
    let (mut rt, sent) = publish_scene(vec![]);
    let serial = serial(&rt);
    tab_to(&mut rt, &key(serial, "review-files"));
    hit(&mut rt, Key::Enter);
    assert_eq!(view(&rt), View::Files);
    tab_to(&mut rt, &key(serial, "back"));
    hit(&mut rt, Key::Enter);
    assert_eq!(view(&rt), View::Review);
    tab_to(&mut rt, &key(serial, "back"));
    hit(&mut rt, Key::Enter);
    assert_eq!(view(&rt), View::Prepare);
    assert!(shows(&rt, READY));
    assert!(shows(&rt, PREPARED_NOTE));
    tab_to(&mut rt, &key(serial, "review-release"));
    hit(&mut rt, Key::Enter);
    assert_eq!(view(&rt), View::Review);
    assert!(shows(&rt, PUBLISH_PUBLICLY));
    assert!(sent.borrow().is_empty());
    assert!(gate_asked().is_empty());
}

// --- A publication answered package by package -----------------------------------------

/// Over an answer some of whose packages aren't confirmed published, and
/// the words for the scene's one package then.
const UNCONFIRMED: &str = "Publication of Reviewer isn\u{2019}t confirmed.";
const PACKAGE_UNCONFIRMED: &str =
    "Publication of @example/persona-reviewer 1.0.0 isn\u{2019}t confirmed.";
/// Over an answer whose package the registry explicitly refused, and the
/// words for that package.
const PART_REFUSED: &str = "Reviewer wasn\u{2019}t published.";
const PACKAGE_REFUSED: &str = "@example/persona-reviewer 1.0.0 wasn\u{2019}t published.";

/// The scene's one package refused with `code`, shaped as the refused
/// package of the pinned `publish.json`.
fn refused_with(code: &str) -> Value {
    let mut answer = partly();
    answer["result"]["packages"][0]["code"] = json!(code);
    answer
}

/// Where each package of the answer shown stands.
fn standings(rt: &Runtime<App>) -> Vec<Standing> {
    dialog(rt)
        .and_then(|opened| opened.release.as_ref())
        .expect("the final review is made")
        .standings()
        .to_vec()
}

/// Words in sight that say a package wasn't published.
fn says_refused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .filter(|element| !element.exiting)
        .filter_map(|element| element.text)
        .find(|words| words.contains("wasn\u{2019}t published"))
}

/// Presses Publish publicly again on the review, as a later press would,
/// and returns what the gate was asked.
fn publish_again(rt: &mut Runtime<App>) -> Vec<&'static str> {
    let (window, serial) = (window(rt), serial(rt));
    gate_cleared();
    rt.update(move |s, tx| publish_press(s, window, serial, tx));
    settle(rt, 4);
    gate_asked()
}

/// A later press under the same key may have uploaded a package the
/// registry refused, so once its answer is lost the review, the manifest
/// and the next press treat that package as unconfirmed, not refused.
#[test]
fn a_lost_retry_after_a_refused_package_leaves_it_unconfirmed() {
    let (mut rt, sent) = publish_scene(vec![Ok(partly()), Err(lost()), Ok(published())]);
    let (window, serial) = (window(&rt), serial(&rt));
    press(&mut rt, &key(serial, "publish"));
    assert!(shows(&rt, PART_REFUSED));
    assert!(shows(&rt, PACKAGE_REFUSED));
    assert_eq!(standings(&rt), [Standing::NotPublished]);

    assert_eq!(publish_again(&mut rt), ["catalog.publish_release"]);
    let keys = request_keys(&sent);
    assert_eq!(keys.len(), 2);
    assert_eq!(keys[0], keys[1], "the retry resumes it under the same key");
    assert!(matches!(publication(&rt), Stage::Published(_)));
    assert_eq!(standings(&rt), [Standing::Unconfirmed]);
    assert!(shows(&rt, UNCONFIRMED));
    assert!(shows(&rt, PACKAGE_UNCONFIRMED));
    assert!(shows(&rt, PARTLY_ADVICE));
    assert!(shows(&rt, PUBLISH_PUBLICLY));
    assert_eq!(says_refused(&rt), None);
    assert_eq!(says_nothing_published(&rt), None);

    // A Back drawn on the review before the answer came shows the
    // manifest, which says the same.
    rt.update(move |s, _| super::super::back_as_drawn(s, window, serial, View::Review));
    settle(&mut rt, 2);
    assert_eq!(view(&rt), View::Prepare);
    assert!(shows(&rt, UNCONFIRMED));
    assert_eq!(says_refused(&rt), None);
    assert_eq!(says_nothing_published(&rt), None);

    tab_to(&mut rt, &key(serial, "review-release"));
    hit(&mut rt, Key::Enter);
    assert_eq!(view(&rt), View::Review);
    assert!(shows(&rt, PACKAGE_UNCONFIRMED));
    assert_eq!(
        sent.borrow().len(),
        2,
        "Back and Review release read nothing"
    );

    assert_eq!(publish_again(&mut rt), ["catalog.publish_release"]);
    let keys = request_keys(&sent);
    assert_eq!(keys.len(), 3);
    assert_eq!(keys[2], keys[0], "the next press asks under the same key");
    assert!(publication(&rt).done());
    assert_eq!(standings(&rt), [Standing::Published]);
    assert!(shows(&rt, PUBLISHED));
}

/// A later press proven to have uploaded nothing (it never left, or the
/// confirmation was declined before anything was signed) leaves the
/// registry's refusal of the first answer standing.
#[test]
fn a_retry_that_uploaded_nothing_leaves_a_refused_package_refused() {
    for (how, failure) in [("never left", never_left()), ("declined", declined())] {
        let (mut rt, sent) = publish_scene(vec![Ok(partly()), Err(failure), Ok(published())]);
        let serial = serial(&rt);
        press(&mut rt, &key(serial, "publish"));
        assert_eq!(standings(&rt), [Standing::NotPublished], "{how}");

        assert_eq!(publish_again(&mut rt), ["catalog.publish_release"], "{how}");
        let keys = request_keys(&sent);
        assert_eq!(keys.len(), 2, "{how}");
        assert_eq!(keys[0], keys[1], "{how}");
        assert_eq!(standings(&rt), [Standing::NotPublished], "{how}");
        assert!(shows(&rt, PART_REFUSED), "{how}");
        assert!(shows(&rt, PACKAGE_REFUSED), "{how}");
        assert!(shows(&rt, PUBLISH_PUBLICLY), "{how}");

        assert_eq!(publish_again(&mut rt), ["catalog.publish_release"], "{how}");
        let keys = request_keys(&sent);
        assert_eq!(keys[2], keys[0], "{how}");
        assert!(publication(&rt).done(), "{how}");
        assert!(shows(&rt, PUBLISHED), "{how}");
    }
}

/// A transport failure or a timeout on the way to the registry may come
/// after the upload reached it, so even a first answer that names one
/// leaves the package unconfirmed, on the review and on the manifest.
#[test]
fn a_first_answer_s_transport_failure_leaves_the_package_unconfirmed() {
    for code in [
        "registry_timeout",
        "registry_transport",
        "registry_http_error",
        "json_too_large",
        "invalid_reply",
        "registry_redirect_invalid",
        "registry_redirect_limit",
        "registry_not_allowlisted",
    ] {
        let (mut rt, sent) = publish_scene(vec![Ok(refused_with(code)), Ok(published())]);
        let (window, serial) = (window(&rt), serial(&rt));
        press(&mut rt, &key(serial, "publish"));
        assert_eq!(standings(&rt), [Standing::Unconfirmed], "{code}");
        assert!(shows(&rt, UNCONFIRMED), "{code}");
        assert!(shows(&rt, PACKAGE_UNCONFIRMED), "{code}");
        assert_eq!(says_refused(&rt), None, "{code}");

        rt.update(move |s, _| super::super::back_as_drawn(s, window, serial, View::Review));
        settle(&mut rt, 2);
        assert!(
            shows(&rt, UNCONFIRMED),
            "{code}: the manifest says the same"
        );
        assert_eq!(says_refused(&rt), None, "{code}");
        assert_eq!(says_nothing_published(&rt), None, "{code}");
        rt.update(move |s, _| super::super::review_release_as_drawn(s, window, serial));
        settle(&mut rt, 3);

        assert_eq!(
            publish_again(&mut rt),
            ["catalog.publish_release"],
            "{code}"
        );
        let keys = request_keys(&sent);
        assert_eq!(keys.len(), 2, "{code}");
        assert_eq!(keys[0], keys[1], "{code}: the next press resumes it");
        assert!(publication(&rt).done(), "{code}");
    }
}

/// An explicit refusal answering a press whose earlier press was lost
/// proves nothing: the lost press may have uploaded the package, which is
/// why the registry may hold its version.
#[test]
fn an_explicit_refusal_after_a_lost_press_leaves_the_package_unconfirmed() {
    let (mut rt, sent) = publish_scene(vec![
        Err(lost()),
        Ok(refused_with("version_exists")),
        Ok(published()),
    ]);
    let serial = serial(&rt);
    press(&mut rt, &key(serial, "publish"));
    assert_eq!(publication(&rt), Stage::Unknown);

    assert_eq!(publish_again(&mut rt), ["catalog.publish_release"]);
    assert_eq!(standings(&rt), [Standing::Unconfirmed]);
    assert!(shows(&rt, UNCONFIRMED));
    assert!(shows(&rt, PACKAGE_UNCONFIRMED));
    assert_eq!(says_refused(&rt), None);

    assert_eq!(publish_again(&mut rt), ["catalog.publish_release"]);
    let keys = request_keys(&sent);
    assert_eq!(keys.len(), 3);
    assert!(keys.iter().all(|key| *key == keys[0]), "one key: {keys:?}");
    assert!(publication(&rt).done());
}
