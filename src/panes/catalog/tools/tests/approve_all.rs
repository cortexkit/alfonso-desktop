//! Review all… and the dialog that approves many held tools together, in a
//! settled window whose requests go to the recorded stand-in for Service
//! Connections: when the line over the tools shows, what one press sends,
//! what a change under a held press does, how each answer leaves the
//! dialog, and two windows. `approve_groups` covers its groups and keys.

use std::time::Duration;

use alfonso_core::gate::Operation;
use alfonso_core::one_holder::Activation;
use alfonso_core::panes::connections::tools::approve_all::{self as words, Place};
use alfonso_core::panes::connections::tools::write::Batch;
use alfonso_core::wire::connections::tools::Label;
use rune::accesskit::Action as Access;
use rune::{Key, KeyEvent, Mods};

use super::super::review_all_key;
use super::writes::{approvals, enabled, focused, press, writes};
use super::*;
use crate::dialog::approve_tools::{self, APPROVE, CANCEL, LIST};
use crate::dialog::one_holder::{answer_raises, take_raised};
use crate::source::connections::waits_for_test;

const NEW: &str = "new_tool_requires_approval";

/// A held tool labelled `label`, with a revision of its own.
pub(super) fn held(name: &str, label: &str) -> Value {
    let mut row = tool(
        name,
        &format!("Tool {name}"),
        "held",
        json!(NEW),
        label,
        "server",
    );
    row["revision"] = json!(revision(name));
    row["description"] = json!(format!("What {name} does.\nAnd more of {name}."));
    row
}

/// A revision no other name here has.
fn revision(name: &str) -> String {
    let digits: String = name.bytes().map(|byte| format!("{byte:02x}")).collect();
    format!("sha256:{digits:0>64}")
}

/// Six held tools of every label, out of the groups' order, beside one that
/// is on.
pub(super) fn six() -> Vec<Value> {
    vec![
        held("remove", "destructive"),
        held("read_b", "read"),
        held("odd", "unclassified"),
        tool("on", "Tool on", "active", Value::Null, "read", "server"),
        held("write_a", "write"),
        held("read_a", "read"),
        held("write_b", "write"),
    ]
}

/// [`six`] with the row named `name` changed.
pub(super) fn six_with(name: &str, change: impl FnOnce(&mut Value)) -> Vec<Value> {
    let mut rows = six();
    change(rows.iter_mut().find(|row| row["name"] == name).unwrap());
    rows
}

/// Has the stand-in list `rows` from now on.
fn lists(rows: Vec<Value>) {
    plexus(|plexus| plexus.tools = json!({ "tools": rows }));
}

/// The window, `size` large, listing `rows`, once Review all… can be
/// pressed.
pub(super) fn listing(size: (f32, f32), rows: Vec<Value>) -> (Runtime<App>, String) {
    let (mut rt, pane) = window_at(
        size,
        move |plexus| plexus.tools = json!({ "tools": rows }),
        |_| {},
    );
    let review = review_all_key(pane);
    wait(&mut rt, "Review all\u{2026} can be pressed", |rt| {
        enabled(rt, &review)
    });
    (rt, review)
}

/// The dialog open over six held tools.
pub(super) fn opened() -> Runtime<App> {
    let (mut rt, review) = listing((1280., 1000.), six());
    open(&mut rt, &review);
    rt
}

/// Presses Review all…, wherever the side has scrolled it, and waits for the
/// dialog.
pub(super) fn open(rt: &mut Runtime<App>, review: &str) {
    let side = crate::panes::catalog::side::scroll_key(side_pane(&rt.state));
    let button = review.to_owned();
    rt.update(move |_, tx| tx.scroll_into_view_in(side, button));
    frames(rt);
    press(rt, review);
    wait(rt, "the dialog is drawn", |rt| rect_of(rt, LIST).is_some());
    frames(rt);
}

pub(super) fn is_open(rt: &Runtime<App>) -> bool {
    is_open_in(rt, None)
}

fn is_open_in(rt: &Runtime<App>, window: Option<&str>) -> bool {
    approve_tools::top(&rt.state, window).is_some()
}

/// The ticked tools' names, in the service's order.
pub(super) fn ticked(rt: &Runtime<App>) -> Vec<String> {
    ticked_in(rt, None)
}

fn ticked_in(rt: &Runtime<App>, window: Option<&str>) -> Vec<String> {
    let dialog = approve_tools::top(&rt.state, window).expect("the dialog is open");
    let rows = dialog.review().rows().iter().filter(|row| row.ticked);
    rows.map(|row| row.tool.name.clone()).collect()
}

/// The part of the line of `name` a press ticks.
pub(super) fn line(rt: &Runtime<App>, name: &str) -> String {
    let place = Place::Tool(name.into());
    approve_tools::line_key_of(&rt.state, None, &place).expect("the tool is listed")
}

pub(super) fn heading(rt: &Runtime<App>, label: Label) -> String {
    approve_tools::line_key_of(&rt.state, None, &Place::Group(label)).expect("the group shows")
}

/// What `names` are sent as, at the revisions the stand-in lists first.
pub(super) fn asked_for(names: &[&str]) -> Value {
    let tools: Vec<Value> = names
        .iter()
        .map(|name| json!({ "name": name, "revision": revision(name) }))
        .collect();
    json!({ "connection_id": CONNECTION, "tools": tools })
}

/// The operation a press approving `names` names to the gate.
fn operation(rt: &Runtime<App>, names: &[&str]) -> Operation {
    let tools = names
        .iter()
        .map(|name| ((*name).to_owned(), revision(name)));
    let batch = Batch {
        target: target(rt).unwrap(),
        tools: tools.collect(),
    };
    batch.operation()
}

/// Service Connections names a new digest, and lists `rows` after it.
pub(super) fn changes_to(rt: &mut Runtime<App>, rows: Vec<Value>) {
    lists(rows);
    plexus(|plexus| plexus.overview = overview(|body| body["digest"] = json!(CHANGED)));
    let reads = list_reads().len();
    update(rt, |s| frame_for_test(s, CHANGED));
    wait(rt, "the list is read again", |_| list_reads().len() > reads);
    frames(rt);
}

pub(super) fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    frames(rt);
}

pub(super) fn space() -> Key {
    Key::Text(" ".into())
}

/// Whether the dialog says `words` as its state.
fn says(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.role == "status" && e.label.as_deref() == Some(words))
}

#[test]
fn the_line_over_the_tools_shows_only_when_two_or_more_can_be_approved() {
    let (rt, _) = listing((1440., 1800.), six());
    assert!(shows(
        &rt,
        "6 tools need your approval. Fonsos can\u{2019}t use them yet."
    ));
    // Each held row keeps its own Review….
    assert_eq!(count(&rt, rules::REVIEW), 6);
    for rows in [
        // One that can be approved, beside one that never can.
        vec![held("a", "read"), {
            let mut row = held("b", "read");
            row["held_reason"] = json!("credential_returning_tool");
            row
        }],
        sample_tools()["tools"].as_array().unwrap().clone(),
    ] {
        let title = rows[0]["title"].as_str().unwrap().to_owned();
        let (mut rt, pane) = window(|plexus| plexus.tools = json!({ "tools": rows }), |_| {});
        wait(&mut rt, "the rows show", |rt| shows(rt, &title));
        assert!(rect_of(&rt, &review_all_key(pane)).is_none());
        assert_eq!(count(&rt, rules::REVIEW), 1);
    }
}

#[test]
fn one_press_sends_one_request_with_exactly_the_ticked_tools_and_the_dialog_closes() {
    let mut rt = opened();
    assert!(shows(&rt, words::TITLE) && shows(&rt, words::HERE));
    assert_eq!(ticked(&rt), ["read_b", "write_a", "read_a", "write_b"]);
    assert!(shows(&rt, "Approve 4 tools") && shows(&rt, "4 of 6 selected"));
    let (off, on) = (line(&rt, "write_a"), line(&rt, "remove"));
    press(&mut rt, &off);
    press(&mut rt, &on);
    let ticks = ["remove", "read_b", "read_a", "write_b"];
    assert_eq!(ticked(&rt), ticks);
    assert_eq!(writes(), 0, "ticking sends nothing");
    assert!(crate::gate::take_attempted().is_empty());
    crate::gate::take_authorized();
    let reads = list_reads().len();
    // The service now lists them as on.
    let mut rows = six();
    for row in rows
        .iter_mut()
        .filter(|row| ticks.contains(&row["name"].as_str().unwrap()))
    {
        row["status"] = json!("active");
        row["held_reason"] = Value::Null;
    }
    lists(rows);
    press(&mut rt, APPROVE);
    assert_eq!(approvals(), [asked_for(&ticks)]);
    assert_eq!(
        crate::gate::take_authorized(),
        [operation(&rt, &ticks)],
        "one press, one operation, naming every tool"
    );
    let waits = waits_for_test(&rt.state);
    let approve = |(method, _): &&(String, Duration)| method == "connections.tools.approve";
    let waited = waits.iter().find(approve).unwrap().1;
    assert_eq!(waited, Duration::from_secs(300));
    wait(&mut rt, "the dialog closes", |rt| !is_open(rt));
    wait(&mut rt, "the list after it", |rt| {
        list_reads().len() == reads + 1 && live(rt, "remove")
    });
    assert_eq!(writes(), 1);
    let left = "2 tools need your approval. Fonsos can\u{2019}t use them yet.";
    assert!(shows(&rt, left));
}

#[test]
fn a_press_held_while_a_row_changed_sends_nothing() {
    let mut rt = opened();
    let [x, y, w, h] = rect_of(&rt, APPROVE).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    crate::gate::take_attempted();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    changes_to(
        &mut rt,
        six_with("read_a", |row| row["revision"] = json!(revision("later"))),
    );
    wait(&mut rt, "the row says so", |rt| {
        shows(rt, words::CHANGED_NOW)
    });
    rt.pointer_up(x, y);
    frames(&mut rt);
    assert_eq!(writes(), 0);
    assert!(
        crate::gate::take_attempted().is_empty(),
        "the gate wasn't asked"
    );
    assert!(is_open(&rt));
    assert_eq!(ticked(&rt), ["read_b", "write_a", "write_b"], "unticked");
    assert_eq!(count(&rt, words::CHANGED_NOW), 1);
    // A press begun now sends what is shown now.
    rt.frame(1.);
    press(&mut rt, APPROVE);
    assert_eq!(approvals(), [asked_for(&["read_b", "write_a", "write_b"])]);
}

#[test]
fn a_press_held_on_a_row_that_changed_ticks_nothing() {
    let mut rt = opened();
    let remove = line(&rt, "remove");
    let [x, y, w, h] = rect_of(&rt, &remove).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    changes_to(
        &mut rt,
        six_with("remove", |row| row["title"] = json!("Tool remove, new")),
    );
    wait(&mut rt, "the row says so", |rt| {
        shows(rt, "Tool remove, new")
    });
    rt.pointer_up(x, y);
    frames(&mut rt);
    assert!(!ticked(&rt).contains(&"remove".to_owned()));
}

#[test]
fn while_this_computer_asks_nothing_can_be_pressed_twice() {
    let mut rt = opened();
    plexus(|plexus| plexus.hold = vec!["connections.tools.approve"]);
    let [x, y, w, h] = rect_of(&rt, APPROVE).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    // A double click is one press.
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    }
    frames(&mut rt);
    assert_eq!(approvals().len(), 1);
    assert!(says(&rt, words::WAITING));
    assert!(!shows(&rt, words::SENTENCE));
    assert!(!enabled(&rt, APPROVE) && !enabled(&rt, CANCEL));
    let all = approve_tools::all_key_of(Label::Read);
    assert!(
        !enabled(&rt, all),
        "the group's button is off as the ticks are"
    );
    assert!(focused(&rt, LIST));
    let before = ticked(&rt);
    rt.frame(1.);
    press(&mut rt, APPROVE);
    rt.accessibility_action(APPROVE, Access::Click, None);
    let remove = line(&rt, "remove");
    press(&mut rt, &remove);
    press(&mut rt, all);
    key(&mut rt, space());
    key(&mut rt, Key::Enter);
    assert_eq!(approvals().len(), 1, "sent once");
    assert_eq!(ticked(&rt), before, "the ticks that went stand still");
    // Closing the dialog doesn't take the approval back, or send another.
    key(&mut rt, Key::Escape);
    assert!(!is_open(&rt));
    let pane = side_pane(&rt.state);
    assert!(
        !enabled(&rt, &review_all_key(pane)),
        "its answer is still out"
    );
    update(&mut rt, |s| {
        assert!(answer_held_for_test(
            s,
            "connections.tools.approve",
            Err(CallError::Module(ErrorBody {
                code: "tool_revision_changed".into(),
                message: "x".into(),
                detail: Some(json!({ "tool": "read_a" })),
            }))
        ));
    });
    wait(&mut rt, "the list after the answer", |rt| {
        enabled(rt, &review_all_key(pane))
    });
    // The row the refusal names says why, now that no dialog can.
    assert!(says(
        &rt,
        "The tool changed during approval. Review the current version before approving it."
    ));
    assert_eq!(approvals().len(), 1);
}

#[test]
fn cancelling_the_verification_keeps_the_dialog_and_every_tick() {
    let mut rt = opened();
    plexus(|plexus| plexus.wrote = |_, _| wrapped(&json!({ "outcome": "declined" })));
    let odd = line(&rt, "odd");
    press(&mut rt, &odd);
    let before = ticked(&rt);
    let reads = list_reads().len();
    press(&mut rt, APPROVE);
    wait(&mut rt, "the button works again", |rt| enabled(rt, APPROVE));
    assert!(is_open(&rt));
    assert_eq!(ticked(&rt), before);
    assert_eq!(
        list_reads().len(),
        reads + 1,
        "read again by the usual rule"
    );
    assert_eq!(writes(), 1, "nothing goes by itself");
    assert!(rect_of(&rt, "approve-tools-said").is_none());
    // The person may press again.
    plexus(|plexus| plexus.wrote = made);
    rt.frame(1.);
    press(&mut rt, APPROVE);
    assert_eq!(writes(), 2);
    assert_eq!(approvals()[0], approvals()[1]);
    wait(&mut rt, "the dialog closes", |rt| !is_open(rt));
}

#[test]
fn a_refusal_keeps_the_dialog_says_its_words_and_marks_the_tools_that_changed() {
    let mut rt = opened();
    plexus(|plexus| {
        plexus.wrote = |_, _| {
            Err(CallError::Module(ErrorBody {
                code: "tool_revision_changed".into(),
                message: "XYZZY".into(),
                detail: Some(json!({ "tool": "read_a" })),
            }))
        };
    });
    // The refusal names one tool; the list after it shows two that changed.
    let mut rows = six_with("read_a", |row| row["revision"] = json!(revision("l1")));
    rows[4]["revision"] = json!(revision("l2"));
    assert_eq!(rows[4]["name"], "write_a");
    lists(rows);
    press(&mut rt, APPROVE);
    wait(&mut rt, "the refusal's words", |rt| {
        says(
            rt,
            "The tool changed during approval. Review the current version before approving it.",
        )
    });
    wait(&mut rt, "the list after it", |rt| enabled(rt, APPROVE));
    assert_eq!(ticked(&rt), ["read_b", "write_b"]);
    assert_eq!(count(&rt, words::CHANGED_NOW), 2);
    assert!(!shows(&rt, "XYZZY"));
    assert_eq!(writes(), 1);
    // Any other refusal: the ticks stay, and its own words show.
    plexus(|plexus| {
        plexus.wrote = |_, _| {
            Err(CallError::Module(ErrorBody::new(
                "operator_confirmation_unavailable",
                "x",
            )))
        };
    });
    rt.frame(1.);
    press(&mut rt, APPROVE);
    wait(&mut rt, "the other refusal's words", |rt| {
        says(
            rt,
            "This computer couldn\u{2019}t ask you to verify it\u{2019}s you.",
        )
    });
    assert_eq!(ticked(&rt), ["read_b", "write_b"]);
    assert_eq!(writes(), 2);
}

#[test]
fn a_lost_answer_reads_the_list_again_and_sends_nothing_more() {
    let mut rt = opened();
    plexus(|plexus| {
        plexus.wrote = |_, _| Err(CallError::OutcomeUnknown("the route closed".into()));
    });
    // It had gone through: the list after it shows the four tools on.
    let mut rows = six();
    for row in rows
        .iter_mut()
        .filter(|row| row["label"] == "read" || row["label"] == "write")
    {
        row["status"] = json!("active");
        row["held_reason"] = Value::Null;
    }
    lists(rows);
    let reads = list_reads().len();
    press(&mut rt, APPROVE);
    wait(&mut rt, "the list after it", |rt| {
        shows(rt, "0 of 2 selected")
    });
    assert!(says(&rt, "The change couldn\u{2019}t be confirmed."));
    assert_eq!(list_reads().len(), reads + 1);
    assert!(!enabled(&rt, APPROVE), "nothing is ticked");
    // Even across a reconnect.
    update(&mut rt, |s| watch_ends_for_test(s, Err("lost".into())));
    update(&mut rt, |s| frame_for_test(s, &digest()));
    frames(&mut rt);
    assert_eq!(writes(), 1, "never sent again");
}

#[test]
fn the_dialog_closes_when_its_list_or_its_connection_is_gone() {
    // The list can't be read any more.
    let mut rt = opened();
    plexus(|plexus| plexus.refuse_tools = true);
    changes_to(&mut rt, six());
    wait(&mut rt, "it closes with the list", |rt| !is_open(rt));
    // The connection is another account's now.
    let mut rt = opened();
    plexus(|plexus| plexus.overview = another_account());
    update(&mut rt, |s| frame_for_test(s, CHANGED));
    wait(&mut rt, "it closes with the connection", |rt| !is_open(rt));
    // The window shows another package behind it.
    let mut rt = opened();
    update(&mut rt, |s| {
        s.windows.first_mut().panes.catalog.pick = None;
    });
    wait(&mut rt, "it closes with the side", |rt| !is_open(rt));
    assert_eq!(writes(), 0);
}

#[test]
fn a_look_only_window_sends_nothing() {
    let mut rt = opened();
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    crate::gate::take_authorized();
    press(&mut rt, APPROVE);
    assert_eq!(writes(), 0);
    assert!(crate::gate::take_authorized().is_empty());
    assert!(!says(&rt, words::WAITING));
}

/// The same plugin's tools in a second window.
fn second_window(rt: &mut Runtime<App>) {
    let page = rt.state.windows.get(None::<&str>).pages.shown.clone();
    rt.update(|s, _| s.open_test_window(B));
    rt.set_window_key(Some(B));
    rt.update(move |s, tx| {
        s.open_view(&page, tx);
        s.windows.get_mut(Some(B)).panes.catalog.pick = Some(Pick::Package(LINEAR.into()));
        *s.windows.get_mut(Some(B)).gate = Gate::settled(crate::gate::now(s));
    });
}

#[test]
fn one_window_at_most_shows_the_dialog_for_a_connection() {
    let (mut rt, review) = listing((1280., 1000.), six());
    second_window(&mut rt);
    wait(&mut rt, "window B offers it too", |rt| enabled(rt, &review));
    rt.set_window_key(None);
    frames(&mut rt);
    open(&mut rt, &review);
    let odd = line(&rt, "odd");
    press(&mut rt, &odd);
    let before = ticked(&rt);

    // Another window's press brings that window forward.
    answer_raises(Activation::Activated);
    take_raised();
    rt.set_window_key(Some(B));
    frames(&mut rt);
    press(&mut rt, &review);
    assert_eq!(take_raised().len(), 1);
    assert!(is_open_in(&rt, None) && !is_open_in(&rt, Some(B)));

    // Where the system won't, the dialog comes over with its ticks, and
    // only this window's press counts.
    answer_raises(Activation::Denied);
    rt.frame(1.);
    press(&mut rt, &review);
    assert!(!is_open_in(&rt, None) && is_open_in(&rt, Some(B)));
    assert_eq!(ticked_in(&rt, Some(B)), before);
    wait(&mut rt, "its button is drawn", |rt| enabled(rt, APPROVE));
    press(&mut rt, APPROVE);
    assert_eq!(
        approvals(),
        [asked_for(&[
            "read_b", "odd", "write_a", "read_a", "write_b"
        ])]
    );
    wait(&mut rt, "it closes in window B", |rt| {
        !is_open_in(rt, Some(B))
    });
    assert_eq!(writes(), 1);
}

/// A screen reader's Approve for many tools has the computer ask the person
/// before the one request goes.
#[test]
fn a_screen_readers_approval_of_many_tools_is_confirmed_first() {
    use crate::source::screen_reader::played::{Control, asks_first};
    asks_first(
        &mut opened,
        &Control {
            key: &|_| APPROVE.into(),
            readies: false,
            question: "Approve the tools shown",
            sent: &|_| approvals().len(),
        },
    );
}
