//! Deleting the account from the Computers pane, played against the account
//! service's pinned samples (`fixtures/account-deletion-vectors-v1/`).

use std::time::{Duration, Instant};

use alfonso_core::gate::Gate;
use alfonso_core::panes::computers::deletion::{self as rules, Choice, sign_in_operation};
use alfonso_core::panes::computers::desktop::{Action, Way};
use alfonso_fed::RuntimeState;
use alfonso_fed::deletion::{DeletionError, DeletionRequestReply, DeviceCallError, samples};
use alfonso_fed::login::SecondAccount;
use rune::accesskit::Action as A11y;
use subc_client_rs::AppConfirmOutcome;

use super::*;
use crate::source::desktop_account::deletion::{Answer, Call, Reply};
use crate::source::desktop_account::{Driver, Started};

const CODE: &str = "WDJB-MJHT";
const HOLD: &str = "Hold to delete account";
const VERIFY_CODE: &str = "89464549";

type Request = fn() -> Result<DeletionRequestReply, DeletionError>;

/// This desktop's read route answers with the sample `read`, and the
/// request with `request`; every other call with its pinned sample.
fn service(read: &'static str, request: Request) -> impl FnMut(&Call) -> Answer {
    move |call| match call {
        Call::Read => Answer::Reply(Reply::Read(
            samples::device_read(read).map_err(DeviceCallError::Call),
        )),
        Call::Start(Way::GitHub, _) => Answer::Started(Ok(Started::Device {
            handle: "sample".into(),
            code: CODE.into(),
            page: "https://example.test/device".into(),
            interval: Duration::from_secs(5),
            ends: Instant::now() + Duration::from_secs(600),
        })),
        Call::Start(way, _) => Answer::Started(Ok(Started::Browser {
            handle: "sample".into(),
            page: (*way == Way::Apple).then(|| "https://example.test/apple".into()),
        })),
        Call::Poll(flag) => {
            assert_eq!(
                *flag,
                SecondAccount::No,
                "a deletion's poll never asks for a second account"
            );
            Answer::SignedIn(Ok(samples::sign_in("completed-poll")))
        }
        Call::Verify(_, flag) => {
            assert_eq!(
                *flag,
                SecondAccount::No,
                "a deletion's verify never asks for a second account"
            );
            Answer::SignedIn(Ok(samples::sign_in("completed-verify")))
        }
        Call::ConfirmComputer => Answer::Confirmed(Ok(AppConfirmOutcome::Confirmed)),
        Call::Request => Answer::Reply(Reply::Requested(request())),
        Call::AttachApple => Answer::Reply(Reply::Attached(samples::request(
            "request-apple-second-call",
        ))),
        Call::Cancel => Answer::Reply(Reply::Cancelled(
            samples::cancel("device-cancel-pending").map_err(DeviceCallError::Call),
        )),
        Call::Forget => Answer::Nothing,
    }
}

fn pending() -> Result<DeletionRequestReply, DeletionError> {
    samples::request("request-pending")
}

fn joined() -> RuntimeState {
    RuntimeState::Joined {
        device_list_revision: 1,
        pairing: None,
    }
}

fn deletion_window(calls: impl FnMut(&Call) -> Answer + 'static) -> Runtime<App> {
    let mut rt = window_of((1728., 1080.));
    let mut calls = Some(Box::new(calls) as Box<dyn FnMut(&Call) -> Answer>);
    rt.update(|s, _| {
        crate::live_computers_scene(s);
        let mut driver = Driver::for_test(joined());
        driver.deletion_calls(calls.take().unwrap());
        // The account's state arriving is what asks for the first read.
        driver.record_state(joined());
        s.panes.computers.account = driver;
        *s.data.app_confirm_advertised = Some(true);
        *s.windows.first_mut().window_active = true;
    });
    settle(&mut rt, 3);
    let pane = pane_id(&rt);
    rt.update(|_, tx| tx.focus(pane_key(pane), false));
    settle(&mut rt, 2);
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    rt
}

fn sent(rt: &Runtime<App>) -> Vec<Call> {
    rt.state.panes.computers.account.deletion.sent.clone()
}

fn requests(rt: &Runtime<App>) -> usize {
    sent(rt)
        .iter()
        .filter(|call| **call == Call::Request)
        .count()
}

fn wait_for(rt: &mut Runtime<App>, words: &str) {
    for _ in 0..10 {
        if top_of(rt, words).is_some() || labelled(rt, words).is_some() {
            return;
        }
        rt.frame(0.);
    }
    panic!("{words} isn't shown after ten frames");
}

fn shown(rt: &Runtime<App>, words: &str) -> bool {
    top_of(rt, words).is_some() || labelled(rt, words).is_some()
}

fn press_button(rt: &mut Runtime<App>, label: &str) {
    let at = labelled(rt, label).unwrap_or_else(|| panic!("no {label} button"));
    click(rt, at);
    rt.frame(0.);
}

/// From the row to the hold, signing in with GitHub.
fn to_hold(rt: &mut Runtime<App>) {
    wait_for(rt, "Delete account\u{2026}");
    press_button(rt, "Delete account\u{2026}");
    wait_for(rt, "Delete your CortexKit account?");
    press_button(rt, "Continue");
    wait_for(rt, "GitHub");
    press_button(rt, "GitHub");
    wait_for(rt, HOLD);
}

/// Keep the button down until the hold finishes, then let go.
fn hold(rt: &mut Runtime<App>) {
    let [x, y, w, h] = labelled(rt, HOLD).expect("the hold control");
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    assert!(rt.state.windows.first().holds.is_holding());
    rt.frame(1.49);
    for _ in 0..3 {
        rt.frame(0.1);
    }
    rt.pointer_up(x, y);
    rt.frame(0.);
}

fn type_code(rt: &mut Runtime<App>) {
    let pane = pane_id(rt);
    let field = format!("desktop-{pane}-field-Code");
    // Without it the digits would be the keys of the switches in the list.
    assert!(
        super::account::has_keyboard(rt, &field),
        "the code goes to its field"
    );
    rt.ime(rune::Ime::Commit(VERIFY_CODE.into()));
    rt.frame(0.);
    press_button(rt, "Sign in");
}

#[test]
fn deleting_goes_from_the_page_to_the_sign_in_to_the_hold() {
    let mut rt = deletion_window(service("device-read-null", pending));
    crate::gate::take_authorized();
    wait_for(&mut rt, "Delete account\u{2026}");
    assert!(!shown(&rt, HOLD));
    press_button(&mut rt, "Delete account\u{2026}");
    wait_for(&mut rt, "Delete your CortexKit account?");
    assert!(!shown(&rt, HOLD), "the hold before the page's Continue");
    press_button(&mut rt, "Continue");
    wait_for(&mut rt, rules::CONFIRM_TITLE);
    assert!(!shown(&rt, HOLD), "the hold before the sign-in");
    press_button(&mut rt, "GitHub");
    wait_for(&mut rt, HOLD);
    assert_eq!(
        sent(&rt),
        [
            Call::Read,
            Call::Start(Way::GitHub, None),
            Call::Poll(SecondAccount::No)
        ],
        "the request waits for the hold"
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [sign_in_operation(Action::Way(Way::GitHub)).unwrap()]
    );
}

#[test]
fn one_confirmed_hold_sends_exactly_one_request_and_never_again_on_its_own() {
    let mut first_prompt = true;
    let mut rest = service("device-read-null", || Err(DeletionError::Transport));
    let mut rt = deletion_window(move |call| {
        if *call == Call::ConfirmComputer && std::mem::take(&mut first_prompt) {
            Answer::Nothing
        } else {
            rest(call)
        }
    });
    to_hold(&mut rt);
    // A click is not a hold.
    let at = labelled(&rt, HOLD).unwrap();
    click(&mut rt, at);
    rt.frame(3.2);
    assert_eq!(requests(&rt), 0, "a click sent the request");
    crate::gate::take_authorized();
    hold(&mut rt);
    wait_for(&mut rt, "Verify it\u{2019}s you to continue.");
    assert_eq!(requests(&rt), 0, "the request didn't wait for confirmation");
    assert_eq!(sent(&rt).last(), Some(&Call::ConfirmComputer));
    rt.update(|s, _| {
        let account = &mut s.panes.computers.account;
        account.record_computer_confirmation(AppConfirmOutcome::Confirmed);
        account.record_computer_confirmation(AppConfirmOutcome::Confirmed);
    });
    wait_for(
        &mut rt,
        "No answer came back, so it isn\u{2019}t known whether deletion started. Try again to check.",
    );
    assert_eq!(requests(&rt), 1);
    assert_eq!(
        crate::gate::take_authorized(),
        [rules::operation(Choice::Hold).unwrap()]
    );
    for _ in 0..20 {
        rt.frame(1.);
    }
    assert_eq!(
        requests(&rt),
        1,
        "the app sent the request again on its own"
    );
    // Trying again takes a new hold and confirmation, with the same sign-in.
    hold(&mut rt);
    wait_for(
        &mut rt,
        "No answer came back, so it isn\u{2019}t known whether deletion started. Try again to check.",
    );
    assert_eq!(requests(&rt), 2);
    assert_eq!(
        sent(&rt)[3..],
        [
            Call::ConfirmComputer,
            Call::Request,
            Call::ConfirmComputer,
            Call::Request
        ]
    );
}

#[test]
fn declined_account_delete_confirmation_sends_nothing() {
    let mut rest = service("device-read-null", pending);
    let mut rt = deletion_window(move |call| {
        if *call == Call::ConfirmComputer {
            Answer::Confirmed(Ok(AppConfirmOutcome::Declined {
                reason: "person".into(),
                retry_after_ms: None,
            }))
        } else {
            rest(call)
        }
    });
    to_hold(&mut rt);
    hold(&mut rt);
    assert_eq!(
        requests(&rt),
        0,
        "a declined computer prompt sent the deletion request"
    );
    wait_for(
        &mut rt,
        "Verifying it’s you didn’t complete. Nothing was deleted.",
    );
    assert!(shown(&rt, HOLD), "the person can try another hold");
    assert_eq!(sent(&rt)[3..], [Call::ConfirmComputer]);
}

#[test]
fn account_delete_is_disabled_without_advertised_confirmation() {
    let mut rt = deletion_window(service("device-read-null", pending));
    rt.update(|s, _| *s.data.app_confirm_advertised = Some(false));
    wait_for(
        &mut rt,
        "Deleting your account here needs a CortexKit update on this computer.",
    );
    let delete = rt
        .accessibility_tree()
        .nodes
        .into_iter()
        .find(|(_, node)| {
            node.role() == rune::accesskit::Role::Button && node.label() == Some("Delete account…")
        })
        .expect("the Delete account button")
        .1;
    assert!(delete.is_disabled());
    let key = format!("computers-{}-{}", pane_id(&rt), rules::OPEN.id);
    let rect = rect_of(&rt, &key).expect("the disabled Delete account button is drawn");
    click(&mut rt, rect);
    assert!(!shown(&rt, "Delete your CortexKit account?"));
    assert!(!shown(&rt, HOLD));
    assert_eq!(sent(&rt), [Call::Read]);

    // A replacement daemon may stop advertising the computer confirmation.
    rt.update(|s, _| *s.data.app_confirm_advertised = Some(true));
    for _ in 0..10 {
        if labelled(&rt, "Delete account…").is_some() {
            break;
        }
        rt.frame(0.);
    }
    assert!(labelled(&rt, "Delete account…").is_some());
    to_hold(&mut rt);
    rt.update(|s, _| *s.data.app_confirm_advertised = Some(false));
    wait_for(
        &mut rt,
        "Deleting your account here needs a CortexKit update on this computer.",
    );
    assert!(!shown(&rt, HOLD));
    assert!(!sent(&rt).contains(&Call::ConfirmComputer));
}

#[test]
fn the_apple_step_comes_after_the_request_when_its_reply_offers_it() {
    let mut rt = deletion_window(service("device-read-null", pending));
    to_hold(&mut rt);
    hold(&mut rt);
    wait_for(&mut rt, "Also remove CortexKit from your Apple ID?");
    press_button(&mut rt, "Sign in with Apple");
    type_code(&mut rt);
    wait_for(&mut rt, "Your account will be deleted");
    assert_eq!(
        sent(&rt)[3..],
        [
            Call::ConfirmComputer,
            Call::Request,
            Call::Start(Way::Apple, None),
            Call::Verify(VERIFY_CODE.into(), SecondAccount::No),
            Call::AttachApple,
        ]
    );
}

#[test]
fn signing_in_with_apple_cannot_restart_a_cancelled_deletion() {
    let mut normal = service("device-read-null", pending);
    let mut rt = deletion_window(move |call| match call {
        Call::AttachApple => Answer::Reply(Reply::Attached(Err(DeletionError::DeletionNotPending))),
        _ => normal(call),
    });
    to_hold(&mut rt);
    hold(&mut rt);
    wait_for(&mut rt, "Also remove CortexKit from your Apple ID?");
    press_button(&mut rt, "Sign in with Apple");
    type_code(&mut rt);
    wait_for(&mut rt, "Deletion cancelled.");
    assert!(!shown(&rt, "Your account will be deleted"));
    assert_eq!(sent(&rt).iter().filter(|c| **c == Call::Request).count(), 1);
    assert_eq!(sent(&rt).last(), Some(&Call::AttachApple));
}

#[test]
fn without_the_offer_the_request_goes_straight_to_the_waiting_card() {
    let mut rt = deletion_window(service("device-read-null", || {
        samples::request("request-apple-second-call")
    }));
    to_hold(&mut rt);
    hold(&mut rt);
    for _ in 0..3 {
        rt.frame(0.);
    }
    assert!(
        !shown(&rt, "Also remove CortexKit from your Apple ID?"),
        "the Apple step came without the request's offer"
    );
    wait_for(&mut rt, "Your account will be deleted");
    assert!(!sent(&rt).contains(&Call::AttachApple));
}

#[test]
fn skipping_apple_leaves_the_deletion_waiting() {
    let mut rt = deletion_window(service("device-read-null", pending));
    to_hold(&mut rt);
    hold(&mut rt);
    wait_for(&mut rt, "Skip");
    press_button(&mut rt, "Skip");
    wait_for(&mut rt, "Your account will be deleted");
    assert_eq!(sent(&rt).last(), Some(&Call::Request));
}

#[test]
fn the_waiting_card_cancels_with_this_desktops_own_route() {
    let mut rt = deletion_window(service("device-read-pending", pending));
    crate::gate::take_authorized();
    wait_for(&mut rt, "Your account will be deleted");
    assert!(
        shown(&rt, "Hold to leave your account"),
        "the account line stays"
    );
    press_button(&mut rt, "Cancel deletion");
    wait_for(&mut rt, "Deletion cancelled.");
    assert!(shown(&rt, "Delete account\u{2026}"));
    assert_eq!(sent(&rt), [Call::Read, Call::Cancel]);
    assert_eq!(
        crate::gate::take_authorized(),
        [rules::operation(Choice::CancelDeletion).unwrap()]
    );
}

#[test]
fn a_recently_cancelled_deletion_reads_as_cancelled() {
    let mut rt = deletion_window(service("device-read-cancelled", pending));
    wait_for(&mut rt, "Deletion cancelled.");
    assert!(shown(&rt, "Delete account\u{2026}"));
}

#[test]
fn a_deletion_notice_reads_the_deletion_again() {
    // The first read finds the deletion waiting; after another device
    // cancels it, the notice leads to a read that finds it cancelled.
    let mut reads = ["device-read-pending", "device-read-cancelled"].into_iter();
    let mut rest = service("device-read-null", pending);
    let mut rt = deletion_window(move |call: &Call| match call {
        Call::Read => Answer::Reply(Reply::Read(
            samples::device_read(reads.next().expect("two reads")).map_err(DeviceCallError::Call),
        )),
        call => rest(call),
    });
    wait_for(&mut rt, "Your account will be deleted");
    rt.update(|s, _| s.panes.computers.account.record_deletion_notice());
    wait_for(&mut rt, "Deletion cancelled.");
    assert_eq!(sent(&rt), [Call::Read, Call::Read]);
}

#[test]
fn a_deleted_account_signs_this_app_out_and_offers_a_new_join() {
    let mut rt = deletion_window(service("device-read-null", pending));
    wait_for(&mut rt, "Delete account\u{2026}");
    // The service closed the control connection with code 4011, which says
    // the account was deleted; the runtime reports it to the driver.
    rt.update(|s, _| s.panes.computers.account.record_account_deleted());
    wait_for(&mut rt, "This account was deleted.");
    assert!(shown(
        &rt,
        "This computer keeps its data. Join an account to start a new one."
    ));
    assert_eq!(sent(&rt), [Call::Read, Call::Forget]);
    assert!(!shown(&rt, "Hold to leave your account"));
    // The saved account is gone once the runtime has erased it.
    rt.update(|s, _| {
        s.panes
            .computers
            .account
            .record_state(RuntimeState::NotJoined { reason: None })
    });
    rt.frame(0.);
    wait_for(&mut rt, "This account was deleted.");
    press_button(&mut rt, "Join an account");
    wait_for(&mut rt, "Joining your account");
}

#[test]
fn a_request_after_erasure_started_shows_the_account_deleted() {
    for request in [
        (|| samples::request("request-account-deleted")) as Request,
        || samples::request("request-erasing"),
    ] {
        let mut rt = deletion_window(service("device-read-null", request));
        to_hold(&mut rt);
        hold(&mut rt);
        wait_for(&mut rt, "This account was deleted.");
        assert_eq!(sent(&rt).last(), Some(&Call::Forget));
    }
}

#[test]
fn a_switched_off_service_says_not_available_yet_and_offers_no_retry() {
    let mut rt = deletion_window(service("device-read-null", samples::made_up_switched_off));
    to_hold(&mut rt);
    hold(&mut rt);
    wait_for(&mut rt, "Deleting your account isn\u{2019}t available yet");
    assert!(shown(
        &rt,
        "The account service doesn\u{2019}t offer it yet. Nothing was deleted."
    ));
    assert!(!shown(&rt, HOLD));
    assert!(!shown(&rt, "Try again"));
    press_button(&mut rt, "OK");
    wait_for(&mut rt, "Delete account\u{2026}");
    assert_eq!(requests(&rt), 1);
}

#[test]
fn each_refusal_after_the_hold_says_why_in_its_own_card() {
    for (request, words) in [
        (
            (|| samples::request("request-org-admin-required")) as Request,
            "Your account can\u{2019}t be deleted yet",
        ),
        (
            || samples::request("request-rate-limited"),
            "You\u{2019}ve asked to delete this account too many times today. Try again tomorrow.",
        ),
        (
            || samples::request("request-approval-unavailable"),
            "The account service can\u{2019}t check this now. Try again in a few minutes.",
        ),
        (
            || samples::request("request-step-up-required"),
            "Your sign-in expired. Sign in again to continue.",
        ),
    ] {
        let mut rt = deletion_window(service("device-read-null", request));
        to_hold(&mut rt);
        hold(&mut rt);
        wait_for(&mut rt, words);
        assert_eq!(requests(&rt), 1, "{words}");
    }
}

#[test]
fn a_sign_in_past_its_five_minutes_asks_for_a_new_one_instead_of_sending() {
    let mut rt = deletion_window(service("device-read-null", pending));
    to_hold(&mut rt);
    rt.update(|s, _| {
        let long_ago = crate::gate::now(s) - Duration::from_secs(6 * 60);
        s.panes
            .computers
            .account
            .signed_in_for_test(samples::sign_in("completed-poll").received(long_ago));
    });
    let [x, y, w, h] = labelled(&rt, HOLD).unwrap();
    rt.pointer_move(x + w / 2., y + h / 2.);
    rt.pointer_down(x + w / 2., y + h / 2.);
    rt.frame(3.5);
    rt.pointer_up(x + w / 2., y + h / 2.);
    wait_for(&mut rt, "Your sign-in expired. Sign in again to continue.");
    assert_eq!(requests(&rt), 0);
    press_button(&mut rt, "Sign in again");
    wait_for(&mut rt, "GitHub");
}

#[test]
fn a_screen_reader_readies_the_hold_then_sends_once() {
    let mut rt = deletion_window(service("device-read-null", pending));
    to_hold(&mut rt);
    let key = crate::panes::computers::desktop::deletion::hold_key(pane_id(&rt));
    assert!(rt.accessibility_action(&key, A11y::Click, None));
    rt.frame(0.);
    assert_eq!(requests(&rt), 0, "one activation sent the request");
    assert!(labelled(&rt, rules::ASSISTIVE_READY).is_some());
    assert!(rt.accessibility_action(&key, A11y::Click, None));
    rt.frame(0.);
    wait_for(&mut rt, "Also remove CortexKit from your Apple ID?");
    assert_eq!(requests(&rt), 1);
}

#[test]
fn a_window_driven_for_pictures_starts_nothing() {
    let mut rt = deletion_window(service("device-read-null", pending));
    wait_for(&mut rt, "Delete account\u{2026}");
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press_button(&mut rt, "Delete account\u{2026}");
    assert!(!shown(&rt, "Delete your CortexKit account?"));
    assert_eq!(sent(&rt), [Call::Read]);
}

#[test]
fn a_deletion_sign_in_refused_for_an_existing_account_offers_ways_and_no_second_account() {
    use alfonso_core::panes::computers::desktop::SECOND_ACCOUNT_LABEL;

    let mut refused_once = false;
    let mut rt = deletion_window(move |call| match call {
        Call::Read => Answer::Reply(Reply::Read(
            samples::device_read("device-read-null").map_err(DeviceCallError::Call),
        )),
        Call::Start(Way::Email, Some(_)) => Answer::Started(Ok(Started::Browser {
            handle: "delete-email".into(),
            page: None,
        })),
        Call::Verify(_, flag) => {
            assert_eq!(
                *flag,
                SecondAccount::No,
                "a deletion never asks for a second account"
            );
            if !std::mem::replace(&mut refused_once, true) {
                Answer::HasAccount(vec![Way::GitHub, Way::Passkey])
            } else {
                Answer::Nothing
            }
        }
        Call::Start(way, None) => Answer::Started(Ok(Started::Browser {
            handle: format!("delete-{}", way.name()),
            page: (*way == Way::Apple).then(|| "https://example.test/apple".into()),
        })),
        _ => Answer::Nothing,
    });

    wait_for(&mut rt, "Delete account\u{2026}");
    press_button(&mut rt, "Delete account\u{2026}");
    wait_for(&mut rt, "Delete your CortexKit account?");
    press_button(&mut rt, "Continue");
    wait_for(&mut rt, "GitHub");
    press_button(&mut rt, "Email");

    let pane = pane_id(&rt);
    let address_field = format!("desktop-{pane}-field-Address");
    for _ in 0..10 {
        if super::account::has_keyboard(&rt, &address_field) {
            break;
        }
        rt.frame(0.);
    }
    assert!(super::account::has_keyboard(&rt, &address_field));
    rt.ime(rune::Ime::Commit("sample@example.test".into()));
    rt.frame(0.);
    press_button(&mut rt, "Send code");

    let code_field = format!("desktop-{pane}-field-Code");
    for _ in 0..10 {
        if super::account::has_keyboard(&rt, &code_field) {
            break;
        }
        rt.frame(0.);
    }
    assert!(super::account::has_keyboard(&rt, &code_field));
    rt.ime(rune::Ime::Commit(VERIFY_CODE.into()));
    rt.frame(0.);
    press_button(&mut rt, "Sign in");

    wait_for(
        &mut rt,
        "This address already has a CortexKit account. Sign in with GitHub or a passkey, as you did before.",
    );
    assert!(shown(&rt, "Nothing was deleted."));
    assert!(shown(&rt, rules::CONFIRM_TITLE));
    assert!(shown(&rt, "Passkey"));
    assert!(shown(&rt, "Cancel"));
    assert!(
        !shown(&rt, SECOND_ACCOUNT_LABEL),
        "a deletion offers no way to open a second account"
    );
    assert!(!shown(&rt, HOLD));

    // Pressing a way starts a deletion sign-in with it, gated as a deletion,
    // without the key-store check joining makes.
    let asked_before = rt.state.panes.computers.account.key_store_asked()[0];
    crate::gate::take_authorized();
    press_button(&mut rt, "GitHub");
    settle(&mut rt, 3);
    assert_eq!(
        crate::gate::take_authorized(),
        [sign_in_operation(Action::Way(Way::GitHub)).unwrap()]
    );
    assert_eq!(
        rt.state.panes.computers.account.key_store_asked()[0],
        asked_before,
        "a deletion sign-in asks no key store"
    );
    assert!(sent(&rt).contains(&Call::Start(Way::GitHub, None)));
    assert!(!shown(&rt, SECOND_ACCOUNT_LABEL));
}
