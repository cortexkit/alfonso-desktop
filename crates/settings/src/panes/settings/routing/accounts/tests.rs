use serde_json::{Value, json};

use super::*;
use crate::wire::account_choices::Query;

fn sample(name: &str) -> Value {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/route-account-choices-v1");
    serde_json::from_slice(&std::fs::read(dir.join(name)).unwrap()).unwrap()
}

/// The positions of a recorded reply, read through the same decoder and
/// checks a live reply goes through.
fn recorded(name: &str) -> Vec<Position> {
    let recording = sample(name);
    let query = match recording["request"]["params"]["provider"].as_str() {
        Some(provider) => Query::provider(provider),
        None => Query::every_provider(),
    };
    positions(&query.reply(&body(&recording["reply"])).unwrap())
}

/// The positions of `result`, a reply's `result` written for the test.
fn of(result: Value) -> Vec<Position> {
    let choices = Query::every_provider()
        .reply(&body(&json!({ "result": result })))
        .unwrap();
    positions(&choices)
}

fn body(reply: &Value) -> Vec<u8> {
    serde_json::to_vec(reply).unwrap()
}

/// One provider listing one account.
fn one(provider: &str, id: &str, kind: &str, sign_ins: Value) -> Position {
    let mut listed = of(json!({ "providers": [{
        "provider": provider,
        "accounts": [{ "account_id": id, "kind": kind, "sign_ins": sign_ins }],
    }]}));
    assert_eq!(listed.len(), 1);
    listed.remove(0)
}

fn names(position: &Position) -> (&str, &str) {
    (&position.title, &position.subtitle)
}

#[test]
fn providers_are_named_as_analytics_names_them() {
    assert_eq!(provider_name("anthropic"), "Anthropic");
    assert_eq!(provider_name("openai"), "OpenAI");
}

#[test]
fn a_shared_organization_names_seats_and_they_are_counted() {
    let seats = json!([
        { "email": "seat-one@example.com", "org_name": "Example Workspace", "plan": "business" },
        { "email": "seat-two@example.com", "org_name": "Example Workspace", "plan": "business" },
    ]);
    let position = one("openai", "acct-openai-workspace", "sign_in", seats);
    assert_eq!(
        names(&position),
        ("Example Workspace", "OpenAI \u{b7} 2 seats")
    );
}

#[test]
fn one_seat_with_only_an_email_is_named_by_it() {
    let position = one(
        "anthropic",
        "acct-a",
        "sign_in",
        json!([{ "email": "person@example.com" }]),
    );
    assert_eq!(names(&position), ("person@example.com", "Anthropic"));
}

#[test]
fn one_seat_with_an_organization_shows_its_email_beneath() {
    let position = one(
        "anthropic",
        "acct-a",
        "sign_in",
        json!([{ "email": "alex@example.com", "org_name": "Example", "plan": "max_20x" }]),
    );
    assert_eq!(
        names(&position),
        ("Example", "Anthropic \u{b7} alex@example.com")
    );
}

#[test]
fn a_key_is_named_by_its_provider_with_its_organization_beneath() {
    let position = one(
        "anthropic",
        "apikey:anthropic:example",
        "api_key",
        json!([{ "org_name": "Example Org" }]),
    );
    assert_eq!(names(&position), ("Anthropic API key", "Example Org"));
}

#[test]
fn a_key_with_nothing_to_name_it_shows_its_exact_id() {
    let position = one(
        "anthropic",
        "apikey:anthropic:example",
        "api_key",
        json!([{}]),
    );
    assert_eq!(
        names(&position),
        ("Anthropic API key", "apikey:anthropic:example")
    );
    // A key with no names and no condition can still be used.
    assert!(position.usable);
    assert_eq!(position.status(), None);
}

#[test]
fn a_gateway_with_nothing_to_name_it_shows_its_exact_id() {
    let position = one("openai", "gateway:openai-example", "gateway", json!([{}]));
    assert_eq!(
        names(&position),
        ("OpenAI gateway", "gateway:openai-example")
    );
}

#[test]
fn a_key_with_one_seats_email_and_no_organization_shows_the_email() {
    let position = one(
        "anthropic",
        "apikey:anthropic:example",
        "api_key",
        json!([{ "email": "key-owner@example.com" }]),
    );
    assert_eq!(
        names(&position),
        ("Anthropic API key", "key-owner@example.com")
    );
}

#[test]
fn a_key_with_two_seats_is_never_said_to_have_seats() {
    let position = one(
        "anthropic",
        "apikey:anthropic:example",
        "api_key",
        json!([{}, {}]),
    );
    assert_eq!(
        names(&position),
        ("Anthropic API key", "apikey:anthropic:example")
    );
}

#[test]
fn an_account_under_two_providers_is_one_shared_position() {
    let listed = of(json!({ "providers": [
        { "provider": "anthropic", "accounts": [
            { "account_id": "acct-shared", "kind": "sign_in", "sign_ins": [{ "email": "a@example.com" }] },
        ]},
        { "provider": "openai", "accounts": [
            { "account_id": "acct-shared", "kind": "api_key", "sign_ins": [{ "email": "b@example.com" }] },
        ]},
    ]}));
    assert_eq!(listed.len(), 1);
    assert_eq!(
        names(&listed[0]),
        (
            "Shared account",
            "Anthropic \u{b7} OpenAI \u{b7} acct-shared"
        )
    );
    assert_eq!(listed[0].providers, ["anthropic", "openai"]);
}

#[test]
fn an_account_under_two_providers_takes_an_organization_every_seat_shares() {
    let seat = json!({ "org_name": "Example" });
    let listed = of(json!({ "providers": [
        { "provider": "anthropic", "accounts": [
            { "account_id": "acct-shared", "kind": "sign_in", "sign_ins": [seat] },
        ]},
        { "provider": "openai", "accounts": [
            { "account_id": "acct-shared", "kind": "gateway", "sign_ins": [seat, seat] },
        ]},
    ]}));
    // Neither the provider entries nor the three sign-ins are counted as
    // seats across providers.
    assert_eq!(names(&listed[0]), ("Example", "Anthropic \u{b7} OpenAI"));
}

#[test]
fn seats_that_disagree_name_neither_organization_nor_plan() {
    let position = one(
        "anthropic",
        "acct-team",
        "sign_in",
        json!([
            { "email": "one@example.com", "org_name": "First Org", "plan": "max_20x" },
            { "email": "two@example.com", "org_name": "Second Org", "plan": "pro" },
        ]),
    );
    assert_eq!(names(&position), ("Anthropic", "2 seats \u{b7} acct-team"));
}

#[test]
fn seats_sharing_an_organization_but_not_an_email_show_no_email() {
    let position = one(
        "openai",
        "acct-team",
        "sign_in",
        json!([
            { "email": "one@example.com", "org_name": "Example" },
            { "email": "two@example.com", "org_name": "Example" },
        ]),
    );
    assert_eq!(names(&position), ("Example", "OpenAI \u{b7} 2 seats"));
}

#[test]
fn seats_identical_byte_for_byte_each_count() {
    let seat = json!({ "email": "same@example.com", "org_name": "Example" });
    let position = one("anthropic", "acct-a", "sign_in", json!([seat, seat]));
    assert_eq!(names(&position), ("Example", "Anthropic \u{b7} 2 seats"));
}

#[test]
fn blank_names_count_as_absent() {
    let position = one(
        "anthropic",
        "acct-a",
        "sign_in",
        json!([{ "email": " ", "org_name": "", "plan": "\t", "condition": "  " }]),
    );
    assert_eq!(names(&position), ("Anthropic", "acct-a"));
    assert!(position.usable);
}

#[test]
fn no_plan_is_ever_shown() {
    let position = one(
        "anthropic",
        "acct-a",
        "sign_in",
        json!([{ "plan": "max_20x" }]),
    );
    assert_eq!(names(&position), ("Anthropic", "acct-a"));
}

#[test]
fn rows_that_would_read_the_same_show_their_ids() {
    let key = |id: &str| json!({ "account_id": id, "kind": "api_key", "sign_ins": [{ "org_name": "Example Org" }] });
    let listed = of(json!({ "providers": [{
        "provider": "anthropic",
        "accounts": [key("apikey:anthropic:one"), key("apikey:anthropic:two")],
    }]}));
    let shown: Vec<_> = listed.iter().map(names).collect();
    assert_eq!(
        shown,
        [
            (
                "Anthropic API key",
                "Example Org \u{b7} apikey:anthropic:one"
            ),
            (
                "Anthropic API key",
                "Example Org \u{b7} apikey:anthropic:two"
            ),
        ]
    );
    // The ids were settled over the whole reply: a search showing one of
    // the two rows still shows its id.
    let found = find(&listed, "anthropic:two");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].subtitle, "Example Org \u{b7} apikey:anthropic:two");
}

#[test]
fn an_account_is_unavailable_only_when_every_seat_has_a_condition() {
    let all = one(
        "anthropic",
        "acct-a",
        "sign_in",
        json!([
            { "email": "a@example.com", "condition": "needs_reauth" },
            { "email": "b@example.com", "condition": "expired" },
        ]),
    );
    assert!(!all.usable);
    assert_eq!(all.status(), Some("Unavailable"));
    // The status stands apart: the name is the one a usable account has.
    assert_eq!(names(&all), ("Anthropic", "2 seats \u{b7} acct-a"));

    let some = one(
        "anthropic",
        "acct-a",
        "sign_in",
        json!([
            { "email": "a@example.com", "condition": "needs_reauth" },
            { "email": "b@example.com" },
        ]),
    );
    assert!(some.usable);
    assert_eq!(some.status(), None);
}

#[test]
fn every_provider_recording_names_each_account() {
    let listed = recorded("every-provider.json");
    let shown: Vec<_> = listed
        .iter()
        .map(|position| {
            (
                position.account_id.as_str(),
                position.title.as_str(),
                position.subtitle.as_str(),
                position.status(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            (
                "acct-anthropic-a",
                "Example Org",
                "Anthropic \u{b7} person-a@example.com",
                None
            ),
            (
                "acct-anthropic-b",
                "person-b@example.com",
                "Anthropic",
                Some("Unavailable")
            ),
            (
                "apikey:anthropic:example",
                "Anthropic API key",
                "Example Org",
                None
            ),
            (
                "gateway:anthropic-gw-example",
                "Anthropic Gw Example gateway",
                "Example Company",
                None
            ),
            (
                "acct-openai-workspace",
                "Example Workspace",
                "OpenAI \u{b7} 2 seats",
                None
            ),
        ]
    );
    // paired-app.json records the same read made from a paired device's
    // app; Routing answers it with the reply every-provider.json holds.
    assert_eq!(recorded("paired-app.json"), listed);
}

#[test]
fn provider_recordings_list_only_that_providers_accounts() {
    let ids = |name: &str| -> Vec<String> {
        recorded(name)
            .into_iter()
            .map(|position| position.account_id)
            .collect()
    };
    assert_eq!(
        ids("provider-filter.json"),
        [
            "acct-anthropic-a",
            "acct-anthropic-b",
            "apikey:anthropic:example"
        ]
    );
    assert_eq!(
        ids("gateway-account.json"),
        ["gateway:anthropic-gw-example"]
    );
    assert!(recorded("unknown-provider.json").is_empty());
}

/// The recorded reply with one account also listed under a second
/// provider, its seat naming a different organization and plan.
#[test]
fn a_recorded_account_under_two_providers_is_grouped() {
    let mut recording = sample("every-provider.json");
    let providers = recording["reply"]["result"]["providers"]
        .as_array_mut()
        .unwrap();
    providers[0]["accounts"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "account_id": "acct-openai-workspace",
            "kind": "sign_in",
            "sign_ins": [{ "org_name": "Other Org", "plan": "max_20x" }],
        }));
    let choices = Query::every_provider()
        .reply(&body(&recording["reply"]))
        .unwrap();
    let listed = positions(&choices);
    assert_eq!(listed.len(), 5);
    let shared = &listed[3];
    assert_eq!(shared.account_id, "acct-openai-workspace");
    assert_eq!(shared.providers, ["anthropic", "openai"]);
    assert_eq!(
        names(shared),
        (
            "Shared account",
            "Anthropic \u{b7} OpenAI \u{b7} acct-openai-workspace"
        )
    );
}

#[test]
fn search_reads_only_what_rows_show_and_their_providers_and_ids() {
    let listed = recorded("every-provider.json");
    let found = |typed: &str| -> Vec<&str> {
        find(&listed, typed)
            .into_iter()
            .map(|position| position.account_id.as_str())
            .collect()
    };
    // Nothing typed shows every row.
    assert_eq!(found("  ").len(), 5);
    // A title, an email shown beneath, a provider's name and id.
    assert_eq!(found("workspace"), ["acct-openai-workspace"]);
    assert_eq!(found("PERSON-A@"), ["acct-anthropic-a"]);
    assert_eq!(found("openai"), ["acct-openai-workspace"]);
    assert_eq!(found("gw-example"), ["gateway:anthropic-gw-example"]);
    // An exact id the row does not show.
    assert_eq!(found("acct-anthropic-b"), ["acct-anthropic-b"]);
    // A plan, a condition and an email no row shows find nothing.
    assert!(found("max_20x").is_empty());
    assert!(found("needs_reauth").is_empty());
    assert!(found("key-owner").is_empty());
    assert!(found("seat-two").is_empty());
}

#[test]
fn saved_entries_read_as_their_ids_before_a_good_reply() {
    let row = saved_row("acct-anthropic-a", None);
    assert_eq!(
        row,
        SavedRow {
            title: "acct-anthropic-a".into(),
            subtitle: None,
            status: None,
        }
    );
}

#[test]
fn saved_entries_take_their_accounts_names_after_a_good_reply() {
    let listed = recorded("every-provider.json");
    let row = saved_row("acct-anthropic-a", Some(&listed));
    assert_eq!(row.title, "Example Org");
    assert_eq!(
        row.subtitle.as_deref(),
        Some("Anthropic \u{b7} person-a@example.com")
    );
    assert_eq!(row.status, None);

    // An unavailable account keeps its name, with the status apart.
    let row = saved_row("acct-anthropic-b", Some(&listed));
    assert_eq!(row.title, "person-b@example.com");
    assert_eq!(row.status, Some("Unavailable"));

    // Only an exact id matches.
    let row = saved_row("ACCT-anthropic-a", Some(&listed));
    assert_eq!(row.title, "Not listed");
    assert_eq!(row.subtitle.as_deref(), Some("ACCT-anthropic-a"));
    assert_eq!(row.status, None);
}

#[test]
fn a_blank_saved_entry_is_not_listed_whatever_was_read() {
    let listed = recorded("every-provider.json");
    let empty = recorded("unknown-provider.json");
    for stored in ["", "   "] {
        for named in [None, Some(listed.as_slice()), Some(empty.as_slice())] {
            assert_eq!(
                saved_row(stored, named),
                SavedRow {
                    title: "Not listed".into(),
                    subtitle: None,
                    status: None,
                }
            );
        }
    }
}
