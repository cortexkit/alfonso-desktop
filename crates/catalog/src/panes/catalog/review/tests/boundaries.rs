//! What can account for a package and what can prove a digest: four
//! controls first (a blank report, a flow card for a skill, and agreeing
//! but malformed script and archive digests), then the recorded CTO and
//! update reviews that must still pass and the nearby ways each rule must
//! still fail.

use super::*;

#[test]
fn a_blank_report_does_not_explain_the_persona() {
    let checked = changed("cto-pair.json", "prepare-cto", |r| {
        r["sections"][1]["text"] = json!(" \n")
    });
    assert_eq!(applies(&checked), 0);
}

#[test]
fn a_flow_card_does_not_account_for_a_skill() {
    let checked = changed("cto-pair.json", "prepare-cto", |r| {
        r["packages"][1]["kind"] = json!("skill")
    });
    assert_eq!(applies(&checked), 0);
}

#[test]
fn agreeing_but_invalid_script_digests_are_not_usable() {
    let mut checked = changed("cto-pair.json", "prepare-cto", |r| {
        r["sections"][0]["facts"][0]["flow"]["source"]["sha256"] = json!("wrong");
        r["sources"][0]["sha256"] = json!("wrong");
    });
    assert_eq!(applies(&checked), 0);
    assert!(checked.open_script(&source_ref("<source-1>")).is_none());
}

#[test]
fn an_unreadable_archive_digest_cannot_start_a_comparison() {
    let mut checked = changed("states.json", "prepare-update", |r| {
        r["update"]["rows"][0]["from"]["archive_sha256"] = json!("wrong")
    });
    assert!(
        checked
            .open_comparison("@example/flow-board-tidy")
            .is_none()
    );
    assert_eq!(applies(&checked), 0);
}

const BOARD_TIDY: &str = "@example/flow-board-tidy";
const REMIND_AT: &str = "@example/flow-remind-at";
const CTO: &str = "@example/persona-cto";
const HELLO: &str = "@example/hello-skill";

/// Every recording whose replies these tests read.
const RECORDINGS: [&str; 10] = [
    "compare.json",
    "cto-pair.json",
    "hire.json",
    "outside-publisher.json",
    "phone.json",
    "plain-skill.json",
    "refusals.json",
    "sections.json",
    "states.json",
    "subject-titles.json",
];

/// Every member of `value` whose name ends in `sha256` and holds text, at
/// any depth, by name.
fn digests_in(value: &Value, found: &mut Vec<(String, String)>) {
    match value {
        Value::Object(members) => {
            for (name, member) in members {
                if let Some(text) = member.as_str().filter(|_| name.ends_with("sha256")) {
                    found.push((name.clone(), text.to_owned()));
                }
                digests_in(member, found);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| digests_in(item, found)),
        _ => {}
    }
}

#[test]
fn every_digest_the_service_published_is_in_the_form_the_rules_accept() {
    let is_sha256 = super::super::assess::is_sha256;
    let mut found = Vec::new();
    for name in RECORDINGS {
        let rows: Vec<Value> = serde_json::from_str(file(name)).unwrap();
        for row in &rows {
            let reply = row["reply_bytes"].as_str().unwrap();
            if let Ok(reply) = serde_json::from_str::<Value>(reply) {
                digests_in(&reply, &mut found);
            }
        }
    }
    // Scripts, archives, comparisons and the files compared all carry one.
    for kind in [
        "sha256",
        "archive_sha256",
        "diff_sha256",
        "old_sha256",
        "new_sha256",
    ] {
        assert!(found.iter().any(|(name, _)| name == kind), "{kind}");
    }
    assert!(found.len() > 60, "{}", found.len());
    for (name, digest) in &found {
        assert!(is_sha256(digest), "{name}: {digest}");
    }
    // The script's own digest, worked out from its bytes, has that form
    // too, and is the one published.
    let script = [
        range_bytes("cto-pair.json", "source-first-chunk"),
        range_bytes("cto-pair.json", "source-last-chunk"),
    ]
    .concat();
    let worked_out = digest(&script);
    assert!(is_sha256(&worked_out));
    assert!(found.iter().any(|(_, published)| *published == worked_out));
    // Uppercase, short, long or prefixed digests aren't that form.
    for other in [
        worked_out.to_uppercase(),
        worked_out[..63].to_owned(),
        format!("{worked_out}0"),
        format!("sha256:{worked_out}"),
        String::new(),
    ] {
        assert!(!is_sha256(&other), "{other}");
    }
}

#[test]
fn the_recorded_cto_and_update_reviews_still_account_for_every_package() {
    for (name, case) in [
        ("cto-pair.json", "prepare-cto"),
        ("phone.json", "phone-prepare-cto"),
        ("states.json", "phone-prepare"),
        ("states.json", "prepare-update"),
        ("states.json", "replace-update"),
        ("states.json", "prepare-lost-reply"),
        ("phone.json", "phone-prepare-board-tidy-update"),
    ] {
        let reviewed = if case.ends_with("-update") {
            compared_flow(name, case)
        } else {
            reviewed(name, case)
        };
        assert_eq!(reviewed.assessment().blockers, [], "{name}: {case}");
        // Each card describes a package listed as a flow.
        for card in reviewed.assessment().cards() {
            let line = reviewed.assessment().line(&card.package).unwrap();
            assert_eq!(line.kind, "flow", "{name}: {case}");
            assert!(card.script.is_some(), "{name}: {case}");
        }
        assert_eq!(applies(&reviewed), 1, "{name}: {case}");
    }

    // The CTO review read again by its id is the same review, and both of
    // its flows' scripts open.
    let mut again = Reviewed::new(
        opened("cto-pair.json", "prepare-cto"),
        &here(),
        match review_reply(Op::CatalogReviewGet, result("cto-pair.json", "get")) {
            Reply::Read(review) => review,
            other => panic!("{other:?}"),
        },
    );
    assert_eq!(again.assessment().blockers, []);
    for source in ["<source-1>", "<source-2>"] {
        let asked = again.open_script(&source_ref(source)).unwrap();
        assert_eq!(asked.request.params()["offset"], 0);
    }

    // Both recorded board-tidy updates in `states.json` compare their
    // claimed pair: the request is the recorded one.
    for (case, compare) in [
        ("prepare-update", "compare-replaced"),
        ("replace-update", "compare-expired"),
    ] {
        let mut reviewed = reviewed("states.json", case);
        let asked = reviewed.open_comparison(BOARD_TIDY).unwrap();
        assert_eq!(body(&asked.request), request("states.json", compare));
    }
}

#[test]
fn a_report_with_visible_words_still_accounts_for_its_package() {
    let checked = changed("cto-pair.json", "prepare-cto", |review| {
        review["sections"][1]["text"] =
            json!("\n  Adds @example/persona-cto to this computer\u{2019}s Fonsos.\u{200B}  \n");
    });
    assert_eq!(checked.assessment().blockers, []);
    assert_eq!(applies(&checked), 1);
}

#[test]
fn a_report_of_only_whitespace_or_invisible_characters_accounts_for_nothing() {
    for text in [
        "",
        "\t\r\n",
        "\u{00A0}\u{3000}",
        "\u{200B}\u{200D}\u{2060}",
        "\u{FEFF}\u{00AD}",
        "\u{202E}\u{2066}\u{2069}",
    ] {
        let checked = changed("cto-pair.json", "prepare-cto", |review| {
            review["sections"][1]["text"] = json!(text);
        });
        let uncovered = Blocker::Uncovered {
            package: CTO.into(),
            version: "1.0.0".into(),
        };
        assert!(blocked(&checked, &uncovered), "{text:?}");
        assert!(
            blocked(&checked, &Blocker::MalformedSection("prefrontal".into())),
            "{text:?}"
        );
        assert_eq!(applies(&checked), 0, "{text:?}");
    }
    // A blank report holds approval even for a package that needs no
    // covering.
    let checked = changed("outside-publisher.json", "prepare", |review| {
        review["packages"][1]["status"] = json!("present");
        review["sections"][0]["packages"] = json!([{"package": HELLO, "version": "1.0.0"}]);
        review["sections"].as_array_mut().unwrap().push(
            json!({"module_id": "other", "label": "Skills", "text": "Adds the skill.",
                "packages": [{"package": "@cortexkit/alpha-skill", "version": "1.0.0"}]}),
        );
        review["sections"][0]["text"] = json!(" ");
    });
    assert_eq!(
        checked.assessment().blockers,
        [Blocker::MalformedSection("prefrontal".into())]
    );
}

#[test]
fn a_flow_accounts_only_for_a_package_listed_as_a_flow() {
    for kind in ["skill", "persona"] {
        let checked = changed("cto-pair.json", "prepare-cto", |review| {
            review["packages"][1]["kind"] = json!(kind);
        });
        let uncovered = Blocker::Uncovered {
            package: REMIND_AT.into(),
            version: "1.0.0".into(),
        };
        assert!(blocked(&checked, &uncovered), "{kind}");
        assert!(
            blocked(&checked, &Blocker::Ambiguous(REMIND_AT.into())),
            "{kind}"
        );
        assert_eq!(applies(&checked), 0, "{kind}");
    }
    // An installed package its flow describes when its row says it is a
    // skill needs no covering, and still holds approval.
    let checked = changed("cto-pair.json", "prepare-cto", |review| {
        review["packages"][0]["kind"] = json!("skill");
    });
    assert_eq!(
        checked.assessment().blockers,
        [Blocker::Ambiguous(BOARD_TIDY.into())]
    );
    assert_eq!(applies(&checked), 0);
}

#[test]
fn a_script_digest_out_of_the_services_form_on_either_side_is_never_read() {
    let real = "24c0034600c59abbf747a307e16e975f19fc93f02a0b0e0753d482361864f23c";
    for (named, declared) in [
        (real.to_uppercase(), real.to_owned()),
        (real.to_owned(), real.to_uppercase()),
        (real.to_uppercase(), real.to_uppercase()),
        (real[..63].to_owned(), real[..63].to_owned()),
    ] {
        let mut checked = changed("cto-pair.json", "prepare-cto", |review| {
            review["sections"][0]["facts"][0]["flow"]["source"]["sha256"] = json!(named);
            review["sources"][0]["sha256"] = json!(declared);
        });
        let board = source_ref("<source-1>");
        let fault = Blocker::Script {
            source_ref: board.clone(),
            fault: ScriptFault::Digest,
        };
        assert!(blocked(&checked, &fault), "{named} {declared}");
        assert_eq!(fault.words(), MISMATCH);
        assert_eq!(checked.assessment().cards().next().unwrap().script, None);
        assert_eq!(checked.open_script(&board), None);
        assert_eq!(applies(&checked), 0);
    }
    // A declared script no flow names, with a malformed digest, says both.
    let checked = changed("cto-pair.json", "prepare-cto", |review| {
        let mut extra = review["sources"][1].clone();
        extra["source_ref"] = json!("<source-9>");
        extra["sha256"] = json!("wrong");
        review["sources"].as_array_mut().unwrap().push(extra);
    });
    for fault in [ScriptFault::Unused, ScriptFault::Digest] {
        assert!(blocked(
            &checked,
            &Blocker::Script {
                source_ref: source_ref("<source-9>"),
                fault,
            }
        ));
    }
}

#[test]
fn an_archive_digest_out_of_the_services_form_on_either_side_never_starts_a_comparison() {
    for (name, case, package) in [
        ("states.json", "prepare-update", BOARD_TIDY),
        ("compare.json", "prepare-update", HELLO),
    ] {
        let sides: [&[&str]; 3] = [&["from"], &["to"], &["from", "to"]];
        for side in sides {
            let mut checked = changed(name, case, |review| {
                if package == BOARD_TIDY {
                    with_flow_comparison(review);
                }
                for side in side {
                    let row = &mut review["update"]["rows"][0][side];
                    let upper = row["archive_sha256"].as_str().unwrap().to_uppercase();
                    row["archive_sha256"] = json!(upper);
                }
            });
            assert_eq!(
                checked.assessment().blockers,
                [Blocker::Archives(package.into())],
                "{name}: {side:?}"
            );
            assert_eq!(checked.assessment().comparable, []);
            assert_eq!(checked.open_comparison(package), None);
            assert_eq!(applies(&checked), 0);
        }
    }
}

#[test]
fn a_comparison_naming_a_digest_out_of_the_services_form_ends_the_review() {
    let cases: [fn(&mut Value); 4] = [
        |diff| {
            let upper = diff["diff_sha256"].as_str().unwrap().to_uppercase();
            diff["diff_sha256"] = json!(upper);
        },
        |diff| diff["diff"][0]["old_sha256"] = json!("wrong"),
        |diff| diff["diff"][0]["new_sha256"] = json!("0".repeat(63)),
        |diff| diff["diff_sha256"] = json!(""),
    ];
    for change in cases {
        let mut reviewed = reviewed("compare.json", "prepare-update");
        let asked = reviewed.open_comparison(HELLO).unwrap();
        let mut json = answer("compare.json", "compare");
        change(&mut json["result"]);
        let reply = compare_reply(Ok(serde_json::to_vec(&json).unwrap()));
        reviewed.comparison_answered(&here(), asked.ticket, reply);
        assert_eq!(reviewed.invalid(), Some(&Invalid::Comparison));
        reviewed.close_comparison(HELLO);
        assert_eq!(applies(&reviewed), 0);
    }
}
