//! Opening the installed Alfonso from Alfonso Setup, the program downloaded
//! first. There are two ways ([`Way`]). At the end of a first install it runs
//! `ck app open` once per press of Open Alfonso, and `ck` checks the
//! installed files before it opens them (`ck.app.open_after_setup/v1`). On a
//! computer that had CortexKit already it opens the Alfonso installed there.
//! Every refusal changes nothing, and an Alfonso that is already open counts
//! as opened, so either can run again after any answer, also after none. The
//! caller owns the process.

use std::time::Duration;

use serde::Deserialize;

use super::program::{self, NOT_COMPLETE};
use crate::doctor::inputs::System;

pub const SCHEMA: &str = "ck.app.open_after_setup/v1";
/// The one app a first install places.
pub const APP: &str = "alfonso-desktop";
/// `ck` ends within this time by itself. Past it no answer is coming.
pub const LIMIT: Duration = Duration::from_secs(90);
/// Shown when `ck` gave no answer this app can read. The app may have
/// opened all the same.
pub const NO_ANSWER: &str = "Alfonso may not have opened. Look for its window, or try again.";

/// The app a first install placed, as the last line of its stream names it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct InstalledApp {
    app: String,
    /// Names the signed release list this install used.
    index_pair_sha256: String,
}

impl InstalledApp {
    /// Reads the member of the stream's last line. One that names another
    /// app or no digest is as good as none: setup did finish, and only the
    /// offer to open the app falls away.
    pub(super) fn read(value: serde_json::Value) -> Option<Self> {
        let read: Self = serde_json::from_value(value).ok()?;
        let digest = &read.index_pair_sha256;
        let hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
        (read.app == APP && digest.len() == 64 && digest.bytes().all(hex)).then_some(read)
    }

    /// The arguments for the downloaded `ck`, which hands over to the
    /// installed one after checking that it is the listed one.
    pub fn args(&self) -> Vec<String> {
        [
            "app",
            "open",
            APP,
            "--after-setup",
            &self.index_pair_sha256,
            "--json",
            "--bootstrap-desktop",
        ]
        .map(String::from)
        .to_vec()
    }
}

/// How Alfonso Setup opens the installed Alfonso.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Way {
    /// Right after a first install, which placed this app.
    AfterSetup(InstalledApp),
    /// On a computer that had CortexKit already.
    Installed,
}

/// What opening starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Start {
    /// The `ck` that Alfonso Setup fetched, with these arguments.
    FetchedCk(Vec<String>),
    /// The `ck` CortexKit's setup installed, with these arguments.
    InstalledCk(Vec<String>),
    /// The app bundle at this path, opened by macOS as the Finder does.
    Bundle(String),
}

impl Way {
    /// What to start on `system`. The bundle's path is one of the places the
    /// setup uses ([`program::app_places`]) and never from anything a program
    /// said: the first that `is_there`, or the usual one, whose opening then
    /// fails and says so.
    pub fn start(
        &self,
        system: System,
        data_home: Option<&str>,
        home: Option<&str>,
        is_there: impl Fn(&str) -> bool,
    ) -> Option<Start> {
        Some(match (self, system) {
            (Self::AfterSetup(app), _) => Start::FetchedCk(app.args()),
            (Self::Installed, System::MacOs) => {
                let places = program::app_places(system, data_home, home);
                let there = places.iter().find(|place| is_there(place));
                Start::Bundle(there.or(places.first())?.clone())
            }
            (Self::Installed, System::Windows | System::Linux) => {
                Start::InstalledCk(["app", "open", APP].map(String::from).to_vec())
            }
        })
    }
}

/// What one try to open Alfonso came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The installed Alfonso is open. This program can close.
    Opened,
    NotOpened(Refusal),
}

/// Why Alfonso wasn't opened, and what the person can do about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub sentence: String,
    pub next: Next,
    /// `ck`'s own sentence where the page shows another, for the log.
    pub said: Option<String>,
}

/// The main button beside a refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// The same press may get another answer.
    TryAgain,
    /// Alfonso itself has to be installed again
    /// ([`super::inputs::Entry::Alfonso`]).
    SetUpAgain,
    /// CortexKit has to be set up again, by the ordinary first install.
    SetUpCortexKit,
    /// Nothing here helps: the sentence says what does.
    Close,
}

impl Answer {
    fn not_opened(sentence: impl Into<String>, next: Next) -> Self {
        Self::NotOpened(Refusal {
            sentence: sentence.into(),
            next,
            said: None,
        })
    }

    /// The installed `ck` isn't there or can't be started.
    pub fn not_complete() -> Self {
        Self::not_opened(NOT_COMPLETE, Next::SetUpCortexKit)
    }

    /// How opening the app on a computer that had CortexKit already ended.
    /// Neither way of opening it says why it didn't.
    pub fn installed(system: System, opened: bool) -> Self {
        if opened {
            return Self::Opened;
        }
        let place = match system {
            System::MacOs => "the Applications folder",
            System::Windows => "the Start menu",
            System::Linux => "your applications menu",
        };
        Self::not_opened(
            format!("Alfonso didn’t open. Try again, or open it from {place}."),
            Next::TryAgain,
        )
    }
}

/// The page's own sentence for a refusal `ck` names, and what comes next.
/// `ck`'s sentences name files and terminal commands, which a person who
/// just downloaded an app can do nothing with. None keeps `ck`'s sentence.
fn worded(reason: &str) -> (Option<&'static str>, Next) {
    match reason {
        "files_differ" => (
            Some("Some of Alfonso’s files aren’t the way setup installed them."),
            Next::SetUpAgain,
        ),
        "download_changed" | "download_missing" => (
            Some(
                "Setup can’t check Alfonso any more, because its download is gone or was changed.",
            ),
            Next::SetUpAgain,
        ),
        "signature_rejected" => (
            Some("Alfonso’s signature wasn’t accepted, so it wasn’t opened."),
            Next::SetUpAgain,
        ),
        "other_copy_running" => (
            Some("Another Alfonso is open. Quit it, then try again."),
            Next::TryAgain,
        ),
        "busy" => (
            Some("CortexKit is being installed or updated right now. Try again when that’s done."),
            Next::TryAgain,
        ),
        "open_failed" | "timed_out" => (None, Next::TryAgain),
        // `already_opened` and `not_this_install` say themselves where to
        // open Alfonso from. A reason this app doesn't know may be one no
        // second try helps.
        _ => (None, Next::Close),
    }
}

#[derive(Deserialize)]
struct Reply {
    schema: String,
    opened: bool,
    // Both come only with `opened: false`.
    reason: Option<String>,
    sentence: Option<String>,
}

/// Reads what `ck` wrote after a first install and how it exited.
/// `exit_code` is none when it didn't end by itself. An answer that
/// contradicts its exit code or can't be read never counts as opened.
pub fn read(stdout: &[u8], exit_code: Option<i32>) -> Answer {
    let reply = serde_json::from_slice::<Reply>(stdout)
        .ok()
        .filter(|reply| reply.schema == SCHEMA);
    match (reply, exit_code) {
        (Some(Reply { opened: true, .. }), Some(0)) => Answer::Opened,
        (
            Some(Reply {
                opened: false,
                reason: Some(reason),
                sentence: Some(sentence),
                ..
            }),
            Some(1),
        ) if !sentence.trim().is_empty() => {
            let (words, next) = worded(&reason);
            Answer::NotOpened(match words {
                Some(words) => Refusal {
                    sentence: words.into(),
                    next,
                    said: Some(sentence),
                },
                None => Refusal {
                    sentence,
                    next,
                    said: None,
                },
            })
        }
        _ => Answer::not_opened(NO_ANSWER, Next::TryAgain),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::{Event, decode_line, state::SetupState};

    const PLACED: &str = fixture!("ck-setup-stream-v1/first-install-app.jsonl");

    fn run(stream: &str) -> SetupState {
        let mut state = SetupState::default();
        for line in stream.lines() {
            state.apply(decode_line(line.as_bytes()));
        }
        state
    }

    #[test]
    fn a_first_install_offers_the_app_it_placed_and_no_other_run_does() {
        let placed = run(PLACED);
        let app = placed.installed_app().expect("the install placed the app");
        assert_eq!(
            app.args(),
            [
                "app",
                "open",
                "alfonso-desktop",
                "--after-setup",
                "e34eeb499ec2add1afa365ea4878532e018aab79fc4c5b238ed3998c47b82826",
                "--json",
                "--bootstrap-desktop"
            ]
        );
        let plain = run(fixture!("ck-setup-stream-v1/full-install.jsonl"));
        assert!(plain.outcome().is_some() && plain.installed_app().is_none());
        // The offer needs the whole stream: without its last line, or from a
        // run that failed, there is no app to open.
        let (rest, _) = PLACED.trim_end().rsplit_once('\n').unwrap();
        assert!(run(rest).installed_app().is_none());
        let failed = PLACED.replace(r#""exit_code":0"#, r#""exit_code":1"#);
        assert_ne!(failed, PLACED);
        assert!(run(&failed).installed_app().is_none());
    }

    #[test]
    fn continued_first_installs_and_the_newer_one_offer_the_app_in_place() {
        for stream in [
            fixture!("ck-setup-stream-v1/first-install-app-alfonso.jsonl"),
            fixture!("ck-setup-stream-v1/continued-first-install.jsonl"),
            fixture!("ck-setup-stream-v1/continued-app-in-place.jsonl"),
        ] {
            let state = run(stream);
            assert_eq!(
                state.outcome(),
                Some(crate::setup::state::Outcome::Finished)
            );
            let app = state.installed_app().expect("the end names the app");
            let args = app.args();
            assert_eq!(
                &args[..4],
                ["app", "open", "alfonso-desktop", "--after-setup"]
            );
        }
        let failed = run(fixture!("ck-setup-stream-v1/continued-failed-part.jsonl"));
        assert_eq!(failed.outcome(), Some(crate::setup::state::Outcome::Failed));
        assert!(failed.installed_app().is_none());
    }

    #[test]
    fn an_unusable_app_leaves_setup_finished_without_the_offer() {
        for (from, to) in [
            (r#""app":"alfonso-desktop""#, r#""app":"alfonso-other""#),
            ("e34eeb499ec2", "E34EEB499EC2"),
            ("e34eeb499ec2", "--json 9ec2"),
            ("e34eeb499ec2", "e34e"),
            (r#""index_pair_sha256""#, r#""index_sha256""#),
        ] {
            let stream = PLACED.replace(from, to);
            assert_ne!(stream, PLACED);
            let state = run(&stream);
            assert_eq!(state.outcome(), run(PLACED).outcome(), "{to}");
            assert!(state.installed_app().is_none(), "{to}");
        }
    }

    #[test]
    fn each_refusal_reads_in_the_pages_own_words_and_names_what_helps() {
        let gone =
            "Setup can’t check Alfonso any more, because its download is gone or was changed.";
        // None where the page keeps `ck`'s sentence.
        let samples = [
            (
                fixture!("ck-app-open-after-setup-v1/files_differ.json"),
                Some("Some of Alfonso’s files aren’t the way setup installed them."),
                Next::SetUpAgain,
            ),
            (
                fixture!("ck-app-open-after-setup-v1/download_changed.json"),
                Some(gone),
                Next::SetUpAgain,
            ),
            (
                fixture!("ck-app-open-after-setup-v1/download_missing-linux.json"),
                Some(gone),
                Next::SetUpAgain,
            ),
            (
                fixture!("ck-app-open-after-setup-v1/download_missing-macos.json"),
                Some(gone),
                Next::SetUpAgain,
            ),
            (
                fixture!("ck-app-open-after-setup-v1/download_missing-windows.json"),
                Some(gone),
                Next::SetUpAgain,
            ),
            (
                fixture!("ck-app-open-after-setup-v1/signature_rejected.json"),
                Some("Alfonso’s signature wasn’t accepted, so it wasn’t opened."),
                Next::SetUpAgain,
            ),
            (
                fixture!("ck-app-open-after-setup-v1/other_copy_running.json"),
                Some("Another Alfonso is open. Quit it, then try again."),
                Next::TryAgain,
            ),
            (
                fixture!("ck-app-open-after-setup-v1/busy.json"),
                Some(
                    "CortexKit is being installed or updated right now. Try again when that’s \
                     done.",
                ),
                Next::TryAgain,
            ),
            (
                fixture!("ck-app-open-after-setup-v1/open_failed.json"),
                None,
                Next::TryAgain,
            ),
            (
                fixture!("ck-app-open-after-setup-v1/timed_out.json"),
                None,
                Next::TryAgain,
            ),
            (
                fixture!("ck-app-open-after-setup-v1/already_opened-linux.json"),
                None,
                Next::Close,
            ),
            (
                fixture!("ck-app-open-after-setup-v1/already_opened-macos.json"),
                None,
                Next::Close,
            ),
            (
                fixture!("ck-app-open-after-setup-v1/already_opened-windows.json"),
                None,
                Next::Close,
            ),
            (
                fixture!("ck-app-open-after-setup-v1/not_this_install-linux.json"),
                None,
                Next::Close,
            ),
            (
                fixture!("ck-app-open-after-setup-v1/not_this_install-macos.json"),
                None,
                Next::Close,
            ),
            (
                fixture!("ck-app-open-after-setup-v1/not_this_install-windows.json"),
                None,
                Next::Close,
            ),
        ];
        for (sample, words, next) in samples {
            let reply: serde_json::Value = serde_json::from_str(sample).unwrap();
            let said = reply["sentence"].as_str().unwrap().to_owned();
            let Answer::NotOpened(refusal) = read(sample.as_bytes(), Some(1)) else {
                panic!("{sample} read as opened");
            };
            assert_eq!(refusal.next, next, "{sample}");
            assert_eq!(refusal.sentence, words.unwrap_or(&said), "{sample}");
            // The sentence the page doesn't show is kept for the log.
            assert_eq!(refusal.said, words.map(|_| said), "{sample}");
        }
        let new = fixture!("ck-app-open-after-setup-v1/busy.json").replace(r#""busy""#, r#""new""#);
        let Answer::NotOpened(new) = read(new.as_bytes(), Some(1)) else {
            panic!("a reason the app doesn't know read as opened");
        };
        assert!(
            new.sentence
                .starts_with("CortexKit is being installed or updated right now. Wait")
        );
        assert_eq!(new.next, Next::Close);
    }

    #[test]
    fn an_installed_alfonso_is_opened_by_the_installed_ck_or_by_macos() {
        let start = |way: &Way, system| {
            way.start(system, Some("/data"), Some("/Users/sam"), |_| true)
                .expect("the app is in its place")
        };
        for system in [System::Windows, System::Linux] {
            assert_eq!(
                start(&Way::Installed, system),
                Start::InstalledCk(["app", "open", "alfonso-desktop"].map(String::from).into())
            );
        }
        assert_eq!(
            start(&Way::Installed, System::MacOs),
            Start::Bundle("/Applications/Alfonso.app".into())
        );
        // An account without the right to write there has it in its own folder.
        let own = "/Users/sam/Applications/Alfonso.app";
        let in_home = |home| Way::Installed.start(System::MacOs, None, home, |path| path == own);
        assert_eq!(in_home(Some("/Users/sam")), Some(Start::Bundle(own.into())));
        assert_eq!(
            in_home(None),
            Some(Start::Bundle("/Applications/Alfonso.app".into()))
        );
        let app = run(PLACED).installed_app().unwrap().clone();
        for system in [System::MacOs, System::Windows, System::Linux] {
            assert_eq!(
                start(&Way::AfterSetup(app.clone()), system),
                Start::FetchedCk(app.args())
            );
        }
    }

    #[test]
    fn an_installed_alfonso_that_didnt_open_says_where_it_is_on_each_system() {
        for (system, place) in [
            (System::MacOs, "the Applications folder"),
            (System::Windows, "the Start menu"),
            (System::Linux, "your applications menu"),
        ] {
            assert_eq!(Answer::installed(system, true), Answer::Opened);
            assert_eq!(
                Answer::installed(system, false),
                Answer::not_opened(
                    format!("Alfonso didn’t open. Try again, or open it from {place}."),
                    Next::TryAgain
                )
            );
        }
        assert_eq!(
            Answer::not_complete(),
            Answer::not_opened(
                "CortexKit isn’t complete on this computer. Set it up again.",
                Next::SetUpCortexKit
            )
        );
    }

    #[test]
    fn only_a_matching_answer_and_exit_code_count_as_opened() {
        let opened = fixture!("ck-app-open-after-setup-v1/opened.json");
        assert_eq!(read(opened.as_bytes(), Some(0)), Answer::Opened);
        let busy = fixture!("ck-app-open-after-setup-v1/busy.json");
        let other = opened.replace("/v1", "/v2");
        for (stdout, exit) in [
            (opened, Some(1)),
            (opened, None),
            (busy, Some(0)),
            (other.as_str(), Some(0)),
            ("", Some(0)),
            (r#"{"schema":"ck.app.open_after_setup/v1"}"#, Some(0)),
        ] {
            assert_eq!(
                read(stdout.as_bytes(), exit),
                Answer::not_opened(NO_ANSWER, Next::TryAgain),
                "{stdout} {exit:?}"
            );
        }
    }

    #[test]
    fn the_last_line_still_reads_as_the_end() {
        let last = PLACED.trim_end().lines().last().unwrap();
        assert!(matches!(
            decode_line(last.as_bytes()).unwrap().event,
            Event::End {
                exit_code: 0,
                installed_app: Some(_),
                ..
            }
        ));
    }
}
