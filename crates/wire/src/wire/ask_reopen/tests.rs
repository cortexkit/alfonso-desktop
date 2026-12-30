use super::*;
use crate::wire::{ask_keep, details};

macro_rules! recording {
    ($name:literal) => {
        serde_json::from_str::<Value>(include_str!(concat!(
            "../../../../../fixtures/ask-open-again-v1/",
            $name,
            ".json"
        )))
        .unwrap()
    };
}

fn body(recording: &Value) -> Vec<u8> {
    serde_json::to_vec(&recording["reply"]).unwrap()
}

#[test]
fn open_again_decodes_both_closed_reads_and_the_open_reads_and_lists() {
    let (page, errors) = details::details(&body(&recording!("closed-list"))).unwrap();
    assert!(errors.is_empty());
    let [row] = page.closed_asks.as_slice() else {
        panic!("expected one closed question")
    };
    assert_eq!(
        (row.revision, row.reopenable, row.reopen_blocked.as_deref()),
        (Some(1), Some(true), None)
    );
    let (closed, _) = asks::closed(&body(&recording!("get-closed")))
        .unwrap()
        .unwrap();
    assert_eq!(closed.id, row.id);
    assert!(closed.reopening.checks_parking());
    assert_eq!(closed.reopening.revision, Some(1));

    for (get, list, by_asker) in [
        (
            recording!("get-reopened"),
            recording!("pending-list"),
            false,
        ),
        (
            recording!("get-reopened-by-asker"),
            recording!("list-reopened-by-asker"),
            true,
        ),
    ] {
        let open = asks::open_reply(&body(&get)).unwrap().unwrap();
        let (listed, errors) = asks::pending(&body(&list)).unwrap();
        assert!(errors.is_empty());
        assert_eq!(open.ask.reopening, listed[0].ask.reopening);
        assert_eq!(open.revision, 2);
        assert!(open.ask.answer.is_none());
        let previous = open.ask.reopening.previous.unwrap();
        assert_eq!(previous.at, Some(20_000));
        assert_eq!(previous.by_asker, by_asker);
        assert!(previous.note.is_some());
    }

    let form = asks::open_reply(&body(&recording!("get-reopened-form")))
        .unwrap()
        .unwrap();
    assert_eq!(form.revision, 2);
    assert!(form.ask.reopening.previous.unwrap().answers.is_some());
    let form = form.ask.form.unwrap();
    assert_eq!(form.revision, 2);
    assert_eq!(form.questions[0].id, "label");
    assert_eq!(form.earlier[0].0.id, "label");
    assert_eq!(form.earlier[0].1.value, "Settings");
}

#[test]
fn parked_recording_reads_as_open_in_get_and_pending_list() {
    let open = asks::open_reply(&body(&recording!("get-parked")))
        .unwrap()
        .unwrap();
    let (listed, errors) = asks::pending(&body(&recording!("list-after-parking"))).unwrap();
    assert!(errors.is_empty());
    let row = listed
        .iter()
        .find(|row| row.ask.id == "ask-open-again-park")
        .unwrap();
    assert_eq!(open.ask.id, row.ask.id);
    assert_eq!(open.revision, 2);
    assert_eq!(row.revision, 2);
    assert_eq!(
        open.ask.kept.as_ref().and_then(|mark| mark.note.as_deref()),
        Some("After review")
    );
    assert_eq!(
        row.ask.kept.as_ref().and_then(|mark| mark.note.as_deref()),
        Some("After review")
    );
    assert_eq!(
        open.ask
            .reopening
            .previous
            .as_ref()
            .unwrap()
            .answer
            .as_deref(),
        Some("Settings")
    );
}

#[test]
fn open_again_reads_every_success_and_refusal() {
    for (recording, previous, answer) in [
        (
            recording!("reopen-answer"),
            Outcome::Answered,
            Some("Settings"),
        ),
        (
            recording!("reopen-asker-dismissal"),
            Outcome::Dismissed,
            None,
        ),
        (
            recording!("reopen-person-dismissal"),
            Outcome::Dismissed,
            None,
        ),
        (recording!("reopen-form"), Outcome::Answered, None),
        (
            recording!("reopen-silence"),
            Outcome::Default,
            Some("Keep the existing name"),
        ),
    ] {
        let reopened = outcome(Ok(body(&recording))).unwrap();
        assert_eq!(reopened.id, recording["request"]["params"]["id"]);
        assert_eq!(reopened.revision, 2);
        assert_eq!(reopened.previous.outcome, previous);
        assert_eq!(reopened.previous.answer.as_deref(), answer);
        let mut request = recording["request"]["params"].clone();
        request.as_object_mut().unwrap().remove("note");
        assert_eq!(params(&reopened.id, 1), request);
    }

    for (recording, expected) in [
        (recording!("refused-stale"), Refused::Revised),
        (recording!("refused-not-closed"), Refused::NotClosed),
        (
            recording!("refused-asker-gone"),
            Refused::Blocked(Some("asker_gone".into())),
        ),
        (recording!("refused-not-found"), Refused::Missing),
        (recording!("refused-not-user"), Refused::NotUser),
    ] {
        assert_eq!(recording["frame"], "error");
        let error = &recording["reply"];
        assert_eq!(
            refusal(error["code"].as_str().unwrap(), error.get("detail")),
            expected
        );
    }

    let late = recording!("refused-stale-answer");
    let request = &late["request"]["params"];
    assert_eq!(
        asks::checked_answer_params(request["requestID"].as_str().unwrap(), "Old tap", 1, 20_000),
        *request
    );
    assert!(
        asks::send_outcome(Op::CoreAskAnswer, Ok(body(&late)))
            .unwrap_err()
            .revised
    );
}

#[test]
fn parking_a_closed_question_names_its_revision_and_reads_the_mark() {
    let parked = recording!("park-closed");
    let keep = ask_keep::Keep::with_note("After review");
    assert_eq!(
        ask_keep::params_at("ask-open-again-park", &keep, Some(1)),
        parked["request"]["params"]
    );
    let mark = ask_keep::outcome(&keep, Ok(body(&parked)))
        .unwrap()
        .unwrap();
    assert_eq!(mark.note.as_deref(), Some("After review"));
    assert_eq!(
        ask_keep::params_at("ask-open-again-park", &ask_keep::Keep::Stop, Some(2)),
        json!({"id":"ask-open-again-park", "note":null, "revision":2})
    );
    for (recording, closed, revised) in [
        (recording!("park-refused-legacy"), true, false),
        (recording!("park-refused-stale"), false, true),
    ] {
        let error = &recording["reply"];
        let refused =
            ask_keep::refusal(&keep, error["code"].as_str().unwrap(), error.get("detail"));
        assert_eq!((refused.closed, refused.revised), (closed, revised));
    }
}
