use alfonso_core::gate::Gate;
use alfonso_fed::RuntimeState;
use rune::Runtime;

use super::*;
use crate::screen_tests::{click, labelled, top_of, window_of};
use crate::source::desktop_account::Driver;

const CODE: &str = "WDJB-MJHT";
const PAGE: &str = "https://example.test/device";
const PRIMARY: &str = "Copy code and open GitHub";
const REOPEN: &str = "Open GitHub’s page again";

fn press(rt: &mut Runtime<App>, label: &str) {
    let button = labelled(rt, label).unwrap_or_else(|| panic!("missing {label} button"));
    click(rt, button);
}

fn wait_for(rt: &mut Runtime<App>, label: &str) {
    wait_until(rt, label, |rt| labelled(rt, label).is_some());
}

fn wait_until(rt: &mut Runtime<App>, words: &str, visible: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..10 {
        if visible(rt) {
            return;
        }
        rt.frame(0.);
    }
    panic!("missing {words} after ten frames");
}

fn code_panel(page: &str) -> Runtime<App> {
    let mut rt = window_of((1200., 1100.));
    rt.update(|s, _| {
        crate::live_computers_scene(s);
        s.panes.computers.account = Driver::for_test(RuntimeState::NotJoined { reason: None });
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    wait_for(&mut rt, "Join your account");
    press(&mut rt, "Join your account");
    wait_for(&mut rt, "GitHub");
    press(&mut rt, "GitHub");
    rt.update(|s, _| {
        s.panes
            .computers
            .account
            .record_device_reply(rules::Way::GitHub, CODE, page)
    });
    wait_for(&mut rt, PRIMARY);
    rt
}

#[test]
fn sign_in_github_shows_the_code_without_opening_a_page() {
    let mut rt = code_panel(PAGE);
    assert!(top_of(&rt, CODE).is_some());
    assert!(top_of(&rt, "Copy this code, then enter it on GitHub’s page.").is_some());
    assert!(top_of(&rt, "Waiting for you to finish in the browser…").is_none());
    assert_eq!(
        rt.take_url_requests(),
        Vec::<String>::new(),
        "showing the device code must not request the browser before a second press"
    );
}

#[test]
fn sign_in_primary_copies_before_requesting_the_browser() {
    let mut rt = code_panel(PAGE);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);

    press(&mut rt, PRIMARY);
    assert_eq!(clipboard.content().unwrap().text(), CODE);
    assert!(
        rt.take_url_requests().is_empty(),
        "the browser was requested before the clipboard reply"
    );
    wait_for(&mut rt, REOPEN);
    assert_eq!(rt.take_url_requests(), [PAGE]);
    assert!(top_of(&rt, "Waiting for you to finish in the browser…").is_some());

    press(&mut rt, REOPEN);
    assert_eq!(rt.take_url_requests(), [PAGE]);
    assert_eq!(clipboard.revision(), 1, "reopening does not copy again");
}

#[test]
fn sign_in_copy_acknowledgement_expires_after_two_scene_seconds() {
    let mut rt = code_panel(PAGE);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    press(&mut rt, "Copy code");
    wait_for(&mut rt, "Copied");
    assert_eq!(clipboard.content().unwrap().text(), CODE);
    assert!(rt.take_url_requests().is_empty());

    rt.frame(1.999);
    assert!(labelled(&rt, "Copied").is_some());
    rt.frame(0.002);
    assert!(labelled(&rt, "Copied").is_none());
    assert!(labelled(&rt, "Copy code").is_some());
}

#[test]
fn sign_in_copy_and_open_cannot_act_in_a_look_only_window() {
    let mut rt = code_panel(PAGE);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press(&mut rt, PRIMARY);
    press(&mut rt, "Copy code");
    rt.frame(0.1);
    assert_eq!(clipboard.revision(), 0);
    assert!(rt.take_url_requests().is_empty());
    assert!(labelled(&rt, "Copied").is_none());
}

#[test]
fn sign_in_opens_after_a_copy_refusal_but_does_not_claim_a_copy() {
    let mut rt = code_panel(PAGE);
    let clipboard = rune::clipboard::memory();
    clipboard.fail_writes(Some("clipboard unavailable"));
    rt.use_clipboard(&clipboard);

    press(&mut rt, "Copy code");
    let copy_refusal = "The code couldn’t be copied.";
    wait_until(&mut rt, copy_refusal, |rt| {
        top_of(rt, copy_refusal).is_some()
    });
    assert!(rt.take_url_requests().is_empty());

    press(&mut rt, PRIMARY);
    wait_for(&mut rt, REOPEN);
    assert_eq!(rt.take_url_requests(), [PAGE]);
    assert_eq!(clipboard.revision(), 0);
    assert!(
        top_of(
            &rt,
            "The code couldn’t be copied. Type it on GitHub’s page."
        )
        .is_some()
    );
}

#[test]
fn sign_in_stays_on_the_code_if_the_browser_refuses_to_open() {
    let mut rt = code_panel("not a URL");
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    press(&mut rt, PRIMARY);

    let refusal = "The browser didn’t open. The code is copied; press again to try.";
    wait_until(&mut rt, refusal, |rt| top_of(rt, refusal).is_some());
    assert_eq!(clipboard.content().unwrap().text(), CODE);
    assert!(labelled(&rt, PRIMARY).is_some());
    assert!(labelled(&rt, REOPEN).is_none());
    assert!(rt.take_url_requests().is_empty());
}
