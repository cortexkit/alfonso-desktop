//! A card that asks to change this computer's settings, on its own list:
//! one press, this computer's check, one signed answer. The key store is one
//! in memory and Approvals is the wire the test holds, so what a real check
//! or a real service would do is not shown here.

use std::sync::Arc;

use alfonso_approval_key::{CheckOutcome, GuardKind, KeyForm, memory::MemoryStore};
use alfonso_core::approval_registration::{LocalAction, LocalTarget, Rules as Registration, Slot};
use alfonso_core::panes::approval_key as words;
use alfonso_core::panes::ask_dialog::approval::ON_YOUR_PHONE;
use alfonso_core::wire::consent::{self, AnswerDelivery, Update};
use alfonso_core::wire::health::ModuleNames;
use alfonso_core::wire::paired_approval::local::{LocalRegistration, LocalStatus};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::json;

use super::*;
use crate::source::approval_key::store;
use crate::source::{ApprovalRecheck, ApprovalReply};

mod replaced;
mod returned;
mod value_boxes;

const EPOCH: u64 = 7;
const COMPUTER: &str = "358072d6365880d1aeea329adf9121383851ed21a28e3b75e965d0d2cd166254";
const APPROVE: usize = 0;
const DECLINE: usize = 1;

struct Window {
    rt: Runtime<App>,
    id: String,
    sent: Wire,
    checks: Rc<RefCell<Vec<u64>>>,
}

fn served(now: i64) -> serde_json::Value {
    let sample: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../fixtures/config-plan-local-v1.1/dedup-key.json"
    ))
    .unwrap();
    let mut card = sample["operator_reads"][0]["reply"]["result"]["records"][0].clone();
    card["createdAtMs"] = (now - 60_000).into();
    card["expiresAtMs"] = (now + 240_000).into();
    card
}

fn declares(provides: &[&str]) -> ModuleNames {
    let catalog = json!({"generation": 1, "modules": [{
        "module_id": "cingulate", "ready": true, "roles": [], "control_ops": [],
        "nonce_verified": true,
        "capabilities": {"provides": provides, "requires": [], "must_never_reach": []},
    }]});
    ModuleNames::from_catalog(&serde_json::from_value(catalog).unwrap())
}

/// This desktop's key in a store in memory whose check of the person ends
/// as `outcome`, and what this computer last said of it.
fn key(s: &mut App, outcome: CheckOutcome, registered: bool) {
    let memory = MemoryStore::default();
    let (form, guard) = (KeyForm::P256, GuardKind::PasswordOnly);
    memory
        .open(form, guard)
        .make_approval_if_absent(&store::slot())
        .unwrap();
    let keys = &mut s.data.approval_keys;
    keys.opener = store::Opener::Memory(memory, form, guard);
    keys.store = store::Store::default();
    keys.store.check_in_memory = Some(Arc::new(move |_| outcome));
    keys.system = words::System::Linux;
    keys.manual_replies = true;
    let (found, _) = store::look(&keys.store, &keys.opener);
    let Slot::Found(approval) = &found.approval else {
        panic!("the key in memory")
    };
    let fingerprint = hex::encode(approval.fingerprint());
    let mut rules = Registration::new(found);
    rules.observe_local_target(Some(LocalTarget {
        computer: "11111111111111111111111111111111".into(),
        epoch: EPOCH,
    }));
    rules.observe_local_check(true);
    let Some(LocalAction::Status(ticket, _)) = rules.read_local_status() else {
        panic!("a status read")
    };
    let computer = Some(COMPUTER.to_owned());
    rules.local_status_finished(
        &ticket,
        Ok(if registered {
            LocalStatus::Registered(LocalRegistration {
                fingerprint,
                registered_at_ms: 100,
                computer,
            })
        } else {
            LocalStatus::Absent { computer }
        }),
    );
    keys.registration = rules;
}

fn window(outcome: CheckOutcome, registered: bool, paired: Option<&'static str>) -> Window {
    window_for(outcome, registered, paired, served)
}

fn window_for(
    outcome: CheckOutcome,
    registered: bool,
    paired: Option<&'static str>,
    record: impl FnOnce(i64) -> Value + 'static,
) -> Window {
    let mut rt = window_of((1280., 800.));
    let (sent, checks) = (Wire::default(), Rc::new(RefCell::new(Vec::new())));
    let (wire, read) = (sent.clone(), checks.clone());
    rt.update(move |s, _| {
        s.model.source = Source::Live;
        s.data.sign_ins_transport_epoch = Some(EPOCH);
        s.data
            .apply_module_names(declares(&["config-plan-local/v1"]));
        s.data.projects.registry = Some(
            serde_json::from_value(json!({
                "workspaces": [
                    {"workspaceId": "example-workspace", "name": "Example workspace"},
                ],
                "projects": [
                    {"projectId": "A", "name": "Garden"},
                    {"projectId": "example-project", "name": "Example project"},
                    {"projectId": "long-project", "name": "Long project"},
                ],
            }))
            .unwrap(),
        );
        key(s, outcome, registered);
        let card = consent::card(&record(s.app_clock_ms())).unwrap();
        match paired {
            Some(computer) => {
                s.data.scene_paired(computer);
                s.data
                    .approvals
                    .apply_there(computer, Update::All(vec![card]))
            }
            None => s.data.approvals.apply(Update::All(vec![card])),
        };
        s.model.now = s.app_clock_ms();
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.ask_dialog.approval_wire = Some(Box::new(move |request| {
            wire.borrow_mut().push(request.clone());
            None
        }));
        s.panes.ask_dialog.approval_read = Some(Box::new(move |_, serial| {
            read.borrow_mut().push(serial);
        }));
    });
    settle(&mut rt, 3);
    let id = rt.state.data.approvals.cards.keys().next().unwrap().clone();
    open_in_dialog(&mut rt, &id);
    Window {
        rt,
        id,
        sent,
        checks,
    }
}

impl Window {
    fn drawn(&self, option: usize) -> bool {
        rect_of(&self.rt, &send::option_key(option)).is_some()
    }

    fn says(&self, words: &str) -> bool {
        top_of(&self.rt, words).is_some()
    }

    fn planned(&self) -> usize {
        let planned = self.rt.state.data.approval_keys.test_planned();
        planned
            .iter()
            .filter(|one| **one == "settings sign")
            .count()
    }

    /// The person's check ends, and the window takes what came of it.
    fn check(&mut self) {
        self.rt.update(|s, _| s.data.test_settings_sign());
        settle(&mut self.rt, 3);
    }

    fn answer(&mut self, result: AnswerDelivery) {
        let request = self.sent.borrow().last().unwrap().clone();
        self.rt.update(move |s, _| {
            s.data
                .approval_replies
                .push(ApprovalReply { request, result });
        });
        settle(&mut self.rt, 3);
    }

    fn open_dialog(&self) -> bool {
        self.rt.state.windows.first().dialog.is_some()
    }
}

fn params(request: &AnswerRequest) -> serde_json::Value {
    let body: serde_json::Value = serde_json::from_slice(request.body()).unwrap();
    body["params"].clone()
}

fn filed_project_card() -> Value {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/config-plan-filed-v1/project-file-with-decline-does.json"
    ))
    .unwrap();
    let reads = sample["operator_reads"].as_array().unwrap();
    let list = reads
        .iter()
        .find(|row| row["route"] == "local_desktop" && row["method"] == "consent.list_pending")
        .unwrap();
    let card = list["reply"]["result"]["records"][0].clone();
    assert_eq!(card["options"][0]["label"], "Use the new settings");
    assert_eq!(card["changedBy"][0]["authors"][0]["by"], "tool");
    card
}

fn filed_project() -> Window {
    window_for(CheckOutcome::Approved, true, None, |_| filed_project_card())
}

#[test]
fn tagged_filed_settings_cards_show_one_title_and_the_decline_action() {
    for (name, decline) in [
        ("own-file", "Don’t use the new settings"),
        ("own-file-with-decline-does", "Undo the change"),
        ("service-settings", "Don’t use the new settings"),
        ("service-settings-with-decline-does", "Undo the change"),
        ("project-file", "Keep the approved ones"),
        ("project-file-with-decline-does", "Keep the approved ones"),
        ("program-before-write", "Don’t use the new settings"),
    ] {
        let path = format!("fixtures/config-plan-filed-v1.1/{name}.json");
        let sample: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        for read in sample["operator_reads"].as_array().unwrap() {
            let record = match read["method"].as_str().unwrap() {
                "consent.list_pending" => &read["reply"]["result"]["records"][0],
                "consent.get" => &read["reply"]["result"],
                "consent.watch_pending" => &read["item"]["card"],
                method => panic!("{path}: {method}"),
            };
            assert_eq!(record["title"], "Settings change approval", "{path}");
            assert_eq!(record["requesterName"], "CortexKit settings", "{path}");
            consent::card(record).unwrap_or_else(|error| panic!("{path}: {error}"));
            if read["route"] == "local_desktop" && read["method"] == "consent.list_pending" {
                let record = record.clone();
                let w = window_for(CheckOutcome::Approved, true, None, |_| record);
                assert!(w.drawn(DECLINE) && w.says(decline), "{path}: {decline}");
                for text in ["CortexKit settings", "Review the settings changes."] {
                    assert_eq!(
                        w.rt.elements()
                            .iter()
                            .filter(|e| !e.exiting && e.text.as_deref() == Some(text))
                            .count(),
                        1,
                        "{path}: {text}"
                    );
                }
                assert!(!w.says("Settings change approval"), "{path}");
                assert!(w.sent.borrow().is_empty());
            }
        }
    }
}

#[test]
fn settings_card_names_the_writer_and_quotes_the_workers_command() {
    let own: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/config-plan-filed-v1/own-file.json"
    ))
    .unwrap();
    let own = own["operator_reads"][0]["reply"]["result"]["records"][0].clone();
    for (name, record) in [("own", own), ("project", filed_project_card())] {
        let authors = record["changedBy"][0]["authors"].clone();
        let mut w = window_for(CheckOutcome::Approved, true, None, |_| record);
        w.rt.update(|s, _| {
            for (i, writer) in authors.as_array().unwrap().iter().enumerate() {
                s.model.agents[i].id = writer["agent_id"].as_str().unwrap().into();
                s.model.agents[i].name = ["Cedar", "Maple"][i].into();
            }
        });
        settle(&mut w.rt, 3);
        assert!(w.says("Changed by Cedar"));
        assert!(!w.says("Changed by Maple"));
        if name == "own" {
            assert!(w.says("Changed while a command of one of Maple’s workers ran."));
            assert!(w.says("The worker wrote: “Tidy the settings”"));
        }
        assert!(w.sent.borrow().is_empty());
    }
}

#[test]
fn a_changed_writer_during_confirmation_needs_a_new_press_on_the_same_plan() {
    let mut w = filed_project();
    crate::screen_tests::read_card(&mut w.rt);
    hit(&mut w.rt, &send::option_key(APPROVE), 0.);
    assert_eq!(w.planned(), 1);
    w.rt.update(|s, _| {
        let mut updated = filed_project_card();
        updated["changedBy"][0]["authors"] =
            json!([{"by":"command","description":"Check the lines"}]);
        let card = consent::card(&updated).unwrap();
        s.data.approvals.apply(Update::Changed(Box::new(card)));
    });
    w.check();
    assert!(w.sent.borrow().is_empty());
    assert!(w.says(alfonso_core::wire::vault_answer::STALE));
    crate::screen_tests::read_card(&mut w.rt);
    w.rt.frame(1.);
    hit(&mut w.rt, &send::option_key(APPROVE), 0.);
    w.check();
    let sent = w.sent.borrow();
    assert_eq!(sent.len(), 1);
    assert_eq!(params(&sent[0])["choiceId"], "approve");
    assert!(!params(&sent[0]).to_string().contains("Check the lines"));
}

#[test]
fn the_settings_action_neither_renames_setup_nor_repeats_an_unknown_label() {
    let _apart = alfonso_core::approval_registration::first_allow::switch(false);
    let setup = window_for(CheckOutcome::Approved, false, None, |_| {
        filed_project_card()
    });
    assert!(setup.says(words::SET_UP_APPROVALS));
    assert!(!setup.says("Use the new settings"));
    assert!(setup.sent.borrow().is_empty());

    let other = window_for(CheckOutcome::Approved, true, None, |_| {
        let mut card = filed_project_card();
        card["options"][APPROVE]["label"] = json!("A different action");
        card
    });
    assert!(other.drawn(APPROVE) && other.says(words::APPROVE));
    assert!(!other.says("A different action"));
    assert!(other.sent.borrow().is_empty());
}

#[test]
fn a_filed_project_edit_does_not_claim_a_person_changed_the_file() {
    let w = filed_project();
    assert!(w.says("This computer's settings") && !w.says("Connected Devices asks"));
    assert!(w.says("Project: Garden"));
    assert!(w.says("Accepts changes to .cortexkit/a.jsonc in /home/example/repos/project"));
    assert!(w.sent.borrow().is_empty());
}

#[test]
fn the_project_card_keeps_the_approved_action_until_verification_starts() {
    let mut w = filed_project();
    assert!(w.drawn(APPROVE) && w.drawn(DECLINE));
    assert!(w.says(
        "If you keep the approved ones, the file stays as it is and its new values have no effect."
    ));
    assert!(w.says("Keep the approved ones"));
    assert!(w.says("Use the new settings"));
    crate::screen_tests::read_card(&mut w.rt);
    hit(&mut w.rt, &send::option_key(APPROVE), 0.);
    assert!(w.says(words::WAITING));
    assert_eq!((w.planned(), w.sent.borrow().len()), (1, 0));
    w.check();
    let sent = w.sent.borrow();
    assert_eq!(sent.len(), 1);
    assert_eq!(params(&sent[0])["choiceId"], "approve");
}

#[test]
fn decline_explains_the_project_file_without_reusing_a_different_cards_note() {
    const NOTE: &str =
        "If you keep the approved ones, the file stays as it is and its new values have no effect.";
    let mut legacy = filed_project_card();
    legacy
        .as_object_mut()
        .unwrap()
        .remove("declineDoes")
        .unwrap();
    assert_eq!(legacy["answerNote"], NOTE);
    let mut different = legacy.clone();
    different["declineDoes"] = json!("restores_the_file");
    let mut unknown = legacy.clone();
    unknown["answerNote"] = json!("A different action");
    for (record, shown, label) in [
        (legacy, true, "Keep the approved ones"),
        (different, false, "Undo the change"),
        (unknown, false, "Don’t use the new settings"),
    ] {
        let w = window_for(CheckOutcome::Approved, true, None, |_| record);
        assert!(w.drawn(DECLINE) && w.says(label));
        assert_eq!(w.says(NOTE), shown);
        assert!(!w.says("A different action"));
        assert!(w.sent.borrow().is_empty());
    }
}

#[test]
fn only_a_confirmed_file_restore_offers_undo() {
    for (effect, label) in [
        (None, "Don’t use the new settings"),
        (Some("other"), "Don’t use the new settings"),
        (Some("restores_the_file"), "Undo the change"),
    ] {
        let w = window_for(CheckOutcome::Approved, true, None, move |now| {
            let mut card = served(now);
            card.as_object_mut().unwrap().remove("declineDoes");
            if let Some(value) = effect {
                card["declineDoes"] = json!(value);
            }
            card["options"][DECLINE]["label"] = json!("Undo the change");
            card
        });
        assert!(w.drawn(DECLINE) && w.says(label));
        assert_eq!(
            w.says("Undo the change"),
            effect == Some("restores_the_file")
        );
        assert_eq!(w.planned(), 0);
        assert!(w.sent.borrow().is_empty());
    }
}

#[test]
fn one_press_sends_one_signed_answer_after_the_check() {
    let mut w = window(CheckOutcome::Approved, true, None);
    assert!(w.drawn(APPROVE) && !w.says(ON_YOUR_PHONE));
    assert!(!w.says("Connected Devices asks"));
    assert_eq!(
        w.rt.elements()
            .into_iter()
            .filter(|e| !e.exiting && e.text.as_deref() == Some("This computer's settings"))
            .count(),
        1
    );
    assert!(w.says("Only in Example project"));
    hit(&mut w.rt, &send::option_key(APPROVE), 0.);
    assert_eq!((w.planned(), w.sent.borrow().len()), (1, 0));
    assert!(w.says(words::WAITING) && w.says(words::HERE_VERIFY));
    // While the check is open neither choice, by any key, does anything.
    number(&mut w.rt, "1");
    number(&mut w.rt, "2");
    hit(&mut w.rt, &send::option_key(DECLINE), 0.);
    assert_eq!((w.planned(), w.sent.borrow().len()), (1, 0));
    w.check();
    let sent = w.sent.borrow().clone();
    let [request] = sent.as_slice() else {
        panic!("one answer: {}", sent.len())
    };
    let sent = params(request);
    assert_eq!(sent["choiceId"], "approve");
    assert_eq!(
        sent["clientFeatures"],
        json!(["config-plan", "config-plan-files"])
    );
    assert_eq!(sent["expectedRound"], 0);
    let statement: serde_json::Value = serde_json::from_slice(
        &URL_SAFE_NO_PAD
            .decode(sent["statement"].as_str().unwrap())
            .unwrap(),
    )
    .unwrap();
    assert_eq!(statement["v"], "ck-config-consent-local/v1");
    assert_eq!(statement["computer"], COMPUTER);
    assert_eq!(statement["elicitation_id"], w.id.as_str());
    let card = &w.rt.state.data.approvals.cards[&w.id];
    assert!(card.plan.is_some());
    w.answer(AnswerDelivery::Settled(consent::Answered::Taken));
    assert!(!w.open_dialog(), "a taken answer closes the card");
    assert_eq!(w.sent.borrow().len(), 1);
}

#[test]
fn a_declined_check_sends_nothing_and_leaves_the_card_to_approve_again() {
    for (outcome, line) in [
        (CheckOutcome::CancelledOrDeclined, words::DECLINED_APPROVAL),
        (CheckOutcome::Unavailable, words::CANT_CONFIRM_NOW),
    ] {
        let mut w = window(outcome, true, None);
        hit(&mut w.rt, &send::option_key(APPROVE), 0.);
        w.check();
        assert!(w.sent.borrow().is_empty());
        assert!(w.open_dialog() && w.says(line), "{line}");
        number(&mut w.rt, "1");
        assert_eq!(w.planned(), 1, "another press may follow");
    }
}

#[test]
fn a_card_that_changes_during_the_check_sends_nothing_and_says_so() {
    let mut w = window(CheckOutcome::Approved, true, None);
    hit(&mut w.rt, &send::option_key(APPROVE), 0.);
    w.rt.update(|s, _| {
        let mut card = served(s.app_clock_ms());
        card["configPlan"]["plan_digest"] = format!("sha256:{}", "0".repeat(64)).into();
        let card = consent::card(&card).unwrap();
        s.data.approvals.apply(Update::Changed(Box::new(card)));
    });
    w.check();
    assert!(w.sent.borrow().is_empty());
    assert!(w.says(alfonso_core::wire::vault_answer::STALE));
    assert!(
        w.drawn(APPROVE),
        "the changed card can be approved as it is"
    );
}

#[test]
fn a_dialog_closed_during_the_check_sends_nothing_and_frees_the_card() {
    let mut w = window(CheckOutcome::Approved, true, None);
    hit(&mut w.rt, &send::option_key(APPROVE), 0.);
    w.rt.update(|s, _| {
        let first = s.windows.first_id();
        s.close_dialog(first);
    });
    settle(&mut w.rt, 2);
    let id = w.id.clone();
    open_in_dialog(&mut w.rt, &id);
    assert!(w.says(words::WAITING), "the check is still open");
    w.check();
    assert!(w.sent.borrow().is_empty());
    assert!(w.drawn(APPROVE) && !w.says(words::WAITING));
}

#[test]
fn a_late_receipt_or_readback_cannot_close_a_replacement_settings_card() {
    for readback in [false, true] {
        for reopen in [false, true] {
            let mut w = window(CheckOutcome::Approved, true, None);
            let id = w.id.clone();
            hit(&mut w.rt, &send::option_key(APPROVE), 0.);
            w.check();
            assert_eq!(w.sent.borrow().len(), 1);
            if readback {
                w.answer(AnswerDelivery::Uncertain("lost".into()));
                assert_eq!(w.checks.borrow().len(), 1);
            }
            if reopen {
                w.rt.update(|s, _| s.close_dialog(s.windows.first_id()));
            }
            let before = w.rt.state.data.approvals.cards[&id].created_at;
            let mut record = served(before + 60_001);
            record["configPlan"]["plan_digest"] = format!("sha256:{}", "cd".repeat(32)).into();
            let fresh = consent::card(&record).unwrap();
            assert_eq!(fresh.created_at, before + 1);
            w.rt.update(|s, _| {
                s.data
                    .approvals
                    .apply(Update::Changed(Box::new(fresh.clone())));
                s.model.asks = crate::source::model(&s.data, s.model.now).asks;
            });
            if reopen {
                open_in_dialog(&mut w.rt, &id);
            }
            if readback {
                let serial = w.checks.borrow()[0];
                w.rt.update(|s, _| {
                    s.data.approval_rechecks.push(ApprovalRecheck {
                        serial,
                        result: Ok(None),
                    })
                });
                settle(&mut w.rt, 3);
            } else {
                w.answer(AnswerDelivery::Settled(consent::Answered::Taken));
            }
            assert!(w.rt.state.data.approvals.cards.get(&id) == Some(&fresh));
            assert!(w.drawn(APPROVE), "readback={readback}, reopen={reopen}");
            assert_eq!(w.sent.borrow().len(), 1);
            number(&mut w.rt, "1");
            assert_eq!(w.planned(), 1, "only the new press asks for confirmation");
        }
    }
}

#[test]
fn a_lost_answer_is_read_back_once_and_never_sent_again() {
    let mut w = window(CheckOutcome::Approved, true, None);
    hit(&mut w.rt, &send::option_key(APPROVE), 0.);
    w.check();
    w.answer(AnswerDelivery::Uncertain("the reply was lost".into()));
    assert_eq!(w.checks.borrow().len(), 1, "one read of the list");
    // The list still holds the card: it wasn't answered. This app makes no
    // second approval of it.
    let serial = w.checks.borrow()[0];
    let id = w.id.clone();
    w.rt.update(move |s, _| {
        let card = s.data.approvals.cards[&id].clone();
        s.data.approval_rechecks.push(ApprovalRecheck {
            serial,
            result: Ok(Some(card)),
        });
    });
    settle(&mut w.rt, 3);
    assert!(w.says(words::HERE_NOT_TAKEN));
    assert!(!w.drawn(APPROVE) && w.drawn(DECLINE));
    number(&mut w.rt, "1");
    assert_eq!((w.planned(), w.sent.borrow().len()), (0, 1));
    assert_eq!(w.checks.borrow().len(), 1);
    // Opened again, it is still the phone's.
    w.rt.update(|s, _| {
        let first = s.windows.first_id();
        s.close_dialog(first);
    });
    let id = w.id.clone();
    open_in_dialog(&mut w.rt, &id);
    assert!(w.says(ON_YOUR_PHONE) && !w.drawn(APPROVE));
}

#[test]
fn a_lost_answer_whose_card_left_the_list_ends_the_card() {
    let mut w = window(CheckOutcome::Approved, true, None);
    hit(&mut w.rt, &send::option_key(APPROVE), 0.);
    w.check();
    w.answer(AnswerDelivery::Uncertain("the reply was lost".into()));
    let serial = w.checks.borrow()[0];
    w.rt.update(move |s, _| {
        s.data.approval_rechecks.push(ApprovalRecheck {
            serial,
            result: Ok(None),
        });
    });
    settle(&mut w.rt, 3);
    assert!(w.says(alfonso_core::panes::ask_dialog::NO_LONGER_WAITING));
    number(&mut w.rt, "1");
    assert_eq!((w.planned(), w.sent.borrow().len()), (0, 1));
}

#[test]
fn a_refused_answer_leaves_only_decline() {
    let mut w = window(CheckOutcome::Approved, true, None);
    hit(&mut w.rt, &send::option_key(APPROVE), 0.);
    w.check();
    w.answer(AnswerDelivery::NotTaken("refused".into()));
    assert!(w.says(words::HERE_NOT_TAKEN) && !w.drawn(APPROVE));
    // Declining takes the two presses it takes on every card.
    number(&mut w.rt, "2");
    number(&mut w.rt, "2");
    let sent = w.sent.borrow().clone();
    assert_eq!(sent.len(), 2);
    let declined = params(&sent[1]);
    assert_eq!(
        declined,
        json!({
            "choiceId": "decline", "clientFeatures": ["config-plan", "config-plan-files"],
            "elicitationId": w.id, "expectedRound": 0,
        })
    );
}

#[test]
fn a_paired_card_without_a_verified_link_offers_only_decline_and_the_phone() {
    let mut w = window(
        CheckOutcome::Approved,
        true,
        Some("22222222222222222222222222222222"),
    );
    assert!(w.says(ON_YOUR_PHONE));
    assert!(!w.drawn(APPROVE) && w.drawn(DECLINE));
    number(&mut w.rt, "1");
    number(&mut w.rt, "1");
    assert_eq!((w.planned(), w.sent.borrow().len()), (0, 0));
}

#[test]
fn a_card_stays_on_the_phone_while_approvals_doesnt_take_a_signature_from_here() {
    let mut w = window(CheckOutcome::Approved, true, None);
    w.rt.update(|s, _| s.data.apply_module_names(declares(&[])));
    settle(&mut w.rt, 3);
    assert!(w.says(ON_YOUR_PHONE) && !w.drawn(APPROVE));
    // Nor in a window that only looks.
    let mut w = window(CheckOutcome::Approved, true, None);
    w.rt.update(|s, _| s.windows.first_mut().gate.look_only());
    settle(&mut w.rt, 3);
    assert!(w.says(ON_YOUR_PHONE) && !w.drawn(APPROVE));
}

#[test]
fn set_up_and_approve_are_separate_presses_the_keyboard_alone_can_make() {
    let _apart = alfonso_core::approval_registration::first_allow::switch(false);
    let mut w = window(CheckOutcome::Approved, false, None);
    assert!(w.says(words::SET_UP_APPROVALS) && w.says(words::HERE_NOT_SET_UP));
    assert!(!w.says(ON_YOUR_PHONE));
    // As every card's set-up step: the first press readies it.
    number(&mut w.rt, "1");
    number(&mut w.rt, "1");
    let planned = w.rt.state.data.approval_keys.test_planned();
    assert!(planned.contains(&"local register"), "{planned:?}");
    assert_eq!((w.planned(), w.sent.borrow().len()), (0, 0));
    assert!(w.says(words::SETTING_UP));

    // Registered, the same card takes its Approve from the keyboard.
    let mut w = window(CheckOutcome::Approved, true, None);
    number(&mut w.rt, "1");
    assert_eq!(w.planned(), 1);
    w.check();
    assert_eq!(w.sent.borrow().len(), 1);
}

#[test]
fn the_list_says_on_your_phone_only_where_that_is_so() {
    let here = |w: &Window| {
        crate::panes::ask_dialog::settings_card::approvable_here(&w.rt.state, None, &w.id)
    };
    assert!(here(&window(CheckOutcome::Approved, true, None)));
    assert!(here(&window(CheckOutcome::Approved, false, None)));
    let elsewhere = Some("22222222222222222222222222222222");
    assert!(!here(&window(CheckOutcome::Approved, true, elsewhere)));
}

/// Replaces the plan of the open card with `plan`.
fn plan(w: &mut Window, plan: serde_json::Value) {
    w.rt.update(move |s, _| {
        let mut card = served(s.app_clock_ms());
        card["configPlan"] = plan;
        let card = consent::card(&card).unwrap();
        s.data.approvals.apply(Update::Changed(Box::new(card)));
    });
    settle(&mut w.rt, 3);
}

/// However long the paths in a plan are, all of each shows above the
/// answers, which stay in the window, and Approve signs the plan once its
/// end was in sight.
#[test]
fn a_plan_of_files_shows_whole_with_both_answers_in_sight() {
    let mut w = window(CheckOutcome::Approved, true, None);
    let long = super::super::settings_card_scenes::long_paths();
    let folder = long["files"][0]["folder"].as_str().unwrap().to_owned();
    plan(&mut w, long);
    assert!(w.says(&format!(
        "Changes .cortexkit/example-module.jsonc in {folder}"
    )));
    assert!(w.says(&format!("{folder}/settings.jsonc")));
    assert!(w.says("Project: Long project") && w.says("Workspace: Example workspace"));
    assert!(w.says("Projects affected: Example project, Long project"));
    for option in [APPROVE, DECLINE] {
        let [_, top, _, height] = rect_of(&w.rt, &send::option_key(option)).unwrap();
        assert!(
            top >= 0. && top + height <= 800.,
            "{option}: {top} {height}"
        );
    }
    crate::screen_tests::read_card(&mut w.rt);
    hit(&mut w.rt, &send::option_key(APPROVE), 0.);
    w.check();
    assert_eq!(params(&w.sent.borrow()[0])["choiceId"], "approve");
}

/// A card served without a part of its plan says nothing of that part and
/// offers only Decline, and so does one for a workspace with no known name.
#[test]
fn a_plan_with_a_part_left_out_or_unnamed_offers_only_decline() {
    let mut w = window(CheckOutcome::Approved, true, None);
    let mut left_out = super::super::settings_card_scenes::long_paths();
    left_out.as_object_mut().unwrap().remove("files");
    left_out["other_sections"] = json!({"not_shown": ["files"]});
    let mut unnamed = super::super::settings_card_scenes::long_paths();
    unnamed["files"][1]["scope_id"] = "unlisted".into();
    for served in [left_out, unnamed] {
        plan(&mut w, served);
        assert!(w.says(ON_YOUR_PHONE));
        assert!(!w.drawn(APPROVE) && w.drawn(DECLINE));
    }
    assert!(w.says("In one workspace"));
}

/// On a computer without a key store the vault keeps the key, and it signs no
/// change of settings: before set-up and after it the card leaves the answer
/// to the phone and keeps Decline, also where a first Approve would set
/// approvals up.
#[test]
fn a_computer_without_a_key_store_leaves_settings_to_the_phone() {
    use alfonso_core::approval_registration::{KeyFailure, Keys};
    let _first = alfonso_core::approval_registration::first_allow::switch(true);
    let mut w = window(CheckOutcome::Approved, false, None);
    w.rt.update(|s, _| {
        let rules = &mut s.data.approval_keys.registration;
        rules.observe_keys(Keys {
            approval: Slot::Blocked(KeyFailure::NoStore),
            deposit: Slot::Missing,
        });
        let Some(LocalAction::VaultStatus(ticket, _)) = rules.read_vault_key() else {
            panic!("a question to the vault")
        };
        rules.vault_key_finished(
            &ticket,
            Ok(alfonso_core::wire::paired_approval::vault_kept::KeyState::None),
        );
        assert!(rules.prepare_local_setup().is_some(), "set-up is offered");
        s.data.approval_keys.changed();
    });
    settle(&mut w.rt, 3);
    assert!(w.says(ON_YOUR_PHONE));
    assert!(!w.drawn(APPROVE) && w.drawn(DECLINE));
    number(&mut w.rt, "1");
    assert_eq!((w.planned(), w.sent.borrow().len()), (0, 0));
}

/// Puts the card of one of Approvals' samples with words in place of the open
/// one, as a watch of the list does.
fn say(w: &mut Window, sample: &serde_json::Value) {
    let sample = sample.clone();
    w.rt.update(move |s, _| {
        let mut card = served(s.app_clock_ms());
        for member in ["configPlan", "fieldTexts", "fieldDirections"] {
            card[member] = sample[member].clone();
        }
        let card = consent::card(&card).unwrap();
        s.data.approvals.apply(Update::Changed(Box::new(card)));
    });
    settle(&mut w.rt, 3);
}

/// One plan filed twice, in other words the second time.
fn reworded() -> [serde_json::Value; 2] {
    let sample: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../fixtures/config-plan-texts-v1/changed-in-place.json"
    ))
    .unwrap();
    [0, 1].map(|at| sample["open_page"]["items"][at]["card"].clone())
}

/// A card's words stand in place of the path and the values, which a press on
/// the change shows under them, with the pointer or the keyboard.
#[test]
fn a_change_in_words_shows_what_the_file_holds_when_pressed() {
    use crate::panes::settings::file_change::exact_key;

    let mut w = window(CheckOutcome::Approved, true, None);
    say(&mut w, &reworded()[0]);
    for words in [
        "Example Tools",
        "Ask before sending",
        "On",
        "Off",
        "Loosens a protection",
        "Waiting time",
        "2 h 15 min",
    ] {
        assert!(w.says(words), "{words}");
    }
    assert!(!w.says("Tightens a protection"));
    assert!(!w.says("/ask_before_sending") && !w.says("true"));

    hit(&mut w.rt, &exact_key(0), 0.);
    assert!(w.says("/ask_before_sending") && w.says("true") && w.says("false"));
    assert!(
        w.says("Off") && !w.says("/wait"),
        "the words stay, and one row opens"
    );
    // The press left the keyboard on the row.
    press(&mut w.rt, Key::Enter);
    settle(&mut w.rt, 2);
    assert!(!w.says("/ask_before_sending"));
    assert_eq!((w.planned(), w.sent.borrow().len()), (0, 0));
    assert!(w.open_dialog());
}

/// Words that change while the card is open are drawn in place, and an
/// Approve pressed on the earlier ones sends nothing.
#[test]
fn new_words_show_in_place_and_end_a_press_made_on_the_old_ones() {
    let [before, after] = reworded();
    let mut w = window(CheckOutcome::Approved, true, None);
    say(&mut w, &before);
    hit(&mut w.rt, &send::option_key(APPROVE), 0.);
    assert_eq!(w.planned(), 1);
    say(&mut w, &after);
    assert!(w.says("How long to wait") && w.says("Tightens a protection"));
    assert!(!w.says("Waiting time"));
    w.check();
    assert!(w.sent.borrow().is_empty());
    assert!(w.says(alfonso_core::wire::vault_answer::STALE));

    // A press on the words as they are now goes through. Without time in
    // between it would be the second of a double click.
    w.rt.frame(1.);
    hit(&mut w.rt, &send::option_key(APPROVE), 0.);
    w.check();
    let sent = w.sent.borrow().clone();
    assert_eq!(sent.len(), 1);
    let sent = params(&sent[0]).to_string();
    assert!(!sent.contains("How long to wait"));
}
