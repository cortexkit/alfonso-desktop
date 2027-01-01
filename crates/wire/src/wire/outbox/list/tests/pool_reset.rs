use super::*;

const AT: i64 = 1_900_000_000_000;
const RESET: i64 = AT + 300_000;

fn reset(sent: &Sent) -> Option<i64> {
    sent.account_reset().map(|reset| reset.resets_at_ms())
}

fn from_list(page: &Value) -> Held {
    let mut held = Held::new();
    assert_eq!(held.opened(&answer(page.clone())), Taken::Done);
    held
}

fn listen(pending: &mut Outbox, page: &Value, now: i64) -> Settled {
    pending.settle_from_at(SESSION, HARNESS, &from_list(page), now)
}

fn direct(pending: &mut Outbox, error: &Value, now: i64) {
    let error = CallError::Module(serde_json::from_value(error.clone()).unwrap());
    let reply = pending.sent[0].recorded_delivery(Err(error));
    let id = pending.sent[0].id.clone();
    pending.apply_delivery_at(&id, reply, now);
}

#[test]
fn a_runner_hold_does_not_replace_the_original_send_deadline() {
    let replies: Value = serde_json::from_str(fixture!(
        "chat-pool-projections-1228/broca-pool-8708d283.json"
    ))
    .unwrap();
    let now = 1_800_000_000_000;
    let mark = crate::wire::unsent::MARK_AFTER;
    let mut counts = (0, 0);
    for group in [
        "quota-initial",
        "reserve-initial",
        "caller-bearing-initial",
        "previous",
    ] {
        let mut pending = outbox(SendState::Sending);
        for mode in ["dated", "without-member", "count-only"] {
            if group == "caller-bearing-initial" && mode != "dated" {
                continue;
            }
            let pair = &replies[group][mode];
            let deadline = now
                + if mode == "count-only" {
                    300_000
                } else {
                    900_000
                };
            let expected = (mode == "dated").then_some(now + 259_200_000);
            if group != "previous" {
                pending.sent[0].state = SendState::Sending;
                direct(&mut pending, &pair["direct"], now);
                if mode == "dated" {
                    assert_eq!(reset(&pending.sent[0]), None);
                    assert!(pending.due_retries_at(0., now).due.is_empty());
                    let marked =
                        pending.due_retries_at(mark.as_secs_f64(), now + mark.as_millis() as i64);
                    assert!(marked.marked && marked.due.is_empty());
                }
                assert_eq!(reset(&pending.sent[0]), expected, "{group} {mode}");
                assert_eq!(pending.sent[0].not_before, Some(deadline));
                counts.0 += 1;
            }
            let mut row = pair["queued"].clone();
            assert_eq!(row["id"], mode);
            row["rev"] = 1.into();
            let mut list = Held::new();
            let page = json!({"log":"a","asOf":9,"stretches":[{}],"entries":[row]});
            assert_eq!(list.opened(&answer(page)), Taken::Done);
            let mut queued = with(vec![message(mode, SendState::Taken)]);
            let settled = queued.settle_from_at(SESSION, HARNESS, &list, now);
            assert!(settled.changed && settled.arrived.is_empty());
            assert_eq!(reset(&queued.sent[0]), expected, "{group} {mode}");
            assert_eq!(queued.sent[0].not_before, Some(deadline));
            assert!(queued.due_retries_at(0., now).due.is_empty());
            counts.1 += 1;
        }
    }
    assert_eq!(counts, (7, 10));
}

#[test]
fn the_pool_date_and_the_runner_retry_are_independent() {
    for (sample, expected, retry_delay) in [
        (
            fixture!("chat-list-pool-reset-v2/first_known_reset.json"),
            Some(RESET),
            Some(30_000),
        ),
        (
            fixture!("chat-list-pool-reset-v2/multiple_accounts_no_time.json"),
            None,
            None,
        ),
        (
            fixture!("chat-list-pool-reset-v2/one_account_no_time.json"),
            None,
            None,
        ),
        (
            fixture!("chat-list-pool-reset-v2/no_snapshot.json"),
            None,
            None,
        ),
    ] {
        let pair: Value = serde_json::from_str(sample).unwrap();
        let mut pending = outbox(SendState::Sending);
        direct(&mut pending, &pair["direct"], AT);
        assert_eq!(pending.sent[0].not_before, retry_delay.map(|ms| AT + ms));
        assert!(pending.due_retries_at(0., AT).due.is_empty());
        let mark = crate::wire::unsent::MARK_AFTER;
        let marked_at = AT + mark.as_millis() as i64;
        let result = pending.due_retries_at(mark.as_secs_f64(), marked_at);
        assert!(result.marked && result.due.is_empty());
        assert_eq!(reset(&pending.sent[0]), expected);

        let mut listed = outbox(SendState::Taken);
        let waiting = from_list(&pair["waiting"]);
        let waiting = QueuedSend::of_entry(waiting.entry("c-1").unwrap()).unwrap();
        assert_eq!(
            waiting
                .account_limit_reset()
                .map(|reset| reset.resets_at_ms()),
            expected
        );
        assert!(listen(&mut listed, &pair["ended"], AT).changed);
        assert_eq!(reset(&listed.sent[0]), expected);
        assert_eq!(listed.sent[0].not_before, Some(AT + 86_400_000));
        assert!(!listed.sent[0].resends());
        assert!(listed.due_retries_at(300., RESET).due.is_empty());
        assert!(
            !crate::wire::outbox::standing(
                &listed.sent[0],
                None,
                || None,
                || None,
                |_| "9:41".into(),
                (AT, || RESET),
                crate::clock::Zone::Utc,
            )
            .try_again
        );
    }
}

#[test]
fn a_new_list_snapshot_clears_the_old_reset_without_reapplying_the_refusal() {
    let dated: Value =
        serde_json::from_str(fixture!("chat-list-pool-reset-v2/first_known_reset.json")).unwrap();
    let undated: Value = serde_json::from_str(fixture!(
        "chat-list-pool-reset-v2/multiple_accounts_no_time.json"
    ))
    .unwrap();
    let mut pending = outbox(SendState::Taken);
    let first = listen(&mut pending, &dated["ended"], AT);
    assert!(first.wait.is_some());
    assert_eq!(reset(&pending.sent[0]), Some(RESET));
    let (state, not_before) = (pending.sent[0].state.clone(), pending.sent[0].not_before);
    let next = listen(&mut pending, &undated["ended"], AT + 1_000);
    assert!(next.changed && next.wait.is_none() && next.arrived.is_empty());
    let sent = &pending.sent[0];
    assert_eq!(reset(sent), None);
    assert_eq!((&sent.state, sent.not_before), (&state, not_before));
    assert!(!sent.resends());
    assert!(pending.due_retries_at(300., RESET).due.is_empty());
}
