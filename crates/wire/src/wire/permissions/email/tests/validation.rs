use super::*;

fn scope_of(row: &Value) -> Option<EmailScope> {
    super::super::read(&row["email_scope"], row["module"].as_str().unwrap())
}

#[test]
fn the_service_that_listed_a_permission_owns_its_revoke_and_scope() {
    let mut row = provider_row("plexus");
    let id = row["id"].clone();
    for kind in ["email_send", "action_rule"] {
        row["scope"] = json!(kind);
        let list = |outer: Value| json!({"version":"v1","modules":[{"module":outer,"status":"ok","grants":[row]}]});
        let matched = full(&list(json!("plexus")));
        assert_eq!(matched.grants.len(), 1);
        assert_eq!(
            revoke_params(&matched.grants[0]),
            json!({"module":"plexus","id":id})
        );
        if kind == "email_send" {
            assert!(matches!(
                matched.grants[0].scope_kind,
                Some(ScopeKind::Email(Some(_)))
            ));
        }
        for invalid in [json!("cerebellum"), Value::Null, json!(""), json!(" ")] {
            let (InventoryRead::Full(missing), skipped) = reply(&list(invalid)) else {
                panic!()
            };
            assert!(
                missing.grants.is_empty(),
                "a mismatched {kind} grant offered Revoke"
            );
            assert_eq!(skipped.len(), 1);
        }
    }
}

#[test]
fn email_scope_uses_only_the_named_module_and_leaves_holder_labels_unchanged() {
    for (provider, wrong_module) in [("plexus", "cerebellum"), ("cerebellum", "plexus")] {
        let mut grant = provider_row(provider);
        grant["holder"] = json!({"kind": "project", "project_root": "/work", "label": "Work"});
        let read = |grant: &Value, module| {
            full(&json!({"version": "v1", "modules": [
                {"module": module, "status": "ok", "grants": [grant]}
            ]}))
            .grants
            .remove(0)
        };
        let good = read(&grant, provider);
        assert!(matches!(good.scope_kind, Some(ScopeKind::Email(Some(_)))));
        assert_eq!(good.holder.label(), Some("Work"));

        grant["module"] = json!(wrong_module);
        let wrong = read(&grant, wrong_module);
        assert_eq!(wrong.scope_kind, Some(ScopeKind::Email(None)));
        assert_eq!(wrong.holder, good.holder);
        assert_eq!(
            revoke_params(&wrong),
            json!({"module": wrong_module, "id": good.id})
        );

        grant["scope"] = json!("action_rule");
        assert_eq!(
            read(&grant, wrong_module).scope_kind,
            Some(ScopeKind::ActionRule)
        );
    }
}

#[test]
fn email_objects_reject_forbidden_null_members_and_missing_required_members() {
    for (module, pointer, key) in [
        ("plexus", "/email_scope", "extension"),
        ("cerebellum", "/email_scope", "connection_id"),
        ("plexus", "/email_scope/account", "mail_account_id"),
        ("cerebellum", "/email_scope/account", "credential_id"),
        ("cerebellum", "/email_scope/account", "account_id"),
        ("plexus", "/email_scope/account", "extension"),
        ("cerebellum", "/email_scope/recipients", "value"),
        ("plexus", "/email_scope/recipients", "extension"),
    ] {
        let mut row = provider_row(module);
        let object = row.pointer_mut(pointer).unwrap().as_object_mut().unwrap();
        object.insert(key.into(), Value::Null);
        assert!(scope_of(&row).is_none(), "{module} {pointer} {key}");
    }
    for pointer in [
        "/email_scope",
        "/email_scope/method",
        "/email_scope/computer",
        "/email_scope/connection_id",
        "/email_scope/account/address",
        "/email_scope/account/credential_id",
        "/email_scope/account/account_id",
        "/email_scope/from",
        "/email_scope/recipients/kind",
        "/email_scope/recipients/value",
    ] {
        let mut row = provider_row("plexus");
        *row.pointer_mut(pointer).unwrap() = Value::Null;
        assert!(scope_of(&row).is_none(), "{pointer}");
    }
    let mut row = provider_row("plexus");
    let account = row["email_scope"]["account"].as_object_mut().unwrap();
    account.remove("credential_id");
    account.insert("mail_account_id".into(), Value::Null);
    assert!(
        scope_of(&row).is_none(),
        "the member count alone does not close an object"
    );
}

#[test]
fn email_bounds_count_utf8_bytes_and_exact_distinct_senders() {
    let mut row = provider_row("plexus");
    let long_address = format!("{}@b", "é".repeat(126));
    row["email_scope"]["account"]["address"] = json!(long_address);
    row["email_scope"]["account"]["credential_id"] = json!("é".repeat(128));
    row["email_scope"]["connection_id"] = json!("é".repeat(128));
    row["email_scope"]["account"]["account_id"] = json!(" ");
    row["email_scope"]["recipients"]["value"] = json!("a@b");
    let senders = [long_address, "a@b".into(), "A@b".into()]
        .into_iter()
        .chain((0..61).map(|i| format!("{i}@b")))
        .collect::<Vec<_>>();
    row["email_scope"]["from"] = json!(senders);
    assert!(
        scope_of(&row).is_some(),
        "inclusive bounds and case-sensitive senders"
    );

    for (pointer, invalid) in [
        (
            "/account/credential_id",
            json!(format!("{}x", "é".repeat(128))),
        ),
        ("/account/account_id", json!("")),
        ("/connection_id", json!("é".repeat(129))),
        ("/account/account_id", json!("before\u{85}after")),
        ("/computer", json!("a".repeat(31))),
        ("/computer", json!("a".repeat(33))),
        ("/computer", json!("A".repeat(32))),
        ("/computer", json!("g".repeat(32))),
        (
            "/recipients/value",
            json!(format!("{}a@b", "é".repeat(126))),
        ),
        ("/recipients/value", json!("@b")),
        ("/recipients/value", json!("a@")),
        ("/recipients/value", json!("a@b@c")),
        ("/recipients/value", json!("a\u{a0}@b")),
        ("/recipients/value", json!("a@b\u{7f}")),
    ] {
        let mut invalid_row = row.clone();
        *invalid_row["email_scope"].pointer_mut(pointer).unwrap() = invalid;
        assert!(scope_of(&invalid_row).is_none(), "{pointer}");
    }
    let mut single = provider_row("cerebellum");
    single["email_scope"]["from"] = json!(["personal@example.test"]);
    assert!(
        scope_of(&single).is_none(),
        "the account address must match exactly"
    );
}

#[test]
fn email_domains_have_closed_ascii_label_and_total_length_bounds() {
    let mut row = provider_row("plexus");
    row["email_scope"]["recipients"]["kind"] = json!("domain");
    let max = [
        "a".repeat(63),
        "b".repeat(63),
        "c".repeat(63),
        "d".repeat(61),
    ]
    .join(".");
    for domain in ["1".into(), "a-b.example".into(), max.clone()] {
        row["email_scope"]["recipients"]["value"] = json!(domain);
        assert!(scope_of(&row).is_some(), "valid domain");
    }
    for domain in [
        "".into(),
        ".a".into(),
        "a..b".into(),
        "a.".into(),
        "-a.b".into(),
        "a-.b".into(),
        "a.B".into(),
        "a_1.b".into(),
        "é.b".into(),
        "a".repeat(64),
        format!("{max}d"),
    ] {
        row["email_scope"]["recipients"]["value"] = json!(domain);
        assert!(scope_of(&row).is_none(), "invalid domain");
    }
}

#[test]
fn email_details_compare_exactly_but_debug_does_not_expose_them() {
    let gmail = provider_row("plexus");
    let apple = provider_row("cerebellum");
    for (row, pointer, changed) in [
        (
            &gmail,
            "/computer",
            json!("1123456789abcdef0123456789abcdef"),
        ),
        (&gmail, "/account/address", json!("Alias@example.test")),
        (&gmail, "/account/credential_id", json!("Cred-1")),
        (&gmail, "/account/account_id", json!("Gmail-1")),
        (&gmail, "/connection_id", json!("Connection-1")),
        (&gmail, "/from/0", json!("alias@example.test")),
        (
            &gmail,
            "/recipients/value",
            json!("example.reader@example.test"),
        ),
        (&apple, "/account/mail_account_id", json!("Mail-1")),
    ] {
        let mut another = row.clone();
        *another["email_scope"].pointer_mut(pointer).unwrap() = changed;
        let (Some(before), Some(after)) = (scope_of(row), scope_of(&another)) else {
            panic!("expected two valid scopes at {pointer}");
        };
        assert_ne!(before, after, "{pointer}");
    }
    let inventory = full(&case(NEW)["reply"]);
    let debug = format!("{inventory:#?}");
    for sensitive in [
        "@",
        "example.test",
        "cred-1",
        "gmail-1",
        "mail-1",
        "mail-2",
        "connection-1",
        "connection-2",
    ] {
        assert!(
            !debug.contains(sensitive),
            "private scope details in inventory debug"
        );
    }
}
