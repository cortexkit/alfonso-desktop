//! The permission review's footer for first-use setup, drawn by the app's
//! own dialog from the grant driver's states: its words in order, the mark
//! of this computer's check, spoken labels, notes and number keys. A typed
//! confirmation of setup acts only while the footer shows it whole: a
//! Confirm checked before a resize or a cover starts nothing, and a freshly
//! painted one works.

use rune::ElementInfo;

use super::*;
use crate::screen_tests::physical_return;
use crate::source::approval_key::card_demand::integration::grant_answers::{
    assisted, keys as keyboard,
};

const FOOT: &str = "approval-foot";
const ACTION: &str = "permission-setup-action";
const CANCEL_KEY: &str = "permission-setup-cancel";
const NOTE: &str = "permission-setup-note";
const LATER_KEY: &str = "permission-later";
const CHALLENGE_KEY: &str = "permission-challenge";
const MARK: &str = "permission-check-mark";
const LATER: &str = "A listed computer may apply this approval later without asking again.";
const CANNOT_FIT: &str = "This computer can\u{2019}t show the whole request when you verify it\u{2019}s you. Use another device to approve it.";

/// Every element drawn inside the element keyed `key`, that one included.
pub(super) fn inside(w: &Window, key: &str) -> Vec<ElementInfo> {
    w.rt.elements()
        .into_iter()
        .filter(|element| !element.exiting && element.path.split('/').any(|part| part == key))
        .collect()
}

pub(super) fn element(w: &Window, key: &str) -> Option<ElementInfo> {
    w.rt.elements()
        .into_iter()
        .find(|element| !element.exiting && element.key.as_deref() == Some(key))
}

/// Every word the footer shows, in drawn order. On Linux it also keeps room
/// for a longer line with that line's own words, which nobody sees or hears.
pub(super) fn footer_words(w: &Window) -> Vec<String> {
    inside(w, FOOT)
        .into_iter()
        .filter(|element| {
            element.opacity > 0.
                || element.text.as_deref() != Some(alfonso_core::panes::computer_check::WAITING)
        })
        .filter_map(|element| element.text)
        .collect()
}

/// `words` followed by the warning that ends the footer of a review for
/// two or more computers, if the review's checked list names that many.
fn expected(w: &Window, words: &[&str]) -> Vec<String> {
    let computers = w.state().data.approvals.cards[ID]
        .grant_review()
        .expect("a checked review")
        .records()[0]
        .card()
        .computers
        .len();
    words
        .iter()
        .copied()
        .chain((computers >= 2).then_some(LATER))
        .map(str::to_owned)
        .collect()
}

/// How a screen reader says the control keyed `key`, whether it takes
/// focus and presses, and its role.
pub(super) fn said(w: &Window, key: &str) -> (String, bool, &'static str) {
    let control = element(w, key).unwrap_or_else(|| panic!("{key} is drawn"));
    (
        control.label.unwrap_or_default(),
        control.focusable && !control.disabled,
        control.role,
    )
}

/// The setup note's words, spoken label and whether it is a warning.
fn note(w: &Window) -> Option<(String, String, bool)> {
    let line = element(w, NOTE)?;
    let words = inside(w, NOTE)
        .into_iter()
        .find_map(|element| Some((element.text?, element.text_color?)))?;
    let warning = words.1 == w.state().palette.page_warning;
    assert!(
        warning || words.1 == w.state().palette.ink_2,
        "the note is neither neutral nor a warning"
    );
    Some((words.0, line.label.unwrap_or_default(), warning))
}

fn neutral(words: &str) -> Option<(String, String, bool)> {
    Some((words.into(), words.into(), false))
}

fn warning(words: &str) -> Option<(String, String, bool)> {
    Some((words.into(), format!("Warning: {words}"), true))
}

/// The footer painted `action` (none for Cancel) under the driver's current
/// setup binding.
fn painted(action: Option<RowAction>) -> impl Fn(&App) -> bool {
    move |s| input::button_key(s, action).is_some()
}

/// The warning that ends a review for two or more computers is the last
/// line of the footer, once, and says itself as a warning.
pub(super) fn assert_later_last(w: &Window) {
    let words = footer_words(w);
    let shown = words.iter().filter(|line| *line == LATER).count();
    if expected(w, &[]).is_empty() {
        assert_eq!(shown, 0, "a review for one computer has no such warning");
        return;
    }
    assert_eq!(shown, 1);
    assert_eq!(words.last().map(String::as_str), Some(LATER));
    assert_eq!(
        element(w, LATER_KEY).and_then(|line| line.label),
        Some(format!("Warning: {LATER}"))
    );
}

#[test]
fn local_setup_footer_offers_set_up_then_shows_progress_and_a_whole_typed_confirmation() {
    let runtime = daemon_runtime();
    let mut w = input::window();
    let mut daemon = Daemon::install(&mut w, &runtime);
    local_off(&mut w);
    w.until("Set up approvals painted", painted(Some(RowAction::SetUp)));
    assert_eq!(
        footer_words(&w),
        expected(
            &w,
            &[
                "YOUR ANSWER",
                "Set up approvals",
                "Verify it\u{2019}s you",
                "1",
                "Decline",
                "2",
                "Set up approvals on this computer first. You\u{2019}ll still need to choose Allow.",
            ]
        )
    );
    assert_eq!(
        said(&w, ACTION),
        (
            "Set up approvals, then verify it\u{2019}s you, 1".into(),
            true,
            "button"
        )
    );
    assert_eq!(
        said(&w, "permission-answer-2"),
        ("Decline, 2".into(), true, "button")
    );
    assert!(element(&w, "permission-answer-1").is_none(), "no Allow yet");
    assert!(
        element(&w, MARK).is_some(),
        "Set up carries the check's mark"
    );
    assert_eq!(
        note(&w),
        neutral(
            "Set up approvals on this computer first. You\u{2019}ll still need to choose Allow."
        )
    );
    assert_later_last(&w);

    let _ = crate::gate::take_authorized();
    press_setup(&mut w, Some(RowAction::SetUp));
    w.until("setup under way", |s| setup(s) == Some(Setup::SettingUp));
    w.rt.frame(0.);
    assert_eq!(
        footer_words(&w),
        expected(
            &w,
            &[
                "YOUR ANSWER",
                "Setting up\u{2026}",
                "Decline",
                "2",
                "Verify it\u{2019}s you to finish setup."
            ]
        )
    );
    assert_eq!(
        said(&w, ACTION),
        (
            "Set up approvals, Setting up\u{2026}".into(),
            false,
            "button"
        )
    );
    assert_eq!(note(&w), neutral("Verify it\u{2019}s you to finish setup."));
    // The inert line takes no number key.
    let calls = daemon.calls();
    keyboard::physical_number(&mut w, '1');
    idle(&mut w);
    assert_eq!(daemon.calls(), calls);

    daemon.release();
    w.until(
        "the whole typed confirmation and its Confirm",
        input::confirm_painted,
    );
    assert_eq!(
        footer_words(&w),
        expected(
            &w,
            &[
                "YOUR ANSWER",
                CHALLENGE,
                "Confirm",
                "1",
                "Cancel",
                "Decline",
                "2"
            ]
        )
    );
    assert!(element(&w, MARK).is_none(), "Confirm carries no check mark");
    assert_eq!(said(&w, ACTION), ("Confirm, 1".into(), true, "button"));
    assert_eq!(said(&w, CANCEL_KEY), ("Cancel".into(), true, "button"));
    assert_eq!(
        said(&w, "permission-answer-2"),
        ("Decline, 2".into(), true, "button")
    );
    assert_eq!(note(&w), None);
    // The confirmation stands whole right above the answers, in the pinned
    // footer.
    let block = element(&w, CHALLENGE_KEY).expect("the confirmation");
    let foot = element(&w, FOOT).expect("the footer");
    assert!(
        !foot
            .path
            .split('/')
            .any(|part| part == "approval-card-scroll")
    );
    assert!(
        block
            .rect
            .iter()
            .zip(block.visible)
            .all(|(whole, shown)| (whole - shown).abs() <= 0.5),
        "the confirmation is cut: {:?} of {:?}",
        block.visible,
        block.rect
    );
    let confirm = element(&w, ACTION).unwrap();
    assert!(block.rect[1] + block.rect[3] <= confirm.rect[1]);
    assert_later_last(&w);

    // Tab and Return reach Cancel, which withdraws the confirmation and
    // writes nothing.
    keyboard::tab_to(&mut w, CANCEL_KEY);
    physical_return(&mut w.rt);
    w.until("Cancel withdraws the confirmation", |s| {
        keys(s).registration.local_confirmation().is_none()
    });
    idle(&mut w);
    assert_eq!(
        crate::gate::take_authorized().len(),
        1,
        "only Set up passed"
    );
    assert_eq!(
        daemon.calls().iter().filter(|op| *op == REGISTER).count(),
        1
    );
}

#[test]
fn paired_setup_footer_names_the_filing_computer_and_each_status() {
    let runtime = daemon_runtime();
    let mut w = input::window();
    let _daemon = Daemon::install(&mut w, &runtime);
    let there = recorder();
    paired_off(&mut w, &there);
    w.until("Set up approvals painted", painted(Some(RowAction::SetUp)));
    let name = w.state().data.approval_computer_name(A);
    let first =
        format!("Set up approvals for {name} first. You\u{2019}ll still need to choose Allow.");
    assert_eq!(
        footer_words(&w),
        expected(
            &w,
            &[
                "YOUR ANSWER",
                "Set up approvals",
                "Verify it\u{2019}s you",
                "1",
                "Decline",
                "2",
                first.as_str()
            ]
        )
    );
    assert_eq!(note(&w), neutral(&first));
    assert_later_last(&w);

    // A failed read offers only the read-only Check again, with no mark.
    there.replace_with_refusal(PAIRED, json!({}), REFUSAL);
    w.rt.update(|s, _| assert!(refresh(s, Some(A), false)));
    w.until("Check again painted", painted(Some(RowAction::CheckAgain)));
    assert_eq!(
        footer_words(&w),
        expected(
            &w,
            &[
                "YOUR ANSWER",
                "Check again",
                "1",
                "Decline",
                "2",
                "Couldn\u{2019}t check approval setup."
            ]
        )
    );
    assert_eq!(said(&w, ACTION), ("Check again, 1".into(), true, "button"));
    assert!(element(&w, MARK).is_none());
    assert_eq!(note(&w), warning("Couldn\u{2019}t check approval setup."));
    assert_later_last(&w);

    // The same key lost its permission approvals there: Set up again.
    there.replace_reply_when(PAIRED, json!({}), &lost(&w.approval));
    w.rt.update(|s, _| assert!(refresh(s, Some(A), true)));
    w.until("Set up again painted", painted(Some(RowAction::SetUpAgain)));
    let lost_words =
        format!("On for other approvals. Set up again to approve permissions on {name}.");
    assert_eq!(
        footer_words(&w),
        expected(
            &w,
            &[
                "YOUR ANSWER",
                "Set up again",
                "Verify it\u{2019}s you",
                "1",
                "Decline",
                "2",
                lost_words.as_str()
            ]
        )
    );
    assert_eq!(
        said(&w, ACTION),
        (
            "Set up again, then verify it\u{2019}s you, 1".into(),
            true,
            "button"
        )
    );
    assert_eq!(note(&w), warning(&lost_words));
    assert_later_last(&w);
    assert!(writes(&there).is_empty());
}

#[test]
fn an_oversized_review_footer_offers_only_decline_with_the_cannot_fit_warning() {
    let (mut w, a, _) = Window::paired(false);
    let body = super::super::too_wide();
    w.rt.update(|s, _| assert_eq!(list_reply(s, Some(A), &body), ID));
    w.open(ID);
    w.until("the oversized review is held", |s| {
        setup(s) == Some(Setup::CannotFit)
    });
    w.rt.frame(0.);
    assert_eq!(
        footer_words(&w),
        expected(&w, &["YOUR ANSWER", "Decline", "2", CANNOT_FIT])
    );
    assert_eq!(note(&w), warning(CANNOT_FIT));
    assert!(element(&w, ACTION).is_none());
    assert!(element(&w, "permission-status").is_none());
    assert_later_last(&w);
    assert_read_only_transcript(&a, 0);
}

/// A local review waiting for its typed confirmation, with Confirm painted
/// and the store's key the one the daemon will report once confirmed.
fn typed_waiting(runtime: &tokio::runtime::Runtime) -> (Window, Daemon) {
    let mut w = input::window();
    let (_, opener) = reset_store(&mut w, false);
    let mut daemon = Daemon::install(&mut w, runtime);
    local_off(&mut w);
    assisted::checking(&mut w, None);
    press_setup(&mut w, Some(RowAction::SetUp));
    w.until("the first local registration", |_| {
        daemon.calls().contains(&REGISTER.into())
    });
    daemon.release();
    w.until("Confirm painted", input::confirm_painted);
    daemon.record.lock().unwrap().fingerprint = Some(fingerprint(&opener));
    let _ = crate::gate::take_authorized();
    (w, daemon)
}

/// Runs the window past the gate's dwell, as an admitted check would need.
fn past_dwell(w: &mut Window) {
    w.rt.frame(0.6);
    idle(w);
}

#[test]
fn a_confirm_checked_before_a_resize_starts_nothing_and_a_freshly_painted_one_works() {
    let runtime = daemon_runtime();
    let (mut w, daemon) = typed_waiting(&runtime);
    let before = daemon.calls();
    let painted_before = input::paint(w.state(), Some(RowAction::Confirm));
    assisted::assisted(&mut w, ACTION);
    assert_eq!(assisted::recorder(&w).asks.len(), 1);

    // Too short a window to show the confirmation whole: Confirm, its key
    // and the confirmation leave, Cancel and Decline stay, and the footer
    // says why.
    w.rt.set_viewport((1200., 360.), 1.);
    w.until("Confirm left out", |s| {
        input::button_key(s, Some(RowAction::Confirm)).is_none()
            && input::button_key(s, None).is_some()
    });
    w.rt.frame(0.);
    assert!(element(&w, CHALLENGE_KEY).is_none(), "no part of it shows");
    assert_eq!(note(&w), warning(CANNOT_FIT));
    // A resize also makes the window's gate wait again. Let it settle, so
    // only the footer's paint stands between the check and a send.
    settle_gate(&mut w);
    // The check may already have ended once its Confirm left; either way
    // its answer starts nothing.
    let _ = assisted::answer(&mut w, 0, assisted::confirmed());
    past_dwell(&mut w);
    keyboard::physical_number(&mut w, '1');
    past_dwell(&mut w);
    assert_eq!(
        daemon.calls(),
        before,
        "an undisplayed confirmation was sent"
    );
    assert!(crate::gate::take_authorized().is_empty());
    assert!(waiting(w.state()), "the confirmation still waits");

    // Shown whole again, Confirm is painted afresh; only a new press acts.
    w.rt.set_viewport((1200., 900.), 1.);
    w.until("Confirm painted again", input::confirm_painted);
    settle_gate(&mut w);
    assert_ne!(
        input::paint(w.state(), Some(RowAction::Confirm)),
        painted_before
    );
    // The person's own press on the freshly painted Confirm acts, once.
    press_setup(&mut w, Some(RowAction::Confirm));
    w.until("the fresh Confirm registers", |_| {
        daemon.calls().iter().filter(|op| *op == REGISTER).count() == 2
    });
    w.until("a fresh Allow in the same review", allow);
    assert_eq!(crate::gate::take_authorized().len(), 1);
    assert_eq!(assisted::recorder(&w).asks.len(), 1, "no second check");
}

#[test]
fn a_confirm_captured_before_a_repaint_opens_no_check_and_a_fresh_one_works() {
    let runtime = daemon_runtime();
    let (mut w, daemon) = typed_waiting(&runtime);
    let before = daemon.calls();
    let stale = first_control(&mut w, Some(RowAction::Confirm));
    let painted_before = input::paint(w.state(), Some(RowAction::Confirm));
    // Shrunk and grown back, the footer drew Confirm again under the same
    // setup binding and a new paint revision.
    w.rt.set_viewport((1200., 360.), 1.);
    w.until("Confirm left out", |s| {
        input::button_key(s, Some(RowAction::Confirm)).is_none()
    });
    w.rt.set_viewport((1200., 900.), 1.);
    w.until("Confirm painted again", input::confirm_painted);
    assert_ne!(
        input::paint(w.state(), Some(RowAction::Confirm)),
        painted_before
    );
    settle_gate(&mut w);
    w.rt.update(|s, tx| stale.press(s, tx));
    past_dwell(&mut w);
    assert!(
        assisted::recorder(&w).asks.is_empty(),
        "a Confirm painted before opened a check"
    );
    assert_eq!(daemon.calls(), before);
    assert!(crate::gate::take_authorized().is_empty());

    press_setup(&mut w, Some(RowAction::Confirm));
    w.until("the freshly painted Confirm registers", |_| {
        daemon.calls().iter().filter(|op| *op == REGISTER).count() == 2
    });
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

#[test]
fn a_confirm_checked_before_a_cover_starts_nothing_after_the_reveal() {
    let runtime = daemon_runtime();
    let (mut w, daemon) = typed_waiting(&runtime);
    let before = daemon.calls();
    assisted::assisted(&mut w, ACTION);
    assert_eq!(assisted::recorder(&w).asks.len(), 1);
    w.cover();
    w.rt.frame(0.);
    w.close();
    w.until("the same confirmation revealed", input::confirm_painted);
    // The check finishing after the reveal confirms a control that is gone.
    let _ = assisted::answer(&mut w, 0, assisted::confirmed());
    past_dwell(&mut w);
    assert_eq!(daemon.calls(), before);
    assert!(crate::gate::take_authorized().is_empty());

    assisted::assisted(&mut w, ACTION);
    assert_eq!(assisted::recorder(&w).asks.len(), 2);
    assert!(assisted::answer(&mut w, 1, assisted::confirmed()));
    w.rt.frame(0.6);
    w.until("the revealed Confirm registers on a fresh press", |_| {
        daemon.calls().iter().filter(|op| *op == REGISTER).count() == 2
    });
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

#[test]
fn a_typed_confirmation_that_cannot_fit_keeps_cancel_and_decline_only() {
    let runtime = daemon_runtime();
    let mut w = input::window();
    let mut daemon = Daemon::install(&mut w, &runtime);
    local_off(&mut w);
    press_setup(&mut w, Some(RowAction::SetUp));
    w.until("the first local registration", |_| {
        daemon.calls().contains(&REGISTER.into())
    });
    w.rt.set_viewport((1200., 360.), 1.);
    daemon.release();
    w.until("Cancel without Confirm", |s| {
        waiting(s)
            && input::button_key(s, None).is_some()
            && input::button_key(s, Some(RowAction::Confirm)).is_none()
    });
    for _ in 0..3 {
        w.rt.frame(0.);
    }
    assert!(input::button_key(w.state(), Some(RowAction::Confirm)).is_none());
    assert_eq!(
        footer_words(&w),
        expected(&w, &["YOUR ANSWER", "Cancel", "Decline", "2", CANNOT_FIT])
    );
    assert_eq!(note(&w), warning(CANNOT_FIT));
    let calls = daemon.calls();
    settle_gate(&mut w);
    keyboard::physical_number(&mut w, '1');
    idle(&mut w);
    assert_eq!(
        daemon.calls(),
        calls,
        "key 1 confirmed an unshown challenge"
    );
    keyboard::tab_to(&mut w, CANCEL_KEY);
    physical_return(&mut w.rt);
    w.until("Cancel still works", |s| {
        keys(s).registration.local_confirmation().is_none()
    });
}

/// A served review from the producer's examples, listed under [`ID`].
pub(super) fn served_case(case: &str) -> Value {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../../../../../../fixtures/grant-card-v2.3/cases.json"
    ))
    .unwrap();
    let mut record = vectors["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|served| served["case"] == case)
        .unwrap()["get"]["reply"]["result"]
        .clone();
    record["elicitationId"] = json!(ID);
    record
}

/// The served review of 37 permissions already given, on two computers,
/// listed under [`ID`].
fn for_two_computers() -> Value {
    served_case("keep-existing-37-rows")
}

#[test]
fn a_review_for_two_computers_ends_every_footer_with_the_later_warning() {
    let runtime = daemon_runtime();
    let mut w = input::window();
    let _daemon = Daemon::install(&mut w, &runtime);
    let there = recorder();
    there.reply(PAIRED, off());
    w.rt.update(|s, _| links(s, &there, None));
    w.until("ordinary paired registration status", |s| settled(s, A));
    let body = list_of(&for_two_computers());
    w.rt.update(|s, _| assert_eq!(list_reply(s, Some(A), &body), ID));
    w.open(ID);
    w.until("Set up approvals painted", painted(Some(RowAction::SetUp)));
    let name = w.state().data.approval_computer_name(A);
    // The person answers this review with Keep.
    let first =
        format!("Set up approvals for {name} first. You\u{2019}ll still need to choose Keep.");
    // The note, then the warning, last and once.
    assert_eq!(
        footer_words(&w),
        [
            "YOUR ANSWER",
            "Set up approvals",
            "Verify it\u{2019}s you",
            "1",
            "Decline",
            "2",
            first.as_str(),
            LATER
        ]
    );
    assert_later_last(&w);

    there.replace_with_refusal(PAIRED, json!({}), REFUSAL);
    w.rt.update(|s, _| assert!(refresh(s, Some(A), false)));
    w.until("Check again painted", painted(Some(RowAction::CheckAgain)));
    assert_eq!(
        footer_words(&w),
        [
            "YOUR ANSWER",
            "Check again",
            "1",
            "Decline",
            "2",
            "Couldn\u{2019}t check approval setup.",
            LATER
        ]
    );
    assert_later_last(&w);
    assert!(writes(&there).is_empty());
}

// Pictures of the footer's states as the real driver leaves them, to be
// looked at by a person. Run with `ALFONSO_PERMISSION_PICTURES` naming a
// folder, each state is written there as
// `grant-setup-native-driver/<state>-<width>.png`, at twice as many pixels
// as points. They are no baseline: only the words, order, roles and
// geometry checked here are. Without the folder the windows are still
// driven and checked, and nothing is drawn to a file.

/// What a state's window must keep alive: its recorders and daemon.
type Kept = Vec<Box<dyn std::any::Any>>;

/// Drives a window to one footer state.
type Drive = fn(&mut Window, &tokio::runtime::Runtime) -> Kept;

/// A paired computer A whose status read answers `reply`, with its review
/// of `record` listed and open.
fn paired_review(w: &mut Window, reply: Vec<u8>, record: &Value) -> Arc<Recorder> {
    let there = recorder();
    there.reply(PAIRED, reply);
    w.rt.update(|s, _| links(s, &there, None));
    w.until("ordinary paired registration status", |s| settled(s, A));
    let body = list_of(record);
    w.rt.update(|s, _| assert_eq!(list_reply(s, Some(A), &body), ID));
    w.open(ID);
    there
}

fn kept(daemon: Daemon, there: Option<Arc<Recorder>>) -> Kept {
    let mut kept: Kept = vec![Box::new(daemon)];
    kept.extend(there.map(|there| Box::new(there) as Box<dyn std::any::Any>));
    kept
}

fn local_first_use(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Kept {
    let daemon = Daemon::install(w, runtime);
    local_off(w);
    kept(daemon, None)
}

fn paired_first_use(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Kept {
    let daemon = Daemon::install(w, runtime);
    let there = recorder();
    paired_off(w, &there);
    kept(daemon, Some(there))
}

fn keep_first_use(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Kept {
    let daemon = Daemon::install(w, runtime);
    let there = paired_review(w, off(), &served_case("keep-existing-37-rows"));
    w.until("Set up approvals", |s| {
        offer(s) == Some((GrantSetupAction::Paired, A.into()))
    });
    kept(daemon, Some(there))
}

fn setting_up(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Kept {
    let daemon = Daemon::install(w, runtime);
    local_off(w);
    press_setup(w, Some(RowAction::SetUp));
    w.until("setup under way", |s| setup(s) == Some(Setup::SettingUp));
    kept(daemon, None)
}

fn typed_confirmation(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Kept {
    let mut daemon = Daemon::install(w, runtime);
    local_off(w);
    press_setup(w, Some(RowAction::SetUp));
    w.until("the first local registration", |_| {
        daemon.calls().contains(&REGISTER.into())
    });
    daemon.release();
    w.until("Confirm painted", input::confirm_painted);
    kept(daemon, None)
}

fn check_again(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Kept {
    let daemon = Daemon::install(w, runtime);
    let there = paired(&w.approval);
    w.rt.update(|s, _| links(s, &there, None));
    w.until("ordinary paired status", |s| settled(s, A));
    // The review's own read over the filing route fails.
    there.replace_with_refusal(PAIRED, json!({}), REFUSAL);
    w.list(Some(A), &[ID]);
    w.open(ID);
    w.until("Check again", |s| {
        matches!(setup(s), Some(Setup::CheckAgain(_)))
    });
    kept(daemon, Some(there))
}

fn set_up_again(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Kept {
    let daemon = Daemon::install(w, runtime);
    let lost = lost(&w.approval);
    let there = paired_review(w, lost, &served_case("use-one-repository"));
    w.until("Set up again", |s| {
        offer(s) == Some((GrantSetupAction::Again, A.into()))
    });
    kept(daemon, Some(there))
}

fn key_unavailable(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Kept {
    let daemon = Daemon::install(w, runtime);
    w.rt.update(|s, _| {
        s.data.approval_keys.looked_at(
            Keys {
                approval: Slot::HalfMade(None),
                deposit: Slot::Missing,
            },
            None,
        );
    });
    let there = paired_review(w, off(), &served_case("use-one-repository"));
    w.until("a partial key", |s| setup(s) == Some(Setup::KeyUnavailable));
    kept(daemon, Some(there))
}

fn cannot_fit(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Kept {
    let daemon = Daemon::install(w, runtime);
    let there = recorder();
    there.reply(PAIRED, off());
    w.rt.update(|s, _| links(s, &there, None));
    w.until("ordinary paired registration status", |s| settled(s, A));
    let body = super::super::too_wide();
    w.rt.update(|s, _| assert_eq!(list_reply(s, Some(A), &body), ID));
    w.open(ID);
    w.until("the oversized review", |s| {
        setup(s) == Some(Setup::CannotFit)
    });
    kept(daemon, Some(there))
}

fn ready(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Kept {
    let daemon = Daemon::install(w, runtime);
    let positive = positive(&w.approval);
    let there = paired_review(w, positive, &served_case("use-one-repository"));
    w.until("Allow", allow);
    kept(daemon, Some(there))
}

fn keep_ready(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Kept {
    let daemon = Daemon::install(w, runtime);
    let positive = positive(&w.approval);
    let there = paired_review(w, positive, &served_case("keep-existing-37-rows"));
    w.until("Keep", allow);
    kept(daemon, Some(there))
}

const STATES: [(&str, Drive); 11] = [
    ("local-first-use", local_first_use),
    ("paired-first-use", paired_first_use),
    ("keep-first-use", keep_first_use),
    ("setting-up", setting_up),
    ("typed-confirmation", typed_confirmation),
    ("check-again", check_again),
    ("set-up-again", set_up_again),
    ("key-unavailable", key_unavailable),
    ("cannot-fit", cannot_fit),
    ("ready", ready),
    ("keep-ready", keep_ready),
];

/// The footer's controls and notes as drawn: none cut, and each inside the
/// dialog, which lies inside the window.
pub(super) fn assert_footer_whole(w: &Window, name: &str) {
    let dialog = element(w, crate::dialog::SURFACE).expect("the dialog");
    let within = |inner: [f32; 4], outer: [f32; 4]| {
        inner[0] >= outer[0] - 0.5
            && inner[1] >= outer[1] - 0.5
            && inner[0] + inner[2] <= outer[0] + outer[2] + 0.5
            && inner[1] + inner[3] <= outer[1] + outer[3] + 0.5
    };
    for key in [
        ACTION,
        CANCEL_KEY,
        "permission-answer-1",
        "permission-answer-2",
        NOTE,
        LATER_KEY,
        CHALLENGE_KEY,
    ] {
        let Some(drawn) = element(w, key) else {
            continue;
        };
        assert!(
            within(drawn.rect, dialog.rect),
            "{name}: {key} at {:?} leaves the dialog at {:?}",
            drawn.rect,
            dialog.rect
        );
    }
    for drawn in inside(w, FOOT) {
        if let Some(text) = &drawn.text {
            assert!(!drawn.text_cut, "{name}: {text:?} is cut");
        }
    }
}

#[test]
fn the_real_driver_footer_states_draw_whole_at_both_sizes() {
    let folder = std::env::var_os("ALFONSO_PERMISSION_PICTURES")
        .map(|folder| std::path::PathBuf::from(folder).join("grant-setup-native-driver"));
    for (width, height) in [(980_u32, 640_u32), (1280, 800)] {
        for (name, drive) in STATES {
            let runtime = daemon_runtime();
            let rt = crate::screen_tests::window_at_scale((width as f32, height as f32), 2.);
            let mut w = Window::over(rt);
            // One renderer for the window's whole life, from its first
            // frame, so every glyph it uploaded is there for the picture.
            let mut pictures = folder
                .as_ref()
                .map(|_| crate::screen_tests::gpu::Pictures::sized(width * 2, height * 2));
            if let Some(pictures) = &mut pictures {
                pictures.capture(&mut w.rt);
            }
            let kept = drive(&mut w, &runtime);
            for _ in 0..3 {
                w.rt.frame(0.);
            }
            let label = format!("{name}-{width}");
            assert_footer_whole(&w, &label);
            assert_later_last(&w);
            if let (Some(folder), Some(pictures)) = (&folder, &mut pictures) {
                pictures.capture(&mut w.rt);
                let rgba = pictures.capture(&mut w.rt);
                std::fs::create_dir_all(folder).expect("the pictures' folder");
                rune::render::write_png(
                    &folder.join(format!("{label}.png")),
                    width * 2,
                    height * 2,
                    &rgba,
                )
                .expect("the picture");
            }
            drop(kept);
        }
    }
}
