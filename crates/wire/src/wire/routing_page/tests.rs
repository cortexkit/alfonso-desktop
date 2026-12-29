//! The page's wire against the module's draft samples, read from
//! `fixtures/route-settings-draft-3/`, and against replies built from them
//! where the samples show less than the contract allows.

use serde_json::{Value, json};

use super::*;
use crate::wire::account_choices::Category;

mod calls;
mod codes;
mod page;
mod recorded;
mod sent;
mod simulation;

#[test]
fn fixed_order_keeps_an_account_only_when_routing_says_so() {
    let before = page_reply(fixture_bytes!(
        "route-ordered-account-v1/ordered-before.json"
    ))
    .unwrap();
    let mut after = page_reply(fixture_bytes!(
        "route-ordered-account-v1/ordered-after.json"
    ))
    .unwrap();
    assert!(!before.ordered_keeps_account);
    assert!(after.ordered_keeps_account);
    after.ordered_keeps_account = false;
    assert_eq!(before, after);
    let mut malformed = sample(PAGE);
    malformed["ordered_keeps_account"] = json!("true");
    assert_eq!(page(&malformed), unreadable());
}

const PAGE: &str = fixture!("route-settings-draft-3/page.reply.json");
const PAGE_CHANGE: &str = fixture!("route-settings-draft-3/page-change.reply.json");
const PAGE_WITHDRAWN: &str = fixture!("route-settings-draft-3/page-withdrawn.reply.json");
const SIMULATE: &str = fixture!("route-settings-draft-3/simulate.reply.json");
const SIMULATE_OUT: &str = fixture!("route-settings-draft-3/simulate-out-of-quota.reply.json");

/// The task the samples say most about: delegated work, with jobs.
const MASON: &str = "/tasks/2";

fn sample(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// Decodes a reply both as the bare result and as a live reply wraps it.
/// The two must agree.
fn both<T: PartialEq + std::fmt::Debug>(
    text: &str,
    reply: fn(&[u8]) -> Result<T, Failure>,
) -> Result<T, Failure> {
    let bare = reply(text.as_bytes());
    let wrapped = reply(format!("{{\"result\": {text}}}").as_bytes());
    assert_eq!(bare, wrapped);
    bare
}

fn page(reply: &Value) -> Result<Page, Failure> {
    both(&reply.to_string(), page_reply)
}

fn simulation(reply: &Value) -> Result<Simulation, Failure> {
    both(&reply.to_string(), simulation_reply)
}

fn unreadable<T>() -> Result<T, Failure> {
    Err(Failure::Malformed(Malformed::Shape(Category::Data)))
}

/// `reply` with the member at `pointer` set to `value`.
fn with(reply: &Value, pointer: &str, value: Value) -> Value {
    let mut reply = reply.clone();
    let (parent, member) = pointer.rsplit_once('/').unwrap();
    let parent = reply.pointer_mut(parent).unwrap();
    match parent {
        Value::Array(rows) => rows[member.parse::<usize>().unwrap()] = value,
        parent => parent[member.replace("~1", "/")] = value,
    }
    reply
}

/// `reply` without the member at `pointer`, which it must have.
fn without(reply: &Value, pointer: &str) -> Value {
    let mut reply = reply.clone();
    let (parent, member) = pointer.rsplit_once('/').unwrap();
    let parent = reply.pointer_mut(parent).unwrap().as_object_mut().unwrap();
    assert!(parent.remove(member).is_some(), "{pointer}");
    reply
}

fn number(value: u32) -> Number {
    value.into()
}

/// Adds a member no version of the app knows to every object, and to
/// objects in lists, wherever a member stands for itself. A plan's and a
/// model's `tasks` are keyed by task and the edits are kept as they come, so
/// neither has members to add to.
fn with_later_members(value: &mut Value, name: &str) {
    match value {
        Value::Array(rows) => {
            for row in rows {
                with_later_members(row, name);
            }
        }
        Value::Object(members) => {
            for (name, member) in members.iter_mut() {
                match (name.as_str(), &mut *member) {
                    ("edits" | "rules" | "other" | "change", _) => {}
                    ("tasks", Value::Object(cells)) => {
                        for (_, cell) in cells.iter_mut() {
                            with_later_members(cell, "tasks");
                        }
                    }
                    _ => with_later_members(member, name),
                }
            }
            members.insert(format!("later_{name}"), json!({"any": [1, null]}));
        }
        _ => {}
    }
}
