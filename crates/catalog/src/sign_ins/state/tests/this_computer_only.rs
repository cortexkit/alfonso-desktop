//! The vault's "This computer only" mark, replayed from its recorded
//! samples through the app's readers, request builders and input gate. A
//! marked saved key or agent secret carries `"this_computer_only": true` on
//! its listing row; an unmarked one carries nothing. A marked row reads as
//! the same row without the mark but for the mark itself: not dropped as
//! unreadable, and with the same identity, name, holder and sync facts.
//! Clearing the mark republishes the name under a new synced value, which
//! the next listing shows as the same row with a `sync` member. Each
//! recorded change is the request the app builds for the press on that row,
//! and each recorded answer reads as the app words it.

use serde::Deserialize;

use super::*;
use crate::sign_ins::secrets::State as Secrets;
use crate::wire::connectors::{self, Connector, Kind as KeyKind};
use crate::wire::secrets::{self, Entry, Failure, Kind as SecretKind, SecretState};

const MARK: &str = "this_computer_only";
const SYNCED_KEY: &str = "apikey:sync-listing";

fn samples() -> Value {
    serde_json::from_str(fixture!(
        "this-computer-only-desktop-v1/this-computer-only-desktop.json"
    ))
    .unwrap()
}

/// The recorded reply to `op` in the samples' `listings` case.
fn listing(op: &str) -> Value {
    samples()["cases"]["listings"][op]["reply"].clone()
}

fn rows<'a>(reply: &'a Value, member: &str) -> &'a [Value] {
    reply["result"][member].as_array().unwrap()
}

/// `reply` with the mark taken off every row: what the vault sends for the
/// same rows when none is marked.
fn unmarked(reply: &Value, member: &str) -> Value {
    let mut reply = reply.clone();
    for row in reply["result"][member].as_array_mut().unwrap() {
        row.as_object_mut().unwrap().remove(MARK);
    }
    reply
}

/// The ids (or names) of the rows that carry the mark. The vault sends it
/// only as `true`, never as `false` or null.
fn marked(reply: &Value, member: &str, id: &str) -> Vec<String> {
    rows(reply, member)
        .iter()
        .filter_map(|row| {
            let mark = row.get(MARK)?;
            assert_eq!(mark, &Value::Bool(true), "{row}");
            Some(row[id].as_str().unwrap().to_owned())
        })
        .collect()
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

/// The value the clear republishes the synced key under: the `sync` member
/// the vault recorded for that same key holding one synced value.
fn republished() -> Value {
    let changes: Value =
        serde_json::from_str(fixture!("sync-change-sets-v1/changes.json")).unwrap();
    let row = &changes["single_version"]["credential"]["result"]["rows"][0];
    assert_eq!(row["id"], SYNCED_KEY);
    row["sync"].clone()
}

/// The saved-key listing after the mark on `id` is cleared: the row loses
/// the mark and gains the republished `sync` member.
fn cleared_keys(id: &str) -> Value {
    let mut reply = listing("connectors.list");
    let row = reply["result"]["rows"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["id"] == id)
        .unwrap();
    row.as_object_mut().unwrap().remove(MARK);
    row["sync"] = republished();
    reply
}

/// The secret listing after the mark on `name` is cleared, as above.
fn cleared_secrets(name: &str) -> Value {
    let mut reply = listing("secret.list");
    let row = reply["result"]["secrets"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["name"] == name)
        .unwrap();
    row.as_object_mut().unwrap().remove(MARK);
    row["sync"] = republished();
    reply
}

#[test]
fn the_samples_hold_the_cases_their_readme_names() {
    let samples = samples();
    assert_eq!(samples["v"], "ck-this-computer-only-desktop-samples/v1");
    let mut cases = samples["cases"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect::<Vec<_>>();
    cases.sort();
    assert_eq!(
        cases,
        [
            "key.clear",
            "key.set_never_synced",
            "key.set_never_synced_sync_off",
            "key.set_synced",
            "key.set_synced_declined",
            "key.set_synced_sync_off",
            "key.stale_items",
            "key.statement_outdated",
            "key.sync_conflict",
            "listings",
            "secret.clear",
            "secret.set_never_synced",
            "secret.set_never_synced_sync_off",
            "secret.set_synced",
            "secret.set_synced_declined",
            "secret.set_synced_sync_off",
            "secret.stale_items",
            "secret.statement_outdated",
            "secret.sync_conflict",
            "secret_put_v3",
            "set_v1_refused",
        ]
    );
}

#[test]
fn connectors_list_reads_every_marked_key_as_its_unmarked_self() {
    let reply = listing("connectors.list");
    assert_eq!(
        marked(&reply, "rows", "id"),
        ["apikey:openai:desk-local", SYNCED_KEY]
    );
    // Each row on its own, as the reader takes them: a row it can't read
    // is logged and left out of the list, so a short list would hide it.
    for row in rows(&reply, "rows") {
        Connector::deserialize(row).unwrap_or_else(|error| panic!("{error}: {row}"));
    }
    let read = connectors::decode_list(&bytes(&reply)).unwrap();
    assert_eq!(
        read.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
        [
            "apikey:openai:desk-local",
            "apikey:openai:desk-plain",
            SYNCED_KEY
        ]
    );
    let mut unmarked_read = connectors::decode_list(&bytes(&unmarked(&reply, "rows"))).unwrap();
    for row in &mut unmarked_read {
        row.this_computer_only = row.id != "apikey:openai:desk-plain";
    }
    assert_eq!(
        read, unmarked_read,
        "the mark is the one thing it changes in what the app reads"
    );

    let [local, plain, synced] = read.as_slice() else {
        panic!("{read:?}")
    };
    assert_eq!(
        (local.incarnation.as_str(), local.kind, local.name.as_str()),
        (
            "000000000000000000000000000000a1",
            KeyKind::ApiKey,
            "OpenAI"
        )
    );
    assert_eq!(local.label.as_deref(), Some("desk-local"));
    assert_eq!(local.fusiform_provider_id.as_deref(), Some("openai"));
    assert_eq!(
        (synced.incarnation.as_str(), synced.name.as_str()),
        ("000000000000000000000000000000a0", SYNCED_KEY)
    );
    assert_eq!(synced.label, None);
    for row in &read {
        assert_eq!(row.home_computer, None, "{}", row.id);
        assert_eq!(row.sync, None, "{}", row.id);
        assert_eq!(row.sync_conflict, None, "{}", row.id);
    }
    // The marked key and the unmarked one beside it differ only in what
    // names them, and in the mark.
    assert!(local.this_computer_only && synced.this_computer_only);
    assert!(!plain.this_computer_only);
    let mut renamed = local.clone();
    renamed.id.clone_from(&plain.id);
    renamed.incarnation.clone_from(&plain.incarnation);
    renamed.label.clone_from(&plain.label);
    renamed.this_computer_only = false;
    assert_eq!(&renamed, plain);
}

/// Since the app acts on the mark, a press names it: a press made on a key
/// before its mark changed is another target and sends nothing.
#[test]
fn sign_ins_list_every_marked_key_and_a_press_names_its_mark() {
    let reply = listing("connectors.list");
    let mut route = Route::new();
    route.reply(&route.read(ReadKind::List), reply.clone());
    route.providers();
    assert!(route.state.rows_writable());
    assert_eq!(route.state.rows().unwrap().len(), 3);
    let listed = crate::sign_ins::groups(route.state.rows().unwrap())
        .iter()
        .flat_map(|group| group.rows.iter().map(|row| row.id.clone()))
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(listed.len(), 3, "every key is under a section: {listed:?}");
    let keys = |route: &Route| {
        route
            .state
            .rows()
            .unwrap()
            .iter()
            .map(|row| route.state.row_key(&row.id).unwrap())
            .collect::<Vec<_>>()
    };
    let marked_keys = keys(&route);

    let mut plain = Route::new();
    plain.reply(&plain.read(ReadKind::List), unmarked(&reply, "rows"));
    plain.providers();
    for (marked, plain) in marked_keys.iter().zip(keys(&plain)) {
        let row = route.state.row(marked.id()).unwrap();
        assert_eq!(
            *marked == plain,
            !row.this_computer_only,
            "{}: a press names the mark",
            row.id
        );
    }
    for key in &marked_keys {
        assert_eq!(key.set(), None, "a key kept here names no synced set");
    }
}

#[test]
fn sign_ins_read_a_cleared_mark_as_the_same_key_changed() {
    let mut route = Route::new();
    route.reply(&route.read(ReadKind::List), listing("connectors.list"));
    route.providers();
    assert!(route.state.open_row(SYNCED_KEY));
    let before = route.state.row_key(SYNCED_KEY).unwrap();
    let row_before = route.state.row(SYNCED_KEY).unwrap().clone();

    route.notice();
    route.reply(&route.read(ReadKind::List), cleared_keys(SYNCED_KEY));
    assert!(route.state.rows_writable());
    assert_eq!(
        route
            .state
            .rows()
            .unwrap()
            .iter()
            .map(|row| row.id.as_str())
            .collect::<Vec<_>>(),
        [
            "apikey:openai:desk-local",
            "apikey:openai:desk-plain",
            SYNCED_KEY
        ],
        "no new key is listed"
    );
    assert_eq!(
        route.state.opened_row(),
        Some(SYNCED_KEY),
        "the open key stays open"
    );
    let row_after = route.state.row(SYNCED_KEY).unwrap();
    assert_eq!(row_after.incarnation, row_before.incarnation);
    assert!(row_after.sync.is_some());
    let mut unsynced = row_after.clone();
    unsynced.sync = None;
    assert!(!row_after.this_computer_only, "the mark is cleared");
    unsynced.this_computer_only = true;
    assert_eq!(
        unsynced, row_before,
        "only its synced values and its mark changed"
    );

    // Its key is another confirmation target now: a change to it carries
    // the set the republished value is under.
    let after = route.state.row_key(SYNCED_KEY).unwrap();
    assert_eq!(after.id(), before.id());
    assert_ne!(after, before);
    assert_eq!(before.set(), None);
    assert_eq!(
        after.set().map(<[_]>::to_vec),
        row_after.sync.as_ref().unwrap().set()
    );
}

#[test]
fn secret_list_reads_every_marked_secret_as_its_unmarked_self() {
    let reply = listing("secret.list");
    assert_eq!(
        marked(&reply, "secrets", "name"),
        ["desk-local", "desk-new", "sync-listing-secret"]
    );
    for row in rows(&reply, "secrets") {
        Entry::deserialize(row).unwrap_or_else(|error| panic!("{error}: {row}"));
    }
    let read = secrets::decode_list(&bytes(&reply)).unwrap();
    assert_eq!(read.fleet, None, "the samples' vault is in forwarded mode");
    assert_eq!(
        read.secrets
            .iter()
            .map(|row| (row.name.as_str(), row.incarnation.as_str()))
            .collect::<Vec<_>>(),
        [
            ("desk-local", "000000000000000000000000000000b0"),
            ("desk-new", "000000000000000000000000000000b1"),
            ("desk-plain", "000000000000000000000000000000b2"),
            ("sync-listing-secret", "000000000000000000000000000000b3"),
        ]
    );
    let mut unmarked_read = secrets::decode_list(&bytes(&unmarked(&reply, "secrets"))).unwrap();
    for row in &mut unmarked_read.secrets {
        row.this_computer_only = row.name != "desk-plain";
    }
    assert_eq!(
        read, unmarked_read,
        "the mark is the one thing it changes in what the app reads"
    );
    for row in &read.secrets {
        assert_eq!(
            (row.kind, row.state, row.host.as_deref()),
            (SecretKind::AgentApiKey, SecretState::Active, Some("x.test")),
            "{}",
            row.name
        );
        assert_eq!(row.location.as_deref(), Some("authorization_bearer"));
        assert!(row.grants.is_empty() && row.flow_grants.is_empty());
        assert_eq!(row.fleet_grants, None, "{}", row.name);
        assert_eq!(row.sync, None, "{}", row.name);
        assert_eq!(row.sync_conflict, None, "{}", row.name);
    }
    assert_eq!(read.secrets[3].path_prefix.as_deref(), Some("/demo"));

    // The marked secret and the unmarked one beside it differ only in what
    // names them, and in the mark.
    let mut renamed = read.secrets[0].clone();
    renamed.name.clone_from(&read.secrets[2].name);
    renamed.incarnation.clone_from(&read.secrets[2].incarnation);
    renamed.this_computer_only = false;
    assert_eq!(renamed, read.secrets[2]);
}

/// The secrets page's state on a home that keeps the secrets here, holding
/// `reply` as its list.
fn secrets_page(reply: &Value) -> Secrets {
    let home: Value =
        serde_json::from_str(fixture!("secret-home-desktop-v1/home.confirm.json")).unwrap();
    let mut page = Secrets::default();
    page.set_home(secrets::decode_home(&bytes(&home["reply"])));
    page.set_list(secrets::decode_list(&bytes(reply)));
    assert!(page.writable());
    page
}

#[test]
fn secrets_page_lists_every_marked_secret_and_reads_a_clear_as_the_same_secret_changed() {
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    let mut press = |page: &Secrets, entry: &Entry| {
        page.delete_preview(
            entry,
            Input {
                gate: &mut gate,
                press: Press::Direct,
                now,
            },
        )
        .is_some()
    };

    let page = secrets_page(&listing("secret.list"));
    let names = crate::sign_ins::secrets::groups(page.rows.as_deref().unwrap(), "")
        .into_iter()
        .flat_map(|(kind, rows)| {
            assert_eq!(kind, SecretKind::AgentApiKey);
            rows.into_iter().map(|row| row.name.clone())
        })
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            "desk-local",
            "desk-new",
            "desk-plain",
            "sync-listing-secret"
        ]
    );
    let before = page.entry("desk-local").unwrap().clone();
    assert!(press(&page, &before), "a marked secret can be acted on");

    let page = secrets_page(&cleared_secrets("desk-local"));
    assert_eq!(
        page.rows.as_ref().unwrap().len(),
        4,
        "no new secret is listed"
    );
    let after = page.entry("desk-local").unwrap();
    assert_eq!(after.incarnation, before.incarnation);
    assert!(after.sync.is_some());
    let mut unsynced = after.clone();
    unsynced.sync = None;
    unsynced.this_computer_only = true;
    assert_eq!(
        unsynced, before,
        "only its synced values and its mark changed"
    );
    // The same secret, changed: a press made on the row as it read before
    // the clear sends nothing; one made on the row as it reads now does.
    assert!(!press(&page, &before));
    assert!(press(&page, after));
}

#[test]
fn secret_put_v3_reply_reads_as_stored() {
    let reply = &samples()["cases"]["secret_put_v3"]["reply"];
    assert_eq!(secrets::decode_put(&bytes(reply)), Ok(()));
    // Positive control: the reader refuses a reply that isn't a store.
    assert_eq!(
        secrets::decode_put(&bytes(&json!({"result":{"status":"pending"}}))),
        Err(Failure::Unreadable)
    );
}

mod changes;
