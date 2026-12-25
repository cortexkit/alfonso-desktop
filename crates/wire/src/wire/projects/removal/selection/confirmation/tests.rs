//! Giving the choices back from a preview still on its way, and from a
//! removal that was built but never sent.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::wire::projects::removal::{Target, review::GroupId, selection::Reading};

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const PROJECT: &str = "pj-removal-receipt";
/// Both recorded reviews expire at this time.
const END: u64 = 1_802_592_000_000;
const NOW: u64 = END - 1;

fn served(case: &str) -> Value {
    let rows: Vec<Value> =
        serde_json::from_str(fixture!("project-removal-v1/served.json")).unwrap();
    rows.into_iter().find(|row| row["case"] == case).unwrap()
}

/// Both services' recorded reviews, answered for each of the two computers.
fn selection() -> Selection {
    let (mut reading, queries) = Reading::start(PROJECT, &[A.into(), B.into()]).unwrap();
    for query in queries {
        let mut answer: Value = match query.request().op().far_module() {
            Some("magic-context") => {
                serde_json::from_str(fixture!("mc-project-removal-v2/review-sharing-on.json"))
                    .unwrap()
            }
            Some("prefrontal") => serde_json::from_str::<Value>(fixture!(
                "prefrontal-project-removal-v1.1/review.json"
            ))
            .unwrap()["reply"]
                .take(),
            other => panic!("no initial review from {other:?}"),
        };
        answer["result"]["computer"] = json!(query.computer());
        reading
            .accept(query, &serde_json::to_vec(&answer).unwrap())
            .unwrap();
    }
    reading.finish(NOW).unwrap()
}

/// The recorded reviewed preview without its reviewed parts, and with a
/// digest of its own: the registration-only preview the person saw first.
fn registration() -> Plan {
    let mut body = served("preview-reviewed-groups")["reply"]["result"].take();
    let members = body.as_object_mut().unwrap();
    members.remove("affected");
    members.remove("operator_summary");
    body["plan_digest"] = json!("fe".repeat(32));
    removal::preview(
        &Target::Project(PROJECT.into()),
        Ok(serde_json::to_vec(&json!({ "result": body })).unwrap()),
    )
    .unwrap()
}

/// The recorded reviewed preview, with affected rows written from the
/// request's own entries.
fn reply_for(request: &Request) -> Result<Vec<u8>, CallError> {
    let name = |id: &Value| if id == A { "Studio" } else { "Workshop" };
    let rows: Vec<Value> = request.params()["owners"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            let ids = match entry.get("shared_with") {
                Some(list) => list.as_array().unwrap().clone(),
                None => vec![entry["computer"].clone()],
            };
            let computers: Vec<_> = ids
                .iter()
                .map(|id| json!({"id": id, "name": name(id)}))
                .collect();
            json!({
                "computers": computers,
                "module": entry["module"],
                "scope": entry["scope"],
                "selected_groups": entry["selected"].as_array().unwrap().len(),
            })
        })
        .collect();
    let mut reply = served("preview-reviewed-groups")["reply"].take();
    reply["result"]["affected"] = json!(rows);
    Ok(serde_json::to_vec(&reply).unwrap())
}

#[test]
fn a_preview_on_its_way_gives_back_its_choices_and_gives_up_its_reply() {
    let mut s = selection();
    s.set(A, GroupId::Notes, true).unwrap();
    let first = s.into_preview(NOW).unwrap();
    let asked = first.request().clone();
    assert!(first.selection().checked(A, GroupId::Notes));

    let mut s = first.into_selection();
    assert!(
        s.checked(A, GroupId::Notes),
        "the choices come back as they were"
    );
    assert_eq!(s.preview(NOW).unwrap(), asked);
    s.set(A, GroupId::Notes, false).unwrap();
    let second = s.into_preview(NOW).unwrap();
    assert_ne!(second.request(), &asked);

    // The reply written for the given-up request doesn't describe the new
    // one, so it can't confirm it.
    let stale = reply_for(&asked);
    assert_eq!(
        second.accept(&registration(), stale, NOW).err(),
        Some(Failure::Reply(removal::Failure::Unreadable))
    );

    let third = selection().into_preview(NOW).unwrap();
    let reply = reply_for(third.request());
    let reviewed = third.accept(&registration(), reply, NOW).unwrap();
    assert!(!reviewed.selection().checked(A, GroupId::Notes));
}

#[test]
fn a_built_removal_gives_back_its_choices_only_until_its_first_send() {
    let reviewed = |s: Selection| {
        let pending = s.into_preview(NOW).unwrap();
        let reply = reply_for(pending.request());
        pending.accept(&registration(), reply, NOW).unwrap()
    };
    let mut s = selection();
    s.set(A, GroupId::Notes, true).unwrap();
    let asked = s.preview(NOW).unwrap();
    let attempt = reviewed(s).into_attempt(A, 1, "key-1", NOW).unwrap();
    let Ok(back) = attempt.into_selection() else {
        panic!("a removal never sent gives its choices back");
    };
    assert_eq!(back.preview(NOW).unwrap(), asked);

    let mut attempt = reviewed(back).into_attempt(A, 1, "key-2", NOW).unwrap();
    let press = attempt.press_revision();
    let (sent, ticket) = attempt.dispatch(A, 1, press, NOW).unwrap();
    let Err(attempt) = attempt.into_selection() else {
        panic!("a sent removal keeps its choices");
    };
    let mut attempt = *attempt;
    assert_eq!(attempt.stage(), Stage::Sending);
    assert_eq!(attempt.key(), "key-2");
    // The attempt handed back still takes its own answer.
    assert!(matches!(
        attempt.complete(ticket, Err(CallError::OutcomeUnknown("lost".into()))),
        Completion::Failed(removal::Failure::NoAnswer)
    ));
    let Err(attempt) = attempt.into_selection() else {
        panic!("an unknown outcome may have removed the project");
    };
    // A press on Try removal again repeats the same bytes.
    let mut attempt = *attempt;
    let press = attempt.press_revision();
    let (again, _) = attempt.dispatch(A, 1, press, NOW).unwrap();
    assert_eq!(again.body(), sent.body());
}
