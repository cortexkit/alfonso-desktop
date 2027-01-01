use super::*;
use crate::wire::consent::{AnswerRequests, Answered, card, classified_answer, request};
use serde_json::json;
use std::{cell::RefCell, future::ready, sync::Arc};

const NOW: i64 = 1_800_000_000_000;
const CASES: &str = fixture!("sandbox-escape-v1/cases.json");
const DEVELOPMENT: &str = fixture!("sandbox-escape-v1/development.json");

fn vectors(file: &str) -> Value {
    serde_json::from_str(file).unwrap()
}

fn desktop() -> Value {
    vectors(CASES)["desktop-get"]["reply"]["result"].clone()
}

/// The note that Cingulate serves under a command is read as it is. A card
/// whose note can't be shown isn't read at all, because the note says that the
/// card leaves something out.
#[test]
fn sandbox_escape_reads_the_note_under_a_command() {
    let cases = vectors(fixture!("sandbox-escape-v1/partly-read.json"));
    let served = cases["desktop-get"]["reply"]["result"].clone();
    let note = |record: &Value| card(record).map(|card| card.sandbox_escape.unwrap().note);
    assert_eq!(
        note(&served).unwrap().as_deref(),
        served["commandNote"].as_str()
    );
    assert!(card(&served).unwrap().sandbox_escape.unwrap().faithful());
    assert_eq!(note(&desktop()).unwrap(), None);
    let too_long = "a".repeat(LONGEST_NOTE + 1);
    for wrong in [
        json!(null),
        json!(7),
        json!(" "),
        json!("Two\nlines"),
        json!(too_long),
    ] {
        let mut record = served.clone();
        record["commandNote"] = wrong.clone();
        assert!(note(&record).is_err(), "{wrong}");
    }
}

#[test]
fn sandbox_escape_reads_both_fixture_books() {
    let refusals = [
        ("answer-at-expiry", "elicitation_expired"),
        ("control-character", "elicitation_invalid_request"),
        (
            "desktop-answer-refused",
            "elicitation_sandbox_escape_approval_required",
        ),
        ("head-answer-refused", "elicitation_operator_required"),
        ("long-command", "elicitation_invalid_request"),
        ("long-expiry", "elicitation_invalid_request"),
        ("missing-agent-stamp", "elicitation_requester_refused"),
        ("relative-cwd", "elicitation_invalid_request"),
        ("text-direction", "elicitation_invalid_request"),
        ("unknown-key", "elicitation_invalid_request"),
        ("unsupported-get", "elicitation_not_found"),
        ("unverified-run-once-refused", "peer_build_not_production"),
        ("wrong-filer", "elicitation_requester_refused"),
    ];
    for (book, count) in [(CASES, 22), (DEVELOPMENT, 2)] {
        let book = vectors(book);
        let cases = book.as_object().unwrap();
        assert_eq!(cases.len(), count);
        for (name, case) in cases {
            let reply = &case["reply"];
            let result = &reply["result"];
            let method = case["method"].as_str().unwrap();
            if let Some((_, code)) = refusals.iter().find(|(key, _)| key == name) {
                assert_eq!(reply["error"]["code"], *code, "{name}");
                if *code == "elicitation_invalid_request" {
                    let request =
                        serde_json::from_value::<Request>(case["params"]["sandbox_escape"].clone());
                    assert!(!request.is_ok_and(|request| request.valid()), "{name}");
                }
                if *code == "peer_build_not_production" {
                    assert!(
                        matches!(
                            classified_answer(&serde_json::to_vec(reply).unwrap()),
                            AnswerDelivery::CommandNotHere
                        ),
                        "{name}"
                    );
                }
                continue;
            }
            match method {
                "consent.get" => {
                    let decoded = card(reply).unwrap();
                    assert_eq!(decoded, card(result).unwrap());
                    assert_eq!(decoded.state, "pending", "{name}");
                    assert_eq!(decoded.requester, "Agent Foundational Toolkit", "{name}");
                    assert_eq!(decoded.subject.as_deref(), Some("Lark"));
                    assert!(decoded.sandbox_escape.unwrap().faithful());
                }
                "consent.answer" => {
                    assert!(
                        matches!(
                            classified_answer(&serde_json::to_vec(reply).unwrap()),
                            AnswerDelivery::Settled(Answered::Taken)
                        ),
                        "{name}"
                    );
                    let decoded = card(&result["elicitation"]).unwrap();
                    assert_eq!(decoded.state, "answered", "{name}");
                    assert_eq!(
                        result["elicitation"]["answeredChoiceId"],
                        case["params"]["choiceId"]
                    );
                }
                "consent.request" => {
                    assert_eq!(result["elicitation_id"], "el_1", "{name}");
                    let request: Request =
                        serde_json::from_value(case["params"]["sandbox_escape"].clone()).unwrap();
                    assert!(request.valid(), "{name}");
                }
                "consent.report_execution" | "consent.withdraw" | "consent.await" => {
                    // These replies go to the agent that filed the card, so they
                    // carry the request's original snake_case fields, not the
                    // camelCase copy the person's app reads.
                    let request: Request =
                        serde_json::from_value(result["sandbox_escape"].clone()).unwrap();
                    assert!(request.valid(), "{name}");
                    let (id, state) = match method {
                        "consent.report_execution" => ("el_1", "answered"),
                        "consent.withdraw" => ("el_3", "withdrawn"),
                        _ => ("el_4", "expired"),
                    };
                    assert_eq!(result["elicitation_id"], id);
                    assert_eq!(result["state"], state);
                }
                _ => panic!("uncovered fixture {name}: {method}"),
            }
        }
    }
}

#[test]
fn sandbox_escape_reads_the_served_prompt() {
    assert_eq!(
        card(&desktop()).unwrap().prompt,
        "Runs outside the standard sandbox, with full access to your logins and files."
    );
}

#[test]
fn sandbox_escape_reads_strictly_and_never_uses_the_ordinary_answer() {
    let mut missing = desktop();
    missing.as_object_mut().unwrap().remove("sandboxEscape");
    assert!(card(&missing).is_err());
    let mut bad = desktop();
    bad["sandboxEscape"]["background"] = json!("false");
    assert!(card(&bad).is_err());
    let mut bad = desktop();
    bad["sandboxEscape"]["extra"] = json!(true);
    assert!(card(&bad).is_err());
    let mut bad = desktop();
    bad["options"][0]["effect"] = json!("decline");
    assert!(card(&bad).is_err());
    let mut bad = desktop();
    bad["expiresAtMs"] = Value::Null;
    assert!(card(&bad).is_err());

    let decoded = card(&desktop()).unwrap();
    assert!(AnswerRequest::new(&decoded, "run_once", vec![]).is_err());
    assert!(AnswerRequest::new(&decoded, "decline", vec![]).is_err());
    assert!(list_features().contains(&FEATURE));
    for choice in [Choice::RunOnce, Choice::Decline] {
        let ask = AnswerRequest::command(
            &decoded,
            choice,
            false,
            true,
            NOW,
            &AnswerRequests::default(),
        )
        .unwrap();
        let (_, _, bytes) = request(
            Op::ConsentAnswer,
            &json!({
                "choiceId": choice.id(),
                "clientFeatures": ["option-group", FEATURE],
                "elicitationId": "el_1",
            }),
        );
        assert_eq!(ask.body(), bytes);
        assert_eq!(ask.checks_command(), choice == Choice::RunOnce);
    }
}

/// The card comes from the computer the command runs on, whatever this one is.
#[test]
fn sandbox_escape_takes_a_windows_computers_paths_as_they_are() {
    for (cwd, shell) in [
        ("C:\\Users\\ada\\garden", "C:\\Windows\\System32\\cmd.exe"),
        (
            "\\\\server\\share\\garden",
            "C:/Program Files/Git/bin/bash.exe",
        ),
    ] {
        let mut record = desktop();
        record["sandboxEscape"]["cwd"] = json!(cwd);
        record["sandboxEscape"]["shell"] = json!(shell);
        assert!(card(&record).is_ok(), "{cwd}");
    }
    for cwd in ["garden", "C:garden", "\\garden", "C:\\gar\0den"] {
        let mut record = desktop();
        record["sandboxEscape"]["cwd"] = json!(cwd);
        assert!(card(&record).is_err(), "{cwd:?}");
    }
}

/// Approvals' own recordings of cards from a Windows computer, as the app on
/// that computer and one paired with it get them.
#[test]
fn a_windows_computers_cards_read_and_name_their_paths_whole() {
    let command = vectors(fixture!("windows-paths-v1.2/sandbox-escape.json"));
    for (file, path) in [
        (command.clone(), None),
        (
            vectors(fixture!("windows-paths-v1.2/tool-read.json")),
            Some("C:\\"),
        ),
        (
            vectors(fixture!("windows-paths-v1.2/tool-write.json")),
            Some("\\\\server\\share\\folder\\a.txt"),
        ),
        (
            vectors(fixture!("windows-paths-v1.2/tool-exec.json")),
            Some("C:\\"),
        ),
    ] {
        for app in ["local_desktop", "phone"] {
            let read = card(&file[app]["get"]["reply"]["result"]).unwrap();
            assert!(path.is_none_or(|path| {
                read.facts.iter().any(|(_, value)| value.starts_with(path))
            }));
        }
    }
    // A permission for a whole folder says so in words, not as a pattern.
    let folders = vectors(fixture!("windows-paths-v1.2/covered-folders.json"));
    for file in folders.as_object().unwrap().values() {
        let read = card(&file["get"]["reply"]["result"]).unwrap();
        let mut facts = read.facts.iter();
        assert!(facts.any(|(label, value)| label == "Covers" && value.starts_with("C:\\")));
    }
    // Its button names the folder, in the words served with the choice.
    let folder = card(&folders["folder"]["get"]["reply"]["result"]).unwrap();
    assert!(format!("{folder:?}").contains("Always allow changes in garden"));
    let read = card(&command["local_desktop"]["get"]["reply"]["result"]).unwrap();
    let ask = AnswerRequest::command(
        &read,
        Choice::RunOnce,
        false,
        true,
        1,
        &AnswerRequests::default(),
    )
    .unwrap();
    let body: Value = serde_json::from_slice(ask.body()).unwrap();
    assert_eq!(body["params"]["choiceId"], "run_once");
}

#[test]
fn sandbox_escape_marks_the_text_and_only_offers_safe_answers() {
    let normal = card(&desktop()).unwrap();
    let escape = normal.sandbox_escape.as_ref().unwrap();
    assert_eq!(escape.command.len(), 2);
    assert_eq!(
        escape.command[0]
            .0
            .iter()
            .map(|t| t.text.as_str())
            .collect::<String>(),
        "  printf '%s\\n' 'Garden inventory'"
    );
    assert_eq!(escape.command[1].0[0].mark, Mark::Tab);
    assert_eq!(
        escape.command[1]
            .0
            .iter()
            .rev()
            .take(2)
            .map(|t| t.mark)
            .collect::<Vec<_>>(),
        [Mark::TrailingSpace; 2]
    );
    for choice in [Choice::RunOnce, Choice::Decline] {
        assert!(offers(&normal, choice, true, NOW));
        assert!(!offers(&normal, choice, true, NOW + 600_000));
        assert!(!offers(&normal, choice, false, NOW + 600_000));
    }
    assert!(!offers(&normal, Choice::RunOnce, false, NOW));
    assert!(offers(&normal, Choice::Decline, false, NOW));

    let mut record = desktop();
    record["sandboxEscape"]["command"] = json!("printf 'exаmple\u{200b}'\n\n");
    let marked = card(&record).unwrap();
    let escape = marked.sandbox_escape.as_ref().unwrap();
    assert_eq!(
        escape.command.len(),
        3,
        "keep empty lines, including a final empty line"
    );
    assert!(escape.command[0].0.contains(&Token {
        text: "а".into(),
        mark: Mark::Underline
    }));
    assert!(escape.command[0].0.contains(&Token {
        text: "⟨U+200B⟩".into(),
        mark: Mark::CodePoint
    }));
    assert!(!offers(&marked, Choice::RunOnce, true, NOW));
    assert!(offers(&marked, Choice::Decline, true, NOW));
    assert_eq!(
        escape.lookalikes(false),
        Some("Underlined characters can look like other characters.")
    );

    record["sandboxEscape"]["command"] = json!("printf 'exаmple'");
    let visible = card(&record).unwrap();
    assert!(offers(&visible, Choice::RunOnce, true, NOW));
    assert!(
        visible
            .sandbox_escape
            .unwrap()
            .lookalikes(true)
            .unwrap()
            .ends_with("press Run once.")
    );
    record["sandboxEscape"]["shell"] = json!("/bin/s\u{200b}h");
    assert!(!offers(&card(&record).unwrap(), Choice::RunOnce, true, NOW));
}

#[test]
fn sandbox_escape_marks_invisible_and_unattached_scalars() {
    for ch in [
        '\u{200b}', '\u{fe0f}', '\u{fdd0}', '\u{2800}', '\0', '\u{0600}', '\u{2028}', '\u{2029}',
        '\u{e000}', '\u{0378}', '\u{00a0}', '\u{0301}',
    ] {
        assert_eq!(
            CodeLine::read(&ch.to_string(), false).0,
            [Token {
                text: format!("⟨U+{:04X}⟩", u32::from(ch)),
                mark: Mark::CodePoint
            }]
        );
    }
    assert_eq!(
        CodeLine::read("e\u{0301}\u{0308}\u{0300}", true).0,
        [
            Token {
                text: "e\u{0301}\u{0308}".into(),
                mark: Mark::Underline
            },
            Token {
                text: "⟨U+0300⟩".into(),
                mark: Mark::CodePoint
            },
        ]
    );
}

#[tokio::test]
async fn sandbox_escape_reread_refuses_a_changed_card() {
    let reviewed = card(&desktop()).unwrap();
    let attempt = AnswerRequest::command(
        &reviewed,
        Choice::RunOnce,
        false,
        true,
        NOW,
        &AnswerRequests::default(),
    )
    .unwrap();
    let mut changed = desktop();
    changed["sandboxEscape"]["command"] = json!("printf 'something else'");
    let changed = card(&changed).unwrap();
    let mut sent = 0;
    let outcome = after_check(
        &attempt,
        || ready(Ok(changed.clone())),
        || NOW,
        || {
            sent += 1;
            ready(AnswerDelivery::Settled(Answered::Taken))
        },
    )
    .await;
    assert_eq!(sent, 0, "a changed card must not dispatch the answer");
    assert!(matches!(outcome, AnswerDelivery::CommandChanged(card) if *card == changed));
}

#[tokio::test]
async fn sandbox_escape_does_not_resend_without_an_explicit_retry() {
    let reviewed = card(&desktop()).unwrap();
    let mut kept = AnswerRequests::default();
    let first =
        AnswerRequest::command(&reviewed, Choice::RunOnce, false, true, NOW, &kept).unwrap();
    let events = RefCell::new(Vec::new());
    let sent_once = |request| {
        after_check(
            request,
            || {
                events.borrow_mut().push("read");
                ready(Ok(reviewed.clone()))
            },
            || NOW,
            || {
                events.borrow_mut().push("send");
                ready(AnswerDelivery::Uncertain("lost reply".into()))
            },
        )
    };
    assert!(matches!(
        sent_once(&first).await,
        AnswerDelivery::Uncertain(_)
    ));
    kept.keep(&reviewed, first.clone()).unwrap();
    kept.retain_pending(&[(reviewed.id.clone(), reviewed.clone())].into());
    assert_eq!(*events.borrow(), ["read", "send"]);
    let retry =
        AnswerRequest::command(&reviewed, Choice::RunOnce, false, true, NOW, &kept).unwrap();
    assert!(
        Arc::ptr_eq(&first, &retry),
        "the retry must reuse precisely the frozen request"
    );
    assert!(matches!(
        sent_once(&retry).await,
        AnswerDelivery::Uncertain(_)
    ));
    assert_eq!(*events.borrow(), ["read", "send", "read", "send"]);
}
