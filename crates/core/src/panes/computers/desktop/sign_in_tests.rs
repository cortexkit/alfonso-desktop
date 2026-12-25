use super::*;
use OwnStanding::Absent;

#[test]
fn sign_in_choices_have_marks_and_keep_their_number_keys() {
    let (_, parts) = steps(&Joining::Choosing, Absent, false, None, false, false);
    let [Part::Line(_), Part::Buttons(buttons)] = parts.as_slice() else {
        panic!("expected the sign-in choice row");
    };
    assert_eq!(buttons.len(), 6);
    for (button, (way, key)) in buttons
        .iter()
        .zip(Way::ALL.into_iter().zip(["1", "2", "3", "4", "5"]))
    {
        assert_eq!(button.label, way.name());
        assert!(matches!(button.mark, Some(Mark::Way(mark)) if mark == way));
        assert_eq!(button.action.key(), Some(key));
    }
    assert_eq!(buttons[5].label, "Cancel");
    assert_eq!(buttons[5].action.key(), Some("Esc"));
}

#[test]
fn sign_in_code_panel_changes_words_and_actions_only_after_opening() {
    let state = |way, opened| Joining::Browser {
        way,
        code: "WDJB-MJHT".into(),
        opened,
        notice: None,
    };
    let (title, first) = steps(&state(Way::GitHub, false), Absent, false, None, true, false);
    assert_eq!(title, Some("Joining your account"));
    let [Part::Line(line), Part::Code(code), Part::Buttons(buttons)] = first.as_slice() else {
        panic!("expected code and controls without a waiting line");
    };
    assert_eq!(
        line.words,
        "Copy this code, then enter it on GitHub’s page."
    );
    assert_eq!(code, "WDJB-MJHT");
    assert_eq!(
        labels(buttons),
        ["Copy code and open GitHub", "Copy code", "Cancel"]
    );
    assert!(matches!(buttons[0].look, Look::Primary));
    assert_eq!(buttons[0].action, Action::CopyAndOpen);
    assert!(matches!(buttons[1].mark, Some(Mark::Copy)));

    let (_, waiting) = steps(&state(Way::Google, true), Absent, false, None, true, true);
    let [
        Part::Line(line),
        Part::Code(_),
        Part::Line(wait),
        Part::Buttons(buttons),
    ] = waiting.as_slice()
    else {
        panic!("expected browser waiting line under the code");
    };
    assert_eq!(line.words, "Enter the code on Google’s page.");
    assert_eq!(wait.words, "Waiting for you to finish in the browser…");
    assert_eq!(
        labels(buttons),
        ["Open Google’s page again", "Copied", "Cancel"]
    );
    assert!(matches!(buttons[0].look, Look::Primary));
    assert_eq!(buttons[0].action, Action::Open);
    assert_eq!(buttons[1].action, Action::Copy);
    assert!(matches!(buttons[1].mark, Some(Mark::Copied)));

    let (_, no_page) = steps(
        &state(Way::GitHub, false),
        Absent,
        false,
        None,
        false,
        false,
    );
    assert!(
        matches!(no_page.last(), Some(Part::Buttons(buttons)) if labels(buttons) == ["Copy code", "Cancel"])
    );
}

#[test]
fn sign_in_code_refusals_do_not_claim_success() {
    for (notice, words, opened) in [
        (
            BrowserNotice::CopyFailed,
            "The code couldn’t be copied.",
            false,
        ),
        (
            BrowserNotice::CopyFailedAndOpened,
            "The code couldn’t be copied. Type it on GitHub’s page.",
            true,
        ),
        (
            BrowserNotice::OpenFailed { copied: true },
            "The browser didn’t open. The code is copied; press again to try.",
            false,
        ),
        (
            BrowserNotice::OpenFailed { copied: false },
            "The browser didn’t open and the code couldn’t be copied. Press again to try.",
            false,
        ),
    ] {
        let state = Joining::Browser {
            way: Way::GitHub,
            code: "WDJB-MJHT".into(),
            opened,
            notice: Some(notice),
        };
        let (_, parts) = steps(&state, Absent, false, None, true, false);
        assert!(matches!(&parts[2], Part::Line(line) if line.words == words));
        assert!(
            matches!(parts.last(), Some(Part::Buttons(buttons)) if buttons[0].action == if opened { Action::Open } else { Action::CopyAndOpen })
        );
    }
}

fn labels(buttons: &[Button]) -> Vec<&str> {
    buttons.iter().map(|button| button.label.as_ref()).collect()
}

/// A lost answer can keep the request on its way for the better part of a
/// minute, so the person can stop it. An ordinary join never shows the button.
#[test]
fn a_request_that_takes_long_can_be_cancelled_with_the_button_and_escape() {
    for (state, stoppable) in [(Joining::Sending, false), (Joining::StillSending, true)] {
        let (title, parts) = steps(&state, Absent, false, None, false, false);
        assert_eq!(title, Some("Joining your account"));
        let Some(Part::Line(line)) = parts.first() else {
            panic!("expected what is under way");
        };
        assert_eq!(line.words, "Sending this app’s request to your account…");
        let buttons = parts.iter().find_map(|part| match part {
            Part::Buttons(buttons) => Some(labels(buttons)),
            _ => None,
        });
        assert_eq!(buttons, stoppable.then(|| vec!["Cancel"]));
        assert_eq!(
            key("escape", &state, true, None),
            stoppable.then_some(Action::Stop)
        );
    }
}
