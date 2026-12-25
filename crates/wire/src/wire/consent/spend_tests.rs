use std::path::Path;

use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{Card, Item, SpendScope, card, item, page};

fn sample(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/consent-requester-astrocyte-v1")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// Spending Tracker files these terms before Approvals supplies the card
/// ID and its delivery information. Read the filed scope without inventing
/// a reply or guessing the price from the text of the question.
#[test]
fn media_filings_distinguish_reservations_from_a_fixed_price_and_name_the_project_limit() {
    use super::media::Reason;

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/budget-media-v1.4");
    for (name, maximum, reason) in [
        ("ordinary-limit-only", None, Reason::Limit),
        ("scoped-limit", Some(1_120_000_000), Reason::Limit),
        (
            "allowance-exhausted",
            Some(1_680_000_000),
            Reason::Allowance,
        ),
        ("rule-ask", Some(1_680_000_000), Reason::RuleAsk),
        ("default-ask", Some(1_680_000_000), Reason::DefaultAsk),
    ] {
        let file = std::fs::read(root.join(format!("{name}.card.json"))).unwrap();
        let filing: Value = serde_json::from_slice(&file).unwrap();
        let request = super::media::read(&filing["scope"]).expect(name);
        let media = request.media;
        assert_eq!(media.reason, reason, "{name}");
        // These filings cover the presence-capable service. The app follows
        // the check on the served card, never one inferred from the reason.
        match reason {
            Reason::Limit | Reason::Allowance => {
                assert_eq!(filing["require_presence"], true, "{name}")
            }
            Reason::DefaultAsk | Reason::RuleAsk => {
                assert!(filing.get("require_presence").is_none(), "{name}")
            }
        }
        assert_eq!(media.est_cost_nanos, 1_120_000_000, "{name}");
        assert_eq!(media.max_cost_nanos, maximum, "{name}");
        let cost = if maximum.is_some_and(|max| max > media.est_cost_nanos) {
            assert!(
                filing["prompt"]
                    .as_str()
                    .unwrap()
                    .contains("Estimated cost $1.12, $1.68 to reserve."),
                "{name}"
            );
            "Estimated $1.12, $1.68 to reserve"
        } else {
            assert!(
                filing["prompt"]
                    .as_str()
                    .unwrap()
                    .starts_with("Make one 10-second video for $1.12?"),
                "{name}"
            );
            "$1.12"
        };
        let facts = filing["facts"].as_array().unwrap();
        let prices: Vec<_> = facts
            .iter()
            .filter(|fact| fact["label"] == "Cost")
            .collect();
        assert_eq!(prices.len(), 1, "{name}");
        assert_eq!(prices[0]["value"], cost, "{name}");
        assert!(!facts.iter().any(|fact| fact["label"] == "Maximum cost"));
        if name == "scoped-limit" {
            assert_eq!(request.workspace_id.as_deref(), Some("example-workspace"));
            let [limit] = media.limits.as_slice() else {
                panic!("expected one project limit")
            };
            assert_eq!(limit.balance.subject.scope, "project");
            assert_eq!(limit.balance.subject.id.as_deref(), Some("example-project"));
            assert_eq!(limit.balance.limit_nanos, 1_000_000_000);
        }
    }
}

#[test]
fn media_and_limit_cards_keep_their_alfonso_on_both_routes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/consent-requester-astrocyte-media-v1.2");
    let bytes = |name: String| std::fs::read(root.join(name)).unwrap();
    let mut read_count = 0;
    let mut answer_count = 0;
    for (name, facts, media, check) in [
        ("default-ask", 5, true, false),
        ("rule-ask", 5, true, false),
        ("allowance-exhausted", 8, true, true),
        ("ordinary-limit-only", 6, true, true),
        ("scoped-limit", 6, true, true),
        ("alfonso-limit", 3, false, true),
        ("overall-limit", 3, false, true),
    ] {
        let filing: Value = serde_json::from_slice(&bytes(format!("filing-{name}.json"))).unwrap();
        let filed = &filing["params"];
        if media {
            let original = root
                .with_file_name("budget-media-v1.4")
                .join(format!("{name}.card.json"));
            let filing: Value = serde_json::from_slice(&std::fs::read(original).unwrap()).unwrap();
            assert_eq!(filed, &filing, "{name}");
        }
        assert_eq!(
            filed.get("require_presence").and_then(Value::as_bool),
            check.then_some(true),
            "{name}"
        );
        assert_eq!(
            root.join(format!("{name}-paired-operator-confirm.json"))
                .is_file(),
            check,
            "{name}"
        );
        let expected = filed["facts"].as_array().unwrap();
        assert_eq!(expected.len(), facts, "{name}");
        for route in ["desktop", "paired"] {
            let prefix = format!("{name}-{route}");
            let frame: Value =
                serde_json::from_slice(&bytes(format!("{prefix}-get-reply.json"))).unwrap();
            assert_eq!(frame["result"]["scope"], filed["scope"]);
            let get = card(&frame).unwrap();
            let (rows, next, errors) = page(&bytes(format!("{prefix}-list-reply.json"))).unwrap();
            assert!(errors.is_empty() && next.is_none(), "{prefix}");
            let [row] = &rows[..] else {
                panic!("expected one row: {prefix}")
            };
            let Item::Changed { card: changed, .. } =
                item(&bytes(format!("{prefix}-watch.json"))).unwrap()
            else {
                panic!("expected changed: {prefix}")
            };
            for value in [&get, row, changed.as_ref()] {
                assert_eq!(value.id, "el_1");
                assert_eq!(value.state, "pending");
                assert_eq!(value.prompt, filed["prompt"]);
                assert_eq!(value.default.as_deref(), Some("deny"));
                assert_eq!(value.facts.len(), facts, "{prefix}");
                for ((label, text), fact) in value.facts.iter().zip(expected) {
                    assert_eq!(label, &fact["label"]);
                    assert_eq!(text, &fact["value"]);
                }
                let [grant, decline] = &value.options[..] else {
                    panic!("{prefix}")
                };
                assert_eq!(grant.id, "allow_once");
                assert_eq!(decline.id, "deny");
                assert_eq!(value.runs_check(grant), check, "{prefix}");
                assert!(!value.runs_check(decline));
                let denied = super::AnswerRequest::new(value, "deny", Vec::new()).unwrap();
                assert!(!denied.presence, "{prefix}");
                let scope = value
                    .spend_scope
                    .as_ref()
                    .unwrap_or_else(|| panic!("lost spending scope: {prefix}"));
                match &scope.kind {
                    super::Spending::Media(request) => {
                        assert!(media);
                        let terms = &request.media;
                        let raw = &filed["scope"]["media"];
                        assert_eq!(request.request_id, filed["scope"]["request_id"]);
                        assert_eq!(terms.output, raw["output"]);
                        assert_eq!(terms.est_cost_nanos, 1_120_000_000);
                        assert_eq!(terms.max_cost_nanos, raw["max_cost_nanos"].as_u64());
                        assert_eq!(
                            terms.allowances.len(),
                            raw["allowances"].as_array().unwrap().len()
                        );
                        assert_eq!(terms.limits.len(), raw["limits"].as_array().unwrap().len());
                    }
                    super::Spending::Limit(limit) => {
                        assert!(!media);
                        assert_eq!(limit, &filed["scope"]["limit"]);
                    }
                    super::Spending::Unreadable => panic!("unreadable terms: {prefix}"),
                }
                assert_eq!(
                    scope.agent_id.as_deref(),
                    filed["scope"]["agent_id"].as_str()
                );
                assert_eq!(
                    scope.project_id.as_deref(),
                    filed["scope"]["project_id"].as_str()
                );
                if route == "paired" {
                    let sent = super::AnswerRequest::new(value, "allow_once", Vec::new()).unwrap();
                    let exact = bytes(format!("{prefix}-desktop-answer-option-group-request.json"));
                    let expected: Value = serde_json::from_slice(&exact).unwrap();
                    assert_eq!(
                        serde_json::from_slice::<Value>(sent.body()).unwrap(),
                        expected
                    );
                    let mut served: Value =
                        serde_json::from_slice(&bytes(format!("{prefix}-answer-request.json")))
                            .unwrap();
                    // Only Desktop declares that it groups choices marked
                    // dangerous in a separate section of the card.
                    assert!(served["params"].get("clientFeatures").is_none());
                    served["params"]["clientFeatures"] = serde_json::json!(["option-group"]);
                    assert_eq!(
                        serde_json::from_slice::<Value>(sent.body()).unwrap(),
                        served
                    );
                    assert_eq!(sent.presence, check, "{prefix}");
                }
                read_count += 1;
            }
        }
        for route in ["paired-answer", "paired-desktop-answer-option-group"] {
            let answer = bytes(format!("{name}-{route}-reply.json"));
            let (super::Answered::Taken, Some(held)) = super::answered(&answer).unwrap() else {
                panic!("{name}: {route}")
            };
            assert_eq!(held.id, "el_1");
            assert_eq!(held.state, "answered");
            assert_eq!(held.facts.len(), facts);
            let reply: Value = serde_json::from_slice(&answer).unwrap();
            let elicitation = &reply["result"]["elicitation"];
            assert_eq!(elicitation["answeredChoiceId"], "allow_once");
            assert_eq!(elicitation["scope"], filed["scope"]);
            if check {
                assert_eq!(elicitation["presence"], "verified");
            } else {
                assert!(elicitation.get("presence").is_none());
            }
            answer_count += 1;
        }
    }
    assert_eq!((read_count, answer_count), (42, 14));
}

#[test]
fn a_deciding_allowance_that_disagrees_with_the_first_crossing_cannot_be_approved() {
    let raw: Value = serde_json::from_slice(include_bytes!(
        "../../../../../fixtures/consent-requester-astrocyte-media-v1.2/allowance-exhausted-desktop-get-reply.json"
    )).unwrap();
    assert!(super::AnswerRequest::new(&card(&raw).unwrap(), "allow_once", Vec::new()).is_ok());
    for (path, bad) in [
        ("/rule_id", "project-media".into()),
        ("/rule/id", "different-agent".into()),
        ("/rule/scope", "project".into()),
        ("/rule/covers", "media".into()),
        ("/rule/period", "month".into()),
        ("/rule/limit_nanos", 2_000_000_001.into()),
        ("/rule/spent_nanos", 1.into()),
        ("/allowances/0/remaining_nanos", 0.into()),
    ] {
        let mut changed = raw.clone();
        *changed["result"]["scope"]["media"]
            .pointer_mut(path)
            .unwrap() = bad;
        let read = card(&changed).unwrap();
        assert!(
            super::AnswerRequest::new(&read, "allow_once", Vec::new()).is_err(),
            "{path}"
        );
        assert!(read.unreadable_spend(), "{path}");
        assert!(
            super::AnswerRequest::new(&read, "deny", Vec::new()).is_ok(),
            "{path}"
        );
    }
}

#[test]
fn incomplete_media_terms_leave_decline_but_cannot_build_a_grant() {
    let raw: Value=serde_json::from_slice(include_bytes!("../../../../../fixtures/consent-requester-astrocyte-media-v1.2/allowance-exhausted-desktop-get-reply.json")).unwrap();
    for (path, bad) in [
        ("/agent_id", Value::Null),
        ("/request_id", " ".into()),
        ("/media/currency", "EUR".into()),
        ("/media/output", "".into()),
        ("/media/use", "stack".into()),
        ("/media/reason", "default_ask".into()),
        ("/media/max_cost_nanos", 1.into()),
        ("/media/limits/0/remaining_nanos", 1.into()),
        ("/media/allowances/1/remaining_nanos", Value::Null),
        ("/media/allowances/0/id", Value::Null),
        ("/media/rule", Value::Null),
    ] {
        let mut malformed = raw.clone();
        *malformed["result"]["scope"].pointer_mut(path).unwrap() = bad;
        let read = card(&malformed).unwrap();
        assert!(read.unreadable_spend(), "{path}");
        assert!(
            super::AnswerRequest::new(&read, "allow_once", Vec::new()).is_err(),
            "{path}"
        );
        assert!(
            super::AnswerRequest::new(&read, "deny", Vec::new()).is_ok(),
            "{path}"
        );
    }
    let mut other = raw.clone();
    other["result"]["requesterLabel"] = "reserved:example".into();
    assert!(card(&other).unwrap().spend_scope.is_none());
}

#[test]
fn the_seven_card_families_match_the_approvals_recording() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/consent-requester-astrocyte-media-v1.2");
    let manifest = std::fs::read_to_string(root.join("SHA256SUMS")).unwrap();
    assert_eq!(
        hex::encode(Sha256::digest(&manifest)),
        "528cf9bb854d7fec90f4b054a85cdf32051fec28ae5608f5c193f898ea74c577"
    );
    assert_eq!(manifest.lines().count(), 202);
    for line in manifest.lines() {
        let (digest, name) = line.split_once("  ").unwrap();
        assert_eq!(
            hex::encode(Sha256::digest(std::fs::read(root.join(name)).unwrap())),
            digest,
            "{name}"
        );
    }
}

#[test]
fn served_spending_samples_are_the_tagged_bytes() {
    let manifest = String::from_utf8(sample("SHA256SUMS")).unwrap();
    assert_eq!(
        hex::encode(Sha256::digest(&manifest)),
        "4e8216abee58750c9720a3f1a842f79d8716695ad3ea8a6e7cbcd241bc4c0c33"
    );
    assert_eq!(manifest.lines().count(), 41);
    for line in manifest.lines() {
        let (digest, name) = line.split_once("  ").unwrap();
        assert_eq!(hex::encode(Sha256::digest(sample(name))), digest, "{name}");
    }
}

#[test]
fn cingulates_filings_are_the_spending_trackers_original_bytes() {
    assert_eq!(
        sample("filing-alfonso-limit.json"),
        include_bytes!("../../../../../fixtures/budget-owner-v1.2/card-consent-request.json")
            .as_slice()
    );
    assert_eq!(
        sample("filing-overall-limit.json"),
        include_bytes!(
            "../../../../../fixtures/budget-owner-v1.2/card-consent-request-overall.json"
        )
        .as_slice()
    );
}

#[test]
fn both_desktop_routes_read_both_spending_limits_from_get_list_and_watch() {
    for (limit, limit_label, spent_label) in [
        ("alfonso", "Daily limit", "Spent today"),
        ("overall", "Monthly limit", "Spent this month"),
    ] {
        for route in ["desktop", "paired"] {
            let prefix = format!("{limit}-limit-{route}");
            let get = format!("{prefix}-get-reply.json");
            let reply: Value = serde_json::from_slice(&sample(&get)).unwrap();
            let got = card(&reply).unwrap_or_else(|error| panic!("{get}: {error}"));

            let list = format!("{prefix}-list-reply.json");
            let (cards, next, unreadable) =
                page(&sample(&list)).unwrap_or_else(|error| panic!("{list}: {error}"));
            assert!(unreadable.is_empty(), "{list}: {unreadable:?}");
            assert_eq!(next, None, "{list}");
            let [listed] = cards.as_slice() else {
                panic!("{list}: expected one pending card, got {}", cards.len());
            };

            let watch = format!("{prefix}-watch.json");
            let update = item(&sample(&watch)).unwrap_or_else(|error| panic!("{watch}: {error}"));
            let Item::Changed { card: changed, .. } = update else {
                panic!("{watch}: expected a changed card");
            };

            for (name, read) in [(&get, &got), (&list, listed), (&watch, changed.as_ref())] {
                assert_spending_card(name, read, limit, limit_label, spent_label);
            }
        }
    }
}

fn assert_spending_card(
    name: &str,
    card: &Card,
    limit: &str,
    limit_label: &str,
    spent_label: &str,
) {
    assert_eq!(
        (card.id.as_str(), card.kind.as_str(), card.state.as_str()),
        ("el_1", "consent", "pending"),
        "{name}"
    );
    assert_eq!(card.requester, "Spending Tracker", "{name}");
    assert_eq!(card.target.as_deref(), Some("Spending Tracker"), "{name}");
    assert_eq!(card.target_kind.as_deref(), Some("spend"), "{name}");
    assert_eq!(
        card.subject.as_deref(),
        Some("reserved:astrocyte"),
        "{name}"
    );
    assert_eq!(card.agent, None, "{name}: the subject names no Fonso");
    assert_eq!(
        card.spend_scope,
        Some(SpendScope {
            kind: super::Spending::Limit(limit.into()),
            agent_id: Some("alfa".into()),
            project_id: None,
            credential_id: None,
        }),
        "{name}"
    );
    let facts: Vec<_> = card
        .facts
        .iter()
        .map(|(label, value)| (label.as_str(), value.as_str()))
        .collect();
    assert_eq!(
        facts,
        [
            (limit_label, "$1.00"),
            (spent_label, "$0.00"),
            ("This needs about", "$2.00"),
        ],
        "{name}"
    );
    assert_eq!(card.default.as_deref(), Some("deny"), "{name}");
    assert_eq!(card.require_presence, Some(true), "{name}");
    let options: Vec<_> = card
        .options
        .iter()
        .map(|choice| {
            (
                choice.id.as_str(),
                choice.label.as_str(),
                choice.effect.as_str(),
                card.runs_check(choice),
            )
        })
        .collect();
    assert_eq!(
        options,
        [
            ("allow_once", "Allow once", "grant", true),
            ("deny", "Don't allow", "decline", false),
        ],
        "{name}"
    );
}

#[test]
fn only_a_spending_tracker_card_names_the_alfonso_from_its_scope() {
    for limit in ["alfonso", "overall"] {
        let name = format!("{limit}-limit-desktop-get-reply.json");
        let reply: Value = serde_json::from_slice(&sample(&name)).unwrap();
        for (field, replacement) in [
            ("/result/requesterLabel", "reserved:example"),
            ("/result/target/kind", "service"),
            ("/result/kind", "package"),
        ] {
            let mut other = reply.clone();
            *other.pointer_mut(field).unwrap() = replacement.into();
            assert_eq!(card(&other).unwrap().spend_scope, None, "{name}: {field}");
        }
    }
}
