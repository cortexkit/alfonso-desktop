//! The key store before a sign-in, and the saved account read again. The
//! stand-in for the key store answers when a test says so; no test here
//! reaches the computer's own.

use alfonso_fed::login::{Completion, SignIn};
use alfonso_fed::{JoinPlatform, KeyStoreFailure};

use super::*;

const TITLE: &str = "Alfonso can't keep your sign-in on this computer yet";
const ASKS: &str = "This computer's key store may ask you to unlock it.";
const AGAIN: &str = "Try again";
const OFFER: &str = "Join your account";
const UNREADABLE: &str = "Account details can’t be read";

fn not_joined() -> RuntimeState {
    RuntimeState::NotJoined { reason: None }
}

fn window(state: RuntimeState, platform: JoinPlatform) -> Runtime<App> {
    let mut rt = account_window(state);
    rt.update(|s, _| {
        s.panes.computers.account.key_store_waits(platform);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    crate::gate::take_authorized();
    rt
}

/// The key store's answer to the check begun last, `None` for no answer
/// within a second.
fn answer(rt: &mut Runtime<App>, answer: Option<Result<(), KeyStoreFailure>>) {
    rt.update(|s, _| {
        let account = &mut s.panes.computers.account;
        account.record_key_store(account.key_store_check(), answer);
    });
    settle(rt, 3);
}

/// Checks of the key store, readings of the saved account and requests to
/// join, so far.
fn asked(rt: &Runtime<App>) -> [usize; 3] {
    rt.state.panes.computers.account.key_store_asked()
}

/// What went out to the account service for a sign-in.
fn sent(rt: &Runtime<App>) -> &[Action] {
    &rt.state.panes.computers.account.requests
}

/// The buttons on the account's card, by what a screen reader calls them.
fn card_buttons(rt: &Runtime<App>) -> Vec<String> {
    let key = format!("computers-{}-account-steps", pane_id(rt));
    let elements = rt.elements();
    let card = elements
        .iter()
        .find(|e| e.key.as_deref() == Some(&key) && !e.exiting)
        .expect("the account's card");
    let inside = format!("{}/", card.path);
    elements
        .iter()
        .filter(|e| e.role == "button" && !e.exiting && e.path.starts_with(&inside))
        .filter_map(|e| e.label.clone())
        .collect()
}

#[test]
fn a_key_store_that_keeps_nothing_stops_the_sign_in_before_anything_is_sent() {
    let missing = "It keeps it in the system's key store, and none is running. Install one, such \
                   as GNOME Keyring or KWallet, sign in to your computer again, then try again.";
    let no_default = "It keeps it in the system's key store, and this computer has none yet. \
                      Create one in Passwords and Keys or KWalletManager and make it the \
                      default, then try again.";
    let locked =
        "It keeps it in the system's key store, which is locked. Unlock it, then try again.";
    let mac = "It keeps it in your login keychain, which can't be used right now. Unlock it in \
               Keychain Access, then try again.";
    let windows = "It keeps it in Windows Credential Manager, which can't be used right now. Sign \
                   out of Windows and in again, then try again.";
    use JoinPlatform::{Linux, MacOs, Windows};
    use KeyStoreFailure::{NoAnswer, NoDefaultStore, NoService, NotKept, Refused};
    for (platform, failure, words) in [
        (Linux, NoService, missing),
        (Linux, NoDefaultStore, no_default),
        (Linux, Refused, locked),
        (Linux, NoAnswer, locked),
        (Linux, NotKept, locked),
        (MacOs, Refused, mac),
        (Windows, Refused, windows),
    ] {
        let mut rt = window(not_joined(), platform);
        // The offer itself, by pointer.
        let join = labelled(&rt, OFFER).expect("the offer to join");
        click(&mut rt, join);
        assert!(labelled(&rt, OFFER).is_some(), "nothing flashes up");
        press(&mut rt, Key::Text("i".into()));
        assert_eq!(asked(&rt), [1, 0, 0], "one check at a time");
        answer(&mut rt, Some(Err(failure)));
        assert!(shows(&rt, TITLE) && shows(&rt, words), "{failure:?}");
        assert_eq!(card_buttons(&rt), [AGAIN]);
        press(&mut rt, Key::Escape);
        assert!(shows(&rt, TITLE), "there is nothing to cancel");

        press(&mut rt, Key::Enter);
        assert_eq!(asked(&rt), [2, 0, 0]);
        answer(&mut rt, Some(Ok(())));
        assert!(labelled(&rt, "Passkey").is_some(), "it goes on by itself");
        assert!(crate::gate::take_authorized().is_empty());

        // A way to sign in, by its key.
        press(&mut rt, Key::Text("5".into()));
        press(&mut rt, Key::Text("5".into()));
        assert_eq!(asked(&rt), [3, 0, 0]);
        answer(&mut rt, Some(Err(failure)));
        assert!(shows(&rt, TITLE) && shows(&rt, words), "{failure:?}");
        assert!(sent(&rt).is_empty(), "the account service heard of it");

        // Trying again is a press of its own, for the same sign-in.
        let again = labelled(&rt, AGAIN).expect("Try again");
        click(&mut rt, again);
        let way = Action::Way(Way::Passkey);
        let operation = way.operation("").unwrap();
        assert_eq!(
            crate::gate::take_authorized(),
            [operation.clone(), operation]
        );
        assert!(sent(&rt).is_empty());
        answer(&mut rt, Some(Ok(())));
        assert_eq!(sent(&rt), [way]);
        assert_eq!(asked(&rt), [4, 0, 0]);
    }
}

#[test]
fn a_try_again_the_gate_refuses_asks_nothing() {
    let mut rt = window(not_joined(), JoinPlatform::Linux);
    press(&mut rt, Key::Text("i".into()));
    answer(&mut rt, Some(Ok(())));
    press(&mut rt, Key::Text("5".into()));
    answer(&mut rt, Some(Err(KeyStoreFailure::Refused)));
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::default());
    press(&mut rt, Key::Enter);
    assert_eq!(asked(&rt), [2, 0, 0]);
    assert!(shows(&rt, TITLE));
}

#[test]
fn cancelling_the_wait_for_the_key_store_ends_it_and_a_late_answer_changes_nothing() {
    for by_key in [true, false] {
        for late in [Ok(()), Err(KeyStoreFailure::Refused)] {
            let mut rt = window(not_joined(), JoinPlatform::Linux);
            press(&mut rt, Key::Text("i".into()));
            let check = rt.state.panes.computers.account.key_store_check();
            answer(&mut rt, None);
            assert!(shows(&rt, ASKS));
            assert_eq!(card_buttons(&rt), ["Cancel"]);
            if by_key {
                press(&mut rt, Key::Escape);
            } else {
                let cancel = labelled(&rt, "Cancel").expect("Cancel");
                click(&mut rt, cancel);
            }
            assert!(labelled(&rt, OFFER).is_some() && !shows(&rt, ASKS));
            for reply in [None, Some(late)] {
                rt.update(|s, _| {
                    s.panes.computers.account.record_key_store(check, reply);
                });
                settle(&mut rt, 3);
                assert!(labelled(&rt, OFFER).is_some(), "{reply:?}");
                assert!(!shows(&rt, ASKS) && !shows(&rt, TITLE), "{reply:?}");
            }
            assert!(labelled(&rt, "Passkey").is_none());
            assert!(sent(&rt).is_empty());

            // The next press asks anew.
            press(&mut rt, Key::Text("i".into()));
            answer(&mut rt, Some(Ok(())));
            assert!(labelled(&rt, "Passkey").is_some());
        }
    }
}

/// Minutes can lie between picking a way and the end of the sign-in, and the
/// key store may have been locked meanwhile.
#[test]
fn the_key_store_is_asked_once_more_before_the_request_to_join() {
    let mut rt = window(not_joined(), JoinPlatform::Linux);
    press(&mut rt, Key::Text("i".into()));
    answer(&mut rt, Some(Ok(())));
    press(&mut rt, Key::Text("1".into()));
    answer(&mut rt, Some(Ok(())));
    rt.update(|s, _| {
        s.panes.computers.account.record_device_reply(
            Way::GitHub,
            "WDJB-MJHT",
            "https://example.test/device",
        );
    });
    settle(&mut rt, 3);
    assert!(shows(&rt, "WDJB-MJHT"));
    rt.update(|s, _| {
        let reply = br#"{"account_jwt": "sample", "signin_context": "sample"}"#;
        let sign_in = SignIn::complete(reply, std::time::Instant::now()).unwrap();
        s.panes.computers.account.record_signed_in(sign_in);
    });
    settle(&mut rt, 3);
    assert_eq!(asked(&rt), [3, 0, 0], "no request before the answer");
    answer(&mut rt, Some(Err(KeyStoreFailure::Refused)));
    assert!(shows(&rt, TITLE));
    crate::gate::take_authorized();

    // The finished sign-in is still there: nobody signs in twice.
    press(&mut rt, Key::Enter);
    assert_eq!(
        crate::gate::take_authorized(),
        [Action::Way(Way::GitHub).operation("").unwrap()]
    );
    assert_eq!(asked(&rt), [4, 0, 0]);
    answer(&mut rt, Some(Ok(())));
    assert_eq!(asked(&rt), [4, 0, 1]);
    assert_eq!(sent(&rt), [Action::Way(Way::GitHub)]);
}

/// The reading of the saved account ended, with this state if it changed.
fn read_again(rt: &mut Runtime<App>, state: Option<RuntimeState>) {
    rt.update(|s, _| s.panes.computers.account.record_reopened(state));
    settle(rt, 3);
}

#[test]
fn an_unlocked_store_brings_the_joined_account_back_without_a_new_sign_in() {
    let mut rt = window(RuntimeState::Unavailable, JoinPlatform::Linux);
    assert!(shows(&rt, UNREADABLE));
    assert_eq!(card_buttons(&rt), [AGAIN, "Hold to leave your account"]);
    let button = |rt: &Runtime<App>| labelled(rt, AGAIN).expect("Try again");
    let place = button(&rt);
    press(&mut rt, Key::Enter);
    assert_eq!(asked(&rt), [0, 1, 0]);
    assert!(!shows(&rt, ASKS), "nothing flashes up");

    let waits = |rt: &mut Runtime<App>, limit: bool| {
        rt.update(|s, _| s.panes.computers.account.record_reopen_waits(limit));
        settle(rt, 3);
    };
    waits(&mut rt, false);
    assert!(shows(&rt, ASKS));
    assert_eq!(button(&rt), place, "nothing moved");
    press(&mut rt, Key::Enter);
    waits(&mut rt, true);
    assert!(!shows(&rt, ASKS) && shows(&rt, UNREADABLE));

    // The system's window still stands open: pressing again waits for the
    // same answer, and says so.
    click(&mut rt, place);
    waits(&mut rt, false);
    assert!(shows(&rt, ASKS));
    assert_eq!(asked(&rt), [0, 1, 0], "the person is asked once");

    // Still locked: the card stays and says so.
    read_again(&mut rt, None);
    assert!(shows(&rt, UNREADABLE) && !shows(&rt, ASKS));
    press(&mut rt, Key::Enter);
    assert_eq!(asked(&rt), [0, 2, 0]);

    // Nobody waits any more when the person unlocks it, and the account is
    // back all the same.
    waits(&mut rt, true);
    read_again(&mut rt, Some(joined()));
    assert!(!shows(&rt, UNREADABLE));
    assert!(shows(&rt, rules::desktop::MEMBER));
    assert!(sent(&rt).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

/// The file of the saved account can't be opened, as on a full disk. The card
/// says so, Try again presses the next try on, and the account is there as soon
/// as one opens it.
#[test]
fn an_account_file_that_cant_be_opened_says_so_until_it_can() {
    use rules::desktop::NotOpened;
    let mut rt = window(not_joined(), JoinPlatform::Linux);
    rt.update(|s, _| {
        s.panes.computers.account = Default::default();
        let account = &mut s.panes.computers.account;
        account.record_not_opened(NotOpened::Unusable);
    });
    settle(&mut rt, 3);
    assert!(
        shows(&rt, UNREADABLE),
        "nothing says why the account is gone"
    );
    assert_eq!(card_buttons(&rt), [AGAIN]);
    press(&mut rt, Key::Enter);
    assert_eq!(sent(&rt), [Action::Reopen]);
    let again = labelled(&rt, AGAIN).expect("Try again");
    click(&mut rt, again);
    assert_eq!(sent(&rt).len(), 2);
    assert!(crate::gate::take_authorized().is_empty(), "it only reads");
}

#[test]
fn coming_back_to_the_window_reads_the_account_once_in_ten_seconds() {
    let mut rt = window(RuntimeState::Unavailable, JoinPlatform::Linux);
    rt.window_focus(true);
    rt.frame(0.);
    let back_after = |rt: &mut Runtime<App>, away: f64| {
        rt.window_focus(false);
        rt.frame(0.);
        rt.frame(away);
        rt.window_focus(true);
        rt.frame(0.);
    };
    assert_eq!(asked(&rt), [0, 0, 0]);
    back_after(&mut rt, 1.);
    assert_eq!(asked(&rt), [0, 1, 0]);
    assert!(!shows(&rt, ASKS));
    back_after(&mut rt, 60.);
    assert_eq!(asked(&rt), [0, 1, 0], "the first one still waits");

    // Closing the system's window ends the reading and brings the person
    // back here: they aren't asked again at once.
    read_again(&mut rt, None);
    assert!(shows(&rt, UNREADABLE));
    back_after(&mut rt, 0.);
    back_after(&mut rt, 9.);
    assert_eq!(asked(&rt), [0, 1, 0]);
    back_after(&mut rt, 1.1);
    assert_eq!(asked(&rt), [0, 2, 0]);
    read_again(&mut rt, Some(joined()));
    back_after(&mut rt, 60.);
    assert_eq!(asked(&rt), [0, 2, 0]);
}

/// Reading can open a window of the system's, so it is only done for a person
/// who has seen why.
#[test]
fn coming_back_reads_nothing_before_the_card_was_shown() {
    let mut rt = window(not_joined(), JoinPlatform::Linux);
    rt.window_focus(true);
    rt.update(|s, tx| s.open_view_keyed(crate::views::SETTINGS_PLACE, tx));
    settle(&mut rt, 3);
    rt.update(|s, _| {
        s.panes
            .computers
            .account
            .record_state(RuntimeState::Unavailable);
    });
    settle(&mut rt, 3);
    let back = |rt: &mut Runtime<App>| {
        rt.window_focus(false);
        rt.frame(0.);
        rt.window_focus(true);
        rt.frame(0.);
    };
    back(&mut rt);
    assert_eq!(asked(&rt), [0, 0, 0]);
    rt.update(|s, tx| s.open_view_keyed(crate::views::COMPUTERS_PLACE, tx));
    settle(&mut rt, 3);
    back(&mut rt);
    assert_eq!(asked(&rt), [0, 1, 0]);
}

#[test]
fn a_look_only_window_and_a_picture_never_ask_the_key_store() {
    for (state, label, key) in [
        (not_joined(), OFFER, Key::Text("i".into())),
        (RuntimeState::Unavailable, AGAIN, Key::Enter),
    ] {
        let mut rt = window(state, JoinPlatform::Linux);
        rt.update(|s, _| s.windows.first_mut().gate.look_only());
        let button = labelled(&rt, label).expect("the card's button");
        click(&mut rt, button);
        press(&mut rt, key);
        assert_eq!(asked(&rt), [0, 0, 0], "{label}");
    }
    // The account library, which every request to the key store goes through,
    // is only there in the person's own window.
    for (headless, scripted, review) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        crate::instance::Run::classify(false, headless, scripted, false, review)
            .account(|| panic!("a run that only looks opened the account"));
    }
}
