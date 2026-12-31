//! The card before a sign-in this computer couldn't keep, and the card for a
//! saved account that can't be read.

use super::*;
use OwnStanding::Absent;

const ASKS: &str = "This computer’s key store may ask you to unlock it.";

/// What the card shows, top to bottom: its title, lines and buttons.
fn drawn(state: &Joining) -> (Option<&'static str>, Vec<String>) {
    let (title, parts) = steps(state, Absent, false, None, false, false, (0, Zone::Utc));
    let parts = parts
        .into_iter()
        .flat_map(|part| match part {
            Part::Line(line) => vec![line.words],
            Part::Buttons(buttons) => buttons
                .into_iter()
                .map(|button| {
                    let look = match button.look {
                        Look::Primary => "primary",
                        Look::Hold => "hold",
                        _ => "plain",
                    };
                    format!("[{} {look} {}]", button.label, button.action.key().unwrap())
                })
                .collect(),
            _ => panic!("a code or a field"),
        })
        .collect();
    (title, parts)
}

#[test]
fn a_key_store_that_keeps_nothing_says_the_way_out_on_each_system() {
    for (store, words) in KeyStore::ALL.into_iter().zip([
        "It keeps it in the system’s key store, and none is running. Install one, such as GNOME \
         Keyring or KWallet, sign in to your computer again, then try again.",
        "It keeps it in the system’s key store, and this computer has none yet. Create one in \
         Passwords and Keys or KWalletManager and make it the default, then try again.",
        "It keeps it in the system’s key store, which is locked. Unlock it, then try again.",
        "It keeps it in your login keychain, which can’t be used right now. Unlock it in Keychain \
         Access, then try again.",
        "It keeps it in Windows Credential Manager, which can’t be used right now. Sign out of \
         Windows and in again, then try again.",
    ]) {
        let state = Joining::NoKeyStore(store);
        assert_eq!(
            drawn(&state),
            (
                Some("Alfonso can’t keep your sign-in on this computer yet"),
                vec![words.into(), "[Try again primary Enter]".into()]
            )
        );
        assert_eq!(key("enter", &state, true, None), Some(Action::TryKeyStore));
        assert_eq!(key("escape", &state, true, None), None);
    }
}

#[test]
fn a_key_store_that_takes_long_says_what_it_waits_for_and_can_be_cancelled() {
    let state = Joining::AskingKeyStore;
    assert_eq!(
        drawn(&state),
        (
            Some("Joining your account"),
            vec![ASKS.into(), "[Cancel plain Esc]".into()]
        )
    );
    assert_eq!(key("escape", &state, true, None), Some(Action::Stop));
}

#[test]
fn saved_details_that_cant_be_opened_say_why_and_only_offer_to_try_again() {
    for (why, words) in [
        (
            NotOpened::Unusable,
            "Alfonso can’t open its saved account details on this computer. Check that the disk \
             isn’t full, then try again.",
        ),
        (
            NotOpened::Newer,
            "A newer version of Alfonso saved your account details. Update Alfonso to use them.",
        ),
    ] {
        let state = Joining::NotOpened(why);
        assert_eq!(
            drawn(&state),
            (
                Some("Account details can’t be read"),
                vec![words.into(), "[Try again primary Enter]".into()]
            )
        );
        assert_eq!(key("enter", &state, true, None), Some(Action::Reopen));
        assert_eq!(key("d", &state, true, None), None, "nothing to leave");
    }
}

/// macOS asks again at Try again, so its words name the answer that helps.
#[test]
fn an_unreadable_account_says_what_to_do_on_each_system() {
    let macos = key_store_unread(true);
    assert!(macos.contains("choose Always Allow"));
    let others = key_store_unread(false);
    assert!(others.contains("If the key store is locked, unlock it"));
    assert!(!others.contains("macOS"));
}

#[test]
fn an_unreadable_account_offers_to_try_again_before_leaving() {
    let shown = |asking| drawn(&Joining::Unavailable { asking });
    let (title, mut parts) = shown(false);
    assert_eq!(title, Some("Account details can’t be read"));
    assert_eq!(
        parts,
        [
            key_store_unread(cfg!(target_os = "macos")),
            "[Try again primary Enter]",
            "[Hold to leave your account hold d]",
        ]
    );
    // What it waits for stands below all that, so nothing moves.
    parts.push(ASKS.into());
    assert_eq!(shown(true).1, parts);
    for asking in [false, true] {
        let state = Joining::Unavailable { asking };
        assert_eq!(key("enter", &state, true, None), Some(Action::Reopen));
        assert_eq!(key("d", &state, true, None), Some(Action::Leave));
        assert_eq!(key("escape", &state, true, None), None);
    }
}
