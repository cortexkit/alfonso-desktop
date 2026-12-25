//! Desktop and phone review the same choices, but each sends the review ID
//! and digest returned by its own request to prepare the installation.
use super::*;

const FILE: &str = "sections.json";

#[test]
fn a_title_is_not_the_identity_or_the_publisher_of_the_package() {
    for (case, name, title, first_party) in [
        ("titled", "@cortexkit/alpha-skill", Some("Alpha"), true),
        ("untitled", "@example/hello-skill", None, false),
        (
            "third-party-titled",
            "@example/persona-cto",
            Some("Engineering lead"),
            false,
        ),
    ] {
        let checked = reviewed("subject-titles.json", case);
        assert_eq!(applies(&checked), 1, "{case}");
        assert_eq!(checked.opening().package, name);
        assert_eq!(checked.review().subject.title.as_deref(), title);
        assert_eq!(
            checked.assessment().line(name).unwrap().origin.first_party,
            first_party
        );
    }
}

#[test]
fn the_recorded_choices_belong_to_one_review_and_never_approve_without_picks() {
    for side in ["app", "phone"] {
        let case = format!("{side}-install-with-picks");
        let install = &answer(FILE, &case)["result"];
        let apply = format!("{side}-apply-with-selections");
        let request: Value = serde_json::from_str(&request(FILE, &apply)).unwrap();
        assert_eq!(request["method"], Op::CatalogReviewApply.name());
        assert_eq!(request["params"]["review_id"], install["review_id"]);
        assert_eq!(request["params"]["review_digest"], install["review_digest"]);
        assert_eq!(
            request["params"]["selections"],
            json!({
                "calendar": ["cal-personal", "also-bound"], "digest": ["room-updates"]
            })
        );
        let Reply::Read(applied) = crate::wire::projects::review::apply_reply(result(FILE, &apply))
        else {
            panic!("missing receipt for {apply}")
        };
        assert_eq!(applied.generation, 8);
        for action in ["install", "update"] {
            let case = format!("{side}-{action}-with-picks");
            let opening = opened(FILE, &case);
            let value = answer(FILE, &case);
            let picks = value["result"]["picks"]["sections"].as_array().unwrap();
            assert_eq!(picks.len(), 2);
            for pick in picks {
                assert_eq!(pick["package"], opening.package);
                assert_eq!(pick["version"], opening.version);
                assert_eq!(pick["min"], 1);
            }
            match review_reply(Op::CatalogReviewPrepare, result(FILE, &case)) {
                Reply::Unreadable(Failure::Malformed(_)) => {}
                Reply::Read(review) => {
                    assert_eq!(applies(&Reviewed::new(opening, &here(), review)), 0)
                }
                other => panic!("unexpected reply for {case}: {other:?}"),
            }
        }
    }
}

#[test]
fn the_server_reports_zero_writes_separately_from_a_server_list_and_an_address_change() {
    for side in ["app", "phone"] {
        let facts = |case: &str| answer(FILE, &format!("{side}-{case}"))["result"].clone();
        let zero = facts("plugin-reviewed-zero");
        let listed = facts("plugin-from-server");
        let changed = facts("plugin-update-url");
        let first = &zero["sections"][0]["facts"][0]["connector"];
        assert_eq!(first["writes"], 0);
        let server = &listed["sections"][0]["facts"][0]["connector"];
        assert_eq!(server["tools"], "from_server");
        assert!(server.get("writes").is_none());
        assert_eq!(server["url"], "https://Mcp.example.com/Team-A/mcp");
        assert_eq!(listed["needs"][0]["resource"], server["url"]);
        let fact = &changed["sections"][0]["facts"][0];
        assert_eq!(fact["update"]["keeps_access"], false);
        assert_eq!(
            fact["update"]["rows"][0]["before"],
            "https://mcp.linear.app/mcp"
        );
        assert_eq!(
            fact["update"]["rows"][0]["after"],
            "https://New.example.com/Team/mcp"
        );
        assert_eq!(fact["connector"]["url"], fact["update"]["rows"][0]["after"]);
        for kind in ["ability", "memory-pack"] {
            let checked = reviewed(FILE, &format!("{side}-{kind}"));
            assert!(
                matches!(&checked.assessment().parts[..], [Part::Report {text, ..}] if !text.trim().is_empty())
            );
        }
    }
}
