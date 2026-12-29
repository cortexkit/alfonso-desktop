//! The lists each paired computer keeps of what waits on the person, read
//! beside this computer's: the asks, each going back to the computer that
//! listed it, and the artifacts, each read from the computer that listed it.

use alfonso_core::wire::Op;
use alfonso_core::wire::ask_keep::Keep;
use alfonso_core::wire::asks::{self, PhotoSend};

use super::remote_panes::{asks_of, fed, group, lists_artifacts, lists_asks, read_artifact};
use super::*;
use crate::source::AskSend;
use crate::source::reach::WritePlace;

mod dismiss;
mod history;
mod notes;
mod receipts;
mod relinked;
mod reopen;
mod routing;
mod windows;

/// The window starts watching each computer’s catalog as soon as it opens.
/// A test computer created without a catalog cannot add that watch afterwards.
fn hiring_computer() -> Arc<Recorder> {
    let shed = computer(&[]);
    shed.offer(&[
        Op::CoreChatHosts,
        Op::CoreAgentHire,
        Op::ProjectsEnumerate,
        Op::CoreAgentPersonaChoices,
    ]);
    let hosts = json_of(include_str!(
        "../../../fixtures/chat-hosts-v1-pretag/all-ready.json"
    ));
    shed.reply(Op::CoreChatHosts.name(), bytes(&json!({"result":hosts})));
    shed
}

/// The ids of the asks in a list reply, as Prefrontal names them.
fn ids(reply: &Value) -> Vec<String> {
    let (rows, _) = asks::pending(&bytes(reply)).expect("the pinned asks");
    rows.into_iter().map(|row| row.ask.id).collect()
}

/// Every write a computer was asked, by method and the ask it names.
fn writes(recorder: &Recorder) -> Vec<(String, String)> {
    recorder
        .asked()
        .into_iter()
        .filter(|asked| asked.write)
        .map(|asked| {
            let ask = asked.params["requestID"]
                .as_str()
                .or_else(|| asked.params["id"].as_str())
                .unwrap_or_default()
                .to_owned();
            (asked.method, ask)
        })
        .collect()
}

/// Makes `recorder` take an answer, a dismissal and a keep as Prefrontal's
/// recorded replies to the paired desktop take them.
fn takes_writes(recorder: &Recorder) {
    let agent = focus_agent();
    for (method, file) in [
        (
            "ask.persist_answer",
            include_str!("../../../fixtures/fed-app-reads-v1/ask.persist_answer.json"),
        ),
        (
            "ask.resolve_user_ask",
            include_str!("../../../fixtures/fed-app-reads-v1/ask.resolve_user_ask.json"),
        ),
        (
            "ask.resolve_user_ask_checked",
            include_str!("../../../fixtures/ask-dismiss-checked-v1/dismiss-never-edited-at-1.json"),
        ),
        (
            "ask.keep_for_later",
            include_str!("../../../fixtures/fed-app-reads-v1/ask.keep_for_later.json"),
        ),
    ] {
        recorder.reply(method, bytes(&fed(file, &agent, "")));
    }
}

/// A window whose focused Alfonso is held on Workshop, with Shed paired
/// too, each computer listing the asks it is given.
fn two_computers(
    workshop_asks: &Value,
    shed_asks: &Value,
) -> (Paired, Arc<Recorder>, Arc<Recorder>) {
    with_shed(workshop_asks, shed_asks, computer(&[]))
}

fn with_shed(
    workshop_asks: &Value,
    shed_asks: &Value,
    shed: Arc<Recorder>,
) -> (Paired, Arc<Recorder>, Arc<Recorder>) {
    let workshop = computer(&[&focus_agent()]);
    for recorder in [&workshop, &shed] {
        takes_writes(recorder);
    }
    lists_asks(&workshop, workshop_asks);
    lists_asks(&shed, shed_asks);
    let w = window_with(|s, agent| {
        place_elsewhere(
            s,
            agent,
            &[
                (WORKSHOP, WORKSHOP_BOX, Some(&workshop)),
                (SHED, SHED_BOX, Some(&shed)),
            ],
            (WORKSHOP_BOX, "Workshop"),
        );
    });
    (w, workshop, shed)
}

#[test]
fn the_asks_of_two_computers_are_listed_and_counted_together_once_each() {
    let agent = focus_agent();
    let there = asks_of(&agent, "w-");
    let mut shed_asks = asks_of(&agent, "s-");
    // Shed lists one of Workshop's asks too: it is one ask, listed once.
    let shared = there["result"][0].clone();
    shed_asks["result"].as_array_mut().unwrap().push(shared);
    let (mut w, _, _) = two_computers(&there, &shed_asks);
    let mut expected = ids(&there);
    expected.extend(ids(&shed_asks));
    expected.sort();
    expected.dedup();
    w.until("both computers' asks in the one list", |rt| {
        let mut held: Vec<String> = rt
            .state
            .model
            .asks
            .iter()
            .map(|ask| ask.id.clone())
            .collect();
        held.sort();
        held == expected
    });
    let model = &w.rt.state.model;
    let kept = model.asks.iter().filter(|ask| ask.kept.is_some()).count();
    assert_eq!(model.asks_total(), expected.len() - kept);
    // Each ask remembers the computer that listed it.
    let data = &w.rt.state.data;
    for id in ids(&shed_asks).iter().filter(|id| id.starts_with("s-")) {
        assert_eq!(data.asks.computer_of(id), Some(Some(SHED)), "{id}");
    }
    let shared = ids(&there)[0].clone();
    assert!(
        data.asks
            .computer_of(&shared)
            .is_some_and(|at| at.is_some())
    );
    assert_eq!(model.asks.iter().filter(|ask| ask.id == shared).count(), 1);
}

fn open_proposal(index: usize) -> (Paired, Arc<Recorder>, Arc<Recorder>, String) {
    use crate::dialog::{hire::scenes::sample, one_holder::By};
    use crate::panes::ask_dialog;
    use crate::screen_tests::rect_of;

    let mut list = sample("ask-list-open-proposals")["reply"].clone();
    list["result"][index]["askerAgentID"] = json!(focus_agent());
    let id = ids(&list)[index].clone();
    // The Alfonso is on Workshop now, but Shed holds this proposal.
    let (mut w, workshop, shed) = two_computers(&json!({"result": []}), &list);
    shed.reply(
        "ask.get",
        bytes(&sample("ask-answered-hire-started")["reply"]),
    );
    w.until("Shed's proposal", |rt| {
        rt.state
            .model
            .asks
            .iter()
            .any(|ask| ask.id == id && ask.hire.is_some())
    });
    assert_eq!(w.rt.state.data.asks.computer_of(&id), Some(Some(SHED)));
    w.rt.update(|s, _| {
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
        assert!(ask_dialog::open(s, By::Itself(s.windows.first_id()), &id));
    });
    w.until("the proposal's Decline button", |rt| {
        rect_of(rt, ask_dialog::proposal::DECLINE).is_some()
    });
    (w, workshop, shed, id)
}

#[test]
fn declining_a_proposal_answers_only_the_listing_computer() {
    use crate::panes::ask_dialog::proposal;
    use crate::screen_tests::rect_of;
    let (mut w, workshop, shed, id) = open_proposal(0);
    approvals::hit(&mut w, proposal::DECLINE, 0.);
    w.until("the reply field's Decline", |rt| {
        rect_of(rt, proposal::SEND_DECLINE).is_some()
    });
    assert!(writes(&shed).is_empty());
    approvals::hit(&mut w, proposal::SEND_DECLINE, 0.);
    w.until("Decline at Shed", |_| !writes(&shed).is_empty());
    assert_eq!(writes(&shed), [("ask.persist_answer".into(), id)]);
    assert_eq!(
        shed.asked().iter().find(|q| q.write).unwrap().params["answer"],
        "Decline"
    );
    assert!(writes(&w.here).is_empty() && writes(&workshop).is_empty());
}

#[test]
fn a_retire_proposal_sends_only_a_completed_hold_to_its_listing_computer() {
    use crate::screen_tests::rect_of;
    let (mut w, workshop, shed, id) = open_proposal(1);
    let [x, y, width, height] = rect_of(&w.rt, crate::dialog::details::HOLD).unwrap();
    let (x, y) = (x + width / 2., y + height / 2.);
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    w.rt.frame(0.);
    for _ in 0..29 {
        w.rt.frame(0.05);
    }
    assert!(writes(&shed).is_empty());
    for _ in 0..3 {
        w.rt.frame(0.05);
    }
    w.rt.pointer_up(x, y);
    w.until("Approve at Shed", |_| !writes(&shed).is_empty());
    assert_eq!(writes(&shed), [("ask.persist_answer".into(), id)]);
    assert_eq!(
        shed.asked().iter().find(|q| q.write).unwrap().params["answer"],
        "Approve"
    );
    assert!(writes(&w.here).is_empty() && writes(&workshop).is_empty());
}

#[test]
fn a_replaced_proposal_cannot_be_hired_by_a_queued_press() {
    use crate::panes::ask_dialog::proposal;
    use crate::screen_tests::rect_of;
    let (mut w, workshop, shed, id) = open_proposal(0);
    let button = rect_of(&w.rt, proposal::HIRE).unwrap();
    let mut list = crate::dialog::hire::scenes::sample("ask-list-open-proposals")["reply"].clone();
    list["result"][0]["askerAgentID"] = json!(focus_agent());
    list["result"][0]["hireDecision"]["name"] = json!("a-different-hire");
    let (rows, _) = asks::pending(&bytes(&list)).unwrap();
    let replacement = rows
        .iter()
        .find(|row| row.ask.id == id)
        .unwrap()
        .ask
        .clone();
    assert!(replacement.hire.is_some());
    w.rt.update(|s, _| {
        // Change the underlying list, not just its projection: a fleet
        // update in the next frame rebuilds the model from that list.
        assert!(s.data.asks.apply_there(
            SHED,
            alfonso_core::wire::snapshot::Update::All { rows, at: None }
        ));
        let ask = s.model.asks.iter_mut().find(|ask| ask.id == id).unwrap();
        assert_ne!(ask.hire, replacement.hire);
        ask.hire = replacement.hire;
    });
    crate::screen_tests::click(&mut w.rt, button);
    w.idle();
    for (name, recorder) in [("Shed", &shed), ("here", &w.here), ("Workshop", &workshop)] {
        assert_eq!(
            writes(recorder),
            Vec::new(),
            "a queued press sent an answer to {name}"
        );
    }
}

#[test]
fn a_hire_proposal_answers_and_reads_its_outcome_on_the_listing_computer() {
    use crate::panes::ask_dialog;
    use crate::screen_tests::rect_of;
    let (mut w, workshop, shed, id) = open_proposal(0);
    approvals::hit(&mut w, ask_dialog::proposal::HIRE, 0.);
    let calls = |on: &Recorder| {
        on.asked()
            .into_iter()
            .filter(|asked| asked.params["requestID"] == id)
            .map(|asked| (asked.method, asked.write, asked.params["answer"].clone()))
            .collect::<Vec<_>>()
    };
    w.until("the approved hire's outcome or a refusal", |rt| {
        calls(&shed).len() == 2 || rect_of(rt, "proposal-line").is_some()
    });
    assert!(calls(&w.here).is_empty());
    assert!(calls(&workshop).is_empty());
    assert_eq!(writes(&shed), [("ask.persist_answer".into(), id.clone())]);
    w.until("Shed's outcome read", |_| calls(&shed).len() == 2);
    assert_eq!(
        calls(&shed),
        [
            ("ask.persist_answer".into(), true, json!("Approve")),
            ("ask.get".into(), false, Value::Null),
        ]
    );
}

#[test]
fn an_answer_a_dismissal_and_a_keep_go_to_the_computer_that_listed_the_ask() {
    let agent = focus_agent();
    let (mut w, workshop, shed) = two_computers(&asks_of(&agent, "w-"), &asks_of(&agent, "s-"));
    let on_workshop = ids(&asks_of(&agent, "w-"))[0].clone();
    // One question takes one write at a time, so the keep is of another one.
    let shed_asks = ids(&asks_of(&agent, "s-"));
    let (on_shed, kept) = (shed_asks[0].clone(), shed_asks[1].clone());
    w.until("both computers' asks", |rt| {
        let held = |id: &str| rt.state.model.asks.iter().any(|ask| ask.id == id);
        held(&on_workshop) && held(&on_shed) && held(&kept)
    });
    assert!(matches!(
        w.rt.state.data.ask_place(&on_shed),
        WritePlace::Paired { fingerprint, .. } if fingerprint == SHED
    ));
    let (answer, dismiss, keep) = (on_shed.clone(), on_workshop.clone(), kept.clone());
    w.rt.update(move |s, _| {
        let send = |op, params| PhotoSend::new(op, params, Vec::new());
        let sent = |ask: &str, closes| AskSend {
            ask: ask.to_owned(),
            edition: s.data.asks.edition_of(ask),
            field: None,
            question: false,
            closes,
        };
        let answer_send = sent(&answer, true);
        let dismiss_send = sent(&dismiss, true);
        assert!(s.send_ask(
            &answer,
            answer_send,
            send(Op::CoreAskAnswer, asks::answer_params(&answer, "Yes", 1)),
        ));
        assert!(s.send_ask(
            &dismiss,
            dismiss_send,
            send(
                Op::CoreAskDismissChecked,
                asks::checked_dismiss_params(&dismiss, 1, 1),
            ),
        ));
        assert!(!s.keep_for_later(answer.clone(), Keep::Stop, None));
        assert!(s.keep_for_later(keep, Keep::Stop, None));
    });
    w.until("the three writes", |_| {
        writes(&shed).len() + writes(&workshop).len() >= 3
    });
    w.idle();
    let mut on_shed_writes = writes(&shed);
    on_shed_writes.sort();
    assert_eq!(
        on_shed_writes,
        [
            ("ask.keep_for_later".to_owned(), kept),
            ("ask.persist_answer".to_owned(), on_shed.clone()),
        ]
    );
    assert_eq!(
        writes(&workshop),
        [("ask.resolve_user_ask_checked".to_owned(), on_workshop)]
    );
    assert!(w.here.asked().iter().all(|asked| !asked.write));
}

#[test]
fn a_checked_park_or_unpark_stays_on_the_link_that_listed_the_question() {
    use crate::dialog::one_holder::By;
    use crate::panes::ask_dialog;
    use crate::screen_tests::rect_of;
    use crate::source::screen_reader::Recorder as Checks;
    use alfonso_core::gate::Gate;
    use alfonso_core::wire::snapshot::Update;
    use rune::accesskit::Action;
    use subc_client_rs::AppConfirmScreenReaderOutcome::Confirmed;

    const ID: &str = "ask-keep";
    for parked in [false, true] {
        for change in ["unchanged", "replaced", "listed here and withdrawn"] {
            let mut list = asks_of(&focus_agent(), "");
            let row = list["result"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|row| row["requestID"] == ID)
                .unwrap();
            if parked {
                row["kept_for_later"] = json!({"note":"Wait for QA.","at_ms":1800000000000_i64});
            }
            let (mut w, workshop, shed) = two_computers(&json!({"result":[]}), &list);
            w.until("Shed lists the question", |rt| {
                rt.state
                    .model
                    .asks
                    .iter()
                    .any(|ask| ask.id == ID && ask.kept.is_some() == parked)
            });
            let original = w.rt.state.data.ask_at(ID);
            assert!(
                matches!(&original.place, WritePlace::Paired { fingerprint, .. } if fingerprint == SHED)
            );
            w.rt.update(|s, _| {
                *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
                s.data.sign_ins_transport_epoch = Some(8);
                s.screen_reader.recorded = Some(Checks::new(8));
                assert!(ask_dialog::open(s, By::Itself(s.windows.first_id()), ID));
            });
            let button = if parked {
                "stop-keeping"
            } else {
                "keep-for-later-send"
            };
            if !parked {
                w.until("the Park button", |rt| {
                    rect_of(rt, "keep-for-later").is_some()
                });
                approvals::hit(&mut w, "keep-for-later", 0.);
            }
            w.until("the action to confirm", |rt| rect_of(rt, button).is_some());
            assert!(w.rt.accessibility_action(button, Action::Click, None));
            w.rt.frame(0.);
            let checks = w.rt.state.screen_reader.recorded.as_ref().unwrap();
            assert_eq!(checks.asks.len(), 1, "{change}, parked={parked}");
            assert!(!checks.asks[0].reuse);
            assert!(writes(&shed).is_empty());
            let replacement = computer(&[]);
            takes_writes(&replacement);
            lists_asks(&replacement, &list);
            match change {
                "replaced" => {
                    w.rt.update(|s, _| {
                        s.data.links.stand_in(
                            &[(WORKSHOP, WORKSHOP_BOX), (SHED, SHED_BOX)],
                            [
                                (WORKSHOP.to_owned(), Some(workshop.link())),
                                (SHED.to_owned(), Some(replacement.link())),
                            ],
                        )
                    });
                    w.until("same question, new link", |rt| {
                        let at = rt.state.data.ask_at(ID);
                        at != original && matches!(at.place, WritePlace::Paired {ref fingerprint, ..} if fingerprint == SHED)
                    });
                }
                "listed here and withdrawn" => {
                    let (rows, _) = asks::pending(&bytes(&list)).unwrap();
                    w.rt.update(|s, _| {
                        s.data.asks.apply(Update::All { rows, at: None });
                        assert_eq!(s.data.ask_place(ID), WritePlace::Here);
                        s.screen_reader.arrived(&s.data, &s.model);
                        s.data.asks.apply(Update::All {
                            rows: vec![],
                            at: None,
                        });
                        assert_eq!(s.data.ask_at(ID), original);
                        s.screen_reader.arrived(&s.data, &s.model);
                    });
                }
                _ => {}
            }
            w.idle();
            let now = crate::gate::now(&w.rt.state);
            let check = &mut w.rt.state.screen_reader.recorded.as_mut().unwrap().asks[0];
            let unchanged = change == "unchanged";
            assert_eq!(check.cancelled(), !unchanged, "{change}, parked={parked}");
            assert_eq!(check.answer(Confirmed { window_ms: 0 }, now), unchanged);
            if unchanged {
                w.until("one write at Shed", |_| !writes(&shed).is_empty());
            }
            w.idle();
            assert!(writes(&workshop).is_empty() && writes(&w.here).is_empty());
            assert!(writes(&replacement).is_empty());
            if unchanged {
                assert_eq!(writes(&shed), [("ask.keep_for_later".into(), ID.into())]);
                let request = shed.asked().into_iter().find(|call| call.write).unwrap();
                let params = if parked {
                    json!({"id":ID,"note":null})
                } else {
                    json!({"id":ID})
                };
                assert_eq!(request.params, params);
            } else {
                assert!(writes(&shed).is_empty());
            }
        }
    }
}

/// An answer in the person's own words, or Dismiss, pressed by a screen
/// reader on a question Shed lists, goes to Shed over the link that listed
/// it, once the computer check is confirmed. The link replaced while the
/// check waits, or the same id listed here and withdrawn again in one batch
/// of arrivals, ends the check: nothing goes anywhere.
#[test]
fn a_checked_answer_or_dismissal_stays_on_the_link_that_listed_the_question() {
    use crate::dialog::one_holder::By;
    use crate::panes::ask_dialog;
    use crate::screen_tests::rect_of;
    use crate::source::screen_reader::Recorder as Checks;
    use alfonso_core::gate::Gate;
    use alfonso_core::wire::snapshot::Update;
    use rune::accesskit::Action;
    use subc_client_rs::AppConfirmScreenReaderOutcome::Confirmed;

    const ID: &str = "ask-resolve";
    const WORDS: &str = "Yes, one more review.";
    for dismiss in [false, true] {
        for change in ["unchanged", "replaced", "listed here and withdrawn"] {
            let case = format!("{change}, dismiss={dismiss}");
            let mut list = asks_of(&focus_agent(), "");
            let row = list["result"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|row| row["requestID"] == ID)
                .unwrap();
            row["revision"] = json!(13);
            let (mut w, workshop, shed) = two_computers(&json!({"result":[]}), &list);
            w.until("Shed lists the question", |rt| {
                rt.state.model.asks.iter().any(|ask| ask.id == ID)
            });
            let original = w.rt.state.data.ask_at(ID);
            assert!(
                matches!(&original.place, WritePlace::Paired { fingerprint, .. } if fingerprint == SHED)
            );
            w.rt.update(|s, _| {
                *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
                s.data.sign_ins_transport_epoch = Some(8);
                s.screen_reader.recorded = Some(Checks::new(8));
                assert!(ask_dialog::open(s, By::Itself(s.windows.first_id()), ID));
            });
            let button = if dismiss {
                "dismiss"
            } else {
                "ask-own-words-send"
            };
            w.until("the action to confirm", |rt| rect_of(rt, button).is_some());
            if !dismiss {
                w.rt.update(|s, _| {
                    let first = s.windows.first_id();
                    ask_dialog::voice_words(s, first, ID, true, |edit| edit.replace_text(WORDS));
                });
                w.idle();
            }
            // Dismiss takes two presses: the first only readies it.
            for _ in 0..if dismiss { 2 } else { 1 } {
                assert!(w.rt.accessibility_action(button, Action::Click, None));
                w.rt.frame(0.);
            }
            let checks = w.rt.state.screen_reader.recorded.as_ref().unwrap();
            assert_eq!(checks.asks.len(), 1, "{case}");
            assert!(!checks.asks[0].reuse, "{case}");
            assert!(writes(&shed).is_empty(), "{case}");
            let replacement = computer(&[]);
            takes_writes(&replacement);
            lists_asks(&replacement, &list);
            match change {
                "replaced" => {
                    w.rt.update(|s, _| {
                        s.data.links.stand_in(
                            &[(WORKSHOP, WORKSHOP_BOX), (SHED, SHED_BOX)],
                            [
                                (WORKSHOP.to_owned(), Some(workshop.link())),
                                (SHED.to_owned(), Some(replacement.link())),
                            ],
                        )
                    });
                    w.until("same question, new link", |rt| {
                        let at = rt.state.data.ask_at(ID);
                        at != original && matches!(at.place, WritePlace::Paired {ref fingerprint, ..} if fingerprint == SHED)
                    });
                }
                "listed here and withdrawn" => {
                    let (rows, _) = asks::pending(&bytes(&list)).unwrap();
                    w.rt.update(|s, _| {
                        s.data.asks.apply(Update::All { rows, at: None });
                        assert_eq!(s.data.ask_place(ID), WritePlace::Here);
                        s.screen_reader.arrived(&s.data, &s.model);
                        s.data.asks.apply(Update::All {
                            rows: vec![],
                            at: None,
                        });
                        assert_eq!(s.data.ask_at(ID), original);
                        s.screen_reader.arrived(&s.data, &s.model);
                    });
                }
                _ => {}
            }
            w.idle();
            let now = crate::gate::now(&w.rt.state);
            let check = &mut w.rt.state.screen_reader.recorded.as_mut().unwrap().asks[0];
            let unchanged = change == "unchanged";
            assert_eq!(check.cancelled(), !unchanged, "{case}");
            assert_eq!(check.answer(Confirmed { window_ms: 0 }, now), unchanged);
            if unchanged {
                w.until("one write at Shed", |_| !writes(&shed).is_empty());
            }
            w.idle();
            assert!(writes(&workshop).is_empty() && writes(&w.here).is_empty());
            assert!(writes(&replacement).is_empty(), "{case}");
            if !unchanged {
                assert!(writes(&shed).is_empty(), "{case}");
                continue;
            }
            let method = if dismiss {
                "ask.resolve_user_ask_checked"
            } else {
                "ask.persist_answer"
            };
            assert_eq!(writes(&shed), [(method.into(), ID.into())], "{case}");
            let request = shed.asked().into_iter().find(|call| call.write).unwrap();
            assert_eq!(request.params["expectedRevision"], 13, "{case}");
            if !dismiss {
                assert_eq!(request.params["answer"], WORDS, "{case}");
            }
        }
    }
}

#[test]
fn a_computer_whose_link_goes_keeps_its_asks_until_it_is_no_longer_paired() {
    let agent = focus_agent();
    let listed = asks_of(&agent, "w-");
    let workshop = computer(&[&agent]);
    lists_asks(&workshop, &listed);
    let mut w = window_with(|s, agent| {
        place_elsewhere(
            s,
            agent,
            &[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))],
            (WORKSHOP_BOX, "Workshop"),
        );
    });
    let first = ids(&listed)[0].clone();
    let held = move |rt: &Runtime<App>| rt.state.model.asks.iter().any(|ask| ask.id == first);
    w.until("the paired computer's asks", &held);
    // The link goes: the computer is still paired, but nothing reaches it.
    w.rt.update(|s, _| {
        s.data
            .links
            .stand_in(&[(WORKSHOP, WORKSHOP_BOX)], [(WORKSHOP.to_owned(), None)]);
    });
    w.idle();
    assert!(
        held(&w.rt),
        "a dropped link took the computer's asks with it"
    );
    assert!(w.rt.state.data.computer_bindings.get(WORKSHOP).is_none());
    // Unpaired, its asks go.
    w.rt.update(|s, _| {
        s.data.links.stand_in(&[], []);
    });
    w.until("the asks gone with the pairing", |rt| !held(rt));
}

/// Prefrontal's recorded artifact list, as computer-made rows of `agent`
/// under each of `ids`.
fn artifacts_named(agent: &str, ids: &[&str]) -> Vec<u8> {
    let mut reply = fed(
        include_str!("../../../fixtures/fed-app-reads-v1/artifact.list_for_user.json"),
        agent,
        "",
    );
    let item = reply["result"]["items"][0].clone();
    reply["result"]["items"] = ids
        .iter()
        .map(|id| {
            let mut item = item.clone();
            item["artifact_id"] = json!(id);
            item["copies"] = json!([{ "artifactId": id }]);
            item
        })
        .collect();
    bytes(&reply)
}

/// Each computer's artifacts show in the Alfonso's one list, and one picked
/// there is read from the computer that listed it. An id two computers list
/// shows once and is read from one of them.
#[test]
fn an_artifact_is_read_from_the_computer_that_listed_it() {
    let agent = focus_agent();
    let workshop = computer(&[&agent]);
    let shed = computer(&[]);
    lists_artifacts(&workshop, &agent, "art_workshop");
    lists_artifacts(&shed, &agent, "art_shed");
    workshop.replace_reply_when(
        "artifact.list_for_user",
        json!({}),
        &artifacts_named(&agent, &["art_workshop", "art_both"]),
    );
    shed.replace_reply_when(
        "artifact.list_for_user",
        json!({}),
        &artifacts_named(&agent, &["art_shed", "art_both"]),
    );
    let mut w = window_with(|s, agent| {
        place_elsewhere(
            s,
            agent,
            &[
                (WORKSHOP, WORKSHOP_BOX, Some(&workshop)),
                (SHED, SHED_BOX, Some(&shed)),
            ],
            (WORKSHOP_BOX, "Workshop"),
        );
        s.show_page("Focus");
        s.show_alone(agent.to_owned());
        s.set_shown_root(group(agent));
    });
    let key = agent.clone();
    w.until("both computers' artifacts in the Fonso's list", |rt| {
        let data = &rt.state.data;
        data.artifact_computer("art_shed") == Some(SHED)
            && data.artifact_computer("art_workshop") == Some(WORKSHOP)
    });
    // One row for the id both list, taken from the first computer by
    // fingerprint, and read there.
    let first = SHED.min(WORKSHOP);
    assert_eq!(w.rt.state.data.artifact_computer("art_both"), Some(first));
    let rows: Vec<String> = crate::panes::artifacts::held(&w.rt.state, &key)
        .expect("the list")
        .rows
        .iter()
        .map(|row| row.id.clone())
        .collect();
    assert_eq!(
        rows.iter().filter(|id| id.contains("art_both")).count(),
        1,
        "{rows:?}"
    );
    for (picked, from, not) in [
        ("art_shed", &shed, &workshop),
        ("art_workshop", &workshop, &shed),
    ] {
        let (key, picked_id) = (key.clone(), picked.to_owned());
        w.rt.update(move |s, _| {
            let row = crate::panes::artifacts::held(s, &key)
                .and_then(|list| list.rows.iter().find(|row| row.names(&picked_id)).cloned())
                .expect("the picked row");
            s.windows.first_mut().panes.artifacts.pick(&key, &row.id);
        });
        w.until(
            &format!("{picked} read from the computer that listed it"),
            |_| read_artifact(from, picked),
        );
        assert!(!read_artifact(not, picked), "{picked}");
        assert!(!read_artifact(&w.here, picked), "{picked}");
    }
}
