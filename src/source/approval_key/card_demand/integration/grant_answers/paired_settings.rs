use super::*;
use crate::source::approval_key::fleet_allow;
use alfonso_core::wire::computers::Device;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};

fn settings() -> (Window, Arc<Recorder>, Value) {
    let (mut w, link, _) = Window::paired(false);
    let record = open_card(&mut w);
    let id = record["elicitationId"].as_str().unwrap();
    w.until("Settings on the current paired route", |s| {
        s.data
            .settings_card(id, NOW, |current, rules| rules.review(current).is_ok())
    });
    settle_gate(&mut w);
    read(&mut w);
    (w, link, record)
}

/// Lists a settings card on the paired computer and opens it.
fn open_card(w: &mut Window) -> Value {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/config-plan-files-v1/paired-desktop-approve.json"
    ))
    .unwrap();
    let mut record = fixture["operator_reads"][0]["reply"]["result"]["records"][0].clone();
    // A user setting needs no project registry. The paired computer must
    // confirm the key itself, so the test supplies no local registration.
    record["configPlan"] = json!({
        "plan_digest": format!("sha256:{}", "ab".repeat(32)), "base_revision":"42",
        "apply":{"operation":"change", "modules":[],"review":null,"rollback_to":null},
        "changes":[{"module_id":"example-module", "path":"/settings/enabled", "apply":"live",
                    "old":false, "new":true, "old_source":"default", "new_source":"user"}]
    });
    record["createdAtMs"] = json!(NOW - 1000);
    record.as_object_mut().unwrap().remove("expiresAtMs");
    record.as_object_mut().unwrap().remove("expiresInMs");
    let id = record["elicitationId"].as_str().unwrap();
    w.rt.update(|s, _| {
        s.data.computers.inventory = Some(Inventory {
            fingerprint: Some(HERE.into()),
            devices: vec![Device {
                fingerprint: A.into(),
                name: Some("Workshop".into()),
                class: "computer".into(),
                tunnel: "established".into(),
                ..Device::default()
            }],
            ..Inventory::default()
        });
        listed(s, &record);
        assert!(s.data.approvals.held_on(id, Some(A)));
    });
    w.open(id);
    record
}

fn listed(s: &mut App, record: &Value) {
    let body = serde_json::to_vec(&json!({"result":{"records":[record]}})).unwrap();
    let route = fleet_allow::live_route(&s.data, A).unwrap();
    let delivery = consent::WatchDelivery::listed_for_tests(&[&body], None).unwrap();
    s.data
        .approvals
        .apply_paired_watch_delivery(&route, Some(A), delivery);
    sync_asks(s);
}

#[test]
fn paired_settings_decline_is_unsigned_and_names_the_reviewed_round() {
    let (mut w, link, card) = settings();
    let prompt = signing::prompt(&mut w);
    link.reply_when(
        ANSWER,
        json!({}),
        served::answered_here(&card, "decline", NOW),
    );
    press(&mut w, "option-2");
    assert!(answers(&link).is_empty());
    w.rt.frame(1.);
    press(&mut w, "option-2");
    w.until("the decline on the paired computer", |_| {
        !answers(&link).is_empty()
    });
    assert_eq!(
        answers(&link),
        [json!({
            "elicitationId":card["elicitationId"],"expectedRound":0,"choiceId":"decline",
            "clientFeatures":["config-plan", "config-plan-files"]
        })]
    );
    assert_eq!(prompt.asked(), 0);
}

/// Without this computer's key there, the card offers to set approvals up,
/// as every card of a paired computer does, and doesn't send the person to a
/// phone they may not have. The set-up answers nothing.
#[test]
fn paired_settings_offers_set_up_where_the_other_computer_has_no_key_of_this_one() {
    use alfonso_core::panes::approval_key::SET_UP_APPROVALS;
    use alfonso_core::wire::consent::ON_YOUR_PHONE;
    let (mut w, link, _) = Window::paired(false);
    link.replace_reply_when(PAIRED, json!({}), &super::setup::off());
    let card = open_card(&mut w);
    let id = card["elicitationId"].as_str().unwrap().to_owned();
    let label = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|el| !el.exiting && el.key.as_deref() == Some("option-1"))
            .and_then(|el| el.label)
            .unwrap_or_default()
    };
    for _ in 0..200 {
        if label(&w.rt).starts_with(SET_UP_APPROVALS) {
            break;
        }
        w.rt.frame(0.05);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        label(&w.rt).starts_with(SET_UP_APPROVALS),
        "{}",
        label(&w.rt)
    );
    assert!(rect_of(&w.rt, "option-2").is_some(), "Decline stays");
    let texts: Vec<_> =
        w.rt.elements()
            .into_iter()
            .filter_map(|el| el.text)
            .collect();
    assert!(
        !texts.iter().any(|text| text.contains(ON_YOUR_PHONE)),
        "{texts:?}"
    );
    assert!(crate::panes::ask_dialog::settings_card::approvable_here(
        w.state(),
        None,
        &id
    ));
    settle_gate(&mut w);
    press(&mut w, "option-1");
    w.rt.frame(1.);
    press(&mut w, "option-1");
    w.rt.frame(1.);
    assert!(answers(&link).is_empty(), "set-up never answers the card");
}

/// The person starts to approve, turns the computer's check down and then
/// undoes the change instead. One press only readies that and says so for a
/// few seconds, so presses far apart never send it; two in a row do.
#[test]
fn paired_settings_undo_works_after_the_computers_check_was_turned_down() {
    let (mut w, link, card) = settings();
    w.linked();
    let prompt = signing::prompt(&mut w);
    link.reply_when(
        ANSWER,
        json!({}),
        served::answered_here(&card, "decline", NOW),
    );
    let again = |w: &Window| {
        let row = w.rt.elements().into_iter();
        let mut row = row.filter(|el| !el.exiting && el.key.as_deref() == Some("option-2"));
        let label = row.next().expect("Decline is drawn").label;
        label.unwrap_or_default().contains("Press again to answer")
    };
    press(&mut w, "option-1");
    w.until("the prompt", |_| prompt.asked() == 1);
    prompt.answer(alfonso_approval_key::CheckOutcome::CancelledOrDeclined);
    let id = card["elicitationId"].as_str().unwrap();
    w.until("the approval to end", |s| {
        s.data
            .settings_card(id, NOW, |_, rules| rules.under_way(id).is_none())
    });
    w.rt.frame(1.);
    assert!(!again(&w));
    for _ in 0..3 {
        press(&mut w, "option-2");
        w.rt.frame(0.1);
        assert!(again(&w), "a first press says what it waits for");
        for _ in 0..12 {
            w.rt.frame(0.5);
        }
        assert!(!again(&w) && answers(&link).is_empty());
    }
    press(&mut w, "option-2");
    w.rt.frame(1.);
    press(&mut w, "option-2");
    w.until("the decline on the paired computer", |_| {
        !answers(&link).is_empty()
    });
    assert_eq!(answers(&link)[0]["choiceId"], "decline");
}

#[test]
fn paired_settings_a_new_round_or_plan_during_confirmation_needs_a_new_press() {
    for next_round in [false, true] {
        let (mut w, link, mut card) = settings();
        let id = card["elicitationId"].as_str().unwrap().to_owned();
        let prompt = signing::prompt(&mut w);
        press(&mut w, "option-1");
        w.until("the original plan’s prompt", |_| prompt.asked() == 1);
        if next_round {
            card["round"] = json!(1);
        } else {
            card["configPlan"]["plan_digest"] = json!(format!("sha256:{}", "cd".repeat(32)));
        }
        w.rt.update(|s, _| listed(s, &card));
        prompt.answer(alfonso_approval_key::CheckOutcome::Approved);
        w.until("discarding the superseded signature", |s| {
            s.data
                .settings_card(&id, NOW, |_, rules| rules.under_way(&id).is_none())
        });
        assert!(answers(&link).is_empty());
        assert_eq!(prompt.asked(), 1);
        assert!(
            w.state()
                .data
                .settings_card(&id, NOW, |current, rules| rules.review(current).is_ok())
        );
    }
}

#[test]
fn paired_settings_late_approval_keeps_the_reissued_plan() {
    late_answer("approve");
}

#[test]
fn paired_settings_late_decline_keeps_the_reissued_plan() {
    late_answer("decline");
}

fn late_answer(choice: &str) {
    let (mut w, link, mut card) = settings();
    let id = card["elicitationId"].as_str().unwrap().to_owned();
    link.reply_when(ANSWER, json!({}), served::answered_here(&card, choice, NOW));
    let release = link.pause_reply(ANSWER);
    let prompt = signing::prompt(&mut w);
    if choice == "approve" {
        press(&mut w, "option-1");
        w.until("the first plan’s prompt", |_| prompt.asked() == 1);
        prompt.answer(alfonso_approval_key::CheckOutcome::Approved);
    } else {
        press(&mut w, "option-2");
        w.rt.frame(1.);
        press(&mut w, "option-2");
    }
    w.until("the original answer to reach the filing computer", |_| {
        !answers(&link).is_empty()
    });
    assert_eq!(answers(&link)[0]["choiceId"], choice);
    // The second request reuses the card ID and round. The reply to the
    // first request must leave the new one available for review.
    card["createdAtMs"] = json!(NOW - 500);
    card["configPlan"]["plan_digest"] = json!(format!("sha256:{}", "cd".repeat(32)));
    w.rt.update(|s, _| listed(s, &card));
    let latest = consent::card(&card).unwrap();
    assert!(w.state().data.approvals.cards.get(&id) == Some(&latest));
    retained::in_the_mailbox(&mut w, release);
    w.rt.frame(0.);
    assert!(
        w.state().data.approvals.cards.get(&id) == Some(&latest),
        "an old {choice} removed the replacement"
    );
    assert!(
        w.state()
            .data
            .settings_card(&id, NOW, |current, rules| rules.review(current).is_ok())
    );
    assert_eq!(answers(&link).len(), 1);
}

#[test]
fn paired_settings_only_the_displayed_link_may_receive_the_signed_decision() {
    for replace in [false, true] {
        let (mut w, link, card) = settings();
        let id = card["elicitationId"].as_str().unwrap();
        let prompt = signing::prompt(&mut w);
        link.reply_when(
            ANSWER,
            json!({}),
            served::answered_here(&card, "approve", NOW),
        );
        assert!(answers(&link).is_empty());
        press(&mut w, "option-1");
        w.until("the one approval prompt", |_| prompt.asked() == 1);
        assert_eq!(
            prompt.actions(),
            [alfonso_core::wire::app_confirm::approve_for_computer(
                "Workshop",
                card["title"].as_str().unwrap()
            )]
        );
        let other = paired(&w.approval);
        if replace {
            let old = number(w.state(), A);
            w.rt.update(|s, _| links(s, &other, None));
            w.until("the replacement connection", |s| number(s, A) != old);
        }
        prompt.answer(alfonso_approval_key::CheckOutcome::Approved);
        if replace {
            w.until("the old decision to end", |s| {
                s.data
                    .settings_card(id, NOW, |_, rules| rules.under_way(id).is_none())
            });
            assert!(answers(&link).is_empty() && answers(&other).is_empty());
        } else {
            w.until("the filing computer to receive the answer", |_| {
                !answers(&link).is_empty()
            });
            let [sent]: [Value; 1] = answers(&link).try_into().unwrap();
            assert_eq!(sent["expectedRound"], 0);
            assert_eq!(
                sent["clientFeatures"],
                json!(["config-plan", "config-plan-files"])
            );
            let statement: Value = serde_json::from_slice(
                &URL_SAFE_NO_PAD
                    .decode(sent["statement"].as_str().unwrap())
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(statement["v"], "ck-config-consent/v3");
            assert_eq!(statement["computer"], "01".repeat(32));
            assert_eq!(statement["device_fingerprint"], TEST_DEVICE_FINGERPRINT);
            assert_eq!(statement["pairing_id"], PAIRING);
            assert_eq!(statement["plan_digest"], card["configPlan"]["plan_digest"]);
            assert_eq!(statement["elicitation_id"], id);
            assert!(statement.get("local_key_fingerprint").is_none());
        }
        assert_eq!(prompt.asked(), 1);
    }
}
