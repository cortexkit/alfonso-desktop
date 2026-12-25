//! The fallback round in force on a chat, read from the session's facts in
//! each reply that carries them (Occipital's recorded samples in
//! `fixtures/phone-reader-fallback-round-v2`), and never from a reply, page
//! or saved copy that doesn't.

use super::through::{apply_claimed, take_notice};
use super::*;
use tokio::sync::mpsc;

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

fn probe() -> FallbackRound {
    FallbackRound {
        requested: "example/requested".into(),
        answered: "example/alternate".into(),
        since_ms: 1_790_000_000_000,
        end: RoundEnd::Probe,
        category: None,
        remaining_replies: Some(1),
    }
}

fn json(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap()
}

/// The eight recorded replies: the details, the newest page and a watch's
/// first notice each carry the same round, the idle one and the probe one,
/// and the details with none, before the round and after it ended, say
/// none is in force.
#[test]
fn the_eight_samples_read_as_the_round_in_force_or_none() {
    let details = |raw: &str| chat_details(raw.as_bytes()).unwrap().fallback;
    assert_eq!(
        details(fixture!(
            "phone-reader-fallback-round-v2/01-details-no-round.json"
        )),
        None
    );
    assert_eq!(
        details(fixture!(
            "phone-reader-fallback-round-v2/02-details-idle-round.json"
        )),
        Some(idle())
    );
    assert_eq!(
        details(fixture!(
            "phone-reader-fallback-round-v2/05-details-probe-round.json"
        )),
        Some(probe())
    );
    assert_eq!(
        details(fixture!(
            "phone-reader-fallback-round-v2/08-details-round-ended.json"
        )),
        None
    );

    let newest = |raw: &[u8]| page(raw).unwrap();
    let idle_page = newest(fixture_bytes!(
        "phone-reader-fallback-round-v2/03-newest-page-idle-round.json"
    ));
    assert_eq!(idle_page.fallback, Some(idle()));
    assert_eq!(
        idle_page.messages.len(),
        3,
        "the page's messages still read"
    );
    let probe_page = newest(fixture_bytes!(
        "phone-reader-fallback-round-v2/06-newest-page-probe-round.json"
    ));
    assert_eq!(probe_page.fallback, Some(probe()));

    // A watch's notices come bare.
    let watch = |raw: &[u8]| notice(raw).unwrap();
    let idle_notice = watch(fixture_bytes!(
        "phone-reader-fallback-round-v2/04-watch-idle-round.json"
    ));
    assert_eq!(idle_notice.fallback, Some(Some(idle())));
    assert_eq!(idle_notice.new_turns.len(), 1);
    assert_eq!(
        watch(fixture_bytes!(
            "phone-reader-fallback-round-v2/07-watch-probe-round.json"
        ))
        .fallback,
        Some(Some(probe()))
    );

    // The heads name the plan's model, the one the round stands in for.
    let model = idle_page.model.unwrap();
    assert_eq!(
        format!("{}/{}", model.provider, model.model),
        idle().requested
    );
    let model = probe_page.model.unwrap();
    assert_eq!(
        format!("{}/{}", model.provider, model.model),
        probe().requested
    );
}

/// The samples' own session facts, applied as the follow applies them:
/// the newest page sets the round, and a notice with the facts but no
/// round clears it, though the model is the same.
#[test]
fn a_notice_with_the_facts_but_no_round_clears_it_even_with_the_same_model() {
    let key = key();
    let mut all = Transcripts::default();
    let newest = page(fixture_bytes!(
        "phone-reader-fallback-round-v2/03-newest-page-idle-round.json"
    ))
    .unwrap();
    let held = Held::from_page(&newest).unwrap();
    all.apply_test(&key, Update::Page(newest));
    assert_eq!(all.of(&key).unwrap().fallback, Some(idle()));

    let mut ended = json(fixture!(
        "phone-reader-fallback-round-v2/04-watch-idle-round.json"
    ));
    ended.as_object_mut().unwrap().remove("fallback");
    let claimed = notice(ended.to_string().as_bytes()).unwrap();
    assert_eq!(claimed.fallback, Some(None), "facts with no round say none");
    let model = all.of(&key).unwrap().model.clone();
    let (tx, mut rx) = mpsc::unbounded_channel();
    apply_claimed(&held, &claimed, &tx).unwrap();
    while let Ok(update) = rx.try_recv() {
        all.apply_test(&key, update);
    }
    let chat = all.of(&key).unwrap();
    assert_eq!(chat.model, model, "the same model as before");
    assert_eq!(chat.fallback, None);
}

/// Replies that carry no session facts leave the round as it was, in
/// force or not: a notice with neither facts nor model, one that lists
/// only the sends the runner holds, an `unchanged` answer, and pages of
/// older history, whatever they carry.
#[test]
fn replies_without_the_facts_neither_set_nor_clear_the_round() {
    let key = key();
    let mut all = Transcripts::default();
    let newest = page(fixture_bytes!(
        "phone-reader-fallback-round-v2/03-newest-page-idle-round.json"
    ))
    .unwrap();
    let held = Held::from_page(&newest).unwrap();
    all.apply_test(&key, Update::Page(newest));

    let mut bare = json(fixture!(
        "phone-reader-fallback-round-v2/04-watch-idle-round.json"
    ));
    for name in ["activity", "lastRun", "sender", "model", "fallback"] {
        bare.as_object_mut().unwrap().remove(name);
    }
    let claimed = notice(bare.to_string().as_bytes()).unwrap();
    assert_eq!(claimed.fallback, None, "no facts say nothing");
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut intake = false;
    let mut watched = held.clone();
    assert_eq!(
        take_notice(
            &mut watched,
            &mut intake,
            "s1",
            bare.to_string().as_bytes(),
            &tx
        ),
        Watch::Kept
    );
    // Only the list of held sends changed.
    let queued = br#"{"queuedSends":[]}"#;
    if queued_notice(queued).is_some() {
        assert_eq!(
            take_notice(&mut watched, &mut intake, "s1", queued, &tx),
            Watch::Queued
        );
    }
    while let Ok(update) = rx.try_recv() {
        all.apply_test(&key, update);
    }
    assert_eq!(all.of(&key).unwrap().fallback, Some(idle()));

    assert!(matches!(
        empty_claim_page(br#"{"result":{"unchanged":true}}"#),
        Ok(ClaimReply::Verdict(EmptyAnswer::Unchanged(_)))
    ));

    // An older page that carries no round clears nothing, and one that
    // carries a round sets nothing.
    let mut older = page(fixture_bytes!(
        "phone-reader-fallback-round-v2/06-newest-page-probe-round.json"
    ))
    .unwrap();
    older.messages.clear();
    all.apply_test(&key, Update::Older(older.clone()));
    all.apply_test(&key, Update::SimpleOlder(older.clone()));
    assert_eq!(all.of(&key).unwrap().fallback, Some(idle()));
    older.fallback = None;
    all.apply_test(&key, Update::Older(older));
    assert_eq!(all.of(&key).unwrap().fallback, Some(idle()));
}

/// Every answer to a claim carries the facts read for it, so one without
/// a round says none is in force.
#[test]
fn an_answer_to_a_claim_without_a_round_says_none_is_in_force() {
    let mut answer = json(fixture!(
        "phone-reader-fallback-round-v2/04-watch-idle-round.json"
    ));
    let object = answer.as_object_mut().unwrap();
    for name in ["activity", "lastRun", "sender", "model", "fallback"] {
        object.remove(name);
    }
    let wrapped = serde_json::json!({ "result": answer });
    let claimed = claim_reply(wrapped.to_string().as_bytes()).unwrap();
    assert_eq!(claimed.fallback, Some(None));
    let mut with = json(fixture!(
        "phone-reader-fallback-round-v2/07-watch-probe-round.json"
    ));
    with = serde_json::json!({ "result": with });
    assert_eq!(
        claim_reply(with.to_string().as_bytes()).unwrap().fallback,
        Some(Some(probe()))
    );
}

/// Breaks a round in place, as one case of what a reader might send.
type Breaks<'a> = dyn Fn(&mut Value) + 'a;

/// A round that breaks the runner's rules, or isn't a round at all, reads
/// as none: the page still reads, and nothing is guessed from it. A
/// category that can't be used and an end this app doesn't know leave a
/// valid round as it is.
#[test]
fn a_round_this_app_cannot_use_reads_as_none_and_leaves_the_page() {
    let with = |change: &Breaks<'_>| {
        let mut body = json(fixture!(
            "phone-reader-fallback-round-v2/03-newest-page-idle-round.json"
        ));
        change(&mut body["result"]["fallback"]);
        page(body.to_string().as_bytes()).unwrap()
    };
    let cases: [(&str, &Breaks<'static>); 8] = [
        ("the same model twice", &|round: &mut Value| {
            round["answered"] = round["requested"].clone();
        }),
        (
            "an idle round without its deadline",
            &|round: &mut Value| {
                round.as_object_mut().unwrap().remove("untilMs");
            },
        ),
        ("no requested model", &|round: &mut Value| {
            round.as_object_mut().unwrap().remove("requested");
        }),
        ("a blank answering model", &|round: &mut Value| {
            round["answered"] = " ".into();
        }),
        ("a model that isn't text", &|round: &mut Value| {
            round["answered"] = 7.into();
        }),
        ("no time of the refusal", &|round: &mut Value| {
            round.as_object_mut().unwrap().remove("sinceMs");
        }),
        ("a round that is text", &|round: &mut Value| {
            *round = "idle".into();
        }),
        ("a round that is a list", &|round: &mut Value| {
            *round = serde_json::json!([]);
        }),
    ];
    for (why, broken) in cases {
        let read = with(broken);
        assert_eq!(read.fallback, None, "{why}");
        assert_eq!(read.messages.len(), 3, "{why}: the page still reads");
    }
    assert_eq!(with(&|round| *round = Value::Null).fallback, None);

    for category in [Value::Null, "".into(), "  ".into(), 3.into()] {
        let read = with(&|round| round["category"] = category.clone());
        assert_eq!(
            read.fallback,
            Some(FallbackRound {
                category: None,
                ..idle()
            })
        );
    }
    for until in [Value::from("later"), Value::from(4)] {
        let read = with(&|round| round["until"] = until.clone());
        assert_eq!(read.fallback.unwrap().end, RoundEnd::Unknown);
    }
    let read = with(&|round| {
        round.as_object_mut().unwrap().remove("until");
    });
    assert_eq!(read.fallback.unwrap().end, RoundEnd::Unknown);
    let read = with(&|round| round["remainingReplies"] = "many".into());
    assert_eq!(read.fallback.unwrap().remaining_replies, None);

    // A notice with the facts and a broken round says none is in force.
    let mut body = json(fixture!(
        "phone-reader-fallback-round-v2/04-watch-idle-round.json"
    ));
    body["fallback"]["answered"] = body["fallback"]["requested"].clone();
    let claimed = notice(body.to_string().as_bytes()).unwrap();
    assert_eq!(claimed.fallback, Some(None));
    assert_eq!(claimed.new_turns.len(), 1, "the notice still reads");
}

/// A read of the facts that went out by itself lands only if no newer facts
/// arrived while it was out, from the follow or another such read, and
/// only on its own session.
#[test]
fn a_facts_read_never_replaces_newer_facts_or_another_sessions() {
    let (first, second): (Key, Key) = (key(), ("broca".into(), "alfonso:s2".into()));
    let mut all = Transcripts::default();
    for chat in [&first, &second] {
        all.apply_test(chat, Update::Readable(Readable::Ready));
    }

    // A read that went out before a notice said the round ended.
    let stale = all.facts_mark(&first).unwrap();
    all.apply_test(&first, Update::Fallback(None));
    assert!(!all.apply_fallback_read(&stale, Some(idle())));
    assert_eq!(all.of(&first).unwrap().fallback, None);

    // One that went out after it lands.
    let fresh = all.facts_mark(&first).unwrap();
    assert!(all.apply_fallback_read(&fresh, Some(idle())));
    assert_eq!(all.of(&first).unwrap().fallback, Some(idle()));
    // Its mark is spent: a second read that went out with it is older than
    // the first one's answer.
    assert!(!all.apply_fallback_read(&fresh, None));
    assert_eq!(all.of(&first).unwrap().fallback, Some(idle()));

    // A newest page that arrived while a read was out wins over it.
    let racing = all.facts_mark(&first).unwrap();
    let mut newest = page(fixture_bytes!(
        "phone-reader-fallback-round-v2/06-newest-page-probe-round.json"
    ))
    .unwrap();
    newest.fallback = Some(probe());
    all.apply_test(&first, Update::Page(newest));
    assert!(!all.apply_fallback_read(&racing, None));
    assert_eq!(all.of(&first).unwrap().fallback, Some(probe()));

    // The other session never sees the first one's round.
    assert_eq!(all.of(&second).unwrap().fallback, None);
    let other = all.facts_mark(&second).unwrap();
    assert!(all.apply_fallback_read(&other, None));
    assert_eq!(all.of(&first).unwrap().fallback, Some(probe()));
    assert_eq!(all.of(&second).unwrap().fallback, None);
}

/// Once nothing follows the session any more, the round it last heard of
/// isn't kept: it may end meanwhile.
#[test]
fn a_round_is_let_go_with_the_follow() {
    let key = key();
    let mut all = Transcripts::default();
    all.apply_test(&key, Update::Fallback(Some(idle())));
    assert_eq!(all.of(&key).unwrap().fallback, Some(idle()));
    let at = all.release(&key).unwrap();
    all.hide_if_still_let_go(&key, at);
    assert_eq!(
        all.of(&key).unwrap().fallback,
        Some(idle()),
        "still followed"
    );
    all.stop_if_still_let_go(&key, at);
    assert_eq!(all.of(&key).unwrap().fallback, None);
}

/// A notice that repeats the round held changes nothing a pane draws.
#[test]
fn a_repeated_round_leaves_the_chat_as_drawn() {
    let key = key();
    let mut all = Transcripts::default();
    all.apply_test(&key, Update::Fallback(Some(idle())));
    let drawn = all.of(&key).unwrap().content_revision();
    all.apply_test(&key, Update::Fallback(Some(idle())));
    assert_eq!(all.of(&key).unwrap().content_revision(), drawn);
    all.apply_test(&key, Update::Fallback(None));
    assert_ne!(all.of(&key).unwrap().content_revision(), drawn);
}
