use serde_json::json;
use sha2::{Digest, Sha256};

use super::*;

const SUMS: &str = include_str!("../../../../../fixtures/worker-roles-v1/SHA256SUMS");

/// Every pinned sample, by its file name.
const SAMPLES: [(&str, &str); 6] = [
    (
        "before-first-read.json",
        include_str!("../../../../../fixtures/worker-roles-v1/before-first-read.json"),
    ),
    (
        "computer-no-pin.json",
        include_str!("../../../../../fixtures/worker-roles-v1/computer-no-pin.json"),
    ),
    (
        "computer-pin.json",
        include_str!("../../../../../fixtures/worker-roles-v1/computer-pin.json"),
    ),
    (
        "invalid-pin.json",
        include_str!("../../../../../fixtures/worker-roles-v1/invalid-pin.json"),
    ),
    (
        "persona-delegate.json",
        include_str!("../../../../../fixtures/worker-roles-v1/persona-delegate.json"),
    ),
    (
        "persona-unread.json",
        include_str!("../../../../../fixtures/worker-roles-v1/persona-unread.json"),
    ),
];

fn sample(name: &str) -> Value {
    let (_, text) = SAMPLES
        .iter()
        .find(|(file, _)| file.strip_suffix(".json") == Some(name))
        .unwrap_or_else(|| panic!("no sample {name}"));
    serde_json::from_str(text).unwrap()
}

/// The sample's result as Prefrontal's route sends it live: wrapped in
/// `{"result": …}`, with nothing else beside it.
fn live(name: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({"result": sample(name)["result"]})).unwrap()
}

fn decoded(name: &str) -> Vec<Contract> {
    roles(&live(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
}

#[test]
fn the_pinned_samples_are_the_producers_bytes() {
    for (file, text) in SAMPLES {
        let listed = SUMS
            .lines()
            .find_map(|line| line.split_once("  ").filter(|(_, path)| *path == file))
            .map(|(sum, _)| sum.to_owned());
        assert_eq!(listed, Some(hex::encode(Sha256::digest(text))), "{file}");
    }
    assert_eq!(
        SUMS.lines().count(),
        SAMPLES.len(),
        "every listed sample is pinned"
    );
}

/// Every sample decodes whole, three contracts in Prefrontal's fixed order.
#[test]
fn every_sample_decodes_as_sent_live() {
    for (file, _) in SAMPLES {
        let name = file.strip_suffix(".json").unwrap();
        let contracts: Vec<String> = decoded(name).into_iter().map(|c| c.contract).collect();
        assert_eq!(contracts, [MASONS, SIDEKICKS, PANELISTS], "{name}");
    }
}

/// A body that isn't wrapped in `{"result": …}` isn't Prefrontal's reply.
#[test]
fn a_bare_body_is_not_read() {
    let bare = serde_json::to_vec(&sample("computer-pin")["result"]).unwrap();
    assert!(roles(&bare).is_err());
}

#[test]
fn each_role_and_source_is_read() {
    let pin = decoded("computer-pin");
    assert_eq!(pin[0].role, Some(Role::Builtin));
    assert_eq!(pin[0].source, Some(Source::Builtin));
    assert_eq!(pin[0].state, State::Ok);
    assert_eq!(
        pin[1].role,
        Some(Role::Catalog {
            package: "@example/computer-reader".into(),
            version: "1.0.0".into(),
        })
    );
    assert_eq!(pin[1].source, Some(Source::Computer));
    assert_eq!(pin[1].reason, None);
    let delegate = decoded("persona-delegate");
    assert_eq!(delegate[1].source, Some(Source::Persona));
    let unknown = decoded("before-first-read");
    assert!(
        unknown
            .iter()
            .all(|c| c.role.is_none() && c.source.is_none() && c.state == State::Unknown)
    );
    let invalid = decoded("invalid-pin");
    assert_eq!(invalid[0].state, State::Invalid);
    assert_eq!(invalid[0].source, Some(Source::Computer));
    assert_eq!(invalid[0].reason.as_deref(), Some("catalog_role_invalid"));
}

/// One contract this app can't read is left out; the others still show,
/// those after it too.
#[test]
fn an_unreadable_contract_costs_only_itself() {
    let names = |reply: &Value| -> Vec<String> {
        roles(&serde_json::to_vec(reply).unwrap())
            .unwrap()
            .into_iter()
            .map(|c| c.contract)
            .collect()
    };
    let mut reply = json!({"result": sample("computer-pin")["result"]});
    reply["result"]["contracts"][1]["role"] = json!("borrowed");
    assert_eq!(names(&reply), [MASONS, PANELISTS]);
    let mut reply = json!({"result": sample("computer-pin")["result"]});
    reply["result"]["contracts"][0]["state"] = json!("warming_up");
    assert_eq!(names(&reply), [SIDEKICKS, PANELISTS]);
}

/// A source word this app doesn't know keeps the row and its role.
#[test]
fn an_unknown_source_keeps_the_row() {
    let mut reply = json!({"result": sample("computer-pin")["result"]});
    reply["result"]["contracts"][1]["source"] = json!("project");
    let contracts = roles(&serde_json::to_vec(&reply).unwrap()).unwrap();
    assert_eq!(contracts.len(), 3);
    assert_eq!(contracts[1].source, Some(Source::Other));
    assert!(matches!(contracts[1].role, Some(Role::Catalog { .. })));
}

#[test]
fn the_read_request_is_the_samples() {
    let request = read("agent_00000001");
    assert_eq!(request.op(), Op::CoreWorkerRoles);
    assert_eq!(Op::CoreWorkerRoles.name(), "worker.roles");
    assert_eq!(request.params(), &sample("persona-delegate")["request"]);
}
