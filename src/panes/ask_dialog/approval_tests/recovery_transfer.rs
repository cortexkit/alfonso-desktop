use super::*;
use alfonso_core::{
    panes::ask_dialog::approval::recovery_transfer as words,
    recovery_transfer_card as transfer,
    wire::consent::{self, Update},
};

fn recording() -> Value {
    let value: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/vault-recovery-transfer-served-v1/local-wins.json"
    ))
    .unwrap();
    value["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["case"] == "get-pending-with-both-full-fingerprints")
        .unwrap()["reply"]
        .clone()
}

#[test]
fn recovery_transfer_offers_only_unsigned_decline_by_keyboard_without_a_capable_vault() {
    let mut rt = window_of((1440., 900.));
    let card = consent::card(&recording()).unwrap();
    let id = card.id.clone();
    let sent = Rc::new(RefCell::new(Vec::new()));
    let wire = sent.clone();
    rt.update(move |s, _| {
        s.model.source = Source::Live;
        s.test_clock = Some(Rc::new(std::cell::Cell::new(1_700_000_100_000)));
        s.data.approvals.apply(Update::All(vec![card]));
        s.model.now = s.app_clock_ms();
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.ask_dialog.approval_wire = Some(Box::new(move |request| {
            wire.borrow_mut().push(request.clone());
            None
        }));
    });
    open_in_dialog(&mut rt, &id);
    for _ in 0..20 {
        if top_of(&rt, words::UNREADABLE).is_some() && rect_of(&rt, &send::option_key(1)).is_some()
        {
            break;
        }
        rt.frame(0.);
    }
    assert!(top_of(&rt, words::UNREADABLE).is_some());
    assert!(rect_of(&rt, &send::option_key(0)).is_none());
    number(&mut rt, "1");
    assert!(sent.borrow().is_empty());
    number(&mut rt, "2");
    let sent = sent.borrow();
    let [answer] = sent.as_slice() else {
        panic!("expected one unsigned decline")
    };
    let body: Value = serde_json::from_slice(answer.body()).unwrap();
    assert_eq!(body["params"]["choiceId"], "decline");
    assert!(!body.to_string().contains(transfer::FEATURE));
    assert!(body["params"].get("signature_b64url").is_none());
    assert!(body["params"].get("envelope_b64url").is_none());
}
