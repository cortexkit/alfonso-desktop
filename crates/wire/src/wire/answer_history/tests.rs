use serde_json::Value;
use subc_protocol::ErrorBody;

use super::*;
use crate::wire::request;

const FILES: [&str; 7] = [
    fixture!("answer-history-v1.1-pretag/pages.json"),
    fixture!("answer-history-v1.1-pretag/members.json"),
    fixture!("answer-history-v1.1-pretag/given.json"),
    fixture!("answer-history-v1.1-pretag/removed.json"),
    fixture!("answer-history-v1.1-pretag/deleted.json"),
    fixture!("answer-history-v1.1-pretag/empty.json"),
    fixture!("answer-history-v1.1-pretag/refusals.json"),
];

/// Every recorded call: its story, its request and its reply.
fn steps() -> Vec<(String, Value, Value)> {
    FILES
        .into_iter()
        .flat_map(|file| {
            let mut file: Value = serde_json::from_str(file).unwrap();
            let steps = file["steps"].take();
            let steps = steps.as_array().unwrap().clone();
            steps.into_iter().map(|mut step| {
                let story = step["story"].as_str().unwrap().to_owned();
                (story, step["request"].take(), step["reply"].take())
            })
        })
        .collect()
}

/// A recorded reply as the connection gives it: an answer's bytes, or a
/// refusal.
fn served(reply: &Value) -> Result<Vec<u8>, CallError> {
    if reply.get("result").is_some() {
        return Ok(serde_json::to_vec(reply).unwrap());
    }
    Err(CallError::Module(ErrorBody {
        code: reply["code"].as_str().unwrap().into(),
        message: reply["message"].as_str().unwrap().into(),
        detail: None,
    }))
}

/// The page recorded as `story`, every entry of it readable.
pub(super) fn recorded(story: &str) -> Page {
    let (_, _, reply) = steps()
        .into_iter()
        .find(|(name, request, reply)| {
            name == story && request["method"] == "consent.history" && reply["result"].is_object()
        })
        .unwrap_or_else(|| panic!("no page {story:?}"));
    let (page, left_out) = page(&served(&reply).unwrap()).unwrap();
    assert!(left_out.is_empty(), "{story}: {left_out:?}");
    page
}

fn entry_of(story: &str, id: &str) -> Entry {
    let page = recorded(story);
    page.entries
        .into_iter()
        .find(|entry| entry.id == id)
        .unwrap_or_else(|| panic!("no {id} in {story}"))
}

#[test]
fn every_recorded_call_reads_as_what_it_shows() {
    let (mut pages, mut deletions, mut refused) = (0, 0, 0);
    for (story, request, reply) in steps() {
        match request["method"].as_str().unwrap() {
            "consent.history" => match read_outcome(served(&reply)) {
                Ok(page) => {
                    pages += 1;
                    let served = &reply["result"];
                    assert_eq!(
                        page.entries.len(),
                        served["entries"].as_array().unwrap().len(),
                        "{story}"
                    );
                    for (entry, served) in page
                        .entries
                        .iter()
                        .zip(served["entries"].as_array().unwrap())
                    {
                        assert_eq!(entry.id, served["id"], "{story}");
                        assert_eq!(entry.answered_at_ms, served["answeredAtMs"], "{story}");
                        assert_eq!(entry.summary, served["summary"], "{story}");
                        assert_eq!(entry.answer, served["choice"]["answer"], "{story}");
                    }
                    assert_eq!(page.next_before.as_deref(), served["next_before"].as_str());
                }
                Err(Failure::Failed(words)) => {
                    refused += 1;
                    assert!(
                        words.ends_with('.') && !words.contains("elicitation"),
                        "{words}"
                    );
                }
                Err(Failure::NeedsUpdate) => panic!("{story}: not a computer without a history"),
            },
            "consent.history_delete" => {
                deletions += 1;
                let expected = if story == "deleted" {
                    Deletion::Deleted
                } else {
                    Deletion::Declined
                };
                assert_eq!(deletion(served(&reply)), expected, "{story}");
            }
            "permissions.revoke" | "fleet.record_publish" => {}
            other => panic!("{story}: unexpected {other}"),
        }
    }
    assert_eq!((pages, deletions, refused), (11, 2, 10));
}

#[test]
fn a_request_names_only_the_filters_that_are_set() {
    let body = |query: &Query, before| {
        let (target, _, body) = request(Op::ConsentHistory, &query.params(before));
        assert!(format!("{target:?}").contains("cingulate"));
        serde_json::from_slice::<Value>(&body).unwrap()
    };
    assert_eq!(
        body(&Query::default(), None),
        json!({"method": "consent.history", "params": {"limit": 50}})
    );
    let narrow = Query {
        answered_by: Some(By::Person),
        agent: Some("agent-marble".into()),
    };
    assert_eq!(
        body(&narrow, Some("h1.1799928000000.8"))["params"],
        json!({"limit": 50, "answered_by": "person", "agent_id": "agent-marble",
               "before": "h1.1799928000000.8"})
    );
    let fonsos = Query {
        answered_by: Some(By::Fonso),
        agent: None,
    };
    assert_eq!(body(&fonsos, None)["params"]["answered_by"], "fonso");
    let (_, _, body) = request(Op::ConsentHistoryDelete, &delete_params());
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        json!({"method": "consent.history_delete", "params": {}})
    );
}

#[test]
fn the_members_of_the_recorded_answers_are_kept_apart() {
    let session = entry_of("first page", "acc_10");
    assert!(session.subject.quick_session);
    assert_eq!(session.subject.fonso(), None);

    let here = entry_of("first page", "acc_9");
    assert!(here.standing && here.answered_by.at_computer);
    assert_eq!(here.answered_by.device, None);

    let part = entry_of("next page", "el_7");
    assert_eq!(part.answer, "Allowed in part");
    assert_eq!(part.refused[0].label, "seed-shop-key");

    let worker = entry_of("next page", "el_3");
    assert!(worker.subject.via_worker);
    assert_eq!(
        worker.subject.worker_title.as_deref(),
        Some("Water the beds")
    );

    let checked = entry_of("last page", "el_1");
    assert!(checked.answered_by.verified);
    assert_eq!(
        checked.answered_by.device_name.as_deref(),
        Some("Zoe's phone")
    );

    let page = recorded("next page");
    let gone = page
        .entries
        .iter()
        .find(|entry| entry.id == "el_4")
        .unwrap();
    assert!(!page.names.contains_key(gone.subject.fonso().unwrap()));
    assert_eq!(gone.subject.label.as_deref(), Some("Birch"));

    let asked = |id: &str| entry_of("rarer members", id);
    assert_eq!(asked("el_5").about, ["agent-cedar", "agent-marble"]);
    let service = asked("el_4").service;
    assert_eq!(service.as_deref(), Some("@example/plugin-mail"));
    assert_eq!(asked("el_3").picked, ["Garden beds", "Garden Club"]);
    assert!(asked("el_2").shortened);
    let gone = asked("el_1").answered_by;
    assert!(gone.device_removed);
    assert_eq!(gone.device_name.as_deref(), Some("Zoe's old phone"));
    assert_eq!(gone.device_kind, Some(DeviceKind::Phone));
    assert_eq!(
        recorded("found by a Fonso it was for").entries[0].id,
        "el_5"
    );
    let command = &session.facts[2];
    assert!(command.code && command.value == "rm -r old-plans");
    assert!(!session.facts[1].code);

    for entry in recorded("the removals").entries {
        assert_eq!(
            (entry.kind.as_str(), entry.answer.as_str()),
            ("permission_removed", "Removed")
        );
    }
    let left = recorded("the list after deleting");
    assert_eq!(left.entries[0].summary, "History deleted");
    assert_eq!(left.next_before, None);
}

/// A page with `entry` beside one that can be read.
fn beside(entry: Value) -> (Page, Vec<String>) {
    let good = json!({"id": "good", "answeredAtMs": 1, "summary": "Read a file",
                      "choice": {"answer": "Allowed once"}});
    let body = json!({"result": {"entries": [entry, good], "names": {}, "servedAtMs": 2}});
    page(&serde_json::to_vec(&body).unwrap()).unwrap()
}

#[test]
fn an_answer_that_cant_be_read_is_left_out_by_its_id_and_the_others_show() {
    for broken in [
        json!({"id": "bad", "summary": "x", "choice": {"answer": "y"}}),
        json!({"id": "bad", "answeredAtMs": 1, "choice": {"answer": "y"}}),
        json!({"id": "bad", "answeredAtMs": 1, "summary": "x", "choice": {"id": "allow"}}),
        json!({"id": "bad", "answeredAtMs": "soon", "summary": "x", "choice": {"answer": "y"}}),
    ] {
        let (page, left_out) = beside(broken.clone());
        assert_eq!(page.entries.len(), 1, "{broken}");
        assert_eq!(page.entries[0].id, "good");
        assert!(left_out[0].contains("bad"), "{left_out:?}");
    }
    assert!(page(br#"{"result":{"names":{}}}"#).is_err());
}

#[test]
fn a_kind_from_a_later_version_and_members_of_the_wrong_form_still_give_a_row() {
    let (page, left_out) = beside(json!({
        "id": "new", "answeredAtMs": 3, "kind": "something_new", "summary": "Do a new thing",
        "choice": {"answer": "Done", "standing": "yes"}, "about": "everybody", "picked": 4,
        "facts": [{"label": "Size"}, 7], "target": "x", "answeredBy": {"kind": "rule"},
    }));
    assert!(left_out.is_empty());
    let entry = &page.entries[0];
    assert_eq!(
        (entry.kind.as_str(), entry.answer.as_str()),
        ("something_new", "Done")
    );
    assert!(entry.about.is_empty() && entry.picked.is_empty() && !entry.standing);
    assert_eq!(entry.answered_by.by, None);
    assert_eq!(entry.facts.len(), 1);
    assert_eq!(entry.facts[0].value, "—");
}

#[test]
fn the_members_that_may_come_are_read_where_they_are() {
    let (page, _) = beside(json!({
        "id": "grant", "answeredAtMs": 3, "summary": "Use Gmail",
        "choice": {"answer": "Always allowed"}, "picked": ["Read mail", "Send mail"],
        "subject": {"agentId": "agent-cedar", "label": "Cedar"},
        "about": ["agent-marble", "agent-cedar"],
        "details": [{"label": "Run", "value": "ls -la", "code": true},
                    {"label": "Command", "value": "in words"}],
        "target": {"kind": "service", "label": "Gmail", "id": "@cortexkit/plugin-gmail"},
        "answeredBy": {"kind": "person", "device": "1", "deviceName": "studio",
                       "deviceKind": "computer", "deviceRemoved": true},
        "shortened": true,
    }));
    let entry = &page.entries[0];
    assert_eq!(entry.about, ["agent-marble"], "never the Fonso that asked");
    assert_eq!(entry.picked, ["Read mail", "Send mail"]);
    assert_eq!(entry.service.as_deref(), Some("@cortexkit/plugin-gmail"));
    assert_eq!(
        entry
            .details
            .iter()
            .map(|fact| fact.code)
            .collect::<Vec<_>>(),
        [true, false],
        "a command is what is marked as one, whatever its label"
    );
    let by = &entry.answered_by;
    assert_eq!(by.device_kind, Some(DeviceKind::Computer));
    assert!(by.device_removed && entry.shortened);
}

#[test]
fn a_deletion_without_an_answer_is_neither_done_nor_refused() {
    assert_eq!(
        deletion(Err(CallError::OutcomeUnknown("gone".into()))),
        Deletion::Unknown
    );
    assert_eq!(deletion(Ok(b"{}".to_vec())), Deletion::Unknown);
    assert!(matches!(
        deletion(Err(CallError::NotSent("no link".into()))),
        Deletion::Refused(_)
    ));
    assert!(delete_options().timeout > crate::wire::call_options().timeout);
}

#[test]
fn a_computer_that_doesnt_share_it_needs_an_update() {
    let error = conn::PairedError::NotSent(conn::PairedFailure::ReadNotShared);
    assert_eq!(read_outcome(Err(error.into())), Err(Failure::NeedsUpdate));
}
