//! The sign-in behind an approval card's button: what it sends, and that how
//! it ended is given to the card once and holds up nothing after.

use super::*;
use crate::sign_ins::state::CardEnding;
use crate::sign_ins::words;
use crate::wire::consent::sign_in::SignIn;

const CARD: &str = "el_1";
const ID: &str = "oauth:mcp:mcp.cloudflare.com-08594bff";

/// The button of the recorded card.
fn recorded() -> SignIn {
    let filed: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/consent-sign-in-v1/filed.json"
    ))
    .unwrap();
    let card = crate::wire::consent::card(&filed["apps"]["local_desktop"]["get"]["reply"]);
    *card.unwrap().sign_in.unwrap()
}

fn listed() -> Route {
    let mut route = Route::new();
    route.list(vec![row(ID, "ok")]);
    route
}

fn start(route: &mut Route, card: &str, sign_in: &SignIn) -> Option<WriteId> {
    let (card, sign_in) = (card.to_owned(), sign_in.clone());
    route.action(Press::Direct, move |state, input| {
        state.start_for_card(&card, "Cloudflare", &sign_in, input)
    })
}

fn live(route: &mut Route) {
    let id = start(route, CARD, &recorded()).expect("the sign-in starts");
    route.start_reply(
        id,
        json!({"result": {"session": "s-1", "mode": "loopback", "url": "https://sign-in.example/"}}),
    );
}

#[test]
fn the_start_sends_the_cards_members_as_they_stand() {
    let mut route = listed();
    live(&mut route);
    assert_eq!(
        route.writes[0].2,
        json!({"method": "login.start", "params": {
            "provider": "mcp", "id": ID, "resource": "https://mcp.cloudflare.com/mcp",
            "replace": true,
            "scopes": ["account:read", "user:read", "workers:read", "workers:write"],
        }})
    );
    assert_eq!(route.state.panel().and_then(Panel::card), Some(CARD));
    // The vault takes one sign-in at a time, and a server may need more
    // permissions than a review may add.
    assert!(!route.state.may_start_for_card());
    let mut many = recorded();
    many.scopes = (0..512).map(|at| format!("scope:{at}")).collect();
    assert_eq!(start(&mut route, "el_2", &many), None);
    route.state.leave_card("el_2");
    assert!(route.state.panel().is_some(), "another card's is kept");
    route.state.leave_card(CARD);
    assert!(route.state.may_start_for_card());
    assert!(start(&mut route, "el_2", &many).is_some());
}

/// A press that is none starts nothing.
#[test]
fn a_refused_press_sends_nothing() {
    let mut route = listed();
    let sign_in = recorded();
    let started = route.action(Press::Refused, move |state, input| {
        state.start_for_card(CARD, "Cloudflare", &sign_in, input)
    });
    assert_eq!(started, None);
    assert!(route.writes.is_empty() && route.state.panel().is_none());
}

/// Each ending is taken once, frees the vault for the next sign-in, and says
/// nothing in the Sign-ins & keys list. The words are that list's own.
#[test]
fn an_ending_is_taken_once_and_leaves_nothing_behind() {
    let failed = |words: &str| CardEnding::Failed(words.to_owned().into());
    for (event, ending) in [
        (
            json!({"event": "done", "id": ID, "notes": [],
                "identity": {"account_id": null, "email": null, "org_name": null}}),
            CardEnding::Saved,
        ),
        (
            json!({"event": "failed", "reason": "cancelled"}),
            failed("The sign-in was cancelled. Nothing was changed."),
        ),
        (
            json!({"event": "failed", "reason": "provider_denied"}),
            failed("Cloudflare refused the sign-in. Nothing was changed."),
        ),
        (
            json!({"event": "failed", "reason": "scope_not_granted",
                "missing_scopes": ["workers:write"]}),
            failed(
                "These permissions weren\u{2019}t allowed, so nothing was changed: workers:write.",
            ),
        ),
        (
            json!({"event": "something_new"}),
            failed(words::UNKNOWN_ENDING),
        ),
    ] {
        let mut route = listed();
        live(&mut route);
        assert!(!route.state.card_ending_due());
        route.session_event(json!({ "result": event }));
        assert!(route.state.card_ending_due());
        assert_eq!(
            route.state.take_card_ending(),
            Some((CARD.to_owned(), ending))
        );
        assert!(!route.state.card_ending_due());
        assert_eq!(route.state.take_card_ending(), None);
        assert!(route.state.may_start_for_card());
        assert_eq!(route.state.list_notice(), None);
        assert_eq!(route.state.opened_row(), None);
    }
}

/// A refused start and a lost connection end it too, with words.
#[test]
fn a_refused_start_and_a_lost_connection_end_it_with_words() {
    let mut route = listed();
    let id = start(&mut route, CARD, &recorded()).unwrap();
    route.start_reply(id, refusal("not_found"));
    let gone = "That account is no longer in the vault, so nothing was changed.";
    assert_eq!(
        route.state.take_card_ending(),
        Some((CARD.to_owned(), CardEnding::Failed(gone.into())))
    );

    let mut route = listed();
    live(&mut route);
    route.state.route_lost();
    let ended = "This sign-in has ended. Start it again.";
    assert_eq!(
        route.state.take_card_ending(),
        Some((CARD.to_owned(), CardEnding::Failed(ended.into())))
    );
    assert_eq!(route.writes.len(), 1, "nothing starts by itself");
}

/// Google Workspace's and Slack's recorded buttons go to the vault as they
/// stand: with the label in the id, without an address, and nothing added.
#[test]
fn googles_and_slacks_buttons_are_sent_as_they_stand() {
    for sample in [
        include_str!("../../../../../../fixtures/consent-sign-in-v2/filed.json"),
        include_str!("../../../../../../fixtures/consent-sign-in-v2/slack-labelled.json"),
    ] {
        let filed: Value = serde_json::from_str(sample).unwrap();
        let reply = &filed["apps"]["local_desktop"]["get"]["reply"];
        let sign_in = crate::wire::consent::card(reply).unwrap().sign_in.unwrap();
        let mut route = Route::new();
        route.list(Vec::new());
        assert!(start(&mut route, CARD, &sign_in).is_some());
        let mut params = reply["result"]["signIn"].clone();
        params.as_object_mut().unwrap().remove("label");
        params["replace"] = json!(true);
        assert_eq!(
            route.writes[0].2,
            json!({"method": "login.start", "params": params})
        );
    }
}
