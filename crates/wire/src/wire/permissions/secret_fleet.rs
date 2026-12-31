//! Approvals' served frames for fleet secret grants
//! (`fixtures/permissions-secret-fleet-served-v1.1`), replayed through this
//! app's Permissions reader. The Credential Vault lists two local rows that
//! each allow one use (`local_sudo`, `local_ssh_sign`) beside secret grants
//! shared across computers. This app removes a local row with the
//! single-target `{module, id}` revoke and a shared row with the scoped
//! `{scope, targets}` revoke, so the frames that record the other form for
//! either row are read here, never built.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::revocable;
use super::*;

const LIST_ALL: &str = fixture!("permissions-secret-fleet-served-v1.1/list-all.json");
const LIST_ALL_AGENT: &str = fixture!("permissions-secret-fleet-served-v1.1/list-all-agent.json");
const NON_HOME: &str =
    fixture!("permissions-secret-fleet-served-v1.1/non-home-list-and-revoke.json");
const NON_HOME_LEGACY: &str =
    fixture!("permissions-secret-fleet-served-v1.1/non-home-revoke-legacy.json");
const REVOKE_LEGACY: &str = fixture!("permissions-secret-fleet-served-v1.1/revoke-legacy.json");
const REVOKE_LOCAL: &str = fixture!("permissions-secret-fleet-served-v1.1/revoke-local.json");
const REVOKE_LOCAL_LEGACY: &str =
    fixture!("permissions-secret-fleet-served-v1.1/revoke-local-legacy.json");
const REVOKE_REPEATED: &str = fixture!("permissions-secret-fleet-served-v1.1/revoke-repeated.json");
const REVOKE_TARGETS: &str =
    fixture!("permissions-secret-fleet-served-v1.1/revoke-targets-this-computer.json");

/// Every frame, by its file name.
const FRAMES: [(&str, &str); 9] = [
    ("list-all.json", LIST_ALL),
    ("list-all-agent.json", LIST_ALL_AGENT),
    ("non-home-list-and-revoke.json", NON_HOME),
    ("non-home-revoke-legacy.json", NON_HOME_LEGACY),
    ("revoke-legacy.json", REVOKE_LEGACY),
    ("revoke-local.json", REVOKE_LOCAL),
    ("revoke-local-legacy.json", REVOKE_LOCAL_LEGACY),
    ("revoke-repeated.json", REVOKE_REPEATED),
    ("revoke-targets-this-computer.json", REVOKE_TARGETS),
];

fn frame(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// A reply as it arrives on the wire, wrapped in `{"result": …}`.
fn wrapped(reply: &Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(&json!({ "result": reply })).unwrap())
}

/// A served listing read as the connection delivers it, with no line for
/// a row this app couldn't read or can't act on.
fn read(listing: &Value) -> Inventory {
    assert_eq!(listing["method"], "permissions.list_all");
    let (read, unreadable) = list_outcome(wrapped(&listing["reply"])).unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    match read {
        InventoryRead::Full(inventory) => inventory,
        InventoryRead::Unchanged { version, .. } => panic!("nothing changed since {version}"),
    }
}

/// Every listing a frame holds: the frame itself when it is one, and the
/// listing read after its revoke.
fn listings(text: &str) -> Vec<Value> {
    let case = frame(text);
    let mut found = Vec::new();
    if case["method"] == "permissions.list_all" {
        found.push(case.clone());
    }
    if let Some(after) = case.get("list_after") {
        found.push(after.clone());
    }
    found
}

/// The listing held with nothing being revoked, for asking which form of
/// revoke may name a row.
fn held(inventory: Inventory) -> Permissions {
    Permissions {
        inventory: Some(inventory),
        ..Permissions::default()
    }
}

fn row<'a>(inventory: &'a Inventory, id: &str) -> &'a Grant {
    inventory
        .grants
        .iter()
        .find(|grant| grant.id == id)
        .unwrap_or_else(|| panic!("no row {id}"))
}

const SUDO: &str = "03QCPC7PZ80000000000000001";
const SSH: &str = "03QCPC7PZ80000000000000002";
const HEAD_ONLY: &str = "fleet:agent:agent_example_a|secret:search-key|*";
const WITH_WORKERS: &str = "fleet:agent+workers:agent_example_a|secret:search-key|*";

/// The agent's two search-key rows are two permissions: one it holds for
/// itself and its workers (`holder.workers: true`) and one it holds alone
/// (`holder.workers: false`), so they read as two holders.
#[test]
fn the_agent_rows_keep_whether_they_cover_its_workers() {
    for (name, text) in [
        ("list-all.json", LIST_ALL),
        ("list-all-agent.json", LIST_ALL_AGENT),
    ] {
        let inventory = read(&frame(text));
        let agent = |workers| Holder::Agent {
            id: "agent_example_a".into(),
            workers,
        };
        assert_eq!(row(&inventory, WITH_WORKERS).holder, agent(true), "{name}");
        assert_eq!(row(&inventory, HEAD_ONLY).holder, agent(false), "{name}");
    }
}

/// Both listings of the vault open with its two local rows, each allowing
/// one use until it expires, held by the agent and not shared.
#[test]
fn both_listings_open_with_the_two_local_once_rows() {
    for (name, text) in [
        ("list-all.json", LIST_ALL),
        ("list-all-agent.json", LIST_ALL_AGENT),
    ] {
        let inventory = read(&frame(text));
        assert!(inventory.missing.is_empty(), "{name}");
        let local: Vec<_> = inventory.grants[..2]
            .iter()
            .map(|grant| (grant.id.as_str(), grant.scope_kind.clone()))
            .collect();
        assert_eq!(
            local,
            [
                (SUDO, Some(ScopeKind::Unknown(json!("local_sudo")))),
                (SSH, Some(ScopeKind::Unknown(json!("local_ssh_sign")))),
            ],
            "{name}"
        );
        for grant in &inventory.grants[..2] {
            assert_eq!(grant.shared, None, "{name}: {}", grant.id);
            assert!(grant.ordinary(), "{name}: {}", grant.id);
            assert_eq!(grant.module, "claustrum", "{name}: {}", grant.id);
            assert_eq!(
                grant.holder,
                Holder::Agent {
                    id: "agent_example_a".into(),
                    workers: false,
                },
                "{name}: {}",
                grant.id
            );
            assert_eq!(grant.expires_at, Some(4_102_445_400_000), "{name}");
            assert!(grant.scope.ends_with(", once"), "{name}: {}", grant.scope);
        }
        assert!(
            inventory.grants[2..]
                .iter()
                .all(|grant| grant.shared.is_some()),
            "{name}: every row after the local ones is shared"
        );
    }
}

/// Every listing in every frame keeps each row it lists, in order, under
/// its own id. A row with `fleet` reads as a shared row whose identity is
/// the one `fleet` names, sent to this computer alone and applied there; a
/// row without one is ordinary.
#[test]
fn every_listing_keeps_every_row_and_each_fleet_identity() {
    let mut read_listings = 0;
    for (name, text) in FRAMES {
        for listing in listings(text) {
            read_listings += 1;
            let inventory = read(&listing);
            assert!(inventory.missing.is_empty(), "{name}");
            let rows = listing["reply"]["modules"][0]["grants"].as_array().unwrap();
            let ids: Vec<_> = inventory.grants.iter().map(|g| g.id.as_str()).collect();
            let sent: Vec<_> = rows.iter().map(|r| r["id"].as_str().unwrap()).collect();
            assert_eq!(ids, sent, "{name}");
            for (grant, row) in inventory.grants.iter().zip(rows) {
                let Some(fleet) = row.get("fleet") else {
                    assert!(grant.ordinary(), "{name}: {}", grant.id);
                    continue;
                };
                let shared = grant.shared.as_ref().unwrap();
                assert_eq!(shared.flaw, None, "{name}: {}", grant.id);
                let identity = grant.identity().unwrap();
                assert_eq!(
                    (
                        identity.module.as_str(),
                        identity.grant_id.as_str(),
                        identity.record_digest.as_str(),
                        identity.row_key.as_str(),
                    ),
                    (
                        "claustrum",
                        fleet["grant_id"].as_str().unwrap(),
                        fleet["record_digest"].as_str().unwrap(),
                        fleet["row_key"].as_str().unwrap(),
                    ),
                    "{name}"
                );
                let local = shared.local().unwrap();
                assert_eq!(shared.computers.len(), 1, "{name}: {}", grant.id);
                let machine = if name == "non-home-list-and-revoke.json" {
                    "0000000000000000000000000000000b"
                } else {
                    "0000000000000000000000000000000a"
                };
                assert_eq!(
                    (local.machine_id.as_str(), local.name.as_deref()),
                    (machine, Some("My Computer")),
                    "{name}"
                );
                assert_eq!(local.state, State::Applied, "{name}: {}", grant.id);
                assert_eq!(grant.removing(), Some(Removing::None), "{name}");
            }
        }
    }
    // The two listings, the non-home listing, and the listing after each of
    // the four revokes that records one.
    assert_eq!(read_listings, 7);
}

/// A local row is removed with the single-target revoke: the request
/// recorded in `revoke-local-legacy.json`. It has no shared identity, so
/// this app never builds the keyless `targets` form `revoke-local.json`
/// records; that frame's reply still reads as taken against its own
/// request.
#[test]
fn a_local_row_takes_the_single_target_revoke() {
    let inventory = read(&frame(LIST_ALL));
    let sudo = row(&inventory, SUDO);
    assert!(revocable(&held(inventory.clone()), sudo));
    assert_eq!(sudo.identity(), None);

    let legacy = frame(REVOKE_LOCAL_LEGACY);
    assert_eq!(revoke_params(sudo), legacy["request"]);
    assert_eq!(revoke_outcome(wrapped(&legacy["reply"])), Revoke::Revoked);

    let targets = frame(REVOKE_LOCAL);
    assert_ne!(revoke_params(sudo), targets["request"]);
    assert_eq!(targets["request"]["targets"][0]["id"], SUDO);
    assert_eq!(
        scoped_revoke_outcome(wrapped(&targets["reply"]), &targets["request"]),
        Scoped::Accepted(None)
    );

    for after in [&legacy["list_after"], &targets["list_after"]] {
        let left = read(after);
        assert!(left.grants.iter().all(|grant| grant.id != SUDO));
        assert_eq!(left.grants[0].id, SSH);
        assert!(left.grants[0].ordinary());
    }
}

/// A shared row is removed with the scoped revoke for this computer, naming
/// its approved grant and row key: the request recorded in
/// `revoke-targets-this-computer.json` and in the non-home frame. It is
/// never revocable by the single-target form that `revoke-legacy.json`,
/// `revoke-repeated.json` and `non-home-revoke-legacy.json` record, though
/// each of their replies reads as what it says.
#[test]
fn a_shared_row_takes_the_scoped_revoke() {
    let inventory = read(&frame(LIST_ALL));
    let head_only = row(&inventory, HEAD_ONLY);
    assert!(!revocable(&held(inventory.clone()), head_only));
    let targets = frame(REVOKE_TARGETS);
    let sent = scoped_revoke_params(&head_only.identity().unwrap(), RemovalScope::ThisComputer);
    assert_eq!(sent, targets["request"]);
    assert_eq!(
        scoped_revoke_outcome(wrapped(&targets["reply"]), &sent),
        Scoped::Accepted(None)
    );
    let after = read(&targets["list_after"]);
    assert!(after.grants.iter().all(|grant| grant.id != HEAD_ONLY));

    for (text, outcome) in [
        (REVOKE_LEGACY, Revoke::Revoked),
        (REVOKE_REPEATED, Revoke::AlreadyGone),
    ] {
        let case = frame(text);
        assert_eq!(case["request"], revoke_params(head_only));
        assert_eq!(revoke_outcome(wrapped(&case["reply"])), outcome);
    }

    let non_home = frame(NON_HOME);
    let listed = read(&non_home);
    let shared = &listed.grants[0];
    assert!(!revocable(&held(listed.clone()), shared));
    let sent = scoped_revoke_params(&shared.identity().unwrap(), RemovalScope::ThisComputer);
    assert_eq!(sent, non_home["revoke"]["request"]);
    assert_eq!(
        scoped_revoke_outcome(wrapped(&non_home["revoke"]["reply"]), &sent),
        Scoped::Accepted(None)
    );

    let legacy = frame(NON_HOME_LEGACY);
    assert_eq!(legacy["request"], revoke_params(shared));
    assert_ne!(legacy["request"], sent);
    assert_eq!(revoke_outcome(wrapped(&legacy["reply"])), Revoke::Revoked);
    let emptied = read(&legacy["list_after"]);
    assert!(emptied.grants.is_empty() && emptied.missing.is_empty());
}
