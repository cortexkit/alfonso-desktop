use alfonso_core::gate::{Gate, Operation, Press as GatePress};
use subc_client_rs::{PermissionStatusRow, PermissionStatusState as Said};

use super::*;
use wire::RequestAnswer;

fn modern() -> Runtime<App> {
    let mut rt = window((1280., 900.));
    on_page(&mut rt);
    rt.update(|s, _| {
        s.data.permission_setup.show_requests();
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 2);
    crate::gate::take_authorized();
    rt
}

fn try_press(rt: &mut Runtime<App>, row: &VerifiedRow, kind: GatePress) {
    let row = row.clone();
    rt.update(move |s, tx| {
        let window = s.windows.id_of(tx.window_key());
        super::super::request::start(s, row, 1, window, "turn-on", kind);
    });
}

fn request(rt: &mut Runtime<App>, row: &VerifiedRow) -> u64 {
    try_press(rt, row, GatePress::Direct);
    let (call, serial) = only(rt);
    assert_eq!(call, Call::Request(serial, row.clone()));
    assert_eq!(
        crate::gate::take_authorized(),
        [Operation::permission_request(row, 1)]
    );
    serial
}

fn said(rt: &mut Runtime<App>, serial: u64, row: &VerifiedRow, state: Said, relaunch: bool) {
    let reply: PermissionStatusRow = serde_json::from_value(serde_json::json!({
        "feature": row.feature,
        "permission": row.permission,
        "state": state,
        "relaunch_required": relaunch,
    }))
    .unwrap();
    answer(rt, Answer::Requested(serial, RequestAnswer::State(reply)));
}

#[test]
fn permission_request_sends_one_exact_pair_per_gated_press() {
    let mut rt = modern();
    for (feature, at) in [
        (Feature::ComputerUse, 1),
        (Feature::Calendar, 0),
        (Feature::Reminders, 0),
        (Feature::Contacts, 0),
    ] {
        let row = pressed_row(&rt, feature, at);
        let serial = request(&mut rt, &row);
        try_press(&mut rt, &row, GatePress::Direct);
        assert!(
            calls(&mut rt).is_empty(),
            "the first press is still on its way"
        );
        said(
            &mut rt,
            serial,
            &row,
            Said::Granted,
            feature == Feature::ComputerUse,
        );
        assert!(calls(&mut rt).is_empty(), "a grant never opens a guide");
        assert_eq!(
            state(&rt, feature, at),
            if feature == Feature::ComputerUse {
                State::AfterRestart
            } else {
                State::Allowed
            }
        );
    }
    assert!(take_opened().is_empty());
}

#[test]
fn permission_request_followup_reads_the_third_answer_with_or_without_a_focus_return() {
    for returns in [true, false] {
        let mut rt = modern();
        let row = pressed_row(&rt, Feature::Contacts, 0);
        let serial = request(&mut rt, &row);
        said(&mut rt, serial, &row, Said::NotRequested, false);
        assert!(calls(&mut rt).is_empty());

        for reply in [Said::NotRequested, Said::NotRequested, Said::Granted] {
            let sent = if returns && reply == Said::NotRequested {
                back_from_settings(&mut rt);
                let all = calls(&mut rt);
                let [Call::Check(read), follow] = all.as_slice() else {
                    panic!("{all:?}");
                };
                answer(&mut rt, Answer::Read(*read, Ok(checked())));
                follow.clone()
            } else {
                pass(&mut rt, 3.);
                assert!(calls(&mut rt).is_empty(), "the cadence isn't due yet");
                pass(&mut rt, 1.);
                only(&mut rt).0
            };
            let Call::Followup(serial, exact) = sent else {
                panic!("{sent:?}");
            };
            assert_eq!(exact, row);
            said(&mut rt, serial, &row, reply, false);
            assert!(
                calls(&mut rt).is_empty(),
                "a reply cannot fire another call"
            );
        }
        assert_eq!(state(&rt, Feature::Contacts, 0), State::Allowed);
        assert!(
            rt.elements()
                .iter()
                .any(|e| { !e.exiting && e.label.as_deref() == Some("Contacts, Allowed") })
        );
        pass(&mut rt, 8.);
        assert!(calls(&mut rt).is_empty(), "a grant ends the follow-up");
        assert!(crate::gate::take_authorized().is_empty(), "no new press");
        assert!(take_opened().is_empty());
    }
}

fn pass(rt: &mut Runtime<App>, seconds: f64) {
    rt.frame(seconds);
    settle(rt, 3);
}

#[test]
fn permission_request_check_again_reads_the_pending_answer_and_keeps_it_over_unknown() {
    let mut rt = modern();
    let row = pressed_row(&rt, Feature::Contacts, 0);
    let serial = request(&mut rt, &row);
    said(&mut rt, serial, &row, Said::NotRequested, false);
    rt.update(check_again);
    let sent = calls(&mut rt);
    let [Call::Check(read), Call::Followup(next, exact)] = sent.as_slice() else {
        panic!("{sent:?}")
    };
    assert_eq!(exact, &row);
    said(&mut rt, *next, &row, Said::Granted, false);
    answer(&mut rt, Answer::Read(*read, Ok(checked())));
    assert_eq!(state(&rt, Feature::Contacts, 0), State::Allowed);

    back_from_settings(&mut rt);
    let (call, serial) = only(&mut rt);
    assert_eq!(call, Call::Check(serial));
    answer(&mut rt, Answer::Read(serial, Ok(checked())));
    assert_eq!(
        state(&rt, Feature::Contacts, 0),
        State::Allowed,
        "a newer unknown is not a new state"
    );
    assert!(take_opened().is_empty());
}

#[test]
fn permission_request_an_old_module_falls_back_in_the_same_press() {
    let mut rt = modern();
    let row = pressed_row(&rt, Feature::Calendar, 0);
    let serial = request(&mut rt, &row);
    answer(
        &mut rt,
        Answer::Requested(serial, RequestAnswer::Unsupported),
    );
    assert_eq!(only(&mut rt), (Call::Resolve(serial, row.clone()), serial));
    answer(&mut rt, Answer::File(serial, Err(NoFile::Failed)));

    let other = pressed_row(&rt, Feature::Reminders, 0);
    let expected = other.clone();
    rt.update(move |s, tx| press(s, other, To::Settings, tx));
    let (call, serial) = only(&mut rt);
    assert_eq!(
        call,
        Call::Resolve(serial, expected),
        "no second compatibility probe"
    );
}

#[test]
fn permission_request_gate_refuses_a_stale_or_nonhuman_press() {
    let mut rt = modern();
    let row = pressed_row(&rt, Feature::Calendar, 0);
    for kind in [GatePress::Refused, GatePress::Assistive] {
        try_press(&mut rt, &row, kind);
        assert!(calls(&mut rt).is_empty());
        assert!(crate::gate::take_authorized().is_empty());
    }
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::just_activated(crate::gate::now(s)));
    try_press(&mut rt, &row, GatePress::Direct);
    assert!(
        calls(&mut rt).is_empty(),
        "the window gate enforces its dwell"
    );
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    let serial = request(&mut rt, &row);
    said(&mut rt, serial, &row, Said::Granted, false);
    try_press(&mut rt, &row, GatePress::Direct);
    assert!(
        calls(&mut rt).is_empty(),
        "the old control no longer names a live request"
    );
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn permission_request_followup_stops_at_the_limit_and_lets_the_person_ask_again() {
    let mut rt = modern();
    let row = pressed_row(&rt, Feature::Contacts, 0);
    let serial = request(&mut rt, &row);
    said(&mut rt, serial, &row, Said::NotRequested, false);
    pass(&mut rt, 109.);
    let (call, next) = only(&mut rt);
    assert_eq!(call, Call::Followup(next, row.clone()));
    said(&mut rt, next, &row, Said::NotRequested, false);
    pass(&mut rt, 1.);
    assert_eq!(state(&rt, Feature::Contacts, 0), State::CheckedWhenUsed);
    assert!(calls(&mut rt).is_empty());
    back_from_settings(&mut rt);
    let (call, serial) = only(&mut rt);
    assert_eq!(call, Call::Check(serial));
    answer(&mut rt, Answer::Read(serial, Ok(checked())));
    rt.update(check_again);
    let (call, serial) = only(&mut rt);
    assert_eq!(call, Call::Check(serial));
    assert_eq!(pressed_row(&rt, Feature::Contacts, 0), row);
}

#[test]
fn permission_request_followup_does_not_reach_a_restarted_process() {
    let mut rt = modern();
    let row = pressed_row(&rt, Feature::Contacts, 0);
    let serial = request(&mut rt, &row);
    back_from_settings(&mut rt);
    let (call, read) = only(&mut rt);
    assert_eq!(call, Call::Check(read));
    said(&mut rt, serial, &row, Said::NotRequested, false);
    let inventory = serde_json::from_value(serde_json::json!({
        "op": "permission.setup_inventory",
        "modules": [{"module_id": "cerebellum", "target": {"incarnation": "sample", "spawn": 2},
            "rows": [{"feature": row.feature, "permission": row.permission,
                "program": row.program, "install_id": row.program.as_str()}]}],
    }))
    .unwrap();
    answer(&mut rt, Answer::Read(read, Ok(Reading::listed(inventory))));
    pass(&mut rt, 5.);
    assert!(calls(&mut rt).is_empty());
    assert!(!held(&rt).contains(&row));
}

#[test]
fn permission_request_screen_recording_follows_up_with_status_only() {
    let mut rt = modern();
    let row = pressed_row(&rt, Feature::ComputerUse, 1);
    let serial = request(&mut rt, &row);
    said(&mut rt, serial, &row, Said::NotRequested, false);
    assert_eq!(only(&mut rt).0, Call::Resolve(serial, row));
    answer(&mut rt, Answer::File(serial, Err(NoFile::Failed)));
    pass(&mut rt, 4.);
    let (call, serial) = only(&mut rt);
    assert_eq!(call, Call::Check(serial));
    let granted = scenes::reading(&scenes::usual("granted"));
    answer(&mut rt, Answer::Read(serial, Ok(granted)));
    assert_eq!(state(&rt, Feature::ComputerUse, 1), State::Allowed);
    pass(&mut rt, 8.);
    assert!(calls(&mut rt).is_empty());
}
