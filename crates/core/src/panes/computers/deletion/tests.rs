use std::time::{Duration, Instant};

use chrono::TimeZone as _;

use super::*;

fn ms(day: u32, hour: u32, minute: u32) -> i64 {
    chrono::Utc
        .with_ymd_and_hms(2026, 12, day, hour, minute, 0)
        .unwrap()
        .timestamp_millis()
}

fn pending(held: bool) -> Pending {
    Pending {
        starts_ms: ms(9, 20, 40),
        asked_ms: ms(7, 20, 40),
        held,
        method: "email".into(),
    }
}

#[test]
fn the_apple_step_comes_only_when_the_requests_reply_offers_it() {
    assert_eq!(
        Step::requested(Requested::Pending {
            pending: pending(false),
            apple_offered: true,
        }),
        Step::Apple {
            pending: pending(false),
            signing_in: false,
        }
    );
    assert_eq!(
        Step::requested(Requested::Pending {
            pending: pending(false),
            apple_offered: false,
        }),
        Step::Waiting {
            pending: pending(false),
            cancelling: false,
            notice: None,
        }
    );
    // No other answer to the request leads to the Apple step.
    for outcome in [
        Requested::Started,
        Requested::Deleted,
        Requested::OrgAdmin,
        Requested::NotAvailable,
        Requested::TooMany,
        Requested::Undecided,
        Requested::SignInRefused,
        Requested::NoAnswer,
    ] {
        assert!(
            !matches!(Step::requested(outcome.clone()), Step::Apple { .. }),
            "{outcome:?}"
        );
    }
}

#[test]
fn only_the_hold_with_a_fresh_sign_in_may_send_the_request() {
    let now = Instant::now();
    let fresh = Some(now + Duration::from_secs(60));
    let steps = [
        Step::Unknown,
        Step::Offered { cancelled: false },
        Step::Page,
        Step::SignIn { expired: false },
        Step::Confirming,
        Step::Sending,
        Step::Apple {
            pending: pending(false),
            signing_in: false,
        },
        Step::Waiting {
            pending: pending(false),
            cancelling: false,
            notice: None,
        },
        Step::Ended(End::NotAvailable),
        Step::Deleted,
    ];
    for step in steps {
        assert!(!step.may_send(fresh, now), "{step:?}");
    }
    let hold = Step::Hold { retry: None };
    assert!(hold.may_send(fresh, now));
    assert!(!hold.may_send(None, now), "not signed in");
    assert!(
        !hold.may_send(Some(now), now),
        "the sign-in's five minutes are up"
    );
    assert!(
        Step::Hold {
            retry: Some(Retry::NoAnswer)
        }
        .may_send(fresh, now),
        "trying again sends with the same sign-in"
    );
}

macro_rules! confirmation_sample {
    ($name:literal) => {
        serde_json::from_str(include_str!(concat!(
            "../../../../../../fixtures/app-confirm-v1/app-confirm-",
            $name,
            ".json"
        )))
        .unwrap()
    };
}

#[test]
fn account_delete_confirm_request_and_success_match_subc() {
    use subc_control::{
        AppConfirmAction, AppConfirmReply, AppConfirmReplyOutcome, AppConfirmRequest,
    };

    let request: AppConfirmRequest = confirmation_sample!("request");
    assert_eq!(
        request,
        AppConfirmRequest::new(AppConfirmAction::DeleteAccount)
    );
    let reply: AppConfirmReply = confirmation_sample!("confirmed");
    assert_eq!(reply.outcome, AppConfirmReplyOutcome::Confirmed);
    assert_eq!(
        Step::computer_checked(&Ok(AppConfirmOutcome::Confirmed), 0),
        Step::Sending
    );
    assert_eq!(
        card(&Step::Confirming, None, 0, Zone::Utc).unwrap().items,
        [Item::Quiet("Verify it\u{2019}s you to continue.".into())]
    );
}

#[test]
fn account_delete_confirm_refusals_show_why_nothing_was_deleted() {
    use subc_protocol::{ErrorBody, error_codes as codes};

    let declined: ErrorBody = confirmation_sample!("operator-declined");
    let backoff: ErrorBody = confirmation_sample!("backoff");
    let unavailable: ErrorBody = confirmation_sample!("no-presence");
    let untrusted: ErrorBody = confirmation_sample!("operator-carrier-required");
    assert_eq!(declined.code, codes::OPERATOR_DECLINED);
    assert_eq!(backoff.code, codes::OPERATOR_DECLINED);
    assert_eq!(unavailable.code, codes::OPERATOR_PRESENCE_UNAVAILABLE);
    assert_eq!(untrusted.code, codes::OPERATOR_CARRIER_REQUIRED);

    let decline = |body: ErrorBody| {
        let detail = body.detail.unwrap();
        Ok(AppConfirmOutcome::Declined {
            reason: detail["reason"].as_str().unwrap().into(),
            retry_after_ms: detail["retry_after_ms"].as_u64(),
        })
    };
    let reason = unavailable.detail.unwrap()["reason"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(reason, "no_presence");
    let now = 123_000;
    let examples = [
        (
            decline(declined),
            true,
            Item::Danger("Verifying it’s you didn’t complete. Nothing was deleted.".into()),
        ),
        (
            decline(backoff),
            false,
            Item::Danger("Declined three times. Try again in 10 min. Nothing was deleted.".into()),
        ),
        (
            Ok(AppConfirmOutcome::Unavailable { reason }),
            true,
            Item::Danger(
                "This computer couldn’t ask you to verify it’s you right now. Nothing was deleted."
                    .into(),
            ),
        ),
        (
            Err(CallError::Module(untrusted)),
            false,
            Item::Text(
                "This copy of Alfonso can’t delete your account. Nothing was deleted.".into(),
            ),
        ),
    ];
    for (answer, hold, words) in examples {
        let step = Step::computer_checked(&answer, now);
        assert_eq!(step.hold_offered(now), hold);
        assert_eq!(card(&step, None, now, Zone::Utc).unwrap().items[0], words);
    }
    let backoff = Step::computer_checked(&decline(confirmation_sample!("backoff")), now);
    assert_eq!(
        card(&backoff, None, now + 540_000, Zone::Utc)
            .unwrap()
            .items[0],
        Item::Danger("Declined three times. Try again in 1 min. Nothing was deleted.".into())
    );
    assert!(!backoff.hold_offered(now + 599_999));
    assert!(backoff.hold_offered(now + 600_000));
}

#[test]
fn a_read_shows_the_deletion_as_the_service_knows_it() {
    assert_eq!(Step::read(Known::None), Step::Offered { cancelled: false });
    assert_eq!(
        Step::read(Known::Cancelled { org_admin: false }),
        Step::Offered { cancelled: true }
    );
    assert_eq!(
        Step::read(Known::Cancelled { org_admin: true }),
        Step::Ended(End::OrgAdmin)
    );
    assert_eq!(Step::read(Known::Started), Step::Deleted);
    assert!(matches!(
        Step::read(Known::Pending(pending(true))),
        Step::Waiting {
            cancelling: false,
            notice: None,
            ..
        }
    ));
}

#[test]
fn a_refused_request_is_never_sent_again_without_a_new_hold() {
    // Each answer that can be tried again goes back to the hold, which
    // needs the person; an expired proof goes back to the sign-in.
    assert_eq!(
        Step::requested(Requested::Undecided),
        Step::Hold {
            retry: Some(Retry::Undecided)
        }
    );
    assert_eq!(
        Step::requested(Requested::NoAnswer),
        Step::Hold {
            retry: Some(Retry::NoAnswer)
        }
    );
    assert_eq!(
        Step::requested(Requested::SignInRefused),
        Step::SignIn { expired: true }
    );
    assert_eq!(
        Step::requested(Requested::NotAvailable),
        Step::Ended(End::NotAvailable)
    );
    assert_eq!(
        Step::requested(Requested::TooMany),
        Step::Ended(End::TooMany)
    );
    assert_eq!(
        Step::requested(Requested::OrgAdmin),
        Step::Ended(End::OrgAdmin)
    );
    assert_eq!(Step::requested(Requested::Started), Step::Deleted);
    assert_eq!(Step::requested(Requested::Deleted), Step::Deleted);
}

fn words(card: &Card) -> Vec<String> {
    card.items
        .iter()
        .filter_map(|item| match item {
            Item::Text(words) | Item::Quiet(words) | Item::Danger(words) => Some(words.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn the_waiting_card_says_when_deletion_starts_as_the_pictures_do() {
    let now = ms(7, 20, 41);
    let step = |held| Step::Waiting {
        pending: pending(held),
        cancelling: false,
        notice: None,
    };
    let card = card(&step(false), None, now, Zone::Utc).unwrap();
    assert_eq!(card.title, "Your account will be deleted");
    assert_eq!(
        words(&card),
        [
            "Deletion starts Wed 9 Dec at 20:40. Any device can cancel it.",
            "Asked with Email on Mon 7 Dec at 20:40.",
        ]
    );
    assert_eq!(
        card.items.last(),
        Some(&Item::Buttons(vec![CANCEL_DELETION]))
    );
    let held = super::card(&step(true), None, now, Zone::Utc).unwrap();
    assert_eq!(
        words(&held)[0],
        "Deletion starts Wed 9 Dec at 20:40 at the earliest. Any device can cancel it."
    );
}

#[test]
fn each_step_shows_its_approved_card() {
    let card = |step: &Step| super::card(step, None, ms(7, 20, 40), Zone::Utc);
    assert_eq!(card(&Step::Offered { cancelled: true }), None);
    let page = card(&Step::Page).unwrap();
    assert_eq!(page.title, "Delete your CortexKit account?");
    assert_eq!(
        page.items.last(),
        Some(&Item::Buttons(vec![CONTINUE, CLOSE]))
    );
    let confirm = card(&Step::SignIn { expired: false }).unwrap();
    assert_eq!(confirm.title, CONFIRM_TITLE);
    assert_eq!(
        words(&confirm),
        ["Sign in again with one of your account’s sign-ins. Your browser opens for it."]
    );
    let hold = card(&Step::Hold { retry: None }).unwrap();
    assert_eq!(hold.title, "Deletion starts 48 hours from now.");
    assert_eq!(hold.items, [Item::Buttons(vec![HOLD_BUTTON, CLOSE])]);
    let apple = card(&Step::Apple {
        pending: pending(false),
        signing_in: false,
    })
    .unwrap();
    assert_eq!(apple.title, "Also remove CortexKit from your Apple ID?");
    assert_eq!(apple.items[0], Item::Buttons(vec![APPLE, SKIP]));
    let admin = card(&Step::Ended(End::OrgAdmin)).unwrap();
    assert_eq!(admin.title, "Your account can’t be deleted yet");
    let off = card(&Step::Ended(End::NotAvailable)).unwrap();
    assert_eq!(off.title, "Deleting your account isn’t available yet");
    assert_eq!(
        words(&off),
        ["The account service doesn’t offer it yet. Nothing was deleted."]
    );
    let deleted = card(&Step::Deleted).unwrap();
    assert_eq!(deleted.title, "This account was deleted.");
    assert_eq!(deleted.items.last(), Some(&Item::Buttons(vec![JOIN])));
}

#[test]
fn the_screen_readers_second_activation_sends_once() {
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    let mut hold = AssistiveHold::default();
    assert_eq!(hold.activate(false, &mut gate, now), Activation::Ignored);
    assert_eq!(hold.activate(true, &mut gate, now), Activation::Ready);
    assert!(hold.ready(now));
    assert_eq!(hold.activate(true, &mut gate, now), Activation::Send);
    // The send spent the readiness: the next activation only readies again.
    assert_eq!(hold.activate(true, &mut gate, now), Activation::Ready);
    // A readiness that ran out readies again rather than sending.
    let later = now + READY_FOR;
    assert!(!hold.ready(later));
    assert_eq!(hold.activate(true, &mut gate, later), Activation::Ready);
}

#[test]
fn deletion_sign_in_presses_name_the_deletion_to_the_gate() {
    use crate::panes::computers::desktop::Action;
    let delete = sign_in_operation(Action::Way(Way::GitHub)).unwrap();
    let join = Action::Way(Way::GitHub).operation("").unwrap();
    assert_eq!(
        (delete.kind, delete.target.as_str()),
        ("account.delete_sign_in", "GitHub")
    );
    assert_ne!(delete.kind, join.kind);
    assert_eq!(
        sign_in_operation(Action::Submit(Asks::Code)).unwrap().kind,
        "account.delete_verify"
    );
    assert_eq!(operation(Choice::Hold).unwrap().kind, "account.delete");
    assert_eq!(
        operation(Choice::Open),
        None,
        "opening the page sends nothing"
    );
}

/// Only an update helps, so neither the request nor its cancel offers to try
/// again with this version.
#[test]
fn a_service_that_finds_the_app_too_old_says_so() {
    let sentence = "This Alfonso is too old for your CortexKit account. Update Alfonso.";
    let step = Step::requested(Requested::AppTooOld);
    let ended = card(&step, None, 0, Zone::Utc).unwrap();
    assert_eq!(words(&ended), [sentence]);
    assert_eq!(ended.items.last(), Some(&Item::Buttons(vec![DONE])));
    let waiting = Step::Waiting {
        pending: pending(false),
        cancelling: false,
        notice: Some(Notice::AppTooOld),
    };
    let waiting = card(&waiting, None, ms(7, 20, 41), Zone::Utc).unwrap();
    assert!(waiting.items.contains(&Item::Danger(sentence.into())));
}

#[test]
fn a_deletion_sign_in_that_meets_an_existing_account_offers_ways_and_no_second_account() {
    use super::super::desktop::{Action, Part, deletion_sign_in_steps};
    for ways in [vec![Way::GitHub, Way::Passkey], Vec::new()] {
        let empty = ways.is_empty();
        let state = Joining::HasAccount {
            ways,
            tried: Way::Email,
        };
        let step = Step::SignIn { expired: false };
        let shown = super::card(&step, Some(&state), ms(7, 20, 40), Zone::Utc).unwrap();
        let other_refusal = super::card(
            &step,
            Some(&Joining::Failed("The sign-in was turned down.".into())),
            ms(7, 20, 40),
            Zone::Utc,
        )
        .unwrap();
        assert_eq!(shown, other_refusal, "same form as other sign-in refusals");
        assert_eq!(shown.title, CONFIRM_TITLE);

        let parts = deletion_sign_in_steps(&state, None, false, false, (0, Zone::Utc));
        let [
            Part::Line(outcome),
            Part::Line(line),
            Part::Buttons(buttons),
        ] = parts.as_slice()
        else {
            panic!("expected the outcome, the sign-in advice, and one row of buttons");
        };
        assert_eq!(outcome.words, "Nothing was deleted.");
        assert_eq!(
            line.words,
            if empty {
                "This address already has a CortexKit account."
            } else {
                "This address already has a CortexKit account. Sign in with GitHub or a passkey, as you did before."
            }
        );
        assert!(buttons.iter().all(|b| b.action != Action::SecondAccount));
        let actions: Vec<_> = buttons.iter().map(|b| b.action).collect();
        let expected: Vec<_> = if empty {
            vec![Action::Choose, Action::Stop]
        } else {
            vec![
                Action::Way(Way::GitHub),
                Action::Way(Way::Passkey),
                Action::Stop,
            ]
        };
        assert_eq!(actions, expected);
    }
    assert_eq!(sign_in_operation(Action::SecondAccount), None);
}
