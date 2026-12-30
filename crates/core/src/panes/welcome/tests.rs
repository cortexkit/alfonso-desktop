use super::*;
use crate::panes::setup::{Weight, step};
use crate::setup::decode_line;
use crate::setup::state::SetupState;

fn replay(stdout: &str, lines: usize) -> SetupState {
    let mut state = SetupState::default();
    for line in stdout.lines().take(lines) {
        state.apply(decode_line(line.as_bytes()));
    }
    state
}

const FULL: &str = fixture!("ck-setup-stream-v1/full-install.jsonl");
const FAILED: &str = fixture!("ck-setup-stream-v1/failed-part.jsonl");

const HERE: [Here; 6] = [
    Here::Unknown,
    Here::NotInstalled,
    Here::NotSetUp,
    Here::NotRunning,
    Here::StoppedByPerson,
    Here::Running,
];

/// The welcome one word on this computer, the hint's or the read's, gives:
/// only the two that say CortexKit isn't set up here.
fn welcome_for(here: Here) -> Option<Welcome> {
    [
        (Here::NotInstalled, Welcome::CantSetUp),
        (Here::NotSetUp, Welcome::SetUp),
    ]
    .into_iter()
    .find_map(|(said, welcome)| (said == here).then_some(welcome))
}

const FAILED_TRY: Unlinked<'static> = Unlinked::Unavailable("CortexKit didn't answer.");

#[test]
fn a_link_that_connects_never_shows_the_welcome() {
    for hint in HERE {
        for read in HERE {
            assert_eq!(welcome(None, hint, read), None, "{hint:?} {read:?}");
        }
    }
}

#[test]
fn while_the_first_try_is_out_the_hint_alone_decides() {
    for hint in HERE {
        for read in HERE {
            assert_eq!(
                welcome(Some(Unlinked::Connecting), hint, read),
                welcome_for(hint),
                "{hint:?} {read:?}"
            );
        }
    }
    // A computer without CortexKit opens on the welcome before any try has
    // answered; one whose files say it is set up keeps the usual frame.
    assert_eq!(
        welcome(
            Some(Unlinked::Connecting),
            Here::NotInstalled,
            Here::Unknown
        ),
        Some(Welcome::CantSetUp)
    );
    assert_eq!(
        welcome(Some(Unlinked::Connecting), Here::NotSetUp, Here::Unknown),
        Some(Welcome::SetUp)
    );
    assert_eq!(
        welcome(Some(Unlinked::Connecting), Here::Unknown, Here::NotSetUp),
        None,
        "a read never runs before a try has failed"
    );
}

#[test]
fn after_a_failed_try_the_status_read_replaces_the_hint_once_it_says_something() {
    for hint in HERE {
        for read in HERE {
            let expected = if read == Here::Unknown {
                welcome_for(hint)
            } else {
                welcome_for(read)
            };
            assert_eq!(
                welcome(Some(FAILED_TRY), hint, read),
                expected,
                "{hint:?} {read:?}"
            );
        }
    }
    // The read's answer wins either way round.
    assert_eq!(
        welcome(Some(FAILED_TRY), Here::NotSetUp, Here::NotRunning),
        None
    );
    assert_eq!(
        welcome(Some(FAILED_TRY), Here::Unknown, Here::NotSetUp),
        Some(Welcome::SetUp)
    );
    assert_eq!(
        welcome(Some(FAILED_TRY), Here::NotSetUp, Here::NotInstalled),
        Some(Welcome::CantSetUp)
    );
    // A computer whose service definition is there but whose daemon is
    // down keeps the usual notice until the read answers, and after.
    for read in [Here::Unknown, Here::NotRunning, Here::Running] {
        assert_eq!(welcome(Some(FAILED_TRY), Here::Unknown, read), None);
    }
}

#[test]
fn the_welcome_offers_setup_only_where_ck_can_run_it() {
    assert!(Welcome::SetUp.can_set_up());
    assert!(!Welcome::CantSetUp.can_set_up());
    assert_eq!(Welcome::SetUp.note(), PLAN_FIRST);
    assert_eq!(Welcome::CantSetUp.note(), CANT_SET_UP);
}

/// The names are those the release workflow publishes.
#[test]
fn the_setup_download_is_a_file_that_the_release_makes() {
    let workflow = include_str!("../../../../../.github/workflows/release.yml");
    // No Alfonso Setup is made for Macs with Intel.
    let made = !cfg!(all(target_os = "macos", target_arch = "x86_64"));
    let url = setup_download();
    assert_eq!(url.is_some(), made);
    let Some(url) = url else { return };
    let file = url.rsplit('/').next().unwrap();
    let platform = file
        .strip_prefix("alfonso-setup-")
        .and_then(|name| name.strip_suffix(".zip"))
        .unwrap();
    assert!(
        workflow.contains(&format!("- platform: {platform}\n")),
        "{url}"
    );
    assert!(crate::link_text::goes_out(&url));
}

#[test]
fn the_full_windows_done_continues_and_its_escape_never_closes() {
    let done = replay(FULL, usize::MAX);
    let at = step(&done, None);
    assert_eq!(at, Step::Done);
    let foot = full_foot(&at, false, true);
    assert_eq!(foot.buttons.len(), 1);
    assert_eq!(foot.buttons[0].label, setup::CONTINUE);
    assert_eq!(foot.buttons[0].act, Act::Close);
    assert_eq!(foot.buttons[0].weight, Weight::Primary);
    assert_eq!(foot.hints, [(&["Return"][..], setup::CONTINUE.to_owned())]);
    assert!(!escape_shown(&foot));

    // Every other step keeps the sheet's foot as it is.
    let failed = replay(FAILED, usize::MAX);
    let at = step(&failed, None);
    assert!(matches!(at, Step::PartFailed(_)));
    assert_eq!(full_foot(&at, false, true), setup::foot(&at, false, true));
    assert!(!escape_shown(&full_foot(&at, false, true)));
    for lines in [3, 4, 18] {
        let state = replay(FULL, lines);
        let at = step(&state, None);
        let foot = full_foot(&at, false, true);
        assert_eq!(foot, setup::foot(&at, false, true), "{lines} lines");
        assert!(escape_shown(&foot), "{at:?} takes Escape");
    }
}
