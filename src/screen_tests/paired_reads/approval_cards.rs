//! A paired computer's card that needs the person there, answered from this
//! computer once it is set up for that computer: the card as drawn and
//! what its presses send. Before set-up one Set up approvals row stands in
//! the first grant's place; once set up, the card's grants answer as any
//! card's do, through its picks and its readiness, with each label kept.

use alfonso_core::panes::approval_key::System;
use alfonso_core::wire::paired_approval::PairingFacts;
use rune::{Key, KeyEvent, Mods};

use super::approvals::{
    CARD, answer, answers, cases, hit, listing, open_from_the_bar, window_paired_with,
};
use super::*;
use crate::screen_tests::rect_of;

/// A served paired list holding `record` as its one card.
fn listed(record: &Value) -> Vec<u8> {
    let mut list = json_of(include_str!(
        "../../../fixtures/basal-flow-install-cards-served-v1.2/phone-list-pending.json"
    ));
    list["result"]["records"] = json!([record]);
    bytes(&list)
}

/// Test VM, listing `record` and taking every answer as Cingulate's recorded
/// decline reply, so the card stays to be read.
fn test_vm(record: &Value) -> Arc<Recorder> {
    let recorder = Recorder::new();
    recorder
        .events(
            "consent.watch_pending",
            vec![bytes(&json!({"type": "reread"}))],
        )
        .reply("consent.list_pending", listed(record))
        .reply(
            "consent.answer",
            bytes(&cases()["decline"]["reply"]["body"]),
        );
    recorder
}

/// Cingulate's sample card with lists to pick from, needing the person's
/// check, as Test VM lists it.
fn picks_card() -> Value {
    let mut record = cases()["desktop_pending"]["reply"]["body"]["result"].clone();
    record["elicitationId"] = json!(CARD);
    record["requirePresence"] = json!(true);
    record
}

/// The Basal install card needing the person's check, with two grants.
fn two_grants() -> Value {
    let list: Value = serde_json::from_slice(&listing(true)).unwrap();
    let mut record = list["result"]["records"][0].clone();
    record["options"] = json!([
        {"effect": "grant", "id": "approve", "label": "Allow once"},
        {"effect": "grant", "id": "approve_task", "label": "Allow for this task"},
        {"effect": "decline", "id": "decline", "label": "Decline"},
    ]);
    record
}

/// This computer's keys, and Test VM's record of them: registered there
/// when `registered`, with a Mac's check.
fn pairing() -> PairingFacts {
    PairingFacts {
        computer: "01".repeat(32),
        device_fingerprint: "e802086ad6a1e16b78352ad7296d2aab".into(),
        pairing_id: "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:0".into(),
    }
}

fn bind(w: &mut Paired, registered: bool) {
    let facts = pairing();
    w.rt.update(|s, _| {
        s.data.approval_keys.test_bind(WORKSHOP, &facts, registered);
        s.data.approval_keys.system = System::Mac;
    });
    w.idle();
}

/// The words option `index`'s row shows, if it is drawn.
fn label(rt: &Runtime<App>, index: usize) -> Option<String> {
    let key = format!("ask-option-{index}-label");
    rt.elements()
        .into_iter()
        .find(|node| !node.exiting && node.key.as_deref() == Some(key.as_str()))
        .and_then(|node| node.text)
}

fn number_key(w: &mut Paired, digit: &str) {
    w.rt.key(KeyEvent {
        key: Key::Text(digit.into()),
        mods: Mods::default(),
    });
    w.idle();
}

/// What this computer's Connected Devices was asked to set up.
fn set_ups(w: &Paired) -> usize {
    w.here
        .asked()
        .iter()
        .filter(|asked| asked.method == "callosum.approval_key_confirm")
        .count()
}

fn command_card(presence: bool, always: bool) -> (Paired, Arc<Recorder>) {
    reread_command(presence, always, |_| {})
}

fn reread_command(
    presence: bool,
    always: bool,
    change: impl FnOnce(&mut Value),
) -> (Paired, Arc<Recorder>) {
    use crate::panes::ask_dialog::sandbox_scenes;
    let now = crate::screen_tests::approval_time();
    let mut record = if always {
        sandbox_scenes::always_vector(now, true)
    } else {
        sandbox_scenes::vector(now, false)
    };
    record["elicitationId"] = json!(CARD);
    if presence {
        record["requirePresence"] = json!(true);
    } else {
        assert!(record.get("requirePresence").is_none());
    }
    // A reply to a different card would deliberately trigger a second list
    // read. Use replies containing the exact card this computer listed.
    let mut again = record.clone();
    change(&mut again);
    let vm = Recorder::new();
    vm.events(
        "consent.watch_pending",
        vec![bytes(&json!({"type":"reread"}))],
    )
    .reply("consent.list_pending", listed(&record))
    .reply("consent.get", bytes(&json!({"result":again})));
    let ordinary = json_of(include_str!(
        "../../../fixtures/sandbox-escape-v1/cases.json"
    ));
    let extended = json_of(include_str!(
        "../../../fixtures/sandbox-escape-v1/always.json"
    ));
    for (sample, worktrees) in [
        (&ordinary["run-once"], None),
        (&ordinary["decline"], None),
        (&extended["always-with-checkbox"], Some(true)),
        (&extended["always-with-checkbox"], Some(false)),
    ] {
        let mut reply = sample["reply"].clone();
        let receipt = &mut reply["result"]["elicitation"];
        let mut pattern = json!({"choiceId": receipt["answeredChoiceId"]});
        for field in [
            "elicitationId",
            "createdAtMs",
            "expiresAtMs",
            "options",
            "subject",
            "sandboxEscape",
        ] {
            receipt[field] = record[field].clone();
        }
        receipt["answeredAtMs"] = json!(now + 1);
        if presence {
            receipt["requirePresence"] = json!(true);
        }
        if let Some(include) = worktrees {
            pattern["includeWorktrees"] = json!(include);
            receipt["includeWorktrees"] = json!(include);
        }
        vm.reply_when("consent.answer", pattern, bytes(&reply));
    }
    (window_paired_with(&vm), vm)
}

#[test]
fn paired_refresh_a_waiter_renewal_is_not_a_new_command() {
    for always in [false, true] {
        let (mut w, vm) = reread_command(true, always, |row| {
            row["blockUntilMs"] = json!(row["expiresAtMs"].as_i64().unwrap() - 1);
        });
        ready_command(&mut w);
        open_from_the_bar(&mut w);
        crate::screen_tests::read_card(&mut w.rt);
        hit(&mut w, if always { "option-2" } else { "option-1" }, 0.);
        let choice = if always {
            "always_programs"
        } else {
            "run_once"
        };
        w.until("command checked", |_| vm.answered("consent.get") == 1);
        w.until("the checked command settled or asked again", |rt| {
            !rt.state.data.approvals.cards.contains_key(CARD)
                || drawn(
                    rt,
                    alfonso_core::panes::ask_dialog::approval::sheet::NOT_ANSWERED,
                )
        });
        assert_eq!(answers(&vm), [(CARD.into(), choice.into())]);
        assert!(answers(&w.here).is_empty());
    }
}

#[test]
fn paired_refresh_a_changed_command_stays_on_its_computer_for_decline() {
    let (mut w, vm) = reread_command(true, false, |row| {
        row["sandboxEscape"]["reason"] = json!("A different explanation");
    });
    ready_command(&mut w);
    open_from_the_bar(&mut w);
    hit(&mut w, "option-1", 0.);
    w.until("the reviewed card changed", |rt| {
        drawn(rt, "A different explanation")
    });
    assert!(answers(&vm).is_empty());
    assert_eq!(w.rt.state.data.approvals.computer_of(CARD), Some(WORKSHOP));
    hit(&mut w, "option-2", 0.);
    w.until("decline on the original computer", |_| {
        !answers(&vm).is_empty()
    });
    assert_eq!(answers(&vm), [(CARD.into(), "decline".into())]);
    assert!(answers(&w.here).is_empty());
    assert_eq!(w.here.answered("consent.get"), 0);
}

#[test]
fn paired_refresh_a_lost_receipt_preserves_the_computer_for_a_fresh_press() {
    let (mut w, vm) = command_card(true, false);
    vm.replace_reply_when("consent.answer", json!({"choiceId":"run_once"}), b"{}");
    ready_command(&mut w);
    open_from_the_bar(&mut w);
    hit(&mut w, "option-1", 0.);
    w.until("still waiting after a fresh list", |rt| {
        vm.answered("consent.list_pending") == 2
            && drawn(
                rt,
                alfonso_core::panes::ask_dialog::approval::sheet::NOT_ANSWERED,
            )
    });
    assert_eq!(answers(&vm), [(CARD.into(), "run_once".into())]);
    assert_eq!(w.rt.state.data.approvals.computer_of(CARD), Some(WORKSHOP));
    hit(&mut w, "option-2", 0.);
    w.until("decline after a fresh press", |_| answers(&vm).len() == 2);
    assert_eq!(answers(&vm)[1], (CARD.into(), "decline".into()));
    assert!(answers(&w.here).is_empty());
    assert_eq!(w.here.answered("consent.get"), 0);
}

#[test]
fn paired_command_with_the_flag_uses_the_registered_computer() {
    paired_grants(true);
}

#[test]
fn paired_command_without_the_flag_still_waits_for_the_computer_check() {
    paired_grants(false);
}

fn media_request() -> (Paired, Arc<Recorder>) {
    let mut reply = json_of(include_str!(
        "../../../fixtures/consent-requester-astrocyte-media-v1.2/allowance-exhausted-paired-get-reply.json"
    ));
    let record = &mut reply["result"];
    assert_eq!(record["requirePresence"], true);
    let now = crate::screen_tests::approval_time();
    record["elicitationId"] = json!(CARD);
    record["createdAtMs"] = json!(now - 1000);
    record["expiresAtMs"] = json!(now + 600_000);
    let vm = test_vm(record);
    (window_paired_with(&vm), vm)
}

#[test]
fn paired_media_setup_cannot_answer_or_offer_a_second_approval_button() {
    let (mut w, vm) = media_request();
    bind(&mut w, false);
    w.rt.update(|s, _| s.data.approval_keys.manual_replies = true);
    open_from_the_bar(&mut w);
    w.until("setup in place of media approval", |rt| {
        label(rt, 0).as_deref() == Some("Set up approvals")
    });
    assert!(rect_of(&w.rt, "approval-media-crossings").is_some());
    assert!(!drawn(&w.rt, "Allow once"));
    assert!(rect_of(&w.rt, "ask-option-0-check").is_none());
    answer(&mut w, 0);
    w.rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        let Some(alfonso_core::approval_registration::Action::Confirm(ticket, _)) =
            keys.test_take_action()
        else {
            panic!("the first press must start setup, not approve the request");
        };
        assert!(keys.registration.is_out(&ticket));
    });
    assert!(answers(&vm).is_empty());
    assert!(w.rt.state.data.approval_keys.pressed.is_none());
}

#[test]
fn paired_media_uses_the_compact_one_time_choice_only_after_setup() {
    for (index, choice) in [(0, "allow_once"), (1, "deny")] {
        let (mut w, vm) = media_request();
        ready_command(&mut w);
        open_from_the_bar(&mut w);
        assert!(rect_of(&w.rt, "approval-media-crossings").is_some());
        assert!(drawn(&w.rt, "Allow once"));
        assert!(drawn(&w.rt, "Don’t allow"));
        assert!(rect_of(&w.rt, "ask-option-0-check").is_some());
        assert!(rect_of(&w.rt, "ask-option-1-check").is_none());
        let key = format!("option-{}", index + 1);
        hit(&mut w, &key, 0.);
        assert!(answers(&vm).is_empty());
        hit(&mut w, &key, 14.);
        w.until("answer on the listing computer", |_| {
            !answers(&vm).is_empty()
        });
        assert_eq!(answers(&vm), [(CARD.to_owned(), choice.to_owned())]);
        assert!(answers(&w.here).is_empty());
        assert_eq!(
            w.rt.state.data.approval_keys.pressed,
            (index == 0).then(|| (WORKSHOP.to_owned(), CARD.to_owned()))
        );
    }
}

fn paired_grants(presence: bool) {
    for (always, choice) in [(false, "run_once"), (true, "always_programs")] {
        let (mut w, vm) = command_card(presence, always);
        ready_command(&mut w);
        open_from_the_bar(&mut w);
        let index = usize::from(always);
        assert_eq!(label(&w.rt, 0).as_deref(), Some("Run once"));
        if always {
            assert_eq!(
                label(&w.rt, 1).as_deref(),
                Some("Always allow these programs for this project")
            );
            hit(&mut w, "sandbox-worktrees", 0.);
        }
        assert!(rect_of(&w.rt, &format!("ask-option-{index}-check")).is_some());
        assert!(rect_of(&w.rt, &format!("ask-option-{}-check", index + 1)).is_none());
        crate::screen_tests::read_card(&mut w.rt);
        if always {
            number_key(&mut w, "2");
        } else {
            hit(&mut w, "option-1", 0.);
        }
        w.until("command answer at the listing computer", |_| {
            !answers(&vm).is_empty()
        });
        w.until("matching command receipt", |rt| {
            !rt.state.data.approvals.cards.contains_key(CARD)
        });
        assert_eq!(answers(&vm), [(CARD.to_owned(), choice.to_owned())]);
        let sent = vm.asked();
        for method in [
            "consent.watch_pending",
            "consent.list_pending",
            "consent.get",
            "consent.answer",
        ] {
            let rows: Vec<_> = sent.iter().filter(|r| r.method == method).collect();
            assert_eq!(rows.len(), 1, "{method}");
            assert!(
                rows[0].params["clientFeatures"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|f| f == "sandbox-escape-approval")
            );
            if method == "consent.answer" && always {
                assert_eq!(rows[0].params["includeWorktrees"], true);
            }
        }
        assert!(answers(&w.here).is_empty());
        assert_eq!(
            w.rt.state.data.approval_keys.pressed,
            Some((WORKSHOP.to_owned(), CARD.to_owned()))
        );
    }
}

fn ready_command(w: &mut Paired) -> alfonso_core::presence_approval::Watch {
    let mut watch = None;
    w.rt.update(|s, _| {
        let link = s.data.computer_bindings.get(WORKSHOP).unwrap().number;
        let keys = &mut s.data.approval_keys;
        keys.system = System::Mac;
        watch = Some(keys.test_ready_over(WORKSHOP, &pairing(), link));
        keys.manual_replies = true;
    });
    w.idle();
    watch.unwrap()
}

#[test]
fn paired_command_setup_is_not_an_answer_and_hides_the_other_grant() {
    for presence in [false, true] {
        let (mut w, vm) = command_card(presence, true);
        bind(&mut w, false);
        open_from_the_bar(&mut w);
        assert_eq!(label(&w.rt, 0).as_deref(), Some("Set up approvals"));
        assert_eq!(label(&w.rt, 1), None);
        assert_eq!(label(&w.rt, 2).as_deref(), Some("Don't run"));
        assert!(rect_of(&w.rt, "sandbox-worktrees").is_none());
        number_key(&mut w, "2");
        assert_eq!(set_ups(&w), 0);
        assert!(answers(&vm).is_empty());
        hit(&mut w, "option-1", 0.);
        let view = w.rt.state.data.approval_keys.view(WORKSHOP);
        assert!(
            matches!(
                view.devices,
                Some(alfonso_core::approval_registration::ConnectedDevices::Failed(_))
            ) || view.busy.is_some(),
            "setup didn't start: {view:?}"
        );
        assert!(answers(&vm).is_empty());
        assert!(w.rt.state.data.approval_keys.pressed.is_none());
    }
}

#[test]
fn waiting_controls_on_a_paired_approval_while_setup_is_held() {
    use crate::test_support::waiting;
    use alfonso_core::approval_registration::{Action, Failure};

    let (mut w, vm) = command_card(true, true);
    bind(&mut w, false);
    w.rt.update(|s, _| s.data.approval_keys.manual_replies = true);
    open_from_the_bar(&mut w);
    assert_eq!(label(&w.rt, 0).as_deref(), Some("Set up approvals"));
    let rows = |rt: &rune::Runtime<App>| [rect_of(rt, "option-1"), rect_of(rt, "option-3")];
    let setup = |rt: &rune::Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("option-1"))
            .expect("the setup option")
    };
    let before = rows(&w.rt);
    let path = setup(&w.rt).path;
    assert!(before.iter().all(Option::is_some));
    waiting::observe(
        &mut w.rt,
        "option-1",
        |rt| rt.state.data.approval_keys.view(WORKSHOP).busy.is_some(),
        |rt| {
            assert_eq!(rows(rt), before);
            let held = setup(rt);
            assert_ne!(held.path, path, "old presses still expire at renewal");
            assert!(
                held.focused && held.focusable && held.disabled,
                "renewed option: focused={}, focusable={}, disabled={}; keyboard at {:?}",
                held.focused,
                held.focusable,
                held.disabled,
                crate::screen_tests::keyboard_at(rt),
            );
            assert_eq!(held.opacity, 0.55);
            rt.update(|_, tx| crate::ui::focus(tx, "option-3"));
            crate::test_support::settle(rt, 3);
            assert!(!setup(rt).focused);
            assert!(
                rt.elements()
                    .iter()
                    .any(|e| { !e.exiting && e.focused && e.key.as_deref() == Some("option-3") })
            );
            rt.update(|s, _| {
                let keys = &mut s.data.approval_keys;
                let Some(Action::Confirm(ticket, _)) = keys.test_take_action() else {
                    panic!("expected a setup request, not a command answer");
                };
                assert!(keys.registration.is_out(&ticket));
                keys.test_confirmed(&ticket, Err(Failure::Unreachable));
            });
        },
        |rt| drawn(rt, "can\u{2019}t be reached right now. Nothing changed."),
    );
    assert!(
        !setup(&w.rt).focused,
        "the renewed card must not take focus again"
    );
    assert!(answers(&vm).is_empty());
}

#[test]
fn paired_command_setup_waits_for_a_fresh_press_after_registration() {
    use alfonso_core::approval_registration::{Action, Failure};
    use alfonso_core::wire::paired_approval::registration::{ConfirmReply, RegisteredFacts};
    let (mut w, vm) = command_card(true, true);
    bind(&mut w, false);
    // Keep the registration calls in memory so their replies can arrive
    // one at a time, independently of the card's connection.
    w.rt.update(|s, _| s.data.approval_keys.manual_replies = true);
    open_from_the_bar(&mut w);
    hit(&mut w, "option-1", 0.);
    w.rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        let Some(Action::Confirm(ticket, _)) = keys.test_take_action() else {
            panic!("expected a setup request, not a command answer");
        };
        assert!(
            keys.registration.is_out(&ticket),
            "the card lost its setup attempt"
        );
        keys.test_confirmed(&ticket, Err(Failure::Unreachable));
    });
    w.until("a retry after setup failed", |rt| {
        label(rt, 0).as_deref() == Some("Set up approvals")
            && drawn(rt, "can\u{2019}t be reached right now. Nothing changed.")
    });
    assert!(answers(&vm).is_empty());
    number_key(&mut w, "1");
    w.rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        let Some(Action::Confirm(ticket, _)) = keys.test_take_action() else {
            panic!("expected a fresh setup request");
        };
        let facts = RegisteredFacts {
            pairing: pairing(),
            approval_key_fingerprint: keys.test_fingerprint(),
        };
        keys.test_confirmed(&ticket, Ok(ConfirmReply::Registered(facts)));
        keys.test_vault_stored();
    });
    w.until("waiting for the presence watch", |rt| {
        label(rt, 0).is_none()
    });
    number_key(&mut w, "1");
    assert!(answers(&vm).is_empty());
    w.rt.update(|s, _| {
        let link = s.data.computer_bindings.get(WORKSHOP).unwrap().number;
        let keys = &mut s.data.approval_keys;
        let watch = keys.test_open_watch(WORKSHOP);
        keys.test_watch_over(WORKSHOP, watch, link);
        keys.changed();
    });
    w.until("command grants on the current watch", |rt| {
        label(rt, 0).as_deref() == Some("Run once")
    });
    assert!(answers(&vm).is_empty());
    assert_eq!(vm.answered("consent.get"), 0);
    hit(&mut w, "option-1", 0.);
    w.until("one command answer", |_| !answers(&vm).is_empty());
    assert_eq!(answers(&vm), [(CARD.to_owned(), "run_once".to_owned())]);
}

#[test]
fn paired_command_confirmation_belongs_to_one_press_on_one_computer() {
    use crate::source::approval_key::presence_ui::Phase;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use subc_client_rs::AppConfirmAction;
    for (flag, always) in [(false, false), (true, true)] {
        let (mut w, vm) = reread_command(flag, always, |row| {
            row["blockUntilMs"] = json!(row["expiresAtMs"].as_i64().unwrap() - 1);
        });
        let answer = "callosum.presence_answer";
        vm.reply(answer, b"{}".to_vec());
        let watch = ready_command(&mut w);
        let checks = Arc::new(AtomicUsize::new(0));
        let count = checks.clone();
        w.rt.update(move |s, _| {
            s.data.approval_keys.store.check_in_memory = Some(Arc::new(move |action| {
                assert!(matches!(
                    action,
                    AppConfirmAction::ApproveForComputer { computer, summary }
                        if computer == super::approvals::TEST_VM && summary == "Confirm this action \u{2713}"
                ));
                count.fetch_add(1, Ordering::SeqCst);
                alfonso_approval_key::CheckOutcome::Approved
            }));
        });
        open_from_the_bar(&mut w);
        crate::screen_tests::read_card(&mut w.rt);
        // Keep the command round open while the test feeds the request
        // through its paired computer's watch. No system prompt is shown.
        let resume = vm.pause_reply("consent.answer");
        let key = if always { "option-2" } else { "option-1" };
        hit(&mut w, key, 0.);
        w.until("the command answer, before confirmation", |_| {
            !answers(&vm).is_empty()
        });
        assert_eq!(vm.answered("consent.get"), 1);
        assert_eq!(vm.answered("consent.answer"), 0);
        let facts = pairing();
        let at = w.rt.state.app_clock_ms();
        let notice = json!({
            "request_id": "cmd-confirm", "asked_by": "Approvals",
            "summary": "Confirm this action \u{2713}",
            "summary_sha256": "sha256:91b87a27a43ca72a9fe473883bbc5360c15918fde268a1eb8b4e7cde3bfb2ddf",
            "expires_at_ms": at + 120_000, "computer": facts.computer,
            "device_fingerprint": facts.device_fingerprint, "pairing_id": facts.pairing_id
        });
        w.rt.update(|s, _| s.data.approval_keys.test_notice(&watch, &notice, at));
        w.until("the paired check on the command", |rt| {
            rt.state.data.approval_keys.requests.values().any(|r| {
                r.phase == Phase::Checking { direct: true } && r.card.as_deref() == Some(CARD)
            })
        });
        number_key(&mut w, "1");
        let count = |w: &Paired, kind| {
            w.rt.state
                .data
                .approval_keys
                .test_planned()
                .into_iter()
                .filter(|v| *v == kind)
                .count()
        };
        assert_eq!(count(&w, "sign"), 1);
        assert_eq!(count(&w, "answer"), 0);
        assert_eq!(checks.load(Ordering::SeqCst), 0);
        w.rt.update(|s, _| s.data.approval_keys.test_sign(false, at));
        assert_eq!(checks.load(Ordering::SeqCst), 1);
        assert_eq!(count(&w, "answer"), 1);
        assert_eq!(count(&w, "sign"), 0);
        // Only the system check is simulated. Let the poll dispatch its
        // signed answer before returning the command's own receipt.
        w.rt.update(|s, _| s.data.approval_keys.manual_replies = false);
        w.until("signed answer on the card's computer", |_| {
            vm.answered(answer) > 0
        });
        resume.send(()).unwrap();
        w.until("the single recorded command answer", |rt| {
            vm.answered("consent.answer") == 1 && !rt.state.data.approvals.cards.contains_key(CARD)
        });
        assert_eq!(answers(&vm).len(), 1);
        let calls = vm.asked();
        let mut confirmations = calls.iter().filter(|r| r.method == answer);
        let sent = confirmations.next().expect("one presence answer");
        assert!(sent.write && !sent.watch);
        assert_eq!(sent.params["request_id"], "cmd-confirm");
        assert!(
            sent.params["signature"]
                .as_str()
                .is_some_and(|s| !s.is_empty())
        );
        assert!(confirmations.next().is_none());
        assert_eq!(checks.load(Ordering::SeqCst), 1);
        assert!(!w.here.asked().iter().any(|r| r.method == answer));
        assert_eq!(
            vm.asked()
                .iter()
                .filter(|r| r.method == "consent.get")
                .count(),
            1
        );
    }
}

#[test]
fn a_press_readying_setup_is_not_the_first_of_two_approval_presses() {
    let vm = test_vm(&two_grants());
    let mut w = window_paired_with(&vm);
    bind(&mut w, false);
    open_from_the_bar(&mut w);
    assert_eq!(label(&w.rt, 0).as_deref(), Some("Set up approvals"));
    number_key(&mut w, "1");
    assert!(rect_of(&w.rt, "option-1-tag").is_some());
    assert!(answers(&vm).is_empty());
    // Another window has just finished setting up this computer. The first
    // row now approves a request instead of opening the setup process.
    ready_command(&mut w);
    w.until("the first grant after setup", |rt| {
        label(rt, 0).is_some_and(|text| text.starts_with("Allow once"))
    });
    number_key(&mut w, "1");
    assert!(
        w.rt.state.data.approval_keys.pressed.is_none(),
        "a setup press counted toward approval"
    );
    assert!(answers(&vm).is_empty());
    number_key(&mut w, "1");
    w.until("two fresh approval presses", |_| !answers(&vm).is_empty());
    assert_eq!(answers(&vm), [(CARD.to_owned(), "approve".to_owned())]);
}

#[test]
fn a_new_pairing_cannot_take_a_readied_or_held_grant() {
    for held in [false, true] {
        let vm = test_vm(&two_grants());
        let mut w = window_paired_with(&vm);
        ready_command(&mut w);
        open_from_the_bar(&mut w);
        number_key(&mut w, "1");
        assert!(rect_of(&w.rt, "option-1-tag").is_some());
        let [x, y, width, height] = rect_of(&w.rt, "option-1").unwrap();
        let (x, y) = (x + width / 2., y + height / 2.);
        if held {
            w.rt.pointer_move(x, y);
            w.rt.pointer_down(x, y);
        }
        let mut other = pairing();
        other.pairing_id = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f1:0".into();
        w.rt.update(|s, _| {
            let link = s.data.computer_bindings.get(WORKSHOP).unwrap().number;
            s.data.approval_keys.test_ready_over(WORKSHOP, &other, link);
            s.data.approval_keys.changed();
        });
        w.idle();
        assert_eq!(
            w.rt.state.data.approval_keys.pairing_id(WORKSHOP),
            Some(other.pairing_id.as_str())
        );
        assert!(label(&w.rt, 0).is_some_and(|text| text.starts_with("Allow once")));
        if held {
            w.rt.pointer_up(x, y);
            w.idle();
        }
        assert!(w.rt.state.data.approval_keys.pressed.is_none());
        assert!(answers(&vm).is_empty());
        assert!(
            rect_of(&w.rt, "option-1-tag").is_none(),
            "old grant remained ready after re-pairing (held: {held})"
        );
        number_key(&mut w, "1");
        assert!(answers(&vm).is_empty());
        number_key(&mut w, "1");
        w.until("fresh grant on new pairing", |_| !answers(&vm).is_empty());
        assert_eq!(answers(&vm), [(CARD.to_owned(), "approve".to_owned())]);
    }
}

#[test]
fn paired_command_releasing_setup_over_run_once_cannot_approve() {
    let (mut w, vm) = command_card(false, false);
    bind(&mut w, false);
    open_from_the_bar(&mut w);
    assert_eq!(label(&w.rt, 0).as_deref(), Some("Set up approvals"));
    let [x, y, width, height] = rect_of(&w.rt, "option-1").unwrap();
    let (x, y) = (x + width / 2., y + height / 2.);
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    ready_command(&mut w);
    assert_eq!(label(&w.rt, 0).as_deref(), Some("Run once"));
    w.rt.pointer_up(x, y);
    w.idle();
    assert!(answers(&vm).is_empty());
    assert!(w.rt.state.data.approval_keys.pressed.is_none());
    assert!(!vm.asked().iter().any(|r| r.method == "consent.get"));
    hit(&mut w, "option-1", 0.);
    w.until("a fresh press can answer", |_| !answers(&vm).is_empty());
    assert_eq!(answers(&vm), [(CARD.to_owned(), "run_once".to_owned())]);
}

#[test]
fn paired_command_decline_never_waits_for_a_check_or_starts_setup() {
    for presence in [false, true] {
        let (mut w, vm) = command_card(presence, false);
        bind(&mut w, false);
        open_from_the_bar(&mut w);
        assert_eq!(label(&w.rt, 1).as_deref(), Some("Don't run"));
        number_key(&mut w, "2");
        w.until("decline at the listing computer", |_| {
            !answers(&vm).is_empty()
        });
        assert_eq!(answers(&vm), [(CARD.to_owned(), "decline".to_owned())]);
        assert_eq!(w.rt.state.data.approval_keys.pressed, None);
        assert_eq!(set_ups(&w), 0);
        assert!(!vm.asked().iter().any(|r| r.method == "consent.get"));
    }
}

/// Set up there, a card with one grant reads Approve, waits for its picks
/// like any card, and its readied press sends that grant with the picks
/// made, waiting for the presence request it causes.
#[test]
fn a_set_up_card_reads_approve_and_sends_its_grant_with_its_picks() {
    let vm = test_vm(&picks_card());
    let mut w = window_paired_with(&vm);
    bind(&mut w, true);
    open_from_the_bar(&mut w);
    w.until("Approve in Allow's place", |rt| {
        label(rt, 0).as_deref() == Some("Approve")
    });
    assert!(rect_of(&w.rt, "ask-option-0-check").is_some());
    // Nothing is picked yet: Allow waits, whatever is pressed.
    answer(&mut w, 0);
    number_key(&mut w, "1");
    number_key(&mut w, "1");
    assert!(answers(&vm).is_empty(), "Allow went without its picks");
    // The person picks a calendar on the card itself.
    hit(&mut w, "approval-pick-calendars-volunteers", 4.);
    answer(&mut w, 0);
    w.until("the approval sent to Test VM", |_| !answers(&vm).is_empty());
    let sent: Vec<_> = vm
        .asked()
        .into_iter()
        .filter(|asked| asked.write && asked.method == "consent.answer")
        .collect();
    assert_eq!(sent.len(), 1);
    let params = &sent[0].params;
    assert_eq!(params["elicitationId"], CARD);
    assert_eq!(params["choiceId"], "approve");
    assert_eq!(params["picksDigest"], "garden-planner example v1");
    assert_eq!(
        params["selections"],
        json!({"calendars": ["volunteers"], "chats": []})
    );
    assert_eq!(
        w.rt.state.data.approval_keys.pressed,
        Some((WORKSHOP.to_owned(), CARD.to_owned())),
        "the press waits for Test VM's presence request"
    );
}

/// Before set-up, one Set up approvals row stands in the first grant's
/// place; the other grant is neither drawn nor reached by its key. Once set
/// up, both grants show again with their own words, in their order.
#[test]
fn before_set_up_one_row_sets_up_and_a_hidden_grant_does_nothing() {
    let vm = test_vm(&two_grants());
    let mut w = window_paired_with(&vm);
    bind(&mut w, false);
    open_from_the_bar(&mut w);
    w.until("set-up in the first grant's place", |rt| {
        label(rt, 0).as_deref() == Some("Set up approvals")
    });
    assert!(rect_of(&w.rt, "ask-option-0-check").is_none());
    assert_eq!(label(&w.rt, 1), None, "a second set-up row");
    assert!(rect_of(&w.rt, "option-2").is_none());
    assert_eq!(label(&w.rt, 2).as_deref(), Some("Decline"));
    number_key(&mut w, "2");
    number_key(&mut w, "2");
    assert_eq!(set_ups(&w), 0, "the hidden grant's key set up");
    assert_eq!(
        w.rt.state.data.approval_keys.view(WORKSHOP).devices,
        Some(alfonso_core::approval_registration::ConnectedDevices::NotRegistered),
        "the hidden grant's key started set-up"
    );
    assert!(answers(&vm).is_empty(), "the hidden grant's key answered");
    answer(&mut w, 0);
    // The one press ran set-up's first call, on this computer, and nothing
    // went to Test VM; this harness's own link takes no such call, so it
    // comes back unreached and the card says so where Allow would be.
    let view = w.rt.state.data.approval_keys.view(WORKSHOP);
    assert!(
        matches!(
            view.devices,
            Some(alfonso_core::approval_registration::ConnectedDevices::Failed(_))
        ) || view.busy.is_some(),
        "set-up didn't start: {view:?}"
    );
    assert!(answers(&vm).is_empty(), "set-up answered the card");
    w.until("the card saying set-up didn't go through", |rt| {
        drawn(rt, "can\u{2019}t be reached right now. Nothing changed.")
    });
    assert_eq!(label(&w.rt, 1), None, "a hidden grant came back");

    let mut w = window_paired_with(&test_vm(&two_grants()));
    bind(&mut w, true);
    open_from_the_bar(&mut w);
    w.until("both grants, each with its words", |rt| {
        label(rt, 0).is_some_and(|words| words.starts_with("Allow once"))
            && label(rt, 1).is_some_and(|words| words.starts_with("Allow for this task"))
    });
    for grant in [0, 1] {
        assert!(rect_of(&w.rt, &format!("ask-option-{grant}-check")).is_some());
    }
    assert!(rect_of(&w.rt, "ask-option-2-check").is_none());
}
