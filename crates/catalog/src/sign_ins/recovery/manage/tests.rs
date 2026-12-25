use super::*;
use crate::sign_ins::recovery::{Known, strip};
use crate::sign_ins::recovery_choice::{Flow, Scope, Step, Way};
use crate::wire::recovery::{Failure, decode_status};

macro_rules! status_sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../../../../../fixtures/recovery-status-desktop-v1/",
            $name
        ))
    };
}

/// The key the kept samples keep.
const KEY: &str = "34113bfccacd07804a40390223604c55";
/// 15 Jan 2027, when the kept samples say the key was kept, and a day after.
const KEPT_AT: i64 = 1_800_000_000_001;
const DAY_AFTER: i64 = KEPT_AT + 86_400_000;

fn status(sample: &str) -> Status {
    decode_status(Ok(sample.as_bytes())).unwrap()
}

/// `status.kept-agreeing.json`: a key the other computers agree on, with
/// no file made for it yet.
fn kept() -> Status {
    status(status_sample!("status.kept-agreeing.json"))
}

fn known(status: Status) -> Known {
    Known {
        status: Some(status),
        failure: None,
    }
}

fn row_of(status: Status) -> Option<Row> {
    row(&known(status), Zone::Utc)
}

/// The kept sample with both kinds of file made as given, edited in memory.
fn with_files(passkey: FileMade, password: FileMade) -> Status {
    let mut status = kept();
    status.passkey_file_made_at_ms = passkey;
    status.password_file_made_at_ms = password;
    status
}

#[test]
fn the_row_stands_only_for_a_plainly_kept_key_and_the_strip_for_every_other_state() {
    assert_eq!(
        row_of(kept()),
        Some(Row {
            status: "Set up 15 Jan 2027".into(),
            line: words::NO_FILE_LINE,
            older_file: false,
        })
    );
    assert_eq!(strip(&known(kept())), None);
    let mut undated = kept();
    undated.kept_at_ms = None;
    assert_eq!(
        row_of(undated).unwrap().status,
        "Set up",
        "the vault not saying when still says the key is set up"
    );
    for (name, sample) in [
        ("none", status_sample!("status.no-key.json")),
        ("unfinished", status_sample!("status.pending.json")),
        ("unreadable", status_sample!("status.unreadable.json")),
        ("conflict", status_sample!("status.fleet-conflict.json")),
        ("theirs", status_sample!("status.kept.json")),
        (
            "differs",
            status_sample!("status.this-computer-differs.json"),
        ),
    ] {
        assert_eq!(row_of(status(sample)), None, "{name} has no row");
        assert!(
            strip(&known(status(sample))).is_some(),
            "{name} keeps its strip"
        );
    }
    assert_eq!(row(&Known::default(), Zone::Utc), None, "before a read");
    let unknown = Known {
        status: None,
        failure: Some(Failure::NotSent),
    };
    assert_eq!(row(&unknown, Zone::Utc), None);
    assert!(
        strip(&unknown).is_some(),
        "an unknown state keeps its strip"
    );
}

#[test]
fn the_rows_line_follows_the_files_the_vault_says_were_made() {
    let at = FileMade::At(DAY_AFTER);
    let line = |status| row_of(status).unwrap().line;
    assert_eq!(
        line(with_files(at, FileMade::None)),
        words::PASSKEY_FILE_LINE
    );
    assert_eq!(
        line(with_files(FileMade::None, at)),
        words::PASSWORD_FILE_LINE
    );
    assert_eq!(line(with_files(at, at)), words::BOTH_FILES_LINE);
    for (passkey, password) in [
        (FileMade::None, FileMade::None),
        (FileMade::Unsaid, FileMade::Unsaid),
        (FileMade::Unsaid, FileMade::None),
    ] {
        assert_eq!(
            line(with_files(passkey, password)),
            words::NO_FILE_LINE,
            "no file is claimed"
        );
    }
    assert_eq!(
        line(status(status_sample!("status.passkey-file-made.json"))),
        words::PASSKEY_FILE_LINE,
        "the vault's made-file sample"
    );
}

#[test]
fn an_older_passkey_file_is_warned_of_before_any_reassurance() {
    let older = row_of(status(status_sample!("status.passkey-file-older-key.json"))).unwrap();
    assert_eq!(older.line, words::OLDER_FILE_LINE);
    assert!(older.older_file);
    let mut with_password = with_files(FileMade::None, FileMade::At(DAY_AFTER));
    with_password.passkey_file_older_key = true;
    let row = row_of(with_password).unwrap();
    assert_eq!(
        (row.line, row.older_file),
        (words::OLDER_FILE_LINE, true),
        "the warning stays up front"
    );
}

#[test]
fn manage_lists_only_the_kinds_of_file_made_for_the_kept_key() {
    assert!(files(&kept(), Zone::Utc).is_empty(), "no file, no list");
    assert!(
        files(&with_files(FileMade::Unsaid, FileMade::Unsaid), Zone::Utc).is_empty(),
        "a vault that doesn't say claims none"
    );
    assert!(
        files(
            &status(status_sample!("status.passkey-file-older-key.json")),
            Zone::Utc
        )
        .is_empty(),
        "a file for an earlier key isn't this key's"
    );
    assert_eq!(
        files(
            &with_files(FileMade::At(DAY_AFTER), FileMade::At(KEPT_AT)),
            Zone::Utc
        ),
        [
            File {
                kind: "Passkey file",
                made: "Made 16 Jan 2027".into(),
            },
            File {
                kind: "Password file",
                made: "Made 15 Jan 2027".into(),
            },
        ]
    );
    assert_eq!(
        files(
            &with_files(FileMade::None, FileMade::At(DAY_AFTER)),
            Zone::Utc
        ),
        [File {
            kind: "Password file",
            made: "Made 16 Jan 2027".into(),
        }]
    );
}

#[test]
fn make_a_copy_says_which_files_this_computer_can_make() {
    assert_eq!(copy_line(true), words::COPY_LINE);
    assert_eq!(copy_line(false), words::COPY_PASSWORD_LINE);
    assert_eq!(Way::copies(true), [Way::Passkey, Way::Password]);
    assert_eq!(Way::copies(false), [Way::Password]);
}

#[test]
fn manage_is_stale_once_a_read_shows_another_state_or_fails_and_stays_so() {
    assert_eq!(stale(KEY, &known(kept())), None);
    assert_eq!(
        stale(
            KEY,
            &known(with_files(FileMade::At(DAY_AFTER), FileMade::None))
        ),
        None,
        "a file made for the same key changes nothing"
    );
    let mut other = kept();
    other.recovery_key_id = Some("00000000000000000000000000000002".into());
    other.fleet_recovery_key_id = other.recovery_key_id.clone();
    assert_eq!(stale(KEY, &known(other)), Some(Stale::Changed));
    for sample in [
        status_sample!("status.no-key.json"),
        status_sample!("status.pending.json"),
        status_sample!("status.unreadable.json"),
        status_sample!("status.fleet-conflict.json"),
        status_sample!("status.this-computer-differs.json"),
    ] {
        assert_eq!(stale(KEY, &known(status(sample))), Some(Stale::Changed));
    }
    let mut failed = known(kept());
    failed.answered(Err(Failure::NotSent));
    assert_eq!(stale(KEY, &failed), Some(Stale::Unconfirmed));
    assert_eq!(stale(KEY, &Known::default()), Some(Stale::Unconfirmed));
    assert_eq!(Stale::Changed.notice(), words::CHANGED);
    assert_eq!(
        Stale::Unconfirmed.notice(),
        "The vault couldn’t confirm the recovery key. Try again."
    );

    // Once stale, a later read of the same key doesn't make Manage act again.
    assert_eq!(Stale::after(None, None), None);
    assert_eq!(
        Stale::after(Some(Stale::Unconfirmed), None),
        Some(Stale::Unconfirmed)
    );
    assert_eq!(
        Stale::after(Some(Stale::Changed), Some(Stale::Unconfirmed)),
        Some(Stale::Changed)
    );
    assert_eq!(
        Stale::after(Some(Stale::Unconfirmed), Some(Stale::Changed)),
        Some(Stale::Changed),
        "a change outweighs a failed read"
    );
}

#[test]
fn make_a_copy_chooses_a_file_and_goes_on_with_nothing_sent() {
    let page = known(kept());
    let mut flow = Flow::copy(KEY.into(), true);
    assert_eq!(flow.scope, Scope::Kept(KEY.into()));
    assert_eq!(flow.way, Way::Passkey, "a passkey file comes first");
    assert_eq!(
        flow.step,
        Step::Choose {
            checking: false,
            notice: None,
        }
    );
    assert_eq!(flow.password_operation(), None, "choosing asks nothing");
    assert_eq!(flow.copy_chosen(&page, true), Some(Way::Passkey));
    assert!(
        matches!(flow.step, Step::Choose { .. }),
        "the passkey file has a dialog of its own"
    );

    flow.way = Way::Password;
    assert_eq!(flow.copy_chosen(&page, true), Some(Way::Password));
    assert_eq!(
        flow.step,
        Step::Password {
            checking: false,
            notice: None,
        }
    );
    assert_eq!(
        flow.password_operation().map(|operation| operation.target),
        Some(KEY.to_owned()),
        "the password file is made for the key Manage opened for"
    );
    assert_eq!(flow.copy_chosen(&page, true), None, "once only");

    let mut paper = Flow::copy(KEY.into(), true);
    paper.way = Way::Paper;
    assert_eq!(
        paper.copy_chosen(&page, true),
        None,
        "no paper for a kept key"
    );
    let mut gone = Flow::copy(KEY.into(), true);
    gone.way = Way::Passkey;
    assert_eq!(
        gone.copy_chosen(&page, false),
        None,
        "no passkey file where this computer can't make one"
    );

    let only_password = Flow::copy(KEY.into(), false);
    assert_eq!(only_password.scope, Scope::Kept(KEY.into()));
    assert_eq!(only_password.way, Way::Password);
    assert_eq!(
        only_password.step,
        Step::Password {
            checking: false,
            notice: None,
        },
        "where a password file is the only kind, its step comes straight away"
    );
}

#[test]
fn make_a_copy_for_a_key_no_longer_kept_goes_nowhere_and_says_why() {
    for (page, line) in [
        (
            known(status(status_sample!("status.no-key.json"))),
            words::CHANGED,
        ),
        (
            known(status(status_sample!("status.this-computer-differs.json"))),
            words::CHANGED,
        ),
        (
            Known {
                status: Some(kept()),
                failure: Some(Failure::Lost),
            },
            words::UNCONFIRMED,
        ),
    ] {
        let mut flow = Flow::copy(KEY.into(), true);
        assert_eq!(flow.copy_chosen(&page, true), None);
        assert_eq!(
            flow.step,
            Step::Choose {
                checking: false,
                notice: Some(line),
            }
        );
    }
}
