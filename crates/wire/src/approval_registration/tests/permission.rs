//! Permission approvals on a paired computer, and Set up again, driven with
//! the desktop status reads recorded in `config-consent-v6.1` and the
//! same-key confirmation recorded in `callosum-desktop-approver-v2.3`, and
//! with constructed shapes, refusals and races, each labelled as such. No
//! key store or connection is used: each step is the rules' answer to one
//! input, and every request is checked against the connection it would go
//! over before it would be sent.

use super::*;
use serde_json::json;

/// The paired computer's transport fingerprint in the v2.3 recording.
const VM: &str = "3d74359e38a88a425a57d8716fe3c08d";
/// The paired desktop's computer in the v6.1 recording (constructed name).
const PORTABLE: &str = "portable";
/// The binding number of the link selected now (constructed).
const LINK: u64 = 7;
/// The epoch of the connection to this computer (constructed).
const EPOCH: u64 = 3;
/// This computer's local inventory identifier (constructed).
const HERE: &str = "c0ffee11d2a94b7e";

/// The v2.3 same-key confirmation group.
fn revouch() -> Value {
    let cases: Value =
        serde_json::from_str(fixture!("callosum-desktop-approver-v2.3/cases.json")).unwrap();
    cases["revouch"].clone()
}

/// A request or reply v2.3 keeps as a JSON string.
fn inner(value: &Value) -> Value {
    serde_json::from_str(value.as_str().unwrap()).unwrap()
}

/// A v6.1 desktop status reply, by its recorded name.
fn consent(name: &str) -> Value {
    let file: Value =
        serde_json::from_str(fixture!("config-consent-v6.1/key-operations.json")).unwrap();
    file["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == name)
        .unwrap_or_else(|| panic!("no recorded case {name}"))["reply"]
        .clone()
}

fn decoded(status: &Value) -> Result<StatusObservation, Failure<StatusRefusal>> {
    wire::decode_status_observation(&serde_json::to_vec(status).unwrap()).map_err(Failure::from)
}

fn confirmed(reply: &Value) -> Result<ConfirmReply, Failure<ConfirmRefusal>> {
    wire::decode_confirm(reply.as_str().unwrap().as_bytes()).map_err(Failure::from)
}

/// A constructed refusal of a confirmation, as Connected Devices spells one.
fn refused(code: &str, detail: Value) -> Failure<ConfirmRefusal> {
    match wire::decode_confirm(
        &serde_json::to_vec(&json!({"code": code, "detail": detail})).unwrap(),
    ) {
        Err(error) => Failure::from(error),
        Ok(_) => panic!("{code} is a refusal"),
    }
}

/// A recorded status read with its eligibility fields replaced: `None`
/// leaves a field out. A constructed shape.
fn reshaped(mut status: Value, records: Option<Value>, since: Option<Value>) -> Value {
    let fields = status.as_object_mut().unwrap();
    fields.remove("fleet_records");
    fields.remove("fleet_since_ms");
    if let Some(records) = records {
        fields.insert("fleet_records".into(), records);
    }
    if let Some(since) = since {
        fields.insert("fleet_since_ms".into(), since);
    }
    status
}

/// v2.3's status before the confirmation with the voucher's permission
/// lost: constructed, as v2.3 records it still eligible.
fn vm_lost() -> Value {
    reshaped(
        revouch()["status_before"].clone(),
        Some(json!(false)),
        Some(Value::Null),
    )
}

/// The pairing v2.3 records, with this desktop's account key as its
/// confirmation sends it.
fn vm() -> Pairing {
    let request = inner(&revouch()["confirm_same_key"]["request"]);
    Pairing {
        computer: VM.into(),
        remote_static_key: STATIC.into(),
        pairing_id: PAIR.into(),
        device_key: hex::decode(request["params"]["device_key"].as_str().unwrap())
            .unwrap()
            .try_into()
            .unwrap(),
    }
}

/// The paired desktop v6.1 records: its account key is `[3; 32]`, whose
/// SHA-256 begins with the recorded `device_fingerprint`.
fn portable() -> Pairing {
    let status = consent("desktop_status_none");
    Pairing {
        computer: PORTABLE.into(),
        remote_static_key: status["computer"].as_str().unwrap().into(),
        pairing_id: status["pairing_id"].as_str().unwrap().into(),
        device_key: [3; 32],
    }
}

/// The approval key v6.1's desktop registered, recorded as a public key in
/// `claustrum-vault-app-approval-v1`.
fn portable_keys() -> Keys {
    let file: Value =
        serde_json::from_str(fixture!("claustrum-vault-app-approval-v1/cases.json")).unwrap();
    let case = file["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "replace_app_keys_after_proof_moves")
        .unwrap();
    let bytes = hex::decode(case["params"]["approval_pub"].as_str().unwrap()).unwrap();
    let key =
        ApprovalKey::from_public(ApprovalPublicKey::P256(&bytes.try_into().unwrap())).unwrap();
    assert_eq!(
        hex::encode(key.fingerprint()),
        consent("desktop_status_vouched")["fingerprint"]
    );
    Keys {
        approval: Slot::Found(key),
        deposit: Slot::Found(DEPOSIT),
    }
}

/// Rules holding `keys`, with the connection to this computer known and
/// the link to `pairing`'s computer selected, before any read.
fn linked(pairing: Pairing, keys: Keys) -> Rules {
    let mut rules = Rules::new(keys);
    rules.observe_local_target(Some(LocalTarget {
        computer: HERE.into(),
        epoch: EPOCH,
    }));
    assert!(rules.observe_links([(pairing.computer.as_str(), LINK)]));
    rules.pair(pairing);
    rules
}

/// [`linked`], then `status` read over the selected link, given to the
/// rules as the source gives a read it made itself.
fn observed_over(pairing: Pairing, keys: Keys, status: &Value) -> Rules {
    let computer = pairing.computer.clone();
    let mut rules = linked(pairing, keys);
    let result = decoded(status);
    rules.observe_status(&computer, &result.clone().unwrap().reply);
    rules.observe_fresh_status(&computer, LINK, &result);
    rules
}

/// Press a prepared Set up again or Confirm, through the gate, once.
fn press_again(rules: &mut Rules, prepared: PreparedSetupAgain, now: Instant) -> Action {
    let operation = prepared.operation();
    let mut gate = Gate::settled(now);
    gate.authorize(operation.clone(), Press::Direct, now)
        .unwrap();
    let action = rules.start_setup_again(prepared, &mut gate, now).unwrap();
    assert!(gate.consume(&operation, now).is_err(), "one press, one use");
    action
}

/// Press a prepared Set up again or Confirm drawn before a change: the
/// press is spent and nothing starts.
fn press_stale(rules: &mut Rules, prepared: PreparedSetupAgain, now: Instant) {
    let mut gate = Gate::settled(now);
    gate.authorize(prepared.operation(), Press::Direct, now)
        .unwrap();
    assert!(matches!(
        rules.start_setup_again(prepared, &mut gate, now),
        Err(SetupError::Stale)
    ));
}

fn setup_again_operation(computer: &str, approval: &str) -> Operation {
    Operation {
        kind: "approval_key.setup_again",
        target: components([computer, PAIR]),
        choice: approval.into(),
    }
}

/// What the presence and vault exchanges, Turn off and the keys'
/// protection rely on for `computer`, to show it holds through a change.
fn held(rules: &Rules, computer: &str) -> (PresenceBinding, Option<Fingerprint>, bool) {
    assert!(rules.prepare_turn_off(computer).is_some(), "Turn off holds");
    assert!(
        rules.others_may_hold_keys("", [computer]),
        "the keys stay protected"
    );
    (
        rules
            .presence_binding(computer)
            .expect("the registration holds"),
        rules
            .vault_binding(computer)
            .map(|binding| binding.deposit_fingerprint),
        rules.records[computer].pending.is_none(),
    )
}

/// The v2.3 pairing set up by an earlier set-up through the vault, whose
/// read for permissions then found the voucher's permission lost.
fn vm_ready(now: Instant) -> Rules {
    let mut rules = linked(vm(), found());
    let prepared = rules.prepare_setup(VM).unwrap();
    let mut gate = Gate::settled(now);
    gate.authorize(prepared.operation(), Press::Direct, now)
        .unwrap();
    let (ticket, _) = confirm(rules.start_setup(prepared, &mut gate, now).unwrap());
    let receipt = confirmed(&revouch()["confirm_same_key"]["reply"]);
    let (ticket, _) = vault(rules.confirm_finished(&ticket, receipt, now));
    let check = read(rules.vault_finished(&ticket, Ok(PhoneKeysReply::Stored)));
    assert!(rules.status_finished(&check, decoded(&vm_lost())).is_none());
    assert!(rules.vault_binding(VM).is_some());
    rules
}

#[test]
fn each_recorded_desktop_status_gives_its_permission_state() {
    for (name, expected) in [
        ("desktop_status_none", Permission::Off),
        ("desktop_status_vouched", Permission::Eligible),
        ("desktop_status_unvouched", Permission::Lost),
        ("desktop_status_revouched", Permission::Eligible),
        ("desktop_status_no_voucher", Permission::Lost),
    ] {
        let rules = observed_over(portable(), portable_keys(), &consent(name));
        assert_eq!(rules.permission(PORTABLE), Some(expected), "{name}");
        assert_eq!(
            rules.prepare_setup_again(PORTABLE).is_some(),
            expected == Permission::Lost,
            "{name}"
        );
        let registered = expected != Permission::Off;
        assert_eq!(
            rules.presence_binding(PORTABLE).is_some(),
            registered,
            "{name}"
        );
        assert_eq!(
            rules.prepare_turn_off(PORTABLE).is_some(),
            registered,
            "{name}"
        );
    }
    // The loss, then the recovery at a later time, read in turn over the
    // same link: no write is needed for the second to restore readiness.
    let mut rules = observed_over(
        portable(),
        portable_keys(),
        &consent("desktop_status_vouched"),
    );
    for (name, expected) in [
        ("desktop_status_unvouched", Permission::Lost),
        ("desktop_status_revouched", Permission::Eligible),
    ] {
        rules.observe_fresh_status(PORTABLE, LINK, &decoded(&consent(name)));
        assert_eq!(rules.permission(PORTABLE), Some(expected), "{name}");
    }
    // The same replies for another account device enable no permission
    // choice: a registration stays on for other approvals, and no key
    // there is not proof that this desktop has none.
    for (name, expected) in [
        ("desktop_status_none", Permission::CheckFailed),
        ("desktop_status_vouched", Permission::Unverified),
        ("desktop_status_unvouched", Permission::Unverified),
    ] {
        let other_device = Pairing {
            device_key: [6; 32],
            ..portable()
        };
        let rules = observed_over(other_device, portable_keys(), &consent(name));
        assert_eq!(rules.permission(PORTABLE), Some(expected), "{name}");
        assert!(rules.prepare_setup_again(PORTABLE).is_none(), "{name}");
    }
}

/// Constructed shapes of the two eligibility fields beside a recorded
/// registration, and the edges of the start time.
#[test]
fn only_true_with_a_valid_time_is_eligible_and_only_false_with_null_offers_set_up_again() {
    let vouched = consent("desktop_status_vouched");
    for (row, records, since, expected) in [
        ("absent", None, None, Permission::Unverified),
        (
            "true with a time",
            Some(json!(true)),
            Some(json!(300)),
            Permission::Eligible,
        ),
        (
            "true with null",
            Some(json!(true)),
            Some(Value::Null),
            Permission::Unverified,
        ),
        (
            "true, time missing",
            Some(json!(true)),
            None,
            Permission::Unverified,
        ),
        (
            "false with null",
            Some(json!(false)),
            Some(Value::Null),
            Permission::Lost,
        ),
        (
            "false with a time",
            Some(json!(false)),
            Some(json!(300)),
            Permission::Unverified,
        ),
        (
            "false, time missing",
            Some(json!(false)),
            None,
            Permission::Unverified,
        ),
        (
            "wrong type",
            Some(json!("true")),
            Some(json!(300)),
            Permission::Unverified,
        ),
        (
            "time 0",
            Some(json!(true)),
            Some(json!(0)),
            Permission::Eligible,
        ),
        (
            "largest safe time",
            Some(json!(true)),
            Some(json!(9007199254740991u64)),
            Permission::Eligible,
        ),
        (
            "past the largest safe time",
            Some(json!(true)),
            Some(json!(9007199254740992u64)),
            Permission::Unverified,
        ),
        (
            "negative time",
            Some(json!(true)),
            Some(json!(-1)),
            Permission::Unverified,
        ),
        (
            "fractional time",
            Some(json!(true)),
            Some(json!(300.5)),
            Permission::Unverified,
        ),
    ] {
        let status = reshaped(vouched.clone(), records, since);
        let rules = observed_over(portable(), portable_keys(), &status);
        assert_eq!(rules.permission(PORTABLE), Some(expected), "{row}");
        assert_eq!(
            rules.prepare_setup_again(PORTABLE).is_some(),
            expected == Permission::Lost,
            "{row}"
        );
        // Every shape keeps the registration for other approvals.
        assert!(rules.presence_binding(PORTABLE).is_some(), "{row}");
        assert!(rules.prepare_turn_off(PORTABLE).is_some(), "{row}");
    }
}

#[test]
fn a_read_counts_only_over_the_selected_link_for_this_pairing() {
    let lost = decoded(&consent("desktop_status_unvouched"));
    let mut rules = Rules::new(portable_keys());
    rules.observe_local_target(Some(LocalTarget {
        computer: HERE.into(),
        epoch: EPOCH,
    }));
    rules.pair(portable());
    rules.observe_fresh_status(PORTABLE, LINK, &lost);
    assert_eq!(
        rules.permission(PORTABLE),
        Some(Permission::Reading),
        "no link selected"
    );
    assert!(rules.observe_links([(PORTABLE, LINK)]));
    rules.observe_fresh_status(PORTABLE, LINK - 1, &lost);
    assert_eq!(
        rules.permission(PORTABLE),
        Some(Permission::Reading),
        "a read over an older link"
    );
    rules.observe_fresh_status(PORTABLE, LINK, &lost);
    assert_eq!(rules.permission(PORTABLE), Some(Permission::Lost));
    assert!(!rules.observe_links([(PORTABLE, LINK)]), "the same link");
    assert_eq!(rules.permission(PORTABLE), Some(Permission::Lost));

    // Constructed replies for another pairing or static key.
    for (field, other) in [
        (
            "pairing_id",
            json!("0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:9"),
        ),
        ("computer", json!("02".repeat(32))),
    ] {
        let mut status = consent("desktop_status_unvouched");
        status[field] = other;
        let rules = observed_over(portable(), portable_keys(), &status);
        assert_eq!(
            rules.permission(PORTABLE),
            Some(Permission::CheckFailed),
            "{field}"
        );
        assert!(rules.prepare_setup_again(PORTABLE).is_none(), "{field}");
    }

    // Set up again's confirmation goes over the connection to this
    // computer, so it waits until that is known.
    let mut rules = observed_over(
        portable(),
        portable_keys(),
        &consent("desktop_status_unvouched"),
    );
    rules.observe_local_target(None);
    assert_eq!(rules.permission(PORTABLE), Some(Permission::Lost));
    assert!(rules.prepare_setup_again(PORTABLE).is_none());
}

#[test]
fn a_new_link_device_key_pairing_or_static_key_forgets_the_observation_and_its_presses() {
    let now = Instant::now();
    for change in [
        "new link",
        "link gone",
        "device key",
        "pairing",
        "static key",
    ] {
        let mut rules = observed_over(
            portable(),
            portable_keys(),
            &consent("desktop_status_unvouched"),
        );
        let prepared = rules.prepare_setup_again(PORTABLE).unwrap();
        match change {
            "new link" => assert!(rules.observe_links([(PORTABLE, LINK + 1)])),
            "link gone" => assert!(rules.observe_links(std::iter::empty::<(&str, u64)>())),
            "device key" => rules.pair(Pairing {
                device_key: [4; 32],
                ..portable()
            }),
            "pairing" => rules.pair(Pairing {
                pairing_id: "renewed".into(),
                ..portable()
            }),
            _ => rules.pair(Pairing {
                remote_static_key: "renewed".into(),
                ..portable()
            }),
        }
        assert_eq!(
            rules.permission(PORTABLE),
            Some(Permission::Reading),
            "{change}"
        );
        assert!(rules.prepare_setup_again(PORTABLE).is_none(), "{change}");
        press_stale(&mut rules, prepared, now);
        assert!(rules.records[PORTABLE].pending.is_none(), "{change}");
        if matches!(change, "new link" | "link gone") {
            assert!(
                rules.presence_binding(PORTABLE).is_some(),
                "the presence exchange keeps its contract"
            );
        }
    }
}

#[test]
fn set_up_again_sends_the_recorded_same_key_confirm_here_then_reads_the_peer() {
    let now = Instant::now();
    let recorded = revouch();
    let request = inner(&recorded["confirm_same_key"]["request"]);
    for row in ["ready vault", "missing deposit", "blocked deposit"] {
        let mut rules = match row {
            "ready vault" => vm_ready(now),
            "missing deposit" => observed_over(
                vm(),
                Keys {
                    deposit: Slot::Missing,
                    ..found()
                },
                &vm_lost(),
            ),
            _ => observed_over(
                vm(),
                Keys {
                    deposit: Slot::Blocked(KeyFailure::LockedOrUnavailable),
                    ..found()
                },
                &vm_lost(),
            ),
        };
        assert_eq!(rules.permission(VM), Some(Permission::Lost), "{row}");
        let before = held(&rules, VM);
        assert_eq!(before.1.is_some(), row == "ready vault");
        let prepared = rules.prepare_setup_again(VM).unwrap();
        assert_eq!(
            prepared.operation(),
            setup_again_operation(VM, APPROVAL_SHA)
        );
        let (ticket, plan) = confirm(Some(press_again(&mut rules, prepared, now)));
        // To Connected Devices on this computer, naming the selected peer,
        // byte for byte as recorded; never to the peer itself.
        let (op, params) = plan.for_test_connection(None).unwrap();
        assert_eq!(op.name(), request["method"]);
        assert_eq!(params, &request["params"], "{row}");
        assert!(plan.for_test_connection(Some(VM)).is_err());
        assert_eq!(ticket.epoch(), Some(EPOCH));
        // While it is out: no card's check, no second change, and the
        // registration stands.
        assert_eq!(rules.permission(VM), Some(Permission::SettingUpAgain));
        assert!(rules.busy(VM).is_none());
        assert!(rules.prepare_turn_off(VM).is_none());
        assert!(rules.prepare_setup(VM).is_none());
        assert!(rules.check_again(VM).is_none());
        assert_eq!(rules.presence_binding(VM).as_ref(), Some(&before.0));
        let receipt = confirmed(&recorded["confirm_same_key"]["reply"]);
        let check = read(rules.confirm_finished(&ticket, receipt, now));
        assert_eq!(check.link(), Some(LINK));
        assert_eq!(rules.permission(VM), Some(Permission::Reading));
        assert!(
            rules
                .status_finished(&check, decoded(&recorded["status_after"]))
                .is_none(),
            "{row}: nothing follows the read"
        );
        assert_eq!(rules.permission(VM), Some(Permission::Eligible), "{row}");
        assert_eq!(held(&rules, VM), before, "{row}");
    }
}

#[test]
fn a_typed_set_up_again_waits_for_its_own_confirm_and_spends_the_recorded_token_once() {
    let now = Instant::now();
    let recorded = revouch();
    let typed = &recorded["typed"];
    let summary = inner(&typed["challenge"]["reply"])["detail"]["summary"].clone();
    for ending in [
        "confirm",
        "cancel",
        "expiry",
        "this computer’s connection",
        "peer link",
    ] {
        let mut rules = observed_over(vm(), found(), &vm_lost());
        let before = held(&rules, VM);
        let prepared = rules.prepare_setup_again(VM).unwrap();
        let (ticket, plan) = confirm(Some(press_again(&mut rules, prepared, now)));
        let request = inner(&typed["challenge"]["request"]);
        assert_eq!(
            plan.for_test_connection(None).unwrap().1,
            &request["params"]
        );
        let challenge = confirmed(&typed["challenge"]["reply"]);
        assert!(rules.confirm_finished(&ticket, challenge, now).is_none());
        assert_eq!(rules.permission(VM), Some(Permission::ConfirmingAgain));
        let (attempt, shown) = rules.setup_again_confirmation(VM).unwrap();
        let attempt = attempt.clone();
        assert!(attempt == ticket);
        assert_eq!(shown, summary);
        // While it waits, the registration, Turn off and protection hold.
        assert_eq!(held(&rules, VM), before, "{ending}");
        assert!(rules.busy(VM).is_none());
        assert!(rules.prepare_setup_again(VM).is_none());
        assert!(rules.prepare_setup(VM).is_none());
        let confirm_press = rules.prepare_setup_again_confirm(VM).unwrap();
        assert_eq!(
            confirm_press.operation(),
            setup_again_operation(VM, APPROVAL_SHA)
        );
        let (note, after) = match ending {
            "confirm" => {
                let (retry, plan) = confirm(Some(press_again(&mut rules, confirm_press, now)));
                let request = inner(&typed["retry"]["request"]);
                let (op, params) = plan.for_test_connection(None).unwrap();
                assert_eq!(op.name(), request["method"]);
                assert_eq!(params, &request["params"]);
                assert!(rules.setup_again_confirmation(VM).is_none());
                let receipt = confirmed(&typed["retry"]["reply"]);
                let check = read(rules.confirm_finished(&retry, receipt, now));
                assert!(
                    rules
                        .status_finished(&check, decoded(&recorded["status_after"]))
                        .is_none()
                );
                assert_eq!(rules.permission(VM), Some(Permission::Eligible));
                assert_eq!(held(&rules, VM), before);
                continue;
            }
            "cancel" => {
                assert!(rules.cancel_setup_again(&attempt));
                (Some(PermissionNote::NotConfirmed), Permission::Lost)
            }
            "expiry" => {
                rules.expire_tokens(now + Duration::from_secs(119));
                assert_eq!(rules.permission(VM), Some(Permission::ConfirmingAgain));
                rules.expire_tokens(now + Duration::from_secs(120));
                (Some(PermissionNote::Expired), Permission::Lost)
            }
            "this computer’s connection" => {
                rules.observe_local_target(Some(LocalTarget {
                    computer: HERE.into(),
                    epoch: EPOCH + 1,
                }));
                (None, Permission::Lost)
            }
            _ => {
                assert!(rules.observe_links([(VM, LINK + 1)]));
                (None, Permission::Reading)
            }
        };
        assert_eq!(rules.permission_note(VM), note, "{ending}");
        assert_eq!(rules.permission(VM), Some(after), "{ending}");
        assert!(rules.setup_again_confirmation(VM).is_none(), "{ending}");
        assert!(!rules.cancel_setup_again(&attempt), "{ending}");
        press_stale(&mut rules, confirm_press, now);
        assert_eq!(held(&rules, VM), before, "{ending}: nothing was sent");
    }
}

/// A Cancel drawn for an older typed confirmation can't end the current one.
#[test]
fn an_older_cancel_leaves_the_current_typed_confirmation() {
    let now = Instant::now();
    let typed = revouch()["typed"].clone();
    let mut rules = observed_over(vm(), found(), &vm_lost());
    let mut attempts = Vec::new();
    for _ in 0..2 {
        if let Some((attempt, _)) = rules.setup_again_confirmation(VM) {
            let attempt = attempt.clone();
            assert!(rules.cancel_setup_again(&attempt));
        }
        let prepared = rules.prepare_setup_again(VM).unwrap();
        let (ticket, _) = confirm(Some(press_again(&mut rules, prepared, now)));
        let challenge = confirmed(&typed["challenge"]["reply"]);
        assert!(rules.confirm_finished(&ticket, challenge, now).is_none());
        attempts.push(ticket);
    }
    assert!(!rules.cancel_setup_again(&attempts[0]));
    assert_eq!(rules.permission(VM), Some(Permission::ConfirmingAgain));
    assert!(rules.setup_again_confirmation(VM).unwrap().0 == &attempts[1]);
    assert!(rules.cancel_setup_again(&attempts[1]));
}

#[test]
fn each_set_up_again_refusal_keeps_the_registration_and_gives_its_note() {
    let now = Instant::now();
    let typed = |summary: &str| {
        refused(
            "fed_operator_typed_confirmation_required",
            json!({"confirm": "00000000000000000000000000000000", "summary": summary}),
        )
    };
    let rows = [
        (
            "stale",
            refused("fed_operator_confirmation_stale", Value::Null),
            PermissionNote::Expired,
        ),
        (
            "busy",
            refused("fed_busy", Value::Null),
            PermissionNote::Wait,
        ),
        (
            "voucher can't confirm desktops",
            refused("fed_approval_key_refused", json!({"reason": "not_allowed"})),
            PermissionNote::VoucherRefused,
        ),
        (
            "another vouch refusal",
            refused("fed_approval_key_refused", json!({"reason": "not_paired"})),
            PermissionNote::NotConfirmed,
        ),
        (
            "declined",
            refused("fed_operator_confirmation_refused", Value::Null),
            PermissionNote::NotConfirmed,
        ),
        (
            "app only",
            refused("fed_operator_app_only", Value::Null),
            PermissionNote::NotConfirmed,
        ),
        (
            "unknown code",
            refused("fed_something_new", Value::Null),
            PermissionNote::NotConfirmed,
        ),
        (
            "not sent",
            Failure::Unreachable,
            PermissionNote::NotConfirmed,
        ),
        (
            "cancelled",
            Failure::Cancelled,
            PermissionNote::NotConfirmed,
        ),
        ("empty summary", typed(""), PermissionNote::NotConfirmed),
        (
            "blank summary",
            typed("  \n "),
            PermissionNote::NotConfirmed,
        ),
        (
            "the code as summary",
            typed("fed_operator_typed_confirmation_required"),
            PermissionNote::NotConfirmed,
        ),
        (
            "a control character",
            typed("Let Alfonso\u{7} answer"),
            PermissionNote::NotConfirmed,
        ),
        (
            "a direction override",
            typed("Let Alfonso \u{202E}answer"),
            PermissionNote::NotConfirmed,
        ),
        (
            "a fingerprint",
            typed(&format!("Key {APPROVAL_SHA}")),
            PermissionNote::NotConfirmed,
        ),
    ];
    for (row, refusal, note) in rows {
        let mut rules = observed_over(vm(), found(), &vm_lost());
        let before = held(&rules, VM);
        let prepared = rules.prepare_setup_again(VM).unwrap();
        let (ticket, _) = confirm(Some(press_again(&mut rules, prepared, now)));
        assert!(
            rules.confirm_finished(&ticket, Err(refusal), now).is_none(),
            "{row}: nothing is sent again"
        );
        assert_eq!(rules.permission_note(VM), Some(note), "{row}");
        assert_eq!(rules.permission(VM), Some(Permission::Lost), "{row}");
        assert!(rules.setup_again_confirmation(VM).is_none(), "{row}");
        assert_eq!(held(&rules, VM), before, "{row}");
        // The next press starts afresh and clears the note.
        let prepared = rules.prepare_setup_again(VM).unwrap();
        confirm(Some(press_again(&mut rules, prepared, now)));
        assert_eq!(rules.permission_note(VM), None, "{row}");
    }
    // Why the person's confirmation is missing is noted in Connected Devices'
    // own sentence, and Set up again stays offered.
    for refusal in crate::wire::operator_confirmation::samples::refusals("No change was made.") {
        let mut rules = observed_over(vm(), found(), &vm_lost());
        let before = held(&rules, VM);
        let prepared = rules.prepare_setup_again(VM).unwrap();
        let (ticket, _) = confirm(Some(press_again(&mut rules, prepared, now)));
        let answer = Err(Failure::Refused(
            ConfirmRefusal::from_error(&refusal).unwrap(),
        ));
        assert!(rules.confirm_finished(&ticket, answer, now).is_none());
        assert_eq!(
            rules.permission_note(VM),
            Some(PermissionNote::Unconfirmed(refusal.message))
        );
        assert_eq!(held(&rules, VM), before);
        assert!(rules.prepare_setup_again(VM).is_some());
    }
    // A summary over several lines is shown whole and can be confirmed.
    let mut rules = observed_over(vm(), found(), &vm_lost());
    let prepared = rules.prepare_setup_again(VM).unwrap();
    let (ticket, _) = confirm(Some(press_again(&mut rules, prepared, now)));
    let lines = "Let Alfonso Desktop on this computer\nanswer approvals from \"Test VM\"?";
    assert!(
        rules
            .confirm_finished(&ticket, Err(typed(lines)), now)
            .is_none()
    );
    assert_eq!(rules.setup_again_confirmation(VM).unwrap().1, lines);
    assert!(rules.prepare_setup_again_confirm(VM).is_some());
}

#[test]
fn a_lost_set_up_again_reads_once_then_leaves_eligibility_unverified() {
    let now = Instant::now();
    let recorded = revouch();
    for row in [
        "outcome unknown",
        "unreadable answer",
        "key changed while out",
        "receipt for another key",
        "receipt for another pairing",
    ] {
        let mut rules = observed_over(vm(), found(), &vm_lost());
        let before = held(&rules, VM);
        let prepared = rules.prepare_setup_again(VM).unwrap();
        let (ticket, _) = confirm(Some(press_again(&mut rules, prepared, now)));
        let mut receipt = inner(&recorded["confirm_same_key"]["reply"]);
        let next = match row {
            "outcome unknown" => rules.confirm_finished(
                &ticket,
                Err(Failure::Refused(ConfirmRefusal::OutcomeUnknown)),
                now,
            ),
            "unreadable answer" => rules.confirm_finished(&ticket, Err(Failure::Malformed), now),
            "key changed while out" => {
                rules.observe_keys(Keys {
                    approval: Slot::Blocked(KeyFailure::LockedOrUnavailable),
                    ..found()
                });
                rules.observe_keys(found());
                let late = confirmed(&recorded["confirm_same_key"]["reply"]);
                rules.confirm_finished(&ticket, late, now)
            }
            // Constructed receipts that don't name what was submitted.
            "receipt for another key" => {
                receipt["fingerprint"] = json!("ab".repeat(32));
                let receipt = json!(receipt.to_string());
                rules.confirm_finished(&ticket, confirmed(&receipt), now)
            }
            _ => {
                receipt["pairing_id"] = json!("0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:9");
                let receipt = json!(receipt.to_string());
                rules.confirm_finished(&ticket, confirmed(&receipt), now)
            }
        };
        if matches!(row, "outcome unknown" | "unreadable answer") {
            let check = read(next);
            assert_eq!(rules.permission(VM), Some(Permission::Reading), "{row}");
            assert!(
                rules
                    .status_finished(&check, Err(Failure::Unreachable))
                    .is_none(),
                "{row}"
            );
        } else {
            assert!(next.is_none(), "{row}: no read and no write follow");
        }
        // On for other approvals, never shown as gone, never offering Set
        // up again, and Check again is the way on.
        assert_eq!(rules.permission(VM), Some(Permission::Unverified), "{row}");
        assert!(rules.prepare_setup_again(VM).is_none(), "{row}");
        assert_eq!(rules.permission_note(VM), None, "{row}");
        assert_eq!(held(&rules, VM), before, "{row}");
        let check = read(rules.check_again(VM));
        assert!(
            rules
                .status_finished(&check, decoded(&recorded["status_after"]))
                .is_none(),
            "{row}: Check again writes nothing"
        );
        assert_eq!(rules.permission(VM), Some(Permission::Eligible), "{row}");
    }
}

/// The lost-to-restored transition, with the two recorded observations
/// either side of a Set up again whose receipt is constructed for v6.1's
/// pairing (v2.3 records the confirmation for another one).
#[test]
fn set_up_again_after_a_recorded_loss_is_restored_by_the_recorded_revouched_read() {
    let now = Instant::now();
    let mut rules = observed_over(
        portable(),
        portable_keys(),
        &consent("desktop_status_unvouched"),
    );
    assert_eq!(rules.permission(PORTABLE), Some(Permission::Lost));
    let prepared = rules.prepare_setup_again(PORTABLE).unwrap();
    let fingerprint = consent("desktop_status_unvouched")["fingerprint"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(prepared.operation().choice, fingerprint);
    let (ticket, plan) = confirm(Some(press_again(&mut rules, prepared, now)));
    let (_, params) = plan.for_test_connection(None).unwrap();
    assert_eq!(params["computer"], PORTABLE);
    assert_eq!(params["device_key"], hex::encode([3; 32]));
    let mut receipt = consent("desktop_status_unvouched");
    receipt["state"] = json!("already_registered");
    let receipt = reshaped(receipt, None, None);
    let check = read(rules.confirm_finished(&ticket, confirmed(&json!(receipt.to_string())), now));
    assert!(
        rules
            .status_finished(&check, decoded(&consent("desktop_status_revouched")))
            .is_none()
    );
    assert_eq!(rules.permission(PORTABLE), Some(Permission::Eligible));
}

#[test]
fn a_replaced_link_ends_the_original_setup_challenge_and_the_queued_vault_step() {
    let now = Instant::now();
    let start = |rules: &mut Rules| {
        let prepared = rules.prepare_setup(VM).unwrap();
        let mut gate = Gate::settled(now);
        gate.authorize(prepared.operation(), Press::Direct, now)
            .unwrap();
        confirm(rules.start_setup(prepared, &mut gate, now).unwrap()).0
    };

    let mut rules = linked(vm(), found());
    let ticket = start(&mut rules);
    let challenge = confirmed(&revouch()["typed"]["challenge"]["reply"]);
    assert!(rules.confirm_finished(&ticket, challenge, now).is_none());
    assert!(rules.confirmation_summary(VM).is_some());
    let prepared = rules.prepare_setup(VM).unwrap();
    assert!(rules.observe_links([(VM, LINK + 1)]));
    assert!(rules.confirmation_summary(VM).is_none());
    let mut gate = Gate::settled(now);
    gate.authorize(prepared.operation(), Press::Direct, now)
        .unwrap();
    assert!(matches!(
        rules.start_setup(prepared, &mut gate, now),
        Err(SetupError::Stale)
    ));

    let mut rules = linked(vm(), found());
    let ticket = start(&mut rules);
    let receipt = confirmed(&revouch()["confirm_same_key"]["reply"]);
    let (queued, _) = vault(rules.confirm_finished(&ticket, receipt, now));
    assert!(rules.is_out(&queued));
    assert!(rules.observe_links([]));
    assert!(!rules.is_out(&queued));
    assert!(
        rules
            .vault_finished(&queued, Ok(PhoneKeysReply::Stored))
            .is_none()
    );
    assert_eq!(rules.vault(VM), Some(&Vault::OutcomeUnknown));
    assert!(rules.vault_binding(VM).is_none());
    assert!(rules.others_may_hold_keys("", [VM]));
}

#[test]
fn a_replaced_link_ends_setup_before_its_old_confirmation_arrives() {
    let now = Instant::now();
    let mut rules = linked(vm(), found());
    let prepared = rules.prepare_setup(VM).unwrap();
    let mut gate = Gate::settled(now);
    gate.authorize(prepared.operation(), Press::Direct, now)
        .unwrap();
    let (ticket, _) = confirm(rules.start_setup(prepared, &mut gate, now).unwrap());
    assert!(rules.observe_links([(VM, LINK + 1)]));
    let old = confirmed(&revouch()["confirm_same_key"]["reply"]);
    assert!(old.is_ok());
    assert!(
        rules.confirm_finished(&ticket, old, now).is_none(),
        "a late setup receipt started another operation after reconnect"
    );
    assert!(rules.presence_binding(VM).is_none());
    assert!(rules.vault_binding(VM).is_none());
    assert_eq!(rules.permission(VM), Some(Permission::SetupUnconfirmed));
    let current = read(rules.check_again(VM));
    assert_eq!(current.link(), Some(LINK + 1));
    assert!(
        rules
            .status_finished(&current, decoded(&revouch()["status_after"]))
            .is_none()
    );
    assert_eq!(rules.permission(VM), Some(Permission::Eligible));
    assert!(rules.presence_binding(VM).is_some());
    assert!(rules.vault_binding(VM).is_none());
}

#[test]
fn a_replaced_link_ends_recovery_before_its_old_reply_arrives() {
    let now = Instant::now();
    let mut rules = linked(vm(), found());
    let prepared = rules.prepare_setup(VM).unwrap();
    let mut gate = Gate::settled(now);
    gate.authorize(prepared.operation(), Press::Direct, now)
        .unwrap();
    let (ticket, _) = confirm(rules.start_setup(prepared, &mut gate, now).unwrap());
    let recovery = read(rules.confirm_finished(
        &ticket,
        Err(Failure::Refused(ConfirmRefusal::OutcomeUnknown)),
        now,
    ));
    assert_eq!(recovery.link(), Some(LINK));
    assert!(rules.observe_links([(VM, LINK + 1)]));
    let good = decoded(&revouch()["status_before"]);
    assert!(
        rules.status_finished(&recovery, good.clone()).is_none(),
        "an old read started another operation after reconnect"
    );
    assert!(rules.presence_binding(VM).is_none());
    assert!(rules.vault_binding(VM).is_none());
    assert_eq!(rules.permission(VM), Some(Permission::SetupUnconfirmed));
    let current = read(rules.check_again(VM));
    assert_eq!(current.link(), Some(LINK + 1));
    assert!(rules.status_finished(&current, good).is_none());
    assert_eq!(rules.permission(VM), Some(Permission::Eligible));
    assert!(rules.presence_binding(VM).is_some());
    assert!(rules.vault_binding(VM).is_none());
}

/// A press's read for permissions, and the read after a lost Turn off, are
/// set aside too when the link is replaced: their old answers apply
/// nothing, the removal stays unresolved and protected, and a read over the
/// new link decides.
#[test]
fn a_replaced_link_sets_aside_every_read_out_over_the_old_one() {
    let now = Instant::now();
    let after = decoded(&revouch()["status_after"]);
    let mut rules = observed_over(vm(), found(), &vm_lost());
    let check = read(rules.check_again(VM));
    assert!(rules.observe_links([(VM, LINK + 1)]));
    assert!(!rules.is_out(&check));
    assert!(rules.status_finished(&check, after.clone()).is_none());
    assert_eq!(rules.permission(VM), Some(Permission::Reading));
    rules.observe_fresh_status(VM, LINK + 1, &after);
    assert_eq!(rules.permission(VM), Some(Permission::Eligible));

    let mut rules = observed_over(vm(), found(), &revouch()["status_before"]);
    let turn_off = rules.prepare_turn_off(VM).unwrap();
    let mut gate = Gate::settled(now);
    gate.authorize(turn_off.operation(), Press::Direct, now)
        .unwrap();
    let Action::Remove(removal, _) = rules.start_turn_off(turn_off, &mut gate, now).unwrap() else {
        panic!("Turn off sends one removal");
    };
    rules.cancel(&removal);
    let stale = read(rules.read_status(VM));
    assert!(rules.observe_links([(VM, LINK + 1)]));
    assert!(rules.status_finished(&stale, after).is_none());
    assert_eq!(rules.permission(VM), Some(Permission::TurnOffUnconfirmed));
    assert_eq!(rules.connected_devices(VM), Some(ConnectedDevices::Unknown));
    assert!(rules.prepare_turn_off(VM).is_none());
    assert!(rules.others_may_hold_keys("", [VM]));
    let current = read(rules.check_again(VM));
    assert_eq!(current.link(), Some(LINK + 1));
    // Constructed: the recorded status with no key registered.
    let mut none = reshaped(revouch()["status_before"].clone(), None, None);
    none["state"] = json!("none");
    none.as_object_mut().unwrap().remove("fingerprint");
    assert!(rules.status_finished(&current, decoded(&none)).is_none());
    assert_eq!(rules.permission(VM), Some(Permission::Off));
    assert_eq!(
        rules.connected_devices(VM),
        Some(ConnectedDevices::NotRegistered)
    );
}

#[test]
fn a_lost_first_confirm_reads_registers_the_vault_once_then_reads_for_permissions() {
    let now = Instant::now();
    let recorded = revouch();
    for vault_reply in [
        Ok(PhoneKeysReply::Stored),
        Err(Failure::Refused(PhoneKeysRefusal::NotExposed)),
        Err(Failure::Unreachable),
    ] {
        let mut rules = linked(vm(), found());
        let prepared = rules.prepare_setup(VM).unwrap();
        assert_eq!(prepared.operation().kind, "approval_key.setup");
        let mut gate = Gate::settled(now);
        gate.authorize(prepared.operation(), Press::Direct, now)
            .unwrap();
        let (ticket, _) = confirm(rules.start_setup(prepared, &mut gate, now).unwrap());
        let status = read(rules.confirm_finished(
            &ticket,
            Err(Failure::Refused(ConfirmRefusal::OutcomeUnknown)),
            now,
        ));
        assert_eq!(status.link(), Some(LINK));
        let (vault_ticket, plan) =
            vault(rules.status_finished(&status, decoded(&recorded["status_before"])));
        assert_vault_params(&plan, VM, &approval(), DEPOSIT);
        let stored = vault_reply.is_ok();
        let check = read(rules.vault_finished(&vault_ticket, vault_reply));
        // The trailing read is no card's check, and the cards are settled.
        assert!(rules.busy(VM).is_none());
        assert_eq!(rules.permission(VM), Some(Permission::Reading));
        let presence = rules.presence_binding(VM).unwrap();
        let vault_binding = rules
            .vault_binding(VM)
            .map(|binding| binding.deposit_fingerprint);
        assert_eq!(vault_binding.is_some(), stored);
        // Its failure clears no binding, and nothing more is sent.
        assert!(
            rules
                .status_finished(&check, Err(Failure::Unreachable))
                .is_none()
        );
        assert_eq!(rules.presence_binding(VM), Some(presence));
        assert_eq!(
            rules
                .vault_binding(VM)
                .map(|binding| binding.deposit_fingerprint),
            vault_binding
        );
        assert_eq!(rules.permission(VM), Some(Permission::CheckFailed));
        assert!(rules.prepare_turn_off(VM).is_some());
        assert_eq!(
            rules.prepare_turn_off(VM).unwrap().operation().kind,
            "approval_key.turn_off"
        );
    }
}

/// When the vault holds the keys already, because only Connected Devices
/// there lost this desktop's key, a recovery read that already counts in full
/// for permissions is the last read; one from another device identity is
/// followed by one more.
#[test]
fn a_vault_that_holds_the_keys_is_written_no_more_after_a_matched_read() {
    let now = Instant::now();
    let registered = revouch()["status_before"].clone();
    let press = |rules: &mut Rules| {
        let prepared = rules.prepare_setup(VM).unwrap();
        let mut gate = Gate::settled(now);
        gate.authorize(prepared.operation(), Press::Direct, now)
            .unwrap();
        rules.start_setup(prepared, &mut gate, now).unwrap()
    };
    let lost = || Err(Failure::Refused(ConfirmRefusal::OutcomeUnknown));
    for (device_key, follows) in [(vm().device_key, false), ([6; 32], true)] {
        let earlier = Pairing {
            device_key: [7; 32],
            ..vm()
        };
        let mut rules = linked(earlier, found());
        let (ticket, _) = confirm(press(&mut rules));
        let status = read(rules.confirm_finished(&ticket, lost(), now));
        let (ticket, _) = vault(rules.status_finished(&status, decoded(&registered)));
        let check = read(rules.vault_finished(&ticket, Ok(PhoneKeysReply::Stored)));
        assert!(
            rules
                .status_finished(&check, Err(Failure::Unreachable))
                .is_none()
        );

        // This desktop's account key changed, so the next press reads what
        // is held there first: nothing. The vault still has the keys.
        rules.pair(Pairing { device_key, ..vm() });
        let status = read(press(&mut rules));
        let nothing = none_for(&rules, VM);
        assert!(
            rules
                .status_finished(&status, observed(Ok(nothing)))
                .is_none()
        );
        assert_eq!(rules.vault(VM), Some(&Vault::Ready));

        let (ticket, _) = confirm(press(&mut rules));
        let status = read(rules.confirm_finished(&ticket, lost(), now));
        let next = rules.status_finished(&status, decoded(&registered));
        assert_eq!(rules.vault(VM), Some(&Vault::Ready));
        if follows {
            read(next);
            assert_eq!(rules.permission(VM), Some(Permission::Reading));
        } else {
            assert!(next.is_none());
            assert_eq!(rules.permission(VM), Some(Permission::Eligible));
        }
    }
}

#[test]
fn check_again_reads_once_with_no_key_or_earlier_answer_and_never_writes() {
    let now = Instant::now();
    let recorded = revouch();
    // A lost first confirm whose read failed, then Check again finding the
    // key registered: no vault write follows.
    let mut rules = linked(vm(), found());
    let prepared = rules.prepare_setup(VM).unwrap();
    let mut gate = Gate::settled(now);
    gate.authorize(prepared.operation(), Press::Direct, now)
        .unwrap();
    let (ticket, _) = confirm(rules.start_setup(prepared, &mut gate, now).unwrap());
    let status = read(rules.confirm_finished(
        &ticket,
        Err(Failure::Refused(ConfirmRefusal::OutcomeUnknown)),
        now,
    ));
    assert!(
        rules
            .status_finished(&status, Err(Failure::Unreachable))
            .is_none()
    );
    assert_eq!(rules.permission(VM), Some(Permission::SetupUnconfirmed));
    let check = read(rules.check_again(VM));
    assert!(rules.check_again(VM).is_none(), "one read at a time");
    assert!(rules.busy(VM).is_none());
    assert!(
        rules
            .status_finished(&check, decoded(&recorded["status_before"]))
            .is_none(),
        "Check again never writes to the vault"
    );
    assert_eq!(
        rules.connected_devices(VM),
        Some(ConnectedDevices::Registered)
    );
    assert_eq!(rules.vault(VM), Some(&Vault::None));
    assert_eq!(rules.permission(VM), Some(Permission::Eligible));

    // With no key made yet and nothing read before.
    let mut rules = linked(
        portable(),
        Keys {
            approval: Slot::Missing,
            deposit: Slot::Missing,
        },
    );
    let check = read(rules.check_again(PORTABLE));
    assert_eq!(check.link(), Some(LINK));
    assert!(
        rules
            .status_finished(&check, decoded(&consent("desktop_status_none")))
            .is_none()
    );
    assert_eq!(rules.permission(PORTABLE), Some(Permission::Off));

    // A constructed answer for another pairing settles the read with
    // nothing installed, and the next read is allowed.
    let mut other = consent("desktop_status_vouched");
    other["pairing_id"] = json!("0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:9");
    let check = read(rules.check_again(PORTABLE));
    assert!(rules.status_finished(&check, decoded(&other)).is_none());
    assert_eq!(rules.permission(PORTABLE), Some(Permission::CheckFailed));
    assert_eq!(
        rules.connected_devices(PORTABLE),
        Some(ConnectedDevices::NotRegistered)
    );
    read(rules.check_again(PORTABLE));
}

#[test]
fn a_status_naming_another_key_is_registered_elsewhere_and_writes_nothing() {
    let now = Instant::now();
    let mut other = revouch()["status_before"].clone();
    other["fingerprint"] = json!("ab".repeat(32));
    // After a lost first confirm: no vault write and no readiness.
    let mut rules = linked(vm(), found());
    let prepared = rules.prepare_setup(VM).unwrap();
    let mut gate = Gate::settled(now);
    gate.authorize(prepared.operation(), Press::Direct, now)
        .unwrap();
    let (ticket, _) = confirm(rules.start_setup(prepared, &mut gate, now).unwrap());
    let status = read(rules.confirm_finished(
        &ticket,
        Err(Failure::Refused(ConfirmRefusal::OutcomeUnknown)),
        now,
    ));
    assert!(rules.status_finished(&status, decoded(&other)).is_none());
    // And on a later Check again over a registration that stood.
    let mut checked = observed_over(vm(), found(), &revouch()["status_before"]);
    let check = read(checked.check_again(VM));
    assert!(checked.status_finished(&check, decoded(&other)).is_none());
    for rules in [rules, checked] {
        assert_eq!(
            rules.connected_devices(VM),
            Some(ConnectedDevices::RegisteredElsewhere("ab".repeat(32)))
        );
        assert_eq!(rules.permission(VM), Some(Permission::RegisteredElsewhere));
        assert!(rules.presence_binding(VM).is_none());
        assert!(rules.prepare_setup_again(VM).is_none());
        assert!(rules.others_may_hold_keys("", [VM]));
    }
}

/// A paired computer that names a key this computer no longer has is set up
/// as the first time: with a key made here, registered there. This
/// computer's own registration is another matter, with a press of its own.
#[test]
fn a_paired_registration_of_a_key_that_is_gone_is_set_up_with_a_new_one() {
    let now = Instant::now();
    let mut other = revouch()["status_before"].clone();
    other["fingerprint"] = json!("ab".repeat(32));
    let gone = Keys {
        approval: Slot::Missing,
        ..found()
    };
    let mut rules = linked(vm(), gone.clone());
    rules.observe_keys(gone);
    let check = read(rules.check_again(VM));
    assert!(rules.status_finished(&check, decoded(&other)).is_none());
    assert_eq!(rules.permission(VM), Some(Permission::RegisteredElsewhere));
    assert!(rules.no_approval_key());
    let prepared = rules.prepare_setup(VM).unwrap();
    let mut gate = Gate::settled(now);
    gate.authorize(prepared.operation(), Press::Direct, now)
        .unwrap();
    let ticket = key(
        rules.start_setup(prepared, &mut gate, now).unwrap(),
        KeyKind::Approval,
        KeyAction::MakeIfAbsent,
    );
    assert!(rules.begin_key(&ticket, [VM]));
    rules.observe_keys(found());
    let (ticket, plan) = confirm(rules.key_finished(&ticket, Ok(MadeKey::Approval(approval()))));
    assert_eq!(ticket.computer(), VM);
    let (op, params) = plan.for_test_connection(None).unwrap();
    assert_eq!(op, Op::CallosumApprovalKeyConfirm);
    assert_eq!(params["computer"], VM);
    assert_eq!(params["approval_key"], STANDARD.encode(approval().public()));
    assert!(rules.prepare_local_replace().is_none());
}

/// Constructed: a typed confirmation for the first set-up whose summary
/// can't be shown whole counts as a refused set-up.
#[test]
fn an_unshowable_summary_refuses_the_first_set_up_too() {
    let now = Instant::now();
    let mut rules = linked(vm(), found());
    let prepared = rules.prepare_setup(VM).unwrap();
    let mut gate = Gate::settled(now);
    gate.authorize(prepared.operation(), Press::Direct, now)
        .unwrap();
    let (ticket, _) = confirm(rules.start_setup(prepared, &mut gate, now).unwrap());
    let challenge = refused(
        "fed_operator_typed_confirmation_required",
        json!({"confirm": "00000000000000000000000000000000", "summary": "  "}),
    );
    assert!(
        rules
            .confirm_finished(&ticket, Err(challenge), now)
            .is_none()
    );
    assert!(rules.confirmation_summary(VM).is_none());
    assert_eq!(
        rules.connected_devices(VM),
        Some(ConnectedDevices::Failed(DeviceFailure::Confirm(
            Failure::Refused(ConfirmReason::ConfirmationRefused)
        )))
    );
}

/// Turn off stays live while Set up again's typed confirmation waits, and
/// ends it: that confirmation would vouch for the key being removed. A
/// removal whose answer is lost, and whose one read fails, leaves the row
/// saying the change may have applied, with Turn off no longer live.
#[test]
fn turn_off_ends_a_waiting_set_up_again_and_a_lost_one_stays_unconfirmed() {
    let now = Instant::now();
    let typed = revouch()["typed"].clone();
    let mut rules = observed_over(vm(), found(), &vm_lost());
    let prepared = rules.prepare_setup_again(VM).unwrap();
    let (ticket, _) = confirm(Some(press_again(&mut rules, prepared, now)));
    let challenge = confirmed(&typed["challenge"]["reply"]);
    assert!(rules.confirm_finished(&ticket, challenge, now).is_none());
    let confirm_press = rules.prepare_setup_again_confirm(VM).unwrap();
    let turn_off = rules.prepare_turn_off(VM).unwrap();
    assert_eq!(turn_off.operation().kind, "approval_key.turn_off");
    let mut gate = Gate::settled(now);
    gate.authorize(turn_off.operation(), Press::Direct, now)
        .unwrap();
    let Action::Remove(removal, plan) = rules.start_turn_off(turn_off, &mut gate, now).unwrap()
    else {
        panic!("Turn off sends one removal");
    };
    assert_eq!(
        plan.for_test_connection(Some(VM)).unwrap().0,
        Op::CallosumConsentKeyRemove
    );
    assert!(rules.setup_again_confirmation(VM).is_none());
    press_stale(&mut rules, confirm_press, now);
    rules.cancel(&removal);
    assert_eq!(rules.permission(VM), Some(Permission::TurnOffUnconfirmed));
    let check = read(rules.read_status(VM));
    assert!(
        rules
            .status_finished(&check, Err(Failure::Unreachable))
            .is_none()
    );
    assert_eq!(rules.permission(VM), Some(Permission::TurnOffUnconfirmed));
    assert!(rules.prepare_turn_off(VM).is_none());
    assert!(rules.others_may_hold_keys("", [VM]));
}
