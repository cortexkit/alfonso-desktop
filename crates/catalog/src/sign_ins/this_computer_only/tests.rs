use super::*;
use crate::wire::connectors::Connector;
use crate::wire::secrets::Entry;

#[test]
fn a_row_offers_the_change_that_undoes_how_it_is_kept_only_while_sync_is_on() {
    assert_eq!(offer(false, true), Some(Change::Keep));
    assert_eq!(offer(true, true), Some(Change::Share));
    assert_eq!(offer(false, false), None);
    assert_eq!(offer(true, false), None);
    assert_eq!(Change::Keep.label(), "Keep only on this computer");
    assert_eq!(Change::Share.label(), "Share with your other computers");
}

#[test]
fn only_keeping_a_synced_one_here_asks_first() {
    assert!(asks_first(Change::Keep, true));
    assert!(!asks_first(Change::Keep, false));
    assert!(!asks_first(Change::Share, true));
    assert!(!asks_first(Change::Share, false));
}

#[test]
fn the_question_explains_when_other_computers_remove_their_copies() {
    let asked = question("apikey:sync-listing");
    assert_eq!(
        asked.title,
        "Keep “apikey:sync-listing” only on this computer?"
    );
    assert_eq!(
        asked.lines,
        [
            "Your other computers delete their copies the next time they sync.".to_owned(),
            "It stays on this computer.".to_owned()
        ]
    );
}

#[test]
fn each_refusal_the_vault_sends_for_the_change_has_its_sentence() {
    assert_eq!(
        refusal("approval_declined"),
        Some("Not changed. Verifying it’s you didn’t complete.")
    );
    for code in ["statement_outdated", "not_found"] {
        assert_eq!(
            refusal(code),
            Some("Its copies changed since this list was read. Read again, then try again.")
        );
    }
    assert_eq!(
        refusal("sync_conflict_unresolved"),
        Some("Its copies differ between your computers. Choose which copy to keep first.")
    );
    assert_eq!(refusal("operator_op_not_allowed"), None);
}

/// Rows in the shape of the vault's recorded `connectors.list` and
/// `secret.list` replies for this mark: only a marked row carries it.
#[test]
fn listed_rows_read_the_mark_and_an_unmarked_row_reads_as_shared() {
    let key = |marked: bool| {
        let mut row = serde_json::json!({
            "added_at_ms": 1_700_000_000_000_i64, "category": "ai_models",
            "fusiform_provider_id": "openai", "groups": ["llm-provider", "media-provider"],
            "id": "apikey:openai:desk-local", "incarnation": "000000000000000000000000000000a1",
            "kind": "api_key", "label": "desk-local", "name": "OpenAI", "permissions": [],
            "setup": [{"state": "done", "step": "key", "where": "computer"}],
            "status": {"state": "ok"}
        });
        if marked {
            row["this_computer_only"] = true.into();
        }
        serde_json::from_value::<Connector>(row).unwrap()
    };
    assert!(key(true).this_computer_only);
    assert!(!key(false).this_computer_only);
    let secret = |marked: bool| {
        let mut row = serde_json::json!({
            "flow_grants": [], "grants": [], "host": "x.test",
            "incarnation": "000000000000000000000000000000b0", "kind": "agent_api_key",
            "location": "authorization_bearer", "name": "desk-local", "state": "active"
        });
        if marked {
            row["this_computer_only"] = true.into();
        }
        serde_json::from_value::<Entry>(row).unwrap()
    };
    assert!(secret(true).this_computer_only);
    assert!(!secret(false).this_computer_only);
}
