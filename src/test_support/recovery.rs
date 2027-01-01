//! Plays back the vault's status answers without opening a daemon connection.

use alfonso_core::wire::Request;
use rune::Tx;
use subc_client_rs::CallError;

use crate::panes::sign_ins::recovery::{self, Answer, Purpose};
use crate::shown::Shown;
use crate::state::{App, Which};

pub fn hold_status(s: &mut App) {
    Shown::quiet(&mut s.panes.sign_ins)
        .recovery
        .driver
        .hold_status = true;
}

pub fn status_requested(s: &App) -> bool {
    Shown::peek(&s.panes.sign_ins).recovery.driver.reading
}

pub fn answer_status(s: &mut App, tx: &mut Tx, reply: Result<Vec<u8>, CallError>) {
    assert!(
        status_requested(s),
        "the vault has not been asked for its status"
    );
    recovery::receive_for_test(s, Purpose::Status, Answer::Vault(reply), tx);
}

/// Requests captured by the same vault stand-in as the held status read.
pub fn lock_calls(s: &App) -> &[Request] {
    &Shown::peek(&s.panes.sign_ins)
        .recovery
        .driver
        .held_lock_calls
}

pub fn answer_lock(s: &mut App, tx: &mut Tx, reply: Result<Vec<u8>, CallError>) {
    assert!(crate::area::confirming_vault_lock(s).is_some());
    recovery::receive_for_test(s, Purpose::LockConfirm, Answer::Vault(reply), tx);
}

pub fn import_target(
    s: &App,
    which: impl Which,
) -> Option<&alfonso_core::sign_ins::key_import::Target> {
    crate::dialog::recovery_import::opened_in(s, which).map(|opened| &opened.target)
}
