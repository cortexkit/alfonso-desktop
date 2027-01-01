use super::*;
use crate::doctor::agent::*;
use crate::doctor::fix::{ConfirmOutcome, Confirmation, FixResult, FixStatus};
use crate::doctor::inputs::{AgentInput, ApiKey, stdin_line};

const ASK: &str = "What does the check say?";

fn play(
    name: &str,
    inputs: Vec<(u64, AgentInput<'_>)>,
    mut inspect: impl FnMut(u64, &AgentState),
) -> AgentState {
    let path = format!("agent/{name}");
    let expected = read_file(&format!("{path}.stdin.jsonl"));
    let mut expected_lines = expected.split_inclusive('\n');
    let mut inputs = inputs.into_iter().peekable();
    let mut state = AgentState::default();
    replay(&path, Mode::Agent, |line| {
        let seq = line.as_ref().unwrap().seq;
        state.apply(line);
        inspect(seq, &state);
        while inputs.peek().is_some_and(|(after, _)| *after == seq) {
            let (_, input) = inputs.next().unwrap();
            assert_eq!(
                stdin_line(&input).unwrap().as_bytes(),
                expected_lines.next().unwrap().as_bytes(),
                "{path} after event {seq}"
            );
            if name == "busy" && seq == 4 {
                // The sample sends a second question to exercise ck's refusal.
                // The doctor window must not send or record it before idle.
                assert!(
                    !state.allows(&input),
                    "busy probe must not be an allowed question"
                );
                assert!(!state.record_sent(&input));
            } else {
                assert!(state.allows(&input), "{path} after event {seq}: {input:?}");
                assert!(state.record_sent(&input));
            }
        }
    });
    assert!(inputs.next().is_none(), "unplayed inputs in {path}");
    assert!(expected_lines.next().is_none(), "unmatched stdin in {path}");
    let outcome = if name == "consent-declined" {
        AgentOutcome::ConsentDeclined
    } else {
        AgentOutcome::Closed
    };
    assert_end(&path, &state.run, outcome);
    state.process_ended(Some(exit(&path)));
    assert_eq!(state.step, AgentStep::Ended);
    state
}

fn consent(accept: bool) -> AgentInput<'static> {
    AgentInput::Consent { accept }
}
fn ask() -> AgentInput<'static> {
    AgentInput::Ask { text: ASK }
}
fn key(provider: &str) -> AgentInput<'_> {
    // The fixture records the redaction marker; a separate input test uses a
    // non-fixture secret to check what the builder exposes via Debug.
    AgentInput::ApiKey {
        provider,
        key: ApiKey::new("<redacted>".into()),
    }
}

#[test]
fn setup_then_consent_without_a_question() {
    let state = play(
        "setup",
        vec![(2, AgentInput::Setup), (5, consent(true))],
        |seq, s| match seq {
            2 => assert_eq!(
                s.step,
                AgentStep::NeedsSetup {
                    download_bytes: None
                }
            ),
            3 => assert_eq!(
                s.step,
                AgentStep::SettingUp {
                    done_bytes: None,
                    total_bytes: None
                }
            ),
            4 => assert_eq!(s.step, AgentStep::Waiting),
            5 => assert_eq!(
                s.step,
                AgentStep::NeedsConsent(Consent {
                    provider: "openai".into(),
                    model: "fixture-model".into(),
                    bytes: 76,
                    text_path: "<text_path>".into(),
                })
            ),
            6 => assert_eq!(s.step, AgentStep::Ready),
            _ => {}
        },
    );
    assert!(state.turns.is_empty());
}

#[test]
fn rejected_api_key_returns_to_signin_then_consent_and_redacted_reply() {
    let state = play(
        "api-key",
        vec![
            (2, key("openai")),
            (4, key("openai")),
            (6, consent(true)),
            (7, ask()),
        ],
        |seq, s| match seq {
            2..=4 => {
                let AgentStep::NeedsSignin(signin) = &s.step else {
                    panic!("expected sign-in at {seq}")
                };
                assert_eq!(
                    signin.sentence.as_deref(),
                    (seq >= 3).then_some("Pi did not accept that API key.")
                );
                assert_eq!(
                    signin.providers,
                    ["anthropic", "openai-codex", "openai", "github-copilot"]
                );
                assert_eq!(signin.api_key_providers, ["anthropic", "openai"]);
                assert_eq!(signin.terminal_command, "ck doctor --agent");
                assert!(!s.allows(&key("openai-codex")));
            }
            5 => assert_eq!(s.signed_in_provider.as_deref(), Some("openai")),
            _ => {}
        },
    );
    assert_eq!(
        state.turns[0].answer.parts,
        [AnswerPart::Text {
            markdown: "The fixture echoed [redacted]".into(),
            closed: true
        }]
    );
}

#[test]
fn declining_consent_never_reaches_ready_or_creates_a_question() {
    let state = play("consent-declined", vec![(2, consent(false))], |_, state| {
        assert!(!state.allows(&ask()));
    });
    assert!(state.turns.is_empty());
}

#[test]
fn question_keeps_text_then_commands_and_the_nested_fix() {
    let state = play(
        "question",
        vec![(2, consent(true)), (3, ask())],
        |seq, s| {
            if seq == 8 {
                assert!(
                    matches!(&s.turns[0].answer.parts[2], AnswerPart::Command(row) if row.status == CommandStatus::Running)
                );
            }
            if seq == 10 {
                assert!(!s.allows(&consent(true)), "the talk cannot approve a fix");
            }
        },
    );
    let turn = &state.turns[0];
    assert_eq!(turn.question.as_deref(), Some(ASK));
    assert_eq!(turn.answer.id, Some(1));
    assert!(turn.answer.idle);
    let [
        text,
        AnswerPart::Command(status),
        AnswerPart::Command(repair),
    ] = turn.answer.parts.as_slice()
    else {
        panic!("expected text and two commands")
    };
    assert_eq!(
        *text,
        AnswerPart::Text {
            markdown: "The local check is complete.".into(),
            closed: true
        }
    );
    assert_eq!(status.command, "ck module status vault");
    assert!(!status.is_fix);
    assert!(status.fix.is_none());
    assert_eq!(status.status, CommandStatus::Ended { exit_code: Some(0) });
    assert_eq!(repair.id, "repair-1");
    assert!(repair.is_fix);
    assert_eq!(repair.status, CommandStatus::Ended { exit_code: Some(0) });
    let fix = repair.fix.as_ref().unwrap();
    assert_eq!(fix.rows[0].key, "vault/fixture");
    assert_eq!(
        fix.rows[0].status,
        FixStatus::Result {
            outcome: FixResult::Fixed,
            sentence: "Fixed.".into(),
            part_sentence: None,
        }
    );
    assert_eq!(
        fix.confirmation,
        Confirmation::Answered {
            prompt: Some("Apply CortexKit doctor fixes: vault/fixture?".into()),
            outcome: ConfirmOutcome::Approved,
        }
    );
}

#[test]
fn stop_keeps_late_text_with_the_same_answer() {
    let state = play(
        "stop-late",
        vec![(2, consent(true)), (3, ask()), (4, AgentInput::Stop)],
        |seq, s| {
            if seq == 5 {
                assert_eq!(s.step, AgentStep::Answering);
            }
            if seq == 7 {
                assert!(s.allows(&ask()));
                assert!(!s.allows(&AgentInput::Stop));
            }
        },
    );
    assert_eq!(state.turns.len(), 1);
    assert_eq!(state.turns[0].answer.id, Some(1));
    assert_eq!(
        state.turns[0].answer.parts,
        [AnswerPart::Text {
            markdown: "Checking… A final note after stop.".into(),
            closed: true
        }]
    );
}

#[test]
fn busy_probe_is_not_an_allowed_question() {
    let state = play(
        "busy",
        vec![
            (2, consent(true)),
            (3, ask()),
            (
                4,
                AgentInput::Ask {
                    text: "Are you still checking?",
                },
            ),
        ],
        |seq, s| {
            if seq == 5 {
                assert_eq!(s.step, AgentStep::Answering);
                assert_eq!(
                    s.run.last_error.as_ref().unwrap().code.as_deref(),
                    Some("busy")
                );
            }
            if seq == 7 {
                assert!(s.allows(&ask()));
            }
        },
    );
    assert_eq!(state.turns.len(), 1);
    assert!(state.turns[0].answer.idle);
}

#[test]
fn sign_in_refused_after_idle_offers_sign_in_again() {
    let state = play(
        "signin-refused",
        vec![(2, consent(true)), (3, ask())],
        |seq, s| {
            if seq == 5 {
                let AgentStep::NeedsSignin(signin) = &s.step else {
                    panic!("expected sign-in")
                };
                assert_eq!(
                    signin.sentence.as_deref(),
                    Some("The provider refused the rescue sign-in.")
                );
                assert!(s.allows(&key("anthropic")));
                assert!(!s.allows(&ask()));
            }
        },
    );
    assert!(state.turns[0].answer.idle && state.turns[0].answer.parts.is_empty());
}

#[test]
fn retryable_provider_error_waits_for_ready_without_ending_the_talk() {
    let state = play(
        "provider-error",
        vec![(2, consent(true)), (3, ask())],
        |seq, s| {
            if seq == 5 {
                assert_eq!(s.run.completion, Completion::Running);
                assert!(!s.allows(&ask()));
            }
            if seq == 6 {
                assert!(s.allows(&ask()));
            }
        },
    );
    assert_eq!(
        state.run.last_error,
        Some(ErrorEvent {
            code: None,
            sentence: "The provider could not answer this question.".into(),
            retry: Some(true),
            recovered: false,
        })
    );
}

#[test]
fn command_without_exit_status_and_fix_without_command_id_stay_in_answer() {
    let mut state = AgentState::default();
    for (i, (kind, fields)) in [
        ("reply_delta", json!({"answer_id": 1, "text": "Before"})),
        ("reply_end", json!({"answer_id": 1})),
        ("command_start", json!({"answer_id": 1, "id": "one", "command": "ck doctor", "is_fix": true})),
        ("fix_result", json!({"command_id":null, "key":"test/issue", "outcome":"changed", "sentence":"Nothing applied."})),
        ("command_end", json!({"id": "one", "exit_code": null})),
        ("reply_delta", json!({"answer_id": 1, "text": "After"})),
        ("idle", json!({"answer_id": 1})),
    ].into_iter().enumerate() {
        state.apply(line(Mode::Agent, (i + 1) as u64, kind, fields));
    }
    let answer = &state.turns[0].answer;
    assert_eq!(
        answer.unassigned_fix.as_ref().unwrap().rows[0].status,
        FixStatus::Result {
            outcome: FixResult::Changed,
            sentence: "Nothing applied.".into(),
            part_sentence: None,
        }
    );
    assert!(
        matches!(&answer.parts[1], AnswerPart::Command(command) if command.status == CommandStatus::Ended { exit_code: None })
    );
    assert_eq!(
        &answer.parts[2],
        &AnswerPart::Text {
            markdown: "After".into(),
            closed: true
        }
    );
}

#[test]
fn doctor_talk_protects_an_approved_fix_until_its_command_ends() {
    play(
        "question",
        vec![(2, consent(true)), (3, ask())],
        |seq, state| {
            assert_eq!(
                state.approved_fix_unfinished(),
                (11..32).contains(&seq),
                "stream line {seq}"
            );
        },
    );
}

#[test]
fn doctor_talk_remembers_that_a_nested_fix_started_without_a_confirmation_result() {
    let mut state = AgentState::default();
    for (i, (kind, fields, protected)) in [
        ("command_start", json!({"answer_id": 1, "id": "repair", "command": "ck doctor", "is_fix": true}), false),
        ("fix_started", json!({"command_id": "unrelated", "key": "vault/fixture"}), false),
        ("fix_started", json!({"command_id": "repair", "key": "vault/fixture"}), true),
        ("fix_result", json!({"command_id": "repair", "key": "vault/fixture", "outcome": "fixed", "sentence": "Fixed."}), true),
        ("command_end", json!({"id": "unrelated", "exit_code": 0}), true),
        ("command_end", json!({"id": "repair", "exit_code": 0}), false),
    ].into_iter().enumerate() {
        state.apply(line(Mode::Agent, (i + 1) as u64, kind, fields));
        assert_eq!(state.approved_fix_unfinished(), protected, "{kind} on line {}", i + 1);
    }
}
