//! The step a plugin's installation ends with when a saved sign-in may lack
//! the plugin's permissions, in a settled window: what it says, what Add
//! permission sends, and when the dialog's button says Done.

use std::cell::RefCell;

use alfonso_core::panes::catalog::review::rescope;
use alfonso_core::sign_ins::state::{Effect, WriteBody, WriteKind};
use rune::Runtime;
use serde_json::{Value, json};

use super::super::review_scenes::permissions::{self as samples, GMAIL};
use super::permissions::{showing_at, words};
use crate::panes::sign_ins::connect_rescope_keys::{account_key, button_key, continue_key};
use crate::panes::sign_ins::connect_samples::{Installed, open_review_needs, workspace_granted};
use crate::screen_tests::{click, rect_of, settle};
use crate::state::App;

thread_local! {
    /// The sign-ins the window started, as their requests read.
    static STARTS: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
}

const ASKS: &str = "Gmail needs permissions this sign-in may not have yet.";
const HOME: &str = "oauth:google-workspace";
const WORK: &str = "oauth:google-workspace:work";

fn window(look: Installed) -> Runtime<App> {
    STARTS.with_borrow_mut(Vec::clear);
    let mut rt = showing_at((1440., 900.), move |s| samples::after_install(s, look));
    rt.update(|s, _| {
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
        s.panes.sign_ins.run_effect = Some(|_, effect, _| {
            if let Effect::Write {
                kind: WriteKind::Start,
                body: WriteBody::Plain((_, _, bytes)),
                ..
            } = effect
            {
                let start = serde_json::from_slice(&bytes).unwrap();
                STARTS.with_borrow_mut(|starts| starts.push(start));
            }
        });
    });
    settle(&mut rt, 3);
    rt
}

fn need(rt: &Runtime<App>) -> alfonso_core::connect::Need {
    open_review_needs(&rt.state)
        .into_iter()
        .next()
        .expect("the installation's sign-in")
}

fn says(rt: &Runtime<App>, line: &str) -> bool {
    words(rt).iter().any(|shown| shown == line)
}

fn press(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    click(rt, rect);
    settle(rt, 3);
}

fn start(account: &str) -> Value {
    json!({"method": "login.start", "params": {
        "provider": "google-workspace", "id": account, "replace": true,
        "scopes": [GMAIL[0].0, GMAIL[1].0],
    }})
}

/// The saved account is named with its button, and the dialog can be left
/// with Not now. The press signs in to that account for exactly what the
/// approved review named, once.
#[test]
fn one_saved_sign_in_is_asked_for_exactly_the_plugins_permissions() {
    let mut rt = window(Installed::One);
    for line in ["Google Workspace", "Signed in as ada@example.com", ASKS] {
        assert!(says(&rt, line), "{line}: {:?}", words(&rt));
    }
    assert!(says(&rt, "Not now") && !says(&rt, "Done"));
    assert!(STARTS.with_borrow(Vec::is_empty));
    let key = button_key(&need(&rt));
    press(&mut rt, &key);
    assert_eq!(STARTS.with_borrow(Clone::clone), [start(HOME)]);
    assert!(rect_of(&rt, &key).is_none(), "no second press under way");
}

/// Several saved accounts are listed with none picked, and nothing is sent
/// before one is.
#[test]
fn one_of_several_accounts_is_picked_before_anything_is_sent() {
    let mut rt = window(Installed::Two);
    for line in [rescope::LEAD, "ada@example.com", "ada@work.example"] {
        assert!(says(&rt, line), "{line}: {:?}", words(&rt));
    }
    let need = need(&rt);
    press(&mut rt, &continue_key(&need));
    assert!(STARTS.with_borrow(Vec::is_empty), "sent before a pick");
    press(&mut rt, &account_key(&need, WORK));
    assert!(STARTS.with_borrow(Vec::is_empty), "a pick sent");
    press(&mut rt, &continue_key(&need));
    assert_eq!(STARTS.with_borrow(Clone::clone), [start(WORK)]);
}

/// Once the vault lists the permissions the step says to which account they
/// were added, and the dialog is done. Without its word the step says only
/// that the sign-in was made again. A permission still missing is named and
/// keeps the button. A permission left unticked is named, and the button
/// stays for another try.
#[test]
fn the_step_ends_only_once_every_permission_was_added() {
    let rt = window(Installed::Added);
    assert!(says(
        &rt,
        "The new permissions were added to ada@example.com."
    ));
    assert!(says(&rt, "Done") && !says(&rt, "Not now") && !says(&rt, ASKS));
    assert!(rect_of(&rt, &button_key(&need(&rt))).is_none());

    let rt = window(Installed::SignedIn);
    assert!(says(&rt, "Signed in to Google again") && says(&rt, "Done"));
    assert!(!words(&rt).iter().any(|line| line.contains("were added")));

    let rt = window(Installed::StillMissing(GMAIL[1].0));
    assert!(says(
        &rt,
        "Still missing: See and change your email settings and filters."
    ));
    assert!(says(&rt, "Not now"));
    assert!(rect_of(&rt, &button_key(&need(&rt))).is_some());

    let mut rt = window(Installed::Refused(GMAIL[1].0));
    assert!(says(
        &rt,
        "These permissions weren\u{2019}t allowed, so nothing was changed: See and change your \
         email settings and filters."
    ));
    assert!(says(&rt, "Not now"));
    let key = button_key(&need(&rt));
    press(&mut rt, &key);
    assert_eq!(STARTS.with_borrow(Clone::clone), [start(HOME)]);
}

/// A sign-in the vault says has all the permissions leaves the installation
/// done as it is; one it says lacks any doesn't.
#[test]
fn a_sign_in_known_to_have_the_permissions_leaves_nothing_to_do() {
    let mut rt = window(Installed::One);
    let all: Vec<&'static str> = GMAIL.iter().map(|(scope, _)| *scope).collect();
    rt.update(move |s, _| workspace_granted(s, &[Some(all)]));
    settle(&mut rt, 3);
    assert!(says(&rt, "Done") && !says(&rt, "Not now"));
    assert!(!says(&rt, ASKS) && !says(&rt, "Google Workspace"));

    rt.update(|s, _| workspace_granted(s, &[Some(vec![GMAIL[0].0])]));
    settle(&mut rt, 3);
    assert!(says(&rt, "Not now") && says(&rt, ASKS));
}

/// A window that may only look sends nothing.
#[test]
fn a_press_the_gate_refuses_adds_nothing() {
    let mut rt = window(Installed::One);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    let key = button_key(&need(&rt));
    press(&mut rt, &key);
    assert!(STARTS.with_borrow(Vec::is_empty));
    assert!(says(&rt, ASKS));
}
