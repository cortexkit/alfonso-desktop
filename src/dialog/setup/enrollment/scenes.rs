//! Made-up account lines for pictures of the new computer's Setup frame.

use alfonso_core::add_computer::{Action, Flow, Next, Program};
use alfonso_core::appearance::Theme;
use alfonso_core::setup::inputs::Entry;

use crate::source::setup::{Recording, enrollment::Session};
use crate::state::App;

pub(super) const CODE: &[u8] = br#"{"event":"add","digits":"314159265358","qr":"https://example.test/not-an-enrollment/PREVIEWONLY","expires_at_ms":1798740600000,"sensitive":true}"#;
pub(super) const TAKEN: &[u8] = br#"{"event":"taken"}"#;
const WAITING: &[u8] = r#"{"event":"waiting","for":"device","by":"Maya’s phone"}"#.as_bytes();
const CONFIRM: &[u8] = br#"{"event":"confirm"}"#;
pub(super) const ADDED: &[u8] = r#"{"event":"done","account":"made-up-account","account_name":"maya@example.test","by":"Maya’s phone","accepted":false,"works_with":[{"name":"Studio","connected":false},{"name":"Field laptop","connected":false}],"waits_until_ms":null}"#.as_bytes();
pub(super) const JOINED: &[u8] = r#"{"event":"done","schema":"ck.setup.join/v1","account":"made-up-account","account_name":"maya@example.test","works_with":[{"name":"Studio","connected":true},{"name":"Field laptop","connected":false}],"waits_until_ms":null,"hub":{"state":"shared","sentence":"This computer uses Studio’s message hub."}}"#.as_bytes();
const QUESTION: &[u8] = r#"{"event":"done","schema":"ck.setup.join/v1","account":"made-up-account","account_name":"maya@example.test","works_with":[{"name":"Studio","connected":true}],"waits_until_ms":null,"hub":{"state":"question","sentence":"Look at what changes here before this computer uses your other computers’ message hub.","choices":[{"name":"Studio","to":"made-up-studio"},{"name":"Field laptop","to":"made-up-laptop"}]}}"#.as_bytes();
const LEAVE: &[u8] = br#"{"event":"confirm","last_approver":true}"#;
const LEFT: &[u8] = br#"{"event":"done","left":"made-up-account"}"#;
const REFUSED: &[u8] = r#"{"event":"refused","code":"not_added","message":"This computer wasn’t added. You can try again."}"#.as_bytes();
const OTHER: &[u8] = br#"{"event":"refused","code":"in_other_account","message":"Take it out of that account first.","account":"made-up-other","account_name":"noah@example.test"}"#;
const RATE: &[u8] = br#"{"event":"refused","code":"too_many_codes","message":"The codes were used up without adding this computer. Try again in 40 minutes.","retry_after_s":2400}"#;
pub(super) const STREAM: &str = include_str!(
    "../../../../fixtures/setup-add-computer-v1-pretag/stream/add-computer-code.jsonl"
);
pub(super) const NOW: u64 = 1_798_740_000_000;

#[derive(Clone, Copy)]
pub(super) enum Sample {
    Preparing,
    Code,
    Taken,
    Waiting,
    Confirm,
    Review,
    MacReview,
    MacJoining,
    Namesakes,
    Joined,
    EarlierWork,
    WorkApart,
    Question,
    Undo,
    Undone,
    Refused,
    Other,
    Rate,
    NoResult,
    Long,
    BackAtProgress,
    Refusal(Program, &'static [u8]),
}

pub(super) fn show(s: &mut App, sample: Sample) {
    let owner = s.windows.first_id();
    let ended = matches!(
        sample,
        Sample::Joined
            | Sample::EarlierWork
            | Sample::WorkApart
            | Sample::MacReview
            | Sample::MacJoining
            | Sample::Question
            | Sample::Undo
            | Sample::Undone
            | Sample::Long
            | Sample::Refusal(Program::Join, _)
    );
    super::super::begin(
        s,
        owner,
        Entry::RunAgain,
        Some(Recording::Stream {
            stdout: STREAM,
            lines: if ended { usize::MAX } else { 14 },
            exit: ended.then_some(0),
        }),
    );
    super::super::show_full(s, owner);
    let Some(read) = s.data.setup.as_mut() else {
        return;
    };
    let mut flow = Flow::new();
    assert_eq!(flow.take_next(false), Some(Next::Start(Program::Add)));
    let number = read.run;
    let press = |flow: &mut Flow, action| {
        let operation = flow
            .operation(action, number)
            .expect("the sample has this control");
        assert!(flow.press(action, number, &operation));
    };
    match sample {
        Sample::Preparing => {}
        Sample::BackAtProgress => flow.close(),
        Sample::Code => {
            flow.line(CODE, NOW);
        }
        Sample::Taken => {
            flow.line(TAKEN, NOW);
        }
        Sample::Waiting => {
            flow.line(WAITING, NOW);
        }
        Sample::Confirm => {
            flow.line(CONFIRM, NOW);
        }
        Sample::Refused => {
            flow.line(REFUSED, NOW);
            flow.ended(Some(4));
        }
        Sample::Other => {
            flow.line(OTHER, NOW);
            flow.ended(Some(4));
        }
        Sample::Rate => {
            flow.line(RATE, NOW);
            flow.ended(Some(4));
        }
        Sample::NoResult => {
            flow.ended(Some(0));
        }
        Sample::Refusal(program, line) => {
            match program {
                Program::SignIn => {
                    press(&mut flow, Action::SignIn);
                    assert_eq!(flow.take_next(true), Some(Next::CloseInput));
                    flow.ended(None);
                    assert_eq!(flow.take_next(true), Some(Next::Start(program)));
                }
                Program::Leave | Program::Accept | Program::Join => {
                    flow.line(ADDED, NOW);
                    flow.ended(Some(0));
                    press(
                        &mut flow,
                        if program == Program::Leave {
                            Action::Undo
                        } else {
                            Action::Continue
                        },
                    );
                    if program == Program::Join {
                        assert_eq!(flow.take_next(true), Some(Next::Start(Program::Accept)));
                        flow.line(br#"{"event":"accepted"}"#, NOW);
                        flow.line(br#"{"event":"done","accepted":true,"account":"made-up-account","works_with":[]}"#, NOW);
                        flow.ended(Some(0));
                    }
                    assert_eq!(flow.take_next(true), Some(Next::Start(program)));
                }
                Program::Add => {}
            }
            flow.line(line, NOW);
            flow.ended(Some(4));
        }
        Sample::Review | Sample::MacReview | Sample::Namesakes | Sample::Long => {
            if matches!(sample, Sample::Namesakes) {
                let recording = include_str!(
                    "../../../../fixtures/login-pair-new-computer-v1.1-pretag/two-computers-with-one-name.jsonl"
                );
                flow.line(recording.lines().last().unwrap().as_bytes(), NOW);
            } else if matches!(sample, Sample::Long) {
                let mut line: serde_json::Value = serde_json::from_slice(ADDED).unwrap();
                let long = "LongComputerAndAccountNameWithoutSpaces".repeat(5);
                line["account_name"] = format!("{long}@example.test").into();
                line["by"] = long.clone().into();
                line["works_with"][0]["name"] = long.into();
                flow.line(&serde_json::to_vec(&line).unwrap(), NOW);
            } else {
                flow.line(ADDED, NOW);
            }
            flow.ended(Some(0));
        }
        Sample::Joined
        | Sample::Question
        | Sample::MacJoining
        | Sample::EarlierWork
        | Sample::WorkApart => {
            flow.line(ADDED, NOW);
            flow.ended(Some(0));
            press(&mut flow, Action::Continue);
            assert_eq!(flow.take_next(false), Some(Next::Start(Program::Accept)));
            let asks = matches!(sample, Sample::EarlierWork | Sample::WorkApart);
            flow.line(
                if asks {
                    br#"{"event":"accepted","asks":true}"#
                } else {
                    br#"{"event":"accepted"}"#
                },
                NOW,
            );
            if asks {
                flow.line(br#"{"event":"confirm","for":"earlier_work"}"#, NOW);
            }
            if !matches!(sample, Sample::EarlierWork) {
                flow.line(
                br#"{"event":"done","accepted":true,"account":"made-up-account","works_with":[]}"#,
                NOW,
            );
                flow.ended(Some(0));
                assert_eq!(flow.take_next(true), Some(Next::Start(Program::Join)));
                match sample {
                    Sample::Joined => {
                        flow.line(JOINED, NOW);
                    }
                    Sample::WorkApart => {
                        let mut done: serde_json::Value = serde_json::from_slice(JOINED).unwrap();
                        done["work_stays_apart"] = true.into();
                        flow.line(&serde_json::to_vec(&done).unwrap(), NOW);
                    }
                    Sample::Question => {
                        flow.line(QUESTION, NOW);
                    }
                    _ => {}
                }
                if !matches!(sample, Sample::MacJoining) {
                    flow.ended(Some(0));
                }
            }
        }
        Sample::Undo | Sample::Undone => {
            flow.line(ADDED, NOW);
            flow.ended(Some(0));
            press(&mut flow, Action::Undo);
            assert_eq!(flow.take_next(true), Some(Next::Start(Program::Leave)));
            flow.line(LEAVE, NOW);
            if matches!(sample, Sample::Undone) {
                flow.line(LEFT, NOW);
                flow.ended(Some(0));
            }
        }
    }
    read.enrollment = Some(Session {
        owner,
        flow,
        sample: true,
        hide_join_note: false,
        hub_pick: None,
        hub_review: None,
        announced: None,
        restart_number: 0,
        presented: true,
        finish_installing: false,
        is_mac: matches!(sample, Sample::MacReview | Sample::MacJoining)
            || cfg!(target_os = "macos"),
    });
}

fn dark(s: &mut App, sample: Sample) {
    s.pick_theme(Theme::Dark);
    show(s, sample);
}

pub(crate) const SCENES: &[crate::Scene] = &[
    ("setup-add-preparing", |s| show(s, Sample::Preparing)),
    ("setup-add-code", |s| show(s, Sample::Code)),
    ("setup-add-code-dark", |s| dark(s, Sample::Code)),
    ("setup-add-allow", |s| show(s, Sample::Taken)),
    ("setup-add-waiting", |s| show(s, Sample::Waiting)),
    ("setup-add-confirm", |s| show(s, Sample::Confirm)),
    ("setup-add-review", |s| show(s, Sample::Review)),
    ("setup-add-mac-review", |s| show(s, Sample::MacReview)),
    ("setup-add-mac-joining", |s| show(s, Sample::MacJoining)),
    ("setup-add-namesakes", |s| show(s, Sample::Namesakes)),
    ("setup-add-done", |s| show(s, Sample::Joined)),
    ("setup-add-done-dark", |s| dark(s, Sample::Joined)),
    ("setup-add-earlier-work", |s| show(s, Sample::EarlierWork)),
    ("setup-add-work-apart", |s| show(s, Sample::WorkApart)),
    ("setup-add-hub-question", |s| show(s, Sample::Question)),
    ("setup-add-undo", |s| show(s, Sample::Undo)),
    ("setup-add-undone", |s| show(s, Sample::Undone)),
    ("setup-add-refused", |s| show(s, Sample::Refused)),
    ("setup-add-other-account", |s| show(s, Sample::Other)),
    ("setup-add-too-many-codes", |s| show(s, Sample::Rate)),
    ("setup-add-no-result", |s| show(s, Sample::NoResult)),
    ("setup-add-long-names", |s| show(s, Sample::Long)),
    ("setup-add-progress-again", |s| {
        show(s, Sample::BackAtProgress)
    }),
    ("setup-add-not-confirmed", |s| {
        show(s, Sample::Refusal(Program::Add, br#"{"event":"refused","code":"not_confirmed","message":"Nobody confirmed on this computer. Nothing was changed."}"#))
    }),
    ("setup-add-account-mismatch", |s| {
        show(s, Sample::Refusal(Program::Add, br#"{"event":"refused","code":"account_mismatch","message":"The devices named different accounts. Nothing was changed."}"#))
    }),
    ("setup-add-sign-in-not-confirmed", |s| {
        show(s, Sample::Refusal(Program::SignIn, br#"{"event":"refused","code":"join_not_confirmed","message":"The browser did not confirm the sign-in. Nothing was changed."}"#))
    }),
    ("setup-add-sign-in-stopped", |s| {
        show(s, Sample::Refusal(Program::SignIn, br#"{"event":"refused","code":"sign_in_stopped","message":"The sign-in was opened somewhere else on this computer."}"#))
    }),
    ("setup-add-sign-in-cancelled", |s| {
        show(s, Sample::Refusal(Program::SignIn, br#"{"event":"refused","code":"sign_in_cancelled","message":"The sign-in was ended in the browser. Nothing was changed."}"#))
    }),
    ("setup-add-no-account", |s| {
        show(s, Sample::Refusal(Program::Accept, br#"{"event":"refused","code":"not_in_account","message":"This computer is no longer in your account."}"#))
    }),
    ("setup-add-setup-running", |s| {
        show(s, Sample::Refusal(Program::Join, br#"{"event":"refused","code":"setup_running","message":"Setup or an update is changing this computer. Try again when it has finished.","schema":"ck.setup.join/v1"}"#))
    }),
    ("setup-add-needs-terminal", |s| {
        show(s, Sample::Refusal(Program::Leave, br#"{"event":"refused","code":"needs_terminal","message":"Run ck account devices leave in a terminal to take this computer out of the account."}"#))
    }),
    ("setup-add-leave-incomplete", |s| {
        show(s, Sample::Refusal(Program::Leave, r#"{"event":"refused","code":"leave_incomplete","message":"This computer is out of your account, but its Connected Devices isn’t yet. Try again to finish it."}"#.as_bytes()))
    }),
    ("setup-add-enrollment-busy", |s| {
        show(s, Sample::Refusal(Program::Leave, br#"{"event":"refused","code":"enrollment_busy","message":"Another window is adding this computer. Nothing was changed."}"#))
    }),
];
