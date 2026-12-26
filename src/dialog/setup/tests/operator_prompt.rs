//! Window tests for the shared "Set up…" element under a refusal that this
//! computer can't check that it's the person, and for the one-part setup
//! sheet it opens. The streams played here are the pinned standalone
//! recordings in `fixtures/ck-setup-stream-v1-0.25.39-pretag/` (and, for
//! `not_installed` and old-`ck` endings, lines cut as `operator_prompt_scenes`
//! documents). `ALFONSO_TESTS=none` leaves large test areas out;
//! these tests need none of them.

use alfonso_core::gate::Gate;
use alfonso_core::panes::setup as setup_rules;
use alfonso_core::panes::setup::operator_prompt as rules;
use alfonso_core::setup::inputs::Entry;
use alfonso_core::wire::Link;
use alfonso_core::wire::Op;
use alfonso_core::wire::projects::{PRESENCE_UNAVAILABLE, presence_words};
use serde_json::{Value, json};

use super::*;
use crate::dialog::details::tests as details_tests;
use crate::dialog::setup::operator_prompt_scenes as cut;
use crate::source::settings_reads::Request;
use crate::state::FIRST;

const RENAME_BUTTON: &str = "details-rename-setup-operator-prompt";
const DEVICE_BUTTON: &str = "device-answer-setup-operator-prompt";
const PAGE_BUTTON: &str = "projects-setup-operator-prompt-approval-~/Work/side/field-journal";
const RENAME_FIELD: &str = "details-name";
const RENAME_SAVE: &str = "details-save-name";
const GO_KEY: &str = "setup-continue";
const CLOSE_KEY: &str = "setup-close";
const TRY_AGAIN_KEY: &str = "setup-try-again";
const TYPED_NAME: &str = "Miriam";
const TYPED_CODE: &str = "123456789012";

fn count_exact_text(rt: &Runtime<App>, text: &str) -> usize {
    rt.elements()
        .iter()
        .filter(|el| {
            !el.exiting
                && el.visible[2] > 0.
                && el.visible[3] > 0.
                && el.text.as_deref() == Some(text)
        })
        .count()
}

fn type_str(rt: &mut Runtime<App>, text: &str) {
    rt.key(KeyEvent::from(Key::Text(text.into())));
    settle(rt, 3);
}

/// Makes `settings_reads` treat the window as linked to the service and
/// record `server.describe` refresh requests in `s.settings_reads.calls`
/// instead of sending them to a daemon (which tests do not run).
fn simulate_link(s: &mut App) {
    *s.data.link = Link::Connected {
        modules: 3,
        ready: 3,
    };
    s.settings_reads.calls = Some(Vec::new());
}

fn refreshes(s: &App) -> usize {
    s.settings_reads
        .calls
        .as_ref()
        .map(|calls| {
            calls
                .iter()
                .filter(|req| **req == Request::RefreshOperatorPrompt)
                .count()
        })
        .unwrap_or(0)
}

fn details_edit_text(rt: &App) -> String {
    let dialog = rt.windows.get(FIRST).dialog.as_ref();
    let Some(Dialog::Details(opened)) = dialog else {
        panic!("Details dialog is not on top");
    };
    crate::dialog::details::edit_text(opened).to_owned()
}

fn focused(rt: &mut Runtime<App>) -> Option<String> {
    let mut out = None;
    rt.update(|_, tx| out = tx.focused().map(str::to_owned));
    out
}

fn focus_key(rt: &mut Runtime<App>, key: &str) {
    rt.update(|_, tx| crate::ui::focus(tx, key));
    settle(rt, 2);
}

fn advance(
    rt: &mut Runtime<App>,
    stdout: &'static str,
    from: usize,
    through: usize,
    exit: Option<i32>,
) {
    rt.update(|s, _| {
        s.setup_run
            .advance(&mut s.data, stdout, from, through, exit)
    });
    settle(rt, 4);
}

fn project_window() -> Runtime<App> {
    let mut rt = window_of(SIZE);
    rt.update(|s, _| {
        cut::refusal_page(s);
        simulate_link(s);
    });
    admit(&mut rt);
    settle(&mut rt, 4);
    rt
}

/// Opens Details on Rename, types `TYPED_NAME`, presses Save and answers with
/// a local `operator_prompt_setup_required` refusal, as Entorhinal answers on
/// Linux when `operator_prompt` is `setup_required`. Every `AgentRename` call
/// is recorded into `calls` so a test catches an unwanted second press.
fn rename_refused_window() -> (Runtime<App>, details_tests::Calls) {
    let (mut rt, id, calls) = details_tests::window();
    let recorded = calls.clone();
    let fallback_calls = details_tests::Calls::default();
    rt.update(|s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            recorded.borrow_mut().push((op, params.clone()));
            if op == Op::AgentRename {
                Err(subc_client_rs::CallError::Module(
                    serde_json::from_value(json!({
                        "code": "operator_presence_unavailable",
                        "message": "Verify it's you isn't set up on this computer; run `ck setup operator-prompt`",
                        "detail": { "reason": "operator_prompt_setup_required" }
                    }))
                    .unwrap(),
                ))
            } else {
                details_tests::default_reply(&fallback_calls, op, params)
            }
        }));
    });
    details_tests::show(&mut rt, &id);
    details_tests::press(&mut rt, "details-rename");
    type_str(&mut rt, TYPED_NAME);
    details_tests::press(&mut rt, RENAME_SAVE);
    (rt, calls)
}

#[test]
fn pointer_press_plays_a_recorded_run_to_done_and_drops_the_refusal_once_ready() {
    let _ = authorized();
    let (mut rt, calls) = rename_refused_window();
    let general = presence_words(PRESENCE_UNAVAILABLE).unwrap();

    rt.update(|s, _| {
        cut::service_setup_required(s);
        simulate_link(s);
    });
    settle(&mut rt, 4);
    assert_eq!(details_edit_text(&rt.state), TYPED_NAME);
    assert_eq!(
        details_tests::sent(&calls, Op::AgentRename).len(),
        1,
        "one Rename so far, refused"
    );
    assert!(
        rect_of(&rt, RENAME_BUTTON).is_some(),
        "Set up… stands under the sentence"
    );
    assert!(shows(&rt, general));
    assert!(
        !shows(&rt, "ck setup"),
        "command is gone where the button stands"
    );

    let _ = authorized();
    rt.update(|s, _| {
        s.setup_recording = Some(Recording::Stream {
            stdout: cut::done(),
            lines: cut::QUESTION_LINES,
            exit: None,
        });
    });
    details_tests::press(&mut rt, RENAME_BUTTON);

    assert!(sheet_open(&rt), "the press opens the setup sheet");
    assert_eq!(
        rt.state.windows.get(FIRST).covered_dialogs.len(),
        1,
        "Details stays open under the sheet"
    );
    assert_eq!(
        rt.state.data.setup.as_ref().map(|read| read.entry),
        Some(Entry::OperatorPrompt)
    );
    assert_eq!(
        authorized(),
        [("setup.start", "operator_prompt".to_owned(), String::new())]
    );
    let invocation = rt.state.setup_run.invocation.clone().unwrap();
    let last_three: Vec<&str> = invocation
        .iter()
        .rev()
        .take(3)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    assert_eq!(last_three, ["setup", "operator-prompt", "--stream"]);
    assert!(shows(&rt, rules::SHEET_TITLE));
    assert!(!shows(&rt, "Set up CortexKit"));
    assert!(
        rect_of(&rt, "setup-parts").is_none(),
        "a plan with one row draws no parts list"
    );
    assert!(shows(&rt, "One thing that only an administrator can allow"));
    assert!(rect_of(&rt, GO_KEY).is_some(), "Do it now button drawn");
    assert!(
        rect_of(&rt, "setup-leave").is_some(),
        "Not now button drawn"
    );

    // Answer "Do it now" with the pointer.
    tap(&mut rt, GO_KEY);
    let sent_inputs = inputs(&mut rt);
    assert!(
        sent_inputs
            .iter()
            .any(|line| line["type"] == "answer" && line["choice"] == 0),
        "Do it now answered choice 0, got {sent_inputs:?}"
    );

    // While the system asks for the administrator's password.
    advance(
        &mut rt,
        cut::done(),
        cut::QUESTION_LINES,
        cut::PROMPT_LINES,
        None,
    );
    assert!(shows(
        &rt,
        "Linux asks for the administrator's password, so that CortexKit can ask"
    ));
    assert!(
        !shows(&rt, "parts done") && !shows(&rt, "Setting up CortexKit"),
        "one part is neither counted nor called all of CortexKit"
    );

    // Run to `done`, with settings protection turned on by the service.
    advance(&mut rt, cut::done(), cut::PROMPT_LINES, usize::MAX, Some(0));
    assert!(shows(&rt, rules::DONE_TITLE));
    assert!(shows(&rt, "CortexKit can ask whether it's you."));
    assert!(rect_of(&rt, CLOSE_KEY).is_some(), "end button drawn");
    assert!(
        shows(&rt, setup_rules::PROTECTION_ON),
        "protection line shown"
    );
    assert!(!shows(&rt, "NOT READY YET"));
    assert!(rect_of(&rt, "setup-parts").is_none());

    let refreshes_before_close = refreshes(&rt.state);
    tap(&mut rt, CLOSE_KEY);
    assert!(!sheet_open(&rt), "Done closes the sheet");
    settle(&mut rt, 4);
    assert!(matches!(
        &*rt.state.windows.get(FIRST).dialog,
        Some(Dialog::Details(_))
    ));
    assert_eq!(
        details_edit_text(&rt.state),
        TYPED_NAME,
        "dialog under the sheet kept its typed text"
    );
    assert!(
        shows(&rt, general),
        "old refusal stays until the service says it can ask"
    );
    assert_eq!(
        refreshes(&rt.state),
        refreshes_before_close + 1,
        "server.describe was read again after the sheet closed"
    );

    // Once server.describe says the service can ask, the old refusal goes
    // and the refused button is there as before. Nothing pressed it again.
    rt.update(|s, _| cut::service_ready(s));
    settle(&mut rt, 6);
    assert!(
        !shows(&rt, general) && !shows(&rt, rules::CANT_CHECK_YET),
        "old refusal dropped once the service can ask"
    );
    assert!(rect_of(&rt, RENAME_BUTTON).is_none(), "Set up… is gone too");
    assert!(
        rect_of(&rt, RENAME_SAVE).is_some(),
        "refused button stands again"
    );
    assert_eq!(details_edit_text(&rt.state), TYPED_NAME);
    assert_eq!(
        details_tests::sent(&calls, Op::AgentRename).len(),
        1,
        "Rename was never pressed again for the person"
    );
    assert_eq!(
        focused(&mut rt)
            .as_deref()
            .filter(|key| key.contains("setup-operator-prompt")),
        None,
        "keyboard is not left on a button that disappeared"
    );
    let _ = authorized();
}

#[test]
fn keyboard_tab_and_return_press_the_button_and_escape_behaves_as_in_setup() {
    let _ = authorized();
    let (mut rt, _calls) = rename_refused_window();
    rt.update(|s, _| {
        cut::service_setup_required(s);
        s.setup_recording = Some(Recording::Stream {
            stdout: cut::not_now(),
            lines: cut::QUESTION_LINES,
            exit: None,
        });
    });
    settle(&mut rt, 4);
    let _ = authorized();

    // Tab from the name field until Set up… is focused: it is a Tab stop.
    focus_key(&mut rt, RENAME_FIELD);
    let mut stops = vec![focused(&mut rt)];
    for _ in 0..12 {
        press(&mut rt, Key::Tab);
        let now = focused(&mut rt);
        if now.as_deref() == Some(RENAME_BUTTON) {
            stops.push(now);
            break;
        }
        stops.push(now);
    }
    assert!(
        stops.iter().any(|s| s.as_deref() == Some(RENAME_BUTTON)),
        "Tab from the name field never reached Set up…; stops were {stops:?}"
    );
    press(&mut rt, Key::Tab);
    assert_ne!(
        focused(&mut rt).as_deref(),
        Some(RENAME_BUTTON),
        "one more Tab moves on from Set up…"
    );
    focus_key(&mut rt, RENAME_BUTTON);

    press(&mut rt, Key::Enter);
    assert!(sheet_open(&rt), "Return on Set up… opens the sheet");
    assert_eq!(
        authorized(),
        [("setup.start", "operator_prompt".to_owned(), String::new())]
    );

    // Escape on the question does what it does in every setup: its leave
    // action ("Not now"), answering the question with no choice.
    press(&mut rt, Key::Escape);
    let sent_inputs = inputs(&mut rt);
    assert!(
        sent_inputs
            .iter()
            .any(|line| line["type"] == "answer" && line["choice"].is_null()),
        "Escape answered the question with Not now (choice null), got {sent_inputs:?}"
    );

    advance(
        &mut rt,
        cut::not_now(),
        cut::QUESTION_LINES,
        usize::MAX,
        Some(0),
    );
    assert!(shows(&rt, "Not set up yet."));
    assert_eq!(
        count_exact_text(&rt, rules::SHEET_TITLE),
        1,
        "not_now shows the part's sentence and does not repeat the title above it"
    );
    assert!(rect_of(&rt, CLOSE_KEY).is_some());
    assert!(rect_of(&rt, GO_KEY).is_none() && rect_of(&rt, "setup-leave").is_none());

    // Escape on the end page closes the sheet; the keyboard goes back to the
    // Set up… button it was on when the sheet opened.
    focus_key(&mut rt, crate::dialog::SURFACE);
    press(&mut rt, Key::Escape);
    assert!(!sheet_open(&rt), "Escape closed the end page of the sheet");
    assert_eq!(focused(&mut rt).as_deref(), Some(RENAME_BUTTON));
}

#[test]
fn limited_ending_shows_part_sentence_and_close_after_do_it_now() {
    let mut rt = project_window();
    rt.update(|s, _| {
        s.setup_recording = Some(Recording::Stream {
            stdout: cut::limited(),
            lines: cut::QUESTION_LINES,
            exit: None,
        });
    });
    tap(&mut rt, PAGE_BUTTON);
    assert!(sheet_open(&rt));

    // Answer "Do it now" with the pointer.
    tap(&mut rt, GO_KEY);
    assert!(
        inputs(&mut rt)
            .iter()
            .any(|line| line["type"] == "answer" && line["choice"] == 0)
    );

    advance(
        &mut rt,
        cut::limited(),
        cut::QUESTION_LINES,
        usize::MAX,
        Some(0),
    );
    assert!(shows(
        &rt,
        "Linux didn't allow it, so nobody can confirm anything on this computer yet."
    ));
    assert!(rect_of(&rt, CLOSE_KEY).is_some());
    assert!(rect_of(&rt, GO_KEY).is_none() && rect_of(&rt, "setup-leave").is_none());
    assert_eq!(count_exact_text(&rt, rules::SHEET_TITLE), 1);
    assert!(rect_of(&rt, "setup-parts").is_none());

    tap(&mut rt, CLOSE_KEY);
    assert!(!sheet_open(&rt), "Close closes the sheet");
}

#[test]
fn old_ck_exit_2_with_no_stdout_names_this_parts_command_and_offers_no_try_again() {
    let mut rt = project_window();
    rt.update(|s, _| {
        s.setup_recording = Some(Recording::Stream {
            stdout: "",
            lines: 0,
            exit: Some(2),
        });
    });
    tap(&mut rt, PAGE_BUTTON);
    assert!(sheet_open(&rt));
    assert!(shows(&rt, rules::SHEET_TITLE), "sheet title stays its own");
    assert!(shows(&rt, "too old to set up from Alfonso"));
    assert!(shows(&rt, rules::TOO_OLD_NOTE));
    assert!(
        rect_of(&rt, TRY_AGAIN_KEY).is_none(),
        "no Try again on TooOld"
    );
    assert!(rect_of(&rt, CLOSE_KEY).is_some());

    tap(&mut rt, CLOSE_KEY);
    assert!(!sheet_open(&rt));
}

#[test]
fn error_line_refusal_has_try_again_that_starts_the_same_entry_again() {
    let mut rt = project_window();
    rt.update(|s, _| {
        s.setup_recording = Some(Recording::Stream {
            stdout: cut::refused_not_installed(),
            lines: usize::MAX,
            exit: Some(2),
        });
    });
    tap(&mut rt, PAGE_BUTTON);
    assert!(sheet_open(&rt));
    assert!(
        rect_of(&rt, TRY_AGAIN_KEY).is_some(),
        "error page offers Try again"
    );
    assert_eq!(
        rt.state.data.setup.as_ref().map(|read| read.entry),
        Some(Entry::OperatorPrompt)
    );

    let _ = authorized();
    tap(&mut rt, TRY_AGAIN_KEY);
    assert_eq!(
        authorized(),
        [("setup.start", "operator_prompt".to_owned(), String::new())],
        "Try again starts Entry::OperatorPrompt again through the input gate"
    );
}

#[test]
fn look_only_window_draws_the_button_but_starts_nothing() {
    let mut rt = project_window();
    rt.update(|s, _| {
        s.windows.first_mut().gate.look_only();
        s.setup_recording = Some(Recording::Stream {
            stdout: cut::done(),
            lines: cut::QUESTION_LINES,
            exit: None,
        });
    });
    settle(&mut rt, 3);
    assert!(rect_of(&rt, PAGE_BUTTON).is_some(), "button is drawn");
    let _ = authorized();

    // Pointer press.
    tap(&mut rt, PAGE_BUTTON);
    // Keyboard press on the focused button.
    focus_key(&mut rt, PAGE_BUTTON);
    press(&mut rt, Key::Enter);

    assert!(!sheet_open(&rt), "look-only window opened no setup sheet");
    assert!(
        rt.state.data.setup.is_none(),
        "look-only window started no setup"
    );
    assert!(
        rt.state.setup_run.invocation.is_none(),
        "no process was invoked"
    );
    assert!(inputs(&mut rt).is_empty());
    assert!(
        authorized().is_empty(),
        "gate passed nothing in a look-only window"
    );
}

#[test]
fn another_computers_refusal_and_other_operator_prompt_states_have_no_button() {
    let mut rt = project_window();
    // Every refusal here stands for another computer's refusal (so no
    // local cannot-ask fact is recorded), even though its words name the
    // command. It gets no button and keeps today's words.
    rt.update(|s, _| {
        let words = format!(
            "{} Set it up with `ck setup operator-prompt`.",
            presence_words(PRESENCE_UNAVAILABLE).unwrap_or("")
        );
        crate::panes::projects::mark_feedback_all_foreign_for_test(s, &words);
    });
    settle(&mut rt, 4);
    assert_eq!(
        count_exact_text(&rt, rules::BUTTON),
        0,
        "another computer's refusal has no Set up… button"
    );
    assert!(rect_of(&rt, PAGE_BUTTON).is_none());
    assert!(shows(&rt, "ck setup operator-prompt"));

    // Back to this computer's local cannot-ask refusal.
    rt.update(|s, _| cut::refusal_page(s));
    settle(&mut rt, 3);
    assert_eq!(count_exact_text(&rt, rules::BUTTON), 1);

    // password_missing (setting a password needs `passwd`, not this setup).
    rt.update(|s, _| {
        let sample: Value = serde_json::from_str(include_str!(
            "../../../../fixtures/server-describe-operator-prompt-v1/password-missing.json"
        ))
        .unwrap();
        let prompt = serde_json::from_value(sample["operator_prompt"].clone()).unwrap();
        crate::source::settings_reads::take_operator_prompt_offer(&mut s.data, Some(prompt), true);
    });
    settle(&mut rt, 3);
    assert_eq!(count_exact_text(&rt, rules::BUTTON), 0);
    assert!(rect_of(&rt, PAGE_BUTTON).is_none());

    // rule_outdated (no screen on this computer).
    rt.update(|s, _| {
        let sample: Value = serde_json::from_str(include_str!(
            "../../../../fixtures/server-describe-operator-prompt-v1/setup-required-old-rule.json"
        ))
        .unwrap();
        let prompt = serde_json::from_value(sample["operator_prompt"].clone()).unwrap();
        crate::source::settings_reads::take_operator_prompt_offer(&mut s.data, Some(prompt), true);
    });
    settle(&mut rt, 3);
    assert_eq!(count_exact_text(&rt, rules::BUTTON), 0);

    // capability missing (an older service that can't stream one part alone).
    rt.update(|s, _| {
        cut::service_setup_required(s);
        let prompt = s.data.operator_prompt().cloned();
        crate::source::settings_reads::take_operator_prompt_offer(&mut s.data, prompt, false);
    });
    settle(&mut rt, 3);
    assert_eq!(count_exact_text(&rt, rules::BUTTON), 0);
    assert!(rect_of(&rt, PAGE_BUTTON).is_none());
}

#[test]
fn device_answer_dialog_under_sheet_keeps_typed_code_and_drops_setup_required_refusal() {
    let mut rt = window_of(SIZE);
    rt.update(|s, _| {
        crate::window_scenes::device_answer_scene(s, 0, false, false);
        crate::panes::device_approvals::dialog::recorded_refusal(
            s,
            TYPED_CODE,
            alfonso_core::wire::device_approvals::Answer::RefusedSetup(
                "This computer can't ask whether it's you. Run ck setup operator-prompt. Nothing was sent.".into(),
            ),
        );
        cut::service_setup_required(s);
        simulate_link(s);
        s.setup_recording = Some(Recording::Stream {
            stdout: cut::done(),
            lines: cut::QUESTION_LINES,
            exit: None,
        });
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 4);

    let callosum_words =
        "This computer can't ask whether it's you. Run ck setup operator-prompt. Nothing was sent.";
    assert!(rect_of(&rt, DEVICE_BUTTON).is_some());
    assert!(shows(&rt, rules::CANT_CHECK_NOT_CHANGED));
    assert!(!shows(&rt, callosum_words));
    assert_eq!(
        crate::panes::device_approvals::dialog::typed_digits(&rt.state).as_deref(),
        Some(TYPED_CODE)
    );

    let _ = authorized();
    tap(&mut rt, DEVICE_BUTTON);
    assert!(sheet_open(&rt));
    tap(&mut rt, GO_KEY);
    let _ = inputs(&mut rt);
    advance(
        &mut rt,
        cut::done(),
        cut::QUESTION_LINES,
        usize::MAX,
        Some(0),
    );
    assert!(shows(&rt, rules::DONE_TITLE));
    tap(&mut rt, CLOSE_KEY);

    assert!(!sheet_open(&rt), "sheet closed back to the device dialog");
    assert_eq!(
        crate::panes::device_approvals::dialog::typed_digits(&rt.state).as_deref(),
        Some(TYPED_CODE),
        "device dialog kept the typed code under the sheet"
    );
    assert!(
        shows(&rt, rules::CANT_CHECK_NOT_CHANGED),
        "refusal stays until service reports ready"
    );

    rt.update(|s, _| cut::service_ready(s));
    settle(&mut rt, 6);
    assert!(
        !shows(&rt, rules::CANT_CHECK_NOT_CHANGED),
        "setup_required refusal dropped once service can ask"
    );
    assert!(rect_of(&rt, DEVICE_BUTTON).is_none());
    assert_eq!(
        crate::panes::device_approvals::dialog::typed_digits(&rt.state).as_deref(),
        Some(TYPED_CODE)
    );
}

fn raw_needs_admin_command(stdout: &str) -> String {
    stdout
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .find(|v: &Value| v["type"] == "part" && v["state"] == "limited")
        .expect("part limited line")["command"]
        .as_str()
        .expect("command string")
        .to_owned()
}

#[test]
fn needs_administrator_page_copies_exact_command_shows_copied_then_resets_and_runs_nothing() {
    let mut rt = project_window();
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    crate::screen_tests::quiet_motion(&mut rt);
    rt.update(|s, _| {
        s.setup_recording = Some(Recording::Stream {
            stdout: cut::needs_admin(),
            lines: usize::MAX,
            exit: Some(0),
        });
    });
    settle(&mut rt, 3);
    let expected = raw_needs_admin_command(cut::needs_admin());

    let _ = authorized();
    tap(&mut rt, PAGE_BUTTON);
    assert!(sheet_open(&rt));
    assert!(shows(
        &rt,
        "Only an administrator of this computer can allow this. Ask one to do it."
    ));
    assert!(rect_of(&rt, "setup-admin-command-scroll").is_some());
    let copy_rect = rect_of(&rt, "setup-copy-command").expect("Copy button drawn");
    let close_rect = rect_of(&rt, CLOSE_KEY).expect("Close button drawn beside Copy");
    assert!(
        copy_rect[0] < close_rect[0]
            && (copy_rect[1] - close_rect[1]).abs() < 2.
            && copy_rect[0] + copy_rect[2] <= close_rect[0] + 1.,
        "Copy stands beside Close on the same row, got {copy_rect:?} and {close_rect:?}"
    );
    // Text node holds the unmodified command with its own line breaks.
    assert!(
        rt.elements()
            .iter()
            .any(|el| !el.exiting && el.text.as_deref() == Some(expected.as_str())),
        "command text element holds the command verbatim"
    );
    // Nothing is on the clipboard yet from opening the sheet.
    assert!(clipboard.content().is_none());

    let _ = authorized();
    let run_before = rt.state.data.setup.as_ref().map(|read| read.run);
    tap(&mut rt, "setup-copy-command");
    let mut copied_text = None;
    for _ in 0..20 {
        settle(&mut rt, 1);
        if let Some(content) = clipboard.content() {
            copied_text = Some(content.text().to_owned());
            break;
        }
    }
    assert_eq!(
        copied_text.as_deref(),
        Some(expected.as_str()),
        "clipboard got the exact command, unchanged and with its line breaks"
    );
    assert!(
        count_exact_text(&rt, rules::COPIED) >= 1,
        "after Copy the button says Copied"
    );
    assert!(sheet_open(&rt), "Copy does not close the sheet");
    assert_eq!(
        rt.state.data.setup.as_ref().map(|read| read.run),
        run_before,
        "Copy started no new setup run"
    );
    assert!(
        authorized().is_empty(),
        "Copy requested no module operation from the input gate"
    );

    // After two seconds on the model's clock it says Copy again, clipboard untouched.
    settle(&mut rt, 130);
    assert_eq!(
        count_exact_text(&rt, rules::COPIED),
        0,
        "Copied label expired after its deadline"
    );
    assert!(
        count_exact_text(&rt, rules::COPY) >= 1,
        "button says Copy again"
    );
    assert_eq!(
        clipboard.content().map(|c| c.text().to_owned()).as_deref(),
        Some(expected.as_str()),
        "clipboard still holds the command"
    );
}

#[test]
fn needs_administrator_missing_command_shows_sentence_alone_and_no_copy_or_box() {
    let without: Vec<String> = cut::needs_admin()
        .lines()
        .map(|line| {
            let mut v: Value = serde_json::from_str(line).unwrap();
            if v["type"] == "part" && v["state"] == "limited" {
                v.as_object_mut().unwrap().remove("command");
            }
            v.to_string()
        })
        .collect();
    let leaked: &'static str = Box::leak(without.join("\n").into_boxed_str());

    let mut rt = project_window();
    rt.update(|s, _| {
        s.setup_recording = Some(Recording::Stream {
            stdout: leaked,
            lines: usize::MAX,
            exit: Some(0),
        });
    });
    settle(&mut rt, 3);
    tap(&mut rt, PAGE_BUTTON);
    assert!(sheet_open(&rt));
    assert!(shows(
        &rt,
        "Only an administrator of this computer can allow this. Ask one to do it."
    ));
    assert!(
        rect_of(&rt, "setup-admin-command-scroll").is_none(),
        "no command box without a command"
    );
    assert!(
        rect_of(&rt, "setup-copy-command").is_none(),
        "no Copy button without a command"
    );
    assert!(
        rect_of(&rt, CLOSE_KEY).is_some(),
        "Close still closes the sheet"
    );
}
