//! Replay Credential Vault's desktop sign-in examples offline. Each recorded
//! frame carries the original body as a string, so the reader gets its exact bytes.

use alfonso_core::wire::{connectors, login};
use serde_json::Value;

fn cases() -> Value {
    let pack: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/desktop-mcp-signin-v1/cases.json"
    ))
    .unwrap();
    assert_eq!(pack["v"], "ck-desktop-mcp-signin-samples/v1");
    let cases = &pack["cases"];
    assert_eq!(cases.as_object().unwrap().len(), 11);
    cases.clone()
}

fn body<'a>(case: &'a Value, method: &str, index: usize, frame: &str) -> &'a [u8] {
    assert_eq!(case["method"], method);
    let answer = &case["replies"][index];
    assert_eq!(answer["frame"], frame);
    answer["body_utf8"].as_str().unwrap().as_bytes()
}

#[test]
fn both_completed_sign_ins_appear_in_the_announced_inventory() {
    let cases = cases();
    let notice = connectors::decode_change(body(
        &cases["watch_connector_version"],
        "connectors.watch",
        0,
        "StreamData",
    ))
    .unwrap();
    let bytes = body(
        &cases["list_connectors_after_notice"],
        "connectors.list",
        0,
        "Response",
    );
    let inventory: Value = serde_json::from_slice(bytes).unwrap();
    assert!(!notice.version.is_empty());
    assert_eq!(inventory["result"]["version"], notice.version);
    let rows = connectors::decode_list(bytes).unwrap();
    assert_eq!(
        rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
        [
            "oauth:anthropic",
            "oauth:mcp:mcp.example.test",
            "oauth:mcp:personal",
            "oauth:notion",
        ]
    );
    for (name, index) in [("default_id", 1), ("explicit_id", 2)] {
        let start = &cases[format!("start_{name}")];
        let watch = &cases[format!("watch_{name}")];
        let started = login::decode_start(body(start, "login.start", 0, "Response")).unwrap();
        assert_eq!(started.mode, login::Mode::Loopback);
        let request: Value =
            serde_json::from_slice(&login::watch_request(&started.session).2).unwrap();
        assert_eq!(request["method"], watch["method"]);
        assert_eq!(request["params"], watch["params"]);
        assert_eq!(watch["replies"].as_array().unwrap().len(), 3);
        assert_eq!(
            login::decode_event(body(watch, "login.watch", 0, "StreamData")),
            Ok(login::Event::Waiting)
        );
        let done = login::decode_event(body(watch, "login.watch", 1, "StreamData")).unwrap();
        assert!(matches!(done, login::Event::Done { id, .. } if id == rows[index].id));
        assert!(body(watch, "login.watch", 2, "StreamEnd").is_empty());
        assert_eq!(
            inventory["result"]["rows"][index]["resource"],
            start["params"]["resource"]
        );
    }
}

#[test]
fn none_of_the_address_refusals_starts_a_sign_in() {
    let cases = cases();
    for name in [
        "refuse_missing_resource",
        "refuse_malformed_resource",
        "refuse_resource_for_other_provider",
    ] {
        let bytes = body(&cases[name], "login.start", 0, "Response");
        assert!(
            matches!(
                login::decode_start(bytes),
                Err(connectors::ReplyError::Refused {
                    has_message: true,
                    ..
                })
            ),
            "{name}"
        );
    }
}

#[test]
fn a_provider_wide_answer_cannot_stand_in_for_two_different_server_paths() {
    let cases = cases();
    let refused = body(
        &cases["describe_refuse_invalid_resource"],
        "connect.describe",
        0,
        "Error",
    );
    let error: Value = serde_json::from_slice(refused).unwrap();
    assert_eq!(error["code"], "invalid_params");
    let case = &cases["describe_stored_resources"];
    let bytes = body(case, "connect.describe", 0, "Response");
    let reply: Value = serde_json::from_slice(bytes).unwrap();
    let result = &reply["result"];
    assert!(result["providers"]["mcp"].get("connected").is_none());
    let addresses = case["params"]["resources"].as_array().unwrap();
    assert_eq!(addresses.len(), 2);
    assert_eq!(
        result["resources"][addresses[0].as_str().unwrap()]["connected"],
        true
    );
    assert_eq!(
        result["resources"][addresses[1].as_str().unwrap()]["connected"],
        false
    );
    let team = addresses[0].as_str().unwrap();
    let other = addresses[1].as_str().unwrap();
    let answer = alfonso_core::wire::connect::decode_describe(bytes).unwrap();
    let alfonso_core::wire::connect::Described::PerAddress(generic) = &answer.providers["mcp"]
    else {
        panic!("the generic provider reads as answering per address");
    };
    assert_eq!(generic.display_name, "MCP server");
    assert_eq!(
        generic.mode,
        alfonso_core::wire::login::ProviderMode::Browser
    );
    assert_eq!(answer.providers.len(), 1);
    assert_eq!(answer.resources.get(team), Some(&true));
    assert_eq!(answer.resources.get(other), Some(&false));
    assert_eq!(answer.resources.len(), 2);
    // No other spelling of either path is answered.
    for unasked in [
        "https://MCP.example.test/team/mcp",
        "https://mcp.example.test/team/mcp/",
        "https://mcp.example.test/team",
        "https://mcp.example.test/other/mcp/",
    ] {
        assert_eq!(answer.resources.get(unasked), None, "{unasked}");
    }
    // A provider-wide flag, were the vault to send one either way, is never
    // read: only each exact address answers for itself.
    for wide in [true, false] {
        let mut flagged = reply.clone();
        flagged["result"]["providers"]["mcp"]["connected"] = Value::Bool(wide);
        let flagged = serde_json::to_vec(&flagged).unwrap();
        assert_eq!(
            alfonso_core::wire::connect::decode_describe(&flagged).unwrap(),
            answer
        );
    }
}
