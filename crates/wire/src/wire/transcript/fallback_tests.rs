//! The fallback round in force on a chat, read from the session's facts in
//! each reply that carries them (Occipital's recorded samples in
//! `fixtures/phone-reader-fallback-round-v2`), and never from a reply, page
//! or saved copy that doesn't.

use super::*;
use crate::wire::request;
use alfonso_chat::transcript::through::apply_claimed;

const SAMPLES: &str = "phone-reader-fallback-round-v2";

fn key() -> Key {
    ("broca".into(), "alfonso:s1".into())
}

fn idle() -> FallbackRound {
    FallbackRound {
        requested: "anthropic/claude-opus-5".into(),
        answered: "anthropic/claude-opus-4-8".into(),
        since_ms: 1_800_000_000_000,
        end: RoundEnd::Idle {
            until_ms: 1_800_000_300_000,
        },
        category: Some("cyber".into()),
        remaining_replies: Some(9),
    }
}

fn json(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap()
}

/// The request the app sends for `op` with `params`, as its wire body.
fn sent(op: Op, params: &Value) -> Value {
    let (_, _, body) = request(op, params);
    serde_json::from_slice(&body).unwrap()
}

/// Each recorded request names the method and the chat the app's own
/// request names: the details read, the newest page and the watch.
#[test]
fn the_recorded_requests_are_the_ones_the_app_sends() {
    let key = key();
    let held = Held::from_page(
        &page(fixture_bytes!(
            "phone-reader-fallback-round-v2/03-newest-page-idle-round.json"
        ))
        .unwrap(),
    )
    .unwrap();
    for (recorded, op, params) in [
        (
            fixture!("phone-reader-fallback-round-v2/01-details-no-round.request.json"),
            Op::OccipitalSessionDetails,
            attachment_details_params(&key),
        ),
        (
            fixture!("phone-reader-fallback-round-v2/02-details-idle-round.request.json"),
            Op::OccipitalSessionDetails,
            attachment_details_params(&key),
        ),
        (
            fixture!("phone-reader-fallback-round-v2/03-newest-page-idle-round.request.json"),
            Op::OccipitalTranscriptPage,
            claim_page_params(&key.0, &key.1, None, ACCEPT_HELD_COPY),
        ),
        (
            fixture!("phone-reader-fallback-round-v2/04-watch-idle-round.request.json"),
            Op::OccipitalTranscriptWatch,
            claim_watch_params(&key.0, &key.1, &held, ACCEPT_HELD_COPY),
        ),
        (
            fixture!("phone-reader-fallback-round-v2/05-details-probe-round.request.json"),
            Op::OccipitalSessionDetails,
            attachment_details_params(&key),
        ),
        (
            fixture!("phone-reader-fallback-round-v2/06-newest-page-probe-round.request.json"),
            Op::OccipitalTranscriptPage,
            claim_page_params(&key.0, &key.1, None, ACCEPT_HELD_COPY),
        ),
        (
            fixture!("phone-reader-fallback-round-v2/07-watch-probe-round.request.json"),
            Op::OccipitalTranscriptWatch,
            claim_watch_params(&key.0, &key.1, &held, ACCEPT_HELD_COPY),
        ),
        (
            fixture!("phone-reader-fallback-round-v2/08-details-round-ended.request.json"),
            Op::OccipitalSessionDetails,
            attachment_details_params(&key),
        ),
    ] {
        let recorded = json(recorded);
        let sent = sent(op, &params);
        assert_eq!(sent["method"], recorded["method"], "{SAMPLES}: {recorded}");
        for name in ["harness", "session"] {
            assert_eq!(sent["params"][name], recorded["params"][name], "{name}");
        }
    }
}

/// A chat saved on this computer holds no round, and one read back from
/// disk shows none until its session's facts say: the answer to the claim
/// it resumes from.
#[test]
fn a_saved_chat_holds_no_round_until_its_resumed_claim_answers() {
    let key = key();
    let dir = std::env::temp_dir().join(format!("alfonso-fallback-round-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut all = Transcripts::default();
    let newest = page(fixture_bytes!(
        "phone-reader-fallback-round-v2/03-newest-page-idle-round.json"
    ))
    .unwrap();
    let held = Held::from_page(&newest).unwrap();
    all.apply_test(&key, Update::Page(newest));
    all.apply_test(&key, Update::Held(Some(held.clone())));
    assert_eq!(all.of(&key).unwrap().fallback, Some(idle()));
    let writes = cache::take_changed(&mut all);
    assert_eq!(writes.len(), 1);
    assert!(
        !String::from_utf8_lossy(&writes[0].1).contains("anthropic/claude-opus-4-8"),
        "the round isn't saved"
    );
    cache::write_all(&dir, writes);

    let mut reopened = Transcripts::default();
    cache::restore(&mut reopened, cache::read_saved(&dir));
    let _ = std::fs::remove_dir_all(&dir);
    let chat = reopened.of(&key).unwrap();
    assert_eq!(chat.messages.len(), 3, "the saved messages show");
    assert_eq!(chat.fallback, None, "the saved chat shows no round");

    let answer = serde_json::json!({ "result": json(fixture!(
        "phone-reader-fallback-round-v2/04-watch-idle-round.json"
    )) });
    let claimed = claim_reply(answer.to_string().as_bytes()).unwrap();
    let (tx, mut rx) = mpsc::unbounded_channel();
    apply_claimed(&held, &claimed, &tx).unwrap();
    while let Ok(update) = rx.try_recv() {
        reopened.apply_test(&key, update);
    }
    assert_eq!(reopened.of(&key).unwrap().fallback, Some(idle()));
}
