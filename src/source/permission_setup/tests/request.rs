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
fn permission_request_on_focus_consumes_only_the_press_and_keeps_the_answer() {
    let mut rt = modern();
    back_from_settings(&mut rt);
    let (call, serial) = only(&mut rt);
    assert_eq!(call, Call::Check(serial), "focus alone cannot ask macOS");
    answer(&mut rt, Answer::Read(serial, Ok(checked())));

    let row = pressed_row(&rt, Feature::Calendar, 0);
    let serial = request(&mut rt, &row);
    said(&mut rt, serial, &row, Said::NotRequested, false);
    assert!(
        calls(&mut rt).is_empty(),
        "no follow-up from a reply or redraw"
    );
    back_from_settings(&mut rt);
    let sent = calls(&mut rt);
    let [Call::Check(read), Call::Request(next, exact)] = sent.as_slice() else {
        panic!("{sent:?}")
    };
    assert_eq!(exact, &row);
    said(&mut rt, *next, &row, Said::Granted, false);
    answer(&mut rt, Answer::Read(*read, Ok(checked())));
    assert_eq!(state(&rt, Feature::Calendar, 0), State::Allowed);

    back_from_settings(&mut rt);
    let (call, serial) = only(&mut rt);
    assert_eq!(call, Call::Check(serial));
    answer(&mut rt, Answer::Read(serial, Ok(checked())));
    assert_eq!(
        state(&rt, Feature::Calendar, 0),
        State::Allowed,
        "a newer unknown is not a new state"
    );
    let words = rt
        .elements()
        .into_iter()
        .any(|el| el.label.as_deref() == Some("Calendar, Allowed"));
    assert!(words, "the rebuilt row speaks the grant");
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
fn permission_request_never_rearms_from_the_focus_reply() {
    let mut rt = modern();
    let row = pressed_row(&rt, Feature::Contacts, 0);
    let serial = request(&mut rt, &row);
    said(&mut rt, serial, &row, Said::NotRequested, false);
    back_from_settings(&mut rt);
    let sent = calls(&mut rt);
    let [Call::Check(read), Call::Request(next, _)] = sent.as_slice() else {
        panic!("{sent:?}")
    };
    said(&mut rt, *next, &row, Said::NotRequested, false);
    answer(&mut rt, Answer::Read(*read, Ok(checked())));
    back_from_settings(&mut rt);
    let (call, serial) = only(&mut rt);
    assert_eq!(call, Call::Check(serial));
}
