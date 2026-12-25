//! Both routes send complete Catalog replies. Read their original bytes so
//! the Fonso picker, sign-in and permission changes must agree in one review.

use super::*;

#[test]
fn installs_and_updates_show_every_requested_permission_once() {
    use crate::panes::catalog::review::{Opening, rescope};
    use crate::wire::Op;
    use crate::wire::projects::review::{Reply, ReviewId, review_reply};
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/catalog-review-v2");
    let mut total = 0;
    for (name, count) in [
        ("google-calendar-first-install", 2),
        ("google-chat-first-install", 5),
        ("google-docs-first-install", 1),
        ("google-drive-first-install", 2),
        ("google-gmail-first-install", 2),
        ("google-sheets-first-install", 1),
        ("google-slides-first-install", 1),
        ("google-tasks-first-install", 2),
        ("slack-first-install", 34),
        ("google-gmail-scope-update", 3),
        ("slack-scope-update", 35),
    ] {
        let file = std::fs::read(root.join(format!("google-slack-{name}.json"))).unwrap();
        let rows: Vec<Value> = serde_json::from_slice(&file).unwrap();
        assert_eq!(rows.len(), 2);
        let update = name.ends_with("scope-update");
        let slack = name.starts_with("slack");
        let provider = if slack { "slack" } else { "google-workspace" };
        for (row, side) in rows.iter().zip(["app", "phone"]) {
            let case = format!("{side}-{name}");
            assert_eq!(row["case"], case);
            assert_eq!(row["outcome"], "response");
            let request = row["request_bytes"].as_str().unwrap();
            let params: Value = serde_json::from_str(request).unwrap();
            let replaces =
                ReviewId::try_from(params["params"]["replaces"].as_str().unwrap().to_owned())
                    .unwrap();
            let opening = Opening {
                id: here().opening,
                route: here().route,
                operation: if update {
                    Operation::Update
                } else {
                    Operation::Add
                },
                package: format!(
                    "@cortexkit/plugin-{}",
                    name.strip_suffix(if update {
                        "-scope-update"
                    } else {
                        "-first-install"
                    })
                    .unwrap()
                ),
                version: if update { "1.0.1" } else { "1.0.0" }.into(),
            };
            assert_eq!(
                opening.prepare(Some(&replaces)).body(),
                request.as_bytes(),
                "{case}"
            );
            let bytes = row["reply_bytes"].as_str().unwrap().as_bytes();
            let served: Value = serde_json::from_slice(bytes).unwrap();
            let record = &served["result"];
            let fact = &record["sections"][0]["facts"][0];
            let Reply::Read(review) = review_reply(Op::CatalogReviewPrepare, Ok(bytes.to_vec()))
            else {
                panic!("unreadable: {case}")
            };
            assert!(review.complete && review.packages.len() == 1);
            let mut reviewed = Reviewed::new(opening.clone(), &here(), review);
            let assessment = reviewed.assessment();
            assert_eq!(assessment.picks.len(), 1, "{case}");
            let pick = &assessment.picks[0];
            assert_eq!(
                (pick.kind.as_str(), pick.key.as_str(), pick.min, pick.max),
                ("alfonso", "alfonsos", 0, 1)
            );
            assert_eq!(pick.options.len(), 1);
            assert_eq!(pick.options[0].id, "agent_0000000000000001");
            assert_eq!(pick.options[0].label, "Ada");
            let [one] = pick.packages.as_slice() else {
                panic!("the list is for one plugin: {case}")
            };
            assert_eq!(one.package, opening.package);
            assert_eq!(one.version, opening.version);
            assert!(reviewed.picked().is_empty());
            assert_eq!(assessment.connections.len(), 1);
            let need = &assessment.connections[0];
            assert_eq!(need.provider, provider);
            assert!(need.resource.is_none());
            assert_eq!(need.consumer, "plexus");
            assert_eq!(need.package, opening.package);
            assert_eq!(need.version, opening.version);
            let plugin = view(&reviewed);
            let [group] = &plugin.groups[..] else {
                panic!("expected one permission list: {case}")
            };
            assert_eq!(group.rows.len(), count, "{case}");
            let scopes = fact["connector"]["scopes"].as_array().unwrap();
            assert_eq!(scopes.len(), count);
            for scope in scopes {
                let id = scope["scope"].as_str().unwrap();
                let label = scope["label"].as_str();
                let matches = group
                    .rows
                    .iter()
                    .filter(|shown| {
                        shown.title == label.unwrap_or(id)
                            && shown.lines.is_empty()
                            && shown.exact.as_deref() == label.map(|_| id)
                    })
                    .count();
                assert_eq!(matches, 1, "{case}: {id}");
            }
            let needs = crate::connect::review_needs(&assessment.connections);
            assert_eq!(needs.len(), 1);
            let extra = rescope::added_scopes(assessment, &needs[0]);
            if update {
                // The list to tick the Fonsos stands on the same page.
                assert_eq!(plugin.fonso_access, None);
                assert_eq!(extra.len(), 1);
                let (scope, label) = if slack {
                    ("bookmarks:read", None)
                } else {
                    (
                        "https://www.googleapis.com/auth/gmail.compose",
                        Some("Manage your drafts and send email"),
                    )
                };
                assert_eq!(extra[0].scope, scope);
                assert_eq!(extra[0].label.as_deref(), label);
                assert_eq!(group.rows[0].title, label.unwrap_or(scope));
                assert_eq!(group.rows[0].change, Some(RowChange::New));
                assert!(
                    group.rows[1..]
                        .iter()
                        .all(|row| row.change == Some(RowChange::Kept))
                );
            } else {
                assert!(extra.is_empty());
                assert!(group.rows.iter().all(|row| row.change.is_none()));
            }
            assert!(
                assessment.blockers.is_empty(),
                "{case}: {:?}",
                assessment.blockers
            );
            let empty = reviewed.approval().expect("no Fonso is required");
            assert!(empty.selections.unwrap()["alfonsos"].is_empty());
            assert!(!reviewed.toggle_pick("alfonsos", "not listed"));
            assert!(reviewed.toggle_pick("alfonsos", "agent_0000000000000001"));
            let apply = reviewed.approval().unwrap().request("reviewed");
            assert_eq!(apply.op(), Op::CatalogReviewApply);
            let sent: Value = serde_json::from_slice(&apply.body()).unwrap();
            assert_eq!(sent["params"]["review_id"], record["review_id"]);
            assert_eq!(sent["params"]["review_digest"], record["review_digest"]);
            assert_eq!(
                sent["params"]["selections"],
                json!({"alfonsos":["agent_0000000000000001"]})
            );
            assert!(sent["params"].get("scopes").is_none());
            total += count;
        }
    }
    assert_eq!(total, 176);
}

#[test]
fn an_incomplete_or_contradictory_account_review_never_builds_an_approval() {
    for (sample, pointer, replacement) in [
        (FIRST_INSTALL, "/complete", json!(false)),
        (FIRST_INSTALL, "/needs/0/consumer", json!("other")),
        (FIRST_INSTALL, "/needs/0/provider", json!("slack")),
        (FIRST_INSTALL, "/sections/0/module_id", json!("other")),
        (
            FIRST_INSTALL,
            "/sections/0/facts/0/connector/scopes/0/scope",
            json!("  "),
        ),
        (WIDENED, "/update/rows", json!([])),
        (
            WIDENED,
            "/sections/0/facts/0/update/keeps_access",
            json!(true),
        ),
        (
            NARROWED,
            "/sections/0/facts/0/update/keeps_access",
            json!(false),
        ),
    ] {
        let changed = review_with(fact(sample), |body| {
            *body["result"].pointer_mut(pointer).unwrap() = replacement;
        });
        assert!(changed.approval().is_none(), "{pointer}");
    }
    for sample in [FIRST_INSTALL, SLACK] {
        let mut no_scopes = fact(sample);
        no_scopes["connector"]
            .as_object_mut()
            .unwrap()
            .remove("scopes")
            .unwrap();
        assert!(review_with(no_scopes, |_| {}).approval().is_none());
        let mut no_account = fact(sample);
        no_account["needs"] = json!([]);
        assert!(review_with(no_account, |_| {}).approval().is_none());
    }
}
