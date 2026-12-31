use serde_json::{Value, json};

use crate::wire::permissions::{
    Effect, Grant, Holder, Inventory, InventoryRead, Permissions, Revoke, ScopeKind, list_outcome,
    list_params, list_params_with_features, revoke_outcome, revoke_params,
};

use super::{EmailAccount, EmailRecipients, EmailScope};

mod validation;

const NEW: &str = fixture!("permissions-email-scope-v1/served-list-new-reader.json");
const OLD: &str = fixture!("permissions-email-scope-v1/served-list-old-reader.json");
const MALFORMED: &str = fixture!("permissions-email-scope-v1/served-list-malformed.json");
const REVOKE: &str = fixture!("permissions-email-scope-v1/served-revoke-one-mail-account.json");
const AFTER: &str = fixture!("permissions-email-scope-v1/served-list-after-revoke.json");
const REPLIES: &str = fixture!("permissions-email-scope-v1.2/served-list-replies-reader.json");

#[test]
fn email_replies_keep_the_address_people_write_to() {
    let served = case(REPLIES);
    let mut request = served["request"].clone();
    request["clientFeatures"].as_array_mut().unwrap().extend([
        "last-read-permissions".into(),
        "incomplete-permissions".into(),
        "permissions-catalog-state".into(),
        "permissions-went-back".into(),
    ]);
    assert_eq!(list_params_with_features(None), request);
    let inventory = full(&served["reply"]);
    assert_eq!(inventory.grants.len(), 2);
    for (id, method) in [("mail-replies", "apple_mail"), ("gmail-replies", "gmail")] {
        let Some(ScopeKind::Email(Some(scope))) = &row(&inventory, id).scope_kind else {
            panic!("{id} did not decode as a typed email scope");
        };
        assert_eq!(scope.recipients, EmailRecipients::Replies);
        assert_eq!(scope.from, ["billing@example.test"]);
        assert_eq!(scope.method(), method);
    }
}

#[test]
fn email_replies_without_a_readable_scope_never_become_anyone() {
    for text in [
        fixture!("permissions-email-scope-v1.2/served-list-replies-email-scope-reader.json"),
        fixture!("permissions-email-scope-v1.2/served-list-replies-old-reader.json"),
    ] {
        let legacy = full(&case(text)["reply"]);
        assert_eq!(legacy.grants.len(), 2);
        for grant in legacy.grants {
            assert_eq!(grant.scope_kind, Some(ScopeKind::Email(None)));
        }
    }
    let recording = case(fixture!(
        "permissions-email-scope-v1.2/served-list-replies-malformed.json"
    ));
    let mut raw = recording["reply"].clone();
    for module in raw["modules"].as_array_mut().unwrap() {
        module["grants"] =
            recording["provider_replies"][module["module"].as_str().unwrap()]["grants"].clone();
    }
    let served = full(&recording["reply"]);
    let raw = full(&raw);
    assert_eq!(served.grants.len(), 4);
    assert_eq!(raw.grants, served.grants);
    for grant in raw.grants {
        assert_eq!(
            grant.scope_kind,
            Some(ScopeKind::Email(None)),
            "{}",
            grant.id
        );
    }
}

fn case(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn wire_body(value: &Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"result": value})).unwrap()
}

fn reply(value: &Value) -> (InventoryRead, Vec<String>) {
    list_outcome(Ok(wire_body(value))).unwrap()
}

fn full(value: &Value) -> Inventory {
    let (InventoryRead::Full(inventory), unreadable) = reply(value) else {
        panic!("expected a whole inventory");
    };
    assert!(unreadable.is_empty(), "all rows are readable");
    assert!(
        inventory.missing.is_empty(),
        "all listed providers answered"
    );
    inventory
}

fn row<'a>(inventory: &'a Inventory, id: &str) -> &'a Grant {
    inventory.grants.iter().find(|row| row.id == id).unwrap()
}

fn provider_row(module: &str) -> Value {
    case(NEW)["provider_replies"][module]["grants"][0].clone()
}

fn gmail(connection: &str, recipients: EmailRecipients) -> EmailScope {
    EmailScope {
        computer: "0123456789abcdef0123456789abcdef".into(),
        account: EmailAccount::Gmail {
            connection_id: connection.into(),
            address: "Example.Sender@example.test".into(),
            credential_id: "cred-1".into(),
            account_id: "gmail-1".into(),
        },
        from: vec![
            "Alias@example.test".into(),
            "Example.Sender@example.test".into(),
        ],
        recipients,
    }
}

fn apple(address: &str, id: &str) -> EmailScope {
    EmailScope {
        computer: "0123456789abcdef0123456789abcdef".into(),
        account: EmailAccount::AppleMail {
            address: address.into(),
            mail_account_id: id.into(),
        },
        from: vec![address.into()],
        recipients: EmailRecipients::Anyone,
    }
}

#[test]
fn email_reader_keeps_all_five_pinned_rules_and_legacy_rows() {
    let new = case(NEW);
    let old = case(OLD);
    assert_eq!(list_params(None), old["request"]);
    // The current reader can also handle replies-only rules and last reads.
    let mut asked = new["request"].clone();
    asked["clientFeatures"].as_array_mut().unwrap().extend([
        "email-scope-replies".into(),
        "last-read-permissions".into(),
        "incomplete-permissions".into(),
        "permissions-catalog-state".into(),
        "permissions-went-back".into(),
    ]);
    assert_eq!(list_params_with_features(None), asked);
    assert_eq!(
        list_params(Some("held".into())),
        json!({"since_version": "held"}),
    );
    assert_eq!(
        list_params_with_features(Some("held".into())),
        json!({"since_version": "held", "clientFeatures": ["email-scope", "email-scope-replies", "last-read-permissions", "incomplete-permissions", "permissions-catalog-state", "permissions-went-back"]}),
    );

    let typed = full(&new["reply"]);
    assert_eq!(typed.grants.len(), 5);
    let first = row(&typed, "gmail-exact");
    let second = row(&typed, "gmail-exact-other-connection");
    assert_ne!(first.scope_kind, second.scope_kind);
    assert_ne!(revoke_params(first), revoke_params(second));
    for (id, method, scope) in [
        (
            "apple-mail-personal",
            "apple_mail",
            apple("Personal@example.test", "mail-1"),
        ),
        (
            "apple-mail-work",
            "apple_mail",
            apple("Work@example.test", "mail-2"),
        ),
        (
            "gmail-exact",
            "gmail",
            gmail(
                "connection-1",
                EmailRecipients::Exact("Example.Reader@example.test".into()),
            ),
        ),
        (
            "gmail-exact-other-connection",
            "gmail",
            gmail(
                "connection-2",
                EmailRecipients::Exact("Example.Reader@example.test".into()),
            ),
        ),
        (
            "gmail-domain",
            "gmail",
            gmail(
                "connection-1",
                EmailRecipients::Domain("example.test".into()),
            ),
        ),
    ] {
        let grant = row(&typed, id);
        assert_eq!(
            grant.scope_kind,
            Some(ScopeKind::Email(Some(Box::new(scope)))),
            "{id}"
        );
        let Some(ScopeKind::Email(Some(scope))) = &grant.scope_kind else {
            unreachable!();
        };
        assert_eq!(scope.method(), method);
        assert_eq!(
            grant.holder,
            Holder::Agent {
                id: "agent-alf".into(),
                workers: false
            }
        );
        assert_eq!(grant.effect, Effect::Allow);
        assert_eq!(grant.scope, "Send email from this account");
        assert_eq!(grant.subject, "Send email");
    }

    let legacy = full(&old["reply"]);
    assert_ne!(typed.version, legacy.version);
    assert_eq!(legacy.grants.len(), 5);
    for grant in &legacy.grants {
        let typed = row(&typed, &grant.id);
        assert_eq!(
            *grant,
            Grant {
                scope_kind: Some(ScopeKind::Email(None)),
                ..typed.clone()
            }
        );
        assert_eq!(revoke_params(grant), revoke_params(typed));
    }
}

#[test]
fn revoking_the_personal_mail_row_leaves_work_and_all_gmail_rows() {
    let before = case(NEW);
    let revoke = case(REVOKE);
    let after = case(AFTER);
    let mut held = Permissions::default();

    assert_eq!(held.begin_read(), None);
    assert!(held.apply_read(Ok(reply(&before["reply"]))));
    let personal = row(held.inventory.as_ref().unwrap(), "apple-mail-personal").clone();
    let work = row(held.inventory.as_ref().unwrap(), "apple-mail-work").clone();
    assert_eq!(revoke_params(&personal), revoke["request"]);
    assert_ne!(revoke_params(&work), revoke["request"]);
    assert_eq!(personal.scope, work.scope);

    let outcome = revoke_outcome(Ok(wire_body(&revoke["reply"])));
    assert_eq!(outcome, Revoke::Revoked);
    held.revoked(&personal, outcome, None);
    let before = held.inventory.as_ref().unwrap().clone();
    assert_eq!(held.revoke_of(&personal), Some(&Revoke::Revoked));
    assert_eq!(held.revoke_of(&work), None);

    assert_eq!(held.begin_read().as_deref(), Some(before.version.as_str()));
    assert!(held.apply_read(Ok(reply(&after["reply"]))));
    let after = held.inventory.as_ref().unwrap();
    assert_ne!(after.version, before.version);
    assert_eq!(
        after.grants,
        before
            .grants
            .into_iter()
            .filter(|row| row.id != personal.id)
            .collect::<Vec<_>>()
    );
    assert_eq!(held.revoke_of(&personal), None);
}

#[test]
fn malformed_pinned_email_rules_stay_visible_and_revocable() {
    let malformed = case(MALFORMED);
    let served = full(&malformed["reply"]);
    let mut raw = malformed["reply"].clone();
    for module in raw["modules"].as_array_mut().unwrap() {
        let name = module["module"].as_str().unwrap();
        let provider_rows = &malformed["provider_replies"][name]["grants"];
        assert!(
            provider_rows
                .as_array()
                .unwrap()
                .iter()
                .all(|row| row.get("email_scope").is_some())
        );
        module["grants"] = provider_rows.clone();
    }
    let raw = full(&raw);

    assert_eq!(served.grants.len(), 37);
    assert_eq!(raw.grants.len(), 37);
    for grant in &raw.grants {
        assert_eq!(
            grant.scope_kind,
            Some(ScopeKind::Email(None)),
            "{}",
            grant.id
        );
        assert_eq!(
            revoke_params(grant),
            json!({"module": grant.module, "id": grant.id})
        );
        assert_eq!(grant, row(&served, &grant.id));
    }
}

#[test]
fn unchanged_email_inventory_must_name_the_held_version_and_the_version_sent() {
    let legacy = case(OLD);
    let current = case(NEW);
    let legacy_version = legacy["reply"]["version"].as_str().unwrap();
    let current_version = current["reply"]["version"].as_str().unwrap();
    let unchanged = |version| Ok(reply(&json!({"unchanged": true, "version": version})));
    let mut held = Permissions::default();

    assert_eq!(held.begin_read(), None);
    assert!(held.apply_read(unchanged(current_version)));
    assert!(held.inventory.is_none());
    assert_eq!(held.begin_read(), None);
    assert!(held.apply_read(Ok(reply(&current["reply"]))));
    let typed = held.inventory.clone();

    assert_eq!(held.begin_read().as_deref(), Some(current_version));
    assert!(!held.apply_read(unchanged(current_version)));
    assert!(held.failed.is_none());

    assert_eq!(held.begin_read().as_deref(), Some(current_version));
    assert!(held.apply_read(unchanged(legacy_version)));
    assert!(held.failed.is_some());
    assert_eq!(held.inventory, typed);

    assert_eq!(held.begin_read(), None);
    assert!(!held.apply_read(unchanged(current_version)));
    assert!(held.failed.is_some());
    assert_eq!(held.inventory, typed);
    assert_eq!(held.begin_read(), None);
    assert!(held.apply_read(Ok(reply(&current["reply"]))));
    assert!(held.failed.is_none());
    assert_eq!(held.inventory, typed);
}
