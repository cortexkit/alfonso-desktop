use serde_json::Value;
use subc_client_rs::CallError;

use super::*;

/// One served sample: its case, the request the app sends, and the reply
/// as the call returns it.
pub(in crate::wire::projects) struct Served {
    pub case: String,
    pub request: Value,
    pub result: Result<Vec<u8>, CallError>,
}

/// The samples of `file`, a list of served records. A refusal is recorded
/// as an object, or in some records as that object's JSON text.
pub(in crate::wire::projects) fn served(file: &str) -> Vec<Served> {
    let all: Vec<Value> = serde_json::from_str(file).unwrap();
    all.into_iter()
        .map(|record| {
            let case = record["case"].as_str().unwrap().to_owned();
            let request = serde_json::from_str(record["request_bytes"].as_str().unwrap()).unwrap();
            let result = match record["outcome"].as_str().unwrap() {
                "response" => Ok(record["reply_bytes"].as_str().unwrap().as_bytes().to_vec()),
                "error" => {
                    let error = match &record["error"] {
                        Value::String(text) => serde_json::from_str(text).unwrap(),
                        error => error.clone(),
                    };
                    Err(CallError::Module(serde_json::from_value(error).unwrap()))
                }
                other => panic!("{case}: an outcome these tests don't know: {other}"),
            };
            Served {
                case,
                request,
                result,
            }
        })
        .collect()
}

pub(in crate::wire::projects) fn body(request: &Request) -> Value {
    serde_json::from_slice(&request.body()).unwrap()
}

/// The app's one call of the use samples: the request it builds is the one
/// served, and the reply reads as the users Entorhinal sent, in its order.
#[test]
fn used_by_samples_decode_on_the_apps_route() {
    let samples: Vec<Served> = served(fixture!("catalog-use-v1.1/served.json"))
        .into_iter()
        .filter(|sample| sample.request["method"] == "catalog.used_by")
        .collect();
    assert_eq!(samples.len(), 2);
    for sample in samples {
        let package = sample.request["params"]["package"].as_str().unwrap();
        let built = used_by(package);
        assert_eq!(built.op(), Op::CatalogUsedBy);
        assert_eq!(body(&built), sample.request, "{}", sample.case);
        let reply = used_by_reply(&sample.result.unwrap()).unwrap();
        assert_eq!(reply.package, "@example/catalog-use");
        let agent = User {
            kind: UserKind::Agent,
            id: "agent_0000000000000042".into(),
        };
        let owners: Vec<&str> = reply.users.iter().map(|one| one.owner.as_str()).collect();
        match sample.case.as_str() {
            "read-from-peer" => assert_eq!(owners, ["basal"]),
            // One Alfonso reported by two modules is two rows.
            "plexus-remote-used-by" => assert_eq!(owners, ["basal", "plexus"]),
            other => panic!("a used_by case these tests don't know: {other}"),
        }
        for one in &reply.users {
            assert_eq!(one.user, agent);
            assert_eq!(one.detach, Detach::Auto);
            assert_eq!(one.package, None);
        }
    }
}

/// A user, owner or detach newer than the app still reads, as the kind it
/// has no words for, so one new row doesn't lose the whole list.
#[test]
fn a_newer_user_kind_still_reads() {
    let reply = br#"{"result":{"package":"@a/b","users":[
        {"user":{"kind":"phone","id":"p1"},"owner":"callosum","detach":"later"},
        {"user":{"kind":"kind","id":"@cortexkit/domain-software"},"owner":"entorhinal","detach":"refuse"}
    ]}}"#;
    let reply = used_by_reply(reply).unwrap();
    assert_eq!(reply.users[0].user.kind, UserKind::Other);
    assert_eq!(reply.users[0].detach, Detach::Other);
    assert_eq!(reply.users[1].user.kind, UserKind::Kind);
    assert_eq!(reply.users[1].detach, Detach::Refuse);
}

/// Every refusal reads in words, never as its code.
#[test]
fn refusals_read_in_words() {
    for code in [
        "peer_build_too_old",
        "not_a_root",
        "diff_too_large",
        "operator_approval_stale",
        "operator_declined",
        "something_new",
    ] {
        let words = words(code);
        assert!(!words.contains('_'), "{code}: {words}");
        assert!(words.ends_with('.'), "{code}: {words}");
    }
    assert_eq!(words("unknown_method"), NOT_OFFERED);
}
