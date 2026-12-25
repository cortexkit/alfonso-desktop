use serde_json::json;

use super::*;

fn shown(mode: Mode, status: Status) -> Option<(Tone, &'static str, bool)> {
    line(Some(mode), Some(Answer::Found(status)))
        .map(|line| (line.tone, line.words, line.check_again))
}

#[test]
fn each_answer_under_automatic_says_what_the_module_found() {
    use Status::*;
    let cases = [
        (Detected, Some((Tone::Success, FOUND, false))),
        (NotInstalled, Some((Tone::Warning, MISSING, true))),
        (Unverified, Some((Tone::Warning, UNVERIFIED, true))),
        (Unsupported, Some((Tone::Info, UNSUPPORTED, false))),
        // The module still runs with the setting it had before.
        (Off, Some((Tone::Info, TURNS_ON, false))),
        (Unknown, None),
    ];
    for (status, expected) in cases {
        assert_eq!(shown(Mode::Automatic, status), expected, "{status:?}");
    }
}

#[test]
fn off_says_nothing_once_the_module_runs_with_it() {
    assert_eq!(shown(Mode::Off, Status::Off), None);
}

#[test]
fn off_waits_for_a_restart_while_the_module_still_looks_for_chrome() {
    use Status::*;
    for status in [Detected, NotInstalled, Unverified, Unsupported] {
        assert_eq!(
            shown(Mode::Off, status),
            Some((Tone::Info, TURNS_OFF, false)),
            "{status:?}"
        );
    }
}

#[test]
fn a_failed_read_says_so_whatever_the_setting() {
    for mode in [Some(Mode::Automatic), Some(Mode::Off), None] {
        assert_eq!(
            line(mode, Some(Answer::Failed)),
            Some(Line {
                tone: Tone::Danger,
                words: FAILED,
                check_again: true
            })
        );
    }
}

#[test]
fn nothing_shows_before_a_read_answers_or_without_a_known_setting() {
    assert_eq!(line(Some(Mode::Automatic), None), None);
    assert_eq!(line(None, Some(Answer::Found(Status::Detected))), None);
}

#[test]
fn the_setting_is_read_from_the_schema_values() {
    assert_eq!(Mode::of(Some(&json!("automatic"))), Some(Mode::Automatic));
    assert_eq!(Mode::of(Some(&json!("off"))), Some(Mode::Off));
    assert_eq!(Mode::of(Some(&json!("chrome"))), None);
    assert_eq!(Mode::of(Some(&json!(true))), None);
    assert_eq!(Mode::of(None), None);
}

#[test]
fn each_browser_state_has_its_words() {
    assert_eq!(FOUND, "Google Chrome is ready on this computer.");
    assert_eq!(
        MISSING,
        "Google Chrome isn\u{2019}t on this computer. Install it, then check again."
    );
    assert_eq!(
        UNVERIFIED,
        "Couldn\u{2019}t verify Google Chrome on this computer. Check the Chrome installation, then check again."
    );
    assert_eq!(
        TURNS_ON,
        "Turns on after Browser and Computer Use restarts."
    );
    assert_eq!(
        TURNS_OFF,
        "Turns off after Browser and Computer Use restarts. Until then, Fonsos can still use Chrome."
    );
    assert_eq!(
        UNSUPPORTED,
        "This version of Browser and Computer Use has no Fonso browser on this computer."
    );
    assert_eq!(
        FAILED,
        "Couldn\u{2019}t check for Google Chrome: Browser and Computer Use isn\u{2019}t running right now."
    );
    assert_eq!(CHECKING, "Checking\u{2026}");
}
