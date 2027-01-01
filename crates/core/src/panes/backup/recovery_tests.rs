//! The Recovery card's rules in each of its states, against
//! engram's pinned `engram-backup-app-v5` samples, and what each refusal of
//! the move says; and the head of an account out of credit.

use serde_json::{Value, json};

use super::recovery::{self, After, Button, Card, LocalKey, Read};
use super::{Tone, head};
use crate::clock::Zone;
use crate::wire::backup::{Failure, Overview, Refusal, answer, body};
use crate::wire::recovery::{Status, decode_status};

/// The samples' own instant: Fri 15 Jan 2027, 08:00 UTC.
const AT: i64 = 1_800_000_000_000;

fn samples() -> Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/engram-backup-app-v5/replies.json");
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn overview(name: &str) -> Overview {
    let reply = &samples()["samples"][name]["reply"];
    assert!(!reply.is_null(), "no v5 sample {name}");
    answer(Ok(serde_json::to_vec(reply).unwrap()), name).unwrap()
}

/// The ready sample with its move in `state`, waiting for `names`.
fn moving(state: &str, names: Value) -> Overview {
    let reply = &samples()["samples"]["overview-recovery-move-ready"]["reply"];
    let mut value = reply["result"].clone();
    value["recoveryMove"] = json!({"state": state, "waitingFor": names});
    body(&serde_json::to_vec(&value).unwrap(), "overview").unwrap()
}

fn refusal(code: &str) -> Failure {
    Failure::Refused(Refusal {
        code: code.into(),
        message: String::new(),
        detail: None,
    })
}

fn card(overview: &Overview) -> Card {
    recovery::card(Some(overview), with_matching_vault(overview), false, None)
}

fn vault(reply: &[u8]) -> Status {
    decode_status(Ok(reply)).unwrap()
}

fn with_matching_vault(overview: &Overview) -> LocalKey {
    let status = vault(include_bytes!(
        "../../../../../fixtures/recovery-import-desktop-v1/already-kept.reply.json"
    ));
    LocalKey::compare(Read::Answered(overview), Read::Answered(&status))
}

#[test]
fn backup_recovery_lock_binds_the_whole_drawn_pair_and_requires_a_question() {
    use crate::wire::recovery::{LockFinding, LockWaiting};
    use recovery::LockCard::{NoPair, NotMe, Question};
    let mut status = vault(include_bytes!(
        "../../../../../fixtures/recovery-status-desktop-v1/status.no-key.json"
    ));
    let pair = LockWaiting {
        recovery_key_id: "a".repeat(32),
        entry_sha256: "b".repeat(64),
    };
    status.recovery_lock = Some(LockFinding::NeedsPerson);
    assert_eq!(
        recovery::lock_card(Read::Pending, Read::Answered(&status), None),
        Some(NoPair)
    );
    status.recovery_lock_waiting = Some(pair.clone());
    let read = Read::Answered(&status);
    let question = recovery::lock_question(read).unwrap();
    assert_eq!(
        recovery::lock_card(Read::Pending, read, None),
        Some(Question(question.clone()))
    );
    assert_eq!(
        recovery::lock_card(Read::Pending, read, Some(&question)),
        Some(NotMe(question.clone()))
    );
    let operation = recovery::lock_operation(read, &question).unwrap();
    assert_eq!(operation.kind, "recovery.lock_confirm");
    assert_eq!(operation.target, pair.recovery_key_id);
    let choice: Value = serde_json::from_str(&operation.choice).unwrap();
    assert_eq!(choice["entry_sha256"], pair.entry_sha256);
    status.recovery_lock_waiting = Some(LockWaiting {
        entry_sha256: "c".repeat(64),
        ..pair.clone()
    });
    let read = Read::Answered(&status);
    let changed = recovery::lock_question(read).unwrap();
    assert_eq!(recovery::lock_operation(read, &question), None);
    assert_eq!(
        recovery::lock_card(Read::Pending, read, Some(&question)),
        Some(Question(changed))
    );
    status.recovery_lock_waiting = None;
    assert_eq!(
        recovery::lock_operation(Read::Answered(&status), &question),
        None
    );
    status.recovery_lock_waiting = Some(pair);
    status.recovery_lock = Some(LockFinding::WrongEntry);
    assert_eq!(
        recovery::lock_operation(Read::Answered(&status), &question),
        None
    );
}

#[test]
fn backup_recovery_lock_describes_and_binds_the_keys_that_end() {
    use crate::gate_words::{Names, Thing, sentence};
    use crate::wire::recovery::{LockFinding, LockWaiting};
    struct NoNames;
    impl Names for NoNames {
        fn name(&self, _: Thing, _: &str) -> Option<String> {
            None
        }
    }
    let own = "a".repeat(32);
    let new = "b".repeat(32);
    let earlier = "c".repeat(32);
    let other = "d".repeat(32);
    let mut status = vault(include_bytes!(
        "../../../../../fixtures/recovery-status-desktop-v1/status.no-key.json"
    ));
    status.recovery_lock = Some(LockFinding::NeedsPerson);
    status.recovery_lock_waiting = Some(LockWaiting {
        recovery_key_id: new.clone(),
        entry_sha256: "e".repeat(64),
    });
    status.recovery_key_id = Some(own.clone());
    let question = |status: &Status| recovery::lock_question(Read::Answered(status)).unwrap();
    assert_eq!(question(&status).detail(), recovery::LOCK_DETAILS_NO_TOO);
    status.recovery_opens_with = Some(vec![new.clone(), own.clone()]);
    let additive = question(&status);
    assert_eq!(additive.detail(), recovery::LOCK_DETAILS);
    status.recovery_opens_with = Some(vec![new.clone(), earlier.clone(), own.clone()]);
    let replacing = question(&status);
    assert_eq!(
        replacing.detail(),
        "If you set it up yourself, let it open this computer’s backup. Your earlier 24 words then no longer open it. Otherwise the new key can’t bring back the sign-ins and keys saved here if you lose this computer."
    );
    let operation = replacing.operation();
    let fields: Value = serde_json::from_str(&operation.choice).unwrap();
    assert_eq!(fields["ending_recovery_keys"], json!([earlier]));
    assert_eq!(
        sentence(&[operation], &NoNames).as_deref(),
        Some("Let the new recovery key open this backup instead of the earlier 24 words")
    );
    assert_eq!(
        recovery::lock_operation(Read::Answered(&status), &additive),
        None
    );
    status.recovery_opens_with = Some(vec![own, other, new.clone()]);
    assert_eq!(question(&status).detail(), recovery::LOCK_DETAILS_ENDS_KEY);
    assert_eq!(
        recovery::lock_operation(Read::Answered(&status), &replacing),
        None
    );
    status.recovery_key_id = None;
    status.recovery_opens_with = Some(vec![new]);
    assert_eq!(question(&status).detail(), recovery::LOCK_DETAILS_NO_TOO);
}

#[test]
fn backup_recovery_lock_only_offers_setup_for_an_unavailable_check() {
    use crate::wire::recovery::Failure;
    let refused = |code: &str, reason: Option<&str>| Failure::Refused {
        code: code.into(),
        transient: true,
        reason: reason.map(str::to_owned),
        retry_after_ms: None,
    };
    let not_set_up = refused(
        "approval_unavailable",
        Some("operator_prompt_setup_required"),
    );
    assert!(recovery::lock_notice(&not_set_up).unwrap().cannot_ask);
    let timeout = refused("approval_unavailable", Some("timeout"));
    let notice = recovery::lock_notice(&timeout).unwrap();
    assert!(!notice.cannot_ask);
    assert_eq!(notice.words, "The check expired. Try again.");
    let store = recovery::lock_notice(&refused("store_error", None)).unwrap();
    assert!(!store.cannot_ask);
    assert_eq!(store.words, "The vault couldn’t save it. Nothing changed.");
    assert!(recovery::lock_notice(&refused("lock_entry_changed", None)).is_none());
    assert!(recovery::lock_notice(&refused("approval_declined", Some("person"))).is_none());
}

#[test]
fn backup_recovery_lock_reassures_only_when_the_words_still_open_this_backup() {
    use crate::wire::recovery::LockFinding;
    use recovery::LockCard::WrongEntry;
    let overview = overview("overview");
    let mut status = vault(include_bytes!(
        "../../../../../fixtures/recovery-status-desktop-v1/status.no-key.json"
    ));
    status.recovery_lock = Some(LockFinding::WrongEntry);
    let card = |status: &Status| {
        matches!(
            recovery::lock_card(Read::Answered(&overview), Read::Answered(status), None),
            Some(WrongEntry { still_opens: true })
        )
    };
    assert!(!card(&status));
    status.recovery_key_id = Some("a".repeat(32));
    assert!(card(&status));
    status.recovery_opens_with = Some(vec!["b".repeat(32)]);
    assert!(!card(&status));
    status.recovery_opens_with = Some(vec![
        overview.recovery_key.as_ref().unwrap().id.clone().unwrap(),
    ]);
    assert!(card(&status));
}

#[test]
fn backup_recovery_sealed_promises_nothing_that_doesnt_work_yet() {
    let sealed = card(&overview("overview"));
    assert_eq!(
        sealed.line,
        "Keep your recovery key safe. It brings these backups back if you lose all your computers, with a later version of CortexKit."
    );
    assert!(!sealed.warn);
    assert_eq!((sealed.button, sealed.note), (None, None));
    // A move a press left waiting doesn't hide a copy another computer moved.
    let overview = overview("overview");
    let after = recovery::card(
        Some(&overview),
        with_matching_vault(&overview),
        false,
        Some(&After::Waiting),
    );
    assert_eq!(after.line, sealed.line);
}

#[test]
fn backup_recovery_warns_when_this_vault_has_no_key_or_another_key() {
    let overview = overview("overview");
    for reply in [
        &include_bytes!("../../../../../fixtures/recovery-status-desktop-v1/status.no-key.json")[..],
        &include_bytes!(
            "../../../../../fixtures/recovery-status-desktop-v1/status.this-computer-differs.json"
        )[..],
    ] {
        let local = LocalKey::compare(Read::Answered(&overview), Read::Answered(&vault(reply)));
        let card = recovery::card(Some(&overview), local, false, None);
        assert_eq!(
            card.line,
            "If you lose this computer, the sign-ins and keys saved on it can’t come back."
        );
        assert!(card.warn);
        assert_eq!(card.button, Some(Button::SetUp));
        assert_eq!(recovery::SET_UP, "Set up recovery key…");
    }
}

/// A vault can lock its backup for the account's recovery key without having
/// that key. What it says of its own key then decides nothing.
#[test]
fn backup_recovery_goes_by_the_keys_that_open_this_computers_backup() {
    let overview = overview("overview");
    let id = overview.recovery_key.as_ref().unwrap().id.clone().unwrap();
    let kept = |reply: &[u8], opens_with: &[&str]| {
        let mut status = vault(reply);
        status.recovery_opens_with = Some(opens_with.iter().map(|&key| key.into()).collect());
        LocalKey::compare(Read::Answered(&overview), Read::Answered(&status))
    };
    let other = "ec6a224f51624fcb0da9f4f8cb2fd9dd";
    let no_key =
        include_bytes!("../../../../../fixtures/recovery-status-desktop-v1/status.no-key.json");
    let differs = include_bytes!(
        "../../../../../fixtures/recovery-status-desktop-v1/status.this-computer-differs.json"
    );
    let same = include_bytes!(
        "../../../../../fixtures/recovery-import-desktop-v1/already-kept.reply.json"
    );
    assert_eq!(kept(no_key, &[&id]), LocalKey::Matches);
    assert_eq!(kept(differs, &[other, &id]), LocalKey::Matches);
    assert_eq!(kept(differs, &[other]), LocalKey::NeedsSetup);
    assert_eq!(kept(no_key, &[]), LocalKey::NeedsSetup);
    assert_eq!(kept(same, &[other]), LocalKey::NeedsSetup);
}

#[test]
fn backup_recovery_waits_for_both_reads_and_offers_retry_if_either_fails() {
    let mut overview = overview("overview");
    let status = vault(include_bytes!(
        "../../../../../fixtures/recovery-import-desktop-v1/already-kept.reply.json"
    ));
    for (engram, vault) in [
        (Read::Pending, Read::Answered(&status)),
        (Read::Answered(&overview), Read::Pending),
    ] {
        let local = LocalKey::compare(engram, vault);
        let card = recovery::card(Some(&overview), local, false, None);
        assert_eq!(card.line, super::DASH);
        assert_eq!(card.button, None);
    }
    let unreadable = vault(include_bytes!(
        "../../../../../fixtures/recovery-status-desktop-v1/status.unreadable.json"
    ));
    for (engram, vault) in [
        (Read::Failed, Read::Answered(&status)),
        (Read::Answered(&overview), Read::Failed),
        (Read::Answered(&overview), Read::Answered(&unreadable)),
    ] {
        let local = LocalKey::compare(engram, vault);
        let card = recovery::card(Some(&overview), local, false, None);
        assert_eq!(
            card.line,
            "Couldn’t check whether this computer has your recovery key."
        );
        assert_eq!(card.button, Some(Button::TryAgain));
    }
    overview.recovery_key.as_mut().unwrap().id = None;
    assert_eq!(
        LocalKey::compare(Read::Answered(&overview), Read::Answered(&status)),
        LocalKey::CouldNotCheck
    );
}

#[test]
fn backup_recovery_ready_offers_the_move() {
    let ready = card(&overview("overview-recovery-move-ready"));
    assert_eq!(
        ready.line,
        "Move these backups to your recovery key. The old code then stops working."
    );
    assert_eq!(ready.button, Some(Button::Move));
    assert_eq!(recovery::MOVE, "Move to my recovery key\u{2026}");
    assert_eq!(ready.note, None);
    assert!(!ready.warn);
    // While engram waits for this computer's check, the card says so.
    let sending = recovery::card(
        Some(&overview("overview-recovery-move-ready")),
        LocalKey::NoAccountKey,
        true,
        None,
    );
    assert_eq!(sending.button, Some(Button::Move));
    assert_eq!(
        sending.note,
        Some((super::WAITING_FOR_CHECK.into(), Tone::Quiet))
    );
}

#[test]
fn backup_recovery_waiting_names_the_computers_joined() {
    let line = |names| card(&moving("waiting", names)).line;
    assert_eq!(
        line(json!(["Ada\u{2019}s Mac mini"])),
        "Moving them to your recovery key waits for Ada\u{2019}s Mac mini to update CortexKit."
    );
    assert_eq!(
        line(json!(["studio", "laptop", "mini"])),
        "Moving them to your recovery key waits for studio, laptop and mini to update CortexKit."
    );
    assert_eq!(
        line(json!([null])),
        "Moving them to your recovery key waits for another computer to update CortexKit."
    );
    assert_eq!(
        line(json!(["studio", null])),
        "Moving them to your recovery key waits for studio and another computer to update CortexKit."
    );
    assert_eq!(
        line(json!([null, null])),
        "Moving them to your recovery key waits for 2 other computers to update CortexKit."
    );
    assert_eq!(
        line(json!([])),
        "Moving them to your recovery key waits for another computer to update CortexKit."
    );
    let waiting = card(&moving("waiting", json!(["studio"])));
    assert_eq!((waiting.button, waiting.note), (None, None));
}

#[test]
fn backup_recovery_declined_offers_the_move_again_and_says_nothing_moved() {
    let declined = card(&moving("declined", json!([])));
    assert_eq!(declined.line, recovery::READY);
    assert_eq!(declined.button, Some(Button::Move));
    assert_eq!(
        declined.note,
        Some((
            "Nothing moved. Verifying it\u{2019}s you didn\u{2019}t complete.".into(),
            Tone::Quiet
        ))
    );
}

#[test]
fn backup_recovery_no_key_sends_the_person_to_sign_ins() {
    // A cloud account made before the recovery key sealed new copies: no
    // move is offered until the vault holds a key.
    let mut cloud = overview("overview-recovery-move-ready");
    cloud.recovery_move = None;
    let none = card(&cloud);
    assert_eq!(
        none.line,
        "Create a recovery key in Sign-ins & keys first, then press Move here."
    );
    assert!(none.warn);
    assert_eq!(none.button, Some(Button::OpenSignIns));
    assert_eq!(recovery::OPEN_SIGN_INS, "Open Sign-ins & keys");
    let local = card(&overview("overview-local-only"));
    assert_eq!(
        local.line,
        "Create a recovery key in Sign-ins & keys. It protects your vault."
    );
    assert!(local.warn);
    assert_eq!(local.button, Some(Button::OpenSignIns));
    let local = overview("overview-local-only");
    assert_eq!(
        LocalKey::compare(Read::Answered(&local), Read::Failed),
        LocalKey::NoAccountKey
    );
}

#[test]
fn backup_recovery_says_nothing_it_doesnt_know() {
    let dash = Card {
        line: "\u{2014}".into(),
        warn: false,
        button: None,
        note: None,
    };
    assert_eq!(recovery::card(None, LocalKey::Checking, false, None), dash);
    // engram leaves `recoveryKey` out when it can't vouch for its copy.
    let mut unvouched = overview("overview");
    unvouched.recovery_key = None;
    assert_eq!(card(&unvouched), dash);
    assert_eq!(card(&moving("migrating", json!([]))), dash);
}

#[test]
fn backup_recovery_a_press_reads_as_the_state_its_refusal_names() {
    let ready = overview("overview-recovery-move-ready");
    // readers_not_ready reads like waiting, before the overview read after
    // it answers with the names.
    let waiting = recovery::after(&refusal("readers_not_ready"));
    assert_eq!(waiting, After::Waiting);
    let card = recovery::card(Some(&ready), LocalKey::NoAccountKey, false, Some(&waiting));
    assert_eq!(
        (card.line.as_str(), card.button),
        (
            "Moving them to your recovery key waits for another computer to update CortexKit.",
            None
        )
    );
    let declined = recovery::after(&refusal("operator_declined"));
    assert_eq!(declined, After::Declined);
    let card = recovery::card(Some(&ready), LocalKey::NoAccountKey, false, Some(&declined));
    assert_eq!(card.button, Some(Button::Move));
    assert_eq!(card.note, Some((recovery::DECLINED.into(), Tone::Quiet)));
    // Any other refusal keeps the move on offer and says why in red.
    let busy = recovery::after(&refusal("recovery_move_in_progress"));
    let card = recovery::card(Some(&ready), LocalKey::NoAccountKey, false, Some(&busy));
    assert_eq!(card.button, Some(Button::Move));
    assert_eq!(
        card.note,
        Some((
            "This computer is already moving them. Wait for its check to finish.".into(),
            Tone::Danger
        ))
    );
}

#[test]
fn backup_recovery_every_refusal_of_the_move_is_worded_plainly() {
    let said = |code: &str| match recovery::after(&refusal(code)) {
        After::Said(words) => words,
        other => panic!("{code} read as {other:?}"),
    };
    for (code, words) in [
        (
            "recovery_key_missing",
            "Your vault has no recovery key yet, so nothing moved. Create it in Sign-ins & keys first.",
        ),
        (
            "recovery_key_unavailable",
            "Your vault couldn\u{2019}t use its recovery key just now, so nothing moved. Try again later.",
        ),
        (
            "recovery_move_conflict",
            "Another change to the backup keys came first, so nothing moved. Press Move again to try once more.",
        ),
        (
            "keystore_changed",
            "Another change to the backup keys came first, so nothing moved. Press Move again to try once more.",
        ),
        (
            "unavailable",
            "Backup and Restore couldn\u{2019}t finish its checks just now, so nothing moved. Try again later.",
        ),
        (
            "cloud_required",
            "Only backups kept in the cloud move to a recovery key.",
        ),
        (
            "operator_presence_unavailable",
            "Verify it\u{2019}s you couldn\u{2019}t be shown, so nothing moved.",
        ),
        (
            "operator_confirm_failed",
            "Verifying it\u{2019}s you didn\u{2019}t complete, so nothing moved.",
        ),
        (
            "not_enrolled",
            "Backups aren\u{2019}t set up for this account yet.",
        ),
        (
            "something_new",
            "Something went wrong in Backup and Restore, so nothing moved.",
        ),
    ] {
        assert_eq!(said(code), words, "{code}");
    }
    // A move whose answer was lost may have happened: pressing again is
    // safe, as engram answers an account already moved without asking.
    let lost = Failure::Unanswered {
        maybe_sent: true,
        words: "Backup and Restore didn\u{2019}t answer.".into(),
    };
    assert!(lost.may_have_landed());
    let After::Said(words) = recovery::after(&lost) else {
        panic!("a lost answer is said in words");
    };
    assert!(
        words.ends_with(
            "It may still happen; press again to check, and it won\u{2019}t happen twice."
        ),
        "{words}"
    );
}

#[test]
fn backup_out_of_credit_reads_like_not_backing_up_with_engrams_sentence() {
    for name in [
        "overview-out-of-credit",
        "overview-deleted-for-credit",
        "overview-never-funded",
    ] {
        let overview = overview(name);
        let head = head(&overview, AT + 3_600_000, Zone::Utc);
        assert_eq!(
            head.line, "Not backing up · last backup today at 08:00",
            "{name}"
        );
        assert_eq!(head.tone, Tone::Danger, "{name}");
        assert_eq!(head.notice, overview.sentence, "{name}");
        assert!(!head.paused, "{name}");
    }
    let head = head(&overview("overview-out-of-credit"), AT, Zone::Utc);
    assert_eq!(
        head.notice.as_deref(),
        Some(
            "Cloud backup is paused: add credit to your CortexKit account. Your backups are deleted on 2030-02-20 unless credit is added."
        )
    );
}
