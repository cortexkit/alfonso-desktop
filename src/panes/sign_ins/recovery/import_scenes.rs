//! The dialog that takes the other computers' recovery key, and the strip
//! that opens it, drawn for pictures from the vault's pinned samples and
//! the scripted passkey window. Each step is reached through core's rules
//! from those answers, as the window reaches it. Every scene's window only
//! looks: nothing is sent.

use alfonso_core::sign_ins::key_import::{File, Source, Step, Target, Wipe, offered, passkey_name};
use alfonso_core::sign_ins::recovery::Known;
use alfonso_core::wire::recovery::import::{PasskeyFile, decode_import};
use alfonso_core::wire::recovery::{Status, decode_status};
use rune::TextEdit;
use serde_json::Value;

use crate::dialog::recovery_import::{self as dialog, Opened};
use crate::panes::sign_ins::scenes::{Preview, show};
use crate::state::{App, SCENE};
use crate::system_passkey::{Script, Scripted, System, scripted_answer};

macro_rules! sample {
    ($set:literal, $name:literal) => {
        include_str!(concat!("../../../../fixtures/", $set, "/", $name))
    };
}

macro_rules! import {
    ($name:literal) => {
        sample!("recovery-import-desktop-v1", $name)
    };
}

/// The vault's public test words, which the import samples send: they open
/// the test key only. A picture shows them masked.
const TEST_WORDS: &str = "abandon amount liar amount expire adjust cage candy arch gather drum bullet absurd math era live bid rhythm alien crouch range attend journey unaware";

/// The key the import samples take.
const KEY_ID: &str = "98eb754175c8f03265af4994858466a0";

/// The status sample `name`, with the other computers agreeing on the
/// samples' key, put in: the import samples' answers are for that key.
fn with_fleet_key(name: &str, body: &str) -> Status {
    let mut body: Value = serde_json::from_str(body).expect(name);
    body["result"]["fleet_recovery_key_id"] = KEY_ID.into();
    decode_status(Ok(&serde_json::to_vec(&body).expect("it encodes"))).expect(name)
}

/// This computer keeps another key than the one its other computers agree
/// on.
fn differs() -> Status {
    with_fleet_key(
        "status.this-computer-differs.json",
        sample!(
            "recovery-status-desktop-v1",
            "status.this-computer-differs.json"
        ),
    )
}

/// A computer with no key yet, whose other computers agree on one.
fn joining() -> Status {
    with_fleet_key(
        "status.no-key.json",
        sample!("recovery-status-desktop-v1", "status.no-key.json"),
    )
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

/// The vectors' passkey file, as the vault seals one for its test key.
fn passkey_file() -> Vec<u8> {
    let vectors: Value = serde_json::from_str(sample!("recovery-passkey-file-v1", "vectors.json"))
        .expect("the pinned vectors");
    hex::decode(vectors["outputs"]["file_hex"].as_str().expect("a file")).expect("hex")
}

/// The size of the password file in the import samples: its unpadded
/// base64url holds three bytes in every four letters, and one less than
/// the letters for a part group. Only the size is drawn.
fn password_file_size() -> usize {
    let request: Value =
        serde_json::from_str(import!("password-file.request.json")).expect("a pinned request");
    let letters = request["params"]["password_file_b64url"]
        .as_str()
        .expect("a file")
        .len();
    letters / 4 * 3 + (letters % 4).saturating_sub(1)
}

/// What the dialog shows of a chosen file, read as the window reads it.
fn file(source: Source, name: &str, bytes: &[u8]) -> File {
    let header = (source == Source::PasskeyFile)
        .then(|| PasskeyFile::read(bytes))
        .flatten();
    File {
        name: name.into(),
        size: bytes.len(),
        passkey: header.as_ref().map(passkey_name),
    }
}

/// The second step for `source`, with `file` chosen for a file source.
fn given(source: Source, chosen: Option<File>) -> Step {
    let mut step = Step::choose();
    step.pick(source);
    step.choice_made();
    if let Some(chosen) = chosen {
        let usable = source != Source::PasskeyFile || chosen.passkey.is_some();
        step.file_chosen(chosen, usable);
    }
    step
}

/// Continue pressed on `step`; a passkey file's window answers `made`.
fn pressed(mut step: Step, made: Option<Script>) -> Step {
    step.continue_pressed();
    if let Some(made) = made {
        step.passkey_answered(scripted_answer(made));
    }
    step
}

/// The vault answered the import with the sample `reply`; whether what the
/// person gave stays.
fn answered(mut step: Step, target: &Target, reply: &str) -> (Step, bool) {
    let wipe = step.answered(target, decode_import(Ok(reply.as_bytes())));
    (step, wipe == Wipe::Nothing)
}

fn passkey_given() -> Step {
    given(
        Source::PasskeyFile,
        Some(file(
            Source::PasskeyFile,
            "cortexkit-recovery-98eb7541-a03e290b.ckrec",
            &passkey_file(),
        )),
    )
}

fn password_given() -> Step {
    given(
        Source::PasswordFile,
        Some(File {
            name: "cortexkit-recovery-98eb7541.ckrec".into(),
            size: password_file_size(),
            passkey: None,
        }),
    )
}

/// What the person has typed or chosen, for the dialog to hold.
#[derive(Clone, Copy)]
enum Given {
    Nothing,
    /// The test words, with the word at a place replaced, when one is
    /// named.
    Words(Option<(usize, &'static str)>),
    Password,
}

/// The dialog on `step` over the page for `status`, holding `given`.
fn over(s: &mut App, status: Status, step: Step, given: Given) {
    let target = target(&status);
    page(s, status);
    dialog::open_on(s, SCENE, target, step);
    let Some(opened) = dialog::opened_mut(s, SCENE) else {
        return;
    };
    hold(opened, given);
}

fn hold(opened: &mut Opened, given: Given) {
    match given {
        Given::Nothing => {}
        Given::Words(changed) => {
            for (at, word) in TEST_WORDS.split(' ').enumerate() {
                let word = match changed {
                    Some((place, other)) if place == at => other,
                    _ => word,
                };
                *opened.words.field(at) = TextEdit::new(word).secure();
            }
        }
        Given::Password => opened.password = TextEdit::new("  public cúre fixture  ").secure(),
    }
}

/// The words' import answered with the success sample `reply`: the dialog
/// is done, and the page reads the key from the answer, as the window does.
fn done(s: &mut App, status: Status, reply: &str) {
    let (step, _) = answered(
        pressed(given(Source::Words, None), None),
        &target(&status),
        reply,
    );
    over(s, status, step, Given::Nothing);
    s.panes.sign_ins.recovery.known = Known {
        status: decode_import(Ok(reply.as_bytes())).ok(),
        failure: None,
    };
}

fn target(status: &Status) -> Target {
    offered(status).expect("the strip offers the other computers' key")
}

pub(super) fn transfer_recording(case: &str) -> Vec<u8> {
    let rows: Vec<Value> =
        serde_json::from_str(sample!("recovery-transfer-v1", "desktop-replies.json"))
            .expect("pinned transfer recordings");
    let row = rows.iter().find(|row| row["case"] == case).expect(case);
    serde_json::to_vec(&row["reply"]).expect("the reply encodes")
}

fn transfer_scene(s: &mut App, case: &str, dialog_open: bool) {
    use alfonso_core::sign_ins::key_import::transfer as rules;
    use alfonso_core::wire::recovery::transfer as wire;

    let missing_sender = case == "unreachable";
    let sample = if missing_sender {
        "status-one-offer"
    } else {
        case
    };
    let transfer = wire::decode_status(Ok(&transfer_recording(sample))).expect("recorded status");
    let mut status = differs();
    status.fleet_recovery_key_id = transfer
        .offers
        .first()
        .map(|offer| offer.recovery_key_id.clone())
        .or_else(|| {
            transfer
                .transfer
                .as_ref()
                .map(|attempt| attempt.recovery_key_id.clone())
        });
    let target = target(&status);
    page(s, status);
    if let Some(attempt) = &transfer.transfer {
        s.model.now = attempt.expires_at_ms - 4 * 60_000;
        if !rules::active(attempt) {
            s.panes.sign_ins.recovery.transfer.result = Some(rules::attempt_face(attempt, false));
        }
    }
    if missing_sender {
        let refusal = wire::Refusal {
            code: wire::Code::TransferSenderUnavailable,
            class: wire::Class::Transient,
            origin: Some(wire::Origin::Sender),
            prompt_shown: Some(false),
            retry_at_ms: None,
            reason: None,
            retry_after_ms: None,
        };
        s.panes.sign_ins.recovery.transfer.result =
            Some(rules::refusal_face(&refusal, "Studio", false));
    }
    s.panes.sign_ins.recovery.transfer.preview_status(transfer);
    if dialog_open {
        dialog::open_on(s, SCENE, target, Step::choose());
    }
}

pub(crate) const SCENES: &[crate::Scene] = &[
    ("import-transfer-one", |s| {
        transfer_scene(s, "status-one-offer", true)
    }),
    ("import-transfer-several", |s| {
        transfer_scene(s, "status-two-offers-same-key", true)
    }),
    ("import-transfer-waiting", |s| {
        transfer_scene(s, "status-attempt-waiting", true)
    }),
    ("import-transfer-strip", |s| {
        transfer_scene(s, "status-attempt-waiting", false)
    }),
    ("import-transfer-declined", |s| {
        transfer_scene(s, "status-attempt-declined", true)
    }),
    ("import-transfer-unreachable", |s| {
        transfer_scene(s, "unreachable", true)
    }),
    // On a computer with no system passkey, as in the reference pictures,
    // so no Passkey file strip stands under the recovery key's.
    ("import-strip", |s| {
        page(s, differs());
        s.panes.sign_ins.recovery.passkey = System::none();
    }),
    ("import-strip-new", |s| {
        page(s, joining());
        s.panes.sign_ins.recovery.passkey = System::none();
    }),
    ("import-choose", |s| {
        over(s, differs(), Step::choose(), Given::Nothing)
    }),
    ("import-choose-new", |s| {
        over(s, joining(), Step::choose(), Given::Nothing)
    }),
    ("import-choose-no-passkey", |s| {
        over(s, differs(), Step::choose(), Given::Nothing);
        s.panes.sign_ins.recovery.passkey = System::none();
    }),
    ("import-words", |s| {
        over(s, differs(), given(Source::Words, None), Given::Nothing)
    }),
    ("import-words-typed", |s| {
        over(s, differs(), given(Source::Words, None), Given::Words(None))
    }),
    // One word that isn't in the word list, marked once it's typed.
    ("import-words-marked", |s| {
        over(
            s,
            differs(),
            given(Source::Words, None),
            Given::Words(Some((5, "adjst"))),
        )
    }),
    ("import-checking", |s| {
        over(
            s,
            differs(),
            pressed(given(Source::Words, None), None),
            Given::Words(None),
        )
    }),
    ("import-words-wrong", |s| {
        let status = differs();
        let (step, kept) = answered(
            pressed(given(Source::Words, None), None),
            &target(&status),
            import!("recovery_input_invalid.bad-words.reply.json"),
        );
        let given = if kept {
            Given::Words(None)
        } else {
            Given::Nothing
        };
        over(s, status, step, given);
    }),
    ("import-words-other", |s| {
        let status = differs();
        let (step, kept) = answered(
            pressed(given(Source::Words, None), None),
            &target(&status),
            import!("recovery_key_mismatch.reply.json"),
        );
        let given = if kept {
            Given::Words(None)
        } else {
            Given::Nothing
        };
        over(s, status, step, given);
    }),
    ("import-declined", |s| {
        let status = differs();
        let (step, _) = answered(
            pressed(given(Source::Words, None), None),
            &target(&status),
            import!("approval_declined.reply.json"),
        );
        over(s, status, step, Given::Words(None));
    }),
    ("import-passkey", |s| {
        over(s, differs(), passkey_given(), Given::Nothing)
    }),
    ("import-passkey-sheet", |s| {
        over(s, differs(), pressed(passkey_given(), None), Given::Nothing)
    }),
    ("import-passkey-checking", |s| {
        over(
            s,
            differs(),
            pressed(passkey_given(), Some(Script::Made)),
            Given::Nothing,
        )
    }),
    ("import-passkey-cancelled", |s| {
        over(
            s,
            differs(),
            pressed(passkey_given(), Some(Script::Cancelled)),
            Given::Nothing,
        )
    }),
    ("import-passkey-notfile", |s| {
        let notes = b"Shopping: milk, eggs, bread.\n".to_vec();
        let step = given(
            Source::PasskeyFile,
            Some(file(Source::PasskeyFile, "notes.ckrec", &notes)),
        );
        over(s, differs(), step, Given::Nothing);
    }),
    ("import-password", |s| {
        over(s, differs(), password_given(), Given::Password)
    }),
    ("import-password-wrong", |s| {
        let status = differs();
        let (step, _) = answered(
            pressed(password_given(), None),
            &target(&status),
            import!("recovery_input_invalid.bad-password.reply.json"),
        );
        over(s, status, step, Given::Nothing);
    }),
    ("import-password-other", |s| {
        let status = differs();
        let (step, _) = answered(
            pressed(password_given(), None),
            &target(&status),
            import!("recovery_key_mismatch.reply.json"),
        );
        over(s, status, step, Given::Nothing);
    }),
    ("import-done", |s| {
        done(s, differs(), import!("words-replace.reply.json"))
    }),
    ("import-done-new", |s| {
        done(s, joining(), import!("words-joining.reply.json"))
    }),
    // A long file name wherever the dialog writes one.
    ("import-long-name", |s| {
        let name = "cortexkit-recovery-98eb7541-a03e290b-copied-from-the-office-laptop-before-it-was-replaced-in-december.ckrec";
        let step = given(
            Source::PasskeyFile,
            Some(file(Source::PasskeyFile, name, &passkey_file())),
        );
        over(s, differs(), step, Given::Nothing);
    }),
];
