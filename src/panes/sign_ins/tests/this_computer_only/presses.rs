//! Keeping a saved key on this computer alone, in a window over a recorded
//! route that stands for the vault: a fresh press sends the recorded
//! request once and the list read next shows the mark; a pointer held on
//! the button while the row changes, or a question answered after the row
//! or the vault's sync setting changed, sends nothing; and the place's one
//! read of the sync setting is set aside, and asked again, when the
//! vault's settings change, when the place is left, or when an answer comes
//! for a read asked before.

use std::cell::RefCell;

use alfonso_core::gate::Gate;
use alfonso_core::sign_ins::state::{Effect, InventoryWatch, Read, WriteBody, WriteId, WriteKind};
use alfonso_core::sign_ins::uses::{self, Listing};
use alfonso_core::wire::computers::{Candidate, Candidates};
use rune::Runtime;
use serde_json::{Value, json};

use super::super::{focused, pane_key, rect_of, wait, window_of};
use crate::dialog::{CONFIRM, Dialog};
use crate::panes::sign_ins::route::{self, Arrival};
use crate::panes::sign_ins::{TITLE, detail, scenes, sync_setting};
use crate::screen_tests::click;
use crate::state::App;

const SAMPLES: &str = include_str!(
    "../../../../../fixtures/this-computer-only-desktop-v1/this-computer-only-desktop.json"
);
const LAPTOP: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const MARK: &str = "This computer only";

#[derive(Default)]
struct Recorded {
    writes: Vec<(WriteId, WriteKind, Option<Value>)>,
    reads: Vec<Read>,
    watch: Option<InventoryWatch>,
}

thread_local! {
    static RECORDED: RefCell<Recorded> = RefCell::new(Recorded::default());
}

fn record(effect: Effect) {
    RECORDED.with_borrow_mut(|recorded| match effect {
        Effect::Write { id, kind, body } => {
            let body = match body {
                WriteBody::Plain((_, _, body)) => Some(serde_json::from_slice(&body).unwrap()),
                WriteBody::Secret(_) | WriteBody::Key(_) => None,
            };
            recorded.writes.push((id, kind, body));
        }
        Effect::Read(read) => recorded.reads.push(read),
        Effect::WatchInventory(watch) => recorded.watch = Some(watch),
        Effect::WatchSession(_) => {}
        Effect::AtHome { .. } | Effect::OpenPage(_) | Effect::CopyText(_) => {
            panic!("a window effect went to the route")
        }
    });
}

fn writes() -> Vec<Value> {
    RECORDED.with_borrow(|recorded| {
        recorded
            .writes
            .iter()
            .map(|(_, _, body)| body.clone().unwrap())
            .collect()
    })
}

fn list_reads() -> usize {
    RECORDED.with_borrow(|recorded| recorded.reads.len())
}

fn case(name: &str) -> Value {
    serde_json::from_str::<Value>(SAMPLES).unwrap()["cases"][name].clone()
}

/// The vault's recorded saved keys, with the key `case` changes listed as
/// the person pressed it: marked when the press clears the mark, and with
/// the synced values the change names, at `version`.
fn rows_for(case: &Value, version: u64) -> Vec<Value> {
    let params = &case["params"];
    let listing = case_listing();
    let mut rows = listing["result"]["rows"].as_array().unwrap().clone();
    for row in &mut rows {
        if row["id"] != params["credential_id"] {
            continue;
        }
        row.as_object_mut().unwrap().remove("this_computer_only");
        if params["this_computer_only"] == false {
            row["this_computer_only"] = json!(true);
        }
        if let Some(items) = params.get("items") {
            let items: Vec<Value> = items
                .as_array()
                .unwrap()
                .iter()
                .map(|item| {
                    json!({"item_id": item["item_id"], "version": version,
                        "owner": LAPTOP, "created_at_ms": 1_700_000_000_000_i64})
                })
                .collect();
            row["sync"] = json!({ "items": items });
        }
    }
    rows
}

fn case_listing() -> Value {
    case("listings")["connectors.list"]["reply"].clone()
}

/// The place over the recorded route, listing `rows`, the place's read of
/// the sync setting answered by the test.
fn window(rows: Vec<Value>) -> Runtime<App> {
    RECORDED.with_borrow_mut(|recorded| *recorded = Recorded::default());
    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| {
        s.panes.sign_ins.sync.asks = Some(Vec::new());
        s.show_view_keyed(TITLE);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.data.computers.read = Some(Ok(Candidates {
            registry: "synced".into(),
            devices: vec![Candidate {
                fingerprint: LAPTOP.into(),
                name: "Laptop".into(),
                platform: "macos".into(),
                state: "paired".into(),
                online: None,
                last_seen_ms: None,
            }],
            automatic_shares: None,
        }));
        let (vault, watch) = scenes::inventory_and_watch(rows, false, Vec::new());
        s.panes.sign_ins.vault = vault;
        record(Effect::WatchInventory(watch));
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
    });
    wait(&mut rt, "the inventory took focus", |rt| {
        focused(rt) == Some(pane_key(1))
    });
    rt.window_focus(true);
    rt.frame(0.);
    rt
}

/// The reads of the sync setting the place has asked for, by generation.
fn asks(rt: &Runtime<App>) -> Vec<u64> {
    rt.state.panes.sign_ins.sync.asks.clone().unwrap()
}

/// Answers the place's last read of the sync setting with `value`.
fn answer_sync(rt: &mut Runtime<App>, value: Option<bool>) {
    let generation = *asks(rt).last().expect("the place asked");
    answer_sync_at(rt, generation, value);
}

fn answer_sync_at(rt: &mut Runtime<App>, generation: u64, value: Option<bool>) {
    rt.update(move |s, _| {
        sync_setting::receive(s, generation, value);
    });
    rt.frame(0.);
}

/// The vault's settings changed, as the settings watch reports it.
fn vault_settings_changed(rt: &mut Runtime<App>) {
    let event = alfonso_core::wire::settings::decode_watch(
        &serde_json::to_vec(&json!({
            "event": "change", "module_id": "claustrum", "status": "adopted",
        }))
        .unwrap(),
    )
    .unwrap()
    .unwrap();
    rt.update(move |s, _| crate::source::settings_reads::take_watch(&mut s.data, event));
}

fn listing(id: &str, rt: &Runtime<App>) -> Listing {
    let row = rt
        .state
        .panes
        .sign_ins
        .vault
        .rows()
        .and_then(|rows| rows.iter().find(|row| row.id == id))
        .unwrap();
    Listing::new(uses::sections(row)[0], id)
}

/// Opens the row `id` and waits for its button.
fn open(rt: &mut Runtime<App>, id: &str) -> String {
    let at = listing(id, rt);
    let opened = at.clone();
    rt.update(move |s, _| {
        assert!(s.panes.sign_ins.vault.open_row(opened.id.as_str()));
        s.panes.sign_ins.opened_in = Some(opened);
    });
    let key = detail::keep_key(1, &at);
    let shown = key.clone();
    wait(rt, "the button shows", move |rt| {
        rect_of(rt, &shown).is_some()
    });
    key
}

fn press(rt: &mut Runtime<App>, control: &str) {
    wait(rt, control, |rt| rect_of(rt, control).is_some());
    let rect = rect_of(rt, control).unwrap();
    click(rt, rect);
}

/// Lets a second pass, so the next click on Keep only here is a press of
/// its own, not the second click of a double click.
fn later(rt: &mut Runtime<App>) {
    rt.frame(1.);
}

fn question_open(rt: &Runtime<App>) -> bool {
    matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(Dialog::Confirm(_))
    )
}

/// The list read again after a change notice, answered with `rows`.
fn relist(rt: &mut Runtime<App>, rows: Vec<Value>) {
    let watch = RECORDED.with_borrow(|recorded| recorded.watch.unwrap());
    rt.update(move |s, tx| {
        let body = br#"{"kind":"changed","epoch":"test","seq":1,"version":"1"}"#.to_vec();
        route::apply(s, Arrival::Inventory(watch, body), tx);
    });
    answer_list(rt, rows);
}

/// The last list read the place asked for, answered with `rows`.
fn answer_list(rt: &mut Runtime<App>, rows: Vec<Value>) {
    let read = RECORDED.with_borrow(|recorded| recorded.reads.last().cloned().unwrap());
    rt.update(move |s, tx| {
        let reply = json!({ "result": { "rows": rows } });
        route::apply(
            s,
            Arrival::Read(read, Ok(serde_json::to_vec(&reply).unwrap())),
            tx,
        );
    });
    rt.frame(0.);
}

fn answer_write(rt: &mut Runtime<App>, reply: &Value) {
    let id = RECORDED.with_borrow(|recorded| recorded.writes.last().unwrap().0);
    let body = serde_json::to_vec(reply).unwrap();
    rt.update(move |s, tx| {
        route::apply(s, Arrival::Write(id, WriteKind::Operator, Ok(body)), tx);
    });
    rt.frame(0.);
}

fn marked(rt: &Runtime<App>, id: &str) -> bool {
    rt.state
        .panes
        .sign_ins
        .vault
        .rows()
        .and_then(|rows| rows.iter().find(|row| row.id == id))
        .is_some_and(|row| row.this_computer_only)
}

fn marks_drawn(rt: &Runtime<App>) -> usize {
    rt.elements()
        .iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some(MARK))
        .count()
}

/// Holds the pointer down on `control`, lets `between` change the place,
/// then lets go where it was pressed.
fn hold(rt: &mut Runtime<App>, control: &str, between: impl FnOnce(&mut Runtime<App>)) {
    let [x, y, width, height] = rect_of(rt, control).expect("the control is drawn");
    let (x, y) = (x + width / 2., y + height / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    between(rt);
    for _ in 0..3 {
        rt.frame(1. / 60.);
    }
    rt.pointer_up(x, y);
    for _ in 0..3 {
        rt.frame(1. / 60.);
    }
}

#[test]
fn a_fresh_press_keeps_a_key_here_once_and_the_list_read_next_shows_it() {
    let name = "key.set_never_synced";
    let case = case(name);
    let id = case["params"]["credential_id"].as_str().unwrap();
    let mut rt = window(rows_for(&case, 1));
    answer_sync(&mut rt, Some(true));
    let button = open(&mut rt, id);
    let drawn = marks_drawn(&rt);
    press(&mut rt, &button);
    wait(&mut rt, "the press sent the change", |_| {
        writes().len() == 1
    });
    assert!(!question_open(&rt), "a key that never synced asks nothing");
    assert_eq!(writes()[0]["method"], "operator.op");
    assert_eq!(writes()[0]["params"], case["params"]);
    let reads = list_reads();
    answer_write(&mut rt, &case["reply"]);
    assert_eq!(list_reads(), reads + 1, "the list is read at once");
    assert!(!marked(&rt, id), "nothing shows before the list answers");
    // The list as the vault now holds it; the watch has said nothing.
    answer_list(
        &mut rt,
        case_listing()["result"]["rows"].as_array().unwrap().clone(),
    );
    assert!(marked(&rt, id));
    wait(&mut rt, "the row shows the mark", |rt| {
        marks_drawn(rt) > drawn
    });
    assert_eq!(writes().len(), 1, "nothing is sent again");
}

/// A pointer held on the button while the row's synced value changes, or
/// while the row comes to be kept here, so the button turns to Share, is
/// released on no button. A fresh press after acts on the row as it is.
#[test]
fn a_held_press_never_acts_on_a_row_that_changed_under_it() {
    let case = case("key.set_synced");
    let id = case["params"]["credential_id"].as_str().unwrap();
    let mut rt = window(rows_for(&case, 1));
    answer_sync(&mut rt, Some(true));
    let button = open(&mut rt, id);
    hold(&mut rt, &button, |rt| relist(rt, rows_for(&case, 2)));
    assert!(!question_open(&rt), "the held press opened the question");
    assert!(writes().is_empty());

    let mut kept = rows_for(&case, 2);
    for row in &mut kept {
        if row["id"] == id {
            row["this_computer_only"] = json!(true);
        }
    }
    hold(&mut rt, &button, |rt| relist(rt, kept));
    assert!(!question_open(&rt));
    assert!(
        writes().is_empty(),
        "the held press shared the key it was pressed to keep here"
    );

    // Pressed afresh, the button shares the key as the list now shows it.
    press(&mut rt, &button);
    wait(&mut rt, "a fresh press sends", |_| writes().len() == 1);
    assert_eq!(writes()[0]["params"]["this_computer_only"], json!(false));
}

/// The question answered after the key's synced value changed, or after
/// the vault's settings changed, sends nothing. Asked again over the row
/// and setting as they are, it sends the change with the values listed now.
#[test]
fn a_question_left_open_across_a_change_sends_nothing() {
    let case = case("key.set_synced");
    let id = case["params"]["credential_id"].as_str().unwrap();
    let mut rt = window(rows_for(&case, 1));
    answer_sync(&mut rt, Some(true));
    let button = open(&mut rt, id);
    press(&mut rt, &button);
    wait(&mut rt, "the question opens", question_open);
    assert!(super::super::words(
        &rt,
        "Your other computers delete their copies the next time they sync."
    ));
    assert!(!super::super::words(
        &rt,
        "Its copies on Laptop are deleted."
    ));
    relist(&mut rt, rows_for(&case, 2));
    press(&mut rt, CONFIRM);
    rt.frame(0.);
    assert!(writes().is_empty(), "a question over an old row sent");

    press(&mut rt, &button);
    wait(&mut rt, "the question opens again", question_open);
    vault_settings_changed(&mut rt);
    later(&mut rt);
    press(&mut rt, CONFIRM);
    rt.frame(0.);
    assert!(writes().is_empty(), "a question over an old setting sent");
    wait(
        &mut rt,
        "the button goes until the setting is read again",
        |rt| rect_of(rt, &button).is_none(),
    );

    answer_sync(&mut rt, Some(true));
    press(&mut rt, &button);
    wait(
        &mut rt,
        "the question opens over the setting read again",
        question_open,
    );
    later(&mut rt);
    press(&mut rt, CONFIRM);
    wait(&mut rt, "Keep only here sends", |_| writes().len() == 1);
    let mut expected = case["params"].clone();
    expected["items"][0]["version"] = json!(2);
    assert_eq!(writes()[0]["params"], expected);
}

/// With Sign-ins & keys alone in sight, a change to the vault's settings
/// made while the read is on its way sets that read aside: its answer
/// enables nothing, and one more read, asked once it lands, does.
#[test]
fn a_settings_change_during_the_read_sets_it_aside_and_reads_once_more() {
    let case = case("key.set_synced");
    let id = case["params"]["credential_id"].as_str().unwrap();
    let mut rt = window(rows_for(&case, 1));
    let first = asks(&rt);
    assert_eq!(first.len(), 1, "the place asks once");
    let key = detail::keep_key(1, &listing(id, &rt));
    let opened = listing(id, &rt);
    rt.update(move |s, _| {
        assert!(s.panes.sign_ins.vault.open_row(opened.id.as_str()));
        s.panes.sign_ins.opened_in = Some(opened);
    });
    vault_settings_changed(&mut rt);
    for _ in 0..3 {
        rt.frame(1. / 60.);
    }
    assert_eq!(asks(&rt), first, "no second read while the first is out");
    answer_sync_at(&mut rt, first[0], Some(true));
    for _ in 0..3 {
        rt.frame(1. / 60.);
    }
    assert!(
        rect_of(&rt, &key).is_none(),
        "an answer set aside enabled the button"
    );
    let asked = asks(&rt);
    assert_eq!(asked.len(), 2, "one more read once the first landed");
    assert_ne!(asked[1], first[0]);
    answer_sync(&mut rt, Some(true));
    wait(&mut rt, "the button shows", |rt| {
        rect_of(rt, &key).is_some()
    });
}

/// Leaving the place sets the read aside, and an answer to it arriving
/// after enables nothing; opening the place again reads once more.
#[test]
fn leaving_the_place_sets_the_read_aside_and_opening_it_reads_again() {
    let case = case("key.set_synced");
    let id = case["params"]["credential_id"].as_str().unwrap();
    let mut rt = window(rows_for(&case, 1));
    let first = asks(&rt);
    rt.update(|s, _| s.show_view_keyed(crate::views::COMPUTERS_PLACE));
    for _ in 0..3 {
        rt.frame(1. / 60.);
    }
    answer_sync_at(&mut rt, first[0], Some(true));
    assert_eq!(
        rt.state.panes.sign_ins.sync.value(),
        None,
        "a late answer was kept"
    );
    rt.update(|s, _| s.show_view_keyed(TITLE));
    wait(&mut rt, "the place asks again", |rt| asks(rt).len() == 2);
    answer_sync(&mut rt, Some(true));
    open(&mut rt, id);
}

/// A change to the vault's settings that the app has taken in counts at
/// once: a press handled before the place's next poll finds the sync
/// setting unproven, so a question answered in the same moment sends
/// nothing.
#[test]
fn a_settings_change_counts_before_the_next_poll() {
    let case = case("key.set_synced");
    let mut rt = window(rows_for(&case, 1));
    answer_sync(&mut rt, Some(true));
    assert!(sync_setting::on(&rt.state));
    let event = alfonso_core::wire::settings::decode_watch(
        &serde_json::to_vec(&json!({
            "event": "change", "module_id": "claustrum", "status": "adopted",
        }))
        .unwrap(),
    )
    .unwrap()
    .unwrap();
    rt.update(move |s, _| {
        crate::source::settings_reads::take_watch(&mut s.data, event);
        assert!(
            !sync_setting::on(s),
            "the setting read before the change still counted"
        );
    });
}

/// The read on its way keeps the one slot until its own answer comes: read
/// A is out when the connection is replaced, so read B goes out; A's late
/// answer frees nothing and enables nothing, and a settings change while B
/// is out asks for no read C until B answers.
#[test]
fn only_the_outstanding_reads_own_answer_frees_the_slot() {
    let case = case("key.set_synced");
    let id = case["params"]["credential_id"].as_str().unwrap();
    let mut rt = window(rows_for(&case, 1));
    let a = asks(&rt);
    assert_eq!(a.len(), 1, "read A is out");
    rt.update(|s, _| sync_setting::connection_replaced(s));
    wait(&mut rt, "read B goes out over the new connection", |rt| {
        asks(rt).len() == 2
    });
    let b = asks(&rt)[1];
    answer_sync_at(&mut rt, a[0], Some(true));
    for _ in 0..3 {
        rt.frame(1. / 60.);
    }
    assert_eq!(asks(&rt).len(), 2, "A's late answer freed B's slot");
    assert_eq!(
        rt.state.panes.sign_ins.sync.value(),
        None,
        "A's answer counted"
    );
    vault_settings_changed(&mut rt);
    for _ in 0..3 {
        rt.frame(1. / 60.);
    }
    assert_eq!(asks(&rt).len(), 2, "read C went out while B was");
    answer_sync_at(&mut rt, b, Some(true));
    wait(&mut rt, "read C goes out once B answered", |rt| {
        asks(rt).len() == 3
    });
    assert_eq!(
        rt.state.panes.sign_ins.sync.value(),
        None,
        "B's answer counted"
    );
    answer_sync(&mut rt, Some(true));
    open(&mut rt, id);
}

/// A question opened while one read proved keys and secrets sync loses its
/// authority when that read is set aside, even when the next read says
/// sync is on again: its Keep only here sends nothing. Opened afresh, the
/// question's Keep only here sends the change once.
#[test]
fn a_question_never_regains_authority_from_a_later_read() {
    let case = case("key.set_synced");
    let id = case["params"]["credential_id"].as_str().unwrap();
    let mut rt = window(rows_for(&case, 1));
    answer_sync(&mut rt, Some(true));
    let button = open(&mut rt, id);
    press(&mut rt, &button);
    wait(&mut rt, "the question opens", question_open);
    vault_settings_changed(&mut rt);
    wait(&mut rt, "the setting is read again", |rt| {
        asks(rt).len() == 2
    });
    answer_sync(&mut rt, Some(true));
    assert!(sync_setting::on(&rt.state), "the new read says sync is on");
    assert!(question_open(&rt), "the old question is still open");
    press(&mut rt, CONFIRM);
    rt.frame(0.);
    assert!(writes().is_empty(), "the old question sent");

    press(&mut rt, &button);
    wait(&mut rt, "the question opens afresh", question_open);
    later(&mut rt);
    press(&mut rt, CONFIRM);
    wait(&mut rt, "Keep only here sends", |_| writes().len() == 1);
    assert_eq!(writes()[0]["params"], case["params"]);
    for _ in 0..3 {
        rt.frame(1. / 60.);
    }
    assert_eq!(writes().len(), 1, "sent once");
}
