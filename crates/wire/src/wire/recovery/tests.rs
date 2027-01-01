use super::*;
use serde_json::Value;
use sha2::{Digest, Sha256};

macro_rules! create {
    ($name:literal) => {
        (
            $name,
            include_str!(concat!(
                "../../../../../fixtures/recovery-create-desktop-v1/",
                $name
            )),
        )
    };
}

macro_rules! status {
    ($name:literal) => {
        (
            $name,
            include_str!(concat!(
                "../../../../../fixtures/recovery-status-desktop-v1/",
                $name
            )),
        )
    };
}

type Sample = (&'static str, &'static str);

const CREATE_SUMS: &str =
    include_str!("../../../../../fixtures/recovery-create-desktop-v1/SHA256SUMS");
const STATUS_SUMS: &str =
    include_str!("../../../../../fixtures/recovery-status-desktop-v1/SHA256SUMS");

const CREATE: &[Sample] = &[
    create!("confirm.invalid_params.json"),
    create!("confirm.not_found.json"),
    create!("confirm.operator_carrier_required.json"),
    create!("confirm.recovery_change_unfinished.json"),
    create!("confirm.recovery_key_changed.json"),
    create!("confirm.recovery_key_mismatch.json"),
    create!("confirm.recovery_key_unreadable.json"),
    create!("confirm.request.json"),
    create!("confirm.request_unknown.json"),
    create!("confirm.store_error.json"),
    create!("confirm.success.json"),
    create!("prepare.approval_declined.json"),
    create!("prepare.approval_unavailable.json"),
    create!("prepare.invalid_params.json"),
    create!("prepare.no_recovery_key.json"),
    create!("prepare.not_found.json"),
    create!("prepare.operator_carrier_required.json"),
    create!("prepare.recovery_change_unfinished.json"),
    create!("prepare.recovery_key_changed.json"),
    create!("prepare.recovery_key_exists.json"),
    create!("prepare.recovery_key_unreadable.json"),
    create!("prepare.request.json"),
    create!("prepare.store_error.json"),
    create!("prepare.success.json"),
    create!("words-to-id.json"),
];

const STATUS: &[Sample] = &[
    status!("discard.approval_declined.json"),
    status!("discard.approval_unavailable.json"),
    status!("discard.invalid_params.json"),
    status!("discard.no_recovery_change.json"),
    status!("discard.not_found.json"),
    status!("discard.operator_carrier_required.json"),
    status!("discard.recovery_change_unfinished.json"),
    status!("discard.request.json"),
    status!("discard.store_error.json"),
    status!("discard.success.json"),
    status!("status.fleet-conflict.json"),
    status!("status.invalid_params.json"),
    status!("status.kept-agreeing.json"),
    status!("status.kept.json"),
    status!("status.no-key.json"),
    status!("status.not_found.json"),
    status!("status.operator_carrier_required.json"),
    status!("status.passkey-file-made.json"),
    status!("status.passkey-file-older-key.json"),
    status!("status.pending.json"),
    status!("status.request.json"),
    status!("status.store_error.json"),
    status!("status.this-computer-differs.json"),
    status!("status.unreadable.json"),
    status!("unreadable-replace.confirm.json"),
    status!("unreadable-replace.prepare.json"),
    status!("unreadable-replace.prompt.json"),
    status!("unreadable-replace.recovery_key_changed.json"),
];

fn sample(set: &[Sample], name: &str) -> &'static str {
    set.iter()
        .find(|(file, _)| *file == name)
        .unwrap_or_else(|| panic!("no sample {name}"))
        .1
}

/// The public test words the creation set pairs with their key id. They
/// are no real vault's key.
fn public_words() -> String {
    let pair: Value = serde_json::from_str(sample(CREATE, "words-to-id.json")).unwrap();
    pair["words"].as_str().unwrap().to_owned()
}

/// A prepare answer with the sample's `<recovery-words>` placeholder put
/// back as the public test words: edited in memory, never on disk.
fn prepare_with_words(sample: &str) -> Vec<u8> {
    assert!(sample.contains("<recovery-words>"));
    sample
        .replace("<recovery-words>", &public_words())
        .into_bytes()
}

/// The route error the daemon answers for an unstamped route, as the
/// client hands it over.
fn route_error(sample: &str) -> CallError {
    CallError::Module(serde_json::from_str(sample).unwrap())
}

fn check_sums(sums: &str, set: &[Sample]) {
    let listed: Vec<&str> = sums
        .lines()
        .map(|line| line.split_once("  ").expect("a sum and a name").1)
        .collect();
    let pinned: Vec<&str> = set.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        listed, pinned,
        "every listed sample is pinned and decoded here"
    );
    for (name, bytes) in set {
        let sum = sums
            .lines()
            .find_map(|line| line.split_once("  ").filter(|(_, file)| file == name))
            .map(|(sum, _)| sum);
        assert_eq!(
            Some(hex::encode(Sha256::digest(bytes)).as_str()),
            sum,
            "checksum of {name}"
        );
    }
}

#[test]
fn pinned_recovery_samples_match_their_sha256sums() {
    check_sums(CREATE_SUMS, CREATE);
    check_sums(STATUS_SUMS, STATUS);
}

const LOCK_SAMPLES: Sample = (
    "samples.json",
    include_str!("../../../../../fixtures/recovery-lock-v1/samples.json"),
);

#[test]
fn recovery_lock_decodes_recorded_status_and_uses_the_same_route_as_key_confirmation() {
    check_sums(
        include_str!("../../../../../fixtures/recovery-lock-v1/SHA256SUMS"),
        &[LOCK_SAMPLES],
    );
    let samples: Value = serde_json::from_str(LOCK_SAMPLES.1).unwrap();
    let sync = |finding: &str| {
        &samples["recovery.lock_sync"]
            .as_array()
            .unwrap()
            .iter()
            .find(|sample| sample["response"]["result"]["state"] == finding)
            .unwrap()["status"]
    };
    let decode = |fields: &Value| {
        let mut reply: Value = serde_json::from_str(sample(STATUS, "status.no-key.json")).unwrap();
        reply["result"]
            .as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        decode_status(Ok(&serde_json::to_vec(&reply).unwrap())).unwrap()
    };
    let question = decode(sync("needs_person"));
    assert_eq!(question.recovery_lock, Some(LockFinding::NeedsPerson));
    let waiting = question.recovery_lock_waiting.unwrap();
    let confirm = &samples["admin.recovery_lock_confirm"];
    let signed = &confirm["op_body"];
    let (target, identity, body) = lock_confirm_request(&waiting);
    let (create_target, create_identity, _) = confirm_request("request", "key");
    assert_eq!((target, identity), (create_target, create_identity));
    assert_eq!(
        Op::VaultRecoveryLockConfirm.reach(),
        Op::VaultRecoveryConfirm.reach()
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        json!({
            "method": "recovery.lock_confirm",
            "params": {"recovery_key_id": signed["recovery_key_id"], "entry_sha256": signed["entry_sha256"]}
        })
    );
    assert_eq!(
        decode_lock_confirm(Ok(&serde_json::to_vec(&confirm["response"]).unwrap())).unwrap(),
        waiting.recovery_key_id
    );
    let settled = decode(&confirm["status"]);
    assert!(settled.opened_by(&waiting.recovery_key_id));
    assert_eq!(
        (settled.recovery_lock, settled.recovery_lock_waiting),
        (None, None)
    );
    let wrong = decode(sync("wrong_entry"));
    assert_eq!(
        (wrong.recovery_lock, wrong.recovery_lock_waiting),
        (Some(LockFinding::WrongEntry), None)
    );
    assert_eq!(
        decode(&json!({"recovery_lock": "a_future_finding"})).recovery_lock,
        None
    );
    let incomplete = decode(
        &json!({"recovery_lock": "needs_person", "recovery_lock_waiting": {"recovery_key_id": waiting.recovery_key_id}}),
    );
    assert_eq!(
        (incomplete.recovery_lock, incomplete.recovery_lock_waiting),
        (Some(LockFinding::NeedsPerson), None)
    );
}

#[test]
fn recovery_lock_preserves_operation_and_route_refusals() {
    for (code, transient) in [
        ("not_found", false),
        ("invalid_params", false),
        ("recovery_change_unfinished", true),
        ("account_unknown", true),
        ("lock_entry_changed", false),
        ("approval_declined", false),
        ("approval_unavailable", true),
        ("store_error", true),
    ] {
        let class = if transient { "transient" } else { "permanent" };
        let reply = json!({"result": {"error": {"code": code, "class": class}}});
        assert_eq!(
            decode_lock_confirm(Ok(&serde_json::to_vec(&reply).unwrap())),
            Err(Failure::Refused {
                code: code.into(),
                transient,
                reason: None,
                retry_after_ms: None,
            })
        );
    }
    let route = route_error(sample(CREATE, "confirm.operator_carrier_required.json"));
    assert_eq!(
        decode_lock_confirm(Err(&route)),
        Err(Failure::Route("operator_carrier_required".into()))
    );
    let lost = CallError::OutcomeUnknown("lost reply".into());
    assert_eq!(decode_lock_confirm(Err(&lost)), Err(Failure::Lost));
}

#[test]
fn the_requests_are_the_samples_bytes() {
    let body = |(_, _, body): Request| String::from_utf8(body).unwrap();
    assert_eq!(
        body(status_request()),
        sample(STATUS, "status.request.json")
    );
    assert_eq!(
        body(prepare_request(false)),
        sample(CREATE, "prepare.request.json")
    );
    assert_eq!(
        body(discard_request()),
        sample(STATUS, "discard.request.json")
    );
    let prepared = decode_prepare(Ok(prepare_with_words(sample(
        CREATE,
        "prepare.success.json",
    ))))
    .unwrap();
    assert_eq!(
        body(confirm_request(
            &prepared.request_id,
            &prepared.recovery_key_id
        )),
        sample(CREATE, "confirm.request.json")
    );
    let replace: Value = serde_json::from_slice(&prepare_request(true).2).unwrap();
    assert_eq!(replace["params"], serde_json::json!({ "replace": true }));
    for (op, request) in [
        (Op::VaultRecoveryStatus, status_request()),
        (Op::VaultRecoveryPrepare, prepare_request(true)),
        (
            Op::VaultRecoveryConfirm,
            confirm_request(&prepared.request_id, &prepared.recovery_key_id),
        ),
        (Op::VaultRecoveryDiscard, discard_request()),
    ] {
        assert_eq!(op.module(), VAULT);
        assert_eq!(super::super::target_module(&request.0), VAULT, "{op:?}");
    }
}

#[test]
fn every_status_sample_decodes_to_what_it_records() {
    let decode = |name| decode_status(Ok(sample(STATUS, name).as_bytes()));
    let none = decode("status.no-key.json").unwrap();
    assert_eq!(
        none,
        Status {
            recovery_key_id: None,
            kept_at_ms: None,
            recovery_change_pending: false,
            recovery_key_unreadable: false,
            fleet_recovery_key_conflict: false,
            fleet_recovery_key_id: None,
            vault_opened_at_ms: 1_800_000_000_000,
            passkey_file_made_at_ms: FileMade::None,
            passkey_file_older_key: false,
            password_file_made_at_ms: FileMade::None,
            recovery_opens_with: None,
            recovery_lock: None,
            recovery_lock_waiting: None,
        }
    );
    let kept = decode("status.kept.json").unwrap();
    assert_eq!(kept.passkey_file_made_at_ms, FileMade::None);
    assert!(!kept.passkey_file_older_key);
    assert_eq!(
        kept.recovery_key_id.as_deref(),
        Some("34113bfccacd07804a40390223604c55")
    );
    assert_eq!(kept.kept_at_ms, Some(1_800_000_000_001));
    assert_eq!(
        kept.fleet_recovery_key_id.as_deref(),
        Some("00000000000000000000000000000002")
    );
    let agreeing = decode("status.kept-agreeing.json").unwrap();
    assert_eq!(agreeing.recovery_key_id, kept.recovery_key_id);
    assert_eq!(agreeing.fleet_recovery_key_id, kept.recovery_key_id);
    assert!(!agreeing.fleet_recovery_key_conflict);
    assert_eq!(
        decode("status.this-computer-differs.json").unwrap(),
        kept,
        "the differing case records the same bytes as status.kept.json"
    );
    assert!(
        decode("status.pending.json")
            .unwrap()
            .recovery_change_pending
    );
    assert!(
        decode("status.unreadable.json")
            .unwrap()
            .recovery_key_unreadable
    );
    let conflict = decode("status.fleet-conflict.json").unwrap();
    assert!(conflict.fleet_recovery_key_conflict);
    assert_eq!(conflict.fleet_recovery_key_id, None);
    let discarded = decode_discard(Ok(sample(STATUS, "discard.success.json").as_bytes())).unwrap();
    assert!(!discarded.recovery_change_pending);
    assert_eq!(discarded.kept_at_ms, Some(1_800_000_000_001));
}

#[test]
fn a_status_with_a_field_left_out_is_unreadable_not_absent() {
    let mut body: Value = serde_json::from_str(sample(STATUS, "status.kept.json")).unwrap();
    body["result"]
        .as_object_mut()
        .unwrap()
        .remove("recovery_key_id");
    let bytes = serde_json::to_vec(&body).unwrap();
    assert_eq!(decode_status(Ok(&bytes)), Err(Failure::Unreadable));
}

/// The vault's two passkey file members ride on every status-shaped reply:
/// a vault from before passkey files leaves them out, which says nothing
/// either way.
#[test]
fn the_passkey_file_members_tell_an_older_vault_from_none_yet() {
    let with = |made: Option<Value>, older: Option<Value>| {
        let mut body: Value = serde_json::from_str(sample(STATUS, "status.kept.json")).unwrap();
        let result = body["result"].as_object_mut().unwrap();
        match made {
            Some(made) => {
                result.insert("passkey_file_made_at_ms".into(), made);
            }
            None => {
                result.remove("passkey_file_made_at_ms");
            }
        }
        match older {
            Some(older) => {
                result.insert("passkey_file_older_key".into(), older);
            }
            None => {
                result.remove("passkey_file_older_key");
            }
        }
        decode_status(Ok(&serde_json::to_vec(&body).unwrap()))
    };
    let made_sample = decode_status(Ok(
        sample(STATUS, "status.passkey-file-made.json").as_bytes()
    ))
    .unwrap();
    assert_eq!(
        made_sample.passkey_file_made_at_ms,
        FileMade::At(1_800_000_000_002)
    );
    assert!(!made_sample.passkey_file_older_key);
    assert_eq!(
        made_sample.recovery_key_id.as_deref(),
        Some("34113bfccacd07804a40390223604c55")
    );
    let older_key_sample = decode_status(Ok(
        sample(STATUS, "status.passkey-file-older-key.json").as_bytes()
    ))
    .unwrap();
    assert_eq!(older_key_sample.passkey_file_made_at_ms, FileMade::None);
    assert!(older_key_sample.passkey_file_older_key);
    let older_vault = with(None, None).unwrap();
    assert_eq!(older_vault.passkey_file_made_at_ms, FileMade::Unsaid);
    assert!(!older_vault.passkey_file_older_key);
    assert_eq!(
        with(Some(Value::Null), Some(false.into()))
            .unwrap()
            .passkey_file_made_at_ms,
        FileMade::None
    );
    let made = with(Some(1_800_000_000_002_i64.into()), Some(false.into())).unwrap();
    assert_eq!(
        made.passkey_file_made_at_ms,
        FileMade::At(1_800_000_000_002)
    );
    assert!(
        with(Some(Value::Null), Some(true.into()))
            .unwrap()
            .passkey_file_older_key
    );
    for (made, older) in [
        (Some("yesterday".into()), None),
        (None, Some(Value::Null)),
        (None, Some("true".into())),
    ] {
        assert_eq!(
            with(made.clone(), older.clone()),
            Err(Failure::Unreadable),
            "{made:?} {older:?}"
        );
    }
}

fn refused(code: &str, transient: bool, reason: Option<&str>) -> Failure {
    Failure::Refused {
        code: code.into(),
        transient,
        reason: reason.map(str::to_owned),
        retry_after_ms: None,
    }
}

#[test]
fn every_refusal_sample_decodes_to_its_code() {
    let route = |set, name| {
        let error = route_error(sample(set, name));
        (Failure::from_call(&error), error)
    };
    for (name, failure) in [
        (
            "status.invalid_params.json",
            refused("invalid_params", false, None),
        ),
        ("status.not_found.json", refused("not_found", false, None)),
        (
            "status.store_error.json",
            refused("store_error", true, None),
        ),
    ] {
        assert_eq!(
            decode_status(Ok(sample(STATUS, name).as_bytes())),
            Err(failure),
            "{name}"
        );
    }
    let (failure, error) = route(STATUS, "status.operator_carrier_required.json");
    assert_eq!(failure, Failure::Route("operator_carrier_required".into()));
    assert_eq!(decode_status(Err(&error)), Err(failure));

    for (name, failure) in [
        (
            "discard.approval_declined.json",
            refused("approval_declined", false, Some("person")),
        ),
        (
            "discard.approval_unavailable.json",
            refused("approval_unavailable", true, Some("no_presence")),
        ),
        (
            "discard.invalid_params.json",
            refused("invalid_params", false, None),
        ),
        (
            "discard.no_recovery_change.json",
            refused("no_recovery_change", false, None),
        ),
        ("discard.not_found.json", refused("not_found", false, None)),
        (
            "discard.recovery_change_unfinished.json",
            refused("recovery_change_unfinished", true, None),
        ),
        (
            "discard.store_error.json",
            refused("store_error", true, None),
        ),
    ] {
        assert_eq!(
            decode_discard(Ok(sample(STATUS, name).as_bytes())),
            Err(failure),
            "{name}"
        );
    }
    let (failure, error) = route(STATUS, "discard.operator_carrier_required.json");
    assert_eq!(decode_discard(Err(&error)), Err(failure));

    for (name, failure) in [
        (
            "prepare.approval_declined.json",
            refused("approval_declined", false, Some("person")),
        ),
        (
            "prepare.approval_unavailable.json",
            refused("approval_unavailable", true, Some("no_presence")),
        ),
        (
            "prepare.invalid_params.json",
            refused("invalid_params", false, None),
        ),
        (
            "prepare.no_recovery_key.json",
            refused("no_recovery_key", false, None),
        ),
        ("prepare.not_found.json", refused("not_found", false, None)),
        (
            "prepare.recovery_change_unfinished.json",
            refused("recovery_change_unfinished", true, None),
        ),
        (
            "prepare.recovery_key_changed.json",
            refused("recovery_key_changed", false, None),
        ),
        (
            "prepare.recovery_key_exists.json",
            refused("recovery_key_exists", false, None),
        ),
        (
            "prepare.recovery_key_unreadable.json",
            refused("recovery_key_unreadable", false, None),
        ),
        (
            "prepare.store_error.json",
            refused("store_error", true, None),
        ),
    ] {
        let reply = Ok(sample(CREATE, name).as_bytes().to_vec());
        assert_eq!(decode_prepare(reply).unwrap_err(), failure, "{name}");
    }
    let (failure, error) = route(CREATE, "prepare.operator_carrier_required.json");
    assert_eq!(decode_prepare(Err(error)).unwrap_err(), failure);

    for (name, failure) in [
        (
            "confirm.invalid_params.json",
            refused("invalid_params", false, None),
        ),
        ("confirm.not_found.json", refused("not_found", false, None)),
        (
            "confirm.recovery_change_unfinished.json",
            refused("recovery_change_unfinished", true, None),
        ),
        (
            "confirm.recovery_key_changed.json",
            refused("recovery_key_changed", false, None),
        ),
        (
            "confirm.recovery_key_mismatch.json",
            refused("recovery_key_mismatch", false, None),
        ),
        (
            "confirm.recovery_key_unreadable.json",
            refused("recovery_key_unreadable", false, None),
        ),
        (
            "confirm.request_unknown.json",
            refused("request_unknown", false, None),
        ),
        (
            "confirm.store_error.json",
            refused("store_error", true, None),
        ),
    ] {
        assert_eq!(
            decode_confirm(Ok(sample(CREATE, name).as_bytes())),
            Err(failure),
            "{name}"
        );
    }
    let (failure, error) = route(CREATE, "confirm.operator_carrier_required.json");
    assert_eq!(decode_confirm(Err(&error)), Err(failure));
    assert_eq!(
        decode_confirm(Ok(sample(
            STATUS,
            "unreadable-replace.recovery_key_changed.json"
        )
        .as_bytes())),
        Err(refused("recovery_key_changed", false, None))
    );
}

#[test]
fn a_prepared_key_decodes_with_its_words_and_deadline() {
    for (set, name) in [
        (CREATE, "prepare.success.json"),
        (STATUS, "unreadable-replace.prepare.json"),
    ] {
        let prepared = decode_prepare(Ok(prepare_with_words(sample(set, name)))).unwrap();
        assert_eq!(prepared.request_id, "00000000000000000000000000000001");
        assert_eq!(prepared.recovery_key_id, "00000000000000000000000000000002");
        assert_eq!(prepared.expires_at_ms, 1_800_000_600_000);
        let words: Vec<&str> = prepared.words.each().collect();
        assert_eq!(words.len(), WORD_COUNT, "{name}");
        assert_eq!(words.join(" "), public_words());
    }
    for (set, name) in [
        (CREATE, "confirm.success.json"),
        (STATUS, "unreadable-replace.confirm.json"),
    ] {
        assert_eq!(
            decode_confirm(Ok(sample(set, name).as_bytes())).as_deref(),
            Ok("00000000000000000000000000000002"),
            "{name}"
        );
    }
}

#[test]
fn the_samples_placeholder_is_no_key_to_show() {
    // The pinned bytes carry `<recovery-words>`, one marker and not 24
    // words: shown, it would be written down as a key that opens nothing.
    assert_eq!(
        decode_prepare(Ok(sample(CREATE, "prepare.success.json")
            .as_bytes()
            .to_vec()))
        .unwrap_err(),
        Failure::Unreadable
    );
    let short = public_words().rsplit_once(' ').unwrap().0.to_owned();
    assert!(Words::new(Zeroizing::new(short)).is_none());
}

#[test]
fn recovery_secrets_never_show_in_debug_formatting() {
    let prepared = decode_prepare(Ok(prepare_with_words(sample(
        CREATE,
        "prepare.success.json",
    ))))
    .unwrap();
    let shown = format!("{prepared:?} {:?}", prepared.words);
    // Word by word: a field's name may hold one of the words inside it,
    // as `expires_at_ms` holds "expire".
    let tokens: Vec<&str> = shown
        .split(|c: char| !c.is_alphabetic())
        .filter(|token| !token.is_empty())
        .collect();
    for word in public_words().split(' ') {
        assert!(!tokens.contains(&word), "{word} in {shown}");
    }
    assert!(shown.contains("redacted"));
    let (shown, password, file) = password::tests::redaction_inputs();
    assert!(!shown.contains(&password));
    assert!(!shown.contains(&file));
}

#[test]
fn the_vaults_computer_check_names_what_it_replaces() {
    // The check the vault asks this computer for is the vault's own words;
    // the app never repeats them, but the sample shows the check exists.
    let prompt: Value =
        serde_json::from_str(sample(STATUS, "unreadable-replace.prompt.json")).unwrap();
    assert_eq!(prompt["op"], "operator.confirm");
    assert!(prompt["summary"].as_str().is_some_and(|s| !s.is_empty()));
}

#[test]
fn a_lost_answer_is_told_from_one_that_never_left() {
    let lost = CallError::OutcomeUnknown("the answer was lost".into());
    assert_eq!(Failure::from_call(&lost), Failure::Lost);
    assert_eq!(decode_confirm(Err(&lost)), Err(Failure::Lost));
    let unsent = CallError::from(subc_protocol::FrameBuildError::BodyExceedsMax {
        body_len: 2,
        max: 1,
    });
    assert_eq!(Failure::from_call(&unsent), Failure::NotSent);
}
