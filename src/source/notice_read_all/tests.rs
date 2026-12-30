use std::cell::{Cell, RefCell};

use serde_json::json;
use subc_protocol::ErrorBody;

use super::*;

fn reply(body: Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(&body).unwrap())
}

fn refuse(code: &str) -> CallError {
    CallError::Module(ErrorBody {
        code: code.into(),
        message: "No mark was taken.".into(),
        detail: None,
    })
}

fn unread(id: u64, at: i64, muted: bool) -> Value {
    json!({"id": id, "state": "unread", "updatedAt": at, "muted": muted})
}

fn recorded_read(through: Value) -> Value {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../fixtures/notice-app-v1-0115/notice-app.json"
    ))
    .unwrap();
    vectors["samples"]
        .as_array()
        .unwrap()
        .iter()
        .find(|sample| {
            sample["request"]["method"] == "notice.read"
                && sample["request"]["params"]["throughMs"] == through
        })
        .expect("the recorded bulk mark")
        .clone()
}

#[tokio::test]
async fn notices_bulk_mark_uses_one_request_for_the_bound_cutoff() {
    let sample = recorded_read(json!(10));
    let calls = RefCell::new(Vec::new());
    let result = mark_all(
        10,
        |op, params| {
            calls.borrow_mut().push((op, params));
            std::future::ready(reply(sample["reply"].clone()))
        },
        |_| panic!("a bulk reply must not send per-notice marks"),
    )
    .await;
    assert_eq!(result, Ok(Marked::Bulk));
    assert_eq!(
        calls.into_inner(),
        [(Op::CoreNoticeRead, sample["request"]["params"].clone())]
    );
}

#[tokio::test]
async fn notices_bulk_refused_uncertain_or_wrong_cutoff_never_walks() {
    let invalid = recorded_read(json!("10"));
    let invalid = serde_json::from_value(invalid["reply"]["error"].clone()).unwrap();
    let wrong_cutoff = recorded_read(json!(10));
    for response in [
        Err(CallError::Module(invalid)),
        Err(refuse("notice.forbidden")),
        Err(CallError::OutcomeUnknown("connection lost".into())),
        reply(wrong_cutoff["reply"].clone()),
    ] {
        let response = RefCell::new(Some(response));
        let result = mark_all(
            19,
            |op, params| {
                assert_eq!((op, params), (Op::CoreNoticeRead, json!({"throughMs": 19})));
                std::future::ready(response.borrow_mut().take().expect("only one request"))
            },
            |_| panic!("nothing was confirmed"),
        )
        .await;
        assert!(result.is_err());
    }
}

#[tokio::test]
async fn notices_fallback_marks_two_pages_once_and_leaves_new_arrivals_unread() {
    let calls = RefCell::new(Vec::new());
    let marked = RefCell::new(Vec::new());
    let result = mark_all(
        19,
        |op, params| {
            calls.borrow_mut().push((op, params.clone()));
            std::future::ready(match (op, params.get("cursor").and_then(Value::as_str)) {
                (Op::CoreNoticeRead, _) if params.get("throughMs").is_some() => {
                    Err(refuse("notice.not_found"))
                }
                (Op::CoreNoticeList, None) => reply(json!({"result": {
                    "notices": [unread(4, 20, false), unread(3, 19, true)], "nextCursor": "older"
                }})),
                (Op::CoreNoticeList, Some("older")) => reply(json!({"result": {
                    "notices": [unread(3, 19, true), unread(2, 18, false)], "nextCursor": "older"
                }})),
                (Op::CoreNoticeRead, _) => {
                    // A concurrent mark is answered with the same receipt.
                    reply(json!({"result": {"id": params["noticeId"], "state": "read"}}))
                }
                _ => panic!("unexpected call: {op:?} {params}"),
            })
        },
        |id| marked.borrow_mut().push(id),
    )
    .await;
    assert_eq!(result, Ok(Marked::ById));
    assert_eq!(marked.into_inner(), [3, 2]);
    assert_eq!(
        calls.into_inner(),
        [
            (Op::CoreNoticeRead, json!({"throughMs": 19})),
            (Op::CoreNoticeList, json!({"limit": 200})),
            (Op::CoreNoticeList, json!({"limit": 200, "cursor": "older"})),
            (Op::CoreNoticeRead, json!({"noticeId": 3})),
            (Op::CoreNoticeRead, json!({"noticeId": 2})),
        ]
    );
}

#[tokio::test]
async fn notices_fallback_drains_only_the_started_four_on_refusal_or_lost_reply() {
    for failure in [
        refuse("notice.forbidden"),
        CallError::OutcomeUnknown("connection lost".into()),
    ] {
        let failure = RefCell::new(Some(failure));
        let sent = RefCell::new(Vec::new());
        let marked = RefCell::new(Vec::new());
        let in_flight = Cell::new(0);
        let most = Cell::new(0);
        let result = mark_all(
            10,
            |op, params: Value| {
                let (failure, sent, in_flight, most) = (&failure, &sent, &in_flight, &most);
                async move {
                    match op {
                        Op::CoreNoticeRead if params.get("throughMs").is_some() => {
                            Err(refuse("notice.not_found"))
                        }
                        Op::CoreNoticeList => reply(json!({"result": {
                            "notices": (1..=9).map(|id| unread(id, 10, false)).collect::<Vec<_>>(),
                            "nextCursor": null
                        }})),
                        Op::CoreNoticeRead => {
                            let id = params["noticeId"].as_u64().unwrap();
                            sent.borrow_mut().push(id);
                            in_flight.set(in_flight.get() + 1);
                            most.set(most.get().max(in_flight.get()));
                            tokio::task::yield_now().await;
                            in_flight.set(in_flight.get() - 1);
                            if id == 6 {
                                Err(failure.borrow_mut().take().expect("no resend"))
                            } else {
                                reply(json!({"result": {"id": id, "state": "read"}}))
                            }
                        }
                        _ => unreachable!(),
                    }
                }
            },
            |id| marked.borrow_mut().push(id),
        )
        .await;
        assert!(result.is_err());
        assert_eq!(most.get(), 4);
        assert_eq!(sent.into_inner(), [1, 2, 3, 4, 5, 6, 7, 8]);
        let mut marked = marked.into_inner();
        marked.sort_unstable();
        assert_eq!(marked, [1, 2, 3, 4, 5, 7, 8]);
    }
}
