//! Rehearse the setup-only handoff with recorded streams. There is no
//! process, installed program, or way to open an app in this test.

use super::{Entry, Mode, Outcome, SetupState, args, replay, sample};
use crate::setup::inputs::bootstrap_args;

/// A successful stream can only start a check of placement. It does not
/// establish the identity of a file at the installation path.
fn can_check_placement(state: &SetupState, process_exit: Option<i32>) -> bool {
    process_exit == Some(0)
        && state.outcome() == Some(Outcome::Finished)
        && state
            .start
            .as_ref()
            .is_some_and(|start| start.mode == Mode::Install && !start.dry_run)
        && !state.stopping
        && state.summary.is_some()
}

#[test]
fn only_the_bundled_command_asks_for_bootstrap() {
    assert_eq!(
        bootstrap_args(None),
        ["setup", "--stream", "--bootstrap-desktop"]
    );
    assert_eq!(
        bootstrap_args(Some(321)),
        [
            "setup",
            "--stream",
            "--bootstrap-desktop",
            "--parent-window",
            "321"
        ]
    );
    assert_eq!(
        args(Entry::RunAgain, Some(321)),
        ["setup", "--stream", "--parent-window", "321"]
    );
    assert_eq!(args(Entry::RunAgain, None), ["setup", "--stream"]);
    assert_eq!(args(Entry::Choose, None), ["setup", "--stream", "--choose"]);
}

/// A setup that also installs Alfonso names it in `installed_app` on the
/// stream's last line. Named on the line before it, or with a digest this app
/// can't use, as here, it must leave the setup finished all the same.
#[test]
fn an_installed_app_named_at_the_end_still_reads_as_a_finished_setup() {
    let app = r#""installed_app":{"app":"alfonso-desktop","version":"1.0.0","index_pair_sha256":"00"},"type""#;
    for kind in ["end", "summary"] {
        let mut named = 0;
        let mut state = SetupState::default();
        for line in sample("full-install").lines() {
            let mut line = line.to_owned();
            if line.ends_with(&format!(r#""type":"{kind}"}}"#)) {
                line = line.replacen(r#""type""#, app, 1);
                named += 1;
            }
            let decoded = super::decode_line(line.as_bytes());
            assert!(decoded.is_ok(), "{kind}: {decoded:?}");
            state.apply(decoded);
        }
        assert_eq!(named, 1, "{kind}");
        assert_eq!(state.outcome(), Some(Outcome::Finished), "{kind}");
    }
}

#[test]
fn a_successful_end_is_not_a_successful_process_exit() {
    let recording = sample("full-install");
    for code in [None, Some(1), Some(2), Some(130), Some(0)] {
        let mut state = replay(recording);
        state.process_ended(code);
        // The ordinary setup screen deliberately trusts the end event,
        // even when a wrapper exits with another status.
        assert_eq!(state.outcome(), Some(Outcome::Finished));
        assert_eq!(can_check_placement(&state, code), code == Some(0));
    }
    for n in 0..recording.lines().count() {
        let prefix = recording.lines().take(n).collect::<Vec<_>>().join("\n");
        let mut state = replay(&prefix);
        state.process_ended(Some(0));
        assert!(
            !can_check_placement(&state, Some(0)),
            "stopped after {n} lines"
        );
    }
    for name in [
        "dry-run",
        "bad-args",
        "declined",
        "could-not-continue",
        "stopped",
        "failed-part",
        "plan-changed",
    ] {
        let state = replay(sample(name));
        assert!(!can_check_placement(&state, Some(0)), "{name}");
    }
}
