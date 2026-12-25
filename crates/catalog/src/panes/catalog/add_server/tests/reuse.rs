//! Using a key an earlier press kept, after its add was refused.

use serde_json::json;

use super::super::dialog::{Method, SavedKey};
use super::super::import::{Chosen, Import};
use super::super::receipt::Stop;
use super::super::{Way, dialog::Notice};
use super::world::*;

/// A key press whose add `refused` answered: one create, one add, and the
/// read of the vault's list that follows a refusal allowing reuse.
fn refused_once(refused: fn() -> Result<Vec<u8>, subc_client_rs::CallError>) -> World {
    let mut world = World::new();
    world.key_review();
    let attempt = world.press().unwrap();
    world.create_answers(attempt, created(DOCS_KEY, INCARNATION));
    world.add_answers(attempt, refused());
    world
}

fn kept_key() -> Result<Vec<u8>, subc_client_rs::CallError> {
    listed(vec![key_row(DOCS_KEY, INCARNATION, "ok")])
}

/// After declined, an Alfonso not in the fleet, or no check: one read of
/// the vault's list follows, and only its answer showing the same key lets
/// one more press send the add alone, naming that key. Each later press
/// needs a read sent after its own refusal.
#[test]
fn a_refused_add_may_use_its_key_again_once_per_confirming_read() {
    type Reply = fn() -> Result<Vec<u8>, subc_client_rs::CallError>;
    let refusals: [(&str, Reply); 3] = [
        ("declined", declined),
        ("unknown Fonso", || recorded_refusal("unknown_pick")),
        ("no check", || recorded_refusal("unavailable")),
    ];
    for (case, refused) in refusals {
        let mut world = refused_once(refused);
        assert_eq!(world.calls.lists, 1, "{case}");
        assert_eq!(world.dialog.saved_key(), Some(SavedKey::Checking), "{case}");
        if case == "unknown Fonso" {
            // The picks are reviewed again before the key matters.
            assert_eq!(world.approval().unwrap_err(), "ReviewPicks", "{case}");
            world.list_answers(kept_key());
            assert_eq!(world.approval().unwrap_err(), "ReviewPicks", "{case}");
            world.dialog.picks_reviewed();
        } else {
            assert_eq!(world.approval().unwrap_err(), "CheckingKey", "{case}");
            world.list_answers(kept_key());
        }
        assert_eq!(world.dialog.saved_key(), Some(SavedKey::Ready), "{case}");
        let approval = world.approval().unwrap();
        assert!(
            matches!(&approval.plan.way, Way::SavedKey { receipt, .. }
                if receipt.credential_id() == DOCS_KEY && receipt.incarnation() == INCARNATION),
            "{case}"
        );
        let attempt = world.press().unwrap();
        assert_eq!(world.calls.creates, 1, "{case}: no second create");
        assert_eq!(world.calls.adds, 2, "{case}");
        let sent = world.last_sent();
        assert_eq!(sent["params"]["credential_id"], DOCS_KEY, "{case}");
        assert_eq!(sent["params"]["header_name"], "X-API-Key", "{case}");
        assert!(
            !String::from_utf8_lossy(world.sent.last().unwrap()).contains(SENTINEL),
            "{case}"
        );
        // Refused again: the confirmation was used, and a new read is out.
        world.add_answers(attempt, refused());
        assert_eq!(world.calls.lists, 2, "{case}");
        if case == "unknown Fonso" {
            assert_eq!(world.approval().unwrap_err(), "ReviewPicks", "{case}");
            world.dialog.picks_reviewed();
        }
        assert_eq!(world.approval().unwrap_err(), "CheckingKey", "{case}");
        // The first read's answer, coming again, enables nothing.
        let first = world.inventories[0];
        world
            .dialog
            .inventory_answered(first, kept_key().as_ref().map(Vec::as_slice));
        assert_eq!(world.dialog.saved_key(), Some(SavedKey::Checking), "{case}");
        world.list_answers(kept_key());
        assert_eq!(world.dialog.saved_key(), Some(SavedKey::Ready), "{case}");
        assert_eq!(world.calls.writes(), 3, "{case}");
    }
}

/// The list without the key, with it changed or not in order, or a list
/// that can't be read: the key isn't used again, and only a new key can go.
#[test]
fn the_saved_key_ends_when_the_list_doesnt_show_it_as_kept() {
    type Reply = fn() -> Result<Vec<u8>, subc_client_rs::CallError>;
    let lists: [(&str, Reply); 7] = [
        ("missing", || listed(Vec::new())),
        ("another incarnation", || {
            listed(vec![key_row(DOCS_KEY, OTHER_INCARNATION, "ok")])
        }),
        ("refused by the service", || {
            listed(vec![key_row(DOCS_KEY, INCARNATION, "key_refused")])
        }),
        ("listed twice", || {
            listed(vec![
                key_row(DOCS_KEY, INCARNATION, "ok"),
                key_row(DOCS_KEY, INCARNATION, "ok"),
            ])
        }),
        ("an unreadable row", || {
            listed(vec![
                json!({"id": DOCS_KEY, "incarnation": INCARNATION}),
                key_row("apikey:other", INCARNATION, "ok"),
            ])
        }),
        ("no row readable", || listed(vec![json!({"id": DOCS_KEY})])),
        ("not a list", || body(json!({"result": {"rows": "none"}}))),
    ];
    for (case, list) in lists {
        let mut world = refused_once(declined);
        world.list_answers(list());
        assert_eq!(world.dialog.saved_key(), None, "{case}");
        assert_eq!(world.approval().unwrap_err(), "Key", "{case}");
        assert_eq!(world.calls.writes(), 2, "{case}");
    }
}

/// A list read that fails offers Check again, which reads once more.
#[test]
fn a_failed_list_read_is_checked_again_by_the_person_only() {
    let mut world = refused_once(declined);
    world.list_answers(lost());
    assert_eq!(world.dialog.saved_key(), Some(SavedKey::Unchecked));
    assert_eq!(world.approval().unwrap_err(), "KeyUnchecked");
    let read = world.dialog.check_saved_key().unwrap();
    world.list_read(read);
    assert!(world.dialog.check_saved_key().is_none(), "one at a time");
    assert_eq!(world.calls.lists, 2);
    world.list_answers(kept_key());
    assert_eq!(world.dialog.saved_key(), Some(SavedKey::Ready));
    // A refusal from the vault is a failed read too.
    let mut world = refused_once(declined);
    world.list_answers(body(json!({"result": {"error": {"code": "store_error"}}})));
    assert_eq!(world.dialog.saved_key(), Some(SavedKey::Unchecked));
}

/// The key is used again only for the same address, way, header and
/// imported row, on the same link. The name and the picks may change.
#[test]
fn the_saved_key_ends_with_any_change_to_what_it_was_kept_for() {
    let changes: Vec<(&str, Change)> = vec![
        (
            "the address",
            Box::new(|world| {
                world.dialog.back();
                world.dialog.edit_url("https://docs.example.test/mcp");
            }),
        ),
        (
            "the way",
            Box::new(|world| {
                world.dialog.back();
                world.dialog.choose_method(Method::Anonymous);
            }),
        ),
        (
            "the header",
            Box::new(|world| {
                world.dialog.back();
                world.dialog.edit_header("X-Api-Key");
            }),
        ),
        ("a new key", Box::new(|world| world.type_key("another"))),
        ("the link", Box::new(|world| world.dialog.link_changed())),
        (
            "another imported row",
            Box::new(|world| {
                world.dialog.back();
                let file = format!(
                    r#"{{"mcpServers": {{"Team docs": {{"url": "{DOCS}", "headers": {{"X-API-Key": "k"}}}}}}}}"#
                );
                let read = Import::default().paste(zeroize::Zeroizing::new(file));
                let Some(Chosen::Server(server)) = read else {
                    panic!("one server fills the form");
                };
                assert!(world.dialog.fill(server).is_some());
            }),
        ),
    ];
    for (case, change) in changes {
        let mut world = refused_once(declined);
        world.list_answers(kept_key());
        change(&mut world);
        assert_eq!(world.dialog.saved_key(), None, "{case}");
    }
    let mut world = refused_once(declined);
    world.list_answers(kept_key());
    world.dialog.edit_name("Docs");
    let candidates = world.candidates.clone();
    world.dialog.toggle_pick("ada", &candidates);
    assert_eq!(world.dialog.saved_key(), Some(SavedKey::Ready));
    assert!(matches!(
        world.approval().unwrap().plan.way,
        Way::SavedKey { .. }
    ));
}

/// A refusal that doesn't allow reuse, after the saved key was used, ends
/// it; so does an add whose outcome is unknown.
#[test]
fn only_declined_unknown_alfonso_or_no_check_keep_the_saved_key() {
    type Reply = fn() -> Result<Vec<u8>, subc_client_rs::CallError>;
    let ends: [(&str, Reply); 3] = [
        ("unknown credential", || {
            recorded_refusal("unknown_credential")
        }),
        ("already added", || recorded_refusal("duplicate_url")),
        ("lost", lost),
    ];
    for (case, reply) in ends {
        let mut world = refused_once(declined);
        world.list_answers(kept_key());
        let attempt = world.press().unwrap();
        world.add_answers(attempt, reply());
        assert_eq!(world.dialog.saved_key(), None, "{case}");
        assert_eq!(world.calls.lists, 1, "{case}");
        assert_eq!(world.calls.creates, 1, "{case}");
        assert_eq!(world.calls.adds, 2, "{case}");
    }
}

/// When the vault no longer lists the key, a fresh key starts a new press:
/// its create may keep it as a new incarnation, which the add then names,
/// or meet the key kept before, which stops it.
#[test]
fn after_the_saved_key_ends_a_fresh_key_creates_again() {
    let mut world = refused_once(declined);
    world.list_answers(listed(Vec::new()));
    world.type_key("fresh-key");
    let attempt = world.press().unwrap();
    assert_eq!(world.calls.creates, 2);
    world.create_answers(attempt, created(DOCS_KEY, OTHER_INCARNATION));
    assert_eq!(world.calls.adds, 2);
    assert_eq!(world.last_sent()["params"]["credential_id"], DOCS_KEY);
    world.add_answers(attempt, added("plugin-added__teamdocs2", "pending"));
    assert_eq!(world.dialog.notice(), None);

    let mut world = refused_once(declined);
    world.list_answers(listed(Vec::new()));
    world.type_key("fresh-key");
    let attempt = world.press().unwrap();
    world.create_answers(attempt, exists());
    assert_eq!(world.calls.adds, 1);
    assert_eq!(world.dialog.notice(), Some(&Notice::Stopped(Stop::Exists)));
}
