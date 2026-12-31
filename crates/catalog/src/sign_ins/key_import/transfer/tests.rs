use super::*;
use crate::wire::recovery::transfer::{Failure, decode_start};

const UNREACHABLE: &str = "Studio can’t be reached right now. Try again in a moment.";
const CONNECTION: &str = "The connection to Studio has changed. Try again.";
const UPDATE: &str = "Update CortexKit on Studio first.";

// Each suffix is the refusal's line in claustrum's pinned wire contract.
macro_rules! refusals {
    ($($test:ident: $code:ident, $class:ident, $origin:expr => $face:expr;)+) => {$ (
        #[test]
        fn $test() {
            let refusal = Refusal {
                code: Code::$code,
                class: Class::$class,
                origin: $origin,
                prompt_shown: None,
                retry_at_ms: None,
                reason: None,
                retry_after_ms: None,
            };
            assert_eq!(refusal_face(&refusal, "Studio", false), $face);
        }
    )+};
}

fn line(s: &str) -> Face {
    Face::Choose(Some(s.into()))
}

refusals! {
    account_password_missing_13238: AccountPasswordMissing, Permanent, Some(Origin::Local) => line(key_words::COULDNT);
    approval_declined_13239: ApprovalDeclined, Permanent, Some(Origin::Local) => line(key_words::DECLINED);
    approval_unavailable_13240: ApprovalUnavailable, Transient, Some(Origin::Local) => line(key_words::UNAVAILABLE);
    invalid_params_13241: InvalidParams, Permanent, None => line(PERMANENT);
    not_found_13242: NotFound, Permanent, Some(Origin::Sender) => line(UPDATE);
    recovery_busy_13243: RecoveryBusy, Transient, Some(Origin::Local) => line("The recovery key is being changed right now. Try again in a moment.");
    recovery_change_unfinished_13244: RecoveryChangeUnfinished, Transient, Some(Origin::Local) => line(key_words::UNFINISHED_FIRST);
    recovery_key_changed_13245: RecoveryKeyChanged, Permanent, Some(Origin::Local) => line(KEY_CHANGED);
    recovery_key_exists_13246: RecoveryKeyExists, Permanent, Some(Origin::Local) => line(KEY_CHANGED);
    recovery_key_unreadable_13247: RecoveryKeyUnreadable, Permanent, Some(Origin::Local) => line(KEY_CHANGED);
    request_unknown_13248: RequestUnknown, Permanent, None => line(PERMANENT);
    store_error_local_13249: StoreError, Transient, Some(Origin::Local) => line(key_words::STORE_ERROR);
    store_error_sender_13249: StoreError, Transient, Some(Origin::Sender) => line(UNREACHABLE);
    transfer_approval_invalid_13250: TransferApprovalInvalid, Permanent, Some(Origin::Sender) => line(CONNECTION);
    transfer_approvals_unavailable_13251: TransferApprovalsUnavailable, Transient, Some(Origin::Sender) => line(UNREACHABLE);
    transfer_binding_changed_13252: TransferBindingChanged, Permanent, Some(Origin::Sender) => line(CONNECTION);
    transfer_capacity_13253: TransferCapacity, Transient, Some(Origin::Sender) => line(UNREACHABLE);
    transfer_clock_13254: TransferClock, Permanent, Some(Origin::Sender) => line("The clock on this computer or on Studio is wrong. Set it right, then try again.");
    transfer_computer_removed_13255: TransferComputerRemoved, Permanent, Some(Origin::Local) => line("This computer is no longer in your account.");
    transfer_expired_13256: TransferExpired, Permanent, Some(Origin::Sender) => Face::Again(EXPIRED);
    transfer_key_unavailable_13257: TransferKeyUnavailable, Permanent, Some(Origin::Sender) => line("Studio no longer keeps this key.");
    transfer_name_unusable_13258: TransferNameUnusable, Permanent, Some(Origin::Sender) => line("Give Studio another name under Computers first.");
    transfer_no_reader_13259: TransferNoReader, Permanent, Some(Origin::Sender) => line("Nobody can answer on Studio right now. Open Alfonso there, or pair a phone with it, then ask again.");
    recovery_no_approver: RecoveryNoApprover, Permanent, Some(Origin::Sender) => line("Nobody can answer on Studio right now. Open Alfonso there, or pair a phone with it, then ask again.");
    transfer_process_changed_13260: TransferProcessChanged, Permanent, Some(Origin::Sender) => line(CONNECTION);
    transfer_receiver_busy_13261: TransferReceiverBusy, Transient, Some(Origin::Sender) => line("Studio still has an earlier request from this computer. Try again later.");
    transfer_reply_invalid_13262: TransferReplyInvalid, Permanent, Some(Origin::Sender) => line(CONNECTION);
    transfer_request_conflict_13263: TransferRequestConflict, Permanent, Some(Origin::Sender) => line(CONNECTION);
    transfer_request_unknown_13264: TransferRequestUnknown, Transient, Some(Origin::Sender) => line(UNREACHABLE);
    transfer_sender_changed_13265: TransferSenderChanged, Permanent, Some(Origin::Sender) => line(CONNECTION);
    transfer_sender_unavailable_13266: TransferSenderUnavailable, Transient, Some(Origin::Sender) => line(UNREACHABLE);
    transfer_version_13267: TransferVersion, Permanent, Some(Origin::Sender) => line(UPDATE);
    vault_locked_13268: VaultLocked, Transient, None => line(crate::wire::BUSY_WRITE);
    vault_update_needed_13269: VaultUpdateNeeded, Permanent, Some(Origin::Sender) => line(UPDATE);
}

/// The computer's own check waits a while after one that ended without a yes.
/// Nobody was asked this time, so the usual "you didn't confirm" would be odd.
#[test]
fn a_check_that_waits_after_the_last_one_says_when_to_try_again() {
    let after = |retry: &str| {
        let reply = format!(
            r#"{{"result":{{"error":{{"code":"approval_declined","class":"permanent","origin":"local","prompt_shown":false,"reason":"backoff"{retry}}}}}}}"#
        );
        let Err(Failure::Refused(refusal)) = decode_start(Ok(reply.as_bytes())) else {
            panic!("{reply}");
        };
        refusal_face(&refusal, "Studio", false)
    };
    let said = "This computer asked you a moment ago, so it doesn’t ask again yet. Try again in";
    assert_eq!(
        after(r#","retry_after_ms":24000"#),
        line(&format!("{said} half a minute."))
    );
    for longer in [r#","retry_after_ms":180000"#, ""] {
        assert_eq!(after(longer), line(&format!("{said} a few minutes.")));
    }
}

#[test]
fn recovery_transfer_unknown_codes_follow_their_class_and_repeated_changes_point_to_computers() {
    let mut refusal = Refusal {
        code: Code::Unknown("future_code".into()),
        class: Class::Transient,
        origin: None,
        prompt_shown: None,
        retry_at_ms: None,
        reason: None,
        retry_after_ms: None,
    };
    assert_eq!(refusal_face(&refusal, "Studio", false), line(TEMPORARY));
    refusal.class = Class::Permanent;
    assert_eq!(refusal_face(&refusal, "Studio", false), line(PERMANENT));
    refusal.code = Code::TransferBindingChanged;
    assert_eq!(
        refusal_face(&refusal, "Studio", true),
        line("Look at Studio under Computers first.")
    );
}

fn recorded(name: &str) -> Status {
    use crate::wire::recovery::transfer::decode_status;
    use serde_json::Value;
    let rows: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../../../fixtures/recovery-transfer-v1/desktop-replies.json"
    ))
    .unwrap();
    let row = rows.iter().find(|row| row["case"] == name).unwrap();
    decode_status(Ok(&serde_json::to_vec(&row["reply"]).unwrap())).unwrap()
}

#[test]
fn recovery_transfer_waiting_and_end_rows_show_the_vaults_actual_state() {
    let during = |line: &'static str| Face::InProgress {
        line: line.into(),
        where_to_answer: None,
        deadline: None,
    };
    for (state, expected) in [
        ("requesting", during("Asking Studio…")),
        (
            "waiting",
            Face::InProgress {
                line: "Studio asks whether it may give you the key.".into(),
                where_to_answer: Some("Answer on Studio or on your phone.".into()),
                deadline: recorded("status-attempt-waiting")
                    .transfer
                    .map(|attempt| attempt.expires_at_ms),
            },
        ),
        ("approved", during(SAVING)),
        ("committing", during(SAVING)),
        ("imported", Face::Done),
        ("declined", Face::Again(DECLINED)),
        ("expired", Face::Again(EXPIRED)),
        ("cancelled", Face::Choose(None)),
        (
            "cancel-unconfirmed",
            line("Cancelled. Studio may still ask, but a yes there does nothing any more."),
        ),
        ("unfinished", Face::Unfinished),
        (
            "failed",
            line("Studio still has an earlier request from this computer. Try again later."),
        ),
    ] {
        let attempt = recorded(&format!("status-attempt-{state}"))
            .transfer
            .unwrap();
        assert_eq!(attempt_face(&attempt, false), expected, "{state}");
        assert_eq!(
            cancellable(&attempt),
            matches!(state, "requesting" | "waiting" | "approved"),
            "{state}"
        );
    }
    assert_eq!(
        restarted_face(&recorded("status-reopened-interrupted")),
        Some(Face::Again(INTERRUPTED))
    );
    assert_eq!(
        restarted_face(&recorded("status-reopened-unfinished")),
        Some(Face::Unfinished)
    );

    let mut attempt = recorded("status-attempt-waiting").transfer.unwrap();
    for (phone, local_desktop, expected) in [
        (true, false, "Answer on your phone."),
        (false, true, "Answer on Studio."),
    ] {
        attempt.answer_at = Some(AnswerAt {
            phone,
            local_desktop,
        });
        let Face::InProgress {
            where_to_answer, ..
        } = attempt_face(&attempt, false)
        else {
            panic!("not waiting")
        };
        assert_eq!(where_to_answer.as_deref(), Some(expected));
    }
}

#[test]
fn recovery_transfer_offers_must_match_the_target_and_same_names_have_different_labels() {
    let mut status = recorded("status-two-offers-same-key");
    status.known = false;
    status.offers[1].sender.name = "Studio".into();
    let mut target = Target {
        expect_id: status.offers[0].recovery_key_id.clone(),
        joining: true,
    };
    let choices = offers(Some(&status), &target);
    assert_eq!(offer_name(choices[0], &choices), "Studio (…f1130b7d)");
    assert_eq!(offer_name(choices[1], &choices), "Studio (…33333333)");
    target.expect_id = "other".into();
    assert!(offers(Some(&status), &target).is_empty());
    target
        .expect_id
        .clone_from(&status.offers[0].recovery_key_id);
    status.conflict = true;
    assert!(offers(Some(&status), &target).is_empty());
}
