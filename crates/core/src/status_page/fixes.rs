//! What the app can do itself about a module that needs attention, in place
//! of the terminal command the module's health report ends with. Where one
//! of the app's own places already does what the command would, the status
//! page's strip offers that in the app, and the command stays in the
//! module's details for anyone who wants it. Each module whose fix lives in
//! the app is one row of [`FIXES`]: its id, and what the app must hold for
//! its fix to apply. Without that, the card stays as the module reported it.

use crate::sign_ins::groups;
use crate::sign_ins::rows::{RowAction, row_buttons};
use crate::sign_ins::state::State as Vault;
use crate::sign_ins::words::SIGN_IN_AGAIN;
use crate::wire::connectors::{Connector, State as RowState};

/// The words of the button that opens Sign-ins & keys
/// ([`crate::views::SIGN_INS_PLACE`]).
pub const OPEN_SIGN_INS: &str = "Open Sign-ins & keys";

/// What the app does in place of a module's reported command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fix {
    /// Starts the sign-in of the vault's login whose id is `row`, as that
    /// login's own Sign in again in Sign-ins & keys does.
    SignInAgain { row: String },
    /// Opens Sign-ins & keys with the vault's login whose id is `row`
    /// picked: the first of several that need signing in again.
    OpenSignIns { row: String },
}

impl Fix {
    /// The words on the button that does it.
    pub fn words(&self) -> &'static str {
        match self {
            Self::SignInAgain { .. } => SIGN_IN_AGAIN,
            Self::OpenSignIns { .. } => OPEN_SIGN_INS,
        }
    }
}

/// What the app holds that a fix can depend on.
#[derive(Clone, Copy, Debug, Default)]
pub struct Held<'a> {
    /// The vault's list of logins, only while it is fresh: read on the
    /// vault's connection as it is open now, with no newer read of it on
    /// its way. A list kept from an earlier visit to Sign-ins & keys may be
    /// out of date, so it is not given.
    pub vault_rows: Option<&'a [Connector]>,
}

impl<'a> Held<'a> {
    /// What the app holds, from the vault's state in Sign-ins & keys.
    pub fn new(vault: &'a Vault) -> Self {
        Self {
            // A list the vault can act on is one read since it opened, and
            // a start from it is what the fix sends.
            vault_rows: vault.rows().filter(|_| vault.rows_writable()),
        }
    }
}

/// What a module's fix needs the app to hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum When {
    /// The vault's list has a login that needs signing in again, whose own
    /// row in Sign-ins & keys offers Sign in again.
    VaultLoginNeedsSignIn,
}

/// One module whose fix the app does itself.
struct InApp {
    module_id: &'static str,
    when: When,
}

/// Every module whose fix the app does itself. Every other module's card
/// keeps the command its health report gives.
const FIXES: &[InApp] = &[InApp {
    // Credential Vault.
    module_id: "claustrum",
    when: When::VaultLoginNeedsSignIn,
}];

/// What the app does in place of `module_id`'s reported command, from what
/// it holds. None for a module with no row in [`FIXES`], or when what the
/// app holds doesn't show the trouble its fix is for: the app never guesses
/// from the report's words.
pub fn fix(module_id: &str, held: &Held<'_>) -> Option<Fix> {
    FIXES
        .iter()
        .filter(|row| row.module_id == module_id)
        .find_map(|row| row.when.fix(held))
}

/// Whether `module_id`'s fix depends on the vault's list, so the app keeps
/// the vault's connection open, and its list fresh, while a status page in
/// sight shows the module needing attention.
pub fn reads_vault(module_id: &str) -> bool {
    FIXES
        .iter()
        .any(|row| row.module_id == module_id && row.when.reads_vault())
}

impl When {
    fn reads_vault(self) -> bool {
        match self {
            Self::VaultLoginNeedsSignIn => true,
        }
    }

    fn fix(self, held: &Held<'_>) -> Option<Fix> {
        match self {
            Self::VaultLoginNeedsSignIn => {
                // In the order Sign-ins & keys lists them, so the first is
                // the one the place shows first.
                // A login listed under several sections is still one login.
                let mut needing: Vec<&str> = Vec::new();
                for row in groups(held.vault_rows?)
                    .into_iter()
                    .flat_map(|group| group.rows)
                    .filter(|row| needs_sign_in(row))
                {
                    if !needing.contains(&row.id.as_str()) {
                        needing.push(&row.id);
                    }
                }
                let row = needing.first()?.to_string();
                Some(if needing.len() == 1 {
                    Fix::SignInAgain { row }
                } else {
                    Fix::OpenSignIns { row }
                })
            }
        }
    }
}

/// A login the vault says needs signing in again, and whose row offers Sign
/// in again: not one kept on another computer, nor one of a kind the app
/// doesn't know.
fn needs_sign_in(row: &Connector) -> bool {
    row.status.state == RowState::NeedsSignIn
        && row_buttons(row, false, None)
            .iter()
            .any(|button| button.action == RowAction::SignInAgain)
}

#[cfg(test)]
mod tests;
