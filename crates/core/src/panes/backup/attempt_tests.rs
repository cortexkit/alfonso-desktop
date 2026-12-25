//! The rules of one computer's attempt to turn on backup, without a window:
//! what a press sends, how long its key lasts, what a lost answer means, and
//! what each refusal says.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::attempt::*;
use super::setup::{Button, Setup, Start};
use super::*;
use crate::wire::Op;
use crate::wire::backup::{self as wire, Failure, Refusal, THIS_COMPUTER};

const FIFTY: Press = Press::Start(Start::TurnOn {
    quota_bytes: 50_000_000_000,
});
const TEN: Press = Press::Start(Start::TurnOn {
    quota_bytes: 10_000_000_000,
});

/// Using the account's backups with the computer `id`.
fn join_with(id: &str) -> Press {
    Press::Start(Start::Join {
        computer: id.into(),
    })
}

fn join() -> Press {
    join_with("studio")
}

fn setup(value: Value) -> Setup {
    wire::setup(value).unwrap()
}

fn state(state: &str) -> Setup {
    setup(json!({"state": state}))
}

fn keyed(state: &str, key: &str) -> Setup {
    setup(json!({"state": state, "requestKey": key}))
}

fn ended(state: &str, reason: &str, key: &str) -> Setup {
    setup(json!({"state": state, "reason": reason, "requestKey": key}))
}

/// One computer showing `setup`, with nothing pressed yet.
fn showing(setup: Setup) -> Standing {
    let mut standing = Standing::default();
    standing.notice(Some(setup));
    standing
}

fn press(standing: &mut Standing, press: Press, key: &str) -> Option<Call> {
    standing.press(press, || key.to_owned())
}

fn key_of(call: &Call) -> Option<String> {
    call.request().1["requestKey"].as_str().map(str::to_owned)
}

fn lost() -> Failure {
    wire::failure_of(CallError::OutcomeUnknown(Box::new(std::io::Error::other(
        "the answer was lost",
    ))))
}

fn refused(code: &str, detail: Option<Value>) -> Failure {
    Failure::Refused(Refusal {
        code: code.into(),
        message: "engram's own words".into(),
        detail,
    })
}

fn line(standing: &Standing) -> Option<String> {
    standing.line(None).map(|(words, _)| words)
}

fn shown(standing: &Standing) -> setup::State {
    standing.setup().unwrap().state
}

// ---- What the page knows ----

#[test]
fn backup_attempt_an_engram_without_setup_has_nothing_to_show() {
    let mut standing = Standing::default();
    assert!(!standing.notice(None));
    assert_eq!(standing.setup(), None);
    assert_eq!(standing.unfinished(), None);
    assert!(standing.notice(Some(state("off"))));
    assert!(standing.unfinished().is_some());
    assert!(!standing.notice(Some(state("off"))), "nothing changed");
}

#[test]
fn backup_attempt_an_answer_without_an_error_never_says_backup_is_on() {
    let mut standing = showing(state("off"));
    let call = press(&mut standing, FIFTY, "a").unwrap();
    assert_eq!(standing.answered(&call, Ok(keyed("setting_up", "a"))), None);
    assert_eq!(shown(&standing), setup::State::SettingUp);
    assert!(standing.unfinished().is_some());
    standing.notice(Some(state("on")));
    assert_eq!(standing.unfinished(), None);
}

#[test]
fn backup_attempt_the_first_backup_line_needs_a_turn_on_this_app_saw() {
    let overview = |more: Value| -> Overview {
        let mut value = json!({"state": "behind", "setup": {"state": "on"}});
        value
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        serde_json::from_value(value).unwrap()
    };
    let fresh = overview(json!({}));
    // Backup was on before the app looked: its usual line stands.
    assert!(!showing(state("on")).first_backup(&fresh));
    let mut standing = showing(state("setting_up"));
    standing.notice(Some(state("on")));
    assert!(standing.first_backup(&fresh));
    standing.notice(Some(state("on")));
    assert!(standing.first_backup(&fresh));
    for done in [
        json!({"lastBackupAt": 1}),
        json!({"state": "failing"}),
        json!({"paused": {"until": null}}),
    ] {
        assert!(!standing.first_backup(&overview(done)));
    }
    standing.notice(Some(state("off")));
    assert!(!standing.first_backup(&fresh));
}

// ---- The three calls ----

#[test]
fn backup_attempt_each_press_sends_its_own_call() {
    let mut standing = showing(state("off"));
    let call = press(&mut standing, FIFTY, "a").unwrap();
    assert_eq!(
        call.request(),
        (
            Op::BackupEnable,
            json!({"requestKey": "a", "quotaBytes": 50_000_000_000u64})
        )
    );
    let mut standing = showing(state("needs_approval"));
    let call = press(&mut standing, join(), "b").unwrap();
    assert_eq!(
        call.request(),
        (
            Op::BackupJoin,
            json!({"requestKey": "b", "computer": "studio"})
        )
    );
    standing.answered(&call, Ok(keyed("waiting_for_person", "b")));
    let call = press(&mut standing, Press::Cancel, "never").unwrap();
    assert_eq!(
        call.request(),
        (Op::BackupEnableCancel, json!({"requestKey": "b"}))
    );
}

#[test]
fn backup_attempt_a_press_is_one_operation_naming_the_computer_and_what_was_shown() {
    let operation = FIFTY.operation(THIS_COMPUTER);
    assert_eq!(operation, FIFTY.operation(THIS_COMPUTER));
    assert_eq!(operation.choice, "50000000000");
    assert_ne!(operation, TEN.operation(THIS_COMPUTER));
    assert_ne!(operation, FIFTY.operation("far"));
    assert_ne!(join().operation("far"), join().operation(THIS_COMPUTER));
    assert_eq!(join().operation("far").choice, "studio");
    assert_ne!(
        Press::Cancel.operation("far"),
        Press::Cancel.operation("farther")
    );
}

#[test]
fn backup_attempt_a_reply_is_applied_like_a_notice() {
    let waiting = json!({"state": "waiting_for_person", "requestKey": "a", "confirmByMs": 7});
    let mut replied = showing(state("off"));
    let call = press(&mut replied, FIFTY, "a").unwrap();
    replied.answered(&call, Ok(setup(waiting.clone())));
    let mut noticed = showing(state("off"));
    noticed.notice(Some(setup(waiting)));
    assert_eq!(replied.setup(), noticed.setup());
    assert_eq!(replied.asked(), noticed.asked());
    assert!(replied.asked());
}

#[test]
fn backup_attempt_a_reply_older_than_the_notice_before_it_changes_nothing() {
    let mut standing = showing(state("off"));
    let call = press(&mut standing, FIFTY, "a").unwrap();
    standing.notice(Some(ended("failed", "internal", "a")));
    standing.answered(&call, Ok(keyed("setting_up", "a")));
    assert_eq!(shown(&standing), setup::State::Failed);
    assert!(standing.can_press());
}

// ---- While a call is out ----

#[test]
fn backup_attempt_while_a_call_is_out_nothing_else_goes_and_its_button_says_so() {
    let label = |standing: &Standing, button| standing.label(button, None);
    for (from, sent, button, words) in [
        ("off", FIFTY, Button::TurnOn, "Turning on…"),
        ("failed", FIFTY, Button::TryAgain, "Turning on…"),
        ("needs_approval", join(), Button::UseBackups, "Asking…"),
        ("setting_up", Press::Cancel, Button::Cancel, "Cancelling…"),
    ] {
        let mut standing = showing(state(from));
        assert!(standing.can_press());
        assert_eq!(label(&standing, button), button.label(None));
        let call = press(&mut standing, sent, "a").unwrap();
        assert!(!standing.can_press(), "{from}");
        assert_eq!(label(&standing, button), words);
        assert_eq!(
            label(&standing, Button::UnknownComputer),
            Button::UnknownComputer.label(None)
        );
        for again in [FIFTY, join(), Press::Cancel] {
            assert_eq!(press(&mut standing, again, "b"), None, "{from}");
        }
        standing.answered(&call, Err(refused("busy", None)));
        assert!(standing.can_press());
        assert_eq!(label(&standing, button), button.label(None));
    }
}

// ---- The key ----

#[test]
fn backup_attempt_a_lost_answer_reads_the_overview_once_and_its_state_counts() {
    let mut standing = showing(state("off"));
    let call = press(&mut standing, FIFTY, "a").unwrap();
    let read = standing.answered(&call, Err(lost()));
    assert!(read.is_some(), "the overview is read");
    assert_eq!(line(&standing).as_deref(), Some(CHECKING));
    assert!(!standing.can_press());
    assert_eq!(standing.label(Button::TurnOn, None), "Turn on backup");
    // The call's answer can't come a second time.
    assert_eq!(standing.answered(&call, Err(lost())), None);
    standing.read(read.unwrap(), Ok(Some(keyed("setting_up", "a"))));
    assert_eq!(shown(&standing), setup::State::SettingUp);
    assert_eq!(line(&standing), None);
    assert!(standing.can_press());
}

#[test]
fn backup_attempt_after_a_lost_answer_that_started_nothing_a_press_carries_the_same_key() {
    for nothing in [state("off"), ended("off", "declined", "an earlier one")] {
        let mut standing = showing(nothing.clone());
        let first = press(&mut standing, FIFTY, "a").unwrap();
        let read = standing.answered(&first, Err(lost())).unwrap();
        standing.read(read, Ok(Some(nothing)));
        assert!(standing.can_press(), "the button is back");
        assert_eq!(line(&standing), None);
        let second = press(&mut standing, FIFTY, "b").unwrap();
        assert_eq!(second.request(), first.request());
    }
}

#[test]
fn backup_attempt_an_unreadable_answer_may_have_started_it_too() {
    let mut standing = showing(state("off"));
    let call = press(&mut standing, FIFTY, "a").unwrap();
    assert!(standing.answered(&call, Err(Failure::Unreadable)).is_some());
    assert_eq!(line(&standing).as_deref(), Some(CHECKING));
}

#[test]
fn backup_attempt_a_request_that_never_left_reads_nothing_and_keeps_its_key() {
    let mut standing = showing(state("off"));
    let call = press(&mut standing, FIFTY, "a").unwrap();
    let unsent = Failure::Unanswered {
        maybe_sent: false,
        words: String::new(),
    };
    assert_eq!(standing.answered(&call, Err(unsent)), None);
    assert_eq!(
        line(&standing).as_deref(),
        Some("It didn’t work. Try again in a minute.")
    );
    let again = press(&mut standing, FIFTY, "b").unwrap();
    assert_eq!(key_of(&again).as_deref(), Some("a"));
    assert_eq!(line(&standing), None, "a new press puts the line away");
}

#[test]
fn backup_attempt_a_read_that_fails_gives_the_button_back_with_the_same_key() {
    let mut standing = showing(state("off"));
    let call = press(&mut standing, FIFTY, "a").unwrap();
    let read = standing.answered(&call, Err(lost())).unwrap();
    standing.read(read, Err(lost()));
    assert!(standing.can_press());
    assert!(line(&standing).is_some());
    let again = press(&mut standing, FIFTY, "b").unwrap();
    assert_eq!(key_of(&again).as_deref(), Some("a"));
}

#[test]
fn backup_attempt_a_notice_can_settle_a_lost_answer_before_the_read_does() {
    let mut standing = showing(state("off"));
    let call = press(&mut standing, FIFTY, "a").unwrap();
    let read = standing.answered(&call, Err(lost())).unwrap();
    // A notice from before the call says nothing about it.
    standing.notice(Some(state("off")));
    assert_eq!(line(&standing).as_deref(), Some(CHECKING));
    standing.notice(Some(keyed("waiting_for_person", "a")));
    assert_eq!(line(&standing), None);
    assert!(standing.can_press());
    // The read's older state no longer finds a call to settle.
    let cancel = press(&mut standing, Press::Cancel, "never").unwrap();
    standing.read(read, Ok(Some(keyed("waiting_for_person", "a"))));
    assert!(!standing.can_press(), "the cancel is still out");
    standing.answered(&cancel, Ok(ended("off", "cancelled", "a")));
    assert!(standing.can_press());
}

#[test]
fn backup_attempt_every_end_gets_a_new_key() {
    let starts = |start: Press, end: Setup| {
        let mut standing = showing(end.clone());
        let first = press(&mut standing, start.clone(), "a").unwrap();
        standing.answered(&first, Ok(keyed("setting_up", "a")));
        standing.notice(Some(end));
        key_of(&press(&mut standing, start, "b").unwrap())
    };
    for reason in [
        "declined",
        "timed_out",
        "nobody_can_confirm",
        "cancelled",
        "interrupted",
    ] {
        let end = ended("off", reason, "a");
        assert_eq!(starts(FIFTY, end).as_deref(), Some("b"), "{reason}");
    }
    for reason in ["internal", "cloud_unavailable", "update_required"] {
        let end = ended("failed", reason, "a");
        assert_eq!(starts(FIFTY, end).as_deref(), Some("b"), "{reason}");
    }
    for reason in ["declined", "timed_out", "cancelled", "not_paired"] {
        let end = ended("needs_approval", reason, "a");
        assert_eq!(starts(join(), end).as_deref(), Some("b"), "{reason}");
    }
    // A state that asks for something first ended the attempt as well.
    let end = keyed("needs_recovery_key", "a");
    assert_eq!(starts(FIFTY, end).as_deref(), Some("b"));
}

#[test]
fn backup_attempt_another_limit_or_another_start_gets_a_new_key() {
    let mut standing = showing(state("off"));
    let first = press(&mut standing, FIFTY, "a").unwrap();
    let read = standing.answered(&first, Err(lost())).unwrap();
    standing.read(read, Ok(Some(state("off"))));
    let other = press(&mut standing, TEN, "b").unwrap();
    assert_eq!(key_of(&other).as_deref(), Some("b"));
    standing.answered(&other, Err(refused("busy", None)));
    let join = press(&mut standing, join(), "c").unwrap();
    assert_eq!(key_of(&join).as_deref(), Some("c"));
}

// ---- Cancel ----

#[test]
fn backup_attempt_cancel_names_no_key_for_a_setup_started_elsewhere() {
    let mut standing = showing(keyed("waiting_for_person", "from the phone"));
    let call = press(&mut standing, Press::Cancel, "never").unwrap();
    assert_eq!(call.request(), (Op::BackupEnableCancel, json!({})));
    // The same once this app's own attempt gave way to that one.
    let mut standing = showing(state("off"));
    let call = press(&mut standing, FIFTY, "a").unwrap();
    let running = json!({"setup": {"state": "setting_up", "requestKey": "from the phone"}});
    standing.answered(&call, Err(refused("already_running", Some(running))));
    let cancel = press(&mut standing, Press::Cancel, "never").unwrap();
    assert_eq!(cancel.request(), (Op::BackupEnableCancel, json!({})));
}

#[test]
fn backup_attempt_a_lost_cancel_is_settled_by_the_overview_and_never_repeated() {
    let mut standing = showing(keyed("waiting_for_person", "a"));
    let call = press(&mut standing, Press::Cancel, "never").unwrap();
    let read = standing.answered(&call, Err(lost())).unwrap();
    assert_eq!(standing.label(Button::Cancel, None), "Cancelling…");
    assert_eq!(line(&standing), None);
    standing.read(read, Ok(Some(keyed("waiting_for_person", "a"))));
    assert!(standing.can_press(), "it still runs, so Cancel is back");
    assert_eq!(standing.label(Button::Cancel, None), "Cancel");
}

// ---- Refusals ----

#[test]
fn backup_attempt_already_running_and_too_late_show_the_services_own_setup() {
    for (code, from, sent) in [
        ("already_running", "off", FIFTY),
        ("too_late", "waiting_for_person", Press::Cancel),
    ] {
        let mut standing = showing(state(from));
        let call = press(&mut standing, sent, "a").unwrap();
        let detail = json!({
            "message": "engram's own words",
            "setup": {"state": "setting_up", "requestKey": "running", "quotaBytes": 1},
        });
        assert_eq!(
            standing.answered(&call, Err(refused(code, Some(detail)))),
            None
        );
        let setup = standing.setup().unwrap();
        assert_eq!(setup.request_key.as_deref(), Some("running"), "{code}");
        assert_eq!(setup.state, setup::State::SettingUp, "{code}");
        assert_eq!(line(&standing), None, "{code}");
        assert!(standing.can_press());
    }
}

#[test]
fn backup_attempt_each_refusal_says_its_line_and_leaves_the_state() {
    let after = |computers: Value, code: &str, name: Option<&str>| {
        let mut standing = showing(setup(json!({
            "state": "needs_approval", "computers": computers,
        })));
        let before = standing.setup().cloned();
        let call = press(&mut standing, join(), "a").unwrap();
        // engram's own list is missing from this refusal's setup, so it
        // doesn't replace the one shown.
        let detail = json!({"setup": {"state": "needs_approval"}});
        assert_eq!(
            standing.answered(&call, Err(refused(code, Some(detail)))),
            None
        );
        assert_eq!(standing.setup().cloned(), before);
        let (words, tone) = standing.line(name).unwrap();
        assert_eq!(tone, Tone::Quiet);
        words
    };
    let studio = json!({"id": "1", "name": "Studio", "state": "ready"});
    let mini = json!({"id": "2", "name": "Mini", "state": "ready"});
    let one = json!([studio.clone()]);
    for (computers, code, name, words) in [
        (
            one.clone(),
            "computer_away",
            None,
            "Studio isn’t answering right now. Nothing changed.",
        ),
        (
            json!([studio, mini]),
            "computer_away",
            None,
            "None of your other computers is answering right now. Nothing changed.",
        ),
        (
            json!([{"id": "1", "state": "ready"}]),
            "computer_away",
            None,
            "None of your other computers is answering right now. Nothing changed.",
        ),
        (
            one.clone(),
            "busy",
            None,
            "A restore is running on this computer. Try again when it’s done.",
        ),
        (
            one.clone(),
            "busy",
            Some("Laptop"),
            "A restore is running on Laptop. Try again when it’s done.",
        ),
        (
            one.clone(),
            "local_only_enrollment",
            None,
            "This computer already has a backup of its own, without the cloud. It can’t be turned on here yet.",
        ),
        (
            one.clone(),
            "operator_carrier_required",
            None,
            "CortexKit can verify the installed copy of Alfonso. Open that copy to continue.",
        ),
        (
            one.clone(),
            "no_storage",
            None,
            "It didn’t work. Try again in a minute.",
        ),
        (
            one.clone(),
            "internal",
            None,
            "It didn’t work. Try again in a minute.",
        ),
        (
            one,
            "a_code_from_tomorrow",
            None,
            "It didn’t work. Try again in a minute.",
        ),
    ] {
        assert_eq!(after(computers, code, name), words, "{code}");
    }
}

#[test]
fn backup_attempt_our_own_faults_take_a_new_key_and_read_the_overview() {
    for code in ["invalid_request", "request_key_reused", "not_ready"] {
        let mut standing = showing(state("needs_approval"));
        let call = press(&mut standing, join(), "a").unwrap();
        let detail = json!({"setup": {"state": "needs_account"}});
        let read = standing.answered(&call, Err(refused(code, Some(detail))));
        assert!(read.is_some(), "{code}");
        assert_eq!(
            line(&standing).as_deref(),
            Some("It didn’t work. Try again in a minute."),
            "{code}"
        );
        assert!(standing.can_press(), "{code}");
        let again = press(&mut standing, join(), "b").unwrap();
        assert_eq!(key_of(&again).as_deref(), Some("b"), "{code}");
        // The read of the first press doesn't settle the second.
        standing.read(read.unwrap(), Ok(Some(state("needs_account"))));
        assert!(!standing.can_press(), "{code}");
        assert_eq!(shown(&standing), setup::State::NeedsAccount);
    }
}

#[test]
fn backup_attempt_a_refusals_line_goes_when_the_state_moves_on() {
    let mut standing = showing(state("needs_approval"));
    let call = press(&mut standing, join(), "a").unwrap();
    standing.answered(&call, Err(refused("computer_away", None)));
    standing.notice(Some(setup(json!({
        "state": "needs_approval", "computers": [],
    }))));
    assert!(line(&standing).is_some(), "the same state, with its list");
    standing.notice(Some(keyed("setting_up", "from the phone")));
    assert_eq!(line(&standing), None);
}

#[test]
fn backup_attempt_cancel_goes_away_once_the_person_was_asked() {
    let mut standing = showing(keyed("setting_up", "a"));
    assert!(!standing.asked());
    standing.notice(Some(keyed("waiting_for_person", "a")));
    standing.notice(Some(keyed("setting_up", "a")));
    assert!(standing.asked());
    // Another attempt starts with Cancel again.
    standing.notice(Some(keyed("setting_up", "b")));
    assert!(!standing.asked());
}

// ---- Which computer is asked ----

fn computers(ready: &[&str]) -> Value {
    ready
        .iter()
        .map(|id| json!({"id": id, "name": id, "state": "ready"}))
        .collect()
}

/// A removed computer whose list is `ready`, with nothing pressed yet.
fn removed(ready: &[&str]) -> Standing {
    showing(setup(
        json!({"state": "removed", "computers": computers(ready)}),
    ))
}

/// One attempt with the computer the card names, which ends because the two
/// disagree. Gives the computer that was asked.
fn disagree(standing: &mut Standing, key: &str, ready: &[&str]) -> String {
    let asked = standing.helper().unwrap().to_owned();
    let call = press(standing, join_with(&asked), key).unwrap();
    standing.answered(&call, Ok(keyed("setting_up", key)));
    standing.notice(Some(ended("removed", "computers_disagree", key)));
    assert_eq!(standing.helper(), None, "the list is an old one");
    assert!(
        standing.setup().unwrap().computers.is_some(),
        "the old list stays on the page"
    );
    standing.notice(Some(setup(json!({
        "state": "removed", "reason": "computers_disagree", "requestKey": key,
        "computers": computers(ready),
    }))));
    asked
}

#[test]
fn backup_attempt_after_a_disagreement_asks_the_next_computer_and_then_the_first_again() {
    let ready = ["home", "work"];
    let mut standing = removed(&ready);
    assert_eq!(disagree(&mut standing, "a", &ready), "home");
    assert_eq!(disagree(&mut standing, "b", &ready), "work");
    assert_eq!(disagree(&mut standing, "c", &ready), "home");
    assert_eq!(standing.helper(), Some("work"));
    // An attempt that ends for another reason tells nothing about the two.
    let call = press(&mut standing, join_with("work"), "d").unwrap();
    standing.answered(&call, Ok(ended("removed", "declined", "d")));
    assert_eq!(standing.known().disagreed, ["work", "home"]);
    // Once this computer is in the backup, all of it is forgotten.
    standing.notice(Some(state("on")));
    assert!(standing.known().disagreed.is_empty());
    standing.notice(Some(state("removed")));
    assert_eq!(standing.setup().unwrap().computers, None);
}

#[test]
fn backup_attempt_a_disagreement_of_another_attempt_marks_no_computer() {
    let mut standing = removed(&["home", "work"]);
    let call = press(&mut standing, join_with("home"), "a").unwrap();
    // The watch still shows how an earlier attempt ended.
    standing.notice(Some(ended("removed", "computers_disagree", "earlier")));
    assert!(standing.known().disagreed.is_empty());
    standing.answered(&call, Ok(keyed("setting_up", "a")));
    assert!(standing.known().disagreed.is_empty());
}

#[test]
fn backup_attempt_a_press_after_a_lost_answer_asks_the_same_computer_under_the_same_key() {
    let mut standing = removed(&["home", "work"]);
    let call = press(&mut standing, join_with("home"), "a").unwrap();
    let read = standing.answered(&call, Err(lost())).unwrap();
    // Another computer is first in the list by now.
    let now = json!({"state": "removed", "computers": computers(&["work", "home"])});
    standing.read(read, Ok(Some(setup(now))));
    let again = standing.helper().unwrap().to_owned();
    assert_eq!(again, "home");
    let second = press(&mut standing, join_with(&again), "b").unwrap();
    assert_eq!(second.request(), call.request());
}
