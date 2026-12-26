use serde_json::Value;

use super::*;
use crate::wire::consent;

fn read(reply: &Value) -> Card {
    consent::card(reply).unwrap()
}

fn sample(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn filed() -> Card {
    read(
        &sample(fixture!("consent-sign-in-v1/filed.json"))["apps"]["local_desktop"]["get"]["reply"],
    )
}

fn listed(card: &Card) -> BTreeMap<String, Card> {
    BTreeMap::from([(card.id.clone(), card.clone())])
}

/// The name stands before the title's fixed end. A title of another shape
/// leaves it to the vault's row, and no name is ever made from the id.
#[test]
fn the_service_is_named_by_the_title_or_the_vaults_row() {
    let mut card = filed();
    assert_eq!(service(&card, None).as_deref(), Some("Cloudflare"));
    assert_eq!(service(&card, Some("Row")).as_deref(), Some("Cloudflare"));
    card.title = "More access needed".into();
    assert_eq!(service(&card, Some("Row")).as_deref(), Some("Row"));
    assert_eq!(service(&card, None), None);
    assert_eq!(waiting(Some("Cloudflare")), "Waiting for Cloudflare…");
    assert_eq!(waiting(None), "Waiting for the service…");
}

/// A saved sign-in is checked for 20 seconds, and no longer: then the button
/// is back with the line that the check goes on.
#[test]
fn a_check_ends_after_twenty_seconds() {
    let card = filed();
    let cards = listed(&card);
    let start = Instant::now();
    let mut endings = Endings::default();
    endings.keep(&card, CardEnding::Saved, start);
    assert_eq!(endings.standing(&card.id), Some(Standing::Checking));
    let almost = start + Duration::from_millis(19_999);
    assert!(!endings.due(&cards, almost));
    endings.settle(&cards, almost);
    assert_eq!(endings.standing(&card.id), Some(Standing::Checking));
    let over = start + Duration::from_secs(20);
    assert!(endings.due(&cards, over));
    endings.settle(&cards, over);
    let late = Standing::Again {
        line: "The sign-in is saved. Service Connections is still checking it.",
        failed: false,
    };
    assert_eq!(endings.standing(&card.id), Some(late));
    assert!(!endings.due(&cards, over + CHECK_FOR), "settled once");
}

/// The recorded change in place ends what was said about the card before it,
/// and so does the card leaving. A name read later isn't a change of the card.
#[test]
fn a_changed_or_closed_card_starts_afresh() {
    let card = filed();
    let change = sample(fixture!("consent-sign-in-v1/change-in-place.json"));
    let changed = read(&change["watch_item"]["card"]);
    assert_eq!(card.id, changed.id);
    let now = Instant::now();
    for (cards, stays) in [
        (listed(&card), true),
        (listed(&changed), false),
        (BTreeMap::new(), false),
    ] {
        for how in [CardEnding::Saved, CardEnding::Failed("No.".into())] {
            let mut endings = Endings::default();
            endings.keep(&card, how, now);
            assert_eq!(endings.due(&cards, now), !stays);
            endings.settle(&cards, now);
            assert_eq!(endings.standing(&card.id).is_some(), stays);
        }
    }
    let mut endings = Endings::default();
    endings.keep(&card, CardEnding::Failed("No.".into()), now);
    let mut renamed = card.clone();
    renamed.requester = "Service Connections on mac-garden".into();
    endings.settle(&listed(&renamed), now);
    assert_eq!(
        endings.standing(&card.id),
        Some(Standing::Again {
            line: "No.",
            failed: true
        })
    );
    endings.forget(&card.id);
    assert_eq!(endings.standing(&card.id), None);
}

/// Every recorded waiting card, on every app, has its button and its service's
/// name, and a press opens exactly what the button was drawn for. A press for
/// the card as it was before it changed opens nothing, and a closed card has no
/// button.
#[test]
fn every_recorded_card_opens_only_what_it_was_drawn_for() {
    const APPS: [&str; 3] = ["local_desktop", "paired_desktop", "phone"];
    for (filed, name) in [
        (fixture!("consent-sign-in-v1/filed.json"), "Cloudflare"),
        (fixture!("consent-sign-in-v2/filed.json"), "Gmail"),
        (fixture!("consent-sign-in-v2/slack-labelled.json"), "Slack"),
    ] {
        let filed = sample(filed);
        for app in APPS {
            let card = read(&filed["apps"][app]["get"]["reply"]);
            let drawn = button(&card).expect("a waiting card has its button");
            assert_eq!(pressed(&card, drawn), Some(drawn), "{app}");
            assert_eq!(service(&card, None).as_deref(), Some(name), "{app}");
        }
    }
    for change in [
        fixture!("consent-sign-in-v1/change-in-place.json"),
        fixture!("consent-sign-in-v2/change-in-place.json"),
    ] {
        let change = sample(change);
        let before = read(&change["phone_get_before"]["reply"]);
        let old = button(&before).unwrap();
        for app in APPS {
            let after = read(&change["apps_after"][app]["get"]["reply"]);
            let new = button(&after).unwrap();
            assert_eq!(new.scopes.len(), old.scopes.len() + 1, "{app}");
            assert_eq!(pressed(&after, old), None, "{app}: the older list");
            assert_eq!(pressed(&after, new), Some(new), "{app}");
        }
    }
    for closed in [
        fixture!("consent-sign-in-v1/closed-access-added.json"),
        fixture!("consent-sign-in-v1/closed-without-reason.json"),
        fixture!("consent-sign-in-v2/closed-access-added.json"),
    ] {
        let closed = sample(closed);
        for app in APPS {
            let card = read(&closed["apps_get"][app]["reply"]);
            assert!(card.sign_in.is_some(), "a settled card still names it");
            assert_eq!(button(&card), None, "{app}");
        }
    }
}

/// The line that sends the person to the place where the open sign-in stands
/// names that place as the app does.
#[test]
fn the_line_about_another_sign_in_names_its_place() {
    assert!(ANOTHER_OPEN.contains(crate::views::SIGN_INS_PLACE));
}
