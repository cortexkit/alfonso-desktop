//! A second account for a browser or code sign-in, added under a name of
//! its own: when the Add dialog's list asks for a name, what a start sends
//! with it, and what the vault's refusal of the name leaves for the list.
//! The vault's side is its recorded Google sign-ins
//! (`fixtures/login-google-v1`), with the second account's row and
//! the refusals of a named start made the way the vault words them.

use super::*;
use crate::sign_ins::key_name::{self, Kind};
use crate::wire::login::Provider;

const ANTIGRAVITY: &str = "antigravity:google";

/// The vault's recorded Google sign-ins.
fn sample() -> Value {
    serde_json::from_str(include_str!(
        "../../../../../../fixtures/login-google-v1/desktop.json"
    ))
    .unwrap()
}

/// A route whose catalog is the test catalog with the vault's recorded
/// Google rows added, and whose list is `rows`.
fn route(rows: Vec<Value>) -> Route {
    let mut route = Route::new();
    let mut providers = json!([
        {"id":"apikey:openai", "provider":"openai", "display_name":"Ópen AI", "mode":"key", "account_id":"none", "device_option":false},
        {"id":"chatgpt:openai", "provider":"openai", "display_name":"ChatGPT", "mode":"browser", "account_id":"required", "device_option":true},
        {"id":"code", "provider":"some-provider", "display_name":"Code", "mode":"device", "account_id":"none", "device_option":false},
    ]);
    providers
        .as_array_mut()
        .unwrap()
        .extend(sample()["login_providers_rows"].as_array().unwrap().clone());
    route.reply(
        &route.read(ReadKind::Providers),
        json!({"providers": providers}),
    );
    route.list(rows);
    route
}

fn entry<'a>(route: &'a Route, id: &str) -> &'a Provider {
    route
        .state
        .providers()
        .unwrap()
        .iter()
        .find(|entry| entry.id == id)
        .unwrap()
}

fn start_named(route: &mut Route, entry: &str, device: bool, name: &str) -> Option<WriteId> {
    route.action(Press::Direct, |s, i| {
        s.start_add_named(entry, device, "acct", name, false, i)
    })
}

#[test]
fn a_sign_in_takes_a_name_only_once_the_vault_holds_an_account_for_it() {
    let route = route(vec![
        row("apikey:deepseek", "ok"),
        row("oauth:google", "ok"),
    ]);
    for id in [ANTIGRAVITY, "chatgpt:openai", "code"] {
        assert!(!route.state.takes_name(entry(&route, id)), "{id}");
        assert_eq!(route.state.free_name(id), None, "{id}");
    }
    // A single key always shows its Name field, empty while no key is held.
    assert!(route.state.takes_name(entry(&route, "apikey:openai")));

    let route = self::route(vec![
        row(ANTIGRAVITY, "ok"),
        row("chatgpt:openai:work", "ok"),
        row("code", "ok"),
    ]);
    for (id, free) in [
        (ANTIGRAVITY, "account-2"),
        ("chatgpt:openai", "account-2"),
        ("code", "account-2"),
    ] {
        assert!(route.state.takes_name(entry(&route, id)), "{id}");
        assert_eq!(route.state.free_name(id).as_deref(), Some(free), "{id}");
    }
    // Antigravity's account isn't Gemini's: Google's other entry is apart.
    assert!(!route.state.takes_name(entry(&route, "oauth:google")));

    let route = self::route(vec![
        row(ANTIGRAVITY, "ok"),
        row("antigravity:google:account-2", "ok"),
    ]);
    assert_eq!(
        route.state.free_name(ANTIGRAVITY).as_deref(),
        Some("account-3")
    );
}

#[test]
fn a_named_account_starts_under_the_entry_id_and_its_name() {
    let mut route = route(vec![row(ANTIGRAVITY, "ok")]);
    // The same rule as a key's name, for a browser and a code sign-in alike.
    for bad in ["two words", "a:b", "a|b", "a\tb", "a\u{7}b"] {
        assert_eq!(start_named(&mut route, ANTIGRAVITY, false, bad), None);
        assert_eq!(start_named(&mut route, "code", false, bad), None);
        assert_eq!(start_named(&mut route, "chatgpt:openai", true, bad), None);
    }
    assert!(route.writes.is_empty());

    start_named(&mut route, ANTIGRAVITY, false, " account-2 ").unwrap();
    assert_eq!(
        route.writes.last().unwrap().2,
        json!({"method":"login.start", "params": {
            "provider":"antigravity", "id":"antigravity:google:account-2", "replace":false,
        }})
    );

    let mut route = self::route(vec![row("chatgpt:openai", "ok")]);
    start_named(&mut route, "chatgpt:openai", true, "work").unwrap();
    assert_eq!(
        route.writes.last().unwrap().2["params"],
        json!({"provider":"openai", "id":"chatgpt:openai:work", "replace":false,
            "device":true, "account_id":"acct"})
    );

    let mut route = self::route(vec![row("code", "ok")]);
    start_named(&mut route, "code", false, "work").unwrap();
    assert_eq!(
        route.writes.last().unwrap().2["params"],
        json!({"provider":"some-provider", "id":"code:work", "replace":false})
    );
}

#[test]
fn with_no_account_held_a_sign_in_starts_under_its_own_id_as_before() {
    let mut route = route(Vec::new());
    let id = start_named(&mut route, ANTIGRAVITY, false, "").unwrap();
    assert_eq!(
        route.writes.last().unwrap().2["params"],
        json!({"provider":"antigravity", "id":ANTIGRAVITY, "replace":false})
    );
    // The vault's `exists` for an id the list doesn't show stays on the
    // sign-in, as before: there is no Name field to show it by.
    route.start_reply(id, sample()["antigravity"]["start_exists"]["body"].clone());
    assert_eq!(route.state.take_name_refused(), None);
    assert!(route.state.panel().is_some());
}

#[test]
fn a_refused_account_name_closes_the_sign_in_and_is_kept_once_for_the_list() {
    let mut route = route(vec![row(ANTIGRAVITY, "ok")]);
    // The vault's `exists`, as it recorded it for Antigravity's id.
    let exists = sample()["antigravity"]["start_exists"]["body"].clone();

    let id = start_named(&mut route, ANTIGRAVITY, false, "account-2").unwrap();
    route.start_reply(id, exists.clone());
    assert!(
        route.state.panel().is_none(),
        "the refused start stayed open"
    );
    assert_eq!(
        route.state.take_name_refused(),
        Some(NameRefused {
            entry: ANTIGRAVITY.into(),
            name: Some("account-2".into()),
            words: "An account with this name is already signed in.".into(),
        })
    );
    assert_eq!(route.state.take_name_refused(), None);

    let id = start_named(&mut route, ANTIGRAVITY, false, "x").unwrap();
    route.start_reply(id, refusal("invalid_params"));
    assert!(route.state.panel().is_none());
    assert_eq!(
        route.state.take_name_refused().map(|refused| refused.words),
        Some(key_name::NOT_ALLOWED.into())
    );

    // The name cleared while the vault holds the first account: the
    // account under the entry's own id exists.
    let id = start_named(&mut route, ANTIGRAVITY, false, "").unwrap();
    route.start_reply(id, exists);
    assert_eq!(
        route.state.take_name_refused().map(|refused| refused.words),
        Some(key_name::caption(Kind::Account, "Antigravity").into())
    );

    let starts = route
        .writes
        .iter()
        .filter(|(_, kind, _)| *kind == WriteKind::Start)
        .count();
    assert_eq!(starts, 3, "something was sent again");
}

/// The vault's rule for the name a second account is kept under: one name
/// after the entry's id, with no `:`, `|`, whitespace or control character.
/// Every name it refuses is refused here before anything is sent, the name
/// it recorded refusing among them. The name it recorded keeping starts
/// the recorded `login.start`, and its recorded refusals read as the list
/// says them.
#[test]
fn every_name_the_vaults_rule_refuses_is_refused_before_sending() {
    let recorded = &sample()["antigravity_second_account"];
    let name_in = |case: &str| {
        recorded[case]["params"]["id"]
            .as_str()
            .unwrap()
            .strip_prefix("antigravity:google:")
            .unwrap()
            .to_owned()
    };
    let mut route = route(vec![row(ANTIGRAVITY, "ok")]);
    let mut refused = vec![name_in("start_invalid_label")];
    for ch in [
        ':', '|', ' ', '\t', '\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{a0}', '\u{2003}',
        '\u{2028}', '\u{3000}', '\0', '\u{1b}', '\u{7f}', '\u{9f}',
    ] {
        refused.push(format!("a{ch}b"));
    }
    for name in &refused {
        assert!(key_name::name(name).is_err(), "{name:?}");
        assert_eq!(
            start_named(&mut route, ANTIGRAVITY, false, name),
            None,
            "{name:?}"
        );
    }
    assert!(route.writes.is_empty());

    let kept = name_in("labelled_sign_in");
    assert_eq!(key_name::name(&kept), Ok(Some(kept.as_str())));
    let id = start_named(&mut route, ANTIGRAVITY, false, &kept).unwrap();
    assert_eq!(
        route.writes.last().unwrap().2,
        json!({"method":"login.start", "params": recorded["labelled_sign_in"]["params"]})
    );
    route.start_reply(id, recorded["start_exists"]["reply"]["body"].clone());
    assert_eq!(
        route.state.take_name_refused().map(|refused| refused.words),
        Some("An account with this name is already signed in.".into())
    );

    // Should the vault's rule ever be stricter than this app's, its
    // recorded refusal of a name is said under the Name field.
    let id = start_named(&mut route, ANTIGRAVITY, false, "account-2").unwrap();
    route.start_reply(id, recorded["start_invalid_label"]["reply"]["body"].clone());
    assert_eq!(
        route.state.take_name_refused().map(|refused| refused.words),
        Some(key_name::NOT_ALLOWED.into())
    );
}
