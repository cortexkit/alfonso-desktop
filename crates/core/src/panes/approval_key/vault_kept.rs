//! What a computer without a key store of its own says about approvals: the
//! Credential Vault keeps the key there, the CortexKit service asks for the
//! account's password before each signature, and only some requests can be
//! answered with it.

use super::{PASSWORD_ONLY, Row, RowAction, SET_UP_AGAIN, TURN_OFF, Tone};

/// While the vault makes and registers the key. It asks the person nothing.
pub const SETTING_UP: &str = super::first_allow::MOMENT;
/// Under this computer's row once approvals are on.
pub const SCOPE: &str = "Approves permissions and secrets here. Settings and other computers need \
                         your phone.";
/// This computer's row while Connected Devices names a key nobody here has,
/// such as one from a keyring that is gone. Its button takes that key away.
pub const ANOTHER_KEY: &str = "Another key is registered on this computer. Set up again removes \
                               it, and this computer then approves with a new one.";
/// The note after a Set up again that found yet another key registered.
pub const ANOTHER_SINCE: &str = "Another key was registered here meanwhile, so nothing was \
                                 removed.";

/// On a request, after the CortexKit service found no password to ask for.
pub const NO_PASSWORD: &str = "Your account on this computer has no password, so this computer \
                               can\u{2019}t check that it\u{2019}s you. Set one, or answer on your \
                               phone.";

/// This computer's row with the vault's key registered.
pub(super) fn on() -> Row {
    Row {
        scope: Some(SCOPE),
        ..Row::plain(PASSWORD_ONLY, Tone::Warn, TURN_OFF, RowAction::TurnOff)
    }
}

pub(super) fn another_key() -> Row {
    Row::plain(ANOTHER_KEY, Tone::Warn, SET_UP_AGAIN, RowAction::SetUpAgain)
}

/// The row of the paired computer `other`, whose requests need a key this
/// computer has no store for.
pub(super) fn paired(other: &str) -> Row {
    Row::plain(
        format!("Answer {other}\u{2019}s requests on your phone."),
        Tone::Off,
        "",
        RowAction::Busy,
    )
}
