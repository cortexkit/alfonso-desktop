//! What an assistive press may do without the computer's own check first.
//!
//! A press through the accessibility interface may come from a screen reader
//! or from another program that steers the screen, so the gate has the
//! computer ask the person before it lets one through ([`super::Gate`]).
//! These tables hold the exceptions, each with its reason. Every kind of
//! operation that is in none of them is asked about. Two presses don't come
//! to that question at all, because they decide nothing: Check again on a
//! permission review whose answer was cut off, and Cancel of this app's own
//! pairing with a computer.

use super::Operation;

/// One kind of operation the gate lets an assistive press do unasked.
pub struct Unasked {
    pub kind: &'static str,
    /// The one choice this is about, where the same kind also has presses
    /// that must ask; none when it is about every operation of the kind.
    pub choice: Option<&'static str>,
    pub why: &'static str,
}

const fn every(kind: &'static str, why: &'static str) -> Unasked {
    Unasked {
        kind,
        choice: None,
        why,
    }
}

const SIGNS: &str = "Nothing is sent without a signature, and this app's signer has the system \
                     verify it's the person before each one.";

/// Operations whose press opens "Verify it's you" itself, always, before
/// anything is sent. Asking first would ask the person twice for one press.
/// Only checks this app opens are here. Where a module asks, whether it does
/// depends on its version and on what the computer can check, which the app
/// doesn't know at the press; those are asked about like any other.
pub const VERIFIES: &[Unasked] = &[
    every(
        super::REVIEW_APPROVE,
        "Approve on a full review opens the check in the same step ([`super::Gate::press_verifying`]).",
    ),
    every("presence.approve", SIGNS),
    every("vault_card.allow", SIGNS),
    every("fleet_secret_card.allow", SIGNS),
    every("settings_card.approve", SIGNS),
    every("lasting_card.allow", SIGNS),
    every("lasting_review.apply", SIGNS),
    Unasked {
        kind: "fleet.setting_publish",
        choice: Some("publish"),
        why: "Apply on a shared limit signs the limit, and the signer verifies it's the person. \
              Try again sends the earlier signature again, so it asks.",
    },
    every(crate::setting_renewal::KIND, SIGNS),
    every(
        "account.delete",
        "The finished hold asks the service for the system's check before the one request to \
         delete the account.",
    ),
];

/// Operations that need no connection, for which the check could not be
/// asked while there is none: the service shows it.
///
/// Whoever could cut the connection to skip the question gains nothing: the
/// same person's programs can run these commands themselves.
pub const WITHOUT_CONNECTION: &[Unasked] = &[
    every(
        "stack.start",
        "Starting CortexKit is what brings the connection back. It runs the installed command, \
         which any program of this person can run.",
    ),
    every(
        "app.open",
        "Opening Alfonso again is the way out of a page that is there because the service won't \
         talk to this copy. It opens the installed app.",
    ),
    every(
        "app.trust",
        "The page is there because the service won't talk to this copy, and the service verifies \
         it's the person before it trusts a build.",
    ),
    every("setup.start", SETUP),
    every("setup.answer", SETUP),
    every("setup.words", SETUP),
    every("setup.stop", SETUP),
    every("setup.open_app", SETUP),
    every(
        "doctor.fix",
        "A fix may be what brings the connection back. It runs the installed command, which any \
         program of this person can run.",
    ),
];

const SETUP: &str = "The first setup runs before there is a service to ask. It runs the \
                     installed command, which any program of this person can run.";

/// Operations that change nothing outside this app's own window, whatever
/// the connection.
pub const THIS_APP: &[Unasked] = &[
    every(
        "app.restart",
        "It closes and opens this app, and puts in place an update of it that \
         waits for that.",
    ),
    every("doctor.copy_command", "It copies words the page shows."),
    every(
        "doctor.choose_provider",
        "It opens a field and sends nothing.",
    ),
    every("doctor.preview", "It opens a view and sends nothing."),
    every(
        "doctor.fill_question",
        "It puts a suggested question into the field and sends nothing.",
    ),
    every(
        "doctor.restart_talk",
        "It clears this window's talk with the doctor.",
    ),
];

/// Why an assistive press may do `operation` unasked, if it may.
/// `connected`: whether the app has its connection now, at the press.
pub fn why(operation: &Operation, connected: bool) -> Option<&'static str> {
    let always = VERIFIES.iter().chain(THIS_APP);
    let unconnected = WITHOUT_CONNECTION.iter().filter(|_| !connected);
    always
        .chain(unconnected)
        .find(|row| {
            row.kind == operation.kind && row.choice.is_none_or(|only| only == operation.choice)
        })
        .map(|row| row.why)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn operation(kind: &'static str, choice: &str) -> Operation {
        Operation {
            kind,
            target: String::new(),
            choice: choice.into(),
        }
    }

    /// The commands that work with no service are unasked only while there
    /// is no connection, and only one choice of a shared limit's press is.
    #[test]
    fn an_exception_holds_only_where_its_reason_does() {
        for row in WITHOUT_CONNECTION {
            assert!(
                why(&operation(row.kind, ""), true).is_none(),
                "{}",
                row.kind
            );
            assert!(why(&operation(row.kind, ""), false).is_some());
        }
        for row in THIS_APP {
            assert!(why(&operation(row.kind, ""), true).is_some());
        }
        let shared = "fleet.setting_publish";
        assert!(why(&operation(shared, "publish"), true).is_some());
        assert!(why(&operation(shared, "retry"), true).is_none());
        for asked in ["update.start", "callosum.unpair", "config.apply"] {
            assert!(why(&operation(asked, ""), false).is_none(), "{asked}");
        }
    }

    #[test]
    fn no_kind_has_two_reasons() {
        let mut kinds: Vec<_> = [VERIFIES, WITHOUT_CONNECTION, THIS_APP]
            .into_iter()
            .flatten()
            .map(|row| row.kind)
            .collect();
        kinds.sort_unstable();
        assert!(kinds.windows(2).all(|pair| pair[0] != pair[1]), "{kinds:?}");
    }
}
