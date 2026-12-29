//! The three changes this computer sends a paired computer for answering its
//! approvals: Set up's registration with that computer's vault
//! (`secret.phone_keys_register`), Turn off (`callosum.consent_key_remove`)
//! and an answer to a presence request (`callosum.presence_answer`). The
//! paired computer's catalog lists each as a change, and its link refuses a
//! change sent as a read without sending it, so each must leave as a change.
//! Each runs here through the window's own poll and the source's dispatch,
//! to a recorder standing in for the paired computer, which records whether
//! each call came as a change or a read. Each goes once, over the link it was
//! planned on: a link lost or replaced before it is sent sends nothing, and a
//! failure is not sent again, neither as a change nor as a read.

use alfonso_core::approval_registration::Action;
use alfonso_core::gate::{Gate, Press};
use alfonso_core::panes::approval_key::System;
use alfonso_core::wire::paired_approval::PairingFacts;
use alfonso_core::wire::paired_approval::registration::{
    ConfirmReply, RegisteredFacts, StatusReply,
};
use alfonso_fed::LinkError;

use super::super::*;
use crate::source::approval_key::{owner, presence_ui, presses};

const REGISTER: &str = "secret.phone_keys_register";
const REMOVE: &str = "callosum.consent_key_remove";
const ANSWER: &str = "callosum.presence_answer";
/// The presence request Test VM sends in these tests.
const REQUEST: &str = "cmd-confirm";

/// What happens to Test VM's link, or to its answer, once the change is
/// planned and before the poll sends it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Case {
    /// The link stays as it was, and Test VM answers as its samples do.
    Current,
    /// Another link to Test VM replaces it.
    Replaced,
    /// The link goes, and no other comes.
    Lost,
    /// Test VM's catalog doesn't offer the change, so its link refuses it
    /// without sending it.
    NotOffered,
}

const CASES: [Case; 4] = [Case::Current, Case::Replaced, Case::Lost, Case::NotOffered];

/// The pairing Test VM reports, under this desktop's test keys.
pub(super) fn pairing() -> PairingFacts {
    PairingFacts {
        computer: "01".repeat(32),
        device_fingerprint: crate::source::approval_key::TEST_DEVICE_FINGERPRINT.into(),
        pairing_id: "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:0".into(),
    }
}

/// Test VM, answering each of the three changes as its recorded samples
/// do, or refusing them all when its catalog doesn't offer them. Its
/// presence watch stays open with nothing on it.
fn test_vm(case: Case) -> Arc<Recorder> {
    let vm = Recorder::new();
    vm.events("callosum.presence_watch", Vec::new());
    if case == Case::NotOffered {
        for method in [REGISTER, REMOVE, ANSWER] {
            vm.fed_error(method, LinkError::OperationNotShared);
        }
        return vm;
    }
    // `claustrum-vault-app-approval-v2`'s `rsa_register_app_keys`,
    // `callosum-desktop-approver-v2.2`'s removal and
    // `callosum-desktop-approver-v2.1`'s unsigned decline.
    vm.reply(REGISTER, br#"{"result":{"status":"stored"}}"#.to_vec())
        .reply(REMOVE, br#"{"state":"removed"}"#.to_vec())
        .reply(ANSWER, b"{}".to_vec());
    vm
}

/// A window paired with `vm` as Test VM, its link bound, with presses let
/// through.
pub(super) fn window_with_test_vm(vm: &Arc<Recorder>) -> Paired {
    let link = vm.link();
    let mut w = window_with(move |s, _| {
        s.data.links.stand_in(
            &[(WORKSHOP, WORKSHOP_BOX)],
            [(WORKSHOP.to_owned(), Some(link))],
        );
    });
    w.until("Test VM's link", |rt| {
        rt.state.data.computer_bindings.get(WORKSHOP).is_some()
    });
    w.rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.data.approval_keys.system = System::Mac;
    });
    w
}

/// The same, with Test VM listing the Basal install card, which is open in
/// its dialog: a set-up runs only while the surface it was pressed on is
/// still there, and this card is that surface.
fn window_with_card_open(vm: &Arc<Recorder>) -> Paired {
    vm.events(
        "consent.watch_pending",
        vec![bytes(&json!({"type": "reread"}))],
    )
    .reply("consent.list_pending", super::listing(true));
    let mut w = super::window_paired_with(vm);
    w.rt.update(|s, _| s.data.approval_keys.system = System::Mac);
    super::open_from_the_bar(&mut w);
    w
}

/// The computer link generation of Test VM's link now.
pub(super) fn generation(w: &Paired) -> u64 {
    w.rt.state
        .data
        .computer_bindings
        .get(WORKSHOP)
        .unwrap()
        .number
}

/// After the change is planned, in the same update and so before the poll
/// runs it, does to Test VM's link what `case` says. Gives the replacing
/// computer, if one came.
fn after_planning(s: &mut App, case: Case) -> Option<Arc<Recorder>> {
    match case {
        Case::Current | Case::NotOffered => None,
        Case::Replaced => {
            let replacement = test_vm(Case::Current);
            s.data.links.stand_in(
                &[(WORKSHOP, WORKSHOP_BOX)],
                [(WORKSHOP.to_owned(), Some(replacement.link()))],
            );
            Some(replacement)
        }
        Case::Lost => {
            s.data
                .links
                .stand_in(&[(WORKSHOP, WORKSHOP_BOX)], [(WORKSHOP.to_owned(), None)]);
            None
        }
    }
}

/// How many times `computer` was asked `method`, as a change and as a read.
pub(super) fn sent(computer: &Recorder, method: &str) -> (usize, usize) {
    let asked: Vec<_> = computer
        .asked()
        .into_iter()
        .filter(|asked| asked.method == method && !asked.watch)
        .collect();
    let changes = asked.iter().filter(|asked| asked.write).count();
    (changes, asked.len() - changes)
}

/// Waits for what `case` expects of `method`, planned as `kind` over link
/// generation `link`, then draws a while longer so that anything sent again
/// would have gone, and checks: over the link it was planned on, one change
/// and no read when that link stayed; nothing anywhere else.
fn check(
    w: &mut Paired,
    case: Case,
    (vm, other): (&Recorder, Option<&Recorder>),
    (method, kind): (&str, &str),
    link: u64,
) {
    match case {
        Case::Current | Case::NotOffered => {
            w.until(&format!("{method} answered at Test VM ({case:?})"), |_| {
                vm.answered(method) >= 1
            });
            w.idle();
            assert_eq!(sent(vm, method), (1, 0), "{method}, {case:?}");
        }
        Case::Replaced | Case::Lost => {
            w.until(
                &format!("{kind} run after the link changed ({case:?})"),
                |rt| {
                    let data = &rt.state.data;
                    data.computer_bindings
                        .get(WORKSHOP)
                        .is_none_or(|binding| binding.number != link)
                        && !data.approval_keys.test_planned().contains(&kind)
                },
            );
            w.idle();
            assert_eq!(sent(vm, method), (0, 0), "{method}, {case:?}");
        }
    }
    if let Some(other) = other {
        assert_eq!(sent(other, method), (0, 0), "{method} over the new link");
    }
    assert_eq!(
        sent(&w.here, method),
        (0, 0),
        "{method} sent to this computer"
    );
    // What Test VM holds for this desktop stays a read wherever it is asked.
    for computer in [Some(vm), other].into_iter().flatten() {
        let (changes, _) = sent(computer, "callosum.consent_key_status");
        assert_eq!(changes, 0, "a status read went as a change ({case:?})");
    }
}

/// Set up for Test VM: once Connected Devices here has registered this
/// desktop's key, the registration with Test VM's vault goes there as one
/// change, over the link it was planned on.
#[test]
fn set_ups_vault_registration_goes_to_the_paired_computer_as_one_change() {
    for case in CASES {
        let vm = test_vm(case);
        let mut w = window_with_card_open(&vm);
        let link = generation(&w);
        let mut other = None;
        w.rt.update(|s, _| {
            let seat = owner::Seat {
                window: s.windows.first_id(),
                surface: owner::Surface::Card(super::CARD.into()),
                control: "option-1".into(),
            };
            let keys = &mut s.data.approval_keys;
            keys.test_bind(WORKSHOP, &pairing(), false);
            keys.test_status_over(WORKSHOP, link, StatusReply::None(pairing()));
            presses::set_up(s, seat, WORKSHOP, Press::Direct);
            // This window's own connection takes no confirmation, so the
            // test answers it as Connected Devices here would.
            let keys = &mut s.data.approval_keys;
            let Some(Action::Confirm(ticket, _)) = keys.test_take_action() else {
                panic!("set-up confirms here first");
            };
            let facts = RegisteredFacts {
                pairing: pairing(),
                approval_key_fingerprint: keys.test_fingerprint(),
            };
            keys.test_confirmed(&ticket, Ok(ConfirmReply::Registered(facts)));
            assert!(keys.test_planned().contains(&"vault"), "{case:?}");
            other = after_planning(s, case);
        });
        check(
            &mut w,
            case,
            (&vm, other.as_deref()),
            (REGISTER, "vault"),
            link,
        );
    }
}

/// Turn off for Test VM: the removal goes there as one change, over the
/// link it was planned on.
#[test]
fn turn_off_goes_to_the_paired_computer_as_one_change() {
    for case in CASES {
        let vm = test_vm(case);
        let mut w = window_with_test_vm(&vm);
        let link = generation(&w);
        let mut other = None;
        w.rt.update(|s, _| {
            s.data
                .approval_keys
                .test_ready_over(WORKSHOP, &pairing(), link);
            let which = s.windows.first_id();
            presses::turn_off(s, which, WORKSHOP, "row", Press::Direct);
            assert!(
                s.data.approval_keys.test_planned().contains(&"remove"),
                "{case:?}"
            );
            other = after_planning(s, case);
        });
        check(
            &mut w,
            case,
            (&vm, other.as_deref()),
            (REMOVE, "remove"),
            link,
        );
    }
}

/// Decline on Test VM's presence request: the answer goes there as one
/// change, over the link the request came on, never over one that replaced
/// it.
#[test]
fn a_presence_answer_goes_to_the_paired_computer_as_one_change() {
    for case in CASES {
        let vm = test_vm(case);
        let mut w = window_with_test_vm(&vm);
        let link = generation(&w);
        let mut watch = None;
        w.rt.update(|s, _| {
            watch = Some(
                s.data
                    .approval_keys
                    .test_ready_over(WORKSHOP, &pairing(), link),
            );
        });
        let watch = watch.unwrap();
        let facts = pairing();
        let at = w.rt.state.app_clock_ms();
        let notice = json!({
            "request_id": REQUEST, "asked_by": "Approvals",
            "summary": "Confirm this action \u{2713}",
            "summary_sha256": "sha256:91b87a27a43ca72a9fe473883bbc5360c15918fde268a1eb8b4e7cde3bfb2ddf",
            "expires_at_ms": at + 120_000, "computer": facts.computer,
            "device_fingerprint": facts.device_fingerprint, "pairing_id": facts.pairing_id
        });
        w.rt.update(|s, _| s.data.approval_keys.test_notice(&watch, &notice, at));
        let key = (WORKSHOP.to_owned(), REQUEST.to_owned());
        w.until("Test VM's presence request", |rt| {
            rt.state.data.approval_keys.requests.contains_key(&key)
        });
        let mut other = None;
        w.rt.update(|s, _| {
            let which = s.windows.first_id();
            presence_ui::decline(s, which, &key, "decline", Press::Direct);
            assert!(
                s.data.approval_keys.test_planned().contains(&"answer"),
                "{case:?}"
            );
            other = after_planning(s, case);
        });
        check(
            &mut w,
            case,
            (&vm, other.as_deref()),
            (ANSWER, "answer"),
            link,
        );
    }
}

#[test]
fn presence_results_waiting_key_reopens_close_only_and_sends_nothing() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use sha2::{Digest as _, Sha256};

    let vm = test_vm(Case::Current);
    let mut w = window_with_test_vm(&vm);
    let link = generation(&w);
    let at = w.rt.state.app_clock_ms();
    let key = (WORKSHOP.to_owned(), REQUEST.to_owned());
    let facts = pairing();
    let notice = json!({
        "request_id": REQUEST, "asked_by": "Approvals",
        "any_device": true, "computer_name": "Studio",
        "summary": "Confirm this action ✓",
        "summary_sha256": "sha256:91b87a27a43ca72a9fe473883bbc5360c15918fde268a1eb8b4e7cde3bfb2ddf",
        "expires_at_ms": at + 120_000, "computer": facts.computer,
        "device_fingerprint": facts.device_fingerprint, "pairing_id": facts.pairing_id
    });
    let mut opening = None;
    w.rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        keys.test_ready_over(WORKSHOP, &facts, link);
        let watch = keys.presence.open_watch_with_mode(
            WORKSHOP,
            alfonso_core::presence_approval::PresenceWatchMode::SharedResults,
        );
        keys.test_watch_over(WORKSHOP, watch.clone(), link);
        keys.look_only = true;
        keys.store.check_in_memory =
            Some(Arc::new(|_| alfonso_approval_key::CheckOutcome::Approved));
        keys.test_notice(&watch, &notice, at);
        opening = Some(watch);
    });
    let watch = opening.unwrap();
    w.until("Verify it’s you open", |rt| {
        rt.state.data.approval_keys.requests.contains_key(&key)
    });
    let data = &w.rt.state.data;
    let request = &data.approval_keys.requests[&key].request;
    let computer =
        alfonso_core::visible_text::confirmation(&data.confirmation_name(WORKSHOP, request));
    let message = format!(
        "Your answer didn’t count. {computer} first asks whether this computer may approve for it. Confirm it there, or on another device that may."
    );
    let mut result = None;
    w.rt.update(|s, _| {
        let which = s.windows.first_id();
        *s.windows.get_mut(which).gate = Gate::settled(crate::gate::now(s));
        presence_ui::approve(s, which, &key, "approve", Press::Direct);
        let keys = &mut s.data.approval_keys;
        keys.test_sign(false, at);
        let signed = keys.test_answer_dispatched(WORKSHOP, at);
        keys.test_notice(
            &watch,
            &json!({"ended": "answered", "request_id": REQUEST}),
            at,
        );
        let mut digest = Sha256::new();
        digest.update(signed["statement"].as_str().unwrap());
        digest.update([0]);
        digest.update(
            STANDARD
                .decode(signed["signature"].as_str().unwrap())
                .unwrap(),
        );
        result = Some(
            json!({"ended": "answered", "request_id": REQUEST, "result": {
                "answer_sha256": hex::encode(digest.finalize()), "counted": false,
                "causes": [{"code": "approval_key_waits", "module": "subc", "group": "permission"}],
            }}),
        );
    });
    w.until("the answered dialog closed", |rt| {
        rt.state.windows.first().dialog.is_none()
    });
    let result = result.unwrap();
    w.rt.update(|s, _| s.data.approval_keys.test_notice(&watch, &result, at));
    w.until("the result back in the request’s dialog", |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(crate::dialog::Dialog::Presence(opened)) if opened.key == key)
    });
    w.rt.update(|s, _| {
        s.test_clock = Some(std::rc::Rc::new(std::cell::Cell::new(at + 11_000)));
        s.data
            .approval_keys
            .test_notice(&watch, &result, at + 11_000);
    });
    w.rt.frame(0.);
    let elements = w.rt.elements();
    assert!(
        elements
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some(message.as_str())),
        "expected {message:?}, drew {:?}",
        elements
            .iter()
            .filter_map(|e| e.text.as_deref())
            .collect::<Vec<_>>()
    );
    assert!(
        elements
            .iter()
            .any(|e| !e.exiting && e.key.as_deref() == Some(crate::dialog::CLOSE_BUTTON))
    );
    assert!(!elements.iter().any(|e| !e.exiting
        && matches!(
            e.key.as_deref(),
            Some("presence-approve" | "presence-decline")
        )));
    w.rt.update(|s, _| s.close_dialog(s.windows.first_id()));
    assert!(!w.rt.state.data.approval_keys.requests.contains_key(&key));
    assert!(
        !w.rt
            .state
            .data
            .approval_keys
            .test_planned()
            .contains(&"answer")
    );
    assert_eq!(sent(&vm, ANSWER), (0, 0));
}

/// Set up for Test VM when Test VM's vault holds this app back:
/// `secret.phone_keys_register` reads the recorded `detail.reason`
/// `"vault_hold"` as its own case and still says the set-up held words (with
/// the command and "then set up again here"), never that Test VM can't be
/// reached, and doesn't ask the vault again by itself. A plain
/// `fed_not_exposed` without the reason (an older computer) still reads the
/// same way as it does today.
#[test]
fn set_up_on_a_held_vault_says_the_hold_and_is_not_asked_again_by_itself() {
    use alfonso_core::approval_registration::Vault;
    use alfonso_core::panes::approval_key as words;

    let v26: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../fixtures/callosum-desktop-approver-v2.6/cases.json"
    ))
    .unwrap();
    let v21: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../fixtures/callosum-desktop-approver-v2.1/cases.json"
    ))
    .unwrap();
    let ops_v2: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../fixtures/remote-pairing-ops-v2/ops.json"
    ))
    .unwrap();
    let ops_error = ops_v2["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["id"] == "vault-hold-dispatch-refused")
        .unwrap()["outcome"]["error"]
        .clone();

    let held_reply: serde_json::Value =
        serde_json::from_str(v26["vault_hold"]["held"]["reply"].as_str().unwrap()).unwrap();
    let plain_reply: serde_json::Value =
        serde_json::from_str(v21["vault_hold"]["held"]["reply"].as_str().unwrap()).unwrap();

    enum Answer {
        Frame(serde_json::Value),
        Fed(LinkError),
    }
    let cases = [
        Answer::Frame(held_reply.clone()),
        Answer::Frame(ops_error),
        Answer::Frame(plain_reply),
        Answer::Fed(LinkError::Refused {
            code: held_reply["code"].as_str().unwrap().into(),
            message: held_reply["message"].as_str().unwrap().into(),
            detail: held_reply
                .get("detail")
                .map(|d| serde_json::to_vec(d).unwrap()),
        }),
        Answer::Frame(json!({"code": "fed_not_exposed", "message": "not exposed"})),
    ];

    for case in cases {
        let vm = Recorder::new();
        vm.events("callosum.presence_watch", Vec::new());
        match case {
            Answer::Frame(value) => {
                let frame = serde_json::to_vec(&value).unwrap();
                vm.refuse_when(REGISTER, json!({}), &frame);
            }
            Answer::Fed(error) => {
                vm.fed_error(REGISTER, error);
            }
        }
        let mut w = window_with_card_open(&vm);
        let link = generation(&w);
        w.rt.update(|s, _| {
            let seat = owner::Seat {
                window: s.windows.first_id(),
                surface: owner::Surface::Card(super::CARD.into()),
                control: "option-1".into(),
            };
            let keys = &mut s.data.approval_keys;
            keys.test_bind(WORKSHOP, &pairing(), false);
            keys.test_status_over(WORKSHOP, link, StatusReply::None(pairing()));
            presses::set_up(s, seat, WORKSHOP, Press::Direct);
            let keys = &mut s.data.approval_keys;
            let Some(Action::Confirm(ticket, _)) = keys.test_take_action() else {
                panic!("set-up confirms here first");
            };
            let facts = RegisteredFacts {
                pairing: pairing(),
                approval_key_fingerprint: keys.test_fingerprint(),
            };
            keys.test_confirmed(&ticket, Ok(ConfirmReply::Registered(facts)));
            assert!(keys.test_planned().contains(&"vault"));
        });
        w.until("the vault hold recorded", |rt| {
            rt.state.data.approval_keys.view(WORKSHOP).vault.as_ref() == Some(&Vault::Held)
        });
        w.idle();

        assert_eq!(sent(&vm, REGISTER), (1, 0), "asked once, never in a loop");
        assert_eq!(sent(&w.here, REGISTER), (0, 0), "never asked here");
        let view = w.rt.state.data.approval_keys.view(WORKSHOP);
        let fp = pairing().device_fingerprint.clone();
        assert_eq!(view.app.as_deref(), Some(fp.as_str()));
        let facts = view.facts(super::TEST_VM, "here", System::Mac);
        let other = super::TEST_VM;
        let expected = format!(
            "Alfonso on this computer may not use {other}\u{2019}s sign-ins and keys yet. On {other}, run `ck callosum vault-hold clear {fp}`, then set up again here."
        );
        assert_eq!(words::refusal(&facts).map(|r| r.words), Some(expected));
    }
}
