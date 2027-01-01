use super::*;
use crate::doctor::{Mode, decode_line};
use serde_json::Value;

const DRAFT: &str = "The next question";
const QUESTION: &str = "What does the check say?";

struct Sample {
    name: &'static str,
    out: &'static str,
    input: &'static str,
    /// Pairs of snapshots show what an event did and what the following send did.
    changes: &'static [&'static str],
    sends_after: &'static [usize],
}

macro_rules! sample {
    ($name:literal, $sends:expr, $changes:expr) => {
        Sample {
            name: $name,
            out: include_str!(concat!(
                "../../../../../../fixtures/ck-doctor-stream-v1/agent/",
                $name,
                ".stdout.jsonl"
            )),
            input: include_str!(concat!(
                "../../../../../../fixtures/ck-doctor-stream-v1/agent/",
                $name,
                ".stdin.jsonl"
            )),
            changes: $changes,
            sends_after: $sends,
        }
    };
}

const SAMPLES: &[Sample] = &[
    sample!(
        "setup",
        &[2, 5],
        &[
            "waiting/none",
            "setup/off setup",
            "setting-up/off setup-progress",
            "setting-up/off setup-progress",
            "waiting/off",
            "consent/off consent",
            "waiting/off",
            "ready/send",
            "ended/off ended",
        ]
    ),
    sample!(
        "api-key",
        &[2, 4, 6, 7],
        &[
            "waiting/none",
            "signin/off signin",
            "waiting/off",
            "signin/off key-refused",
            "signin/off key-refused",
            "waiting/off",
            "waiting/off",
            "consent/off consent",
            "waiting/off",
            "ready/send",
            "answering/held question",
            "answering/held question +The fixture echoed ",
            "answering/held question +The fixture echoed [redacted]",
            "answering/held question =The fixture echoed [redacted]",
            "ready/send question =The fixture echoed [redacted]",
            "ended/off question =The fixture echoed [redacted] ended",
        ]
    ),
    sample!(
        "consent-declined",
        &[2],
        &[
            "waiting/none",
            "consent/off consent",
            "waiting/off",
            "ended/off declined",
        ]
    ),
    sample!(
        "question",
        &[2, 3],
        &[
            "waiting/none",
            "consent/off consent",
            "waiting/off",
            "ready/send",
            "answering/held question",
            "answering/held question +The local check is complete.",
            "answering/held question =The local check is complete.",
            "answering/held question =The local check is complete. status:Running…",
            "answering/held question =The local check is complete. status:Done",
            "answering/held question =The local check is complete. status:Done repair:Running…",
            "answering/held question =The local check is complete. status:Done repair:Running…",
            if cfg!(target_os = "linux") {
                "answering/held question =The local check is complete. status:Done repair:Waiting for you to verify it’s you… If you don’t see its window, look behind this one."
            } else {
                "answering/held question =The local check is complete. status:Done repair:Waiting for you to verify it\u{2019}s you"
            },
            "answering/held question =The local check is complete. status:Done repair:Running…",
            "answering/held question =The local check is complete. status:Done repair:Running…",
            "answering/held question =The local check is complete. status:Done repair:Running…",
            "answering/held question =The local check is complete. status:Done repair:Done",
            "ready/send question =The local check is complete. status:Done repair:Done",
            "ended/off question =The local check is complete. status:Done repair:Done ended",
        ]
    ),
    sample!(
        "stop-late",
        &[2, 3, 4],
        &[
            "waiting/none",
            "consent/off consent",
            "waiting/off",
            "ready/send",
            "answering/held question",
            "answering/held question +Checking…",
            "answering/held question +Checking…",
            "answering/held question +Checking… A final note after stop.",
            "answering/held question =Checking… A final note after stop.",
            "ready/send question =Checking… A final note after stop.",
            "ended/off question =Checking… A final note after stop. ended",
        ]
    ),
    sample!(
        "busy",
        &[2, 3, 4],
        &[
            "waiting/none",
            "consent/off consent",
            "waiting/off",
            "ready/send",
            "answering/held question",
            "answering/held question +Still checking…",
            "answering/held question +Still checking…",
            "answering/held question +Still checking…",
            "answering/held question =Still checking…",
            "ready/send question =Still checking…",
            "ended/off question =Still checking… ended",
        ]
    ),
    sample!(
        "signin-refused",
        &[2, 3],
        &[
            "waiting/none",
            "consent/off consent",
            "waiting/off",
            "ready/send",
            "answering/held question",
            "ready/send question",
            "signin/off question provider-refused",
            "ended/off question ended",
        ]
    ),
    sample!(
        "provider-error",
        &[2, 3],
        &[
            "waiting/none",
            "consent/off consent",
            "waiting/off",
            "ready/send",
            "answering/held question",
            "ready/send question",
            "waiting/typing question error",
            "ready/send question error",
            "ended/off question error ended",
        ]
    ),
];

fn stage(step: &AgentStep) -> &'static str {
    match step {
        AgentStep::Waiting => "waiting",
        AgentStep::NeedsSetup { .. } => "setup",
        AgentStep::SettingUp { .. } => "setting-up",
        AgentStep::NeedsSignin(_) => "signin",
        AgentStep::NeedsConsent(_) => "consent",
        AgentStep::Ready => "ready",
        AgentStep::Answering => "answering",
        AgentStep::Ended => "ended",
    }
}

fn snapshot(talk: &Talk) -> String {
    let column = talk.column();
    let composer = column.composer(DRAFT);
    let box_words = match (composer.typing, composer.button) {
        (false, Button::Neither) => "none",
        (false, Button::Send(SendState::Off)) => "off",
        (true, Button::Send(SendState::Off)) => "typing",
        (true, Button::Send(SendState::Ready)) => "send",
        (
            true,
            Button::Stop {
                next: SendState::Held,
            },
        ) => "held",
        _ => panic!("unexpected composer: {composer:?}"),
    };
    let mut result = format!("{}/{box_words}", stage(talk.step()));
    for row in &column.entries {
        result.push(' ');
        result.push_str(&match row {
            Entry::Question(words) => {
                assert_eq!(words, QUESTION);
                "question".into()
            }
            Entry::Text { markdown, writing } => {
                format!("{}{markdown}", if *writing { '+' } else { '=' })
            }
            Entry::Command { command, ending } => {
                let name = if command == "ck module status vault" {
                    "status"
                } else {
                    assert!(command.starts_with("ck doctor --fix --json --stream --only vault/fixture@sha256:"));
                    "repair"
                };
                format!("{name}:{}", ending.words())
            }
            Entry::Error(words) => {
                assert_eq!(words, "The provider could not answer this question.");
                "error".into()
            }
            Entry::Card(Card::Setup { size, progress }) => {
                assert!(size.is_none());
                if let Some(progress) = progress {
                    assert_eq!(progress.words, "Setting it up…");
                    assert!(progress.fraction.is_none());
                    "setup-progress".into()
                } else {
                    "setup".into()
                }
            }
            Entry::Card(Card::Signin { command, providers, refusal }) => {
                assert_eq!(command, "ck doctor --agent");
                assert!(providers.iter().map(|p| p.name.as_str()).eq(["Anthropic", "OpenAI"]));
                match refusal.as_deref() {
                    None => "signin",
                    Some("Pi did not accept that API key.") => "key-refused",
                    Some("The provider refused the rescue sign-in.") => "provider-refused",
                    _ => panic!("unexpected sign-in state"),
                }.into()
            }
            Entry::Card(Card::Consent { destination, preview }) => {
                assert_eq!(destination, "That text goes to OpenAI, the provider you signed in with. Nothing is sent until you start.");
                assert_eq!(preview.limit(), 76);
                assert_eq!(column.caption.as_deref(), Some("fixture-model · OpenAI"));
                "consent".into()
            }
            Entry::Card(Card::Ended { declined: true }) => "declined".into(),
            Entry::Card(Card::Ended { declined: false }) => "ended".into(),
        });
    }
    result
}

fn send(talk: &mut Talk, json: &str) -> bool {
    let v: Value = serde_json::from_str(json).unwrap();
    let input = match v["type"].as_str().unwrap() {
        "setup" => AgentInput::Setup,
        "api_key" => AgentInput::ApiKey {
            provider: v["provider"].as_str().unwrap(),
            key: crate::doctor::inputs::ApiKey::new(v["key"].as_str().unwrap().into()),
        },
        "consent" => AgentInput::Consent {
            accept: v["accept"].as_bool().unwrap(),
        },
        "ask" => AgentInput::Ask {
            text: v["text"].as_str().unwrap(),
        },
        "stop" => AgentInput::Stop,
        _ => panic!("unknown input in recording"),
    };
    talk.record_sent(&input)
}

fn replay(sample: &Sample, limit: usize, mut inspect: impl FnMut(usize, &Talk)) -> Talk {
    let mut talk = Talk::default();
    let mut inputs = sample.input.lines();
    for (i, line) in sample.out.lines().take(limit).enumerate() {
        let n = i + 1;
        talk.apply(decode_line(Mode::Agent, line.as_bytes()));
        inspect(n, &talk);
        if sample.sends_after.contains(&n) {
            let before = talk.column();
            assert_eq!(
                send(&mut talk, inputs.next().unwrap()),
                !(sample.name == "busy" && n == 4)
            );
            if sample.name == "busy" && n == 4 {
                assert_eq!(talk.column(), before);
            }
            inspect(n, &talk);
        }
    }
    talk
}

#[test]
fn doctor_talk_replays_every_sample_transition() {
    for sample in SAMPLES {
        let mut changes = sample.changes.iter();
        let lines: Vec<_> = sample.out.lines().collect();
        let mut expected = "";
        replay(sample, usize::MAX, |line, talk| {
            // The check after a fix belongs to the findings, not the talk.
            if !lines[line - 1].contains(r#""phase":"after""#) {
                expected = changes.next().unwrap();
            }
            assert_eq!(snapshot(talk), expected, "{} line {line}", sample.name);
        });
        assert_eq!(
            changes.next(),
            None,
            "{} had leftover snapshots",
            sample.name
        );
    }
}

#[test]
fn doctor_talk_can_end_at_every_sample_prefix() {
    for sample in SAMPLES {
        for limit in 0..=sample.out.lines().count() {
            let mut talk = replay(sample, limit, |_, _| {});
            talk.process_ended(None);
            assert_eq!(talk.step(), &AgentStep::Ended);
            assert_eq!(
                talk.column().composer(DRAFT),
                Composer {
                    typing: false,
                    button: Button::Send(SendState::Off),
                }
            );
            assert!(!talk.allows(&AgentInput::Stop));
            assert!(!talk.allows(&AgentInput::Ask { text: DRAFT }));
        }
    }
}

#[test]
fn doctor_talk_ignores_the_busy_probe_on_screen() {
    let sample = &SAMPLES.iter().find(|sample| sample.name == "busy").unwrap();
    let mut with = replay(sample, 4, |_, _| {});
    let mut without = with.clone();
    for (i, line) in sample.out.lines().skip(4).enumerate() {
        with.apply(decode_line(Mode::Agent, line.as_bytes()));
        if i != 0 {
            without.apply(decode_line(Mode::Agent, line.as_bytes()));
        }
        assert_eq!(with.column(), without.column());
    }
}

#[test]
fn doctor_talk_names_exact_writes_without_a_key() {
    let secret = "key-does-not-go-in-an-operation-or-a-label";
    let key = AgentInput::ApiKey {
        provider: "openai",
        key: crate::doctor::inputs::ApiKey::new(secret.into()),
    };
    let sample = SAMPLES
        .iter()
        .find(|sample| sample.name == "api-key")
        .unwrap();
    let mut talk = Talk::default();
    for line in sample.out.lines().take(2) {
        talk.apply(decode_line(Mode::Agent, line.as_bytes()));
    }
    assert!(talk.allows(&key));
    let line = stdin_line(&key).unwrap();
    assert!(
        std::str::from_utf8(line.as_bytes())
            .unwrap()
            .contains(secret)
    );
    let op = operation("open-4", &key);
    assert_eq!(
        (op.kind, op.target.as_str(), op.choice.as_str()),
        ("doctor.api_key", "open-4", "openai")
    );
    let card = talk.column();
    let spoken: Vec<_> = card.entries.iter().map(Entry::spoken).collect();
    assert!(talk.record_sent(&key));
    assert!(!format!("{talk:?} {card:?} {spoken:?} {key:?} {line:?} {op:?}").contains(secret));
    for (input, kind, choice) in [
        (AgentInput::Setup, "doctor.setup", "setup"),
        (
            AgentInput::Consent { accept: true },
            "doctor.consent",
            "start",
        ),
        (
            AgentInput::Consent { accept: false },
            "doctor.consent",
            "not now",
        ),
        (AgentInput::Ask { text: DRAFT }, "doctor.ask", DRAFT),
        (AgentInput::Stop, "doctor.stop", "stop"),
    ] {
        assert_eq!(
            operation("open-4", &input),
            Operation {
                kind,
                target: "open-4".into(),
                choice: choice.into(),
            }
        );
    }
}

#[test]
fn doctor_talk_suggestions_fit_the_check_and_stop_after_first_question() {
    let sample = SAMPLES
        .iter()
        .find(|sample| sample.name == "setup")
        .unwrap();
    let mut talk = replay(sample, 6, |_, _| {});
    let from = CalledFrom::RefusedMessage {
        alfonso: "Stella".into(),
        at: Some("00:00".into()),
    };
    assert_eq!(
        talk.column().suggestions(2, &from),
        [
            "What is wrong with this computer?",
            "What should I do first?",
            "Why was my message to Stella refused?",
        ]
    );
    assert_eq!(
        talk.column().suggestions(0, &CalledFrom::CantReach),
        ["Why can’t Alfonso reach CortexKit?"]
    );
    assert_eq!(
        talk.column().suggestions(1, &CalledFrom::CommandList),
        ["What is wrong with this computer?"]
    );
    assert!(
        talk.column()
            .suggestions(0, &CalledFrom::CommandList)
            .is_empty()
    );
    assert_eq!(
        talk.column().controls(3, ""),
        [
            Control::Suggestion(0),
            Control::Suggestion(1),
            Control::Suggestion(2),
            Control::Message,
        ]
    );
    assert!(talk.record_sent(&AgentInput::Ask { text: QUESTION }));
    talk.apply(decode_line(
        Mode::Agent,
        br#"{"schema":"ck.doctor.event/v1","seq":7,"type":"idle","answer_id":1}"#,
    ));
    assert!(talk.column().suggestions(2, &from).is_empty());
}

#[test]
fn doctor_talk_formats_sizes_and_keeps_streaming_label_stable() {
    assert_eq!(
        progress(Some(2_300_000), Some(48_000_000)).words,
        "Downloading… 2.3 of 48 MB"
    );
    assert_eq!(provider_name("anthropic"), "Anthropic");
    assert_eq!(provider_name("openai"), "OpenAI");
    assert_eq!(provider_name("openai-codex"), "OpenAI");
    assert_eq!(provider_name("github-copilot"), "GitHub Copilot");
    assert_eq!(provider_name("another-provider"), "another-provider");
    let sample = SAMPLES
        .iter()
        .find(|sample| sample.name == "stop-late")
        .unwrap();
    let label = |n| replay(sample, n, |_, _| {}).column().entries[1].spoken();
    assert_eq!(label(4), "The doctor is writing");
    assert_eq!(label(5), label(4));
    assert_eq!(label(6), "The doctor’s answer");
}
