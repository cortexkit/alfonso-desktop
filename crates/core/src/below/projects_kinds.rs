//! Tests of `crate::wire::projects::kinds` that need a page: its words, rows or controls.

use crate::wire::projects::Request;
use crate::wire::projects::kinds::*;
use serde_json::Value;

fn record(file: &str) -> Value {
    let all: Value = serde_json::from_str(file).unwrap();
    all[0].clone()
}

fn reply(record: &Value) -> Vec<u8> {
    serde_json::to_vec(&record["reply"]).unwrap()
}

/// The request the app sends is the one the sample records, under the same
/// operation name.
fn asks_as_recorded(request: &Request, record: &Value) {
    let body: Value = serde_json::from_slice(&request.body()).unwrap();
    assert_eq!(body["method"], record["op"]);
    assert_eq!(body["params"], record["request"]);
}

#[test]
fn github_row_keeps_its_identity_without_a_publisher_in_core() {
    let recorded = record(fixture!("catalog-installed-v1/github-row.json"));
    asks_as_recorded(&installed(), &recorded);
    let bytes = reply(&recorded);
    let github = "github:cortexkit/skills#board-usage";
    let rows = recorded["reply"]["result"]["packages"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    let raw = rows.iter().find(|row| row["name"] == github).unwrap();
    assert_eq!(raw["source"], "github");
    assert_eq!(raw["repository"], "cortexkit/skills");
    assert_eq!(raw["skill"], "board-usage");
    assert_eq!(raw["content_sha256"], "abcdefff".repeat(8));
    assert!(raw.get("publisher").is_none());
    assert!(raw.get("manifest_sha256").is_none());

    let readiness = crate::wire::projects::review::readiness(&bytes)
        .unwrap()
        .rows;
    assert_eq!(readiness.len(), 3);
    let ready_github = readiness.iter().find(|row| row.name == github).unwrap();
    assert_eq!(ready_github.kind, "skill");
    assert_eq!(
        ready_github.version,
        "0123456789abcdef0123456789abcdef01234567"
    );

    let installed = installed_reply(&bytes).unwrap();
    assert!(matches!(installed[2].origin, Origin::Github(_)));
    assert_eq!(
        crate::panes::catalog::approval::installed_publisher(
            &installed,
            github,
            &installed[2].version
        ),
        None
    );
    let publishers: Vec<_> = installed
        .iter()
        .filter_map(|row| match &row.origin {
            Origin::Catalog { publisher } => Some((
                row.name.as_str(),
                publisher.first_party(),
                publisher.scope.clone(),
            )),
            Origin::Github(_) => None,
        })
        .collect();
    assert_eq!(
        publishers,
        [
            ("@cortexkit/flow", false, "@cortexkit".to_owned()),
            ("@cortexkit/persona", false, "@cortexkit".to_owned()),
        ],
        "the flow and persona have the recorded publisher; the GitHub skill has none"
    );
    let identities: Vec<_> = installed.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(
        identities,
        ["@cortexkit/flow", "@cortexkit/persona", github]
    );
}
