//! The Passkey file strip and its dialog, drawn for pictures from the vault's
//! pinned samples and the scripted passkey window. Each step is reached
//! through core's rules from those answers, as the window reaches it. Every
//! scene's window only looks: nothing is sent or saved.

use alfonso_core::sign_ins::passkey_file::{Made, Step, folder_words};
use alfonso_core::sign_ins::recovery::Known;
use alfonso_core::wire::recovery::passkey::{decode_prepare, decode_seal};
use alfonso_core::wire::recovery::{Status, decode_status};
use serde_json::Value;

use crate::dialog::passkey_file;
use crate::panes::sign_ins::scenes::{Preview, show};
use crate::state::{App, SCENE};
use crate::system_passkey::{Script, Scripted, System, scripted_answer};

macro_rules! sample {
    ($set:literal, $name:literal) => {
        include_str!(concat!("../../../../fixtures/", $set, "/", $name))
    };
}

/// 9 Dec 2026, 12:00 UTC: the day the reference pictures name.
const MADE_AT: i64 = 1_796_817_600_000;
/// When the prepare sample's answer reaches the dialog: before its deadline.
const PREPARED_AT: i64 = 1_800_000_000_000;

/// The kept sample the other computers agree on, with the passkey file
/// members the vault sends put in: `made` for when the newest file was
/// made (`null` for none yet), and whether files were made for an older key.
fn kept(made: Value, older: bool) -> Status {
    let mut body: Value = serde_json::from_str(sample!(
        "recovery-status-desktop-v1",
        "status.kept-agreeing.json"
    ))
    .expect("a pinned status sample");
    let result = body["result"].as_object_mut().expect("an answer");
    result.insert("passkey_file_made_at_ms".into(), made);
    result.insert("passkey_file_older_key".into(), older.into());
    decode_status(Ok(&serde_json::to_vec(&body).expect("it encodes")))
        .expect("the sample decodes with the members")
}

/// Sign-ins & keys with `status` read, on a computer whose passkey window is
/// the scripted one.
fn page(s: &mut App, status: Status) {
    show(s, Preview::Rest);
    let recovery = &mut s.panes.sign_ins.recovery;
    recovery.known = Known {
        status: Some(status),
        failure: None,
    };
    recovery.passkey = System::scripted(Scripted::new([]));
}

/// A dialog whose Continue's prepare came back with the pinned sample: the
/// system's passkey window is open.
fn asked() -> Step {
    let mut step = Step::intro();
    step.continue_pressed();
    let prepared = decode_prepare(Ok(sample!(
        "recovery-passkey-desktop-v1",
        "prepare.success.json"
    )
    .as_bytes()));
    step.prepared(prepared, PREPARED_AT, [0; 32]);
    step
}

/// The passkey window answered `made`.
fn answered(made: Made) -> Step {
    let mut step = asked();
    step.passkey_made(made, PREPARED_AT + 1);
    step
}

fn checking() -> Step {
    answered(scripted_answer(Script::Made))
}

/// The vault answered the seal with `sample`; the file's bytes when it
/// sealed one.
fn sealed(sample: &str) -> (Step, Option<Vec<u8>>) {
    let mut step = checking();
    let file = step.sealed(decode_seal(Ok(sample.as_bytes())), PREPARED_AT + 2);
    (step, file)
}

fn saving() -> (Step, Option<Vec<u8>>) {
    sealed(sample!("recovery-passkey-desktop-v1", "seal.success.json"))
}

/// Saved in the picture's place: a folder in iCloud Drive.
fn saved() -> (Step, Option<Vec<u8>>) {
    let (mut step, file) = saving();
    let name = step.save_pressed().expect("the save step offers a name");
    let folder = "/Users/ada/Library/Mobile Documents/com~apple~CloudDocs/CortexKit";
    step.written(
        std::path::Path::new(folder).join(name),
        folder_words(folder, Some("/Users/ada"), '/'),
        true,
    );
    (step, file)
}

/// The dialog on `step` over the page whose strip says none is made yet.
fn dialog(s: &mut App, (step, file): (Step, Option<Vec<u8>>)) {
    page(s, kept(Value::Null, false));
    passkey_file::open_on(s, SCENE, step, file);
}

pub(crate) const SCENES: &[crate::Scene] = &[
    ("passkey-page-none", |s| page(s, kept(Value::Null, false))),
    ("passkey-page-made", |s| {
        page(s, kept(MADE_AT.into(), false))
    }),
    ("passkey-page-older", |s| page(s, kept(Value::Null, true))),
    ("passkey-intro", |s| dialog(s, (Step::intro(), None))),
    ("passkey-sheet", |s| dialog(s, (asked(), None))),
    ("passkey-checking", |s| dialog(s, (checking(), None))),
    ("passkey-save", |s| dialog(s, saving())),
    ("passkey-saved", |s| dialog(s, saved())),
    ("passkey-unsupported", |s| {
        dialog(s, (answered(scripted_answer(Script::NoPrf)), None))
    }),
    ("passkey-sheet-cancelled", |s| {
        dialog(s, (answered(scripted_answer(Script::Cancelled)), None))
    }),
    ("passkey-declined", |s| {
        dialog(
            s,
            sealed(sample!(
                "recovery-passkey-desktop-v1",
                "seal.approval_declined.json"
            )),
        )
    }),
    ("passkey-expired", |s| {
        let mut step = asked();
        step.passkey_made(
            scripted_answer(Script::Made),
            PREPARED_AT + alfonso_core::sign_ins::passkey_file::LIFETIME_MS,
        );
        dialog(s, (step, None));
    }),
    // Long names wherever the dialog writes a place: the folder a cloud drive
    // for work keeps, deep down.
    ("passkey-saved-long-folder", |s| {
        let (mut step, file) = saving();
        let name = step.save_pressed().expect("the save step offers a name");
        let folder = "/Users/ada/OneDrive - Northwind Traders International Holdings/Engineering Department Shared Documents/Recovery files for every computer in the office";
        step.written(
            std::path::Path::new(folder).join(name),
            folder_words(folder, Some("/Users/ada"), '/'),
            true,
        );
        dialog(s, (step, file));
    }),
];
