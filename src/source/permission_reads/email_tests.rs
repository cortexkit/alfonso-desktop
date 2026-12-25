//! This computer's schedule: every read asks for the email scope, and a
//! save of an email rule holds its computer and Fonso until a whole read
//! begun after the save's end shows Plexus's grants.

use std::time::Duration;

use alfonso_core::wire::Link;
use serde_json::{Value, json};

use super::*;

/// Plexus's own Fonso in the pinned email list.
const AGENT: &str = "agent-alf";

/// The pinned `permissions.list_all` case `name` of the email scope
/// samples: its request and its bare reply.
fn recorded(name: &str) -> Value {
    let text = match name {
        "served-list-new-reader" => {
            include_str!("../../../fixtures/permissions-email-scope-v1/served-list-new-reader.json")
        }
        "served-list-after-revoke" => include_str!(
            "../../../fixtures/permissions-email-scope-v1/served-list-after-revoke.json"
        ),
        other => panic!("no pinned case {other}"),
    };
    serde_json::from_str(text).unwrap()
}

fn served() -> Value {
    recorded("served-list-new-reader")["reply"].clone()
}

/// `reply` as the connection brings it, in the management surface's
/// success body, read with Plexus's coverage.
fn answer(reply: &Value) -> Result<ListReply, String> {
    let body = serde_json::to_vec(&json!({ "result": reply })).unwrap();
    permissions::list_outcome_with_coverage(Ok(body))
}

fn unchanged(version: &str) -> Result<ListReply, String> {
    answer(&json!({"version": version, "unchanged": true}))
}

/// `served` with Plexus's entry changed by `change`.
fn with_plexus(change: impl FnOnce(&mut serde_json::Map<String, Value>)) -> Value {
    let mut reply = served();
    let plexus = reply["modules"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|module| module["module"] == "plexus")
        .unwrap();
    change(plexus.as_object_mut().unwrap());
    reply
}

/// What the read goes out as: its method and parameters.
fn wire(call: &ListCall) -> Value {
    let (_, _, body) = request(Op::PermissionsList, &call.params());
    serde_json::from_slice(&body).unwrap()
}

fn here() -> PermissionsAt {
    PermissionsAt::Here
}

/// The first read, a pane's, asks for the email scope with no version, as
/// the pinned request does. A revoke's read and a pane's read later ask what
/// changed since the version an email read gave, and a save's owed read
/// asks for the whole list again, still with the email scope.
#[test]
fn every_read_asks_for_the_email_scope_from_the_first() {
    let recorded = recorded("served-list-new-reader");
    let version = recorded["reply"]["version"].as_str().unwrap().to_owned();
    let since = json!({"clientFeatures": ["email-scope", "email-scope-replies", "last-read-permissions", "incomplete-permissions"], "since_version": version});
    let mut data = Data::new(Link::Connecting);
    let (first, call) = data
        .begin_permission_read(true)
        .expect("a pane in sight reads");
    assert_eq!(call.since, None);
    // The recording is older than the other things that every read asks for.
    let mut first_asks = recorded["request"].clone();
    first_asks["clientFeatures"]
        .as_array_mut()
        .unwrap()
        .extend([
            json!("email-scope-replies"),
            json!("last-read-permissions"),
            json!("incomplete-permissions"),
        ]);
    assert_eq!(
        wire(&call),
        json!({"method": "permissions.list_all", "params": &first_asks}),
        "the first read is the pinned email read"
    );
    data.permission_reply_landed(first, answer(&recorded["reply"]));
    assert!(data.permissions.has_gmail());

    data.force_permission_read(false);
    let (follow, call) = data.begin_permission_read(false).unwrap();
    assert_eq!(wire(&call)["params"], since, "a revoke's read");
    data.permission_reply_landed(follow, unchanged(&version));
    assert!(data.permissions.failed.is_none(), "the email version held");

    let ticket = data.reserve_email_pair(here(), AGENT).unwrap();
    data.email_add_settled(ticket, true);
    let (owed, call) = data.begin_permission_read(false).unwrap();
    assert_eq!(wire(&call)["params"], first_asks, "a save's read");
    data.permission_reply_landed(owed, answer(&recorded["reply"]));
    assert!(!data.email_pair_reserved(&here(), AGENT), "paid");

    // A pane's poll once the dialog that held a save has closed asks the
    // same: here the save never left, so nothing is owed, and the pane's
    // own poll is the first read.
    let mut data = Data::new(Link::Connecting);
    let ticket = data.reserve_email_pair(here(), AGENT).unwrap();
    data.email_add_settled(ticket, false);
    assert!(data.begin_permission_read(false).is_none(), "nothing owed");
    let (first, call) = data.begin_permission_read(true).expect("the pane's poll");
    assert_eq!(wire(&call)["params"], first_asks);
    data.permission_reply_landed(first, answer(&recorded["reply"]));
    // A read of what changed that goes down with the connection goes again
    // on the next one, still asking what changed since the email version.
    data.force_permission_read(false);
    let (lost, _) = data.begin_permission_read(false).unwrap();
    connection_changed(&mut data, &ConnectionState::Dropped);
    connection_changed(&mut data, &ConnectionState::Restored { epoch: 2 });
    let (again, call) = data
        .begin_permission_read(true)
        .expect("the read goes again on the new connection");
    assert_ne!(lost, again);
    assert_eq!(wire(&call)["params"], since);
}

/// A save's end owes a whole read, with no pane or dialog open. A failed
/// read, an Unchanged, and a whole list without Plexus's grants (Plexus
/// missing, not `ok`, or without an array of grants) each keep the pair
/// held and let the owed read go again only after [`REREAD`], even for a
/// pane in sight. Plexus answering `ok` with an empty array pays.
#[test]
fn a_save_owes_whole_reads_until_one_with_plexus_pays_it() {
    let version = served()["version"].as_str().unwrap().to_owned();
    let mut data = Data::new(Link::Connecting);
    let start = Instant::now();
    let (early, _) = data.begin_permission_read_at(true, start).unwrap();
    let ticket = data.reserve_email_pair(here(), AGENT).unwrap();
    assert_eq!(data.email_pair_epoch(&here(), AGENT), 1);
    assert!(
        data.reserve_email_pair(here(), AGENT).is_none(),
        "one save at a time for the pair"
    );
    data.email_add_settled(ticket, true);
    assert!(data.email_pair_reserved(&here(), AGENT));
    assert!(
        data.begin_permission_read_at(false, start).is_none(),
        "the owed read waits behind the read on its way"
    );
    data.permission_reply_landed_at(early, answer(&served()), start);
    assert!(
        data.email_pair_reserved(&here(), AGENT),
        "a read begun before the save ended never pays"
    );

    let mut at = start;
    let unpaid: [(&str, Result<ListReply, String>); 6] = [
        (
            "a failed read",
            Err("Approvals didn\u{2019}t answer.".into()),
        ),
        ("an Unchanged", unchanged(&version)),
        (
            "a list without Plexus",
            answer(&{
                let mut reply = served();
                reply["modules"]
                    .as_array_mut()
                    .unwrap()
                    .retain(|module| module["module"] != "plexus");
                reply
            }),
        ),
        (
            "Plexus not ok",
            answer(&with_plexus(|plexus| {
                plexus.insert("status".into(), "unavailable".into());
            })),
        ),
        (
            "Plexus without grants",
            answer(&with_plexus(|plexus| {
                plexus.remove("grants");
            })),
        ),
        (
            "Plexus grants that aren't an array",
            answer(&with_plexus(|plexus| {
                plexus.insert("grants".into(), json!({}));
            })),
        ),
    ];
    for (what, reply) in unpaid {
        let (owed, call) = data
            .begin_permission_read_at(false, at)
            .unwrap_or_else(|| panic!("the owed read before {what}"));
        assert_eq!(call.since, None, "{what}: the owed read is whole");
        assert_eq!(
            wire(&call)["params"],
            json!({"clientFeatures": ["email-scope", "email-scope-replies", "last-read-permissions", "incomplete-permissions"]})
        );
        data.permission_reply_landed_at(owed, reply, at);
        assert!(
            data.email_pair_reserved(&here(), AGENT),
            "{what} pays nothing"
        );
        assert!(
            data.begin_permission_read_at(true, at).is_none(),
            "{what}: never at once, not even for a pane in sight"
        );
        assert!(
            data.begin_permission_read_at(false, at + REREAD - Duration::from_millis(1))
                .is_none(),
            "{what}: the owed read waits the usual time"
        );
        at += REREAD;
    }
    let (owed, call) = data.begin_permission_read_at(false, at).unwrap();
    assert_eq!(call.since, None);
    let empty = with_plexus(|plexus| {
        plexus.insert("grants".into(), json!([]));
    });
    data.permission_reply_landed_at(owed, answer(&empty), at);
    assert!(!data.email_pair_reserved(&here(), AGENT), "paid");
    assert!(
        data.begin_permission_read_at(false, at + REREAD).is_none(),
        "nothing more is owed"
    );
    assert!(data.reserve_email_pair(here(), AGENT).is_some());
    assert_eq!(data.email_pair_epoch(&here(), AGENT), 2);
}

/// After a refusal the pair is freed by the next whole read, even against
/// a service that answers Unchanged whenever it is sent the version held:
/// the owed read never sends it, and the list it brings back changes
/// nothing the pane draws.
#[test]
fn after_a_refusal_the_pair_is_freed_without_any_change_to_the_list() {
    let reply = served();
    let version = reply["version"].as_str().unwrap().to_owned();
    let service = |call: &ListCall| {
        if call.since.as_deref() == Some(version.as_str()) {
            unchanged(&version)
        } else {
            answer(&reply)
        }
    };
    let mut data = Data::new(Link::Connecting);
    let (first, call) = data.begin_permission_read(true).unwrap();
    data.permission_reply_landed(first, service(&call));
    let before = Shown::version(&data.permissions);
    let ticket = data.reserve_email_pair(here(), AGENT).unwrap();
    // The refusal, like every answer, owes a read; nothing is sent again.
    data.email_add_settled(ticket, true);
    let (owed, call) = data.begin_permission_read(false).unwrap();
    assert_eq!(call.since, None);
    data.permission_reply_landed(owed, service(&call));
    assert!(!data.email_pair_reserved(&here(), AGENT));
    assert_eq!(Shown::version(&data.permissions), before, "nothing redrawn");
    assert_eq!(
        data.permissions.inventory.as_ref().unwrap().version,
        version
    );
    assert!(data.begin_permission_read(false).is_none());
}

/// A save known never to have left releases its pair and owes nothing,
/// but never pays a debt another save on the computer left.
#[test]
fn a_save_that_never_left_owes_nothing_and_leaves_another_saves_debt() {
    let mut data = Data::new(Link::Connecting);
    let unsent = data.reserve_email_pair(here(), AGENT).unwrap();
    data.email_add_settled(unsent, false);
    assert!(!data.email_pair_reserved(&here(), AGENT));
    assert!(data.begin_permission_read(false).is_none(), "nothing owed");

    let lost = data.reserve_email_pair(here(), AGENT).unwrap();
    let other = data.reserve_email_pair(here(), "agent-other").unwrap();
    let paired: PairTicket = data
        .reserve_email_pair(
            PermissionsAt::Paired("0123456789abcdef0123456789abcdef".into()),
            AGENT,
        )
        .expect("the same Fonso on another computer is another pair");
    assert_eq!(
        paired.at(),
        &PermissionsAt::Paired("0123456789abcdef0123456789abcdef".into())
    );
    assert_eq!(paired.agent(), AGENT);
    data.email_add_settled(lost, true);
    data.email_add_settled(other, false);
    assert!(!data.email_pair_reserved(&here(), "agent-other"));
    assert!(
        data.email_pair_reserved(&here(), AGENT),
        "the lost save's debt stands"
    );
    let (owed, call) = data.begin_permission_read(false).expect("still owed");
    assert_eq!(call.since, None);
    data.permission_reply_landed(owed, answer(&served()));
    assert!(!data.email_pair_reserved(&here(), AGENT));
    assert!(
        data.email_pair_reserved(
            &PermissionsAt::Paired("0123456789abcdef0123456789abcdef".into()),
            AGENT
        ),
        "this computer's read pays nothing on another"
    );
}

/// An owed read that goes down with its connection pays nothing, and the
/// next goes only once the usual wait after the drop has ended, on the
/// connection that works then.
#[test]
fn an_owed_read_lost_with_its_connection_goes_again_after_the_wait() {
    let mut data = Data::new(Link::Connecting);
    let dropped = Instant::now();
    data.permission_reads.clock = Some(dropped);
    let ticket = data.reserve_email_pair(here(), AGENT).unwrap();
    data.email_add_settled(ticket, true);
    let (lost, _) = data.begin_permission_read(false).unwrap();
    connection_changed(&mut data, &ConnectionState::Dropped);
    connection_changed(&mut data, &ConnectionState::Restored { epoch: 2 });
    data.permission_reply_landed(lost, answer(&served()));
    assert!(
        data.email_pair_reserved(&here(), AGENT),
        "the old link's reply"
    );
    assert_eq!(data.owed_read_wake(dropped), Some(dropped + REREAD));
    assert!(data.begin_permission_read(true).is_none());
    let almost = dropped + REREAD - Duration::from_millis(1);
    assert!(data.begin_permission_read_at(false, almost).is_none());
    let later = dropped + REREAD;
    data.permission_reads.clock = Some(later);
    let (owed, call) = data.begin_permission_read(false).unwrap();
    assert_eq!(call.since, None);
    data.permission_reply_landed(owed, answer(&served()));
    assert!(!data.email_pair_reserved(&here(), AGENT));
    assert_eq!(data.owed_read_wake(later), None);
}
