//! What Alfonso does on Windows and Linux when CortexKit's background service
//! restarted under it. There the service recognises only an Alfonso it started
//! itself, and it forgets that as it restarts, so every module refuses the
//! Alfonso that is still open. That one quits and has itself opened again, by
//! itself, once nothing of the person's would be lost. On macOS a copy is
//! recognised by its signature, and nothing here applies.
//!
//! A version of Alfonso may wait to be put in place, so the same command runs
//! first as for a restart into a new version ([`crate::app_update`]), and its
//! answer says how the installed copy opens ([`after`]).

use std::time::Duration;

use crate::app_update::{FAILED, NOTHING, STARTED, Unfinished, WAITING, read};

/// How long this process has to have been recognised before it opens itself
/// again. A service that crashes again and again would otherwise close and
/// open Alfonso each time.
pub const RECOGNISED_FOR: Duration = Duration::from_secs(60);

/// The notice's title, and the status bar's words while it stands.
pub const TITLE: &str = "CortexKit restarted";
const WHEN_DONE: &str = "Alfonso opens again when you\u{2019}re done here.";
/// The person has nothing to do here while only these are at work.
const WHEN_UPDATED: &str = "Alfonso opens again when the update is done.";
const WHEN_SET_UP: &str = "Alfonso opens again when setup is done.";
/// While `ck` is asked how the installed copy opens.
const SOON: &str = "Alfonso opens again in a moment.";
/// In the bar for changes that aren't applied, where the notice doesn't stand.
pub const DISCARD_FIRST: &str =
    "CortexKit restarted. Alfonso opens again once you discard these changes.";

/// How the installed copy opens once this one has closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// A helper of `ck` puts the waiting version in place and opens it.
    Helper,
    /// No helper runs: this copy asks the service to open the installed one,
    /// as its last act.
    Ask,
}

/// What the command's one line allows, none when it gave none in time. Without
/// an answer that can be read, Alfonso stays open and the person decides.
pub fn after(line: Option<&[u8]>) -> Option<Next> {
    let line = read(line)?;
    match line.state.as_str() {
        // A reason explains why nothing started.
        STARTED => line.reason.is_none().then_some(Next::Helper),
        NOTHING | FAILED | WAITING => Some(Next::Ask),
        _ => None,
    }
}

/// What the notice in place of the panes says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub line: &'static str,
    /// What closing Alfonso would lose, a line for each.
    pub unfinished: Vec<&'static str>,
    /// Whether the person can have it open again at once. An update and setup
    /// at work are never cut off.
    pub button: bool,
}

pub fn notice(unfinished: &[Unfinished]) -> Notice {
    Notice {
        line: match unfinished {
            [] => SOON,
            [Unfinished::Update] => WHEN_UPDATED,
            [Unfinished::SetupRuns] => WHEN_SET_UP,
            _ => WHEN_DONE,
        },
        unfinished: unfinished.iter().map(|one| one.words()).collect(),
        button: !unfinished.is_empty() && !unfinished.iter().any(|one| one.at_work()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every recorded answer, by the state its file name gives.
    #[test]
    fn each_recorded_answer_says_how_the_installed_copy_opens() {
        for (bytes, next) in [
            (
                fixture_bytes!("ck-app-place-v1/started.json").as_slice(),
                Some(Next::Helper),
            ),
            (
                fixture_bytes!("ck-app-place-v1/nothing.json"),
                Some(Next::Ask),
            ),
            (
                fixture_bytes!("ck-app-place-v1/waiting-app_running.json"),
                Some(Next::Ask),
            ),
            (
                fixture_bytes!("ck-app-place-v1/waiting-busy.json"),
                Some(Next::Ask),
            ),
            (
                fixture_bytes!("ck-app-place-v1/failed-place_failed.json"),
                Some(Next::Ask),
            ),
            // The command never gives this one while Alfonso is open.
            (fixture_bytes!("ck-app-place-v1/placed.json"), None),
        ] {
            assert_eq!(
                after(Some(bytes)),
                next,
                "{}",
                String::from_utf8_lossy(bytes)
            );
        }
    }

    #[test]
    fn no_answer_or_one_that_cannot_be_read_opens_nothing() {
        for line in [
            None,
            Some(""),
            Some("started"),
            Some(r#"{"state":"started"}"#),
            Some(r#"{"schema":"ck.app.place/v2","state":"started"}"#),
            Some(r#"{"schema":"ck.app.place/v1","state":"starting"}"#),
            Some(r#"{"schema":"ck.app.place/v1","state":"started","reason":"busy"}"#),
        ] {
            assert_eq!(after(line.map(str::as_bytes)), None, "{line:?}");
        }
    }

    #[test]
    fn the_notice_names_each_thing_and_never_offers_to_cut_work_off() {
        use Unfinished::{Form, Recording, Setup, SetupRuns, Update};

        let form = notice(&[Recording, Form]);
        assert_eq!(
            form.line,
            "Alfonso opens again when you\u{2019}re done here."
        );
        assert_eq!(form.unfinished, [Recording.words(), Form.words()]);
        assert!(form.button);

        let update = notice(&[Update]);
        assert_eq!(update.line, "Alfonso opens again when the update is done.");
        assert!(!update.button);
        let setup = notice(&[SetupRuns]);
        assert_eq!(setup.line, "Alfonso opens again when setup is done.");
        assert!(!setup.button);
        assert!(notice(&[Setup]).button, "it only waits for an answer");
        let both = notice(&[Form, Update]);
        assert_eq!(both.line, form.line);
        assert!(!both.button);

        let nothing = notice(&[]);
        assert_eq!(nothing.line, "Alfonso opens again in a moment.");
        assert!(nothing.unfinished.is_empty() && !nothing.button);
    }
}
