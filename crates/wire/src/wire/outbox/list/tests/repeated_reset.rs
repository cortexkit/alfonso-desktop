use super::*;
use crate::clock::Zone;
use crate::wire::outbox::{Standing, standing};

#[test]
fn a_repeated_receipt_does_not_restart_the_wait_or_offer_another_send() {
    let at = 1_900_000_000_000_i64;
    let reset = at + 300_000;
    let bytes = fixture_bytes!("chat-reset-repeated-enqueue-1228/repeated-enqueue-8aa24e8f.json");
    for before in [None, Some(at + 42_000)] {
        let mut pending = outbox(SendState::Sending);
        pending.sent[0].not_before = before;
        for now in [at, at + 30_000] {
            let reply = pending.sent[0].recorded_delivery(Ok(bytes.to_vec()));
            assert_eq!(reply.wait, None);
            pending.apply_delivery_at("c-1", reply, now);
            let sent = &pending.sent[0];
            assert_eq!(sent.not_before, before);
            assert_eq!(sent.account_reset().unwrap().resets_at_ms(), reset);
            assert!(!sent.resends());
            assert!(!shown(sent, now, Zone::Utc).try_again);
            assert!(pending.retry("c-1").is_none());
        }
        let sent = &pending.sent[0];
        let row = |time| shown(sent, time, Zone::Utc);
        assert!(
            row(at)
                .reason
                .unwrap()
                .contains("Next account reset in 5 min.")
        );
        assert!(
            row(reset - 1)
                .reason
                .unwrap()
                .contains("Next account reset in under a minute")
        );
        assert!(
            row(reset)
                .reason
                .unwrap()
                .contains("Next account reset was at")
        );
        assert!(!row(reset).try_again);
        assert!(pending.due_retries_at(600., reset).due.is_empty());
    }
}

fn shown(sent: &Sent, wall: i64, zone: Zone) -> Standing {
    standing(
        sent,
        None,
        || None,
        || None,
        |_| "9:41".into(),
        (T0, || wall),
        zone,
    )
}
