//! Reading a script, and every way a read fails: board-tidy's recorded
//! ranges (`cto-pair.json`) and copies of them with one thing changed, and
//! the service's recorded refusals of a source read.

use super::*;

const FIRST: &str = "source-first-chunk";
const LAST: &str = "source-last-chunk";

/// The CTO review with board-tidy's disclosure open, and its first read.
fn opened_board() -> (Reviewed, SourceRef, Asked) {
    let mut reviewed = reviewed("cto-pair.json", "prepare-cto");
    let board = source_ref("<source-1>");
    let asked = reviewed.open_script(&board).unwrap();
    (reviewed, board, asked)
}

/// The CTO review with board-tidy's first range read, and the read of the
/// second.
fn first_read() -> (Reviewed, SourceRef, Asked) {
    let (mut reviewed, board, asked) = opened_board();
    let next = reviewed
        .script_answered(
            &here(),
            asked.ticket,
            recorded_range("cto-pair.json", FIRST),
        )
        .unwrap();
    (reviewed, board, next)
}

/// Checks that `reviewed` ended with `why`: no approval, now or once the
/// disclosure is closed, no further read, and the words for it.
fn assert_ended(mut reviewed: Reviewed, board: &SourceRef, why: Invalid, words: &str) {
    assert_eq!(reviewed.invalid(), Some(&why));
    assert_eq!(why.words(), words);
    assert_eq!(applies(&reviewed), 0);
    reviewed.close_script(board);
    assert_eq!(applies(&reviewed), 0);
    assert_eq!(reviewed.open_script(board), None);
    assert_eq!(reviewed.retry_script(board), None);
    assert_eq!(reviewed.script(board), Disclosure::Closed);
}

/// The first range with `change` made to it ends the review with `why`.
fn first_range_ends(change: impl FnOnce(&mut Value), why: Invalid) {
    let (mut reviewed, board, asked) = opened_board();
    let reply = range_with("cto-pair.json", FIRST, change);
    assert_eq!(reviewed.script_answered(&here(), asked.ticket, reply), None);
    let words = why.words();
    assert_ended(reviewed, &board, why, words);
}

#[test]
fn a_range_of_another_script_ends_the_review() {
    first_range_ends(
        |range| range["sha256"] = json!("0".repeat(64)),
        Invalid::Range,
    );
    first_range_ends(|range| range["total"] = json!(20_034), Invalid::Range);
    first_range_ends(|range| range["language"] = json!("python"), Invalid::Range);
    assert_eq!(Invalid::Range.words(), MISMATCH);
}

#[test]
fn a_range_at_another_offset_or_short_of_what_remains_ends_the_review() {
    first_range_ends(|range| range["offset"] = json!(16_384), Invalid::Range);
    let short = range_bytes("cto-pair.json", FIRST)[..16_383].to_vec();
    first_range_ends(
        move |range| range["bytes"] = json!(STANDARD.encode(short)),
        Invalid::Range,
    );
}

#[test]
fn an_empty_or_out_of_order_last_range_never_completes_the_script() {
    let (mut reviewed, board, asked) = first_read();
    let empty = range_with("cto-pair.json", LAST, |range| range["bytes"] = json!(""));
    assert_eq!(reviewed.script_answered(&here(), asked.ticket, empty), None);
    assert_ended(reviewed, &board, Invalid::Range, MISMATCH);

    // The first range again, where the last one was asked for.
    let (mut reviewed, board, asked) = first_read();
    let again = recorded_range("cto-pair.json", FIRST);
    assert_eq!(reviewed.script_answered(&here(), asked.ticket, again), None);
    assert_ended(reviewed, &board, Invalid::Range, MISMATCH);

    // A last range that runs past the script's end.
    let (mut reviewed, board, asked) = first_read();
    let mut long = range_bytes("cto-pair.json", LAST);
    long.push(b'\n');
    let long = range_with("cto-pair.json", LAST, |range| {
        range["bytes"] = json!(STANDARD.encode(long))
    });
    assert_eq!(reviewed.script_answered(&here(), asked.ticket, long), None);
    assert_ended(reviewed, &board, Invalid::Range, MISMATCH);
}

#[test]
fn a_range_over_the_apps_limits_ends_the_review_as_too_large() {
    // More decoded bytes than one read asks for.
    first_range_ends(
        |range| range["bytes"] = json!(STANDARD.encode(vec![b'a'; 16_385])),
        Invalid::TooLarge,
    );
    // More base64 text than one read's bytes can take, before decoding.
    first_range_ends(
        |range| range["bytes"] = json!("A".repeat(21_852)),
        Invalid::TooLarge,
    );
    // A whole answer larger than a range can be.
    let (mut reviewed, board, asked) = opened_board();
    let mut oversize = row("cto-pair.json", FIRST)["reply_bytes"]
        .as_str()
        .unwrap()
        .as_bytes()
        .to_vec();
    oversize.extend(vec![b' '; 64 * 1024]);
    let reply = source_reply(Ok(oversize));
    assert!(matches!(reply, Reply::Unreadable(Failure::TooLarge)));
    assert_eq!(reviewed.script_answered(&here(), asked.ticket, reply), None);
    assert_ended(reviewed, &board, Invalid::TooLarge, TOO_LARGE);
}

#[test]
fn a_range_whose_base64_is_malformed_ends_the_review() {
    first_range_ends(
        |range| range["bytes"] = json!("not base64!"),
        Invalid::Malformed,
    );
    assert_eq!(Invalid::Malformed.words(), MISMATCH);
}

#[test]
fn a_script_whose_whole_digest_differs_ends_the_review() {
    let (mut reviewed, board, asked) = first_read();
    let mut changed = range_bytes("cto-pair.json", LAST);
    changed[0] ^= 0x01;
    let reply = range_with("cto-pair.json", LAST, |range| {
        range["bytes"] = json!(STANDARD.encode(changed))
    });
    assert_eq!(reviewed.script_answered(&here(), asked.ticket, reply), None);
    assert_ended(reviewed, &board, Invalid::Digest, MISMATCH);
}

/// The CTO review with remind-at's 75-byte script declared as `content`,
/// opened, and the range that would answer its read.
fn remind_at_as(content: &[u8]) -> (Reviewed, SourceRef, Asked, Reply<Chunk>) {
    assert_eq!(content.len(), 75);
    let sha256 = digest(content);
    let mut reviewed = changed("cto-pair.json", "prepare-cto", |review| {
        review["sources"][1]["sha256"] = json!(sha256);
        review["sections"][0]["facts"][1]["flow"]["source"]["sha256"] = json!(sha256);
    });
    let remind = source_ref("<source-2>");
    let asked = reviewed.open_script(&remind).unwrap();
    let range = json!({"result": {
        "offset": 0,
        "total": 75,
        "sha256": sha256,
        "language": "javascript",
        "bytes": STANDARD.encode(content),
        "expires_at_ms": 600_100,
    }});
    let reply = source_reply(Ok(serde_json::to_vec(&range).unwrap()));
    (reviewed, remind, asked, reply)
}

#[test]
fn a_script_is_shown_only_as_strict_utf8_text() {
    let text = format!("// {:<72}", "remind at a set time");
    let (mut reviewed, remind, asked, reply) = remind_at_as(text.as_bytes());
    assert_eq!(reviewed.script_answered(&here(), asked.ticket, reply), None);
    assert_eq!(reviewed.script(&remind), Disclosure::Shown(text.as_str()));
    assert_eq!(applies(&reviewed), 1);

    let mut bytes = text.into_bytes();
    bytes[3] = 0xFF;
    let (mut reviewed, remind, asked, reply) = remind_at_as(&bytes);
    assert_eq!(reviewed.script_answered(&here(), asked.ticket, reply), None);
    assert_ended(reviewed, &remind, Invalid::NotText, MISMATCH);
}

#[test]
fn a_script_declared_over_the_apps_limit_is_never_read_and_holds_approval() {
    let at_limit = changed("cto-pair.json", "prepare-cto", |review| {
        review["sources"][0]["bytes"] = json!(SCRIPT_MAX);
        review["sections"][0]["facts"][0]["flow"]["source"]["bytes"] = json!(SCRIPT_MAX);
    });
    assert_eq!(at_limit.assessment().blockers, []);

    let mut over = changed("cto-pair.json", "prepare-cto", |review| {
        review["sources"][0]["bytes"] = json!(SCRIPT_MAX + 1);
        review["sections"][0]["facts"][0]["flow"]["source"]["bytes"] = json!(SCRIPT_MAX + 1);
    });
    let board = source_ref("<source-1>");
    assert_eq!(
        over.assessment().blockers,
        [Blocker::TooLarge(board.clone())]
    );
    assert_eq!(Blocker::TooLarge(board.clone()).words(), TOO_LARGE);
    assert_eq!(over.assessment().cards().next().unwrap().script, None);
    assert_eq!(over.open_script(&board), None);
    assert_eq!(applies(&over), 0);
}

#[test]
fn a_read_with_no_answer_offers_try_again_and_holds_approval_only_while_open() {
    let (mut reviewed, board, asked) = opened_board();
    assert_eq!(
        reviewed.script_answered(&here(), asked.ticket, no_answer()),
        None
    );
    assert_eq!(reviewed.script(&board), Disclosure::Retry);
    assert_eq!(reviewed.invalid(), None);
    assert_eq!(applies(&reviewed), 0);

    // Closing it lets approval go; opening it again starts over.
    reviewed.close_script(&board);
    assert_eq!(reviewed.script(&board), Disclosure::Closed);
    assert_eq!(applies(&reviewed), 1);
    let asked = reviewed.open_script(&board).unwrap();
    assert_eq!(body(&asked.request), request("cto-pair.json", FIRST));
    assert_eq!(applies(&reviewed), 0);

    // Try again asks for the same range, here the last one.
    let asked = reviewed
        .script_answered(
            &here(),
            asked.ticket,
            recorded_range("cto-pair.json", FIRST),
        )
        .unwrap();
    assert_eq!(
        reviewed.script_answered(&here(), asked.ticket, no_answer()),
        None
    );
    assert_eq!(reviewed.script(&board), Disclosure::Retry);
    assert_eq!(applies(&reviewed), 0);
    let again = reviewed.retry_script(&board).unwrap();
    assert_eq!(body(&again.request), request("cto-pair.json", LAST));
    assert_eq!(reviewed.script(&board), Disclosure::Loading);
    assert_eq!(applies(&reviewed), 0);
    assert_eq!(
        reviewed.script_answered(&here(), again.ticket, recorded_range("cto-pair.json", LAST)),
        None
    );
    assert!(matches!(reviewed.script(&board), Disclosure::Shown(_)));
    assert_eq!(applies(&reviewed), 1);
    assert_eq!(
        SOURCE_FAILED,
        "Couldn\u{2019}t read this version\u{2019}s source code."
    );
    assert_eq!(
        reading("1.0.0"),
        "Reading the source for version 1.0.0\u{2026}"
    );
}

#[test]
fn a_refused_read_ends_the_review_even_once_closed() {
    for (name, case, code, words) in [
        (
            "cto-pair.json",
            "source-unknown",
            Code::SourceUnknown,
            MISMATCH,
        ),
        (
            "refusals.json",
            "source-mismatch",
            Code::SourceMismatch,
            MISMATCH,
        ),
        (
            "states.json",
            "source-replaced",
            Code::ReviewReplaced,
            CHANGED,
        ),
        (
            "states.json",
            "source-expired",
            Code::ReviewExpired,
            EXPIRED,
        ),
    ] {
        let (mut reviewed, board, asked) = opened_board();
        let reply = source_reply(result(name, case));
        assert_eq!(reviewed.script_answered(&here(), asked.ticket, reply), None);
        assert_ended(reviewed, &board, Invalid::Refused(code), words);
    }
}

#[test]
fn an_answer_the_review_no_longer_waits_for_is_dropped() {
    let first = || recorded_range("cto-pair.json", FIRST);

    // Its disclosure was closed.
    let (mut reviewed, board, asked) = opened_board();
    reviewed.close_script(&board);
    assert_eq!(
        reviewed.script_answered(&here(), asked.ticket, first()),
        None
    );
    assert_eq!(reviewed.script(&board), Disclosure::Closed);
    assert_eq!((reviewed.invalid(), applies(&reviewed)), (None, 1));

    // It came over another connection, or for another opening; even one
    // that would end the review changes nothing.
    let (mut reviewed, board, asked) = opened_board();
    let elsewhere = Answered {
        route: "workshop".into(),
        opening: OPENING,
    };
    let earlier = Answered {
        route: ROUTE.into(),
        opening: OPENING - 1,
    };
    for answered in [&elsewhere, &earlier] {
        assert_eq!(
            reviewed.script_answered(answered, asked.ticket, first()),
            None
        );
        let refused = source_reply(result("cto-pair.json", "source-unknown"));
        assert_eq!(
            reviewed.script_answered(answered, asked.ticket, refused),
            None
        );
    }
    assert_eq!(reviewed.script(&board), Disclosure::Loading);
    assert_eq!(reviewed.invalid(), None);

    // Its read was asked again: the first ticket is spent.
    assert_eq!(
        reviewed.script_answered(&here(), asked.ticket, no_answer()),
        None
    );
    let again = reviewed.retry_script(&board).unwrap();
    assert_eq!(
        reviewed.script_answered(&here(), asked.ticket, first()),
        None
    );
    assert_eq!(reviewed.script(&board), Disclosure::Loading);
    assert!(
        reviewed
            .script_answered(&here(), again.ticket, first())
            .is_some()
    );

    // It was asked by another review of the same change.
    let (_, _, theirs) = opened_board();
    let (mut reviewed, board, ours) = opened_board();
    assert_ne!(theirs.ticket, ours.ticket);
    assert_eq!(
        reviewed.script_answered(&here(), theirs.ticket, first()),
        None
    );
    assert_eq!(reviewed.script(&board), Disclosure::Loading);

    // The review has ended.
    let (mut reviewed, board, asked) = opened_board();
    let remind = source_ref("<source-2>");
    let other = reviewed.open_script(&remind).unwrap();
    let refused = source_reply(result("refusals.json", "source-mismatch"));
    assert_eq!(
        reviewed.script_answered(&here(), other.ticket, refused),
        None
    );
    assert_eq!(
        reviewed.script_answered(&here(), asked.ticket, first()),
        None
    );
    assert_eq!(reviewed.script(&board), Disclosure::Closed);
    assert_eq!(
        reviewed.invalid(),
        Some(&Invalid::Refused(Code::SourceMismatch))
    );
}
