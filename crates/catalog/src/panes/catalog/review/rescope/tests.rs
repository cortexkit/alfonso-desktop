//! Which saved accounts a connected Google Workspace or Slack row offers,
//! when a pick still holds, and the lines a sign-in that adds permissions
//! ends with.

use serde_json::{Value, json};

use super::*;
use crate::sign_ins::state::{Effect, ReadKind};

/// The Sign-ins & keys state once its list answered with `rows`; the
/// vault's catalog stays unread.
pub fn vault(rows: Vec<Value>) -> Vault {
    listed_with(rows, None)
}

/// The Sign-ins & keys state once its list answered with `rows` and, when
/// given, the vault's catalog with `entries`.
fn listed_with(rows: Vec<Value>, entries: Option<Value>) -> Vault {
    let mut vault = Vault::default();
    // Opening the place, as the Sign-ins & keys route does, before the
    // connection's first reads.
    let _ = vault.open();
    let reads: Vec<_> = vault
        .reconnect()
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::Read(read) => Some(read),
            _ => None,
        })
        .collect();
    for read in reads {
        let body = match (&read.kind, &entries) {
            (ReadKind::List, _) => json!({"result": {"rows": rows}}),
            (ReadKind::Providers, Some(entries)) => json!({"result": {"providers": entries}}),
            _ => continue,
        };
        vault.read_reply(&read, Ok(&serde_json::to_vec(&body).unwrap()));
    }
    assert!(vault.rows().is_some(), "the list is read");
    vault
}

/// A row of the Sign-ins & keys list for a sign-in of `provider`.
pub fn saved(id: &str, provider: &str, identity: Option<&str>, label: Option<&str>) -> Value {
    json!({"id": id, "incarnation": "one", "kind": "account", "name": "Google Workspace",
           "provider": provider, "identity": identity, "label": label,
           "status": {"state": "ok"}, "setup": [], "permissions": []})
}

fn account(id: &str, title: &str, subtitle: Option<&str>) -> Account {
    Account {
        id: id.into(),
        title: title.into(),
        subtitle: subtitle.map(str::to_owned),
    }
}

/// The service's saved accounts in the list's order, each under whom it is
/// signed in as with its label under that, else its label, else its name;
/// another service's are left out, and a list not read yet offers none.
#[test]
fn the_accounts_are_the_services_saved_sign_ins_in_the_lists_order() {
    let listed = vault(vec![
        saved(
            "oauth:google-workspace:work",
            "google-workspace",
            Some("ada@work.example"),
            Some("work"),
        ),
        saved("oauth:notion", "notion", Some("ada@example.com"), None),
        saved(
            "oauth:google-workspace",
            "google-workspace",
            Some("ada@example.com"),
            Some("  "),
        ),
        saved(
            "oauth:google-workspace:home",
            "google-workspace",
            None,
            Some("home"),
        ),
        saved(
            "oauth:google-workspace:bare",
            "google-workspace",
            Some(" "),
            None,
        ),
    ]);
    assert_eq!(
        accounts(&listed, "google-workspace"),
        Some(vec![
            account(
                "oauth:google-workspace:work",
                "ada@work.example",
                Some("work")
            ),
            account("oauth:google-workspace", "ada@example.com", None),
            account("oauth:google-workspace:home", "home", None),
            account("oauth:google-workspace:bare", "Google Workspace", None),
        ])
    );
    assert_eq!(accounts(&listed, "slack"), Some(Vec::new()));
    assert_eq!(accounts(&Vault::default(), "google-workspace"), None);
}

/// A row the vault lists without its provider counts as the provider's
/// when it is kept under the id of one of the provider's catalog entries,
/// alone or with a label; another entry's id that only begins the same way
/// doesn't. While the catalog isn't read, such a row can't be placed, so
/// no list is offered.
#[test]
fn a_row_without_a_provider_is_placed_by_the_catalogs_entry_id() {
    let bare = |id: &str, identity: &str| {
        let mut row = saved(id, "google-workspace", Some(identity), None);
        row.as_object_mut().unwrap().remove("provider");
        row
    };
    let rows = vec![
        bare("oauth:google-workspace", "ada@example.com"),
        bare("oauth:google-workspace:work", "ada@work.example"),
        bare("oauth:google-workspace-other", "someone@example.com"),
        bare("oauth:slack:team", "Team"),
    ];
    let catalog = json!([
        {"id": "oauth:google-workspace", "provider": "google-workspace",
         "display_name": "Google Workspace", "mode": "browser",
         "device_option": false, "account_id": "none"},
        {"id": "oauth:slack", "provider": "slack", "display_name": "Slack",
         "mode": "browser", "device_option": false, "account_id": "none"},
    ]);
    let listed = listed_with(rows.clone(), Some(catalog));
    let ids = |provider: &str| -> Vec<String> {
        accounts(&listed, provider)
            .unwrap()
            .into_iter()
            .map(|account| account.id)
            .collect()
    };
    assert_eq!(
        ids("google-workspace"),
        ["oauth:google-workspace", "oauth:google-workspace:work"]
    );
    assert_eq!(ids("slack"), ["oauth:slack:team"]);
    assert_eq!(accounts(&vault(rows), "google-workspace"), None);
}

/// A pick holds while the list shows the very account it picked; an
/// account that left the list or whose name or label changed is no longer
/// the one picked, and nothing picked is nothing.
#[test]
fn a_pick_holds_only_while_the_list_still_shows_that_account_as_picked() {
    let home = account("oauth:google-workspace", "ada@example.com", None);
    let work = account(
        "oauth:google-workspace:work",
        "ada@work.example",
        Some("work"),
    );
    let offer = Offer {
        scopes: Vec::new(),
        accounts: vec![home.clone(), work.clone()],
    };
    assert_eq!(offer.picked(Some(&work)), Some(&work));
    assert_eq!(offer.picked(None), None);

    let removed = Offer {
        accounts: vec![home.clone()],
        ..offer.clone()
    };
    assert_eq!(removed.picked(Some(&work)), None);
    assert_eq!(removed.picked(Some(&home)), Some(&home));

    let renamed = Offer {
        accounts: vec![
            home.clone(),
            account(
                "oauth:google-workspace:work",
                "ada@new.example",
                Some("work"),
            ),
        ],
        ..offer.clone()
    };
    assert_eq!(renamed.picked(Some(&work)), None);

    let relabelled = Offer {
        accounts: vec![
            home,
            account(
                "oauth:google-workspace:work",
                "ada@work.example",
                Some("office"),
            ),
        ],
        ..offer
    };
    assert_eq!(relabelled.picked(Some(&work)), None);
}

/// Missing permissions are named by the review's labels, a scope without
/// one by itself; a reason with nothing more to say is left to the
/// ordinary sign-in's words.
#[test]
fn a_sign_in_that_adds_permissions_ends_in_its_own_words() {
    let asked = vec![
        Scope {
            scope: "chat:write".into(),
            label: Some("Send messages".into()),
        },
        Scope {
            scope: "files:read".into(),
            label: None,
        },
    ];
    assert_eq!(
        failure(
            Failure::ScopeNotGranted,
            &["files:read".into(), "chat:write".into()],
            &asked
        )
        .as_deref(),
        Some(
            "These permissions weren\u{2019}t allowed, so nothing was changed: files:read; Send messages."
        )
    );
    assert_eq!(failure(Failure::ScopeNotGranted, &[], &asked), None);
    assert!(failure(Failure::AccountChanged, &[], &asked).is_some());
    for other in [
        Failure::Cancelled,
        Failure::ClientMismatch,
        Failure::RefreshTokenMissing,
        Failure::Unknown,
    ] {
        assert_eq!(failure(other, &[], &asked), None);
    }
}
