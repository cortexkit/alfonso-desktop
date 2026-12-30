use super::*;
use crate::wire::outbox::{SendState, new_sent};

const AT: Now = Now {
    steady: 100,
    real: 1_797_940_800_000,
};

fn waiting(id: &str) -> Sent {
    let key = ("broca".into(), "alfonso:head".into());
    let mut sent = new_sent(
        "clio",
        &key,
        "And the hour before that?".into(),
        vec![],
        AT.real,
        false,
        None,
    );
    sent.state = SendState::Taken;
    sent.id = id.into();
    sent
}

fn begin(sent: &Sent, edit: bool) -> (Withdrawal, WriteId, Vec<u8>) {
    let (trial, changes) = Withdrawal::begin(sent, edit, AT).expect("admitted waiting message");
    let [Step::Save(write, bytes)] = &changes[..] else {
        panic!("expected only storage, got {changes:?}")
    };
    (trial, *write, bytes.clone())
}

fn ask(id: &str, edit: bool) -> (Withdrawal, RequestId) {
    let (mut trial, write, _) = begin(&waiting(id), edit);
    let actions = trial.saved(write, true, AT);
    let [Step::Ask(request)] = &actions[..] else {
        panic!("expected only withdrawal, got {actions:?}")
    };
    assert!(trial.may_dispatch(request, AT));
    (trial, request.number)
}

#[test]
fn only_the_requested_id_in_gone_hands_back_a_draft() {
    let gone = fixture!("phone-chat-take-back-v2/02-gone.json");
    for edit in [true, false] {
        let (mut trial, number) = ask("c-1", edit);
        let mut steps = trial.answered(number, Outcome::Answered(gone.into()), AT);
        if edit {
            let [Step::Save(write, confirmed)] = &steps[..] else {
                panic!("expected a durable confirmation, got {steps:?}")
            };
            let sent = waiting("c-1");
            let (_, restored) = Withdrawal::resume(&sent, true, confirmed.clone(), AT).unwrap();
            assert!(
                matches!(restored[..], [Step::ReturnToDraft]),
                "{restored:?}"
            );
            assert!(Withdrawal::resume(&sent, false, confirmed.clone(), AT).is_none());
            steps = trial.saved(*write, true, AT);
        }
        assert!(
            matches!(
                (edit, &steps[..]),
                (true, [Step::ReturnToDraft]) | (false, [Step::Removed])
            ),
            "{steps:?}"
        );
        let (mut trial, number) = ask("other", edit);
        assert!(
            trial
                .answered(number, Outcome::Answered(gone.into()), AT)
                .is_empty()
        );
    }
}

#[test]
fn no_stays_reply_returns_the_words_even_if_its_reason_is_new() {
    for edit in [true, false] {
        for (raw, expected) in [
            (
                fixture!("phone-chat-take-back-v2/05-unavailable.json"),
                "wait",
            ),
            (
                fixture!("phone-chat-take-back-v2/06-unsupported.json"),
                "unsupported",
            ),
            (
                fixture!("phone-chat-take-back-v2/07-unknown.json"),
                "unknown",
            ),
            (
                fixture!("phone-chat-take-back-v2/08-delivered.json"),
                "delivered",
            ),
            (r#"{"result":{"gone":[],"stays":{"c-2":"new"}}}"#, "unknown"),
        ] {
            let (mut trial, number) = ask("c-2", edit);
            let steps = trial.answered(number, Outcome::Answered(raw.into()), AT);
            assert!(
                matches!(
                    (expected, &steps[..]),
                    ("wait", [Step::StillWaiting])
                        | ("unsupported", [Step::Unsupported])
                        | ("delivered", [Step::Delivered])
                        | ("unknown", [])
                ),
                "{expected} {steps:?}"
            );
        }
    }
}

#[test]
fn a_lost_reply_is_checked_again_after_restart_without_a_second_send() {
    let sent = waiting("c-1");
    let (mut trial, write, bytes) = begin(&sent, true);
    let [Step::Ask(request)] = &trial.saved(write, true, AT)[..] else {
        panic!()
    };
    assert!(
        trial
            .answered(request.number, Outcome::Unknown, AT)
            .is_empty()
    );
    let at = trial.wake_at().unwrap();
    assert!(at > AT.steady);
    let later = Now {
        steady: at,
        real: AT.real + at - AT.steady,
    };
    assert!(matches!(trial.tick(later)[..], [Step::Ask(_)]));
    let mut other = sent.clone();
    other.session.push('2');
    assert!(Withdrawal::resume(&other, true, bytes.clone(), later).is_none());
    assert!(Withdrawal::resume(&sent, false, bytes.clone(), later).is_none());
    let (mut trial, steps) = Withdrawal::resume(&sent, true, bytes, later).unwrap();
    let [Step::Ask(again)] = &steps[..] else {
        panic!("{steps:?}")
    };
    let reply = fixture!("phone-chat-take-back-v2/03-asked-again.json");
    let steps = trial.answered(again.number, Outcome::Answered(reply.into()), later);
    let [Step::Save(write, _)] = steps[..] else {
        panic!("{steps:?}")
    };
    let steps = trial.saved(write, true, later);
    assert!(matches!(steps[..], [Step::ReturnToDraft]), "{steps:?}");
}

#[test]
fn failed_storage_blocks_the_request_and_the_watch_can_win_the_race() {
    let (mut trial, write, _) = begin(&waiting("c-1"), true);
    assert!(matches!(
        trial.saved(write, false, AT)[..],
        [Step::NotSaved]
    ));
    for observed in [Shows::TakenBack, Shows::Arrived] {
        let (mut trial, _) = ask("c-1", true);
        let mut steps = trial.observed(observed.clone(), AT);
        if let [Step::Save(write, _)] = steps[..] {
            steps = trial.saved(write, true, AT);
        }
        assert!(
            matches!(
                (observed, &steps[..]),
                (Shows::TakenBack, [Step::ReturnToDraft]) | (Shows::Arrived, [Step::Delivered])
            ),
            "{steps:?}"
        );
    }
}

#[test]
fn a_refusal_is_not_a_confirmed_edit() {
    for shows in [
        Shows::Unknown,
        Shows::read("refused", &serde_json::Map::new()),
    ] {
        let (mut trial, _) = ask("c-1", true);
        let mut steps = trial.observed(shows, AT);
        if let [Step::Save(write, _)] = steps[..] {
            steps = trial.saved(write, true, AT);
        }
        assert!(
            !steps.iter().any(|step| matches!(step, Step::ReturnToDraft)),
            "{steps:?}"
        );
    }
}
