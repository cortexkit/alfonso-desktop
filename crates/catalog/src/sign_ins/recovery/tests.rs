use super::*;
use crate::wire::recovery::{Words, decode_confirm, decode_discard, decode_prepare, decode_status};
use subc_client_rs::CallError;

macro_rules! status_sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../../../../fixtures/recovery-status-desktop-v1/",
            $name
        ))
    };
}

macro_rules! create_sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../../../../fixtures/recovery-create-desktop-v1/",
            $name
        ))
    };
}

const NO_KEY: &str = status_sample!("status.no-key.json");
const KEPT: &str = status_sample!("status.kept.json");
const KEPT_AGREEING: &str = status_sample!("status.kept-agreeing.json");
const DIFFERS: &str = status_sample!("status.this-computer-differs.json");
const PENDING: &str = status_sample!("status.pending.json");
const UNREADABLE: &str = status_sample!("status.unreadable.json");
const CONFLICT: &str = status_sample!("status.fleet-conflict.json");
const DISCARDED: &str = status_sample!("discard.success.json");
const PREPARED: &str = create_sample!("prepare.success.json");
const CONFIRMED: &str = create_sample!("confirm.success.json");
const WORDS_TO_ID: &str = create_sample!("words-to-id.json");

/// The id `prepare.success.json` gives the new key.
const NEW_KEY: &str = "00000000000000000000000000000002";

fn status(sample: &str) -> Status {
    decode_status(Ok(sample.as_bytes())).unwrap()
}

/// `status.kept-agreeing.json` records a kept key the other computers agree
/// on: this computer's key is theirs.
fn plainly_kept() -> Status {
    status(KEPT_AGREEING)
}

fn known(status: Status) -> Known {
    Known {
        status: Some(status),
        failure: None,
    }
}

fn face(status: Status) -> Strip {
    strip(&known(status)).unwrap()
}

fn prepared() -> Prepared {
    let words: serde_json::Value = serde_json::from_str(WORDS_TO_ID).unwrap();
    // The sample's `<recovery-words>` placeholder, put back as the public
    // test words in memory.
    let body = PREPARED.replace("<recovery-words>", words["words"].as_str().unwrap());
    decode_prepare(Ok(body.into_bytes())).unwrap()
}

fn refused(code: &str) -> Failure {
    Failure::Refused {
        code: code.into(),
        transient: false,
        reason: None,
        retry_after_ms: None,
    }
}

#[test]
fn the_strip_says_each_state_the_vault_reports() {
    let none = face(status(NO_KEY));
    assert_eq!(
        none,
        Strip {
            status: "None yet".into(),
            line: words::NONE_LINE,
            action: Some(Action::Create),
            attention: true,
        }
    );
    assert_eq!(Action::Create.words(), "Create recovery key…");

    // A plainly kept key has the compact row and its Manage dialog instead
    // of a strip ([`manage`]), so the strip's Replace moved into Manage.
    assert_eq!(strip(&known(plainly_kept())), None);
    assert_eq!(
        strip(&known(status(DISCARDED))),
        None,
        "a discard leaves the kept key"
    );
    assert!(manage::row(&known(status(DISCARDED)), Zone::Utc).is_some());

    let unfinished = face(status(PENDING));
    assert_eq!(unfinished.status, "Change not finished");
    assert_eq!(unfinished.action, Some(Action::Finish));
    assert_eq!(Action::Finish.words(), "Finish the change…");
    assert!(unfinished.attention);

    let unreadable = face(status(UNREADABLE));
    assert_eq!(unreadable.status, "Can’t be read");
    assert_eq!(unreadable.action, Some(Action::Replace));
    assert!(unreadable.attention);
}

#[test]
fn the_strip_says_how_this_computers_key_compares_with_the_others() {
    let conflict = face(status(CONFLICT));
    assert_eq!(
        conflict,
        Strip {
            status: "Your computers differ".into(),
            line: words::FLEET_CONFLICT_LINE,
            action: None,
            attention: false,
        }
    );
    // This computer's key differs from the one the other computers agree
    // on, and the strip offers theirs.
    let differs = face(status(DIFFERS));
    assert_eq!(
        differs,
        Strip {
            status: "Differs from your other computers".into(),
            line: words::FLEET_DIFFERS_LINE,
            action: Some(Action::Import),
            attention: false,
        }
    );
    assert_eq!(Action::Import.words(), "Use their key…");
    assert_eq!(
        face(status(KEPT)),
        differs,
        "status.kept.json records the same differing case"
    );
    // This computer having no key, or one it can't read, comes first, in
    // its own colour and with its own button. Edited in memory.
    let mut none = status(CONFLICT);
    none.recovery_key_id = None;
    none.kept_at_ms = None;
    assert_eq!(face(none), face(status(NO_KEY)));
    let mut unreadable = status(KEPT);
    unreadable.recovery_key_unreadable = true;
    assert_eq!(face(unreadable).action, Some(Action::Replace));
    // A computer with no key yet whose other computers keep one is offered
    // theirs, in the colour of a computer with no key.
    let mut joining = status(NO_KEY);
    joining.fleet_recovery_key_id = Some(NEW_KEY.into());
    assert_eq!(
        face(joining),
        Strip {
            status: "None yet".into(),
            line: words::JOINING_LINE,
            action: Some(Action::Import),
            attention: true,
        }
    );
}

#[test]
fn the_strip_waits_for_the_first_answer_and_keeps_the_last_good_one() {
    let mut page = Known::default();
    assert_eq!(strip(&page), None, "nothing before a read answers");
    assert!(page.answered(Err(Failure::NotSent)));
    let unknown = strip(&page).unwrap();
    assert_eq!(unknown.status, "Unknown");
    assert_eq!(unknown.action, None);
    assert!(page.answered(Ok(status(NO_KEY))));
    assert!(page.answered(Err(Failure::Lost)));
    assert_eq!(
        strip(&page).unwrap().status,
        "None yet",
        "a failed read keeps the last good answer"
    );
    assert!(
        !page.answered(Err(Failure::Lost)),
        "the same failure changes nothing"
    );
    let mut older = Known::default();
    older.answered(Err(refused("unknown_method")));
    assert_eq!(
        strip(&older),
        None,
        "a vault without the read shows no strip"
    );
}

#[test]
fn a_new_key_is_made_shown_once_and_kept() {
    let mut step = opening(Some(&status(NO_KEY)));
    assert_eq!(step, Step::intro(Intent::Create));
    assert_eq!(step.continue_pressed(), Some(false));
    assert!(step.busy());
    assert_eq!(
        step.continue_pressed(),
        None,
        "a second press while the check is open asks nothing"
    );
    let shown: Words = step.prepared(Ok(prepared())).unwrap();
    assert_eq!(shown.each().count(), 24);
    assert!(step.shows_words());
    let ids = step.confirm_pressed().unwrap();
    assert_eq!(ids.recovery_key_id, NEW_KEY);
    assert_eq!(step.confirm_pressed(), None, "confirmed once only");
    step.confirmed(decode_confirm(Ok(CONFIRMED.as_bytes())), 1);
    assert_eq!(step, Step::Kept { replaced: false });
    assert!(!step.shows_words());
}

#[test]
fn replacing_says_so_when_kept() {
    let mut step = opening(Some(&plainly_kept()));
    assert_eq!(step, Step::intro(Intent::Replace));
    assert_eq!(step.continue_pressed(), Some(true));
    step.prepared(Ok(prepared())).unwrap();
    step.confirm_pressed().unwrap();
    step.confirmed(Ok(NEW_KEY.into()), 1);
    assert_eq!(step, Step::Kept { replaced: true });

    let mut unreadable = opening(Some(&status(UNREADABLE)));
    assert_eq!(unreadable, Step::intro(Intent::ReplaceUnreadable));
    assert_eq!(unreadable.continue_pressed(), Some(true));
}

#[test]
fn a_declined_or_refused_check_stays_on_the_first_step_and_says_why() {
    // While the check is open, the step says what this computer waits for.
    assert_eq!(words::CHECKING, "Verify it’s you on this computer.");
    for (sample, notice) in [
        (
            create_sample!("prepare.approval_declined.json"),
            "Verifying it’s you didn’t complete. Nothing changed.",
        ),
        (
            create_sample!("prepare.approval_unavailable.json"),
            "Try again when this computer can verify it’s you.",
        ),
        (
            create_sample!("prepare.store_error.json"),
            "The vault couldn’t save it. Nothing changed.",
        ),
        (
            create_sample!("prepare.recovery_key_exists.json"),
            "The recovery key changed while this was open. Start again.",
        ),
    ] {
        let mut step = Step::intro(Intent::Create);
        step.continue_pressed().unwrap();
        assert!(
            step.prepared(decode_prepare(Ok(sample.as_bytes().to_vec())))
                .is_none()
        );
        assert_eq!(
            step,
            Step::Intro {
                intent: Intent::Create,
                checking: false,
                notice: Some(notice),
            }
        );
        assert_eq!(
            step.continue_pressed(),
            Some(false),
            "a fresh press asks again"
        );
    }
}

#[test]
fn words_that_come_after_the_dialog_moved_on_are_not_kept() {
    // Continue was never pressed on this step, or the dialog is elsewhere.
    for mut step in [
        Step::intro(Intent::Create),
        Step::Discarded { notice: None },
    ] {
        assert!(step.prepared(Ok(prepared())).is_none());
        assert!(!step.shows_words());
    }
}

#[test]
fn a_confirm_that_never_left_keeps_the_words_for_another_press() {
    let mut step = Step::intro(Intent::Create);
    step.continue_pressed();
    step.prepared(Ok(prepared()));
    step.confirm_pressed().unwrap();
    step.confirmed(Err(Failure::NotSent), 1);
    assert!(step.shows_words());
    assert!(matches!(
        step,
        Step::Words {
            confirming: false,
            notice: Some(words::NOT_REACHED_YET),
            ..
        }
    ));
    assert!(step.confirm_pressed().is_some());
}

#[test]
fn a_refused_confirm_throws_the_words_away() {
    for (sample, notice) in [
        (create_sample!("confirm.request_unknown.json"), None),
        (create_sample!("confirm.recovery_key_mismatch.json"), None),
        (
            create_sample!("confirm.store_error.json"),
            Some("The vault couldn’t save it. Nothing changed."),
        ),
        (
            create_sample!("confirm.recovery_key_changed.json"),
            Some("The recovery key changed while this was open. Start again."),
        ),
        (
            status_sample!("unreadable-replace.recovery_key_changed.json"),
            Some("The recovery key changed while this was open. Start again."),
        ),
    ] {
        let mut step = Step::intro(Intent::Replace);
        step.continue_pressed();
        step.prepared(Ok(prepared()));
        step.confirm_pressed().unwrap();
        step.confirmed(decode_confirm(Ok(sample.as_bytes())), 1);
        assert_eq!(step, Step::Discarded { notice });
    }
}

/// The dialog after the answer to "I've written them down" was lost at
/// `sent_at_ms`.
fn unsure(sent_at_ms: i64) -> Step {
    let mut step = Step::intro(Intent::Replace);
    step.continue_pressed();
    step.prepared(Ok(prepared()));
    step.confirm_pressed().unwrap();
    step.confirmed(
        decode_confirm(Err(&CallError::OutcomeUnknown("lost".into()))),
        sent_at_ms,
    );
    step
}

#[test]
fn a_lost_confirm_keeps_the_words_until_the_restarted_vault_says() {
    let sent = 1_800_000_000_000;
    let mut step = unsure(sent);
    assert!(step.shows_words());
    assert!(matches!(
        step,
        Step::Unsure {
            restarting: false,
            ..
        }
    ));
    assert!(step.restart_pressed());
    assert!(!step.restart_pressed(), "one press, one restart");
    // The vault's state from before it opened again says nothing yet.
    let mut before = plainly_kept();
    before.recovery_key_id = Some(NEW_KEY.into());
    before.vault_opened_at_ms = sent;
    assert!(
        step.settling(Some(&before)),
        "waits for the vault to open again"
    );
    assert!(step.shows_words());

    let mut after = before.clone();
    after.vault_opened_at_ms = sent + 1;
    assert!(!step.settling(Some(&after)));
    assert_eq!(step, Step::Kept { replaced: true });

    let mut step = unsure(sent);
    step.restart_pressed();
    let mut other = plainly_kept();
    other.vault_opened_at_ms = sent + 5_000;
    assert!(!step.settling(Some(&other)));
    assert_eq!(step, Step::Discarded { notice: None });

    let mut step = unsure(sent);
    step.restart_pressed();
    let mut pending = after.clone();
    pending.recovery_change_pending = true;
    step.settling(Some(&pending));
    assert_eq!(
        step,
        Step::Discarded { notice: None },
        "a change that didn't finish kept nothing"
    );
}

#[test]
fn a_restart_that_fails_or_takes_too_long_offers_another_press() {
    let mut step = unsure(1);
    step.restart_pressed();
    step.restart_failed();
    assert!(matches!(
        step,
        Step::Unsure {
            restarting: false,
            notice: Some(words::RESTART_REFUSED),
            ..
        }
    ));
    assert!(step.restart_pressed());
    assert!(!step.settling(None));
    assert!(matches!(
        step,
        Step::Unsure {
            restarting: false,
            notice: Some(words::NOT_BACK),
            ..
        }
    ));
    assert!(step.shows_words());
}

#[test]
fn settling_needs_the_vault_opened_after_the_words_were_sent() {
    let ids = Ids::of(&prepared());
    let mut kept = plainly_kept();
    kept.recovery_key_id = Some(NEW_KEY.into());
    kept.vault_opened_at_ms = 100;
    assert_eq!(settle(&kept, &ids, 100), None);
    assert_eq!(settle(&kept, &ids, 99), Some(true));
    kept.recovery_key_id = Some("34113bfccacd07804a40390223604c55".into());
    assert_eq!(settle(&kept, &ids, 99), Some(false));
}

#[test]
fn finishing_the_change_throws_it_away_then_offers_the_next_step() {
    let mut step = opening(Some(&status(PENDING)));
    assert_eq!(step, Step::finish());
    assert!(step.finish_pressed());
    assert!(!step.finish_pressed(), "one press, one discard");
    step.discarded(decode_discard(Ok(DISCARDED.as_bytes())));
    assert_eq!(
        step,
        Step::Finished {
            next: Intent::Replace
        }
    );

    let mut declined = Step::finish();
    declined.finish_pressed();
    declined.discarded(decode_discard(Ok(status_sample!(
        "discard.approval_declined.json"
    )
    .as_bytes())));
    assert_eq!(
        declined,
        Step::Finish {
            checking: false,
            lost: false,
            notice: Some(words::DECLINED),
        }
    );

    let mut lost = Step::finish();
    lost.finish_pressed();
    lost.discarded(Err(Failure::Lost));
    lost.status_read(&status(PENDING));
    assert_eq!(
        lost,
        Step::Finish {
            checking: false,
            lost: false,
            notice: Some(words::NO_ANSWER),
        }
    );
    let mut lost = Step::finish();
    lost.finish_pressed();
    lost.discarded(Err(Failure::Lost));
    lost.status_read(&status(NO_KEY));
    assert_eq!(
        lost,
        Step::Finished {
            next: Intent::Create
        }
    );
}

#[test]
fn each_press_names_exactly_its_own_change_to_the_gate() {
    let ids = Ids::of(&prepared());
    let operations = [
        prepare_operation(false),
        prepare_operation(true),
        confirm_operation(&ids),
        discard_operation(),
        restart_operation(),
    ];
    assert_eq!(operations[0].kind, "recovery.key_create_prepare");
    assert_eq!(operations[0].choice, "create");
    assert_eq!(operations[1].choice, "replace");
    assert_eq!(operations[2].kind, "recovery.key_create_confirm");
    assert_eq!(operations[2].target, "00000000000000000000000000000001");
    assert_eq!(operations[2].choice, NEW_KEY);
    assert_eq!(operations[3].kind, "recovery.key_change_discard");
    assert_eq!(operations[4].kind, "supervisor.restart");
    assert_eq!(operations[4].target, "claustrum");
    for (i, a) in operations.iter().enumerate() {
        for b in &operations[i + 1..] {
            assert_ne!(a, b);
        }
    }
}

#[test]
fn every_refusal_reads_in_plain_words() {
    for code in [
        "approval_declined",
        "approval_unavailable",
        "store_error",
        "recovery_key_changed",
        "recovery_key_exists",
        "no_recovery_key",
        "recovery_change_unfinished",
        "recovery_key_unreadable",
        "no_recovery_change",
        "operator_carrier_required",
    ] {
        assert_ne!(words::refusal(&refused(code)), words::COULDNT, "{code}");
    }
    assert_eq!(
        words::refusal(&Failure::Route("operator_carrier_required".into())),
        "This copy of the app can’t change the recovery key."
    );
    assert_eq!(words::refusal(&refused("invalid_params")), words::COULDNT);
    assert_eq!(words::refusal(&Failure::NotSent), words::UNREACHABLE);
    assert_eq!(words::refusal(&Failure::Lost), words::NO_ANSWER);
}

#[test]
fn the_words_use_curly_apostrophes() {
    let source = include_str!("words.rs");
    for line in source.lines().filter(|line| line.contains('"')) {
        let quoted: String = line.split('"').skip(1).step_by(2).collect();
        assert!(!quoted.contains('\''), "a straight apostrophe in {line}");
    }
}
