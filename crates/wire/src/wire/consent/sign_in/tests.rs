//! Every recorded reply about a card with a sign-in button, as Approvals
//! served it (`fixtures/consent-sign-in-v1` for a server, `-v2` for Google
//! Workspace and Slack), and what is left out of a card whose button can't be
//! used.

use serde_json::{Value, json};

use super::super::{ACCESS_ADDED, Answered, Approvals, Card, Item, Update, answered, card, page};
use super::super::{card_from_bytes, item};
use super::*;

macro_rules! sample {
    ($name:literal) => {
        sample!("v1", $name)
    };
    ($version:literal, $name:literal) => {
        serde_json::from_str::<Value>(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/consent-sign-in-",
            $version,
            "/",
            $name,
            ".json"
        )))
        .unwrap()
    };
}

const APPS: [&str; 3] = ["local_desktop", "paired_desktop", "phone"];

fn cloudflare(scopes: &[&str]) -> SignIn {
    SignIn {
        label: "Add access…".into(),
        provider: "mcp".into(),
        id: "oauth:mcp:mcp.cloudflare.com-08594bff".into(),
        resource: Some("https://mcp.cloudflare.com/mcp".into()),
        scopes: scopes.iter().map(|scope| (*scope).to_owned()).collect(),
    }
}

fn first() -> SignIn {
    cloudflare(&["account:read", "user:read", "workers:read", "workers:write"])
}

fn read(reply: &Value) -> Card {
    card_from_bytes(&serde_json::to_vec(reply).unwrap()).unwrap()
}

fn delivered(watch: &Value) -> Card {
    match item(&serde_json::to_vec(watch).unwrap()).unwrap() {
        Item::Changed { card, .. } => *card,
        _ => panic!("the recorded item says a card changed"),
    }
}

/// The filed card reads the same from its own read and from the list, on
/// every app, and both of its answers are declines.
#[test]
fn the_filed_card_has_its_button_in_every_read() {
    let filed = sample!("filed");
    for app in APPS {
        let reads = &filed["apps"][app];
        let got = read(&reads["get"]["reply"]);
        assert_eq!(got.sign_in.as_deref(), Some(&first()), "{app}");
        assert_eq!(got.title, "Cloudflare needs more access");
        assert_eq!(got.requester, "Service Connections");
        assert!(got.options.iter().all(|one| one.effect == "decline"));
        assert!(!got.access_added);
        let body = serde_json::to_vec(&reads["list"]["reply"]).unwrap();
        let (cards, next, unread) = page(&body).unwrap();
        assert_eq!(cards, [got], "{app}");
        assert!(next.is_none() && unread.is_empty(), "{app}");
    }
}

/// The second filing changes the card under its id, in the watch and in
/// every read after it, and the held card is replaced with it.
#[test]
fn a_change_in_place_brings_the_new_permissions_under_the_same_id() {
    let change = sample!("change-in-place");
    let before = read(&change["phone_get_before"]["reply"]);
    let after = delivered(&change["watch_item"]);
    let more = cloudflare(&[
        "account:read",
        "user:read",
        "workers:read",
        "workers:write",
        "d1:write",
    ]);
    assert_eq!(before.sign_in.as_deref(), Some(&first()));
    assert_eq!(after.sign_in.as_deref(), Some(&more));
    assert_eq!(before.id, after.id);
    assert_eq!(after.facts[0].1, "workers:write, d1:write");
    for app in APPS {
        let reads = &change["apps_after"][app];
        assert_eq!(read(&reads["get"]["reply"]), after, "{app}");
        let body = serde_json::to_vec(&reads["list"]["reply"]).unwrap();
        assert_eq!(
            page(&body).unwrap().0,
            std::slice::from_ref(&after),
            "{app}"
        );
    }
    let mut held = Approvals::default();
    held.apply(Update::All(vec![before]));
    assert!(held.apply(Update::Changed(Box::new(after.clone()))));
    assert_eq!(held.cards[&after.id], after);
}

/// A card withdrawn because the access is there says so after it left the
/// list, on this computer's list and a paired one's; one withdrawn without a
/// reason doesn't, and neither does one that is asked again.
#[test]
fn only_a_card_withdrawn_for_added_access_says_so() {
    let filed = read(&sample!("filed")["apps"]["local_desktop"]["get"]["reply"]);
    for (closed, added) in [
        (sample!("closed-access-added"), true),
        (sample!("closed-without-reason"), false),
    ] {
        let left = delivered(&closed["watch_item"]);
        assert_eq!(left.state, "withdrawn");
        assert_eq!(left.access_added, added);
        for app in APPS {
            let got = read(&closed["apps_get"][app]["reply"]);
            assert_eq!(got.access_added, added, "{app}");
            assert_eq!(got.state, "withdrawn", "{app}");
        }
        for computer in [None, Some("mac-garden")] {
            let mut held = Approvals::default();
            let mut apply = |update| match computer {
                None => held.apply(update),
                Some(there) => held.apply_there(there, update),
            };
            apply(Update::All(vec![filed.clone()]));
            assert!(apply(Update::Changed(Box::new(left.clone()))));
            assert!(held.cards.is_empty());
            assert_eq!(held.access_added(&left.id), added);
            held.apply(Update::Changed(Box::new(filed.clone())));
            assert!(!held.access_added(&left.id), "asked again");
        }
        // An answer that came too late says the same.
        let late = json!({"result": {"ok": false, "code": "conflict",
            "elicitation": closed["apps_get"]["local_desktop"]["reply"]["result"]}});
        let (outcome, _) = answered(&serde_json::to_vec(&late).unwrap()).unwrap();
        let Answered::Closed(words) = outcome else {
            panic!("the card was closed first");
        };
        assert_eq!(words == ACCESS_ADDED, added, "{words}");
    }
}

/// Both recorded answers settle the card as declines do.
#[test]
fn both_answers_settle_the_card() {
    for sample in [sample!("answered-not-now"), sample!("answered-dont-ask")] {
        let reply = &sample["answer"]["reply"];
        let (outcome, card) = answered(&serde_json::to_vec(reply).unwrap()).unwrap();
        assert_eq!(outcome, Answered::Taken);
        let card = card.expect("the reply holds the settled card");
        assert_eq!(card.state, "answered");
        assert!(!card.access_added);
    }
}

/// Every filing Approvals refuses for what its button says is one this app
/// draws no button for either, had it been served. The filings refused for
/// anything else have a usable button.
#[test]
fn a_button_approvals_refuses_is_none_here_either() {
    let refusals = sample!("refusals");
    let cases = refusals.as_object().unwrap();
    let mut refused = Vec::new();
    for (name, case) in cases {
        let filing = case.get("file").unwrap_or(case);
        let Some(button) = filing["params"].get("sign_in") else {
            assert_eq!(name, "withdraw_reason_without_sign_in");
            continue;
        };
        if decode(button).is_err() {
            refused.push(name.as_str());
        }
    }
    assert_eq!(
        refused,
        [
            "id",
            "label",
            "missing_member",
            "no_scopes",
            "provider",
            "repeated_scope",
            "resource",
            "scope_with_space",
        ]
    );
    // An unknown member changes nothing this app sends, and the size of all
    // the permissions together is for Approvals to limit.
    assert!(decode(&refusals["unknown_member"]["params"]["sign_in"]).is_ok());
    assert!(decode(&refusals["scopes_too_long_together"]["params"]["sign_in"]).is_ok());
}

/// Google Workspace's or Slack's sign-in, which names no address.
fn plain(provider: &str, id: &str, scopes: &[&str]) -> SignIn {
    SignIn {
        label: "Add permission…".into(),
        provider: provider.into(),
        id: id.into(),
        resource: None,
        scopes: scopes.iter().map(|scope| (*scope).to_owned()).collect(),
    }
}

const MODIFY: &str = "https://www.googleapis.com/auth/gmail.modify";
const LABELS: &str = "https://www.googleapis.com/auth/gmail.labels";

/// Every read and the watch of both recorded cards have the button, Slack's
/// with the label in its id.
#[test]
fn googles_and_slacks_cards_name_no_address_in_every_read() {
    for (filed, button) in [
        (
            sample!("v2", "filed"),
            plain("google-workspace", "oauth:google-workspace", &[MODIFY]),
        ),
        (
            sample!("v2", "slack-labelled"),
            plain("slack", "oauth:slack:acme", &["chat:write"]),
        ),
    ] {
        let watched = delivered(&filed["watch_item"]);
        assert_eq!(watched.sign_in.as_deref(), Some(&button));
        assert!(watched.options.iter().all(|one| one.effect == "decline"));
        for app in APPS {
            let reads = &filed["apps"][app];
            assert_eq!(read(&reads["get"]["reply"]), watched, "{app}");
            let body = serde_json::to_vec(&reads["list"]["reply"]).unwrap();
            assert_eq!(
                page(&body).unwrap().0,
                std::slice::from_ref(&watched),
                "{app}"
            );
        }
    }
}

#[test]
fn googles_card_gains_a_permission_and_closes_as_added() {
    let change = sample!("v2", "change-in-place");
    let id = "oauth:google-workspace";
    let before = read(&change["phone_get_before"]["reply"]);
    let one = plain("google-workspace", id, &[MODIFY]);
    assert_eq!(before.sign_in.as_deref(), Some(&one));
    let after = delivered(&change["watch_item"]);
    let two = plain("google-workspace", id, &[MODIFY, LABELS]);
    assert_eq!(after.sign_in.as_deref(), Some(&two));
    assert_eq!(before.id, after.id);
    for app in APPS {
        let reads = &change["apps_after"][app];
        assert_eq!(read(&reads["get"]["reply"]), after, "{app}");
        let body = serde_json::to_vec(&reads["list"]["reply"]).unwrap();
        assert_eq!(
            page(&body).unwrap().0,
            std::slice::from_ref(&after),
            "{app}"
        );
    }

    let closed = sample!("v2", "closed-access-added");
    let left = delivered(&closed["watch_item"]);
    assert!(left.access_added && left.state == "withdrawn");
    for app in APPS {
        assert_eq!(read(&closed["apps_get"][app]["reply"]), left, "{app}");
    }
}

/// The refusals of the second set, by the same rule as the first set's.
#[test]
fn googles_and_slacks_refused_buttons_are_none_here_either() {
    let refusals = sample!("v2", "refusals");
    let refused: Vec<&str> = refusals
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, case)| {
            let filing = case.get("file").unwrap_or(case);
            let button = filing["params"].get("sign_in");
            button.is_some_and(|button| decode(button).is_err())
        })
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(
        refused,
        [
            "google_workspace_65_scopes",
            "google_workspace_id_empty_label",
            "google_workspace_id_of_slack",
            "google_workspace_id_suffix",
            "google_workspace_id_with_space",
            "google_workspace_no_scopes",
            "google_workspace_resource_null",
            "google_workspace_scope_with_space",
            "google_workspace_with_resource",
            "label",
            "mcp_513_scopes",
            "mcp_id_of_google_workspace",
            "mcp_id_without_prefix",
            "mcp_without_resource",
            "missing_label",
            "slack_65_scopes",
            "slack_id_empty_label",
            "slack_id_of_google_workspace",
            "slack_id_suffix",
            "slack_id_too_long",
            "slack_missing_id",
            "slack_repeated_scope",
            "slack_with_resource",
            "unknown_provider",
        ]
    );
}

/// A button this app can't use, whatever is wrong with it, leaves the card
/// with its words and both answers.
#[test]
fn a_malformed_button_leaves_the_card_and_its_answers() {
    let whole = read(&sample!("filed")["apps"]["local_desktop"]["get"]["reply"]);
    for wrong in [
        json!(null),
        json!("Add access…"),
        json!({}),
        json!({"label": "Add access…", "provider": "microsoft-365", "id": "oauth:microsoft-365",
            "scopes": ["Mail.Send"]}),
        json!({"label": " ", "provider": "slack", "id": "oauth:slack", "scopes": ["chat:write"]}),
        json!({"label": "Add", "provider": "slack", "id": "", "scopes": ["chat:write"]}),
        json!({"label": "Add", "provider": "slack", "id": "oauth:slack", "scopes": [1]}),
        json!({"label": "Add", "provider": "slack", "id": "oauth:slack", "scopes": "chat:write"}),
    ] {
        let mut record =
            sample!("filed")["apps"]["local_desktop"]["get"]["reply"]["result"].clone();
        record["signIn"] = wrong.clone();
        assert_eq!(
            card(&record).unwrap(),
            Card {
                sign_in: None,
                ..whole.clone()
            },
            "{wrong}"
        );
    }
}
