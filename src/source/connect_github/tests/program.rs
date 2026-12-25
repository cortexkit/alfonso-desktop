//! The run's program, played by a stand-in: this very test program, started
//! again to run only [`stand_in`], which prints a recorded run and ends as
//! `ck` would. That works alike on macOS, Windows and Linux.

use std::io::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::super::program::start;
use super::*;

const NAME: &str = "source::connect_github::tests::program::stand_in";
/// Starts the argument that tells the stand-in what to play.
const PLAY: &str = "stand-in:";

/// Not a test: what the program started by the tests below runs.
#[test]
#[ignore = "started by the tests of a run, as the program"]
fn stand_in() {
    let Some(play) = std::env::args().find_map(|arg| arg.strip_prefix(PLAY).map(str::to_owned))
    else {
        return;
    };
    let say = |words: &str| {
        // The test program has begun a line of its own by now.
        let mut out = std::io::stdout();
        write!(out, "\n{words}").unwrap();
        out.flush().unwrap();
    };
    match play.as_str() {
        "connects" => say(recorded!("new-connection.jsonl")),
        "garbage" => say("error: unexpected argument '--json' found\n{\"event\":\n"),
        "waits" => {
            say(&first_lines(recorded!("new-connection.jsonl"), 2));
            std::thread::sleep(Duration::from_secs(120));
        }
        other => panic!("nothing to play for {other}"),
    }
    std::process::exit(0);
}

/// Follows `program` playing `play` as run 7. Gives the events it printed
/// and whether it ran. With `end_after`, the run is let go once that many
/// events came.
fn played(program: &str, play: &str, end_after: Option<usize>) -> (Vec<&'static str>, bool) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let args = [
        "--ignored",
        "--exact",
        "--nocapture",
        NAME,
        &format!("{PLAY}{play}"),
    ]
    .map(str::to_owned)
    .into();
    let (send, arrived) = channel();
    let woken = Arc::new(tokio::sync::Notify::new());
    let wake = woken.clone();
    let out = Out(send, Arc::new(move || wake.notify_one()));
    let mut child = Some(start(runtime.handle(), out, 7, program.into(), args));
    let mut events = Vec::new();
    let started = runtime.block_on(async {
        let whole = async {
            loop {
                while let Ok(next) = arrived.try_recv() {
                    match next {
                        Arrived::Line(7, Line::Event(event)) => events.push(event.name()),
                        Arrived::Line(7, _) => {}
                        Arrived::Ended { number: 7, started } => return started,
                        _ => panic!("something of another run arrived"),
                    }
                    if end_after == Some(events.len()) {
                        child = None;
                    }
                }
                woken.notified().await;
            }
        };
        tokio::time::timeout(Duration::from_secs(60), whole)
            .await
            .expect("the stand-in ended in time")
    });
    (events, started)
}

fn this_program() -> String {
    std::env::current_exe().unwrap().to_str().unwrap().into()
}

#[test]
fn connect_github_a_program_is_followed_to_its_end() {
    assert_eq!(
        played(&this_program(), "connects", None),
        (vec!["link", "waiting", "saving", "done"], true)
    );
    assert_eq!(played(&this_program(), "garbage", None), (vec![], true));
}

#[test]
fn connect_github_a_run_that_is_let_go_ends_its_program_at_once() {
    let began = Instant::now();
    assert_eq!(
        played(&this_program(), "waits", Some(2)),
        (vec!["link", "waiting"], true)
    );
    assert!(
        began.elapsed() < Duration::from_secs(60),
        "the program went on waiting"
    );
}

#[test]
fn connect_github_a_program_that_is_not_there_never_ran() {
    let lines = alfonso_core::log::capture(|| {
        assert_eq!(played("/nowhere/ck", "connects", None), (vec![], false));
    });
    assert!(
        lines.iter().any(|line| line.contains("could not start")),
        "{lines:?}"
    );
}
