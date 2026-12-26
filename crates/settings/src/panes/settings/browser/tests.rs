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
