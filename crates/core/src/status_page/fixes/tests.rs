use std::time::Instant;

use serde_json::{Value, json};

use super::*;
use crate::gate::{Gate, Press};
use crate::sign_ins::state::{Close, Effect, Input, ReadKind};

const VAULT: &str = "claustrum";

/// A login in the vault's list, in the shape `connectors.list` gives it.
fn login(id: &str, category: &str, state: &str) -> Value {
    json!({
        "id": id, "incarnation": "sample", "kind": "account", "name": id,
        "category": category, "status": {"state": state}, "setup": [],
        "permissions": [], "identity": "person@example.com",
        "fusiform_provider_id": "anthropic",
    })
}

fn rows(logins: Vec<Value>) -> Vec<Connector> {
    serde_json::from_value(Value::Array(logins)).expect("the logins")
}

fn held(rows: &[Connector]) -> Held<'_> {
    Held {
        vault_rows: Some(rows),
    }
}

#[test]
fn one_login_needing_a_sign_in_is_signed_in_again_from_the_card() {
    let list = rows(vec![
        login("oauth:openai:work", "ai_models", "ok"),
        login("oauth:anthropic:ada-home", "ai_models", "needs_sign_in"),
    ]);
    let fix = fix(VAULT, &held(&list)).expect("the vault's fix");
    assert_eq!(
        fix,
        Fix::SignInAgain {
            row: "oauth:anthropic:ada-home".into()
        }
    );
    assert_eq!(fix.words(), "Sign in again");
}

#[test]
fn a_login_listed_under_two_uses_is_still_one_login_to_sign_in_again() {
    // Synthetic: the vault groups the login for models and for search, so
    // the place lists it under both sections.
    let mut shared = login("oauth:anthropic:ada-home", "ai_models", "needs_sign_in");
    shared["groups"] = json!(["llm-provider", "web-search"]);
    let list = rows(vec![login("oauth:openai:work", "ai_models", "ok"), shared]);
    assert_eq!(
        fix(VAULT, &held(&list)),
        Some(Fix::SignInAgain {
            row: "oauth:anthropic:ada-home".into()
        })
    );
}

#[test]
fn several_logins_needing_a_sign_in_open_the_place_on_the_first_it_lists() {
    // The vault lists the search login first, but the place shows AI
    // models above search: the first the person sees is picked.
    let list = rows(vec![
        login("oauth:search:one", "search", "needs_sign_in"),
        login("oauth:openai:work", "ai_models", "ok"),
        login("oauth:anthropic:ada-home", "ai_models", "needs_sign_in"),
    ]);
    let fix = fix(VAULT, &held(&list)).expect("the vault's fix");
    assert_eq!(
        fix,
        Fix::OpenSignIns {
            row: "oauth:anthropic:ada-home".into()
        }
    );
    assert_eq!(fix.words(), "Open Sign-ins & keys");
    assert_eq!(
        OPEN_SIGN_INS,
        format!("Open {}", crate::views::SIGN_INS_PLACE),
        "the button names the place"
    );
}

#[test]
fn without_the_vaults_list_the_card_keeps_its_command() {
    assert_eq!(fix(VAULT, &Held::default()), None);
    assert_eq!(fix(VAULT, &Held::new(&Vault::default())), None);
}

#[test]
fn a_list_with_no_login_needing_a_sign_in_keeps_the_command() {
    let mut elsewhere = login("oauth:anthropic:laptop", "ai_models", "needs_sign_in");
    elsewhere["home_computer"] = "laptop".into();
    let list = rows(vec![
        login("oauth:openai:work", "ai_models", "ok"),
        login("apikey:openai", "ai_models", "key_refused"),
        login("oauth:google:home", "ai_models", "signed_out"),
        // Kept on another computer: its row offers no Sign in again here.
        elsewhere,
    ]);
    assert_eq!(fix(VAULT, &held(&list)), None);
    assert_eq!(fix(VAULT, &held(&[])), None);
}

#[test]
fn only_a_module_with_a_row_in_the_table_has_a_fix() {
    let list = rows(vec![login(
        "oauth:anthropic:ada-home",
        "ai_models",
        "needs_sign_in",
    )]);
    assert_eq!(fix("aft", &held(&list)), None);
    assert!(reads_vault(VAULT));
    assert!(!reads_vault("aft"));
}

/// The vault's state with `logins` read on a connection that is open now.
fn opened_vault(logins: Vec<Value>) -> Vault {
    let mut vault = Vault::default();
    assert!(vault.open().is_empty(), "no reads before a connection");
    let body = serde_json::to_vec(&json!({"result": {"rows": logins}})).unwrap();
    for effect in vault.reconnect() {
        if let Effect::Read(read) = effect
            && read.kind == ReadKind::List
        {
            vault.read_reply(&read, Ok(&body));
        }
    }
    vault
}

#[test]
fn a_list_kept_from_an_earlier_visit_is_not_trusted() {
    let mut vault = opened_vault(vec![login(
        "oauth:anthropic:ada-home",
        "ai_models",
        "needs_sign_in",
    )]);
    assert_eq!(
        fix(VAULT, &Held::new(&vault)),
        Some(Fix::SignInAgain {
            row: "oauth:anthropic:ada-home".into()
        }),
        "a list read on the open connection"
    );

    let now = Instant::now();
    let mut gate = Gate::settled(now);
    vault.close(
        Close::Place,
        Input {
            gate: &mut gate,
            press: Press::Refused,
            now,
        },
    );
    assert!(vault.rows().is_some(), "the vault keeps the list it read");
    assert_eq!(
        fix(VAULT, &Held::new(&vault)),
        None,
        "a list kept after the vault closed"
    );

    // Opening again reads the list again: until that answers, the kept
    // list is still not trusted.
    let reads = vault.open();
    assert!(
        reads
            .iter()
            .any(|effect| matches!(effect, Effect::Read(read) if read.kind == ReadKind::List)),
        "opening reads the list again"
    );
    assert_eq!(
        fix(VAULT, &Held::new(&vault)),
        None,
        "a list whose new read hasn't answered"
    );
}
