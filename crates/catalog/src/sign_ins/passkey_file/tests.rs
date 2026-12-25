use chrono::{TimeZone as _, Utc};
use serde_json::Value;
use zeroize::Zeroizing;

use super::*;
use crate::wire::recovery::decode_status;
use crate::wire::recovery::passkey::{decode_prepare, decode_seal};

macro_rules! passkey {
    ($name:literal) => {
        include_str!(concat!(
            "../../../../../fixtures/recovery-passkey-desktop-v1/",
            $name
        ))
    };
}

const KEPT: &str =
    include_str!("../../../../../fixtures/recovery-status-desktop-v1/status.kept-agreeing.json");
const MADE_SAMPLE: &str = include_str!(
    "../../../../../fixtures/recovery-status-desktop-v1/status.passkey-file-made.json"
);
const OLDER_KEY_SAMPLE: &str = include_str!(
    "../../../../../fixtures/recovery-status-desktop-v1/status.passkey-file-older-key.json"
);
const VECTORS: &str = include_str!("../../../../../fixtures/recovery-passkey-file-v1/vectors.json");
const KEY: &str = "98eb754175c8f03265af4994858466a0";
const REQUEST: &str = "00000000000000000000000000000001";
/// When the prepare sample's answer arrives here: its deadline is ten
/// minutes later.
const NOW: i64 = 1_800_000_000_000;

fn ms(year: i32, month: u32, day: u32) -> i64 {
    Utc.with_ymd_and_hms(year, month, day, 12, 0, 0)
        .unwrap()
        .timestamp_millis()
}

/// The kept sample, with the passkey file members put in as given: `None`
/// leaves one out, as a vault from before passkey files does.
fn status(made: Option<Value>, older: Option<bool>) -> Status {
    let mut body: Value = serde_json::from_str(KEPT).unwrap();
    let result = body["result"].as_object_mut().unwrap();
    match made {
        Some(made) => {
            result.insert("passkey_file_made_at_ms".into(), made);
        }
        None => {
            result.remove("passkey_file_made_at_ms");
        }
    }
    match older {
        Some(older) => {
            result.insert("passkey_file_older_key".into(), older.into());
        }
        None => {
            result.remove("passkey_file_older_key");
        }
    }
    decode_status(Ok(&serde_json::to_vec(&body).unwrap())).unwrap()
}

fn shown(status: &Status) -> Option<Strip> {
    strip(Some(status), true, ms(2026, 12, 9), Zone::Utc)
}

fn vector(group: &str, field: &str) -> Vec<u8> {
    let vectors: Value = serde_json::from_str(VECTORS).unwrap();
    hex::decode(vectors[group][field].as_str().unwrap()).unwrap()
}

fn prepared() -> Prepared {
    decode_prepare(Ok(passkey!("prepare.success.json").as_bytes())).unwrap()
}

fn sealed() -> Sealed {
    decode_seal(Ok(passkey!("seal.success.json").as_bytes())).unwrap()
}

fn refusal(sample: &str) -> Failure {
    decode_seal(Ok(sample.as_bytes())).unwrap_err()
}

fn made() -> Made {
    Made::Made {
        credential_id: vector("inputs", "credential_id_hex"),
        prf_output: PrfOutput::new(Zeroizing::new(vector("inputs", "prf_output_hex"))).unwrap(),
    }
}

const HANDLE: [u8; USER_HANDLE_BYTES] = [9; USER_HANDLE_BYTES];

/// A dialog whose Continue went and whose prepare came back at [`NOW`].
fn at_passkey_window() -> (Step, Ask) {
    let mut step = Step::intro();
    assert!(step.continue_pressed());
    let ask = step.prepared(Ok(prepared()), NOW, HANDLE).unwrap();
    (step, ask)
}

fn checking() -> Step {
    let (mut step, _) = at_passkey_window();
    step.passkey_made(made(), NOW + 1).unwrap();
    step
}

fn intro_saying(notice: &'static str) -> Step {
    Step::Intro {
        preparing: false,
        notice: Some(notice),
    }
}

#[test]
fn the_strip_reads_three_ways_and_says_when_old_files_open_the_old_key_only() {
    let older_vault = shown(&status(None, None)).unwrap();
    assert_eq!(
        older_vault,
        Strip {
            status: None,
            line: words::LINE,
            action: "Make a passkey file…",
        },
        "a vault that doesn't say: no claim either way"
    );
    assert_eq!(
        shown(&status(Some(Value::Null), Some(false))),
        Some(Strip {
            status: Some("None for this key yet".into()),
            line: "A small file in your cloud drive that a passkey opens. If you lose this computer and the paper, it gives your recovery key back.",
            action: "Make a passkey file…",
        })
    );
    assert_eq!(
        shown(&status(Some(ms(2026, 12, 9).into()), Some(false))),
        Some(Strip {
            status: Some("Made 9 Dec".into()),
            line: "A passkey file opens this key. If you lose this computer and the paper, it gives your recovery key back.",
            action: "Make another…",
        })
    );
    assert_eq!(
        shown(&status(Some(ms(2025, 12, 9).into()), Some(false)))
            .unwrap()
            .status
            .as_deref(),
        Some("Made 9 Dec 2025"),
        "a day of another year names it"
    );
    assert_eq!(
        shown(&status(Some(Value::Null), Some(true))),
        Some(Strip {
            status: Some("None for this key yet".into()),
            line: "The recovery key was replaced, so files made before open the old key only. Make a new one.",
            action: "Make a passkey file…",
        })
    );
}

/// The vault's two new status samples decode, and the strip reads each one:
/// the made file's day, in the person's time zone, and the older key's line.
#[test]
fn the_pinned_passkey_file_samples_decode_and_read_on_the_strip() {
    let made: Status =
        decode_status(Ok(MADE_SAMPLE.as_bytes())).expect("the made-file sample decodes");
    assert_eq!(
        made.passkey_file_made_at_ms,
        crate::wire::recovery::FileMade::At(1_800_000_000_002)
    );
    assert!(!made.passkey_file_older_key);
    assert_eq!(
        strip(Some(&made), true, ms(2026, 12, 9), Zone::Utc),
        Some(Strip {
            status: Some("Made 15 Jan 2027".into()),
            line: words::MADE_LINE,
            action: words::ANOTHER_ACTION,
        }),
        "the newest file was made 15 Jan 2027 UTC, a year after the shown day"
    );
    let older: Status =
        decode_status(Ok(OLDER_KEY_SAMPLE.as_bytes())).expect("the older-key sample decodes");
    assert_eq!(
        older.passkey_file_made_at_ms,
        crate::wire::recovery::FileMade::None
    );
    assert!(older.passkey_file_older_key);
    assert_eq!(
        strip(Some(&older), true, ms(2026, 12, 9), Zone::Utc),
        Some(Strip {
            status: Some(words::NONE_STATUS.into()),
            line: words::OLDER_LINE,
            action: words::MAKE_ACTION,
        })
    );
}

#[test]
fn the_strip_shows_only_for_a_plainly_kept_key_on_a_computer_with_passkeys() {
    let kept = status(Some(Value::Null), Some(false));
    assert!(strip(Some(&kept), true, NOW, Zone::Utc).is_some());
    assert_eq!(
        strip(Some(&kept), false, NOW, Zone::Utc),
        None,
        "no system passkey (Linux): no strip"
    );
    assert_eq!(strip(None, true, NOW, Zone::Utc), None, "before a read");
    let changes: [fn(&mut Status); 3] = [
        |s| s.recovery_key_id = None,
        |s| s.recovery_change_pending = true,
        |s| s.recovery_key_unreadable = true,
    ];
    for change in changes {
        let mut status = kept.clone();
        change(&mut status);
        assert_eq!(
            strip(Some(&status), true, NOW, Zone::Utc),
            None,
            "{status:?}"
        );
    }
    let mut conflict = kept.clone();
    conflict.fleet_recovery_key_conflict = true;
    assert!(
        strip(Some(&conflict), true, NOW, Zone::Utc).is_some(),
        "the other computers' keys don't change this computer's"
    );
}

#[test]
fn the_file_and_the_passkey_are_named_from_the_key_and_the_credential() {
    let credential = vector("inputs", "credential_id_hex");
    assert_eq!(
        file_name(KEY, &credential),
        sealed().file_name,
        "the vault names the sample's file the same way"
    );
    assert_eq!(
        file_name(KEY, &credential),
        "cortexkit-recovery-98eb7541-a03e290b.ckrec"
    );
    assert_eq!(words::passkey_name(KEY), "CortexKit recovery 98eb7541");
    assert_eq!(
        words::file_line(150, "CortexKit recovery 98eb7541"),
        "About 200 bytes · opened by the passkey “CortexKit recovery 98eb7541”"
    );
    for (size, words) in [
        (0, "About 100 bytes"),
        (149, "About 100 bytes"),
        (150, "About 200 bytes"),
        (209, "About 200 bytes"),
        (250, "About 300 bytes"),
        (1_168, "About 1200 bytes"),
    ] {
        assert_eq!(words::about_bytes(size), words, "{size}");
    }
}

#[test]
fn continue_authorises_the_prepare_and_its_one_seal() {
    assert_eq!(
        operation(),
        Operation {
            kind: "recovery.passkey_prepare",
            target: "claustrum".into(),
            choice: "seal".into(),
        }
    );
}

#[test]
fn the_dialog_goes_from_intro_to_the_passkey_window_checking_save_and_saved() {
    let mut step = Step::intro();
    assert!(!step.busy());
    assert!(step.continue_pressed());
    assert!(step.busy());
    assert!(!step.continue_pressed(), "one press, one prepare");
    let ask = step.prepared(Ok(prepared()), NOW, HANDLE).unwrap();
    assert_eq!(ask.rp_id, "recovery.cortexkit.io");
    assert_eq!(ask.name, "CortexKit recovery 98eb7541");
    assert_eq!(ask.user_handle, HANDLE);
    assert_eq!(ask.prf_input, vector("inputs", "prf_input_hex"));
    assert_eq!(
        step,
        Step::Passkey {
            request: Request {
                request_id: REQUEST.into(),
                recovery_key_id: KEY.into(),
                expires_at_ms: 1_800_000_600_000,
            },
        }
    );
    assert!(step.busy());
    let seal = step.passkey_made(made(), NOW + 60_000).unwrap();
    assert_eq!(seal.request_id, REQUEST);
    assert_eq!(seal.credential_id, vector("inputs", "credential_id_hex"));
    assert!(matches!(step, Step::Checking { .. }));
    assert!(step.busy());
    let bytes = step.sealed(Ok(sealed()), NOW + 61_000).unwrap();
    assert_eq!(bytes, vector("outputs", "file_hex"));
    let file = File {
        name: "cortexkit-recovery-98eb7541-a03e290b.ckrec".into(),
        size: 150,
        passkey: "CortexKit recovery 98eb7541".into(),
    };
    assert_eq!(
        step,
        Step::Save {
            file: file.clone(),
            choosing: false,
            notice: None,
        }
    );
    assert_eq!(step.save_pressed().as_deref(), Some(file.name.as_str()));
    assert_eq!(step.save_pressed(), None, "one save window at a time");
    step.save_cancelled();
    assert_eq!(step.save_pressed().as_deref(), Some(file.name.as_str()));
    let path = PathBuf::from("/Users/ada/Library/Mobile Documents/com~apple~CloudDocs/CortexKit")
        .join(&file.name);
    step.written(path.clone(), "iCloud Drive › CortexKit".into(), true);
    assert_eq!(
        step,
        Step::Saved {
            file,
            folder: "iCloud Drive › CortexKit".into(),
            path,
        }
    );
}

#[test]
fn a_failed_save_names_the_folder_and_offers_another() {
    let mut step = checking();
    step.sealed(Ok(sealed()), NOW + 2).unwrap();
    let suggested = step.save_pressed().unwrap();
    step.written(
        PathBuf::from("/Volumes/Full/x.ckrec"),
        "/Volumes/Full".into(),
        false,
    );
    let Step::Save {
        choosing, notice, ..
    } = &step
    else {
        panic!("still saving, got {step:?}");
    };
    assert!(!choosing);
    assert_eq!(
        notice.as_deref(),
        Some("The file couldn’t be saved in /Volumes/Full. Pick another folder.")
    );
    assert_eq!(
        step.save_pressed(),
        Some(suggested),
        "Save… offers the original name again"
    );
}

#[test]
fn each_passkey_window_answer_has_its_words() {
    for (answer, words) in [
        (Made::Cancelled, "The passkey wasn’t made. Nothing changed."),
        (
            Made::NoPrf,
            "Your passkey app can’t make a recovery passkey. Your paper still opens the vault.",
        ),
        (
            Made::Failed("no system passkey in this build".into()),
            "This copy of the app can’t change the recovery key.",
        ),
    ] {
        let (mut step, _) = at_passkey_window();
        assert!(step.passkey_made(answer, NOW + 1).is_none(), "{words}");
        assert_eq!(step, intro_saying(words));
    }
}

#[test]
fn a_passkey_made_after_ten_minutes_sends_no_seal() {
    let (mut step, _) = at_passkey_window();
    assert!(step.passkey_made(made(), NOW + LIFETIME_MS).is_none());
    assert_eq!(
        step,
        intro_saying("This took more than 10 minutes. Start again.")
    );
    let (mut step, _) = at_passkey_window();
    assert!(step.passkey_made(made(), NOW + LIFETIME_MS - 1).is_some());
    // A vault deadline later than ten minutes from its answer is held to
    // ten minutes by this computer's clock.
    let mut late = prepared();
    late.expires_at_ms = NOW + 3 * LIFETIME_MS;
    let mut step = Step::intro();
    step.continue_pressed();
    step.prepared(Ok(late), NOW, HANDLE).unwrap();
    assert!(step.passkey_made(made(), NOW + LIFETIME_MS).is_none());
    assert_eq!(
        step,
        intro_saying("This took more than 10 minutes. Start again.")
    );
}

#[test]
fn each_prepare_refusal_has_its_words() {
    for (sample, words) in [
        (
            passkey!("prepare.no_recovery_key.json"),
            "The recovery key changed while this was open. Start again.",
        ),
        (
            passkey!("prepare.recovery_change_unfinished.json"),
            "A change to the recovery key didn’t finish. Finish it first.",
        ),
        (
            passkey!("prepare.recovery_key_unreadable.json"),
            "The vault can’t read its recovery key. Replace it instead.",
        ),
        (
            passkey!("prepare.store_error.json"),
            "The vault couldn’t save it. Nothing changed.",
        ),
        (
            passkey!("prepare.not_found.json"),
            "The vault couldn’t do this. Nothing changed.",
        ),
        (
            passkey!("prepare.invalid_params.json"),
            "The vault couldn’t do this. Nothing changed.",
        ),
    ] {
        let mut step = Step::intro();
        step.continue_pressed();
        let failure = decode_prepare(Ok(sample.as_bytes())).unwrap_err();
        assert!(step.prepared(Err(failure), NOW, HANDLE).is_none());
        assert_eq!(step, intro_saying(words), "{sample}");
    }
    for (failure, words) in [
        (
            Failure::Route("operator_carrier_required".into()),
            "This copy of the app can’t change the recovery key.",
        ),
        (
            Failure::Route("not_running".into()),
            "The vault can’t be reached right now. Nothing changed.",
        ),
        (
            Failure::NotSent,
            "The vault can’t be reached right now. Nothing changed.",
        ),
        (
            Failure::Lost,
            "The vault didn’t answer. Check Sign-ins & keys before trying again.",
        ),
    ] {
        let mut step = Step::intro();
        step.continue_pressed();
        step.prepared(Err(failure), NOW, HANDLE);
        assert_eq!(step, intro_saying(words));
    }
}

#[test]
fn each_seal_refusal_goes_back_to_continue_which_prepares_again() {
    for (sample, at, words) in [
        (
            passkey!("seal.approval_declined.json"),
            NOW + 2,
            "Verifying it’s you didn’t complete, so no file was made.",
        ),
        (
            passkey!("seal.approval_unavailable.json"),
            NOW + 2,
            crate::sign_ins::recovery::words::UNAVAILABLE,
        ),
        (
            passkey!("seal.recovery_key_changed.json"),
            NOW + 2,
            "The recovery key changed while this was open. Start again.",
        ),
        (
            passkey!("seal.recovery_change_unfinished.json"),
            NOW + 2,
            "A change to the recovery key didn’t finish. Finish it first.",
        ),
        (
            passkey!("seal.request_unknown.json"),
            NOW + LIFETIME_MS,
            "This took more than 10 minutes. Start again.",
        ),
        (
            passkey!("seal.request_unknown.json"),
            NOW + 2,
            "The vault couldn’t do this. Nothing changed.",
        ),
        (
            passkey!("seal.store_error.json"),
            NOW + 2,
            "The vault couldn’t save it. Nothing changed.",
        ),
    ] {
        let mut step = checking();
        assert!(step.sealed(Err(refusal(sample)), at).is_none());
        assert_eq!(step, intro_saying(words), "{sample}");
        assert!(
            step.continue_pressed(),
            "Continue starts again from the prepare"
        );
        assert!(matches!(
            step,
            Step::Intro {
                preparing: true,
                notice: None
            }
        ));
    }
    let mut step = checking();
    step.sealed(Err(Failure::Lost), NOW + 2);
    assert_eq!(
        step,
        intro_saying("The vault didn’t answer. Check Sign-ins & keys before trying again.")
    );
    let mut step = checking();
    let mut other = sealed();
    other.recovery_key_id = "34113bfccacd07804a40390223604c55".into();
    assert!(step.sealed(Ok(other), NOW + 2).is_none());
    assert_eq!(
        step,
        intro_saying("The recovery key changed while this was open. Start again."),
        "a file for another key than the one prepared"
    );
}

#[test]
fn an_answer_for_a_step_already_left_does_nothing() {
    let mut step = checking();
    assert!(
        step.passkey_made(made(), NOW + 3).is_none(),
        "a second passkey answer sends no second seal"
    );
    step.sealed(
        Err(refusal(passkey!("seal.approval_declined.json"))),
        NOW + 4,
    );
    let after = step.clone();
    assert!(step.passkey_made(made(), NOW + 5).is_none());
    assert!(step.sealed(Ok(sealed()), NOW + 5).is_none());
    assert!(step.prepared(Ok(prepared()), NOW + 5, HANDLE).is_none());
    assert_eq!(step, after);
}

#[test]
fn a_user_handle_is_fresh_each_time_and_never_printed() {
    let (first, second) = (user_handle().unwrap(), user_handle().unwrap());
    assert_ne!(first, second);
    let (_, ask) = at_passkey_window();
    let printed = format!("{ask:?}");
    assert!(!printed.contains("9, 9"), "{printed}");
    assert!(printed.contains("CortexKit recovery 98eb7541"));
}

#[test]
fn the_folder_is_named_from_the_nearest_place_the_person_knows() {
    let mac = |folder: &str| folder_words(folder, Some("/Users/ada"), '/');
    let windows = |folder: &str| folder_words(folder, Some(r"C:\Users\ada"), '\\');
    for (folder, words) in [
        (
            "/Users/ada/Library/Mobile Documents/com~apple~CloudDocs/CortexKit",
            "iCloud Drive › CortexKit",
        ),
        (
            "/Users/ada/Library/Mobile Documents/com~apple~CloudDocs",
            "iCloud Drive",
        ),
        (
            "/Users/ada/Library/CloudStorage/OneDrive-Personal/Backups",
            "OneDrive › Backups",
        ),
        (
            "/Users/ada/Library/CloudStorage/GoogleDrive-ada@example.com/My Drive",
            "Google Drive › My Drive",
        ),
        ("/Users/ada/Library/CloudStorage/Dropbox", "Dropbox"),
        ("/Users/ada/Library/CloudStorage/Box-Box/Keys", "Box › Keys"),
        (
            "/Users/ada/Library/CloudStorage/pCloud-ada/Keys",
            "pCloud-ada › Keys",
        ),
        ("/Users/ada/Documents/Keys/", "ada › Documents › Keys"),
        ("/Users/ada", "ada"),
        ("/users/ADA/Documents", "ada › Documents"),
        ("/Users/adaline/Documents", "/Users/adaline/Documents"),
        ("/Volumes/Backup/Keys", "/Volumes/Backup/Keys"),
        ("/", "/"),
    ] {
        assert_eq!(mac(folder), words, "{folder}");
    }
    for (folder, words) in [
        (r"C:\Users\ada\OneDrive\CortexKit", "OneDrive › CortexKit"),
        (
            r"C:\Users\ada\OneDrive - Contoso\Keys",
            "OneDrive - Contoso › Keys",
        ),
        (r"C:\Users\ada\iCloudDrive\Keys", "iCloud Drive › Keys"),
        (r"C:\Users\ada\Documents", "ada › Documents"),
        (r"c:\users\ada\Documents", "ada › Documents"),
        (r"D:\Backups\Keys", r"D:\Backups\Keys"),
    ] {
        assert_eq!(windows(folder), words, "{folder}");
    }
    assert_eq!(
        folder_words("/Users/ada/Documents", None, '/'),
        "/Users/ada/Documents",
        "with no home folder known, the whole path"
    );
}

/// A lost or replaced connection to the vault ends a try that hadn't
/// reached the seal, calls a seal on its way an answer never known, and
/// leaves a file to save, or saved, as it was.
#[test]
fn a_lost_link_ends_a_try_before_its_seal_and_never_knows_a_seal_on_its_way() {
    use crate::sign_ins::recovery::words as key_words;
    let request = Request {
        request_id: REQUEST.into(),
        recovery_key_id: KEY.into(),
        expires_at_ms: NOW + LIFETIME_MS,
    };
    let ended = |line| Step::Intro {
        preparing: false,
        notice: Some(line),
    };
    for mut step in [
        Step::Intro {
            preparing: true,
            notice: None,
        },
        Step::Passkey {
            request: request.clone(),
        },
    ] {
        step.link_lost(NOW);
        assert_eq!(step, ended(key_words::UNREACHABLE));
    }
    let mut checking = Step::Checking {
        request,
        file_name: "file.ckrec".into(),
    };
    checking.link_lost(NOW);
    assert_eq!(checking, ended(key_words::NO_ANSWER));
    let file = File {
        name: "file.ckrec".into(),
        size: 200,
        passkey: "CortexKit recovery 98eb7541".into(),
    };
    for step in [
        Step::intro(),
        Step::Save {
            file: file.clone(),
            choosing: true,
            notice: None,
        },
        Step::Saved {
            file,
            folder: "Documents".into(),
            path: "/home/ada/Documents/file.ckrec".into(),
        },
    ] {
        let mut after = step.clone();
        after.link_lost(NOW);
        assert_eq!(after, step);
    }
}
