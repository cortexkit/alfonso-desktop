//! Tests of `crate::wire` that need a page: its words, rows or controls.

use crate::panes::computers::add_phone;
use crate::wire::BUSY_WRITE;
use crate::wire::phone_code::{Purpose, Refusal};
use crate::wire::*;
use serde_json::json;
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

const CODE: &str = "zz_unknown_code";

const MESSAGE: &str = "SENTINEL module text";

const REFUSED: &str = "This computer refused it.";

const NO_CODE: &str = "This computer can\u{2019}t make a code just now. Check that it\u{2019}s on a \
                       network and signed in to your account, then try again.";

const NOT_CHECKED: &str =
    "This computer couldn\u{2019}t check it just now. Nothing was added yet. Try again.";

const ANSWER: &str = "This computer refused the answer.";

fn refusal(class: &str) -> ErrorBody {
    let mut error = ErrorBody::new(CODE, MESSAGE);
    error.detail = Some(json!({ "class": class }));
    error
}

fn only_error<T, E>(result: Result<T, E>) -> E {
    match result {
        Err(error) => error,
        Ok(_) => panic!("a refusal was taken as success"),
    }
}

fn toggle_refusal(action: flows::Toggle, error: ErrorBody) -> String {
    match action.outcome(Err(CallError::Module(error))) {
        flows::ToggleReply::Refused(reason) => reason,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn event_reason(error: rooms::EventFailure) -> String {
    match error {
        rooms::EventFailure::Refused(reason) => reason,
        // A post or agreement Prefrontal couldn't take for now waits to go
        // again; its words are still the app's.
        rooms::EventFailure::TryLater(wait) => wait.reason,
        other => panic!("expected a definite refusal, got {other:?}"),
    }
}

fn room_reason(error: rooms::NotDone) -> String {
    match error {
        rooms::NotDone::Refused(reason) => reason,
        other => panic!("expected a definite refusal, got {other:?}"),
    }
}

type DecodeRefusal = fn(Op, ErrorBody) -> String;

fn assert_words(site: &str, class: &str, words: &str, expected: &str) {
    let lower = words.to_lowercase();
    for raw in [
        "sentinel",
        CODE,
        "(",
        ")",
        "prefrontal",
        "occipital",
        "cingulate",
        "callosum",
        "basal",
        "insula",
    ] {
        assert!(
            !lower.contains(raw),
            "{site} ({class}) exposed {raw:?}: {words:?}"
        );
    }
    assert_eq!(words, expected, "{site} ({class})");
}

// When adding a write in wire, add the outcome that supplies its visible words
// here. Operations that share an outcome still get a row with their own method.
#[test]
fn every_write_refusal_uses_words_chosen_by_the_app() {
    use Op::*;
    let chat: DecodeRefusal = |_, b| match outbox::outcome(Err(CallError::Module(b))) {
        outbox::SendState::HostRefused(Some(reason)) => reason,
        other => panic!("unexpected chat state: {other:?}"),
    };
    let promote: DecodeRefusal =
        |_, b| only_error(outbox::promote_outcome(Err(CallError::Module(b)))).reason;
    let upload: DecodeRefusal =
        |op, b| upload::described(op, "photo.png", &CallError::Module(b)).reason;
    let post: DecodeRefusal = |op, b| {
        event_reason(only_error(rooms::post_outcome(
            op,
            Err(CallError::Module(b)),
        )))
    };
    let mutate: DecodeRefusal = |op, b| {
        room_reason(only_error(rooms::mutation_outcome(
            op,
            &serde_json::json!({}),
            Err(CallError::Module(b)),
        )))
    };
    let create: DecodeRefusal =
        |_, b| match only_error(rooms::creation_outcome(Err(CallError::Module(b)))) {
            rooms::NotCreated::Action(failure) => room_reason(failure),
            other => panic!("expected a definite refusal, got {other:?}"),
        };
    let ask: DecodeRefusal =
        |op, b| only_error(asks::send_outcome(op, Err(CallError::Module(b)))).reason;
    let pair: DecodeRefusal = |op, b| pairing::refusal_for(&CallError::Module(b), Some(op));
    let remote: DecodeRefusal = |op, b| {
        crate::panes::computers::remote::refusal_words(
            &remote_pairing::write_failure(op, &CallError::Module(b)),
            false,
        )
    };
    let round: DecodeRefusal = |op, b| match reviews::round_refusal(op, &CallError::Module(b)) {
        reviews::NotSent::Refused(reason)
        | reviews::NotSent::NotNow(reason)
        | reviews::NotSent::Moved(reason)
        | reviews::NotSent::NoReview(reason) => reason,
        _ => panic!("notes could not have reached the computer"),
    };
    let notice: DecodeRefusal = |op, b| user_notices::action_refusal(op, &b);
    let plugin: DecodeRefusal = |op, b| {
        crate::panes::persona_config::plugins::refusal_words(
            &only_error(plugin_access::switch_reply(op, Err(CallError::Module(b)))),
            "Notion",
            op == PluginAccessGrant,
        )
    };
    let ability: DecodeRefusal = |op, b| {
        crate::panes::persona_config::abilities::refusal_words(
            &only_error(ability_access::switch_reply(op, Err(CallError::Module(b)))),
            "Calendar",
            None,
            if op == AbilityAccessGrant {
                crate::panes::persona_config::abilities::Asked::TurnOn
            } else {
                crate::panes::persona_config::abilities::Asked::TurnOff
            },
            None,
        )
    };
    let cases: &[(Op, &str, &str, DecodeRefusal)] = &[
        (
            OccipitalSendMessage,
            outbox::UNKNOWN_REFUSAL,
            outbox::UNKNOWN_REFUSAL,
            chat,
        ),
        (
            OccipitalPromoteSend,
            "this computer refused",
            "this computer refused",
            promote,
        ),
        (
            OccipitalUploadChunk,
            "this computer refused the file photo.png",
            "this computer refused the file photo.png",
            upload,
        ),
        (
            CoreAttachmentBegin,
            "this computer refused the file photo.png",
            "this computer refused the file photo.png",
            upload,
        ),
        (
            CoreRoomPost,
            "this computer refused the post",
            BUSY_WRITE,
            post,
        ),
        (CoreRoomSignal, REFUSED, BUSY_WRITE, post),
        (CoreRoomMarkRead, REFUSED, BUSY_WRITE, |_, b| {
            only_error(rooms::mark_outcome(Err(CallError::Module(b))))
        }),
        (CoreRoomRepair, REFUSED, BUSY_WRITE, |_, b| {
            only_error(rooms::repair_outcome(Err(CallError::Module(b))))
        }),
        (CoreRoomDismissRejected, REFUSED, BUSY_WRITE, |_, b| {
            only_error(rooms::dismissal_outcome(Err(CallError::Module(b))))
        }),
        (CoreRoomCreate, REFUSED, BUSY_WRITE, create),
        (CoreRoomJoin, REFUSED, BUSY_WRITE, mutate),
        (CoreRoomLeave, REFUSED, BUSY_WRITE, mutate),
        (CoreRoomAdjourn, REFUSED, BUSY_WRITE, mutate),
        (CoreRoomInvite, REFUSED, BUSY_WRITE, mutate),
        (CoreRoomRemove, REFUSED, BUSY_WRITE, mutate),
        (CoreAskAnswer, ANSWER, BUSY_WRITE, ask),
        (CoreAskClarify, ANSWER, BUSY_WRITE, ask),
        (CoreAskDismiss, ANSWER, BUSY_WRITE, ask),
        (CoreAskDismissChecked, ANSWER, BUSY_WRITE, ask),
        (CoreAskKeepForLater, REFUSED, BUSY_WRITE, |_, b| {
            only_error(ask_keep::outcome(
                &ask_keep::Keep::Stop,
                Err(CallError::Module(b)),
            ))
            .reason
        }),
        (
            VaultSecretApprove,
            "Nothing was allowed. The vault refused this approval.",
            BUSY_WRITE,
            |op, b| vault_answer::vault_refusal(op, &b),
        ),
        (
            VaultManifestApprove,
            "Nothing was allowed. The vault refused this approval.",
            BUSY_WRITE,
            |op, b| vault_answer::vault_refusal(op, &b),
        ),
        (ConsentAnswer, ANSWER, BUSY_WRITE, |_, b| {
            consent::describe_answer(&CallError::Module(b))
        }),
        (ConsentAnswer, ANSWER, BUSY_WRITE, |_, b| {
            vault_answer::answer_refusal(&CallError::Module(b))
        }),
        (
            CallosumDeviceApprovalAnswer,
            "This computer refused it. Nothing was sent.",
            BUSY_WRITE,
            |_, b| {
                let device_approvals::Answer::Refused(reason) =
                    device_approvals::answer_failure(&CallError::Module(b))
                else {
                    panic!("expected a refused answer")
                };
                reason
            },
        ),
        (
            PermissionsRevoke,
            "This computer refused to revoke it.",
            BUSY_WRITE,
            |_, b| {
                let permissions::Revoke::Refused(reason) =
                    permissions::revoke_outcome(Err(CallError::Module(b)))
                else {
                    panic!("expected a refused revoke")
                };
                reason
            },
        ),
        (
            OccipitalStop,
            "this computer refused",
            BUSY_WRITE,
            |_, b| only_error(transcript::stop_outcome(Err(CallError::Module(b)))).reason,
        ),
        (
            OccipitalStopAll,
            "Not stopped: this computer refused.",
            BUSY_WRITE,
            |_, b| only_error(stop_all::outcome(Err(CallError::Module(b)))).reason,
        ),
        (
            CoreRunnerHeadSetModel,
            "The model was not changed: this computer refused.",
            BUSY_WRITE,
            |_, b| {
                let head_model::Refused::Declined(reason) =
                    head_model::refused(&CallError::Module(b))
                else {
                    panic!("expected a refused model change")
                };
                reason
            },
        ),
        (
            CoreRunnerHeadFlush,
            "Clio\u{2019}s plan wasn\u{2019}t applied: this computer refused.",
            BUSY_WRITE,
            |_, b| {
                crate::panes::plan_change::not_applied(
                    "Clio",
                    &plan_change::refused(&CallError::Module(b)),
                )
            },
        ),
        (
            CoreAgentConfigure,
            "This computer refused the change. Nothing was saved.",
            BUSY_WRITE,
            |_, b| {
                crate::panes::persona_config::refusal_words(&agent_configuration::refused(
                    &CallError::Module(b),
                ))
                .into_owned()
            },
        ),
        (
            InsulaUseSavedReset,
            "OpenAI refused the reset.",
            BUSY_WRITE,
            |_, b| {
                let target = saved_reset::Target {
                    provider: "codex".into(),
                    account: "test".into(),
                    person: None,
                    kind: None,
                };
                saved_reset::outcome(
                    &target,
                    Err(CallError::Module(b)),
                    0,
                    crate::clock::Zone::Local,
                )
                .text
            },
        ),
        (CallosumPairOpen, REFUSED, BUSY_WRITE, pair),
        (CallosumPairConfirm, REFUSED, BUSY_WRITE, pair),
        (CallosumPairCancel, REFUSED, BUSY_WRITE, pair),
        (CallosumPhoneCodeOpen, NO_CODE, NO_CODE, |_, _| {
            add_phone::Over::NoCode.words(&Purpose::Add).into()
        }),
        (
            CallosumPhoneCodeConfirm,
            NOT_CHECKED,
            NOT_CHECKED,
            |op, b| {
                let refusal = Refusal::of(&CallError::Module(b), op);
                add_phone::refused(&refusal).expect("the words stay for another try")
            },
        ),
        (CallosumUnpair, REFUSED, BUSY_WRITE, |_, b| {
            computers::unpair_failure(&CallError::Module(b))
        }),
        (CallosumSharingSet, REFUSED, BUSY_WRITE, |_, b| {
            computers::sharing_failure(&CallError::Module(b))
        }),
        (
            CallosumRename,
            "The name didn\u{2019}t change.",
            "The name didn\u{2019}t change.",
            |_, b| {
                let refusal = computer_name::failure(&CallError::Module(b));
                crate::panes::computers::rename::refusal_words(&refusal, "Studio desk").into_owned()
            },
        ),
        (CallosumRemotePairingOpen, REFUSED, BUSY_WRITE, remote),
        (CallosumRemotePairingConfirm, REFUSED, BUSY_WRITE, remote),
        (CallosumRemotePairingCancel, REFUSED, BUSY_WRITE, remote),
        (
            CallosumRemotePairingPermissionSet,
            REFUSED,
            BUSY_WRITE,
            remote,
        ),
        (CallosumVaultHoldClear, REFUSED, BUSY_WRITE, remote),
        (
            BasalFlowUninstall,
            "This computer refused to uninstall the flow.",
            BUSY_WRITE,
            |_, b| only_error(flows::uninstall_outcome(Err(CallError::Module(b)))),
        ),
        (
            BasalFlowDisable,
            "This computer refused to pause the flow.",
            BUSY_WRITE,
            |_, b| toggle_refusal(flows::Toggle::Pause, b),
        ),
        (
            BasalFlowEnable,
            "This computer refused to resume the flow.",
            BUSY_WRITE,
            |_, b| toggle_refusal(flows::Toggle::Resume, b),
        ),
        (CoreReviewCreate, REFUSED, BUSY_WRITE, round),
        (CoreReviewRound, REFUSED, BUSY_WRITE, round),
        (CoreNoticeRead, REFUSED, BUSY_WRITE, notice),
        (CoreNoticeDismiss, REFUSED, BUSY_WRITE, notice),
        (CoreNoticeMute, REFUSED, BUSY_WRITE, notice),
        (CoreNoticeUnmute, REFUSED, BUSY_WRITE, notice),
        (
            PluginAccessGrant,
            "Service Connections refused, so Notion stays off.",
            BUSY_WRITE,
            plugin,
        ),
        (
            PluginAccessRevoke,
            "Service Connections refused, so Notion stays on.",
            BUSY_WRITE,
            plugin,
        ),
        (
            AbilityAccessGrant,
            "Calendar stays off: Browser and Computer Use refused.",
            BUSY_WRITE,
            ability,
        ),
        (
            AbilityAccessRevoke,
            "Calendar stays on: Browser and Computer Use refused.",
            BUSY_WRITE,
            ability,
        ),
        (
            SearchSetMonthlyLimit,
            "Service Connections refused, so the limit didn\u{2019}t change.",
            BUSY_WRITE,
            |_, b| {
                crate::panes::connections::refusal_words(&only_error(connections::limit_reply(
                    Err(CallError::Module(b)),
                )))
                .into()
            },
        ),
    ];
    for &(op, permanent, transient, decode) in cases {
        for (class, expected) in [("permanent", permanent), ("transient", transient)] {
            let words = decode(op, refusal(class));
            assert_words(op.name(), class, &words, expected);
        }
    }
    // Some versions return a refusal in a reply body instead of an error frame.
    for (class, approval, revoke) in [
        (
            "permanent",
            "The answer was not taken.",
            "The module refused.",
        ),
        ("transient", BUSY_WRITE, BUSY_WRITE),
    ] {
        let receipt = json!({"result":{"ok": false, "outcome": "refused", "code": CODE, "message": MESSAGE, "detail": {"class": class}}});
        let bytes = receipt.to_string().into_bytes();
        let (consent::Answered::Closed(reason), _) = consent::answered(&bytes).unwrap() else {
            panic!("approval receipt was taken")
        };
        assert_words("consent.answer receipt", class, &reason, approval);
        let permissions::Revoke::Refused(reason) = permissions::revoke_outcome(Ok(bytes)) else {
            panic!("revoke receipt was taken")
        };
        assert_words("permissions.revoke receipt", class, &reason, revoke);
    }
}
