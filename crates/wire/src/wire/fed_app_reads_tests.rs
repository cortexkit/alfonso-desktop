//! Prefrontal's recorded replies to a paired desktop (`fed-app-reads-v1`),
//! each read by the reader the app reads that operation's reply with. A
//! reply must be read whole, with no row this app could not read, and the
//! refusal a paired computer's own route gets must read as a refusal.

use base64::Engine as _;
use serde_json::Value;
use subc_client_rs::CallError;

use super::conn::PairedError;
use super::{Op, artifacts, ask_keep, asks, board, details, graph, page, reviews, snapshot};

fn sample(file: &str) -> Value {
    serde_json::from_str(file).expect("a sample is JSON")
}
/// A sample's reply, as the bytes that arrive: a query's whole success
/// body, or a watch's frame.
fn reply(sample: &Value) -> Vec<u8> {
    serde_json::to_vec(&sample["reply"]).expect("a reply encodes")
}

fn check(name: &str, outcome: Result<(), String>, results: &mut Vec<(String, Result<(), String>)>) {
    results.push((name.to_owned(), outcome));
}

/// `Ok` when nothing was unreadable.
fn whole(unreadable: Vec<String>) -> Result<(), String> {
    if unreadable.is_empty() {
        Ok(())
    } else {
        Err(format!("unreadable: {unreadable:?}"))
    }
}

/// A list page read into a list, which must hold a row.
fn listed(page: artifacts::Page) -> Result<(), String> {
    let mut held = artifacts::Artifacts::default();
    held.apply_page("list", true, Ok(page), &[]);
    if held.by_agent["list"].rows.is_empty() {
        Err("no row listed".into())
    } else {
        Ok(())
    }
}

fn snapshot_frame(
    op: Op,
    bytes: &[u8],
    decode: fn(&[u8]) -> super::SnapshotResult<artifacts::Page>,
) -> Result<(), String> {
    match super::read_snapshot(op, bytes, decode)? {
        super::SnapshotEvent::Versioned(_, page, unreadable, _) => {
            whole(unreadable)?;
            listed(page)
        }
        _ => Err("not a snapshot frame".into()),
    }
}

#[tokio::test]
async fn every_paired_desktop_reply_reads_whole() {
    let mut results = Vec::new();

    let list = sample(fixture!("fed-app-reads-v1/ask.list_pending_for_user.json"));
    check(
        "ask.list_pending_for_user",
        asks::pending(&reply(&list)).and_then(|(rows, unreadable)| {
            whole(unreadable)?;
            if rows.is_empty() {
                Err("no ask".into())
            } else {
                Ok(())
            }
        }),
        &mut results,
    );

    let watch = sample(fixture!("fed-app-reads-v1/ask.watch_pending_for_user.json"));
    let source = asks::source();
    check(
        "ask.watch_pending_for_user",
        snapshot::notice(&reply(&watch), source.key, source.row).and_then(
            |(notice, unreadable)| {
                whole(unreadable)?;
                match notice {
                    snapshot::Notice::StartOver => Ok(()),
                    other => Err(format!("not a start over: {other:?}")),
                }
            },
        ),
        &mut results,
    );

    // An ask still open when it was read: the reader reads it whole, and
    // says it has not closed, so an ask card goes on waiting for its end.
    let get = sample(fixture!("fed-app-reads-v1/ask.get.json"));
    check(
        "ask.get",
        match asks::closed(&reply(&get)) {
            Ok(_) => Ok(()),
            Err(reason) if reason.ends_with("has not closed") => Ok(()),
            Err(reason) => Err(reason),
        },
        &mut results,
    );

    let keep = sample(fixture!("fed-app-reads-v1/ask.keep_for_later.json"));
    let note = keep["request"]["params"]["note"]
        .as_str()
        .unwrap_or_default();
    check(
        "ask.keep_for_later",
        ask_keep::outcome(&ask_keep::Keep::with_note(note), Ok(reply(&keep)))
            .map_err(|refused| refused.reason)
            .and_then(|kept| kept.map(|_| ()).ok_or_else(|| "not kept".to_owned())),
        &mut results,
    );

    // The samples also hold `ask.resolve_user_ask`, which isn't read here: this
    // app dismisses a question only with the operation that names the revision
    // it showed.
    for (file, op, text) in [
        (
            fixture!("fed-app-reads-v1/ask.persist_answer.json"),
            Op::CoreAskAnswer,
            "ask.persist_answer",
        ),
        (
            fixture!("fed-app-reads-v1/ask.request_clarification.json"),
            Op::CoreAskClarify,
            "ask.request_clarification",
        ),
    ] {
        let taken = sample(file);
        let mut outcome = asks::send_outcome(op, Ok(reply(&taken)))
            .map(|_| ())
            .map_err(|refused| refused.reason);
        // The answer's retry on a reconnected route is taken the same way.
        if outcome.is_ok() && !taken["retryReply"].is_null() {
            let retry = serde_json::to_vec(&taken["retryReply"]).expect("a reply encodes");
            outcome = asks::send_outcome(op, Ok(retry))
                .map(|_| ())
                .map_err(|refused| format!("the retry: {}", refused.reason));
        }
        check(text, outcome, &mut results);
    }

    let artifacts_list = sample(fixture!("fed-app-reads-v1/artifact.list_for_user.json"));
    check(
        "artifact.list_for_user",
        artifacts::decode_artifact_list(&reply(&artifacts_list)).and_then(|(page, unreadable)| {
            whole(unreadable)?;
            listed(page)
        }),
        &mut results,
    );
    let artifacts_watch = sample(fixture!(
        "fed-app-reads-v1/artifact.list_for_user_watch.json"
    ));
    check(
        "artifact.list_for_user_watch",
        snapshot_frame(
            Op::CoreArtifactListForUserWatch,
            &reply(&artifacts_watch),
            artifacts::decode_artifact_list,
        ),
        &mut results,
    );
    let reviews_list = sample(fixture!("fed-app-reads-v1/review.list_for_user.json"));
    check(
        "review.list_for_user",
        artifacts::decode_review_list(&reply(&reviews_list)).and_then(|(page, unreadable)| {
            whole(unreadable)?;
            listed(page)
        }),
        &mut results,
    );
    let reviews_watch = sample(fixture!("fed-app-reads-v1/review.list_for_user_watch.json"));
    check(
        "review.list_for_user_watch",
        snapshot_frame(
            Op::CoreReviewListForUserWatch,
            &reply(&reviews_watch),
            artifacts::decode_review_list,
        ),
        &mut results,
    );

    // The file's description, then its size and bytes, read as the reader
    // reads a stored file: the bytes must match the digest the size gave.
    let stat = sample(fixture!("fed-app-reads-v1/artifact.stat.json"));
    let range = sample(fixture!("fed-app-reads-v1/artifact.read_range.json"));
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(range["reply"]["bodyBase64"].as_str().unwrap_or_default())
        .unwrap_or_default();
    let id = stat["request"]["params"]["artifactId"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let read = artifacts::read_content_with(&artifacts::Address::Artifact(id), |op, _| {
        let answer = match op {
            Op::CoreArtifactStat => Ok(reply(&stat)),
            Op::CoreArtifactRange => Ok(bytes.clone()),
            other => Err(CallError::from(PairedError::Refused {
                code: "unexpected".into(),
                message: format!("{other:?}"),
                detail: None,
            })),
        };
        async move { answer }
    })
    .await;
    let read = read.and_then(|read| {
        if read.verified() {
            Ok(())
        } else {
            Err("the bytes were not verified".into())
        }
    });
    check("artifact.stat", read.clone(), &mut results);
    check("artifact.read_range", read, &mut results);

    let get = sample(fixture!("fed-app-reads-v1/artifact.get.json"));
    check(
        "artifact.get",
        super::decode::<artifacts::Described>(&reply(&get))
            .map(|_| ())
            .map_err(|error| error.to_string()),
        &mut results,
    );

    let bundle = sample(fixture!("fed-app-reads-v1/page.bundle.json"));
    check(
        "page.bundle",
        page::sealed_bundle(&reply(&bundle)).map(|_| ()),
        &mut results,
    );

    for (file, text) in [
        (
            fixture!("fed-app-reads-v1/review.create.json"),
            "review.create",
        ),
        (
            fixture!("fed-app-reads-v1/review.round.json"),
            "review.round",
        ),
    ] {
        check(
            text,
            reviews::decode_sent(&reply(&sample(file))).map(|_| ()),
            &mut results,
        );
    }
    let review = sample(fixture!("fed-app-reads-v1/review.get.json"));
    check(
        "review.get",
        reviews::decode_detail(&reply(&review)).and_then(|(_, unreadable)| whole(unreadable)),
        &mut results,
    );
    let diff = sample(fixture!("fed-app-reads-v1/review.diff.json"));
    check(
        "review.diff",
        reviews::decode_changes(&reply(&diff)).map(|_| ()),
        &mut results,
    );

    let state = sample(fixture!("fed-app-reads-v1/board.state.json"));
    check(
        "board.state",
        board::board(&reply(&state)).map(|_| ()),
        &mut results,
    );
    let agent = sample(fixture!("fed-app-reads-v1/agent.details.json"));
    check(
        "agent.details",
        details::details(&reply(&agent)).and_then(|(_, unreadable)| whole(unreadable)),
        &mut results,
    );
    let work = sample(fixture!("fed-app-reads-v1/work.graph.json"));
    check(
        "work.graph",
        graph::decode_graph(&reply(&work)).and_then(|(_, unreadable)| whole(unreadable)),
        &mut results,
    );

    // A paired computer's own route may not act for the person: its
    // refusal reaches the reader as one, with its code, not as a computer
    // out of reach.
    let refused = sample(fixture!("fed-app-reads-v1/refused-computer.json"));
    let error = CallError::from(PairedError::Refused {
        code: refused["reply"]["code"].as_str().unwrap_or_default().into(),
        message: refused["reply"]["message"]
            .as_str()
            .unwrap_or_default()
            .into(),
        detail: None,
    });
    check(
        "refused-computer",
        match &error {
            CallError::Module(body) if body.code == "operator_carrier_required" => {
                let words = super::describe_core(&error, "this ask", false);
                if words.is_empty() {
                    Err("no words".into())
                } else {
                    Ok(())
                }
            }
            other => Err(format!("not a refusal: {other:?}")),
        },
        &mut results,
    );

    for (name, outcome) in &results {
        println!(
            "{name}: {}",
            match outcome {
                Ok(()) => "pass".to_owned(),
                Err(reason) => format!("FAIL {reason}"),
            }
        );
    }
    assert_eq!(results.len(), 22, "one result per sample");
    let failed: Vec<_> = results
        .iter()
        .filter(|(_, outcome)| outcome.is_err())
        .collect();
    assert!(failed.is_empty(), "{failed:#?}");
}
