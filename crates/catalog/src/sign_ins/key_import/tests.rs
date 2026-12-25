use sha2::{Digest, Sha256};
use subc_client_rs::CallError;

use super::*;
use crate::sign_ins::recovery::{self as recovery, Known, words as key_words};
use crate::wire::recovery::decode_status;
use crate::wire::recovery::import::decode_import;

macro_rules! import_sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../../../../fixtures/recovery-import-desktop-v1/",
            $name
        ))
    };
}

macro_rules! status_sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../../../../fixtures/recovery-status-desktop-v1/",
            $name
        ))
    };
}

/// The key every import sample takes.
const KEY_ID: &str = "98eb754175c8f03265af4994858466a0";

fn status(sample: &str) -> Status {
    decode_status(Ok(sample.as_bytes())).unwrap()
}

/// `status.no-key.json`, with the other computers agreeing on the samples'
/// key, edited in memory: a computer joining them.
fn joining_status() -> Status {
    let mut status = status(status_sample!("status.no-key.json"));
    status.fleet_recovery_key_id = Some(KEY_ID.into());
    status
}

fn target(joining: bool) -> Target {
    Target {
        expect_id: KEY_ID.into(),
        joining,
    }
}

/// The vault's reply in the import sample `reply`, decoded.
fn reply(reply: &str) -> Result<Status, Failure> {
    decode_import(Ok(reply.as_bytes()))
}

/// The second step for `source`, Continue pressed, waiting for the vault.
fn checking(source: Source) -> Step {
    let mut step = Step::choose();
    step.pick(source);
    if source.file() {
        assert_eq!(step.choice_made(), Some(source), "the chooser opens");
        let file = File {
            name: "cortexkit-recovery-98eb7541.ckrec".into(),
            size: 160,
            passkey: None,
        };
        step.file_chosen(file, true);
    } else {
        assert_eq!(step.choice_made(), None, "the words need no chooser");
    }
    assert!(step.ready());
    assert_eq!(step.continue_pressed(), Some(source));
    if source == Source::PasskeyFile {
        let made = Made::Made {
            credential_id: vec![1],
            prf_output: PrfOutput::new(vec![7; 32]).unwrap(),
        };
        assert!(step.passkey_answered(made).is_some());
    }
    step
}

fn notice(step: &Step) -> Option<&'static str> {
    match step {
        Step::Give { notice, .. } => *notice,
        _ => None,
    }
}

fn usable(step: &Step) -> bool {
    matches!(step, Step::Give { usable: true, .. })
}

#[test]
fn the_word_list_is_bip39_english_whole() {
    let text = include_str!("bip39-english.txt");
    assert_eq!(
        hex::encode(Sha256::digest(text)),
        "2f5eed53a4727b4bf8880d8f3f199efc90e58503646d9ff8eff3a2ed3b24dbda"
    );
    let list = word_list();
    assert_eq!(list.len(), 2048);
    assert!(
        list.windows(2).all(|pair| pair[0] < pair[1]),
        "sorted and unique"
    );
    assert_eq!((list[0], list[2047]), ("abandon", "zoo"));
}

#[test]
fn a_word_is_listed_whatever_its_case() {
    for word in ["abandon", "zoo", "Abandon", "LIAR", "unaware"] {
        assert!(listed(word), "{word}");
    }
    for word in ["", "abandonx", "abando", "zoos", "café"] {
        assert!(!listed(word), "{word}");
    }
}

#[test]
fn a_word_still_being_typed_is_not_marked_yet() {
    assert!(!marked("aband", true), "the last word, still typed");
    assert!(marked("aband", false), "the field has lost the keyboard");
    assert!(marked("aband ", true), "a space follows the word");
    assert!(!marked("abandon", false));
    assert!(!marked("", false));
    assert!(marked("abandn zoo", true), "a pasted word before the last");
    assert!(!marked("abandon zo", true));
    assert!(!marked("  abandon\t", false));
}

#[test]
fn the_import_is_offered_where_the_other_computers_agree_on_another_key() {
    let differs = status(status_sample!("status.this-computer-differs.json"));
    assert_eq!(
        offered(&differs),
        Some(Target {
            expect_id: "00000000000000000000000000000002".into(),
            joining: false,
        })
    );
    assert_eq!(offered(&joining_status()), Some(target(true)));
    for (name, sample) in [
        (
            "no key, nothing to take",
            status_sample!("status.no-key.json"),
        ),
        ("agreeing", status_sample!("status.kept-agreeing.json")),
        ("conflict", status_sample!("status.fleet-conflict.json")),
        ("pending", status_sample!("status.pending.json")),
        ("unreadable", status_sample!("status.unreadable.json")),
        ("taken", import_sample!("words-joining.reply.json")),
    ] {
        assert_eq!(offered(&status(sample)), None, "{name}");
    }
    // The other computers disagreeing never offers a key, even with an id.
    let mut conflict = joining_status();
    conflict.fleet_recovery_key_conflict = true;
    assert_eq!(offered(&conflict), None);
    let known = Known {
        status: Some(joining_status()),
        failure: None,
    };
    let strip = recovery::strip(&known).unwrap();
    assert_eq!(strip.action, Some(recovery::Action::Import));
}

#[test]
fn the_choose_step_offers_a_passkey_file_only_with_a_system_passkey() {
    assert_eq!(
        Source::offered(true),
        [Source::Words, Source::PasskeyFile, Source::PasswordFile]
    );
    assert_eq!(
        Source::offered(false),
        [Source::Words, Source::PasswordFile]
    );
}

#[test]
fn the_words_go_to_the_vault_and_its_answer_finishes_the_dialog() {
    for sample in [
        import_sample!("words-joining.reply.json"),
        import_sample!("words-replace.reply.json"),
        import_sample!("already-kept.reply.json"),
    ] {
        let mut step = checking(Source::Words);
        assert!(step.busy());
        assert_eq!(step.answered(&target(true), reply(sample)), Wipe::Nothing);
        assert_eq!(step, Step::Done);
    }
}

#[test]
fn each_refusal_says_why_and_wipes_what_it_must() {
    let busy = crate::wire::BUSY_WRITE;
    let cases: &[(Source, &str, &str, Wipe, bool)] = &[
        (
            Source::Words,
            import_sample!("recovery_input_invalid.bad-words.reply.json"),
            words::WORDS_WRONG,
            Wipe::Nothing,
            true,
        ),
        (
            Source::Words,
            import_sample!("recovery_key_mismatch.reply.json"),
            words::WORDS_OTHER,
            Wipe::Words,
            true,
        ),
        (
            Source::PasswordFile,
            import_sample!("recovery_input_invalid.bad-password.reply.json"),
            words::PASSWORD_WRONG,
            Wipe::Password,
            true,
        ),
        (
            Source::PasswordFile,
            import_sample!("recovery_key_mismatch.reply.json"),
            words::FILE_OTHER,
            Wipe::Password,
            false,
        ),
        (
            Source::PasswordFile,
            import_sample!("recovery_file_invalid.not-a-recovery-file.reply.json"),
            words::NOT_A_FILE,
            Wipe::Password,
            false,
        ),
        (
            Source::PasswordFile,
            import_sample!("recovery_file_invalid.truncated.reply.json"),
            words::NOT_A_FILE,
            Wipe::Password,
            false,
        ),
        (
            Source::PasswordFile,
            import_sample!("recovery_busy.reply.json"),
            busy,
            Wipe::Nothing,
            true,
        ),
        (
            Source::PasskeyFile,
            import_sample!("recovery_input_invalid.bad-prf.reply.json"),
            words::NOT_A_FILE,
            Wipe::Nothing,
            false,
        ),
        (
            Source::PasskeyFile,
            import_sample!("recovery_key_mismatch.reply.json"),
            words::FILE_OTHER,
            Wipe::Password,
            false,
        ),
        (
            Source::Words,
            import_sample!("approval_declined.reply.json"),
            key_words::DECLINED,
            Wipe::Nothing,
            true,
        ),
        (
            Source::Words,
            import_sample!("approval_unavailable.reply.json"),
            key_words::UNAVAILABLE,
            Wipe::Nothing,
            true,
        ),
        (
            Source::Words,
            import_sample!("recovery_change_unfinished.reply.json"),
            key_words::UNFINISHED_FIRST,
            Wipe::Nothing,
            true,
        ),
        (
            Source::Words,
            import_sample!("recovery_key_changed.reply.json"),
            key_words::CHANGED,
            Wipe::Nothing,
            true,
        ),
        (
            Source::Words,
            import_sample!("store_error.reply.json"),
            key_words::STORE_ERROR,
            Wipe::Nothing,
            true,
        ),
        (
            Source::Words,
            import_sample!("invalid_params.reply.json"),
            key_words::COULDNT,
            Wipe::Nothing,
            true,
        ),
        (
            Source::Words,
            import_sample!("not_found.reply.json"),
            key_words::COULDNT,
            Wipe::Nothing,
            true,
        ),
    ];
    for &(source, sample, line, wipe, still_usable) in cases {
        let mut step = checking(source);
        assert_eq!(step.answered(&target(false), reply(sample)), wipe, "{line}");
        assert_eq!(notice(&step), Some(line));
        assert!(!step.busy(), "{line}: the try is over");
        assert_eq!(usable(&step), still_usable, "{line}");
        assert_eq!(step.ready(), still_usable, "{line}: a fresh press may go");
    }
    let carrier = CallError::Module(
        serde_json::from_str(import_sample!("operator_carrier_required.reply.json")).unwrap(),
    );
    let mut step = checking(Source::Words);
    step.answered(&target(false), decode_import(Err(&carrier)));
    assert_eq!(notice(&step), Some(key_words::THIS_COPY));
}

/// A refusal the recovery key's words don't name, which the vault marks as
/// temporary, takes the app's shared words for a busy service; the named
/// ones keep their own.
#[test]
fn a_temporary_refusal_without_words_of_its_own_says_the_vault_is_busy() {
    let failure = reply(import_sample!("recovery_busy.reply.json")).unwrap_err();
    assert_eq!(
        failure,
        Failure::Refused {
            code: "recovery_busy".into(),
            transient: true,
            reason: None,
            retry_after_ms: None,
        }
    );
    assert_eq!(key_words::refusal(&failure), crate::wire::BUSY_WRITE);
    let store = reply(import_sample!("store_error.reply.json")).unwrap_err();
    assert_eq!(key_words::refusal(&store), key_words::STORE_ERROR);
}

#[test]
fn a_wrong_file_waits_for_another_and_a_new_one_clears_the_notice() {
    let mut step = checking(Source::PasswordFile);
    step.answered(
        &target(false),
        reply(import_sample!("recovery_key_mismatch.reply.json")),
    );
    assert!(!step.ready());
    assert_eq!(
        step.continue_pressed(),
        None,
        "the same file can't go again"
    );
    assert_eq!(step.choose_another(), Some(Source::PasswordFile));
    assert!(step.busy(), "Continue waits while the chooser is open");
    step.chooser_closed();
    assert_eq!(notice(&step), Some(words::FILE_OTHER), "nothing chosen");
    assert_eq!(step.choose_another(), Some(Source::PasswordFile));
    let file = File {
        name: "other.ckrec".into(),
        size: 160,
        passkey: None,
    };
    step.file_chosen(file.clone(), true);
    assert!(step.ready());
    assert_eq!(notice(&step), None);
    assert_eq!(step.choose_another(), Some(Source::PasswordFile));
    step.file_chosen(file, false);
    assert_eq!(notice(&step), Some(words::NOT_A_FILE));
    assert!(!step.ready(), "a file the app can't read waits for another");
}

#[test]
fn the_first_step_moves_on_without_sending() {
    let mut step = Step::choose();
    assert!(step.ready());
    step.pick(Source::PasswordFile);
    assert_eq!(step.source(), Some(Source::PasswordFile));
    assert_eq!(step.choice_made(), Some(Source::PasswordFile));
    assert_eq!(step.choice_made(), None, "one chooser at a time");
    step.pick(Source::Words);
    assert_eq!(
        step.source(),
        Some(Source::PasswordFile),
        "no pick meanwhile"
    );
    step.chooser_closed();
    assert!(matches!(
        step,
        Step::Choose {
            choosing: false,
            ..
        }
    ));
    step.pick(Source::Words);
    assert_eq!(step.choice_made(), None);
    assert!(matches!(
        step,
        Step::Give {
            source: Source::Words,
            file: None,
            usable: true,
            phase: Phase::Ready,
            ..
        }
    ));
}

#[test]
fn the_passkey_windows_answers_without_a_passkey_say_why() {
    for (made, line) in [
        (Made::Cancelled, words::PASSKEY_CANCELLED),
        (Made::NoPrf, words::PASSKEY_CANT_OPEN),
        (Made::Failed("no key window".into()), key_words::THIS_COPY),
    ] {
        let mut step = Step::choose();
        step.pick(Source::PasskeyFile);
        step.choice_made();
        step.file_chosen(
            File {
                name: "f.ckrec".into(),
                size: 150,
                passkey: Some("CortexKit recovery 98eb7541".into()),
            },
            true,
        );
        assert_eq!(step.continue_pressed(), Some(Source::PasskeyFile));
        assert!(matches!(
            step,
            Step::Give {
                phase: Phase::Passkey,
                ..
            }
        ));
        assert!(step.passkey_answered(made).is_none());
        assert_eq!(notice(&step), Some(line));
        assert!(step.ready(), "{line}: the file stays for a fresh press");
    }
    assert_eq!(words::PASSKEY_CANCELLED, "Nothing changed.");
}

#[test]
fn a_lost_answer_is_settled_by_a_read_of_the_vaults_state() {
    let taken = reply(import_sample!("words-joining.reply.json")).unwrap();
    let mut step = checking(Source::Words);
    step.answered(&target(true), Err(Failure::Lost));
    assert!(matches!(
        step,
        Step::Give {
            phase: Phase::Lost,
            ..
        }
    ));
    assert!(step.busy());
    step.status_read(&target(true), Some(&taken));
    assert_eq!(step, Step::Done);

    for read in [Some(joining_status()), None] {
        let mut step = checking(Source::Words);
        step.answered(&target(true), Err(Failure::Unreadable));
        step.status_read(&target(true), read.as_ref());
        assert_eq!(notice(&step), Some(key_words::NO_ANSWER));
        assert!(step.ready());
    }
}

#[test]
fn an_answer_for_another_key_finishes_nothing() {
    let mut other = reply(import_sample!("words-joining.reply.json")).unwrap();
    other.recovery_key_id = Some("00000000000000000000000000000002".into());
    let mut step = checking(Source::Words);
    step.answered(&target(true), Ok(other));
    assert_eq!(notice(&step), Some(key_words::COULDNT));
}

#[test]
fn continue_authorises_the_import_of_the_other_computers_key() {
    let operation = operation(KEY_ID);
    assert_eq!(operation.kind, "recovery.key_import");
    assert_eq!(operation.target, "claustrum");
    assert_eq!(operation.choice, KEY_ID);
}

#[test]
fn a_passkey_file_is_opened_with_the_passkey_its_header_names() {
    let vectors: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/recovery-passkey-file-v1/vectors.json"
    ))
    .unwrap();
    let file = hex::decode(vectors["outputs"]["file_hex"].as_str().unwrap()).unwrap();
    let header = PasskeyFile::read(&file).unwrap();
    assert_eq!(passkey_name(&header), "CortexKit recovery 98eb7541");
    let open = Open::of(&header);
    assert_eq!(open.rp_id, "recovery.cortexkit.io");
    assert_eq!(hex::encode(&open.credential_id), "0080ff434b");
    assert_eq!(
        hex::encode(&open.prf_input),
        vectors["inputs"]["prf_input_hex"].as_str().unwrap()
    );
    assert_eq!(
        words::passkey_file_line(file.len(), Some(&passkey_name(&header))),
        "About 200 bytes · opened by the passkey “CortexKit recovery 98eb7541”"
    );
    assert_eq!(words::passkey_file_line(320, None), "About 300 bytes");
    assert_eq!(
        words::password_file_line(160),
        "About 200 bytes · opened with a password"
    );
}

#[test]
fn the_import_words_use_curly_apostrophes() {
    let source = include_str!("words.rs");
    for line in source.lines().filter(|line| line.contains('"')) {
        let quoted: String = line.split('"').skip(1).step_by(2).collect();
        assert!(!quoted.contains('\''), "a straight apostrophe in {line}");
    }
}

/// A lost or replaced connection to the vault ends a passkey window that
/// hadn't reached the import, asks for a fresh read to settle an import on
/// its way, and leaves every other step as it was.
#[test]
fn a_lost_link_ends_a_passkey_window_and_asks_a_read_for_an_import() {
    let give = |phase, notice| Step::Give {
        source: Source::PasskeyFile,
        file: None,
        usable: true,
        choosing: false,
        phase,
        notice,
    };
    let mut window = give(Phase::Passkey, None);
    assert!(!window.link_lost(), "nothing needs reading");
    assert_eq!(window, give(Phase::Ready, Some(key_words::UNREACHABLE)));
    for phase in [Phase::Checking, Phase::Lost] {
        let mut step = give(phase, None);
        assert!(step.link_lost(), "{phase:?} waits for a fresh read");
        assert_eq!(step, give(Phase::Lost, None));
    }
    for step in [
        Step::choose(),
        Step::Choose {
            source: Source::PasskeyFile,
            choosing: true,
        },
        give(Phase::Ready, None),
        Step::Done,
    ] {
        let mut after = step.clone();
        assert!(!after.link_lost());
        assert_eq!(after, step);
    }
}
