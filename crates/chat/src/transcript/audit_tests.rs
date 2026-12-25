use super::through::apply_claimed;
use super::*;
use tokio::sync::mpsc;

#[path = "persistent_tests.rs"]
mod persistent;

/// The key of a call to the `ask` tool.
fn ask_call(part: &Part) -> Option<&str> {
    match part {
        Part::Tool { tool, call_key, .. } if tool == "ask" => call_key.as_deref(),
        _ => None,
    }
}

fn ids(rows: &[Message]) -> Vec<&str> {
    rows.iter().map(|row| row.message_id.as_str()).collect()
}

fn row<'a>(rows: &'a [Message], id: &str) -> &'a Message {
    rows.iter().find(|row| row.message_id == id).unwrap()
}

fn said(row: &Message) -> &SayMessage {
    row.parts
        .iter()
        .find_map(|part| match part {
            Part::Message(said) => Some(said.as_ref()),
            _ => None,
        })
        .unwrap()
}

fn wrapped(raw: &str) -> String {
    format!(r#"{{"result":{raw}}}"#)
}

fn full_page() -> Page {
    page(fixture_bytes!(
        "phone-reader-held-copy-v3/07-full-newest-page.json"
    ))
    .unwrap()
}

#[test]
fn audit_held_copy_claim_sends_copy() {
    let page = full_page();
    let held = Held::from_page(&page).unwrap();
    let copy = "c560d9cd50f0570727da417cd6dccedb1";
    assert_eq!(ids(&page.messages), ["m1710", "m1711", "m1712"]);
    let mut recorded: Value = serde_json::from_slice(fixture_bytes!(
        "phone-reader-held-copy-v3/07-full-newest-page.request.json"
    ))
    .unwrap();
    recorded["params"]["limit"] = PAGE.into();
    // This recording predates the running call. Every newest page read now
    // asks for it as well (`phone-reader-running-v1`); nothing else changes.
    recorded["params"]["acceptRunning"] = true.into();
    // The held-copy recording predates the ordered feed, which the newest
    // page now asks for too (`phone-reader-ordered-v6`'s ordered page).
    if crate::transcript::ordered_feed() {
        recorded["params"]["acceptOrderedFrames"] = true.into();
    }
    recorded["params"]["acceptTurnEnds"] = true.into();
    recorded["params"]["acceptTurnSaid"] = true.into();
    assert_eq!(
        claim_page_params("broca", "alfonso:head", None, true),
        recorded["params"]
    );

    for (page_params, watch) in [
        (
            claim_page_params("broca", "alfonso:head", Some(&held), true),
            false,
        ),
        (
            claim_watch_params("broca", "alfonso:head", &held, true),
            true,
        ),
    ] {
        assert_eq!(page_params["acceptHeldCopy"], true);
        assert_eq!(
            page_params["claim"],
            serde_json::json!({
                "heldFloorMessageId": "m1710",
                "heldVersion": "history:7:incarnation:inc-a",
                "sinceMessageId": "m1712",
                "heldCopy": copy,
            })
        );
        if watch {
            assert_eq!(page_params["acceptQueuedSends"], true);
        }
    }
    let empty = empty_watch_params("broca", "alfonso:head", &held.version, Some(copy), true);
    assert_eq!(empty["acceptHeldCopy"], true);
    assert_eq!(
        empty["claim"],
        serde_json::json!({"heldVersion": held.version, "heldCopy": copy})
    );
}

#[test]
fn audit_held_copy_parameters_are_absent_when_off() {
    let held = Held::from_page(&full_page()).unwrap();
    for params in [
        claim_page_params("broca", "alfonso:head", None, false),
        claim_page_params("broca", "alfonso:head", Some(&held), false),
        claim_watch_params("broca", "alfonso:head", &held, false),
        empty_watch_params(
            "broca",
            "alfonso:head",
            &held.version,
            held.copy.as_deref(),
            false,
        ),
    ] {
        assert!(params.get("acceptHeldCopy").is_none());
        assert!(params["claim"].get("heldCopy").is_none());
    }
    let mut unnamed = held;
    unnamed.copy = None;
    let params = claim_watch_params("broca", "alfonso:head", &unnamed, true);
    assert_eq!(params["acceptHeldCopy"], true);
    assert!(params["claim"].get("heldCopy").is_none());
}

/// After any answer the app names the copy that answer names, or none, as
/// Occipital's watch does with its own claim. A name kept from before could
/// make a later claim compare rows the app has since replaced.
#[test]
fn audit_held_copy_is_the_one_the_last_answer_named_or_none() {
    let held = Held::from_page(&full_page()).unwrap();
    assert!(held.copy.is_some());
    let same = notice(br#"{"claim":"matched","vouchedFromMessageId":"m1710"}"#).unwrap();
    assert_eq!(held.after(&same).unwrap().0.copy, None, "same version");

    let changed =
        notice(br#"{"claim":"matched","vouchedFromMessageId":"m1710","version":"new"}"#).unwrap();
    let (next, _) = held.after(&changed).unwrap();
    assert_eq!(next.version, "new");
    assert_eq!(next.copy, None);

    let named =
        notice(br#"{"claim":"matched","vouchedFromMessageId":"m1710","heldCopy":"next-name"}"#)
            .unwrap();
    assert_eq!(
        held.after(&named).unwrap().0.copy.as_deref(),
        Some("next-name")
    );
}

#[test]
fn audit_named_copy_gets_the_resync_even_after_a_wider_read() {
    let newest = page(fixture_bytes!(
        "phone-reader-held-copy-v3/01-newest-page.json"
    ))
    .unwrap();
    let back = page(fixture_bytes!(
        "phone-reader-held-copy-v3/02-page-back.json"
    ))
    .unwrap();
    let wider = page(fixture_bytes!(
        "phone-reader-held-copy-v3/03-wider-page.json"
    ))
    .unwrap();
    assert_eq!(ids(&newest.messages), ["m1707", "m1709", "m1711"]);
    assert_eq!(ids(&back.messages), ["m1704", "m1706"]);
    assert_eq!(back.held_copy, None);
    assert_eq!(
        ids(&wider.messages),
        ["m1704", "m1706", "m1707", "m1709", "m1711"]
    );
    assert_eq!(newest.version, wider.version);
    assert_ne!(newest.held_copy, wider.held_copy);
    assert_ne!(full_page().held_copy, wider.held_copy);
    assert_eq!(said(row(&newest.messages, "m1707")).reply_to, None);
    assert_ne!(newest.activity_token, wider.activity_token);

    let initial = Held::from_page(&newest).unwrap();
    let mut chat = Transcript::default();
    chat.apply(Update::Page(newest));
    chat.apply(Update::Held(Some(initial.clone())));
    chat.apply(Update::Older(back));
    assert_eq!(chat.held.as_ref().unwrap(), &initial);

    // The recorded reader claims the whole range after paging back. Its
    // newest end still names the original narrow page, not the wider one.
    let phone = Held {
        floor: "m1704".into(),
        ..initial
    };
    let named_request: Value = serde_json::from_slice(fixture_bytes!(
        "phone-reader-held-copy-v3/04-claim-named.request.json"
    ))
    .unwrap();
    let params = claim_page_params("broca", "alfonso:head", Some(&phone), true);
    assert_eq!(params["claim"], named_request["params"]["claim"]);
    let named = claim_reply(fixture_bytes!(
        "phone-reader-held-copy-v3/04-claim-named.json"
    ))
    .unwrap();
    assert_eq!(named.outcome, Outcome::Diverged);
    let (tx, mut rx) = mpsc::unbounded_channel();
    let caught_up = apply_claimed(&phone, &named, &tx).unwrap();
    while let Ok(update) = rx.try_recv() {
        chat.apply(update);
    }
    assert_eq!(
        ids(&chat.messages),
        ["m1704", "m1706", "m1707", "m1709", "m1711"]
    );
    let reply = said(row(&chat.messages, "m1707"))
        .reply_to
        .as_ref()
        .unwrap();
    assert_eq!(reply.message_id, "m1704");
    assert_eq!(caught_up.copy, wider.held_copy);
    assert_eq!(named.activity_token, wider.activity_token);

    let matched = claim_reply(fixture_bytes!(
        "phone-reader-held-copy-v3/05-claim-caught-up.json"
    ))
    .unwrap();
    let caught_request: Value = serde_json::from_slice(fixture_bytes!(
        "phone-reader-held-copy-v3/05-claim-caught-up.request.json"
    ))
    .unwrap();
    let params = claim_watch_params("broca", "alfonso:head", &caught_up, true);
    assert_eq!(params["claim"], caught_request["params"]["claim"]);
    assert_eq!(matched.outcome, Outcome::Matched);
    let evicted = claim_reply(fixture_bytes!(
        "phone-reader-held-copy-v3/06-claim-unknown-copy.json"
    ))
    .unwrap();
    assert_eq!(evicted, matched);
    for answer in [matched, evicted] {
        let (held, update) = caught_up.after(&answer).unwrap();
        assert_eq!(held, caught_up);
        assert!(matches!(update, Update::Turns(rows) if rows.is_empty()));
    }
}

#[test]
fn audit_simple_v2_keeps_the_parts_the_chat_can_draw() {
    let bytes = fixture_bytes!("phone-reader-simple-v5/01-newest-page.json");
    let newest = page(bytes).unwrap();
    assert!(newest.unreadable.is_empty());
    assert_eq!(
        ids(&newest.messages),
        ["m1704", "m1706", "m1707", "m1709", "m1711"]
    );
    assert!(
        matches!(newest.messages[0].parts.as_slice(), [Part::Injected { text, .. }] if text.ends_with("And the changelog?"))
    );
    assert!(
        matches!(newest.messages[1].parts.as_slice(), [Part::File { mime: Some(mime), .. }] if mime == "image/png")
    );
    let [
        Part::Message(say),
        ask @ Part::Tool {
            input,
            started_at_ms,
            finished_at_ms,
            ..
        },
    ] = newest.messages[2].parts.as_slice()
    else {
        panic!("expected the say and its one filed ask")
    };
    assert_eq!(say.text, "The release notes are ready.");
    assert_eq!(ask_call(ask), Some("ck_ask_open"));
    assert_eq!(
        input.as_ref().unwrap()["question"],
        "Publish the release notes?"
    );
    assert_eq!(
        (*started_at_ms, *finished_at_ms),
        (Some(1_707_000), Some(1_708_000))
    );
    assert!(newest.messages[4].parts.is_empty());
    assert_eq!(
        newest.messages[4].marks.notice.as_ref().unwrap().sender,
        "prefrontal"
    );

    // The desktop draws decoded parts, not the wire's duplicate call list.
    let raw: Value = crate::decode(bytes).unwrap();
    let summary = &raw["messages"][2];
    assert_eq!(summary["text"], "");
    assert_eq!(summary["blockSummaries"], serde_json::json!([]));
    let [call] = summary["toolCalls"].as_array().unwrap().as_slice() else {
        panic!("one call summary")
    };
    assert_eq!(call["callId"], "call_ask_open");

    let empty = page(fixture_bytes!(
        "phone-reader-simple-v5/11-nothing-visible.json"
    ))
    .unwrap();
    assert_eq!(empty.empty_reason.as_deref(), Some("nothing_visible"));
    assert!(empty.before.is_none() && empty.messages.is_empty());
    let without = page(fixture_bytes!(
        "phone-reader-simple-v5/12-no-message-tool.json"
    ))
    .unwrap();
    assert_eq!(ids(&without.messages), ids(&newest.messages));
    assert!(
        without
            .messages
            .iter()
            .flat_map(|m| &m.parts)
            .all(|part| !matches!(part, Part::Message(_)))
    );
    assert_eq!(ask_call(&without.messages[2].parts[0]), Some("ck_ask_open"));
}

#[test]
fn audit_simple_v2_claims_distinguish_new_and_changed_rows() {
    let matched = claim_reply(fixture_bytes!(
        "phone-reader-simple-v5/04-claim-matched.json"
    ))
    .unwrap();
    assert_eq!(matched.outcome, Outcome::Matched);
    assert_eq!(matched.vouched_from_message_id.as_deref(), Some("m1706"));
    assert_eq!(ids(&matched.new_turns), ["m1714"]);
    assert!(matched.resync.is_none());

    let joined = claim_reply(fixture_bytes!(
        "phone-reader-simple-v5/05-claim-diverged-say-answered.json"
    ))
    .unwrap();
    assert_eq!(joined.outcome, Outcome::Diverged);
    assert_eq!(joined.version, matched.version);
    let resync = joined.resync.unwrap();
    assert_eq!(ids(&resync), ["m1715", "m1716"]);
    assert_eq!(said(&resync[0]).text, "Tagging now.");

    let late = claim_reply(fixture_bytes!(
        "phone-reader-simple-v5/06-claim-diverged-late-record.json"
    ))
    .unwrap();
    assert_eq!(late.outcome, Outcome::Diverged);
    assert_eq!(late.version, matched.version);
    let resync = late.resync.unwrap();
    assert_eq!(resync[0].message_id, "m1707");
    assert_eq!(
        said(&resync[0]).reply_to.as_ref().unwrap().message_id,
        "m1704"
    );

    let full = claim_reply(fixture_bytes!(
        "phone-reader-simple-v5/08-full-claim-on-the-view.json"
    ))
    .unwrap();
    assert_eq!(full.outcome, Outcome::CursorExpired);
    assert_eq!(
        full.version.as_deref(),
        Some("history:7:incarnation:inc-a:simple:3")
    );
    let rewrite = claim_reply(fixture_bytes!(
        "phone-reader-simple-v5/09-claim-after-rewrite.json"
    ))
    .unwrap();
    assert_eq!(rewrite.outcome, Outcome::CursorExpired);
    assert_eq!(
        rewrite.version.as_deref(),
        Some("history:8:incarnation:inc-a:simple:3")
    );
    assert_eq!(
        ids(rewrite.resync.as_ref().unwrap()),
        ids(full.resync.as_ref().unwrap())
    );

    let exact = fixture_bytes!("phone-reader-simple-v5/10-exact-read-refused.json");
    let refusal: subc_protocol::ErrorBody = serde_json::from_slice(exact).unwrap();
    assert_eq!(refusal.code, "invalid_request");
    assert!(refusal.message.contains("view cannot be combined"));
    assert!(exact_message(exact, "m1707").is_err());
}

#[test]
fn audit_outside_window_uses_the_supplied_replacement_page() {
    let mut replacement = claim_reply(fixture_bytes!(
        "phone-reader-simple-v5/07-claim-outside-window.json"
    ))
    .unwrap();
    assert_eq!(replacement.outcome, Outcome::OutsideWindow);
    assert_eq!(replacement.resync_before, Some(Before::Ordinal(1709)));
    let held = Held::from_page(&full_page()).unwrap();
    let (next, update) = held.after(&replacement).unwrap();
    assert!(
        matches!(update, Update::Replaced(rows, Some(Before::Ordinal(1709))) if ids(&rows) == ["m1709", "m1711", "m1714", "m1715", "m1716"])
    );
    assert_eq!(next.floor, "m1709");
    assert_eq!(next.newest, "m1716");
    assert_eq!(next.copy, None);
    // A replacement from an opted-in reader names its newest page.
    replacement.held_copy = Some("replacement-name".into());
    for outcome in [Outcome::OutsideWindow, Outcome::CursorExpired] {
        replacement.outcome = outcome;
        assert_eq!(
            held.after(&replacement).unwrap().0.copy.as_deref(),
            Some("replacement-name")
        );
    }
}

#[test]
fn audit_matched_claims_leave_the_unconfirmed_prefix_in_place() {
    for (newest, matched, has_sender, network) in [
        (
            fixture!("phone-session-facts-v4/newest-page-model.json"),
            fixture!("phone-session-facts-v4/matched-claim-model.json"),
            true,
            "yes",
        ),
        (
            fixture!("phone-reader-unrecorded-v2/01-newest-page.json"),
            fixture!("phone-reader-unrecorded-v2/02-matched-claim.json"),
            false,
            "unknown",
        ),
    ] {
        let newest = wrapped(newest);
        let newest_raw: Value = crate::decode(newest.as_bytes()).unwrap();
        assert!(
            newest_raw["messages"]
                .as_array()
                .unwrap()
                .iter()
                .all(|row| row["network"] == network)
        );
        assert!(newest_raw.get("senderUnknown").is_none());
        let newest = page(newest.as_bytes()).unwrap();
        assert_eq!(
            newest.version.as_deref(),
            Some("history:7:incarnation:inc-a")
        );
        assert_eq!(newest.sender.is_some(), has_sender);
        assert_eq!(newest.model.as_ref().unwrap().model, "claude-opus-4-1");
        assert_eq!(newest.last_run.as_ref().unwrap().state, "active");
        let matched_raw: Value = serde_json::from_str(matched).unwrap();
        assert_eq!(matched_raw["newTurns"][0]["network"], network);
        let answer = notice(matched.as_bytes()).unwrap();
        assert_eq!(answer, claim_reply(wrapped(matched).as_bytes()).unwrap());
        assert_eq!(answer.outcome, Outcome::Matched);
        assert_eq!(answer.vouched_from_message_id.as_deref(), Some("m21"));
        assert_eq!(answer.sender, newest.sender);
        assert_eq!(answer.model, newest.model);
        assert_eq!(answer.last_run, newest.last_run);

        let held = Held::from_page(&newest).unwrap();
        let prefix = newest.messages[0].clone();
        assert_eq!(prefix.message_id, "m20");
        let mut chat = Transcript {
            readable: Readable::Ready,
            ..Transcript::default()
        };
        chat.apply(Update::Page(newest));
        let (tx, mut rx) = mpsc::unbounded_channel();
        let next = apply_claimed(&held, &answer, &tx).unwrap();
        assert_eq!(next.floor, "m20");
        while let Ok(update) = rx.try_recv() {
            chat.apply(update);
        }
        assert_eq!(ids(&chat.messages), ["m20", "m21", "m22", "m23"]);
        assert_eq!(chat.messages[0], prefix);
        assert_eq!(chat.stoppable().is_some(), has_sender);
        assert_eq!(chat.takes_steer(), has_sender);
    }
}

#[test]
fn audit_session_facts_page_keeps_rows_with_each_network_value() {
    let bytes = wrapped(fixture!("phone-session-facts-v4/newest-page-network.json"));
    let raw: Value = crate::decode(bytes.as_bytes()).unwrap();
    assert_eq!(raw["senderUnknown"], true);
    let decoded = page(bytes.as_bytes()).unwrap();
    assert!(decoded.unreadable.is_empty());
    assert!(decoded.sender.is_none());
    assert_eq!(ids(&decoded.messages), ["m20", "m21", "m22"]);
    // The transcript does not use row network facts to grant send access.
    let networks: Vec<_> = raw["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["network"].as_str().unwrap())
        .collect();
    assert_eq!(networks, ["yes", "no", "unknown"]);
}

#[test]
fn audit_say_v3_reads_only_answered_calls_as_messages() {
    let newest = page(fixture_bytes!("phone-reader-say-v3/01-newest-page.json")).unwrap();
    let exact = exact_message(
        fixture_bytes!("phone-reader-say-v3/02-exact-read.json"),
        "m2",
    )
    .unwrap();
    let m2 = row(&newest.messages, "m2");
    assert!(matches!(m2.parts.last(), Some(Part::Message(_))));
    assert_eq!(said(m2), said(&exact.message));
    assert!(exact.unavailable.is_none());
    assert_eq!(
        said(m2).text,
        "Build passed. <Badge tone=\"success\">1,651 tests</Badge>"
    );
    assert_eq!(said(m2).call_id.as_deref(), Some("call_say"));
    assert_eq!(said(m2).part_key.as_deref(), Some("2"));
    assert!(m2.rich_ui.is_some());
    assert!(matches!(row(&newest.messages, "m5").parts.as_slice(),
        [Part::Tool { tool, is_error: Some(true), .. }] if tool == "say"));
    assert!(row(&newest.messages, "m7").parts.is_empty());

    let without = page(fixture_bytes!(
        "phone-reader-say-v3/04-newest-page-without-say.json"
    ))
    .unwrap();
    assert_eq!(without.version, newest.version);
    assert!(newest.activity_token.is_some() && without.activity_token.is_some());
    assert_ne!(newest.activity_token, without.activity_token);
    assert!(
        without
            .messages
            .iter()
            .flat_map(|m| &m.parts)
            .all(|part| !matches!(part, Part::Message(_)))
    );
    assert!(matches!(row(&without.messages, "m7").parts.as_slice(),
        [Part::Tool { tool, finished_at_ms: None, .. }] if tool == "say"));

    let details = chat_details(fixture_bytes!("phone-reader-say-v3/03-details.json")).unwrap();
    assert_eq!(details.message_tool.as_deref(), Some("say"));
    let details = chat_details(fixture_bytes!(
        "phone-reader-say-v3/05-details-without-say.json"
    ))
    .unwrap();
    assert_eq!(details.message_tool, None);
}

#[test]
fn audit_say_v3_reads_the_joined_quote_and_media_on_the_page_and_exact_read() {
    let newest = page(fixture_bytes!(
        "phone-reader-say-v3/06-newest-page-with-records.json"
    ))
    .unwrap();
    let exact = exact_message(
        fixture_bytes!("phone-reader-say-v3/07-exact-read-with-records.json"),
        "m2",
    )
    .unwrap();
    let m2 = said(row(&newest.messages, "m2"));
    assert_eq!(m2, said(&exact.message));
    let reply = m2.reply_to.as_ref().unwrap();
    assert_eq!(reply.message_id, "m1");
    assert_eq!(reply.quote.as_deref(), Some("Did the build pass?"));
    assert!(reply.verified);
    assert_eq!(m2.level.as_deref(), Some("attention"));
    assert_eq!(m2.call_key.as_deref(), Some("ck_say"));
    let [image, link] = m2.media.as_slice() else {
        panic!("expected an image and a link")
    };
    assert_eq!(image.artifact.as_deref(), Some("art_1234abcd"));
    assert_eq!((image.width, image.height), (Some(1280), Some(720)));
    assert_eq!(link.title.as_deref(), Some("Gate run"));
    let reply = said(row(&newest.messages, "m8")).reply_to.as_ref().unwrap();
    assert_eq!(reply.message_id, "m1");
    assert_eq!(reply.quote, None);
    assert!(!reply.verified);
}

#[test]
fn audit_say_diff_v2_retains_media_and_a_token_that_distinguishes_joined_records() {
    let newest = page(fixture_bytes!(
        "phone-reader-say-diff-v2/01-newest-page.json"
    ))
    .unwrap();
    let exact = exact_message(
        fixture_bytes!("phone-reader-say-diff-v2/02-exact-read.json"),
        "m2",
    )
    .unwrap();
    let other_records = page(fixture_bytes!(
        "phone-reader-say-v3/06-newest-page-with-records.json"
    ))
    .unwrap();
    assert_eq!(newest.version, other_records.version);
    assert_eq!(ids(&newest.messages), ids(&other_records.messages));
    assert!(newest.activity_token.is_some() && other_records.activity_token.is_some());
    assert_ne!(newest.activity_token, other_records.activity_token);
    let m2 = said(row(&newest.messages, "m2"));
    assert_eq!(m2, said(&exact.message));
    let reply = m2.reply_to.as_ref().unwrap();
    assert!(reply.verified);
    assert_eq!(reply.quote.as_deref(), Some("Did the build pass?"));
    let [pr, commit] = m2.media.as_slice() else {
        panic!("expected a PR and a commit")
    };
    assert_eq!(pr.kind, "diff");
    assert_eq!(pr.artifact.as_deref(), Some("art_5e1f0a2b"));
    assert_eq!((pr.added, pr.removed), (Some(45), Some(8)));
    assert_eq!(pr.pr.as_ref().unwrap().number, 512);
    assert_eq!(pr.pr.as_ref().unwrap().head, Some("a".repeat(40)));
    assert_eq!(
        pr.repo.as_ref().unwrap().host.as_deref(),
        Some("github.com")
    );
    let [changed, renamed, binary] = pr.files.as_slice() else {
        panic!("expected three files")
    };
    assert_eq!((changed.added, changed.removed), (Some(42), Some(7)));
    assert_eq!(
        renamed.from.as_deref(),
        Some("crates/occipital-registry/ROWS.md")
    );
    assert!(binary.binary && binary.added.is_none() && binary.removed.is_none());
    assert_eq!(commit.commit, Some("b".repeat(40)));
    assert!(commit.files[1].binary);
    assert_eq!(commit.files[1].from.as_deref(), Some("assets/logo.png"));
    let [range] = said(row(&newest.messages, "m8")).media.as_slice() else {
        panic!("expected a commit range")
    };
    let repo = range.repo.as_ref().unwrap();
    assert_eq!(
        (
            repo.name.as_str(),
            repo.host.as_deref(),
            repo.owner.as_deref()
        ),
        ("notes", None, None)
    );
    let commits = range.range.as_ref().unwrap();
    assert_eq!(commits.base, "c".repeat(40));
    assert_eq!(commits.head, "d".repeat(40));
}
