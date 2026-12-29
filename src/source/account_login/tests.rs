//! The run's program, played by a stand-in: this very test program, started
//! again to run only [`stand_in`], which prints one of the made-up outputs
//! and ends as `ck` would. That works alike on macOS, Windows and Linux.

use std::io::{BufRead as _, Read as _, Write as _};
use std::time::{Duration, Instant};

use alfonso_core::account_login::{Event, Line};
use alfonso_core::doctor::inputs::{AgentInput, stdin_line};

use super::*;

const NAME: &str = "source::account_login::tests::stand_in";
/// Starts the argument that tells the stand-in what to play.
const PLAY: &str = "stand-in:";

macro_rules! recorded {
    ($name:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/ck-account-login-made-up/",
            $name
        ))
    };
}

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
    let code = match play.as_str() {
        "done" => {
            say(recorded!("done.jsonl"));
            0
        }
        "refused" => {
            say(recorded!("refused-join_declined.jsonl"));
            1
        }
        "stopped" => {
            say(recorded!("stopped.jsonl"));
            1
        }
        "too-old" => UNKNOWN,
        "waits" => {
            say(recorded!("stopped.jsonl"));
            std::thread::sleep(Duration::from_secs(120));
            0
        }
        "takes-a-line" => {
            let mut lines = std::io::stdin().lock().lines();
            let first = lines.next().unwrap().unwrap();
            assert!(first.contains("stop") && lines.next().is_none());
            say(recorded!("done.jsonl"));
            0
        }
        "signed-in" => {
            let mut given = String::new();
            std::io::stdin().lock().read_to_string(&mut given).unwrap();
            assert_eq!(given, SIGNED_IN);
            let args = std::env::args_os();
            let env = std::env::vars_os().flat_map(|(name, value)| [name, value]);
            for seen in args.chain(env) {
                let seen = seen.to_string_lossy();
                assert!(!seen.contains("example-jwt") && !seen.contains("example-context"));
            }
            say(r#"{"event":"done","account":"acct-example-0001"}"#);
            say("");
            0
        }
        other => panic!("nothing to play for {other}"),
    };
    std::process::exit(code);
}

const UNKNOWN: i32 = said::UNKNOWN_ARGUMENTS;
/// All a program that takes the app's own sign-in finds on its input.
const SIGNED_IN: &str = concat!(
    r#"{"account":"acct-example-0001","account_jwt":"example-jwt","#,
    r#""signin_context":"example-context"}"#,
    "\n"
);

/// Plays `play` as run 7 and gives its readable lines and exit code. With
/// `end_after`, the run is ended once that many lines came.
fn played(
    play: &str,
    first_line: Option<StdinLine>,
    end_after: Option<usize>,
) -> (Vec<Event>, Option<i32>) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let program = std::env::current_exe().unwrap();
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
    let mut child = Some(start(
        runtime.handle(),
        Out(send, Arc::new(move || wake.notify_one())),
        7,
        program.to_str().unwrap().into(),
        args,
        first_line.map(|line| Arc::new(Mutex::new(Some(line)))),
    ));
    let mut events = Vec::new();
    runtime.block_on(async {
        let whole = async {
            loop {
                while let Ok(next) = arrived.try_recv() {
                    match next {
                        Arrived::Line(7, Line::Event(event)) => events.push(event),
                        Arrived::Line(7, _) => {}
                        Arrived::Ended(7, exit) => return exit,
                        _ => panic!("something of another run arrived"),
                    }
                    if end_after == Some(events.len()) {
                        child = None;
                    }
                }
                woken.notified().await;
            }
        };
        let exit = tokio::time::timeout(Duration::from_secs(60), whole)
            .await
            .expect("the stand-in ended in time");
        (std::mem::take(&mut events), exit)
    })
}

fn names(events: &[Event]) -> Vec<&'static str> {
    events.iter().map(Event::name).collect()
}

#[test]
fn a_program_is_followed_to_its_end_and_its_exit_code() {
    let (events, exit) = played("done", None, None);
    assert_eq!(names(&events), ["link", "waiting", "done"]);
    assert_eq!(exit, Some(0));
    let (events, exit) = played("refused", None, None);
    assert_eq!(names(&events), ["link", "waiting", "refused"]);
    assert_eq!(exit, Some(1));
    let (events, exit) = played("stopped", None, None);
    assert_eq!(names(&events), ["link", "waiting"]);
    assert_eq!(exit, Some(1));
    assert_eq!(played("too-old", None, None), (Vec::new(), Some(UNKNOWN)));
}

#[test]
fn a_run_that_is_let_go_ends_its_program_at_once() {
    let started = Instant::now();
    let (events, exit) = played("waits", None, Some(2));
    assert_eq!(names(&events), ["link", "waiting"]);
    assert_ne!(exit, Some(0), "the program was ended, it didn't finish");
    assert!(
        started.elapsed() < Duration::from_secs(60),
        "the program went on waiting"
    );
}

#[test]
fn a_first_line_reaches_the_program_whose_input_then_ends() {
    let line = stdin_line(&AgentInput::Stop).unwrap();
    let (events, exit) = played("takes-a-line", Some(line), None);
    assert_eq!(names(&events), ["link", "waiting", "done"]);
    assert_eq!(exit, Some(0));
}

#[test]
fn the_apps_sign_in_reaches_the_program_by_its_input_only() {
    let mut played_back = None;
    let lines = alfonso_core::log::capture(|| {
        let line = said::signed_in_line("acct-example-0001", "example-jwt", "example-context");
        played_back = Some(played("signed-in", Some(line.unwrap()), None));
    });
    let (events, exit) = played_back.unwrap();
    assert_eq!((names(&events), exit), (vec!["done"], Some(0)));
    let log = lines.join("\n");
    assert!(!log.contains("example"), "{log}");
}

#[test]
fn a_program_that_is_not_there_ends_the_run_and_nothing_of_a_run_is_logged() {
    let lines = alfonso_core::log::capture(|| {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (send, arrived) = channel();
        let held = Mutex::new(Held::default());
        let exit = runtime.block_on(follow(
            &held,
            &Out(send, Arc::new(|| {})),
            1,
            "/nowhere/ck",
            said::login_args(Method::GitHub, "acct-example-0001"),
            None,
        ));
        assert_eq!(exit, None);
        assert!(arrived.try_recv().is_err());
    });
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(!lines[0].contains("acct-example"), "{lines:?}");
}
