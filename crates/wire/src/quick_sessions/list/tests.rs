use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::wire::{Op, quick_sessions::Request};

mod pages;
mod proof;
mod rows;
mod watch;

const COMPUTER: &str = "example-computer";

fn generation(value: u64) -> Generation {
    Generation::new(value)
}

fn recording(archive: &str, name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(archive)
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn session_recording(name: &str) -> Value {
    recording("quick-sessions-v1.3", name)
}

/// The recorded row, with an ID and a chat of its own.
fn row(owner: &str, project: &str, id: &str) -> Value {
    let mut row = session_recording("open-chat.json")["reply"]["result"]["session"].clone();
    row["computer"]["id"] = json!(owner);
    row["project_id"] = json!(project);
    row["id"] = json!(id);
    row["session"] = json!(format!("chat-of-{id}"));
    row
}

fn key(owner: &OwnerKey, id: &str) -> RowKey {
    RowKey {
        owner: owner.clone(),
        id: id.into(),
    }
}

fn ids(sessions: &Sessions, consumer: ConsumerId) -> Vec<&str> {
    sessions
        .projection(consumer)
        .map(|row| row.id.as_str())
        .collect()
}

fn subscribe(s: &mut Sessions, owner: &OwnerKey) -> WatchId {
    let offer = s
        .subscribe_demand()
        .find(|offer| offer.owner() == owner)
        .unwrap();
    let (watch, request) = s.take_subscribe(&offer).unwrap();
    assert_eq!(request.op(), Op::CoreSessionWatch);
    assert_eq!(request.params(), &json!({}));
    assert!(s.is_current_watch(&watch));
    assert!(s.take_subscribe(&offer).is_none());
    watch
}

fn notice(s: &mut Sessions, watch: &WatchId, body: Value) {
    s.watch_notice(watch, &serde_json::to_vec(&body).unwrap());
}

fn baseline(s: &mut Sessions, watch: &WatchId, version: u64) {
    notice(s, watch, json!({"version": version, "changed": []}));
}

fn start(project: Option<&str>) -> (Sessions, OwnerKey, ConsumerId, WatchId) {
    let owner = OwnerKey::new(COMPUTER);
    let mut s = Sessions::new(2);
    let consumer = s.acquire(&owner, project.map(str::to_owned));
    s.connect(&owner, generation(1));
    let watch = subscribe(&mut s, &owner);
    baseline(&mut s, &watch, 0);
    (s, owner, consumer, watch)
}

fn demand(s: &Sessions, owner: &OwnerKey, project: Option<&str>) -> ListDemand {
    s.list_demand()
        .find(|d| d.watch().owner() == owner && d.project_id() == project)
        .unwrap()
}

fn take(s: &mut Sessions, owner: &OwnerKey, project: Option<&str>) -> (PageTicket, Request) {
    let offer = demand(s, owner, project);
    let issued = s.take_list(&offer).unwrap();
    assert_eq!(issued.1.op(), Op::CoreSessionList);
    assert!(s.take_list(&offer).is_none());
    issued
}

fn reply(s: &mut Sessions, ticket: &PageTicket, body: &Value) -> Option<PageReport> {
    s.list_reply(ticket, Ok(&serde_json::to_vec(body).unwrap()))
}

fn end(s: &mut Sessions, ticket: &PageTicket, rows: impl IntoIterator<Item = Value>) -> PageReport {
    let rows: Vec<_> = rows.into_iter().collect();
    reply(s, ticket, &json!({"result": {"sessions": rows}})).unwrap()
}

fn cursor(s: &mut Sessions, ticket: &PageTicket, next: Value) -> PageReport {
    reply(
        s,
        ticket,
        &json!({"result": {"sessions": [], "next_cursor": next}}),
    )
    .unwrap()
}

fn refusal() -> CallError {
    CallError::Module(subc_protocol::ErrorBody::new(
        "refused",
        "ignored provider prose",
    ))
}

fn refresh(s: &mut Sessions, watch: &WatchId, version: u64) {
    notice(
        s,
        watch,
        json!({"version": version, "changed": ["changed-id"]}),
    );
}

fn selected_row(
    s: &mut Sessions,
    owner: &OwnerKey,
    consumer: ConsumerId,
    filter: Option<&str>,
) -> RowKey {
    let (first, _) = take(s, owner, filter);
    end(
        s,
        &first,
        [row(owner.as_str(), filter.unwrap_or("P"), "keep")],
    );
    let key = key(owner, "keep");
    assert!(s.select(consumer, Some(key.clone())));
    key
}
