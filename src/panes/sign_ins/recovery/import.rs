//! The calls of the dialog that takes the other computers' recovery key
//! ([`crate::dialog::recovery_import`]): the system's passkey window that
//! opens a passkey file, the vault's import, and the read that settles an
//! import whose answer was lost. Continue's one press starts them; the
//! passkey window's answer sends the one import of that press, but only
//! while the same dialog waits for it on the same page. Nothing is sent
//! again on its own.

use alfonso_core::sign_ins::key_import::{Open, Step};
use alfonso_core::sign_ins::passkey_file::Made;
use alfonso_core::wire::recovery::import::{self as wire, PasskeyFile};
use alfonso_core::wire::recovery::{Failure, Status, decode_status};
use rune::Tx;
use subc_client_rs::CallError;

use super::driver::{Call, Purpose, known, log_failure, passkey_answer, read, send};
use crate::dialog::recovery_import::{self as dialog, Opened};
use crate::shown::Shown;
use crate::state::{App, WindowId};

/// The import dialog in `window`, if that window still shows it and the
/// dialog still waits on the press numbered `attempt`.
fn opened(s: &mut App, window: WindowId, attempt: u64) -> Option<&mut Opened> {
    if !s.windows.has(window) {
        return None;
    }
    dialog::opened_mut(s, window).filter(|opened| opened.attempt == attempt)
}

/// Opens the system's passkey window on the chosen passkey file, from
/// Continue's press, numbered `attempt`: the passkey its header names, with
/// its PRF (the passkey's way of turning an input into a secret only it can
/// make again) run over the input the header holds. The one answer comes
/// back through the page's inbox.
pub(crate) fn open_passkey_file(s: &mut App, window: WindowId, attempt: u64) {
    let header = opened(s, window, attempt).and_then(|opened| {
        opened
            .file
            .as_ref()
            .and_then(|file| PasskeyFile::read(file.bytes()))
    });
    let answer = passkey_answer(s, Purpose::ImportPasskey(window, attempt));
    match header {
        Some(header) => {
            let system = Shown::peek(&s.panes.sign_ins).recovery.passkey.clone();
            system.open(Open::of(&header), answer);
        }
        // The step lets Continue go only for a file whose header was read.
        None => answer(Made::Failed("the chosen file has no passkey header".into())),
    }
}

/// The passkey window's answer: the passkey's PRF output for the file sends
/// the one import of the press that opened the window. When the dialog has
/// closed, waits on a later press, or the window shows another page,
/// nothing is sent, and the answer is wiped with `made`.
pub(super) fn passkey_answered(
    s: &mut App,
    window: WindowId,
    attempt: u64,
    made: Made,
    tx: &mut Tx,
) {
    let view = s.windows.has(window).then(|| s.view_of(window).id.clone());
    let Some(opened) = opened(s, window, attempt) else {
        return;
    };
    if opened.view != view {
        alfonso_core::log_line!(
            "recovery import: the window showed another page, so the key wasn't sent"
        );
        // The window was answered for a press that no longer stands.
        opened.step.passkey_answered(Made::Cancelled);
        return;
    }
    let Some(prf_output) = opened.step.passkey_answered(made) else {
        return;
    };
    let Some(file) = opened.file.as_ref() else {
        return;
    };
    let request = wire::passkey_file_request(&opened.target.expect_id, file.bytes(), &prf_output);
    drop(prf_output);
    send(
        s,
        Call::Secret(request),
        Purpose::Import(window, attempt),
        tx,
    );
}

/// The vault's answer to the import. Its state, on success, is the page's
/// new reading of the key; a refusal wipes what core says it must, and a
/// lost answer is settled by a read. Only the dialog still waiting on the
/// press numbered `attempt` takes the answer; what it says of the vault's
/// state reaches the page whichever press it answers.
pub(super) fn answered(
    s: &mut App,
    window: WindowId,
    attempt: u64,
    reply: Result<&[u8], &CallError>,
    tx: &mut Tx,
) {
    let answer = wire::decode_import(reply);
    log_failure("import", answer.as_ref().err());
    if let Ok(status) = &answer {
        known(s, Ok(status.clone()));
    }
    let refused =
        matches!(&answer, Err(failure) if !matches!(failure, Failure::Lost | Failure::Unreadable));
    let lost = matches!(&answer, Err(Failure::Lost | Failure::Unreadable));
    if let Some(opened) = opened(s, window, attempt) {
        let wipe = opened.step.answered(&opened.target, answer);
        dialog::wipe(opened, wipe);
        wipe_when_done(opened);
    }
    if lost {
        send(
            s,
            Call::Vault(alfonso_core::wire::recovery::status_request()),
            Purpose::ImportCheck(window, attempt),
            tx,
        );
    } else if refused {
        // A refusal changed nothing, but the vault's state may have moved
        // meanwhile, as when another change started or finished.
        read(s, tx);
    }
}

/// The read after a lost answer: whether the vault took the key.
pub(super) fn checked(
    s: &mut App,
    window: WindowId,
    attempt: u64,
    reply: Result<&[u8], &CallError>,
) {
    let status: Result<Status, Failure> = decode_status(reply);
    known(s, status.clone());
    if let Some(opened) = opened(s, window, attempt) {
        opened
            .step
            .status_read(&opened.target, status.as_ref().ok());
        wipe_when_done(opened);
    }
}

/// Once the key is taken, nothing the person gave is needed again.
fn wipe_when_done(opened: &mut Opened) {
    if opened.step == Step::Done {
        opened.words.clear();
        crate::ui::secret_words::wipe(&mut opened.password);
        opened.file = None;
    }
}
