//! Signing in again to a saved Google or Slack account brings along what the
//! installed plugins need. A plugin installed after the sign-in was made has
//! no permission of its own yet, and nothing else asks for it.

use super::*;
use crate::sign_ins::rows::RowAction;

const GOOGLE: &str = "oauth:google-workspace";
const CALENDAR: &str = "https://www.googleapis.com/auth/calendar.events";
const GMAIL: &str = "https://www.googleapis.com/auth/gmail.modify";

fn account(id: &str, provider: Option<&str>) -> Value {
    let mut row = row(id, "ok");
    row["provider"] = json!(provider);
    row["identity"] = json!("ada@example.com");
    row
}

fn listed() -> Route {
    let mut route = Route::new();
    route.list(vec![
        account(GOOGLE, Some("google-workspace")),
        account("oauth:google-workspace:work", None),
        account("oauth:slack", Some("slack")),
        account("oauth:notion", Some("notion")),
    ]);
    route
}

fn needs(route: &Route, provider: &str) -> Read {
    route
        .reads
        .iter()
        .rev()
        .find(|read| matches!(read.kind, ReadKind::NeededScopes(asked) if asked == provider))
        .cloned()
        .expect("the page asks what the plugins need")
}

fn answer(route: &mut Route, scopes: &[&str]) {
    let read = needs(route, "google-workspace");
    route.reply(
        &read,
        json!({"provider": "google-workspace", "packages": [], "scopes": scopes}),
    );
}

/// Presses Sign in again on the row `id`, opened, and gives what was sent.
fn sign_in_again(route: &mut Route, id: &str) -> Value {
    route.state.open_row(id);
    let key = route.state.row_key(id).unwrap();
    let sent = route.writes.len();
    route.action(Press::Direct, move |state, input| {
        state.start_row(&key, RowAction::SignInAgain, input)
    });
    assert_eq!(route.writes.len(), sent + 1, "one press sends one sign-in");
    let sent = &route.writes.last().unwrap().2;
    assert_eq!(sent["method"], "login.start");
    sent["params"].clone()
}

#[test]
fn each_service_that_can_ask_for_more_is_asked_about_once_a_list() {
    let mut route = listed();
    let asked = |route: &Route| {
        let mut asked: Vec<&str> = route
            .reads
            .iter()
            .filter_map(|read| match read.kind {
                ReadKind::NeededScopes(provider) => Some(provider),
                _ => None,
            })
            .collect();
        asked.sort_unstable();
        asked
    };
    assert_eq!(asked(&route), ["google-workspace", "slack"]);
    // A plugin may have been installed since, so the next list asks again.
    route.notice();
    route.list(vec![account(GOOGLE, Some("google-workspace"))]);
    assert_eq!(
        asked(&route),
        ["google-workspace", "google-workspace", "slack"]
    );
}

#[test]
fn signing_in_again_asks_for_what_every_installed_plugin_needs() {
    for id in [GOOGLE, "oauth:google-workspace:work"] {
        let mut route = listed();
        answer(&mut route, &[CALENDAR, GMAIL]);
        assert_eq!(
            sign_in_again(&mut route, id),
            json!({
                "provider": "google-workspace", "id": id, "replace": true,
                "scopes": [CALENDAR, GMAIL],
            })
        );
    }
}

#[test]
fn without_an_answer_the_sign_in_asks_for_what_it_had() {
    let plain = json!({"id": GOOGLE, "replace": true});
    let mut waiting = listed();
    assert_eq!(sign_in_again(&mut waiting, GOOGLE), plain);

    let mut nothing = listed();
    answer(&mut nothing, &[]);
    assert_eq!(sign_in_again(&mut nothing, GOOGLE), plain);

    let mut unreadable = listed();
    let read = needs(&unreadable, "google-workspace");
    unreadable.reply(&read, json!({"provider": "slack", "scopes": [GMAIL]}));
    assert_eq!(sign_in_again(&mut unreadable, GOOGLE), plain);

    let mut other = listed();
    answer(&mut other, &[GMAIL]);
    assert_eq!(
        sign_in_again(&mut other, "oauth:notion"),
        json!({"id": "oauth:notion", "replace": true}),
        "another service's sign-in is as before"
    );
}

/// A newer read that is on its way or has failed leaves the last answer.
#[test]
fn the_last_answer_holds_while_a_newer_one_is_awaited() {
    let mut route = listed();
    answer(&mut route, &[GMAIL]);
    route.notice();
    route.list(vec![account(GOOGLE, Some("google-workspace"))]);
    assert_eq!(sign_in_again(&mut route, GOOGLE)["scopes"], json!([GMAIL]));
}

#[test]
fn a_permission_that_was_not_allowed_is_named() {
    let mut route = listed();
    answer(&mut route, &[GMAIL]);
    sign_in_again(&mut route, GOOGLE);
    let start = route.state.panel().unwrap().id();
    route.start_reply(
        start,
        json!({"result": {"session": "s-1", "mode": "loopback", "url": "https://accounts.example/"}}),
    );
    route.session_event(json!({"result": {
        "event": "failed", "reason": "scope_not_granted", "missing_scopes": [GMAIL],
    }}));
    let panel = route.state.panel().unwrap();
    assert_eq!(
        panel.problem().unwrap(),
        format!("These permissions weren\u{2019}t allowed, so nothing was changed: {GMAIL}.")
    );
    assert_eq!(panel.words().unwrap().text, panel.problem().unwrap());
}
