//! `sections.json`: on the paired desktop (`app`) and the paired phone
//! (`phone`), plugins as Service Connections describes them (listed tools
//! with their counts, a server that lists its tools once connected and the
//! sign-in it needs, an update to another address), plain reports for an
//! ability and a memory pack, and a flow whose install and update offer
//! lists to pick from, installed with exactly what was picked.

use std::collections::BTreeMap;

use super::*;

mod dependencies;
mod plugin_fixture_reads;
mod plugin_installer;
mod plugin_permissions;
mod plugin_replaces;

#[test]
fn included_skills_are_an_ordered_set_of_exact_files_in_one_plugin() {
    use serde_json::json;
    let source: Value =
        serde_json::from_str(&sections().row("app-plugin-from-server").reply).unwrap();
    let skill = |name: &str| json!({"name":name, "path":format!("skills/{name}/SKILL.md")});
    let check = |list: Value, kind: &str, status: &str| {
        let mut raw = source["result"].clone();
        raw["packages"][0]["kind"] = kind.into();
        raw["packages"][0]["status"] = status.into();
        raw["packages"][0]["bundled_skills"] = list;
        let wrapped = serde_json::to_vec(&json!({"result":raw})).unwrap();
        let decoded = super::super::body::review_value(raw);
        assert_eq!(
            super::super::body::review(&wrapped).is_ok(),
            decoded.is_ok()
        );
        decoded
    };
    let many = |n| Value::Array((0..n).map(|i| skill(&format!("guide-{i:02}"))).collect());
    let valid = json!([skill("a-b"), skill("a"), skill("yes")]);
    let review = check(valid.clone(), "plugin", "added").unwrap();
    let got = review.packages[0].bundled_skills.as_ref().unwrap();
    assert_eq!(
        got.iter().map(|one| one.name.as_str()).collect::<Vec<_>>(),
        ["a-b", "a", "yes"]
    );
    assert_eq!(
        check(many(64), "plugin", "present").unwrap().packages[0]
            .bundled_skills
            .as_ref()
            .unwrap()
            .len(),
        64
    );
    assert!(check(json!([skill(&"a".repeat(148))]), "plugin", "added").is_ok());
    assert!(check(valid.clone(), "skill", "added").is_err());
    assert!(check(valid, "plugin", "removed").is_err());
    for bad in [
        Value::Null,
        json!([]),
        many(65),
        json!([skill("a"), skill("a-b")]),
        json!([skill("a"), skill("a")]),
        json!([skill("A"), skill("b"), skill("a")]),
        json!([skill("A"), skill("a")]),
        json!([skill("a/b")]),
        json!([skill("..")]),
        json!([skill("")]),
        json!([skill("a b")]),
        json!([skill(&"a".repeat(149))]),
        json!([{"name":"a","path":"skills/A/SKILL.md"}]),
        json!([{"name":"a","path":"skills/a/SKILL.md","other":false}]),
    ] {
        assert!(check(bad.clone(), "plugin", "added").is_err(), "{bad}");
    }
}

#[test]
fn the_recorded_skill_only_plugin_has_no_server() {
    let rows: Vec<Value> =
        serde_json::from_str(fixture!("catalog-review-v2/plugin-connectorless.json")).unwrap();
    let case = "phone-connectorless-prepare";
    let row = rows.iter().find(|row| row["case"] == case).unwrap();
    assert_eq!(row["outcome"], "response");
    let review = prepared(
        case,
        Ok(row["reply_bytes"].as_str().unwrap().as_bytes().to_vec()),
    );
    let fact = only_fact(&review);
    assert_eq!(fact.package, "@cortexkit/plugin-skills-only");
    assert_eq!(fact.version, "1.0.0");
    assert!(fact.status.is_none());
    let plugin = connector(fact);
    assert!(plugin.connector.is_none());
    assert!(plugin.choices.is_empty() && plugin.needs.is_empty() && plugin.update.is_none());
}

/// Every row of the recording, each prepared or applied by the app.
fn sections() -> Recording {
    let mut table = Vec::new();
    for side in ["app", "phone"] {
        for case in [
            "plugin-reviewed-zero",
            "plugin-from-server",
            "plugin-update-url",
            "ability",
            "memory-pack",
            "install-with-picks",
            "apply-with-selections",
            "update-with-picks",
        ] {
            table.push((format!("{side}-{case}"), Use::Built));
        }
    }
    let table: Vec<(&str, Use)> = table
        .iter()
        .map(|(case, use_)| (case.as_str(), *use_))
        .collect();
    recording(
        "sections.json",
        fixture!("catalog-review-v2/sections.json"),
        &table,
    )
}

/// The review the recorded prepare `case` answers, sent as recorded.
fn prepared_as_recorded(recording: &Recording, case: &str) -> Review {
    let sent = recording.request(case);
    let change = &sent["params"]["change"];
    let review = |change| prepared(case, recording.sent(case, &prepare(change, None)));
    match (change.get("add"), change.get("update")) {
        (Some(add), None) => review(Change::Add {
            name: add["name"].as_str().unwrap(),
            version: add["version"].as_str().unwrap(),
        }),
        (None, Some(update)) => review(Change::Update {
            name: update["name"].as_str().unwrap(),
            version: update["version"].as_str().unwrap(),
        }),
        _ => panic!("{case}: neither an add nor an update"),
    }
}

/// The one fact of the review's one facts section.
fn only_fact(review: &Review) -> &Fact {
    match facts(&review.sections[0]) {
        [fact] => fact,
        other => panic!("not one fact: {other:?}"),
    }
}

fn connector(fact: &Fact) -> &ConnectorFact {
    match &fact.body {
        FactBody::Connector(connector) => connector,
        other => panic!("{}: not a plugin: {other:?}", fact.package),
    }
}

#[test]
fn every_recorded_review_and_apply_reads_on_each_route() {
    let recording = sections();
    for side in ["app", "phone"] {
        let case = |name: &str| format!("{side}-{name}");

        let zero = prepared_as_recorded(&recording, &case("plugin-reviewed-zero"));
        let fact = only_fact(&zero);
        assert_eq!(fact.status, None, "a plugin's fact has no status");
        let plugin = connector(fact);
        let server = plugin.connector.as_ref().unwrap();
        assert_eq!(
            (server.tools.clone(), server.reads, server.writes),
            (Tools::Reviewed, Some(2), Some(0))
        );
        assert!(plugin.choices.is_empty() && plugin.needs.is_empty());
        assert_eq!((plugin.update.clone(), zero.needs.len()), (None, 0));

        let listed = prepared_as_recorded(&recording, &case("plugin-from-server"));
        let plugin = connector(only_fact(&listed));
        let server = plugin.connector.as_ref().unwrap();
        assert_eq!(
            (server.tools.clone(), server.reads, server.writes),
            (Tools::FromServer, None, None)
        );
        assert_eq!(
            plugin.needs,
            [FactNeed {
                provider: "mcp".into(),
                resource: Some("https://Mcp.example.com/Team-A/mcp".into()),
            }]
        );
        let need = &listed.needs[0];
        assert_eq!(
            (
                need.connect_ref.as_str(),
                need.consumer.as_str(),
                need.package.as_str(),
                need.version.as_str(),
                need.resource.as_deref()
            ),
            (
                if side == "app" {
                    "<connect-ref-1>"
                } else {
                    "<connect-ref-2>"
                },
                "plexus",
                "@cortexkit/plugin-server-listed",
                "2.3.4",
                Some("https://Mcp.example.com/Team-A/mcp")
            )
        );

        let moved = prepared_as_recorded(&recording, &case("plugin-update-url"));
        let update = connector(only_fact(&moved)).update.clone().unwrap();
        assert_eq!(
            (update.from_version.as_str(), update.keeps_access),
            ("1.0.0", false)
        );
        assert_eq!(
            update.rows,
            [AccessRow::Listed(AccessChange {
                label: "url".into(),
                before: "https://mcp.linear.app/mcp".into(),
                after: "https://New.example.com/Team/mcp".into(),
                change: "changed".into(),
            })]
        );

        for report in ["ability", "memory-pack"] {
            let review = prepared_as_recorded(&recording, &case(report));
            assert!(matches!(&review.sections[0].body, SectionBody::Text { .. }));
        }

        let install = prepared_as_recorded(&recording, &case("install-with-picks"));
        let picks = &install.picks.as_ref().unwrap().sections;
        assert_eq!(
            picks
                .iter()
                .map(|pick| (pick.key.as_str(), pick.provider_module.as_deref()))
                .collect::<Vec<_>>(),
            [("calendar", Some("cerebellum")), ("digest", None)]
        );
        let selections: BTreeMap<String, Vec<String>> = [
            ("calendar", vec!["cal-personal", "also-bound"]),
            ("digest", vec!["room-updates"]),
        ]
        .into_iter()
        .map(|(list, ids)| {
            (
                list.to_owned(),
                ids.into_iter().map(str::to_owned).collect(),
            )
        })
        .collect();
        let applied = read(
            &case("apply-with-selections"),
            apply_reply(recording.sent(
                &case("apply-with-selections"),
                &apply(
                    &install.review_id,
                    &install.review_digest,
                    "install-with-picks",
                    Some(&selections),
                ),
            )),
        );
        assert_eq!(applied.generation, 8);

        let update = prepared_as_recorded(&recording, &case("update-with-picks"));
        assert_eq!(update.picks.as_ref().unwrap().sections.len(), 2);
    }
    recording.done();
}

#[test]
fn a_plugin_fact_with_a_member_the_recordings_dont_show_is_malformed() {
    let reply: Value =
        serde_json::from_str(&sections().row("app-plugin-reviewed-zero").reply.clone()).unwrap();
    type Edit = fn(&mut Value);
    let changes: [(&str, Edit); 4] = [
        ("a status of its own", |fact| {
            fact["status"] = serde_json::json!("added")
        }),
        ("a further member", |fact| {
            fact["grants"] = serde_json::json!([])
        }),
        ("a connector member", |fact| {
            fact["connector"]["scopes"] = serde_json::json!([])
        }),
        ("no warnings", |fact| {
            fact.as_object_mut().unwrap().remove("warnings");
        }),
    ];
    for (case, change) in changes {
        let mut copy = reply.clone();
        change(&mut copy["result"]["sections"][0]["facts"][0]);
        assert!(
            matches!(
                review_reply(
                    Op::CatalogReviewPrepare,
                    Ok(serde_json::to_vec(&copy).unwrap())
                ),
                Reply::Unreadable(Failure::Malformed(_))
            ),
            "{case}"
        );
    }
    let mut picks: Value =
        serde_json::from_str(&sections().row("app-install-with-picks").reply.clone()).unwrap();
    picks["result"]["picks"]["sections"][0]["options"][0]["icon"] = serde_json::json!("calendar");
    assert!(matches!(
        review_reply(
            Op::CatalogReviewPrepare,
            Ok(serde_json::to_vec(&picks).unwrap())
        ),
        Reply::Unreadable(Failure::Malformed(_))
    ));
}
