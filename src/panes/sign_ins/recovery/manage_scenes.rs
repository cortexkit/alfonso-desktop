//! A plainly kept recovery key's row on Sign-ins & keys and its Manage
//! dialog, drawn for pictures from the vault's pinned status samples with
//! the file members and the day put in, in memory. Every scene's window only
//! looks: nothing is sent or saved.

use alfonso_core::sign_ins::recovery::Known;
use alfonso_core::sign_ins::recovery::manage::Stale;
use alfonso_core::sign_ins::recovery_choice::Flow;
use alfonso_core::wire::recovery::{FileMade, Status, decode_status};

use crate::dialog::{recovery_choice, recovery_manage};
use crate::panes::sign_ins::scenes::{Preview, show};
use crate::state::{App, SCENE};
use crate::system_passkey::{Scripted, System};

macro_rules! status_sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../../../fixtures/recovery-status-desktop-v1/",
            $name
        ))
    };
}

/// 12 Dec 2026, 12:00 UTC: the day shown in the pictures.
const DAY: i64 = 1_797_076_800_000;

/// `sample` set up on the pictures' day.
fn status(sample: &str) -> Status {
    let mut status = decode_status(Ok(sample.as_bytes())).expect("a pinned status sample");
    status.kept_at_ms = Some(DAY);
    status
}

/// The kept sample the other computers agree on, with a passkey file and a
/// password file made on the pictures' day as `passkey` and `password` say.
fn kept(passkey: bool, password: bool) -> Status {
    let made = |made: bool| {
        if made {
            FileMade::At(DAY)
        } else {
            FileMade::None
        }
    };
    let mut status = status(status_sample!("status.kept-agreeing.json"));
    status.passkey_file_made_at_ms = made(passkey);
    status.password_file_made_at_ms = made(password);
    status
}

/// Sign-ins & keys with `status` read, on a computer whose system makes
/// passkeys (the scripted window) when `passkey` says, as a Mac does, or
/// none, as on Linux.
fn page(s: &mut App, status: Status, passkey: bool) {
    show(s, Preview::Rest);
    let recovery = &mut s.panes.sign_ins.recovery;
    recovery.known = Known {
        status: Some(status),
        failure: None,
    };
    recovery.passkey = if passkey {
        System::scripted(Scripted::new([]))
    } else {
        System::none()
    };
}

/// The page with Manage open over it, holding `stale`.
fn manage(s: &mut App, status: Status, passkey: bool, stale: Option<Stale>) {
    let key = status.recovery_key_id.clone().expect("a kept key");
    page(s, status, passkey);
    recovery_manage::open_on(s, SCENE, key, stale);
}

/// The page with Make a copy…'s next step open over it.
fn copy(s: &mut App, passkey: bool) {
    let status = kept(true, false);
    let key = status.recovery_key_id.clone().expect("a kept key");
    page(s, status, passkey);
    recovery_choice::open(s, SCENE, Flow::copy(key, passkey));
}

pub(crate) const SCENES: &[crate::Scene] = &[
    ("recovery-page-kept-passkey", |s| {
        page(s, kept(true, false), true)
    }),
    ("recovery-page-kept-password", |s| {
        page(s, kept(false, true), false)
    }),
    ("recovery-page-kept-both", |s| {
        page(s, kept(true, true), true)
    }),
    ("recovery-page-kept-older", |s| {
        page(
            s,
            status(status_sample!("status.passkey-file-older-key.json")),
            true,
        )
    }),
    ("recovery-page-kept-undated", |s| {
        let mut status = kept(false, false);
        status.kept_at_ms = None;
        page(s, status, true);
    }),
    ("recovery-manage", |s| {
        manage(s, kept(true, false), true, None)
    }),
    ("recovery-manage-no-file", |s| {
        manage(s, kept(false, false), true, None)
    }),
    ("recovery-manage-both-linux", |s| {
        manage(s, kept(true, true), false, None)
    }),
    ("recovery-manage-changed", |s| {
        manage(s, kept(true, false), true, Some(Stale::Changed))
    }),
    ("recovery-manage-unconfirmed", |s| {
        manage(s, kept(true, false), true, Some(Stale::Unconfirmed))
    }),
    ("recovery-copy-choose", |s| copy(s, true)),
    ("recovery-copy-password-linux", |s| copy(s, false)),
];
