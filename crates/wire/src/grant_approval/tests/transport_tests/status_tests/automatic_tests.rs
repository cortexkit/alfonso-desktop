//! The one status read an answer lost in transport gets without a press.

use std::sync::atomic::AtomicU64;

use super::*;

fn automatic(rules: &mut Rules, fixture: &mut Fixture) -> Option<StatusRead> {
    let id = fixture.id.clone();
    rules.begin_automatic_status(&mut status_context(fixture), NOW, COMPUTER, &id)
}

fn lost(rules: &Rules, fixture: &Fixture) -> Option<LostAnswer> {
    rules.lost_answer(COMPUTER, &fixture.id)
}

fn fail_next_status(link: &RecordingLink) {
    link.status_replies
        .lock()
        .unwrap()
        .push_back(Err(PairedError::Failed(PairedFailure::CannotBeReached)));
}

/// Starts the answer and returns it still waiting on transport.
async fn write(
    rules: &mut Rules,
    fixture: &Fixture,
    opening: &Opening,
    decision: Decision,
) -> Continuation {
    let request = answer(fixture, rules, opening, decision, NOW);
    let pending = dispatch(fixture, rules, request, NOW);
    let Handoff::Pending(continuation) =
        handoff(rules, &live(fixture, &Utc), || NOW, pending).await
    else {
        panic!("expected a started write waiting on transport");
    };
    continuation
}

/// The transport fails after the answer may have reached the computer.
async fn lose(continuation: Continuation, reply: oneshot::Sender<Reply>) {
    reply
        .send(Err(PairedError::Failed(PairedFailure::CannotBeReached)))
        .unwrap();
    assert_eq!(continuation.await, AnswerOutcome::Unknown);
}

/// Offers only a local route, never the paired one an answer was sent on.
struct HereOnly(Arc<AtomicU64>);

impl LiveRoutes for HereOnly {
    fn here(&self) -> Option<LiveRoute> {
        Some(LiveRoute::test_here(COMPUTER, &self.0))
    }

    fn paired(&self, _: &str) -> Option<LiveRoute> {
        None
    }
}

#[tokio::test]
async fn either_lost_decision_gets_one_automatic_read_then_only_a_manual_check() {
    for decision in [Decision::Allow, Decision::Decline] {
        let (mut fixture, link, reply) = recording(0, true);
        let mut rules = Rules::default();
        let opening = fixture.open(&mut rules, OWNER);
        let continuation = write(&mut rules, &fixture, &opening, decision).await;
        // Nothing is lost while the write is still outstanding.
        assert!(automatic(&mut rules, &mut fixture).is_none());
        assert_eq!(lost(&rules, &fixture), None);
        lose(continuation, reply).await;
        assert_eq!(lost(&rules, &fixture), Some(LostAnswer::Checking));

        let read = automatic(&mut rules, &mut fixture).unwrap();
        for _ in 0..3 {
            assert!(
                automatic(&mut rules, &mut fixture).is_none(),
                "{decision:?}"
            );
        }
        assert_eq!(lost(&rules, &fixture), Some(LostAnswer::Checking));
        fail_next_status(&link);
        assert!(finish(&mut rules, &mut fixture, read.run().await).is_some());
        assert_eq!(lost(&rules, &fixture), Some(LostAnswer::Unconfirmed));
        assert!(automatic(&mut rules, &mut fixture).is_none());
        fixture.relist();
        let reopened = fixture.open(&mut rules, OWNER);
        for choice in [Decision::Allow, Decision::Decline] {
            busy(&mut rules, &fixture, &reopened, choice);
        }

        // The person's own check can still free it.
        let manual = begin(&mut rules, &mut fixture);
        queue(&link, &fixture.record());
        assert!(finish(&mut rules, &mut fixture, manual.run().await).is_some());
        assert_eq!(lost(&rules, &fixture), None);
        assert!(automatic(&mut rules, &mut fixture).is_none());
        assert!(
            start(&mut rules, &fixture.current(), &reopened, decision)
                .unwrap()
                .is_reserved()
        );
        assert_eq!(link.reads.lock().unwrap().len(), 2);
        assert_eq!(link.calls.lock().unwrap().len(), 1, "never sent again");
    }
}

#[tokio::test]
async fn an_automatic_read_frees_or_settles_only_on_a_fresh_consistent_card() {
    for case in ["pending", "answered", "ambiguous", "dropped"] {
        let (mut fixture, link, reply) = recording(0, true);
        let mut rules = Rules::default();
        let opening = fixture.open(&mut rules, OWNER);
        lose(
            write(&mut rules, &fixture, &opening, Decision::Decline).await,
            reply,
        )
        .await;
        let read = automatic(&mut rules, &mut fixture).unwrap();
        let answered = answered_decline(&fixture);
        match case {
            "pending" => queue(&link, &fixture.record()),
            "answered" => queue(&link, &answered),
            "ambiguous" => {
                let mut ambiguous = fixture.record();
                for key in ["answeredChoiceId", "answeredAtMs", "answeredDevice"] {
                    ambiguous[key] = answered[key].clone();
                }
                queue(&link, &ambiguous);
            }
            "dropped" => {}
            _ => unreachable!(),
        }
        if case == "dropped" {
            drop(read);
        } else {
            assert!(finish(&mut rules, &mut fixture, read.run().await).is_some());
        }
        let expected = match case {
            "pending" | "answered" => None,
            _ => Some(LostAnswer::Unconfirmed),
        };
        assert_eq!(lost(&rules, &fixture), expected, "{case}");
        assert!(automatic(&mut rules, &mut fixture).is_none(), "{case}");
        fixture.relist();
        let reopened = fixture.open(&mut rules, OWNER);
        if case == "pending" {
            assert!(
                start(&mut rules, &fixture.current(), &reopened, Decision::Decline)
                    .unwrap()
                    .is_reserved()
            );
        } else {
            // An answered card settles the slot without crediting this
            // device's answer; anything less proves nothing either way.
            for choice in [Decision::Allow, Decision::Decline] {
                busy(&mut rules, &fixture, &reopened, choice);
            }
        }
        assert_eq!(link.calls.lock().unwrap().len(), 1, "{case}");
    }
}

#[tokio::test]
async fn no_automatic_read_unless_the_answer_was_lost() {
    for (case, expected) in [
        ("not sent", AnswerOutcome::NotSent),
        ("refused", AnswerOutcome::Refused),
        ("accepted", AnswerOutcome::Accepted),
    ] {
        let (mut fixture, link, reply) = recording(0, true);
        let mut rules = Rules::default();
        let opening = fixture.open(&mut rules, OWNER);
        let continuation = write(&mut rules, &fixture, &opening, Decision::Decline).await;
        reply
            .send(match case {
                "not sent" => Err(PairedError::NotSent(PairedFailure::CannotBeReached)),
                "refused" => Ok(serde_json::to_vec(&json!({"error": {
                    "code": "elicitation_invalid_answer", "message": "Bad answer"
                }}))
                .unwrap()),
                _ => Ok(serde_json::to_vec(&json!({"result": {
                    "ok": true, "alreadyAnswered": false,
                    "elicitation": answered_decline(&fixture)
                }}))
                .unwrap()),
            })
            .unwrap();
        assert_eq!(continuation.await, expected);
        assert!(automatic(&mut rules, &mut fixture).is_none(), "{case}");
        assert_eq!(lost(&rules, &fixture), None, "{case}");
        assert!(link.reads.lock().unwrap().is_empty(), "{case}");
    }
}

/// An answer is mostly lost because its connection broke. The read by itself,
/// and Check again, go over the connection there is afterwards, and what they
/// find is worth as much as over the first.
#[tokio::test]
async fn a_lost_answer_is_read_over_the_link_the_computer_came_back_on() {
    for by_itself in [true, false] {
        let (mut fixture, first, reply) = recording(0, false);
        let mut rules = Rules::default();
        let opening = fixture.open(&mut rules, OWNER);
        lose(
            write(&mut rules, &fixture, &opening, Decision::Decline).await,
            reply,
        )
        .await;
        let (second, routes) = recorded(None);
        fixture.routes = routes;
        let read = if by_itself {
            automatic(&mut rules, &mut fixture).unwrap()
        } else {
            fail_next_status(&second);
            let failed = automatic(&mut rules, &mut fixture).unwrap().run().await;
            assert!(finish(&mut rules, &mut fixture, failed).is_some());
            assert_eq!(lost(&rules, &fixture), Some(LostAnswer::Unconfirmed));
            begin(&mut rules, &mut fixture)
        };
        queue(&second, &fixture.record());
        assert!(finish(&mut rules, &mut fixture, read.run().await).is_some());
        assert_eq!(lost(&rules, &fixture), None);

        // The card is still waiting there, so a fresh press can answer it.
        fixture.relist();
        let reopened = fixture.open(&mut rules, OWNER);
        assert!(
            start(&mut rules, &fixture.current(), &reopened, Decision::Decline)
                .unwrap()
                .is_reserved()
        );
        assert!(first.reads.lock().unwrap().is_empty());
        assert_eq!(first.calls.lock().unwrap().len(), 1);
        assert!(
            second.calls.lock().unwrap().is_empty(),
            "never sent again by itself"
        );
    }
}

#[tokio::test]
async fn the_automatic_read_waits_for_the_computer_and_goes_only_under_the_same_pairing() {
    for case in ["not connected", "paired anew", "changed while reading"] {
        let (mut fixture, link, reply) = recording(0, false);
        let mut rules = Rules::default();
        let opening = fixture.open(&mut rules, OWNER);
        lose(
            write(&mut rules, &fixture, &opening, Decision::Decline).await,
            reply,
        )
        .await;
        let id = fixture.id.clone();
        match case {
            "not connected" => {
                let here = HereOnly(Arc::default());
                let mut context = StatusContext {
                    approvals: &mut fixture.approvals,
                    registration: &fixture.registration,
                    routes: &here,
                    zone: &Utc,
                };
                let begun = rules.begin_automatic_status(&mut context, NOW, COMPUTER, &id);
                assert!(begun.is_none());
                assert!(!rules.status_reaches(&context, COMPUTER, &id));
                // Nothing went, so the read is still due once it's back.
                assert_eq!(lost(&rules, &fixture), Some(LostAnswer::Checking));
                let read = automatic(&mut rules, &mut fixture).unwrap();
                fail_next_status(&link);
                assert!(finish(&mut rules, &mut fixture, read.run().await).is_some());
            }
            "paired anew" => {
                fixture.registration.pair(pairing(2));
                fixture.registration.pair(pairing(1));
                assert!(automatic(&mut rules, &mut fixture).is_none());
            }
            "changed while reading" => {
                let read = automatic(&mut rules, &mut fixture).unwrap();
                queue(&link, &fixture.record());
                let read = read.run().await;
                let original = std::mem::take(&mut fixture.routes);
                assert_eq!(finish(&mut rules, &mut fixture, read), None);
                fixture.routes = original;
            }
            _ => unreachable!(),
        }
        assert_eq!(
            lost(&rules, &fixture),
            Some(LostAnswer::Unconfirmed),
            "{case}"
        );
        assert!(automatic(&mut rules, &mut fixture).is_none(), "{case}");
        let sent = usize::from(case != "paired anew");
        assert_eq!(link.reads.lock().unwrap().len(), sent, "{case}");

        let reaches = rules.status_reaches(&status_context(&mut fixture), COMPUTER, &id);
        let manual = rules.begin_status(&mut status_context(&mut fixture), NOW, COMPUTER, &id);
        assert_eq!(reaches, manual.is_some(), "{case}");
        if case == "paired anew" {
            assert!(manual.is_none(), "another pairing says nothing of it");
            continue;
        }
        queue(&link, &fixture.record());
        let manual = manual.unwrap().run().await;
        assert!(finish(&mut rules, &mut fixture, manual).is_some());
        assert_eq!(lost(&rules, &fixture), None, "{case}");
        assert_eq!(link.calls.lock().unwrap().len(), 1, "{case}");
    }
}

#[tokio::test]
async fn a_late_automatic_read_never_spends_or_frees_a_later_attempt() {
    for drop_late in [false, true] {
        let (mut fixture, link, reply) = recording(0, false);
        let mut rules = Rules::default();
        let opening = fixture.open(&mut rules, OWNER);
        lose(
            write(&mut rules, &fixture, &opening, Decision::Decline).await,
            reply,
        )
        .await;
        let late = automatic(&mut rules, &mut fixture).unwrap();

        // A manual check frees the slot while the automatic read is still out,
        // and a fresh press then loses its answer too.
        let manual = begin(&mut rules, &mut fixture);
        queue(&link, &fixture.record());
        assert!(finish(&mut rules, &mut fixture, manual.run().await).is_some());
        assert_eq!(lost(&rules, &fixture), None);
        let (sender, receiver) = oneshot::channel();
        assert!(link.reply.lock().unwrap().replace(receiver).is_none());
        lose(
            write(&mut rules, &fixture, &opening, Decision::Decline).await,
            sender,
        )
        .await;
        assert_eq!(lost(&rules, &fixture), Some(LostAnswer::Checking));

        if drop_late {
            drop(late);
        } else {
            queue(&link, &fixture.record());
            // Whatever the late reply shows the card, it predates this loss.
            let _ = finish(&mut rules, &mut fixture, late.run().await);
        }
        assert_eq!(lost(&rules, &fixture), Some(LostAnswer::Checking));
        busy(&mut rules, &fixture, &opening, Decision::Decline);

        // The later attempt still has its own automatic read.
        let own = automatic(&mut rules, &mut fixture).unwrap();
        assert!(automatic(&mut rules, &mut fixture).is_none());
        queue(&link, &fixture.record());
        assert!(finish(&mut rules, &mut fixture, own.run().await).is_some());
        assert_eq!(lost(&rules, &fixture), None);
        assert!(
            start(&mut rules, &fixture.current(), &opening, Decision::Decline)
                .unwrap()
                .is_reserved()
        );
        assert_eq!(link.calls.lock().unwrap().len(), 2);
    }
}
