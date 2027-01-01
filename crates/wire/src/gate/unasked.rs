//! What an assistive press may do without the computer's own check first.
//!
//! A press through the accessibility interface may come from a screen reader
//! or from another program that steers the screen, so the gate has the
//! computer ask the person before it lets one through ([`super::Gate`]).
//! These tables hold the exceptions based on the operation alone. A refusal
//! that does no more than expiry needs proof from the approval reader
//! ([`super::Gate::press_decline_once`]), not a match on its kind or words.
//! Two presses don't come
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

const SIGNS: &str = "Nothing is sent without a signature, and this app’s signer has the system \
                     verify it’s the person before each one.";

/// Operations whose press always opens "Verify it's you" before changing
/// anything. Asking first would ask the person twice for one press.
/// A module's check only qualifies if its operation cannot change anything
/// without the check, on every version that serves it and at every safety level.
pub const VERIFIES: &[Unasked] = &[
    every(
        super::REVIEW_APPROVE,
        "Approve on a full review opens the check in the same step ([`super::Gate::press_verifying`]).",
    ),
    every("presence.approve", SIGNS),
    every("vault_card.allow", SIGNS),
    every(
        "recovery_transfer.allow",
        "The giving vault must advertise this method on the current connection. It asks the person \
         itself, naming what is given to whom, so a press by another program gives nothing away.",
    ),
    every(
        "recovery.lock_confirm",
        "The vault asks ‘Verify it’s you’ at every safety level before it accepts the entry.",
    ),
    every("fleet_secret_card.allow", SIGNS),
    every("settings_card.approve", SIGNS),
    every("lasting_card.allow", SIGNS),
    every("lasting_review.apply", SIGNS),
    every(
        crate::wire::start_anew::KIND,
        "The vault verifies it’s the person before anything changes, at every safety level, \
         even when it has no identity item. An assistive press on its own changes nothing.",
    ),
    Unasked {
        kind: crate::wire::shared_permissions_use::KIND,
        choice: Some("allow"),
        why: "Allow them here lets the vault verify it’s the person before restoring access. \
              If there’s nothing to verify, the request changes nothing.",
    },
    Unasked {
        kind: "fleet.setting_publish",
        choice: Some("publish"),
        why: "Apply on a shared limit signs the limit, and the signer verifies it’s the person. \
              Try again sends the earlier signature again, so it asks.",
    },
    every(crate::setting_renewal::KIND, SIGNS),
    every(
        "account.delete",
        "The finished hold asks the service for the system’s check before the one request to \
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
        "Opening Alfonso again is the way out of a page that is there because the service won’t \
         talk to this copy. It opens the installed app.",
    ),
    every(
        "app.trust",
        "The page is there because the service won’t talk to this copy, and the service verifies \
         it’s the person before it trusts a build.",
    ),
    every("setup.start", SETUP),
    every("setup.answer", SETUP),
    every("setup.words", SETUP),
    every("setup.stop", SETUP),
    every("setup.open_app", SETUP),
    every("setup.add_computer.continue", ADDING_COMPUTER),
    every("setup.add_computer.sign_in", ADDING_COMPUTER),
    every("setup.add_computer.undo", ADDING_COMPUTER),
    every("setup.add_computer.retry", ADDING_COMPUTER),
    every("setup.add_computer.open_browser", ADDING_COMPUTER),
    every("setup.add_computer.reopen", ADDING_COMPUTER),
    every("setup.add_computer.hub_review", ADDING_COMPUTER),
    every("setup.add_computer.hub_answer", ADDING_COMPUTER),
    every(
        "doctor.fix",
        "A fix may be what brings the connection back. It runs the installed command, which any \
         program of this person can run.",
    ),
];

const SETUP: &str = "The first setup runs before there is a service to ask. It runs the \
                     installed command, which any program of this person can run.";

const ADDING_COMPUTER: &str = "Setup has no service connection to ask through. Accept asks \
    nothing itself, and any program of this person can run the installed command. Undo still \
    lets CortexKit verify it’s the person.";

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
        "It clears this window’s talk with the doctor.",
    ),
];

/// A pending removal can be abandoned, but never confirmed, by this exception.
pub const CANCELS_REMOVAL: &[Unasked] = &[every(
    "callosum.device_removal_other_cancel",
    "It stops a removal that hasn’t been confirmed. It can’t remove a device.",
)];

/// A pending computer addition expires with the same result as this no.
pub const DECLINES_ADDITION: &[Unasked] = &[Unasked {
    kind: "callosum.computer_add_decline",
    choice: Some("decline"),
    why: "It declines just the displayed request; it cannot add or take back a computer.",
}];

/// Why an assistive press may do `operation` unasked, if it may.
/// `connected`: whether the app has its connection now, at the press.
pub fn why(operation: &Operation, connected: bool) -> Option<&'static str> {
    let always = VERIFIES
        .iter()
        .chain(THIS_APP)
        .chain(CANCELS_REMOVAL)
        .chain(DECLINES_ADDITION);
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
        let mut kinds: Vec<_> = [
            VERIFIES,
            WITHOUT_CONNECTION,
            THIS_APP,
            CANCELS_REMOVAL,
            DECLINES_ADDITION,
        ]
        .into_iter()
        .flatten()
        .map(|row| row.kind)
        .collect();
        kinds.sort_unstable();
        assert!(kinds.windows(2).all(|pair| pair[0] != pair[1]), "{kinds:?}");
    }

    #[test]
    fn recovery_lock_alone_can_use_the_vaults_own_assistive_check() {
        use crate::wire::Op;
        assert!(
            why(
                &operation(Op::VaultRecoveryLockConfirm.name(), "digest"),
                true
            )
            .is_some()
        );
        for op in [
            Op::VaultRecoveryPrepare,
            Op::VaultRecoveryConfirm,
            Op::VaultRecoveryDiscard,
        ] {
            assert!(why(&operation(op.name(), "digest"), true).is_none());
        }
    }

    #[test]
    fn device_removal_only_lets_cancel_pass_without_assistive_confirmation() {
        for connected in [true, false] {
            assert!(
                why(
                    &operation("callosum.device_removal_other_cancel", ""),
                    connected
                )
                .is_some()
            );
            assert!(
                why(
                    &operation("callosum.device_removal_other_start", ""),
                    connected
                )
                .is_none()
            );
            assert!(
                why(
                    &operation("callosum.device_removal_other_confirm", ""),
                    connected
                )
                .is_none()
            );
        }
    }

    #[test]
    fn computer_add_only_lets_decline_pass_without_assistive_confirmation() {
        use crate::wire::Op;
        assert!(
            why(
                &operation(Op::CallosumComputerAddDecline.name(), "decline"),
                true
            )
            .is_some()
        );
        for (op, choice) in [
            (Op::CallosumComputerAddDecline, "confirm"),
            (Op::CallosumComputerAddConfirm, "review"),
            (Op::CallosumComputerAddConfirm, "confirm"),
            (Op::CallosumComputerAddTakeBack, "take-back"),
        ] {
            assert!(why(&operation(op.name(), choice), true).is_none());
        }
    }
}
