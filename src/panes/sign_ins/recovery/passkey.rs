//! The Passkey file strip under the Recovery key strip: what core's rules
//! say of the newest passkey file for the kept key
//! ([`alfonso_core::sign_ins::passkey_file`]), and its button, which opens
//! the dialog that makes one ([`crate::dialog::passkey_file`]). Opening it
//! sends nothing.

use alfonso_core::sign_ins::passkey_file::{self as rules, words};
use rune::{El, Tx};

use crate::dialog::one_holder::Held;
use crate::dialog::passkey_file;
use crate::state::{App, InWindow};

/// The strip's element, for tests and scenes.
pub(crate) const PASSKEY_STRIP: &str = "passkey-strip";
/// The strip's button.
pub(crate) const PASSKEY_ACTION: &str = "passkey-strip-action";

/// The separate file row when the key needs attention but this computer
/// can still make a passkey file for it.
pub(super) fn strip(s: &InWindow) -> Option<El> {
    let page = &s.panes.sign_ins.recovery;
    let face = rules::strip(
        page.known.status.as_ref(),
        page.passkey.offered(),
        s.model.now,
        s.zone(),
    )?;
    let button = super::strip_button(s, face.action, open).key(PASSKEY_ACTION);
    Some(
        super::strip_frame(
            s,
            words::TITLE,
            face.status.as_deref(),
            face.line,
            false,
            None,
            Some(button),
        )
        .key(PASSKEY_STRIP),
    )
}

/// Opens the dialog, unless another window shows a dialog for the recovery
/// key, which is brought forward instead.
fn open(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() || s.forward_to_holder(&Held::RecoveryKey, tx) {
        return;
    }
    passkey_file::open(s, tx.window_key());
    tx.instant();
}
