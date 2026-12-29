use std::sync::Arc;

use super::*;

const DEVICES: &str = r#"{"event":"refused","code":"connected_devices_unavailable","message":"Connected Devices is not available right now (fed_target_unavailable): It may still be starting. Try again in a minute."}"#;
const MESSAGE: &str = "Connected Devices didn’t start within a minute.";
const WAITING: &str = "Waiting for Connected Devices to start…";
const CONNECTION: &str = "The connection was lost. Trying again…";

fn advance(rt: &mut Runtime<App>, seconds: f64) {
    rt.frame(seconds);
    settle(rt, 3);
}

fn refuse(rt: &mut Runtime<App>, refusal: &str) {
    say(rt, refusal);
    exit(rt, Some(1));
}

fn waiting(rt: &Runtime<App>, words: &str) {
    assert!(shows(rt, ADDING) && shows(rt, words));
    assert!(labelled(rt, "Cancel").is_some());
    assert!(labelled(rt, "Try again").is_none());
}

fn same_line(rt: &Runtime<App>, times: usize) {
    let given = &script(rt).given;
    assert_eq!(given.len(), times);
    assert!(given[0].lock().unwrap().is_some());
    assert!(given.iter().all(|line| Arc::ptr_eq(line, &given[0])));
}

fn wiped(rt: &Runtime<App>) {
    let given = &script(rt).given;
    assert!(!given.is_empty());
    assert!(given.iter().all(|line| line.lock().unwrap().is_none()));
}

fn with_first_refusal() -> Runtime<App> {
    let mut rt = signed_out(NOT_IN);
    sign_in_by(&mut rt, Way::Email);
    refuse(&mut rt, DEVICES);
    app_joined(&mut rt, Way::Email);
    waiting(&rt, WAITING);
    rt
}

#[test]
fn a_refusal_waits_for_exit_and_the_third_run_succeeds_without_a_new_press() {
    let mut rt = signed_out(NOT_IN);
    sign_in_by(&mut rt, Way::Email);
    say(&mut rt, DEVICES);
    assert_eq!(joins(&rt), 1, "the app's join need not wait for retries");
    app_joined(&mut rt, Way::Email);
    waiting(&rt, WAITING);
    advance(&mut rt, 5.2);
    same_line(&rt, 1);
    exit(&mut rt, Some(1));
    same_line(&rt, 2);
    waiting(&rt, WAITING);

    refuse(&mut rt, DEVICES);
    advance(&mut rt, 4.);
    same_line(&rt, 2);
    advance(&mut rt, 1.2);
    same_line(&rt, 3);
    waiting(&rt, WAITING);
    assert_eq!(
        script(&rt).started,
        [
            signed_in_args(None),
            signed_in_args(None),
            signed_in_args(None)
        ]
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [sign_in(Way::Email, true).unwrap()]
    );

    say(&mut rt, DONE);
    assert!(!card(&rt));
    wiped(&rt);
    exit(&mut rt, Some(0));
    advance(&mut rt, 65.);
    assert_eq!(script(&rt).started.len(), 3);
}

#[test]
fn after_one_minute_a_gated_press_can_retry_but_never_past_the_original_five_minutes() {
    let mut rt = with_first_refusal();
    let first_refusal = rt.state.gate_clock;
    for second in 1..=11 {
        advance(&mut rt, 5.05);
        same_line(&rt, second + 1);
        refuse(&mut rt, DEVICES);
        waiting(&rt, WAITING);
    }
    advance(&mut rt, 5.);
    assert!(shows(&rt, MESSAGE));
    assert!(!shows(
        &rt,
        "Connected Devices is not available right now (fed_target_unavailable): It may still be starting. Try again in a minute."
    ));
    same_line(&rt, 12);
    assert_eq!(
        crate::gate::take_authorized(),
        [sign_in(Way::Email, true).unwrap()]
    );

    // The press renews automatic retries, not the sign-in line’s lifetime.
    let near_expiry = first_refusal + 293. - rt.state.gate_clock;
    advance(&mut rt, near_expiry);
    click_on(&mut rt, "Try again");
    assert_eq!(
        crate::gate::take_authorized(),
        [rules::retry_signed_in(ACCOUNT)]
    );
    same_line(&rt, 13);
    refuse(&mut rt, DEVICES);
    advance(&mut rt, 5.1);
    same_line(&rt, 14);
    refuse(&mut rt, DEVICES);
    advance(&mut rt, 5.1);
    assert!(shows(&rt, MESSAGE));
    assert_eq!(script(&rt).started.len(), 14);
    wiped(&rt);

    click_on(&mut rt, "Try again");
    settle(&mut rt, 3);
    for way in ["GitHub", "Google", "Apple", "Passkey"] {
        assert!(labelled(&rt, way).is_some(), "{way}");
    }
    assert!(
        crate::gate::take_authorized().is_empty(),
        "the choice sends nothing"
    );
    assert_eq!(script(&rt).started.len(), 14);
}

#[test]
fn vault_errors_are_repeated_at_most_three_times() {
    let mut rt = signed_out(NOT_IN);
    sign_in_by(&mut rt, Way::Email);
    let vault = r#"{"event":"refused","code":"vault_error","message":"The vault is not ready."}"#;
    refuse(&mut rt, vault);
    app_joined(&mut rt, Way::Email);
    for count in 2..=4 {
        waiting(&rt, WAITING);
        advance(&mut rt, 5.1);
        same_line(&rt, count);
        refuse(&mut rt, vault);
    }
    assert!(labelled(&rt, "Try again").is_some());
    assert!(shows(&rt, "The Credential Vault didn’t answer."));
    advance(&mut rt, 50.);
    same_line(&rt, 4);
}

#[test]
fn a_different_refusal_or_one_with_a_retry_time_wipes_the_line() {
    let later =
        r#"{"event":"refused","code":"transport_error","message":"Try later.","retry_after_s":60}"#;
    for (refusal, message) in [
        (
            recorded!("refused-account_mismatch.jsonl"),
            "That sign-in was for another account.",
        ),
        (later, "Try later."),
    ] {
        let mut rt = with_first_refusal();
        advance(&mut rt, 5.1);
        refuse(&mut rt, refusal);
        assert!(shows(&rt, message));
        wiped(&rt);
        advance(&mut rt, 10.);
        assert_eq!(script(&rt).started.len(), 2);
        click_on(&mut rt, "Try again");
        assert!(labelled(&rt, "Passkey").is_some());
        assert_eq!(script(&rt).started.len(), 2);
    }
}

#[test]
fn the_retry_can_go_on_in_the_browser_but_never_reuses_the_line_after_a_link() {
    let mut rt = with_first_refusal();
    advance(&mut rt, 5.1);
    say(&mut rt, recorded!("stopped.jsonl"));
    assert!(shows(&rt, PHRASE));
    wiped(&rt);
    assert!(rt.take_url_requests().is_empty());
    click_on(&mut rt, "Open the page");
    assert_eq!(rt.take_url_requests(), [LINK]);
    refuse(&mut rt, DEVICES);
    advance(&mut rt, 6.);
    assert_eq!(script(&rt).started.len(), 2);
    assert!(labelled(&rt, "Try again").is_some());
}

#[test]
fn cancel_leaving_another_account_and_quitting_discard_the_line_and_the_pending_retry() {
    for end in ["cancel", "leave", "another account", "quit"] {
        let mut rt = with_first_refusal();
        match end {
            "cancel" => click_on(&mut rt, "Cancel"),
            "leave" => rt.update(|s, _| {
                s.panes
                    .computers
                    .account
                    .record_left(alfonso_fed::LeaveEnd::Gone)
            }),
            "another account" => rt.update(|s, _| {
                s.panes.computers.account =
                    Account::joined_for_test("acct-example-0002", Some(Way::GitHub));
            }),
            "quit" => rt.update(|s, _| crate::source::account_login::quitting(s)),
            _ => unreachable!(),
        };
        settle(&mut rt, 3);
        wiped(&rt);
        assert!(rt.state.panes.computers.add_here.run().is_none(), "{end}");
        advance(&mut rt, 6.);
        assert_eq!(script(&rt).started.len(), 1, "{end}");
    }
}

#[test]
fn two_windows_display_one_retry_and_either_can_cancel_it() {
    let mut rt = with_first_refusal();
    advance(&mut rt, 5.1);
    same_line(&rt, 2);
    refuse(
        &mut rt,
        r#"{"event":"refused","code":"pair_reply_lost","message":"No reply."}"#,
    );
    rt.update(|s, _| {
        s.open_test_window(B);
        *s.windows.get_mut(Some(B)).gate = Gate::settled(crate::gate::now(s));
    });
    in_window(&mut rt, None, |rt| waiting(rt, CONNECTION));
    in_window(&mut rt, Some(B), |rt| {
        waiting(rt, CONNECTION);
        click_on(rt, "Cancel");
    });
    wiped(&rt);
    advance(&mut rt, 6.);
    assert_eq!(script(&rt).started.len(), 2);
}
