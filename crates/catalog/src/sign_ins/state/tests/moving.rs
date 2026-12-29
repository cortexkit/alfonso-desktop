//! Letting another computer keep a sign-in, from the press to the list that
//! bears it out: one press sends the one recorded call, and after every
//! answer, and after one that was lost, the list decides.

use subc_client_rs::CallError;

use super::*;
use crate::sign_ins::moving::{MOVE_OP, STOP_OP};
use crate::wire::connectors::moving::Refusal;

const WORK: &str = "oauth:work";
const THERE: &str = "fed-computer:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const ELSEWHERE: &str = "fed-computer:cccccccccccccccccccccccccccccccc";

fn samples() -> Value {
    serde_json::from_str(fixture!("login-move-v1-pretag/vectors.json")).unwrap()
}

fn case(name: &str) -> Value {
    samples()["operator_op"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == name)
        .unwrap_or_else(|| panic!("no case {name}"))
        .clone()
}

fn on_its_way() -> Value {
    samples()["connectors_list_row"].clone()
}

fn kept_here() -> Value {
    let mut row = on_its_way();
    row.as_object_mut().unwrap().remove("moving");
    row
}

fn kept_on(home: &str) -> Value {
    let mut row = kept_here();
    row["home_computer"] = json!(home);
    row["incarnation"] = json!("00000000000000000000000000000009");
    row
}

fn listed(row: Value) -> Route {
    let mut route = Route::new();
    route.list(vec![row]);
    route.providers();
    assert!(route.state.open_row(WORK));
    route
}

fn press_move(route: &mut Route) -> Option<WriteId> {
    let key = route.state.row_key(WORK).unwrap();
    route.action(Press::Direct, |s, i| s.press_move(&key, THERE, i))
}

fn press_stop(route: &mut Route) -> Option<WriteId> {
    let key = route.state.row_key(WORK).unwrap();
    route.action(Press::Direct, |s, i| s.press_stop_move(&key, i))
}

fn lists(route: &Route) -> usize {
    let is_list = |read: &&Read| read.kind == ReadKind::List;
    route.reads.iter().filter(is_list).count()
}

fn lose(route: &mut Route, id: WriteId) {
    let lost = CallError::OutcomeUnknown("lost reply".into());
    route
        .effects
        .extend(route.state.operator_reply(id, Err(&lost)));
    route.flush();
}

#[test]
fn a_move_pauses_plan_and_condition_changes_even_after_the_picker_opened() {
    let mut row = provider_row(WORK, "one", "operator");
    let mut route = listed(row.clone());
    let key = route.state.row_key(WORK).unwrap();
    assert!(route.state.open_plan_picker(&key));
    row["moving"] = on_its_way()["moving"].clone();
    route.notice();
    route.list(vec![row.clone()]);
    assert!(route.state.plan_picker_row().is_none());
    assert!(
        route
            .action(Press::Direct, |s, i| s.pick_plan(&key, None, i))
            .is_none()
    );
    let current = route.state.row_key(WORK).unwrap();
    assert!(!route.state.open_plan_picker(&current));

    row["condition"] = json!({"reason":"provider_verification_required","since_ms":7});
    route.notice();
    route.list(vec![row.clone()]);
    let clear = |route: &mut Route| {
        let current = route.state.row_key(WORK).unwrap();
        route.action(Press::Direct, |s, i| {
            s.press_row(&current, RowWrite::ClearCondition, i)
        })
    };
    assert!(clear(&mut route).is_none());
    assert!(route.writes.is_empty());
    row.as_object_mut().unwrap().remove("moving");
    route.notice();
    route.list(vec![row]);
    let write = clear(&mut route).expect("after a move stops, the condition can be cleared");
    let reads = lists(&route);
    route.operator_reply(write, refusal("credential_moving"));
    assert_eq!(lists(&route), reads + 1);
    assert!(!route.state.rows_writable());
    assert!(clear(&mut route).is_none());
    assert_eq!(route.writes.len(), 1);
}

#[test]
fn one_press_sends_the_recorded_call_once_and_the_list_says_it_moved() {
    let mut route = listed(kept_here());
    let sent = press_move(&mut route).expect("the press sends");
    assert_eq!(route.writes.len(), 1);
    assert_eq!(route.writes[0].1, WriteKind::Move);
    assert_eq!(
        route.writes[0].2,
        json!({"method": "operator.op", "params": case("moved")["params"]})
    );
    assert_eq!(
        press_move(&mut route),
        None,
        "it is on its way to the vault"
    );
    let step = route.state.move_under_way(WORK).unwrap();
    assert_eq!((step.to.as_str(), step.stops), (THERE, false));

    let before = lists(&route);
    route.operator_reply(sent, case("moved")["reply"].clone());
    assert_eq!(lists(&route), before + 1);
    assert!(
        route.state.move_under_way(WORK).is_some(),
        "until the list says so"
    );
    assert_eq!(press_move(&mut route), None);

    route.list(vec![kept_on(THERE)]);
    assert_eq!(route.state.move_under_way(WORK), None);
    let moved = MoveSaid::Moved { home: THERE.into() };
    assert_eq!(route.state.move_said(WORK), Some(&moved));
    route.notice();
    route.list(vec![kept_on(THERE)]);
    assert_eq!(route.state.move_said(WORK), Some(&moved), "until it closes");
    route.action(Press::Direct, |s, i| s.close(Close::Row, i));
    assert_eq!(route.state.move_said(WORK), None);
    assert_eq!(route.writes.len(), 1);
}

/// The gate is told the call and the computer it names, so a screen reader's
/// confirmation of one computer never moves the sign-in to another.
#[test]
fn a_confirmation_counts_for_the_computer_it_was_given_for() {
    let mut route = listed(kept_here());
    let key = route.state.row_key(WORK).unwrap();
    let press = |route: &mut Route, to: &str| {
        route.action(Press::Assistive, |s, i| s.press_move(&key, to, i))
    };
    assert_eq!(press(&mut route, THERE), None);
    route.confirm();
    assert_eq!(press(&mut route, ELSEWHERE), None);
    assert!(route.writes.is_empty());
    assert_eq!(press(&mut route, THERE), None);
    route.confirm();
    assert!(press(&mut route, THERE).is_some());
    assert_eq!(route.writes[0].2["params"]["to"], THERE);
}

#[test]
fn nothing_goes_for_a_key_a_copy_or_a_row_that_changed_since_it_was_drawn() {
    let mut a_key = kept_here();
    a_key["kind"] = json!("api_key");
    for row in [a_key, kept_on(ELSEWHERE), on_its_way()] {
        let mut route = listed(row);
        assert_eq!(press_move(&mut route), None);
        assert!(route.writes.is_empty());
    }
    let mut route = listed(kept_here());
    assert_eq!(press_stop(&mut route), None, "nothing to stop");
    let drawn = route.state.row_key(WORK).unwrap();
    let mut signed_in_again = kept_here();
    signed_in_again["incarnation"] = json!("00000000000000000000000000000008");
    route.notice();
    route.list(vec![signed_in_again]);
    let sent = route.action(Press::Direct, |s, i| s.press_move(&drawn, THERE, i));
    assert_eq!(sent, None);
}

/// The other computer can stay silent: the vault's row then says so, also
/// after the app starts again.
#[test]
fn a_silent_computer_leaves_it_on_its_way_and_stop_sends_the_recorded_call() {
    let mut route = listed(kept_here());
    let sent = press_move(&mut route).unwrap();
    route.operator_reply(sent, case("on_its_way")["reply"].clone());
    route.list(vec![on_its_way()]);
    assert_eq!(route.state.move_under_way(WORK), None);
    assert_eq!(route.state.move_said(WORK), None, "the row says it");

    let mut route = listed(on_its_way());
    let stop = press_stop(&mut route).expect("Stop sends");
    assert_eq!(route.writes.len(), 1);
    assert_eq!(
        route.writes[0].2,
        json!({"method": "operator.op", "params": case("stopped")["params"]})
    );
    assert!(route.state.move_under_way(WORK).unwrap().stops);
    assert_eq!(press_stop(&mut route), None);
    route.operator_reply(stop, case("stopped")["reply"].clone());
    route.list(vec![kept_here()]);
    assert_eq!(route.state.move_under_way(WORK), None);
    assert_eq!(route.state.move_said(WORK), None);
    assert_eq!(route.writes.len(), 1);
}

/// The vault answers a stop with how the sign-in stands, whatever was asked.
#[test]
fn a_stop_that_came_too_late_says_moved_and_one_without_an_answer_says_so() {
    let mut route = listed(on_its_way());
    let stop = press_stop(&mut route).unwrap();
    let mut answer = case("stopped")["reply"].clone();
    answer["state"] = json!("moved");
    route.operator_reply(stop, answer.clone());
    route.list(vec![kept_on(THERE)]);
    let moved = MoveSaid::Moved { home: THERE.into() };
    assert_eq!(route.state.move_said(WORK), Some(&moved));

    let mut route = listed(on_its_way());
    let stop = press_stop(&mut route).unwrap();
    answer["state"] = json!("moving");
    route.operator_reply(stop, answer);
    route.list(vec![on_its_way()]);
    assert_eq!(route.state.move_said(WORK), Some(&MoveSaid::NotStopped));
    route.notice();
    route.list(vec![kept_here()]);
    assert_eq!(
        route.state.move_said(WORK),
        None,
        "it was stopped after all"
    );
}

#[test]
fn a_lost_answer_is_read_back_and_never_sent_again() {
    let moved = Some(MoveSaid::Moved { home: THERE.into() });
    for (now, said) in [(kept_on(THERE), moved), (on_its_way(), None)] {
        let mut route = listed(kept_here());
        let sent = press_move(&mut route).unwrap();
        let before = lists(&route);
        lose(&mut route, sent);
        assert_eq!(lists(&route), before + 1);
        assert!(route.state.move_under_way(WORK).is_some());
        route.list(vec![now]);
        assert_eq!(route.state.move_under_way(WORK), None);
        assert_eq!(route.state.move_said(WORK), said.as_ref());
        assert_eq!(route.writes.len(), 1);
    }
    let mut route = listed(kept_here());
    let sent = press_move(&mut route).unwrap();
    lose(&mut route, sent);
    route.list(vec![kept_here()]);
    assert_eq!(
        route.state.move_said(WORK),
        Some(&MoveSaid::Unanswered(
            "The vault didn\u{2019}t answer in time.".into()
        ))
    );
    assert_eq!(route.writes.len(), 1);
    assert!(press_move(&mut route).is_some(), "a press of its own");
    assert_eq!(route.state.move_said(WORK), None);
}

/// A list asked for before the answer came says nothing about it.
#[test]
fn an_older_list_doesnt_end_the_wait() {
    let mut route = listed(kept_here());
    let sent = press_move(&mut route).unwrap();
    route.notice();
    let older = route.read(ReadKind::List);
    lose(&mut route, sent);
    route.reply(&older, json!({"result": {"rows": [kept_here()]}}));
    assert!(route.state.move_under_way(WORK).is_some());
    assert_eq!(route.state.move_said(WORK), None);
    route.list(vec![on_its_way()]);
    assert_eq!(route.state.move_under_way(WORK), None);
}

#[test]
fn a_connection_that_goes_before_the_answer_leaves_the_next_list_to_say() {
    let mut route = listed(kept_here());
    let sent = press_move(&mut route).unwrap();
    route.reconnect();
    route.operator_reply(sent, case("moved")["reply"].clone());
    assert!(route.state.move_under_way(WORK).is_some());
    route.list(vec![kept_on(THERE)]);
    assert_eq!(
        route.state.move_said(WORK),
        Some(&MoveSaid::Moved { home: THERE.into() })
    );
    assert_eq!(route.writes.len(), 1);
}

#[test]
fn a_refusal_is_kept_with_its_computer_and_reads_the_list_where_it_is_out_of_date() {
    for (name, reads_again) in [
        ("unknown_computer", false),
        ("older_vault", false),
        ("computer_away", false),
        ("declined", false),
        ("moved_already", true),
    ] {
        let mut route = listed(kept_here());
        let sent = press_move(&mut route).unwrap();
        let before = lists(&route);
        let reply = case(name)["reply"].clone();
        route.operator_reply(sent, reply.clone());
        assert_eq!(lists(&route), before + usize::from(reads_again), "{name}");
        let refused = MoveSaid::Refused {
            to: THERE.into(),
            refusal: Refusal {
                code: reply["error"]["code"].as_str().unwrap().into(),
                message: reply["error"]["message"].as_str().map(str::to_owned),
                check: None,
            },
        };
        assert_eq!(route.state.move_said(WORK), Some(&refused), "{name}");
        assert_eq!(route.state.move_under_way(WORK), None, "{name}");
        route.state.forget_move_refusal(WORK);
        assert_eq!(route.state.move_said(WORK), None, "{name}");
    }
    let mut route = listed(on_its_way());
    let stop = press_stop(&mut route).unwrap();
    let before = lists(&route);
    route.operator_reply(stop, case("nothing_to_stop")["reply"].clone());
    assert_eq!(lists(&route), before + 1);
    route.list(vec![kept_here()]);
    assert!(matches!(
        route.state.move_said(WORK),
        Some(MoveSaid::Refused { .. })
    ));
}

/// Another program can have made the move, or the other computer can take the
/// sign-in long after the press.
#[test]
fn a_sign_in_seen_on_its_way_that_arrives_says_so_once() {
    let mut route = listed(on_its_way());
    route.notice();
    route.list(vec![kept_on(THERE)]);
    assert_eq!(
        route.state.move_said(WORK),
        Some(&MoveSaid::Moved { home: THERE.into() })
    );
    assert!(route.writes.is_empty());
    route.action(Press::Direct, |s, i| s.close(Close::Place, i));
    route.effects.extend(route.state.open());
    route.flush();
    route.list(vec![kept_on(THERE)]);
    assert_eq!(route.state.move_said(WORK), None);
}

/// Opening another row closes this one.
#[test]
fn what_was_said_goes_when_another_row_opens() {
    let mut route = listed(on_its_way());
    let other = row("other", "ok");
    route.notice();
    route.list(vec![kept_on(THERE), other]);
    assert!(route.state.move_said(WORK).is_some());
    assert!(route.state.open_row(WORK));
    assert!(route.state.move_said(WORK).is_some());
    assert!(route.state.open_row("other"));
    assert_eq!(route.state.move_said(WORK), None);
}

#[test]
fn the_gate_is_told_each_call_by_its_own_name() {
    let mut route = listed(kept_here());
    let key = route.state.row_key(WORK).unwrap();
    route.action(Press::Assistive, |s, i| s.press_move(&key, THERE, i));
    let asked = route.gate.take_unconfirmed();
    assert_eq!(asked[0].kind, MOVE_OP);
    assert_eq!(
        (asked[0].target.as_str(), asked[0].choice.as_str()),
        (WORK, THERE)
    );

    let mut route = listed(on_its_way());
    let key = route.state.row_key(WORK).unwrap();
    route.action(Press::Assistive, |s, i| s.press_stop_move(&key, i));
    let asked = route.gate.take_unconfirmed();
    assert_eq!(asked[0].kind, STOP_OP);
    assert_eq!(
        (asked[0].target.as_str(), asked[0].choice.as_str()),
        (WORK, THERE)
    );
}
