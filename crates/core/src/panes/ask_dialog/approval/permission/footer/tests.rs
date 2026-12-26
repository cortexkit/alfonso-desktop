use std::sync::Arc;

use chrono::Utc;
use serde_json::Value;

use super::*;
use crate::grant_review::GrantReview;
use crate::panes::ask_dialog::approval::permission::project;

const PORTABLE: &str = "Portable";

fn served(case: &str) -> Arc<GrantReview> {
    let suite: Value = serde_json::from_str(fixture!("grant-card-v2.3/cases.json")).unwrap();
    let case = suite["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|served| served["case"] == case)
        .unwrap();
    GrantReview::decode(&case["get"]["reply"]["result"]).unwrap()
}

fn neutral(words: &str) -> Option<Note> {
    Some(Note {
        words: words.into(),
        warning: false,
    })
}

fn warning(words: &str) -> Option<Note> {
    Some(Note {
        words: words.into(),
        warning: true,
    })
}

#[test]
fn first_use_names_where_setup_happens_and_the_answer_still_to_choose() {
    assert_eq!(
        setup(State::SetUp, Filed::Here, "Allow"),
        Setup {
            first: Some(First::SetUp("Set up approvals")),
            note: neutral(
                "Set up approvals on this computer first. You\u{2019}ll still need to choose Allow."
            ),
            ..Setup::default()
        }
    );
    assert_eq!(
        setup(State::SetUp, Filed::On(PORTABLE), "Allow").note,
        neutral("Set up approvals for Portable first. You\u{2019}ll still need to choose Allow.")
    );
    // A review of permissions already given is answered with Keep.
    assert_eq!(
        setup(State::SetUp, Filed::Here, "Keep").note,
        neutral(
            "Set up approvals on this computer first. You\u{2019}ll still need to choose Keep."
        )
    );
}

#[test]
fn the_same_key_lost_offers_set_up_again_with_the_computers_page_warning() {
    let again = setup(State::SetUpAgain, Filed::On(PORTABLE), "Allow");
    assert_eq!(again.first, Some(First::SetUp("Set up again")));
    assert_eq!(
        again.note,
        warning("On for other approvals. Set up again to approve permissions on Portable.")
    );
    assert!(!again.cancel && again.challenge.is_none());
}

#[test]
fn setting_up_is_inert_with_the_check_note() {
    assert_eq!(
        setup(State::SettingUp, Filed::On(PORTABLE), "Allow"),
        Setup {
            first: Some(First::Progress {
                of: "Set up approvals"
            }),
            note: neutral("Verify it\u{2019}s you to finish setup."),
            ..Setup::default()
        }
    );
}

#[test]
fn setting_up_again_differs_only_in_the_answer_it_is_spoken_as() {
    assert_eq!(
        setup(State::SettingUpAgain, Filed::On(PORTABLE), "Allow"),
        Setup {
            first: Some(First::Progress { of: "Set up again" }),
            ..setup(State::SettingUp, Filed::On(PORTABLE), "Allow")
        }
    );
}

#[test]
fn a_status_read_is_a_neutral_note_and_a_failed_one_a_warning_with_only_check_again() {
    assert_eq!(
        setup(State::Checking, Filed::Here, "Allow"),
        Setup {
            note: neutral("Checking approval setup\u{2026}"),
            ..Setup::default()
        }
    );
    let unconfirmed = setup(
        State::Recheck(Status::Here(LocalState::Unconfirmed)),
        Filed::Here,
        "Allow",
    );
    assert_eq!(unconfirmed.first, Some(First::CheckAgain));
    assert_eq!(
        unconfirmed.note,
        warning("This computer hasn\u{2019}t confirmed the change yet.")
    );
    for (status, words) in [
        (
            Status::Here(LocalState::CheckFailed),
            "Couldn\u{2019}t check approval setup.".to_owned(),
        ),
        (
            Status::Here(LocalState::CheckUnavailable),
            "This computer can\u{2019}t ask you to verify it\u{2019}s you right now.".to_owned(),
        ),
        (
            Status::Paired(Permission::CheckFailed),
            "Couldn\u{2019}t check approval setup.".to_owned(),
        ),
        (
            Status::Paired(Permission::Unverified),
            "On for other approvals. Couldn\u{2019}t verify permission approvals on Portable."
                .to_owned(),
        ),
        (
            Status::Paired(Permission::TurnOffUnconfirmed),
            "Portable hasn\u{2019}t confirmed the change yet.".to_owned(),
        ),
        // A paired setup whose reply was lost.
        (
            Status::Paired(Permission::SetupUnconfirmed),
            "Portable didn\u{2019}t confirm setup. Check before trying again.".to_owned(),
        ),
    ] {
        let recheck = setup(State::Recheck(status), Filed::On(PORTABLE), "Allow");
        assert_eq!(recheck.first, Some(First::CheckAgain), "{status:?}");
        assert_eq!(recheck.note, warning(&words), "{status:?}");
        assert!(!recheck.cancel && recheck.challenge.is_none());
    }
    // A key that is gone, here or as a paired computer names it, is set up
    // again in Computers, which the note says.
    for (status, filed, words) in [
        (
            Status::Here(LocalState::KeyGone),
            Filed::Here,
            "Needs setting up again: this computer\u{2019}s saved key is gone. Set up again in \
             Computers.",
        ),
        (
            Status::Here(LocalState::DifferentKey),
            Filed::Here,
            "Needs setting up again: this computer has a different approval key. Set up again in \
             Computers.",
        ),
        (
            Status::PairedKey { gone: true },
            Filed::On(PORTABLE),
            "Needs setting up again: this computer\u{2019}s saved key is gone. Set up again in \
             Computers.",
        ),
        (
            Status::PairedKey { gone: false },
            Filed::On(PORTABLE),
            "Needs setting up again: this computer has a different approval key. Set up again in \
             Computers.",
        ),
    ] {
        assert_eq!(
            setup(State::Explained(status), filed, "Allow"),
            Setup {
                note: warning(words),
                ..Setup::default()
            },
            "{status:?}"
        );
    }
}

#[test]
fn an_unavailable_key_or_an_oversized_request_offers_nothing_to_set_up() {
    assert_eq!(
        setup(State::KeyUnavailable, Filed::Here, "Allow"),
        Setup {
            note: warning("This computer\u{2019}s approval key is unavailable."),
            ..Setup::default()
        }
    );
    assert_eq!(
        setup(State::CannotFit, Filed::On(PORTABLE), "Keep"),
        Setup {
            note: warning(
                "This computer can\u{2019}t show the whole request when you verify it\u{2019}s you. Use another device to approve it."
            ),
            ..Setup::default()
        }
    );
}

#[test]
fn a_typed_confirmation_offers_confirm_only_once_it_shows_whole() {
    const WORDS: &str = "Register this computer for approvals? Enter PROCEED.";
    assert_eq!(
        setup(
            State::Typed {
                words: WORDS,
                whole: Some(true)
            },
            Filed::Here,
            "Allow"
        ),
        Setup {
            first: Some(First::Confirm),
            challenge: Some(WORDS.into()),
            cancel: true,
            note: None,
        }
    );
    // Before it is measured, only Cancel stands, with nothing to explain.
    assert_eq!(
        setup(
            State::Typed {
                words: WORDS,
                whole: None
            },
            Filed::Here,
            "Allow"
        ),
        Setup {
            cancel: true,
            ..Setup::default()
        }
    );
    // Words that can't be shown whole, or none at all, never get Confirm or
    // part of a challenge; Cancel stays.
    for words in [WORDS, "  "] {
        let whole = Some(words.trim().is_empty());
        assert_eq!(
            setup(State::Typed { words, whole }, Filed::Here, "Allow"),
            Setup {
                cancel: true,
                note: warning(CANNOT_FIT),
                ..Setup::default()
            }
        );
    }
}

#[test]
fn another_views_setup_is_pointed_to_without_controls() {
    assert_eq!(
        setup(
            State::Observer(Observer::OtherWindow),
            Filed::On(PORTABLE),
            "Allow"
        ),
        Setup {
            note: neutral("Finish setup in the other window."),
            ..Setup::default()
        }
    );
}

#[test]
fn the_later_warning_counts_the_checked_computers_and_keep_is_named_keep() {
    let one = served("use-one-repository");
    let one = project(Some(&*one), &Utc).unwrap();
    assert_eq!(one.computers().len(), 1);
    assert_eq!(one.later_warning(), None);
    assert_eq!(one.grant_word(), "Allow");

    let keep = served("keep-existing-37-rows");
    let keep = project(Some(&*keep), &Utc).unwrap();
    assert_eq!(keep.computers().len(), 2);
    assert_eq!(
        keep.later_warning(),
        Some("A listed computer may apply this approval later without asking again.")
    );
    assert_eq!(keep.grant_word(), "Keep");
    assert_eq!(
        keep.intro,
        "These permissions move together. Check what each Fonso can do before you approve."
    );
}

/// With no key here that can sign the answer, nothing stands in Allow's
/// place, on this computer's own request or a paired one's.
#[test]
fn a_request_no_key_here_can_sign_only_says_where_to_answer() {
    for filed in [Filed::Here, Filed::On("Test VM")] {
        assert_eq!(
            setup(State::Phone, filed, "Allow"),
            Setup {
                note: Some(Note {
                    words: "Answer this on your phone.".into(),
                    warning: false,
                }),
                ..Setup::default()
            }
        );
    }
}

/// Neither a key store nor the vault here: the request says so and where it
/// can be answered, and Check again asks once more.
#[test]
fn a_computer_that_can_keep_no_key_says_so_and_offers_the_phone() {
    let footer = setup(
        State::Recheck(Status::Here(LocalState::NotServed)),
        Filed::Here,
        "Allow",
    );
    assert_eq!(footer.first, Some(First::CheckAgain));
    assert_eq!(
        footer.note.map(|note| note.words).as_deref(),
        Some(
            "This computer can\u{2019}t ask you to verify it\u{2019}s you yet. Answer this on your phone."
        )
    );
}
