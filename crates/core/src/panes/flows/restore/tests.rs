use super::*;
use serde_json::Value;

fn status(review: &mut Review, value: &Value) {
    let order = review.event(Event::Refresh).pop().expect("status read");
    assert_eq!(order.operation, Op::BasalFlowRestoreStatus.name());
    respond(review, order, value);
}

fn respond(review: &mut Review, order: Order, value: &Value) -> Vec<Order> {
    review.event(Event::Answer {
        number: order.number,
        end: answer(Ok(json!({"result": value}).to_string().into_bytes())),
    })
}

fn opened(value: &Value) -> Review {
    let mut review = Review::default();
    assert!(
        review
            .event(Event::Connected(Offered {
                status: true,
                resume: true
            }))
            .is_empty()
    );
    let order = review
        .event(Event::Open)
        .pop()
        .expect("opening status read");
    assert_eq!(order.params, json!({}));
    assert!(respond(&mut review, order, value).is_empty());
    review
}

fn key(review: &Review) -> Key {
    let Status::Pending(card) = &review.page().status else {
        panic!("expected a review")
    };
    assert!(card.can_press);
    card.key.clone()
}

#[test]
fn restore_receipts_record_either_choice_on_a_direct_or_lost_reply_and_resolve_conflict() {
    let cases: Vec<Value> =
        serde_json::from_str(fixture!("restore-receipts-v1-pretag/cases.json")).unwrap();
    for (case, expected) in cases.iter().zip([Choice::KeepAllOff, Choice::SwitchBackOn]) {
        for how in ["direct", "lost", "conflict"] {
            let mut review = opened(&case["pending"]);
            let choice = match (how, expected) {
                ("conflict", Choice::KeepAllOff) => Choice::SwitchBackOn,
                ("conflict", Choice::SwitchBackOn) => Choice::KeepAllOff,
                _ => expected,
            };
            let key = key(&review);
            let order = review
                .event(Event::Choose {
                    key: key.clone(),
                    choice,
                })
                .pop()
                .expect("a write");
            assert_eq!(order.operation, Op::BasalFlowRestoreResume.name());
            let submit = if how == "conflict" {
                "conflicting_submit"
            } else {
                "submit"
            };
            assert_eq!(order.params, case[submit]);
            assert!(review.event(Event::Choose { key, choice }).is_empty());
            if how == "direct" {
                assert!(respond(&mut review, order, &case["receipt"]).is_empty());
            } else {
                let end = if how == "lost" {
                    End::MayHaveRun
                } else {
                    let refusal = serde_json::from_value(
                        json!({"code": case["conflict_code"], "message": "test"}),
                    )
                    .unwrap();
                    answer(Err(CallError::Module(refusal)))
                };
                let read = review
                    .event(Event::Answer {
                        number: order.number,
                        end,
                    })
                    .pop()
                    .unwrap();
                assert_eq!(read.operation, Op::BasalFlowRestoreStatus.name());
                assert_eq!(read.params, case["readback_request"]);
                assert!(respond(&mut review, read, &case["readback"]).is_empty());
            }
            assert_eq!(review.page().status, Status::Empty);
            assert_eq!(review.page().notice, Some(Notice::Confirmed(expected)));
        }
    }
}

#[test]
fn restore_changed_review_withdraws_its_old_buttons_and_zero_can_go_on_uses_done() {
    let cases: Value =
        serde_json::from_str(fixture!("restore-review-v1-pretag2/cases.json")).unwrap();
    let mut review = opened(&cases["mixed"]["status"]);
    let old = key(&review);
    status(&mut review, &cases["zero_missed"]["status"]);
    assert_eq!(review.page().notice, Some(Notice::Changed));
    assert!(
        review
            .event(Event::Choose {
                key: old,
                choice: Choice::KeepAllOff
            })
            .is_empty()
    );
    let words = words(review.page(), None, &Model::sample(0)).card.unwrap();
    assert_eq!(text(&words.heading), "This computer was brought back");
    let Some(ReviewButtons::Done(done)) = words.buttons else {
        panic!("expected Done")
    };
    assert_eq!(text(&done.label), "Done");
    assert_eq!(done.choice, Choice::KeepAllOff);
    let change = review
        .event(Event::Choose {
            key: words.key,
            choice: done.choice,
        })
        .pop()
        .unwrap();
    assert_eq!(change.params["choice"], "keep_all_off");
}

#[test]
fn restore_reminders_read_each_recorded_page_in_order() {
    let cases: Value =
        serde_json::from_str(fixture!("restore-review-v1-pretag2/cases.json")).unwrap();
    let pages = &cases["pagination"];
    let mut review = opened(&pages["status"]);
    let key = key(&review);
    let first = review
        .event(Event::OpenReminders(key.clone()))
        .pop()
        .unwrap();
    assert_eq!(first.params["offset"], 0);
    assert!(respond(&mut review, first, &pages["pages"][0]).is_empty());
    let second = review
        .event(Event::NextReminders(key.clone()))
        .pop()
        .unwrap();
    assert_eq!(second.params["offset"], 100);
    assert_eq!(second.params["run"], key.run());
    assert_eq!(second.params["review_id"], key.review_id());
    assert!(respond(&mut review, second, &pages["pages"][1]).is_empty());
    let Status::Pending(Card {
        detail: Some(Detail::Reminders(list)),
        ..
    }) = &review.page().status
    else {
        panic!("expected reminders")
    };
    assert!(list.complete);
    assert_eq!(list.rows.len(), 101);
    assert_eq!(list.next_offset, None);
    assert!(review.event(Event::NextReminders(key)).is_empty());
}

#[test]
fn restore_without_a_catalog_offer_asks_nothing_and_displays_no_review() {
    let mut review = Review::default();
    assert!(review.event(Event::Open).is_empty());
    assert!(
        review
            .event(Event::Connected(Offered::default()))
            .is_empty()
    );
    assert!(review.event(Event::Refresh).is_empty());
    assert!(words(review.page(), None, &Model::sample(0)).card.is_none());
}
