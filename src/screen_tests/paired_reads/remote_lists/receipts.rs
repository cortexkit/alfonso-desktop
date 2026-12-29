//! A second list can win the same question id while a write is in flight.
//! Take the recorded reply from the connection before letting the dialog
//! poll it, so the order of the list and the reply is deterministic.

use super::*;
use alfonso_core::wire::snapshot::Update;

fn receive(w: &mut Paired, park: bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        w.rt.update(|s, _| {
            s.live
                .as_ref()
                .unwrap()
                .take(&mut s.data, &mut s.chat_files);
        });
        let data = &w.rt.state.data;
        if park && !data.keep_replies.is_empty() {
            assert_eq!(data.keep_replies.len(), 1);
            let mark = data.keep_replies[0]
                .result
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap();
            assert_eq!(mark.note.as_deref(), Some("Wait for QA."));
            return;
        }
        if !park && !data.ask_replies.is_empty() {
            assert_eq!(data.ask_replies.len(), 1);
            assert!(data.ask_replies[0].result.is_ok());
            return;
        }
        assert!(Instant::now() < deadline, "no recorded receipt");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn late_reply(park: bool, change: &str) {
    let id = if park {
        "ask-keep"
    } else {
        "ask-release-status"
    };
    let list = asks_of(&focus_agent(), "");
    let (mut w, workshop, shed) = two_computers(&json!({"result":[]}), &list);
    w.until("Shed's question", |rt| {
        rt.state.data.asks.computer_of(id) == Some(Some(SHED))
            && rt
                .state
                .model
                .asks
                .iter()
                .any(|q| q.id == id && q.kept.is_none())
    });
    w.rt.update(|s, _| {
        if park {
            assert!(s.keep_for_later(id.into(), Keep::with_note("Wait for QA."), None));
        } else {
            let sent = AskSend {
                ask: id.into(),
                edition: s.data.asks.edition_of(id),
                field: None,
                question: false,
                closes: true,
            };
            let params = asks::answer_params(id, "Yes, publish them.", 2000);
            assert!(s.send_ask(id, sent, PhotoSend::new(Op::CoreAskAnswer, params, vec![])));
        }
    });
    receive(&mut w, park);
    assert!(writes(&workshop).is_empty() && writes(&w.here).is_empty());
    let method = if park {
        "ask.keep_for_later"
    } else {
        "ask.persist_answer"
    };
    assert_eq!(writes(&shed), [(method.into(), id.into())]);
    w.rt.update(|s, tx| {
        let mut row = s.data.asks.listed_on(Some(SHED), id).unwrap().clone();
        if change != "unchanged" {
            row.ask.q = "Another question".into();
            let update = Update::All {
                rows: vec![row.clone()],
                at: None,
            };
            if change == "other computer" {
                s.data.asks.apply(update);
                assert_eq!(s.data.asks.computer_of(id), Some(None));
            } else {
                s.data.asks.apply_there(SHED, update);
                assert_eq!(s.data.asks.computer_of(id), Some(Some(SHED)));
            }
            *s.model.asks.iter_mut().find(|ask| ask.id == id).unwrap() = row.ask;
        }
        assert!(crate::panes::ask_dialog::poll(s, tx));
        assert!(s.data.keep_replies.is_empty() && s.data.ask_replies.is_empty());
        let held = s.model.asks.iter().find(|ask| ask.id == id);
        if change != "unchanged" {
            let current = held.expect("an old answer removed the replacement question");
            assert_eq!(current.q, "Another question");
            assert_eq!(
                current.kept, None,
                "an old Park marked the replacement question"
            );
            let listing = s.data.asks.waiting();
            let listed = listing.iter().find(|p| p.ask.id == id).unwrap();
            assert_eq!(listed.ask.q, current.q);
            assert_eq!(listed.ask.kept, None);
        } else if park {
            assert_eq!(
                held.unwrap().kept.as_ref().unwrap().note.as_deref(),
                Some("Wait for QA.")
            );
        } else {
            assert!(held.is_none());
        }
    });
}

#[test]
fn the_watch_can_bring_a_newer_park_note_before_the_old_reply() {
    let id = "ask-keep";
    let list = asks_of(&focus_agent(), "");
    let (mut w, workshop, shed) = two_computers(&json!({"result":[]}), &list);
    w.until("Shed's question", |rt| {
        rt.state.data.asks.computer_of(id) == Some(Some(SHED))
            && rt
                .state
                .model
                .asks
                .iter()
                .any(|q| q.id == id && q.kept.is_none())
    });
    w.rt.update(|s, _| assert!(s.keep_for_later(id.into(), Keep::with_note("Wait for QA."), None)));
    receive(&mut w, true);
    assert_eq!(writes(&shed), [("ask.keep_for_later".into(), id.into())]);
    assert!(writes(&workshop).is_empty() && writes(&w.here).is_empty());
    w.rt.update(|s, tx| {
        let newer = Some(alfonso_core::model::KeptForLater {
            at: Some(1_800_000_000_001),
            note: Some("Review on Monday.".into()),
        });
        let mut row = s.data.asks.listed_on(Some(SHED), id).unwrap().clone();
        row.ask.kept.clone_from(&newer);
        s.data.asks.apply_there(
            SHED,
            Update::All {
                rows: vec![row],
                at: None,
            },
        );
        s.model
            .asks
            .iter_mut()
            .find(|q| q.id == id)
            .unwrap()
            .kept
            .clone_from(&newer);
        assert!(crate::panes::ask_dialog::poll(s, tx));
        assert!(s.data.keep_replies.is_empty());
        assert_eq!(
            s.data.asks.listed_on(Some(SHED), id).unwrap().ask.kept,
            newer
        );
        assert_eq!(
            s.model.asks.iter().find(|q| q.id == id).unwrap().kept,
            newer
        );
    });
}

#[test]
fn the_original_question_accepts_its_own_receipt() {
    for park in [true, false] {
        late_reply(park, "unchanged");
    }
}

#[test]
fn a_park_receipt_does_not_follow_the_id_to_another_computer() {
    late_reply(true, "other computer");
}

#[test]
fn a_park_receipt_does_not_follow_the_id_to_another_question() {
    late_reply(true, "replaced");
}

#[test]
fn an_answer_receipt_does_not_follow_the_id_to_another_computer() {
    late_reply(false, "other computer");
}

#[test]
fn an_answer_receipt_does_not_follow_the_id_to_another_question() {
    late_reply(false, "replaced");
}
