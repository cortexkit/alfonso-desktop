//! The Recovery card's rules in each of its states, against
//! engram's pinned `engram-backup-app-v5` samples, and what each refusal of
//! the move says; and the head of an account out of credit.

use serde_json::{Value, json};

use super::recovery::{self, After, Button, Card};
use super::{Tone, head};
use crate::clock::Zone;
use crate::wire::backup::{Failure, Overview, Refusal, answer, body};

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
    recovery::card(Some(overview), false, None)
}

#[test]
fn backup_recovery_sealed_promises_nothing_that_doesnt_work_yet() {
    let sealed = card(&overview("overview"));
    assert_eq!(
        sealed.line,
        "If you lose all your computers, you will need your recovery key\u{2019}s 24 words to get these backups back. Alfonso can\u{2019}t do that yet. While one of your computers still runs, a new one can use them from there."
    );
    assert!(!sealed.warn);
    assert_eq!((sealed.button, sealed.note), (None, None));
    // A move a press left waiting doesn't hide a copy another computer moved.
    let after = recovery::card(Some(&overview("overview")), false, Some(&After::Waiting));
    assert_eq!(after.line, sealed.line);
}

#[test]
fn backup_recovery_ready_offers_the_move() {
    let ready = card(&overview("overview-recovery-move-ready"));
    assert_eq!(
        ready.line,
        "These backups are still protected by the old Backup and Restore code. Move them to your recovery key, so that you only need to keep its 24 words. The old code then stops working."
    );
    assert_eq!(ready.button, Some(Button::Move));
    assert_eq!(recovery::MOVE, "Move to my recovery key\u{2026}");
    assert_eq!(ready.note, None);
    assert!(!ready.warn);
    // While engram waits for this computer's check, the card says so.
    let sending = recovery::card(Some(&overview("overview-recovery-move-ready")), true, None);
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
        "Your vault has no recovery key yet. One recovery key will protect the vault and these backups: create it, then press Move here once."
    );
    assert!(none.warn);
    assert_eq!(none.button, Some(Button::OpenSignIns));
    assert_eq!(recovery::OPEN_SIGN_INS, "Open Sign-ins & keys");
    let local = card(&overview("overview-local-only"));
    assert_eq!(
        local.line,
        "Your vault has no recovery key yet. Create one in Sign-ins & keys; it protects the vault."
    );
    assert!(local.warn);
    assert_eq!(local.button, Some(Button::OpenSignIns));
}

#[test]
fn backup_recovery_says_nothing_it_doesnt_know() {
    let dash = Card {
        line: "\u{2014}".into(),
        warn: false,
        button: None,
        note: None,
    };
    assert_eq!(recovery::card(None, false, None), dash);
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
    let card = recovery::card(Some(&ready), false, Some(&waiting));
    assert_eq!(
        (card.line.as_str(), card.button),
        (
            "Moving them to your recovery key waits for another computer to update CortexKit.",
            None
        )
    );
    let declined = recovery::after(&refusal("operator_declined"));
    assert_eq!(declined, After::Declined);
    let card = recovery::card(Some(&ready), false, Some(&declined));
    assert_eq!(card.button, Some(Button::Move));
    assert_eq!(card.note, Some((recovery::DECLINED.into(), Tone::Quiet)));
    // Any other refusal keeps the move on offer and says why in red.
    let busy = recovery::after(&refusal("recovery_move_in_progress"));
    let card = recovery::card(Some(&ready), false, Some(&busy));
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
