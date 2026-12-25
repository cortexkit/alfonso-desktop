//! A second key for a catalog entry, added under a name of its own: what a
//! start sends with the name, and what the vault's refusal of the name
//! leaves for the Add dialog's list.

use super::*;
use crate::sign_ins::key_name;

/// The vault's recorded samples of a key added under a name.
fn sample() -> Value {
    serde_json::from_str(include_str!(
        "../../../../../../fixtures/login-labelled-key-v1/login-labelled-key.json"
    ))
    .unwrap()
}

/// The vault's recorded refusal of a named `login.start`: `exists` or
/// `invalid_params`.
fn recorded(code: &str) -> Value {
    sample()[code]["reply"]["body"].clone()
}

fn start_named(route: &mut Route, entry: &str, name: &str) -> Option<WriteId> {
    route.action(Press::Direct, |s, i| {
        s.start_add_named(entry, false, "acct", name, false, i)
    })
}

#[test]
fn the_list_offers_the_first_free_name_once_the_vault_holds_a_key() {
    let mut route = Route::new();
    route.providers();
    assert!(
        !route.state.holds_key("apikey:openai"),
        "the list isn't read"
    );
    assert_eq!(route.state.free_name("apikey:openai"), None);
    route.list(vec![row("apikey:deepseek", "ok")]);
    assert!(!route.state.holds_key("apikey:openai"));
    assert_eq!(route.state.free_name("apikey:openai"), None);

    let mut route = Route::new();
    route.providers();
    route.list(
        sample()["connectors.list"]["body"]["result"]["rows"]
            .as_array()
            .unwrap()
            .clone(),
    );
    assert!(route.state.holds_key("apikey:openai"));
    assert_eq!(
        route.state.free_name("apikey:openai").as_deref(),
        Some("key-2")
    );
}

#[test]
fn a_named_key_starts_under_the_entry_id_and_its_name() {
    let mut route = Route::new();
    route.providers();
    route.list(vec![row("apikey:openai", "ok")]);

    // A name the vault doesn't keep a key under, as the one it recorded
    // refusing, starts nothing.
    assert_eq!(start_named(&mut route, "apikey:openai", "two words"), None);
    assert_eq!(start_named(&mut route, "apikey:openai", "a:b"), None);
    assert!(route.writes.is_empty());

    start_named(&mut route, "apikey:openai", " work ").unwrap();
    assert_eq!(
        route.writes.last().unwrap().2,
        json!({"method":"login.start", "params": sample()["labelled"]["login.start"]["params"]})
    );
}

#[test]
fn a_refused_name_closes_the_sign_in_and_is_kept_once_for_the_list() {
    let mut route = Route::new();
    route.providers();
    route.list(vec![row("apikey:openai", "ok")]);

    let id = start_named(&mut route, "apikey:openai", "work").unwrap();
    assert_eq!(
        route.writes.last().unwrap().2["params"],
        sample()["exists"]["params"]
    );
    route.start_reply(id, recorded("exists"));
    assert!(
        route.state.panel().is_none(),
        "the refused start stayed open"
    );
    assert_eq!(
        route.state.take_name_refused(),
        Some(NameRefused {
            entry: "apikey:openai".into(),
            name: Some("work".into()),
            words: "A key named work already exists. Choose another name.".into(),
        })
    );
    assert_eq!(route.state.take_name_refused(), None);

    // A name the vault won't keep a key under.
    let id = start_named(&mut route, "apikey:openai", "x").unwrap();
    route.start_reply(id, recorded("invalid_params"));
    assert!(route.state.panel().is_none());
    assert_eq!(
        route.state.take_name_refused().map(|refused| refused.words),
        Some(key_name::NOT_ALLOWED.into())
    );

    // No name: the key under the entry's own id exists.
    let id = start_named(&mut route, "apikey:openai", "").unwrap();
    route.start_reply(id, recorded("exists"));
    assert_eq!(
        route.state.take_name_refused().map(|refused| refused.words),
        Some(key_name::caption(key_name::Kind::Key, "Ópen AI").into())
    );

    // Invalid parameters with no name sent are about something else, and
    // stay on the sign-in as before.
    let id = start_named(&mut route, "apikey:openai", "").unwrap();
    route.start_reply(id, recorded("invalid_params"));
    assert_eq!(route.state.take_name_refused(), None);
    assert!(route.state.panel().is_some());

    // Each refusal came from one press: nothing was sent again.
    let starts = route
        .writes
        .iter()
        .filter(|(_, kind, _)| *kind == WriteKind::Start)
        .count();
    assert_eq!(starts, 4);
}
