use serde_json::json;

use super::*;

const AT: i64 = 1_797_940_800_000;
const WORDS: &str = "You didn’t allow what this message costs, so it wasn’t sent.";

pub(super) fn assert_stopped(sent: &Sent) {
    assert_eq!(sent.state, SendState::CostDeclined);
    assert!(sent.goes_as_new());
    assert!(!sent.resends());
    assert_eq!(sent.not_before, None);
    let shown = standing(
        sent,
        None,
        || None,
        || None,
        |_| String::new(),
        (AT, || AT),
        Zone::Local,
    );
    assert_eq!(shown.reason.as_deref(), Some(WORDS));
    assert_eq!(
        shown.choices().collect::<Vec<_>>(),
        [Choice::TryAgain, Choice::Edit, Choice::Delete]
    );
}

fn apply(sent: Sent, result: Result<Vec<u8>, CallError>) -> Outbox {
    let id = sent.id.clone();
    let delivery = delivered(result, &sent, AT, Vec::new(), id.clone());
    let mut outbox = Outbox {
        sent: vec![sent],
        ..Outbox::default()
    };
    outbox.apply_delivery_at(&id, delivery, AT);
    outbox
}

#[test]
fn cost_declined_stops_a_direct_refusal_before_looking_at_its_class() {
    for class in [Some("transient"), Some("final"), Some("new-class"), None] {
        let mut reply = subc_protocol::ErrorBody::new("runner_refused", "refused");
        let mut detail = json!({
            "runnerCode": "spend_limit_reached",
            "limit": {"reason": "declined"},
        });
        if let Some(class) = class {
            detail["class"] = json!(class);
        }
        reply.detail = Some(detail);
        let outbox = apply(
            Sent::for_test("Ship it", SendState::Sending),
            Err(CallError::Module(reply)),
        );
        assert_stopped(&outbox.sent[0]);
    }
}

#[test]
fn cost_declined_repeated_receipt_stays_stopped_after_reopening_and_account_changes() {
    for member in ["reason", "runnerCode"] {
        let mut receipt = json!({
            "ok": false, "code": "not_delivered", "terminal": false,
            "detail": {"limit": {"reason": "declined"}},
        });
        receipt[member] = json!("spend_limit_reached");
        let mut sent = Sent::for_test("Ship it", SendState::Sending);
        sent.uncertain = true;
        let id = sent.id.clone();
        let outbox = apply(
            sent,
            Ok(json!({"result": receipt}).to_string().into_bytes()),
        );
        assert_stopped(&outbox.sent[0]);

        let saved = serde_json::to_value(outbox.kept()).unwrap();
        let saved = serde_json::from_value::<Vec<SavedMessage>>(saved["a"].clone()).unwrap();
        let mut reopened = Outbox::default();
        reopened.restore_kept("a", &saved, "closed while sending");
        assert_stopped(&reopened.sent[0]);
        assert!(!reopened.model_is("a", "another-model"));
        assert!(!reopened.accounts_changed());
        reopened.retry_waiting_now();
        assert!(reopened.due_retries_at(60., AT + 60_000).due.is_empty());
        assert_stopped(&reopened.sent[0]);

        let next = reopened.retry(&id).expect("a fresh press can send again");
        assert_ne!(next, id);
        let (_, request) = params(&reopened.sent[0], &next, &[]);
        assert_eq!(request["clientMessageId"], next);
    }
}
