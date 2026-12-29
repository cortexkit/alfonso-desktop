use super::*;
use alfonso_core::{
    approval_registration::Keys,
    grant_approval::{Current, Decision, Rules},
};

fn verify_decline(w: &mut Window, link: &Recorder, record: Value) {
    let original = decode(&record);
    let id = original.id.clone();
    link.reply_when(
        LIST,
        paired_params(None),
        serde_json::to_vec(&json!({"result":{"records":[record]}})).unwrap(),
    );
    let held = link.pause_reply(LIST);
    w.rt.update(|s, _| display(s, Some(A), vec![original.clone()]));
    let baseline = reads(link);
    w.open(&id);
    w.rt.frame(0.);
    assert_eq!(
        keys(w.state()).grant_lists.len(),
        1,
        "verifying the filing must not require permission to sign"
    );
    w.until("the one filing check", |_| list_calls(link) == 1);
    held.send(()).unwrap();
    w.until("the list settled", |s| keys(s).grant_lists.is_empty());
    w.no_card_read(link, baseline);
    let s = w.state();
    let keys = keys(s);
    let device = keys.current_device();
    let routes = s.live.as_ref().unwrap().routes(
        &s.data.sign_ins_transport_epoch,
        Shown::peek(&s.data.computers),
        Shown::peek(&s.data.computer_bindings),
        device.as_ref(),
    );
    let current = Current {
        approvals: &s.data.approvals,
        registration: &keys.registration,
        routes: &routes,
        zone: &chrono::Utc,
        now_ms: NOW,
    };
    let mut rules = Rules::default();
    let opening = rules.open(&current, 0, &id).unwrap();
    assert!(rules.prepare(&current, &opening, Decision::Decline).is_ok());
    assert!(rules.prepare(&current, &opening, Decision::Allow).is_err());
    assert_eq!(current.approvals.cards.get(&id), Some(&original));
    assert_read_only_transcript(link, 1);
}

#[test]
fn a_missing_approval_key_does_not_prevent_verifying_the_filing_for_decline() {
    let (mut w, link, _) = Window::paired(false);
    w.rt.update(|s, _| {
        s.data.approval_keys.looked_at(
            Keys {
                approval: Slot::Missing,
                deposit: Slot::Missing,
            },
            None,
        );
    });
    w.rt.frame(0.);
    assert!(keys(w.state()).approval_fingerprint.is_none());
    verify_decline(&mut w, &link, card(ID));
}

#[test]
fn an_unreadable_bot_record_with_a_verified_outer_envelope_can_only_decline() {
    let (mut w, link, _) = Window::paired(false);
    let mut record = card(ID);
    record["grant"]["record_b64url"] = json!("broken!");
    assert!(decode(&record).grant_review().is_none());
    verify_decline(&mut w, &link, record);
}

#[test]
fn an_unverified_outer_envelope_never_requests_a_decline_check() {
    let (mut w, link, _) = Window::paired(false);
    let mut record = card(ID);
    record["grant"]["record_b64url"] = json!("broken!");
    // A service whose permission cards this app never answers.
    record["requesterLabel"] = json!("reserved:cerebellum");
    w.rt.update(|s, _| display(s, Some(A), vec![decode(&record)]));
    w.open(ID);
    w.no_card_read(&link, 1);
    assert!(keys(w.state()).grant_lists.is_empty());
    assert_read_only_transcript(&link, 0);
}
