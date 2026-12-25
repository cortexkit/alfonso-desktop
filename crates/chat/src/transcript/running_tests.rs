//! The running call Chat Views names, through this app's transcript reader:
//! the reads that ask for it, the answers that carry it, and how a
//! transcript holds it. The answers are Occipital's recorded
//! `phone-reader-running-v1` and `-v2` sets, byte for byte.

use super::through::{apply_claimed, send_facts};
use super::*;
use serde_json::json;
use tokio::sync::mpsc;

macro_rules! v1 {
    ($file:literal) => {
        &include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/phone-reader-running-v1/",
            $file
        ))[..]
    };
}

macro_rules! v2 {
    ($file:literal) => {
        &include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/phone-reader-running-v2/",
            $file
        ))[..]
    };
}

const BASH_KEY: &str = "82c9029684600d3b96c5b2f17583d10b:14";
const BASH_PIN: &str =
    "tp2:bash:fece043c76d6486032df9f269966407e71193edcbcfd98012d037f2aee526eb4:2";
const READ_KEY: &str = "82c9029684600d3b96c5b2f17583d10b:15";
const SIMPLE_VERSION: &str = "history:1:incarnation:04b5538f05a483166012d9d5bd71eea4:simple:3";

fn bash() -> Running {
    Running {
        call_key: BASH_KEY.into(),
        tool: "bash".into(),
        pin: Some(BASH_PIN.into()),
        started_at_ms: Some(1_796_901_958_469),
    }
}

/// The `read` call the v2 set starts while `bash` runs: a key and a tool,
/// no pin.
fn read() -> Running {
    Running {
        call_key: READ_KEY.into(),
        tool: "read".into(),
        pin: None,
        started_at_ms: Some(1_796_901_958_472),
    }
}

fn key() -> Key {
    ("broca".into(), "alfonso:head".into())
}

fn verdict(bytes: &[u8]) -> Claimed {
    notice(bytes).expect("the recorded notice reads")
}

#[test]
fn each_recorded_answer_names_the_newest_running_call_or_none() {
    // A page names it while the call runs, and only for a read that asked.
    assert_eq!(
        page(v1!("01-page-before-the-turn.json")).unwrap().running,
        None
    );
    assert_eq!(
        page(v1!("03-page-call-running.json")).unwrap().running,
        Some(bash())
    );
    assert_eq!(
        page(v1!("04-page-without-opt-in.json")).unwrap().running,
        None
    );
    // A watch notice with the session's facts names it, or says none runs.
    let started = verdict(v1!("02-watch-call-started.json"));
    assert_eq!(started.outcome, Outcome::Matched);
    assert_eq!(started.running, Some(Some(bash())));
    let ended = verdict(v1!("06-watch-run-ended.json"));
    assert_eq!(ended.outcome, Outcome::Diverged);
    assert_eq!(ended.running, Some(None));
    // The Simple view's empty page, then its watch's `unchanged` answers:
    // the newest call wins, a call without a pin is still named, and the
    // older call is named again once the newer ends.
    let empty = page(v2!("01-simple-page-before-the-turn.json")).unwrap();
    assert_eq!((empty.messages.len(), empty.running), (0, None));
    let expected = [
        (v2!("02-simple-watch-bash-running.json"), Some(bash())),
        (
            v2!("03-simple-watch-newer-call-without-pin.json"),
            Some(read()),
        ),
        (v2!("06-simple-watch-older-call-again.json"), Some(bash())),
        (v2!("07-simple-watch-run-ended.json"), None),
    ];
    for (bytes, running) in expected {
        let answer = verdict(bytes);
        assert_eq!(answer.outcome, Outcome::Unchanged);
        assert_eq!(answer.running, Some(running));
        assert_eq!(answer.version.as_deref(), Some(SIMPLE_VERSION));
        assert!(answer.new_turns.is_empty() && answer.resync.is_none());
    }
    let over = verdict(v2!("07-simple-watch-run-ended.json"));
    assert_eq!(over.last_run.unwrap().state, "completed");
    assert_eq!(over.activity, Some(Activity::Idle));
    assert_eq!(
        page(v2!("04-simple-page-two-running.json"))
            .unwrap()
            .running,
        Some(read())
    );
    // A newest page read whose activity token still matched: the session's
    // facts alone, naming the newer call.
    let token = claim_reply(v2!("05-page-unchanged-token-running.json")).unwrap();
    assert_eq!(token.outcome, Outcome::Unchanged);
    assert_eq!(token.running, Some(Some(read())));
    assert_eq!(token.activity, Some(Activity::Busy));
    // A call without a key or a tool is never named.
    for nameless in [
        json!({"tool": "bash"}),
        json!({"callKey": "k"}),
        json!({"callKey": "", "tool": "bash"}),
    ] {
        assert_eq!(Running::of(&nameless), None);
    }
}

#[test]
fn an_unchanged_answer_is_applied_only_to_the_claim_it_answers() {
    // The empty page's claim: the recorded answers name its version.
    let sent = empty_claim(SIMPLE_VERSION);
    let answer = verdict(v2!("02-simple-watch-bash-running.json"));
    assert!(running::answers_claim(&answer, &sent, SIMPLE_VERSION));
    let other = "history:2:incarnation:04b5538f05a483166012d9d5bd71eea4:simple:3";
    assert!(!running::answers_claim(&answer, &empty_claim(other), other));
    // An answer that names no version can't be told from an answer to
    // another claim.
    let token = claim_reply(v2!("05-page-unchanged-token-running.json")).unwrap();
    assert!(!running::answers_claim(&token, &sent, SIMPLE_VERSION));

    // Messages held under the full view's version: the Simple watch's
    // answer is to another claim, so nothing of it is applied.
    let full = page(v1!("03-page-call-running.json")).unwrap();
    let held = Held::from_page(&full).unwrap();
    let (tx, mut rx) = mpsc::unbounded_channel();
    assert!(held.after(&answer).is_none());
    assert!(apply_claimed(&held, &answer, &tx).is_none());
    assert!(
        rx.try_recv().is_err(),
        "an answer to another claim sent an update"
    );

    // The same facts, answering the claim held: they are applied, and the
    // claim stands as it was, so nothing replaces it or the messages.
    let mut body: Value =
        serde_json::from_slice(v2!("05-page-unchanged-token-running.json")).unwrap();
    let facts = body["result"].take();
    let mut answering = facts.clone();
    answering["answers"] = held.claim();
    answering["version"] = json!(held.version);
    let answering =
        claim_reply(&serde_json::to_vec(&json!({"result": answering})).unwrap()).unwrap();
    assert_eq!(apply_claimed(&held, &answering, &tx), Some(held.clone()));
    let mut sent_updates = Vec::new();
    while let Ok(update) = rx.try_recv() {
        sent_updates.push(update);
    }
    assert!(
        sent_updates
            .iter()
            .any(|update| matches!(update, Update::Running(Some(call)) if *call == read()))
    );
    assert!(sent_updates.iter().all(|update| !matches!(
        update,
        Update::Held(_) | Update::Turns(_) | Update::Rewritten(_) | Update::Replaced(..)
    )));
    // An answer that repeats a claim member this app didn't send isn't.
    let mut wrong = facts;
    wrong["answers"] = held.claim();
    wrong["answers"]["sinceMessageId"] = json!("g36f138e5b9afc1e4.7");
    wrong["version"] = json!(held.version);
    let wrong = claim_reply(&serde_json::to_vec(&json!({"result": wrong})).unwrap()).unwrap();
    assert!(held.after(&wrong).is_none());
}

/// Applies every update `tx` was sent to `key`'s transcript in `all`.
fn land(all: &mut Transcripts, rx: &mut mpsc::UnboundedReceiver<Update>) {
    while let Ok(update) = rx.try_recv() {
        all.apply_test(&key(), update);
    }
}

#[test]
fn facts_alone_move_the_running_call_and_keep_the_messages_page_and_claim() {
    let mut all = Transcripts::default();
    let full = page(v1!("03-page-call-running.json")).unwrap();
    let held = Held::from_page(&full).unwrap();
    all.apply_test(&key(), Update::Page(full));
    all.apply_test(&key(), Update::Held(Some(held.clone())));
    let chat = |all: &Transcripts| {
        let chat = all.of(&key()).unwrap();
        (
            chat.messages.clone(),
            chat.older.clone(),
            chat.held.clone(),
            chat.state.clone(),
        )
    };
    let before = chat(&all);
    assert_eq!(all.of(&key()).unwrap().running, Some(bash()));
    let (tx, mut rx) = mpsc::unbounded_channel();
    // The token read's facts: the `read` call now runs.
    let facts = claim_reply(v2!("05-page-unchanged-token-running.json")).unwrap();
    send_facts(&facts, &tx);
    land(&mut all, &mut rx);
    assert_eq!(all.of(&key()).unwrap().running, Some(read()));
    assert_eq!(chat(&all), before);
    // The run ends: an answer with the session's facts and no call says
    // none runs, so the next turn starts with none.
    let over = verdict(v2!("07-simple-watch-run-ended.json"));
    send_facts(&over, &tx);
    land(&mut all, &mut rx);
    let transcript = all.of(&key()).unwrap();
    assert_eq!(transcript.running, None);
    assert!(!transcript.in_turn());
    assert_eq!(chat(&all), before);
}
