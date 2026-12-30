//! Pictures of the card that puts this computer into the app's account, at
//! the page's full width and narrow. Each holds only display facts, and the
//! lines `ck` would have printed are the made-up ones in `fixtures/`.

use alfonso_core::account_login::{JoinRequest, JoinState, Retry, Standing, line, status};
use alfonso_core::panes::computers::add_here::Run;
use alfonso_core::panes::computers::desktop::{Joining, Way};
use alfonso_core::wire::computers::DeviceEvent;

use crate::source::account_login::Driver;
use crate::state::App;
use crate::views::{Axis, Child, Extent, Node};

/// The account the app is in, in every picture.
pub(super) const ACCOUNT: &str = "acct-example-0001";

macro_rules! recorded {
    ($name:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/ck-account-login-made-up/",
            $name
        ))
    };
}

macro_rules! joining_status {
    ($name:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/status-joining-refused-v1/",
            $name
        ))
    };
}

/// Each state twice, wide and narrow.
macro_rules! scenes {
    ($($name:literal => $scene:expr),+ $(,)?) => {
        pub(crate) const SCENES: &[crate::Scene] = &[$(
            ($name, |s| show(s, $scene, false)),
            (concat!($name, "-narrow"), |s| show(s, $scene, true)),
        )+];
    };
}

scenes! {
    "add-here-offer" => Scene::Offer,
    "add-here-ways" => Scene::Ways,
    "add-here-email-ways" => Scene::EmailWays,
    "add-here-email-browser" => Scene::EmailBrowser,
    "add-here-folded" => Scene::Folded,
    "add-here-asking" => Scene::Run("", None),
    "add-here-browser" => Scene::Lines(recorded!("done.jsonl"), 2),
    "add-here-by-hand" => Scene::ByHand,
    "add-here-resumed" => Scene::Lines(recorded!("done-resumed.jsonl"), 3),
    "add-here-approval" => Scene::Lines(recorded!("done-after-approval.jsonl"), 4),
    "add-here-done" => Scene::Run(recorded!("done.jsonl"), Some(0)),
    "add-here-other-sign-in" => Scene::Run(recorded!("refused-account_mismatch.jsonl"), Some(1)),
    "add-here-timed-out" => Scene::Run(recorded!("refused-sign_in_timeout.jsonl"), Some(1)),
    "add-here-declined" => Scene::Run(recorded!("refused-join_declined.jsonl"), Some(1)),
    "add-here-busy" => Scene::Run(recorded!("refused-enrollment_busy.jsonl"), Some(1)),
    "add-here-other-way" => Scene::Run(recorded!("refused-unsupported_method.jsonl"), Some(1)),
    "add-here-refused" => Scene::Run(recorded!("refused-vault_error.jsonl"), Some(1)),
    "add-here-old-ck" => Scene::Run("", Some(2)),
    "add-here-stopped" => Scene::Run(recorded!("stopped.jsonl"), Some(1)),
    "add-here-emailed-code" => Scene::EmailedCode,
    "add-here-sign-in" => Scene::SignIn,
    "add-here-with-sign-in" => Scene::WithSignIn(Joining::AddingComputer, ""),
    "add-here-with-sign-in-silent" => Scene::WithSignIn(Joining::Sending, ""),
    "add-here-not-the-first" => Scene::WithSignIn(IN, recorded!("stopped.jsonl")),
    "add-here-emailed-code-refused" => Scene::EmailedCodeRefused,
    "add-here-retrying" => Scene::Retrying,
    "add-here-other-account" => Scene::OtherAccount,
    "add-here-deleted" => Scene::Deleted,
    "add-here-long" => Scene::Long,
    "add-here-waiting" => Scene::Saved(JoinState::Waiting, true, false),
    "add-here-waiting-app-out" => Scene::AskedOutside,
    "add-here-waiting-held" => Scene::Saved(JoinState::Waiting, false, false),
    "add-here-approved" => Scene::Saved(JoinState::Approved, false, false),
    "add-here-approved-refused-light" => Scene::RecordedStatus(joining_status!("approved-refused.json")),
    "add-here-approved-light" => Scene::RecordedStatus(joining_status!("approved.json")),
    "add-here-unknown" => Scene::Saved(JoinState::Unknown, false, false),
    "add-here-cancelled" => Scene::Saved(JoinState::Cancelled, false, false),
    "add-here-waiting-warm" => Scene::Saved(JoinState::Waiting, true, true),
}

/// The app in its account, whose computers aren't listed yet.
const IN: Joining = Joining::Joined { computers: None };

#[derive(Clone)]
enum Scene {
    Offer,
    Ways,
    EmailWays,
    EmailBrowser,
    Folded,
    /// A run that printed this and ended with this code, if it ended.
    Run(&'static str, Option<i32>),
    /// A run that has printed this many lines so far.
    Lines(&'static str, usize),
    ByHand,
    EmailedCode,
    /// The ways to sign in, while this computer is in no account.
    SignIn,
    /// A run that got the app's own sign-in and has printed this, and how far
    /// the app is.
    WithSignIn(Joining, &'static str),
    /// The same with an emailed code, refused.
    EmailedCodeRefused,
    Retrying,
    OtherAccount,
    Deleted,
    /// This computer asked in a terminal, and the app is in no account.
    AskedOutside,
    /// Long words wherever a name or the program's own sentence goes.
    Long,
    /// State of a saved request, whether it has a deadline, and whether the
    /// window uses the Warm theme.
    Saved(JoinState, bool, bool),
    RecordedStatus(&'static str),
}

fn played(output: &str, lines: usize) -> Run {
    heard(Run::new(ACCOUNT, Way::GitHub), output, lines)
}

fn heard(mut run: Run, output: &str, lines: usize) -> Run {
    for text in output.lines().take(lines) {
        run.hear(line(text.as_bytes()), 0);
    }
    run
}

fn show(s: &mut App, scene: Scene, narrow: bool) {
    crate::live_computers_scene(s);
    super::scenes::joined(s);
    if matches!(
        scene,
        Scene::EmailWays | Scene::EmailBrowser | Scene::RecordedStatus(_)
    ) {
        s.pick_theme(alfonso_core::appearance::Theme::Light);
    }
    if let Some(mut inventory) = s.data.computers.inventory.clone() {
        inventory.name = Some(if matches!(scene, Scene::Long) {
            "Communications and accessibility workstation ".repeat(4)
        } else {
            "mac-garden".into()
        });
        s.data
            .computers
            .apply_devices(DeviceEvent::Snapshot(inventory));
    }
    // Connected Devices has no list of the account's computers before this
    // one is in it, as the page says in these states.
    if !matches!(scene, Scene::OtherAccount | Scene::Deleted)
        && let Some(Ok(list)) = &mut s.data.computers.read
    {
        list.registry = "waiting".into();
        list.devices.clear();
    }
    let run = match &scene {
        Scene::Run(output, exit) => {
            let mut run = played(output, usize::MAX);
            if exit.is_some() {
                run.ended(*exit);
            }
            Some(run)
        }
        Scene::Lines(output, lines) => Some(played(output, *lines)),
        Scene::EmailBrowser => Some(heard(
            Run::new(ACCOUNT, Way::Email),
            recorded!("stopped.jsonl"),
            2,
        )),
        Scene::WithSignIn(_, output) => {
            let run = Run::with_sign_in(ACCOUNT, Way::GitHub, false);
            Some(heard(run, output, usize::MAX))
        }
        Scene::EmailedCodeRefused => {
            let run = Run::with_sign_in(ACCOUNT, Way::Email, false);
            let unavailable = r#"{"event":"refused","code":"connected_devices_unavailable","message":"Connected Devices is not available right now (fed_target_unavailable): It may still be starting. Try again in a minute."}"#;
            Some(heard(run, unavailable, 1))
        }
        Scene::Retrying => {
            let mut run = Run::with_sign_in(ACCOUNT, Way::Email, false);
            run.wait_to_retry(Retry::Devices);
            Some(run)
        }
        Scene::ByHand => {
            let mut run = played(recorded!("done.jsonl"), 2);
            run.opens_by_hand();
            Some(run)
        }
        Scene::Long => {
            let message = "The account service refused this computer. ".repeat(6);
            let refused = serde_json::json!({
                "event": "refused", "code": "join_refused", "message": message.trim(),
            });
            Some(played(&refused.to_string(), 1))
        }
        _ => None,
    };
    let here = match scene {
        Scene::OtherAccount => Standing::In("acct-example-0002".into()),
        Scene::Deleted => Standing::AccountDeleted,
        Scene::AskedOutside => {
            let days = 2 * 24 * 60 * 60 * 1000;
            Standing::Joining(JoinRequest {
                state: JoinState::Waiting,
                account_id: ACCOUNT.into(),
                by_itself_at_ms: Some(s.model.now + days),
                reason: None,
            })
        }
        Scene::Saved(state, timed, warm) => {
            let at = |s| {
                chrono::DateTime::parse_from_rfc3339(s)
                    .unwrap()
                    .timestamp_millis()
            };
            s.model.now = at("2026-12-24T12:00:00Z");
            if warm {
                s.pick_theme(alfonso_core::appearance::Theme::Warm);
            }
            Standing::Joining(JoinRequest {
                state,
                account_id: ACCOUNT.into(),
                by_itself_at_ms: timed.then(|| at("2026-12-27T10:17:00Z")),
                reason: None,
            })
        }
        Scene::RecordedStatus(stdout) => {
            status(Some(0), stdout.as_bytes()).expect("recorded status")
        }
        _ => Standing::NotIn,
    };
    let window = s.windows.first_id();
    let mut driver = Driver::pictured(Some(here), run.map(|run| (window, run)));
    driver.choosing = matches!(scene, Scene::Ways | Scene::EmailWays);
    driver.picture_email(matches!(scene, Scene::EmailWays | Scene::EmailBrowser));
    driver.folded = matches!(scene, Scene::Folded);
    s.panes.computers.add_here = driver;
    if matches!(scene, Scene::EmailedCode | Scene::EmailedCodeRefused) {
        s.panes.computers.account.picture_signed_in_by(Way::Email);
    }
    let joining = match scene {
        Scene::Deleted | Scene::AskedOutside | Scene::RecordedStatus(_) => {
            Some(Joining::NotJoined { ended: None })
        }
        Scene::SignIn => Some(Joining::Choosing),
        Scene::WithSignIn(joining, _) => Some(joining),
        _ => None,
    };
    if let (Some(joining), Some(preview)) = (joining, &mut s.panes.computers.desktop.preview) {
        preview.joining = joining;
    }
    if narrow {
        let root = s.windows.scene().view.root.clone();
        s.set_shown_root(Node::Split {
            axis: Axis::Row,
            children: vec![Child {
                node: root,
                size: Extent::Px(520. + 2. * crate::shell::PANE_INSET),
            }],
        });
    }
}
