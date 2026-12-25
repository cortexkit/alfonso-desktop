use super::*;

const OPENAI: &str = "apikey:openai";

#[test]
fn no_key_for_the_entry_offers_no_name() {
    assert_eq!(free_name(Kind::Key, OPENAI, []), None);
    assert_eq!(
        free_name(Kind::Key, OPENAI, ["apikey:deepseek", "chatgpt:openai"]),
        None
    );
}

#[test]
fn a_key_under_the_entrys_own_id_offers_key_2() {
    assert_eq!(
        free_name(Kind::Key, OPENAI, [OPENAI]).as_deref(),
        Some("key-2")
    );
}

#[test]
fn a_named_key_alone_counts_as_a_key_for_the_entry() {
    assert_eq!(
        free_name(Kind::Key, OPENAI, ["apikey:openai:personal"]).as_deref(),
        Some("key-2")
    );
}

#[test]
fn names_already_taken_are_passed_over() {
    assert_eq!(
        free_name(Kind::Key, OPENAI, [OPENAI, "apikey:openai:key-2"]).as_deref(),
        Some("key-3")
    );
    assert_eq!(
        free_name(
            Kind::Key,
            OPENAI,
            [OPENAI, "apikey:openai:key-3", "apikey:openai:key-2"]
        )
        .as_deref(),
        Some("key-4")
    );
    // A gap is filled first.
    assert_eq!(
        free_name(Kind::Key, OPENAI, [OPENAI, "apikey:openai:key-3"]).as_deref(),
        Some("key-2")
    );
}

#[test]
fn keys_of_other_entries_are_not_counted() {
    let ids = [
        "apikey:openai-codex",
        "apikey:openai-codex:key-2",
        "apikey:openaix:key-2",
        "apikey:deepseek",
        "chatgpt:openai",
    ];
    assert_eq!(free_name(Kind::Key, OPENAI, ids), None);
    let mut with_own = ids.to_vec();
    with_own.push(OPENAI);
    // Another entry's key-2 doesn't take this entry's key-2.
    assert_eq!(
        free_name(Kind::Key, OPENAI, with_own).as_deref(),
        Some("key-2")
    );
}

#[test]
fn the_start_id_is_the_entry_id_and_the_name_after_a_colon() {
    assert_eq!(start_id(OPENAI, None), OPENAI);
    assert_eq!(start_id(OPENAI, Some("key-2")), "apikey:openai:key-2");
}

#[test]
fn a_name_follows_the_vaults_rule_for_a_keys_name() {
    assert_eq!(name(""), Ok(None));
    assert_eq!(name("   "), Ok(None));
    assert_eq!(name(" Work.Key_2-b "), Ok(Some("Work.Key_2-b")));
    assert_eq!(name(&"a".repeat(200)), Ok(Some(&*"a".repeat(200))));
    assert_eq!(name("é"), Ok(Some("é")));
    for bad in ["a:b", "a|b", "a b", "a\tb", "a\u{7}b"] {
        assert!(name(bad).is_err(), "{bad:?} was allowed");
    }
}

#[test]
fn the_lines_name_the_service_and_the_name() {
    assert_eq!(
        caption(Kind::Key, "OpenAI"),
        "Another OpenAI key is already saved. Give this one a name."
    );
    assert_eq!(
        taken(Kind::Key, Some("key-2"), "OpenAI"),
        "A key named key-2 already exists. Choose another name."
    );
    assert_eq!(
        taken(Kind::Key, None, "OpenAI"),
        caption(Kind::Key, "OpenAI")
    );
}

const ANTIGRAVITY: &str = "antigravity:google";

#[test]
fn each_mode_adds_a_key_or_an_account() {
    assert_eq!(Kind::of(ProviderMode::Key), Some(Kind::Key));
    assert_eq!(Kind::of(ProviderMode::Browser), Some(Kind::Account));
    assert_eq!(Kind::of(ProviderMode::Device), Some(Kind::Account));
    assert_eq!(Kind::of(ProviderMode::Unknown), None);
}

#[test]
fn a_second_account_starts_with_account_2_and_passes_over_taken_names() {
    assert_eq!(free_name(Kind::Account, ANTIGRAVITY, []), None);
    // Gemini's sign-in is another entry of Google's, not this one.
    assert_eq!(
        free_name(Kind::Account, ANTIGRAVITY, ["oauth:google"]),
        None
    );
    assert_eq!(
        free_name(Kind::Account, ANTIGRAVITY, [ANTIGRAVITY]).as_deref(),
        Some("account-2")
    );
    assert_eq!(
        free_name(
            Kind::Account,
            ANTIGRAVITY,
            [ANTIGRAVITY, "antigravity:google:account-2"]
        )
        .as_deref(),
        Some("account-3")
    );
    // A key's free name doesn't take an account's, nor the other way.
    assert_eq!(
        free_name(
            Kind::Account,
            ANTIGRAVITY,
            [ANTIGRAVITY, "antigravity:google:key-2"]
        )
        .as_deref(),
        Some("account-2")
    );
}

#[test]
fn an_accounts_start_id_is_the_entry_id_and_the_name_after_a_colon() {
    assert_eq!(start_id(ANTIGRAVITY, None), ANTIGRAVITY);
    assert_eq!(
        start_id(ANTIGRAVITY, Some("account-2")),
        "antigravity:google:account-2"
    );
    assert_eq!(
        start_id("oauth:anthropic", Some("work")),
        "oauth:anthropic:work"
    );
    assert_eq!(
        start_id("chatgpt:openai", Some("work")),
        "chatgpt:openai:work"
    );
}

#[test]
fn an_accounts_lines_say_account_where_a_keys_say_key() {
    assert_eq!(
        caption(Kind::Account, "Antigravity"),
        "Another Antigravity account is already signed in. Give this one a name."
    );
    assert_eq!(
        taken(Kind::Account, Some("account-2"), "Antigravity"),
        "An account with this name is already signed in."
    );
    assert_eq!(
        taken(Kind::Account, None, "Antigravity"),
        caption(Kind::Account, "Antigravity")
    );
}
