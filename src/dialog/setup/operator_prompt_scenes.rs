//! Scenes and recorded streams for the "Set up…" button under a refusal and
//! for the setup sheet running only `ck setup operator-prompt --stream`.
//! The four part endings come straight from the pinned standalone recordings
//! in `fixtures/ck-setup-stream-v1/` (never edited). Only the
//! `not_installed` refusal and the old `ck` silent exit 2 are built here,
//! using `start` from `operator-prompt-alone-done.jsonl` and the `error` and
//! `end` lines of `fixtures/ck-setup-stream-v1/choose-not-installed.jsonl`.
//! Nothing here starts a process.

use std::sync::OnceLock;

use alfonso_core::appearance::Theme;
#[cfg(test)]
use serde_json::{Value, json};

use crate::source::setup::Recording;
use crate::state::App;

pub(crate) use super::scenes::service_setup_required;

/// Real standalone recording whose administrator password is accepted:
/// lines 0 start, 1 plan, 2 question, 3 part working, 4 prompt, 5 prompt_end,
/// 6 part done, 7 summary (settings protection on), 8 end.
pub(crate) fn done() -> &'static str {
    include_str!("../../../fixtures/ck-setup-stream-v1/operator-prompt-alone-done.jsonl")
}

/// Real standalone recording whose administrator password is refused.
pub(crate) fn limited() -> &'static str {
    include_str!("../../../fixtures/ck-setup-stream-v1/operator-prompt-alone-limited.jsonl")
}

/// Real standalone recording where this account is no administrator: the
/// last `part` is `limited` with `reason` `needs_administrator` and `command`.
pub(crate) fn needs_admin() -> &'static str {
    include_str!(
        "../../../fixtures/ck-setup-stream-v1/operator-prompt-alone-needs-administrator.jsonl"
    )
}

/// Lines through the question (start, plan, question): 3 lines.
pub(crate) const QUESTION_LINES: usize = 3;
/// Lines through `prompt` (adds part working and prompt): 5 lines.
pub(crate) const PROMPT_LINES: usize = 5;

/// Real standalone recording where the person leaves the question: lines
/// 0 start, 1 plan, 2 question, 3 part `not_now`, 4 summary, 5 end.
#[cfg(test)]
pub(crate) fn not_now() -> &'static str {
    include_str!("../../../fixtures/ck-setup-stream-v1/operator-prompt-alone-not-now.jsonl")
}

/// A run that gets `not_installed` with `retry: false` and exit 2 (`ck` refuses
/// the part on a computer where setup itself hasn't finished): `start` from
/// `operator-prompt-alone-done.jsonl`, `error` and `end` from the whole-setup
/// recording `fixtures/ck-setup-stream-v1/choose-not-installed.jsonl`, with
/// `end.exit_code` set to 2 and `seq` numbered 1, 2, 3.
#[cfg(test)]
pub(crate) fn refused_not_installed() -> &'static str {
    static CUT: OnceLock<String> = OnceLock::new();
    CUT.get_or_init(|| {
        let start = done().lines().next().expect("start line of recording");
        let mut lines = vec![serde_json::from_str::<Value>(start).unwrap()];
        let whole = include_str!("../../../fixtures/ck-setup-stream-v1/choose-not-installed.jsonl");
        for line in whole.lines() {
            let event: Value = serde_json::from_str(line).unwrap();
            if event["type"] == "error" || event["type"] == "end" {
                lines.push(event);
            }
        }
        if let Some(end) = lines.last_mut() {
            end["exit_code"] = json!(2);
        }
        for (at, line) in lines.iter_mut().enumerate() {
            line["seq"] = json!(at + 1);
        }
        lines
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    })
    .as_str()
}

/// Presses the Set up… of the key `key`, lets the recorded setup end, and
/// closes its sheet. The refusal still stands then.
#[cfg(any(test, feature = "test-support"))]
pub fn visit_sheet(rt: &mut rune::Runtime<App>, key: &str) {
    use crate::dialog::Dialog;
    use crate::test_support::{click, rect_of};

    rt.update(|s, _| {
        s.setup_recording = Some(Recording::Stream {
            stdout: done(),
            lines: usize::MAX,
            exit: Some(0),
        });
    });
    let rect = rect_of(rt, key).expect("the refusal offers Set up…");
    click(rt, rect);
    wait_for(rt, |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Setup(_)))
    });
    wait_for(rt, |rt| rect_of(rt, "setup-close").is_some());
    click(rt, rect_of(rt, "setup-close").unwrap());
    wait_for(rt, |rt| {
        !matches!(&*rt.state.windows.first().dialog, Some(Dialog::Setup(_)))
            && rect_of(rt, key).is_some()
    });
}

#[cfg(any(test, feature = "test-support"))]
#[track_caller]
pub(crate) fn wait_for(
    rt: &mut rune::Runtime<App>,
    expected: impl Fn(&rune::Runtime<App>) -> bool,
) {
    use std::time::{Duration, Instant};

    let deadline = Instant::now() + Duration::from_secs(3);
    while !expected(rt) {
        assert!(
            Instant::now() < deadline,
            "the expected page did not appear"
        );
        rt.frame(1. / 60.);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Seeds `server.describe`'s `operator_prompt` `ready` (and keeps the
/// capability listed, as the daemon keeps listing it), for tests.
#[cfg(any(test, feature = "test-support"))]
pub fn service_ready(s: &mut App) {
    let sample: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/server-describe-operator-prompt-v1/ready.json"
    ))
    .unwrap();
    let prompt = serde_json::from_value(sample["operator_prompt"].clone()).unwrap();
    crate::source::settings_reads::take_operator_prompt_offer(&mut s.data, Some(prompt), true);
}

/// A test can open the real sheet without running setup on its computer.
#[cfg(test)]
pub(crate) fn complete_on_open(s: &mut App) {
    s.setup_recording = Some(sheet_recording("operator-prompt-done"));
}

fn sheet_recording(name: &str) -> Recording {
    match name {
        "operator-prompt-question" => Recording::Stream {
            stdout: done(),
            lines: QUESTION_LINES,
            exit: None,
        },
        "operator-prompt-prompt" => Recording::Stream {
            stdout: done(),
            lines: PROMPT_LINES,
            exit: None,
        },
        "operator-prompt-done" => Recording::Stream {
            stdout: done(),
            lines: usize::MAX,
            exit: Some(0),
        },
        "operator-prompt-limited" => Recording::Stream {
            stdout: limited(),
            lines: usize::MAX,
            exit: Some(0),
        },
        "operator-prompt-needs-administrator" => Recording::Stream {
            stdout: needs_admin(),
            lines: usize::MAX,
            exit: Some(0),
        },
        "operator-prompt-too-old" => Recording::Stream {
            stdout: "",
            lines: 0,
            exit: Some(2),
        },
        _ => unreachable!("unknown operator-prompt scene {name}"),
    }
}

fn question_after_graphics_notice(s: &mut App) {
    static STREAM: OnceLock<String> = OnceLock::new();
    let stdout = STREAM.get_or_init(|| {
        let mut lines = done().lines().map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap());
        let mut events = lines.by_ref().take(2).collect::<Vec<_>>();
        let question = lines.next().unwrap();
        events.push(serde_json::json!({"type":"notice", "schema":"ck.setup.event/v1", "text":"This computer has no graphics card that the Local AI Engine can use. Search by meaning can run on the processor instead. Voice messages on this computer and better sorted results need a graphics card."}));
        events.push(lines.next().unwrap());
        events.push(question);
        events.into_iter().enumerate().map(|(at, mut event)| {
            event["seq"] = (at + 1).into();
            event.to_string()
        }).collect::<Vec<_>>().join("\n")
    });
    let owner = s.windows.first_id();
    super::begin(
        s,
        owner,
        alfonso_core::setup::inputs::Entry::RunAgain,
        Some(Recording::Stream {
            stdout,
            lines: usize::MAX,
            exit: None,
        }),
    );
    super::show_full(s, owner);
}

fn play(s: &mut App, name: &str) {
    super::begin(
        s,
        s.windows.first_id(),
        alfonso_core::setup::inputs::Entry::OperatorPrompt,
        Some(sheet_recording(name)),
    );
}

pub(crate) fn refusal_page(s: &mut App) {
    service_setup_required(s);
    // This computer's service answered the write, so the window is linked
    // to it (the bottom bar then shows the link rather than no link).
    *s.data.link = alfonso_core::wire::Link::Connected {
        modules: 6,
        ready: 6,
    };
    crate::panes::projects::cannot_ask_refusal_scene(s);
}

pub(crate) fn refusal_dialog(s: &mut App) {
    crate::dialog::details::scenes::rename_cannot_ask(s, "Garden planner");
    service_setup_required(s);
}

fn warm(s: &mut App, base: fn(&mut App)) {
    s.pick_theme(Theme::Warm);
    base(s);
    s.pick_theme(Theme::Warm);
}

pub(crate) const SCENES: &[crate::Scene] = &[
    ("operator-prompt-refusal-page", |s| refusal_page(s)),
    ("operator-prompt-refusal-dialog", |s| refusal_dialog(s)),
    ("operator-prompt-question", |s| {
        play(s, "operator-prompt-question")
    }),
    (
        "setup-admin-after-graphics-note",
        question_after_graphics_notice,
    ),
    ("operator-prompt-prompt", |s| {
        play(s, "operator-prompt-prompt")
    }),
    ("operator-prompt-done", |s| play(s, "operator-prompt-done")),
    ("operator-prompt-limited", |s| {
        play(s, "operator-prompt-limited")
    }),
    ("operator-prompt-needs-administrator", |s| {
        play(s, "operator-prompt-needs-administrator")
    }),
    ("operator-prompt-too-old", |s| {
        play(s, "operator-prompt-too-old")
    }),
    ("operator-prompt-refusal-page-warm", |s| {
        warm(s, refusal_page)
    }),
    ("operator-prompt-refusal-dialog-warm", |s| {
        warm(s, refusal_dialog)
    }),
    ("operator-prompt-question-warm", |s| {
        warm(s, |s| play(s, "operator-prompt-question"))
    }),
    ("operator-prompt-prompt-warm", |s| {
        warm(s, |s| play(s, "operator-prompt-prompt"))
    }),
    ("operator-prompt-done-warm", |s| {
        warm(s, |s| play(s, "operator-prompt-done"))
    }),
    ("operator-prompt-limited-warm", |s| {
        warm(s, |s| play(s, "operator-prompt-limited"))
    }),
    ("operator-prompt-needs-administrator-warm", |s| {
        warm(s, |s| play(s, "operator-prompt-needs-administrator"))
    }),
    ("operator-prompt-too-old-warm", |s| {
        warm(s, |s| play(s, "operator-prompt-too-old"))
    }),
];
