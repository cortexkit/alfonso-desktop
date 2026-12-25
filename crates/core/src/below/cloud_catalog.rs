//! Tests of `crate::wire::cloud_catalog` that need a page: its words, rows or controls.

use crate::wire::cloud_catalog::*;
use serde_json::Value;

fn sample(file: &str, path: &str) -> Value {
    let all: Value = serde_json::from_str(file).unwrap();
    path.split('.')
        .fold(all, |value, key| match key.parse::<usize>() {
            Ok(index) => value[index].clone(),
            Err(_) => value[key].clone(),
        })
}

/// A recorded reply as the app's client hands it on.
fn reply(record: &Value) -> Reply {
    let body = match record.get("body_hex") {
        Some(hex) => hex::decode(hex.as_str().unwrap()).unwrap(),
        None => record["body"].as_str().unwrap().as_bytes().to_vec(),
    };
    Reply {
        status: record["status"].as_u64().unwrap() as u16,
        etag: record["headers"]["etag"].as_str().map(str::to_owned),
        body,
    }
}

fn names(packages: &[browse::Package]) -> Vec<&str> {
    packages
        .iter()
        .map(|package| package.name.as_str())
        .collect()
}

#[test]
fn a_title_does_not_replace_the_packages_identity_or_certify_a_publisher() {
    let rows = include_str!("../../../../fixtures/catalog-browse-v1/browse-title.json");
    let page = browse::decode(&reply(&sample(rows, "complete")).body).unwrap();
    let labels: Vec<_> = page
        .packages
        .iter()
        .map(|package| {
            crate::panes::catalog::package_label(&package.name, package.title.as_deref())
        })
        .collect();
    assert_eq!(
        labels,
        [
            "Code and web",
            "Board tidy · @vendor",
            "@vendor/skill-title-untitled"
        ]
    );
    assert_eq!(
        names(&page.packages),
        [
            "@cortexkit/skill-title-first-party",
            "@vendor/skill-title-third-party",
            "@vendor/skill-title-untitled"
        ]
    );
    assert_eq!(
        page.packages
            .iter()
            .map(|p| p.first_party)
            .collect::<Vec<_>>(),
        [true, false, false]
    );
}
