//! The kind preview's requests and replies against the served samples in
//! `fixtures/project-pack-v1/kind-preview.json`: Entorhinal's paired phone
//! route and Direct route, answering the same requests.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::super::{Op, Request};
use super::*;

const SERVED: &str = include_str!("../../../../../../fixtures/project-pack-v1/kind-preview.json");

fn cases() -> Vec<Value> {
    serde_json::from_str(SERVED).unwrap()
}

/// The served reply as the app's call gives it: the bytes of a result, or a
/// module's refusal.
fn served(reply: &Value) -> Result<Vec<u8>, CallError> {
    if reply.get("result").is_some() {
        Ok(serde_json::to_vec(reply).unwrap())
    } else {
        Err(CallError::Module(
            serde_json::from_value(reply.clone()).unwrap(),
        ))
    }
}

#[test]
fn kind_preview_sends_the_served_requests_with_the_kind_alone() {
    let cases = cases();
    assert_eq!(cases.len(), 12, "every served case is checked");
    let mut checked = 0;
    for case in &cases {
        let params = &case["request"];
        assert_eq!(case["method"], "project.pack_change_preview");
        if params.get("name").is_some() {
            continue;
        }
        let request = kind_change_preview(
            params["project_id"].as_str().unwrap(),
            params["domain"].as_str(),
        );
        assert_eq!(request.op(), Op::ProjectPackChangePreview);
        assert_eq!(request.params(), params, "{}", case["case"]);
        checked += 1;
    }
    assert_eq!(checked, 10);
    // No kind is an explicit null, never a missing member: Entorhinal reads
    // a request without `domain` as a preview of clearing the pack.
    let none = kind_change_preview("served-project", None);
    assert_eq!(
        none.params(),
        &json!({"domain": null, "project_id": "served-project"})
    );
    assert_ne!(
        none,
        super::super::pack_change_preview("served-project", None)
    );
}

#[test]
fn kind_preview_reads_every_served_reply() {
    for case in cases() {
        let name = case["case"].as_str().unwrap();
        let request = Request::new(Op::ProjectPackChangePreview, case["request"].clone());
        let reply = kind_preview_reply(&request, served(&case["reply"]));
        if name.ends_with("-with-pack-name") {
            // A request naming a kind and a pack is refused with the same
            // code an older build gives, but says nothing of that build.
            assert_eq!(reply, KindPreviewReply::Failed, "{name}");
        } else {
            let KindPreviewReply::Read(preview) = reply else {
                panic!("{name} wasn't read: {reply:?}")
            };
            assert_eq!(preview.project_id, "served-project");
            assert_eq!(preview.target_pack, None);
        }
    }
}

#[test]
fn only_a_refusal_of_the_kind_alone_says_the_computer_cant_preview_a_kind() {
    let invalid = || {
        served(&json!({"code":"invalid_params","detail":null,"message":"unknown field `domain`"}))
    };
    for domain in [Some("@example/domain-clear"), None] {
        let request = kind_change_preview("served-project", domain);
        assert_eq!(
            kind_preview_reply(&request, invalid()),
            KindPreviewReply::Unsupported
        );
    }
    let request = kind_change_preview("served-project", Some("@example/domain-clear"));
    for other in [
        served(&json!({"code":"unavailable","detail":null,"message":"not available"})),
        served(&json!({"code":"not_found","detail":null,"message":"no such project"})),
        Err(CallError::NotSent("no route".into())),
        Ok(b"{\"result\":{\"affected\":3}}".to_vec()),
        Ok(b"not json".to_vec()),
    ] {
        assert_eq!(
            kind_preview_reply(&request, other),
            KindPreviewReply::Failed
        );
    }
    // A pack's own preview refused the same way is not a kind preview.
    let pack = super::super::pack_change_preview("served-project", None);
    assert_eq!(
        kind_preview_reply(&pack, invalid()),
        KindPreviewReply::Failed
    );
}
