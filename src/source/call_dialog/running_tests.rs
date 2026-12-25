//! The facts a running call's words come from: only what the app already
//! holds for that exact call, in that chat. The view and records are
//! Occipital's recorded `phone-reader-view-summary-v1` set.

use std::sync::Arc;

use alfonso_core::panes::call_dialog::cache::Cache;
use alfonso_core::wire::tool_display::{Call, Read, ToolDisplay};
use alfonso_core::wire::transcript::{Key, Running, page};
use serde_json::{Value, json};

use super::running::words;

macro_rules! summary_set {
    ($file:literal) => {
        &include_bytes!(concat!(
            "../../../fixtures/phone-reader-view-summary-v1/",
            $file
        ))[..]
    };
}

const PIN: &str = "tp1:command:2fe5d5329a9a05fcd36f6fbb1182b95b3d58b2a084c0b986bea180654c1fe905:1";

fn chat() -> Key {
    ("broca".into(), "alfonso:head".into())
}

fn running(call_key: &str) -> Running {
    Running {
        call_key: call_key.into(),
        tool: "command".into(),
        pin: Some(PIN.into()),
        started_at_ms: Some(4000),
    }
}

fn views() -> Read {
    Read::Views(vec![PIN.into()], Default::default())
}

/// What an open call dialog on chat `on` holds once it read the set's view
/// and `records`.
fn dialog(on: &Key, records: &[u8]) -> ToolDisplay {
    let calls: Vec<Call> = page(summary_set!("01-page.json"))
        .unwrap()
        .messages
        .iter()
        .flat_map(|message| &message.parts)
        .filter_map(Call::of)
        .collect();
    assert_eq!(calls.len(), 2);
    let mut display = ToolDisplay::default();
    display.shown(on, calls.clone());
    assert!(
        display
            .land_bytes(&views(), Ok(summary_set!("02-views.json")))
            .is_empty()
    );
    let read = Read::Records(on.clone(), calls.into_iter().map(|call| call.key).collect());
    assert!(display.land_bytes(&read, Ok(records)).is_empty());
    display
}

/// The call cache after a dialog on `chat()` accepted `display`'s view.
fn cache_from(display: &ToolDisplay) -> Cache {
    let mut cache = Cache::default();
    let accepted = display.accepted(&views()).expect("the view is settled");
    cache.keep_page(&chat(), &views(), Arc::from(accepted));
    cache
}

#[test]
fn a_call_the_app_holds_nothing_of_is_named_by_its_tool() {
    let cold = Cache::default();
    assert_eq!(
        words(
            &chat(),
            Some(&running("call-build")),
            &cold,
            std::iter::empty()
        ),
        "Using command"
    );
    // No call known to run: the Alfonso thinks.
    assert_eq!(words(&chat(), None, &cold, std::iter::empty()), "Thinking");
    // A call without a pin has no view, whatever is held for the pin.
    let held = dialog(&chat(), summary_set!("03-records-started.json"));
    let warm = cache_from(&held);
    let pinless = Running {
        pin: None,
        ..running("call-build")
    };
    assert_eq!(
        words(&chat(), Some(&pinless), &warm, std::iter::once(&held)),
        "Using command"
    );
}

#[test]
fn the_cached_view_words_a_call_with_no_dialog_open() {
    let held = dialog(&chat(), summary_set!("03-records-started.json"));
    let warm = cache_from(&held);
    // The view alone: the case for a command holds, and nothing names what
    // it runs, since the cache keeps no start record.
    assert_eq!(
        words(
            &chat(),
            Some(&running("call-build")),
            &warm,
            std::iter::empty()
        ),
        "Running"
    );
    // The cache is kept for this chat only.
    let other: Key = ("broca".into(), "another".into());
    assert_eq!(
        words(
            &other,
            Some(&running("call-build")),
            &warm,
            std::iter::empty()
        ),
        "Using command"
    );
}

#[test]
fn a_cached_summary_is_found_even_when_its_view_arrived_with_another_pin() {
    let other = PIN.replace("command", "other");
    let mut reply: Value = serde_json::from_slice(summary_set!("02-views.json")).unwrap();
    reply["result"]["views"][&other] = json!("unknown");
    let batch = Read::Views(vec![PIN.into(), other], Default::default());
    let bytes = serde_json::to_vec(&reply).unwrap();
    let mut display = ToolDisplay::default();
    assert!(display.land_bytes(&batch, Ok(&bytes)).is_empty());
    let mut cache = Cache::default();
    cache.keep_page(&chat(), &batch, display.accepted(&batch).unwrap().into());
    assert!(cache.page(&chat(), &batch).is_some());
    assert_eq!(
        words(
            &chat(),
            Some(&running("call-build")),
            &cache,
            std::iter::empty()
        ),
        "Running"
    );
    cache.forget(&chat());
    assert_eq!(
        words(
            &chat(),
            Some(&running("call-build")),
            &cache,
            std::iter::empty()
        ),
        "Using command"
    );
}

#[test]
fn an_open_dialog_words_the_call_from_that_calls_own_records() {
    let started = dialog(&chat(), summary_set!("03-records-started.json"));
    let cold = Cache::default();
    let say = |call: &str, display: &ToolDisplay| {
        words(
            &chat(),
            Some(&running(call)),
            &cold,
            std::iter::once(display),
        )
    };
    // Each running call is worded from its own start record.
    assert_eq!(say("call-build", &started), "Running cargo build");
    assert_eq!(say("call-read", &started), "Reading lexer.rs");
    // The read's record replaces its start record.
    let one_ended = dialog(&chat(), summary_set!("04-records-one-ended.json"));
    assert_eq!(say("call-read", &one_ended), "Reading lexer.rs and 1 more");
    assert_eq!(say("call-build", &one_ended), "Running cargo build");
    // Another call's records never word this one.
    assert_eq!(say("call-later", &one_ended), "Running");
    // Nor do the records a dialog on another chat holds.
    let elsewhere = dialog(
        &("broca".into(), "another".into()),
        summary_set!("03-records-started.json"),
    );
    assert_eq!(say("call-build", &elsewhere), "Running");
}

#[test]
fn the_newest_revision_of_the_view_words_the_call() {
    let held = dialog(&chat(), summary_set!("03-records-started.json"));
    // The cache holds a newer revision of the view than the dialog read,
    // with other words for a command.
    let mut newer: Value = serde_json::from_slice(&held.accepted(&views()).unwrap()).unwrap();
    let view = &mut newer["result"]["views"][PIN];
    view["templateRevision"] = json!(view["templateRevision"].as_u64().unwrap() + 1);
    view["summary"][1]["now"] = json!("Building");
    let mut cache = Cache::default();
    cache.keep_page(
        &chat(),
        &views(),
        Arc::from(serde_json::to_vec(&newer).unwrap()),
    );
    assert_eq!(
        words(
            &chat(),
            Some(&running("call-build")),
            &cache,
            std::iter::once(&held)
        ),
        "Building cargo build"
    );
}

#[test]
fn a_second_window_can_supply_the_field_a_newer_view_declares() {
    let records = summary_set!("04-records-one-ended.json");
    let mut earlier: Value = serde_json::from_slice(records).unwrap();
    let calls = &mut earlier["result"]["calls"];
    calls["call-read"]["record"]
        .as_object_mut()
        .unwrap()
        .remove("paths")
        .unwrap();
    calls["call-build"]["start"]
        .as_object_mut()
        .unwrap()
        .remove("title")
        .unwrap();
    let earlier = serde_json::to_vec(&earlier).unwrap();
    let old = dialog(&chat(), &earlier);
    let mut waiting = dialog(&chat(), &earlier);
    let mut latest = dialog(&chat(), &earlier);
    let mut newer: Value = serde_json::from_slice(summary_set!("02-views.json")).unwrap();
    newer["result"]["views"][PIN]["templateRevision"] = json!(2);
    let newer = serde_json::to_vec(&newer).unwrap();
    for window in [&mut waiting, &mut latest] {
        assert!(window.land_bytes(&views(), Ok(&newer)).is_empty());
    }
    // Both have the new view, but only one has finished reading its records again.
    let read = Read::Records(chat(), vec!["call-read".into(), "call-build".into()]);
    assert!(latest.land_bytes(&read, Ok(records)).is_empty());
    assert!(!waiting.record_settled(&chat(), "call-read"));
    assert!(latest.record_settled(&chat(), "call-read"));
    let cache = cache_from(&latest);
    for (key, full) in [
        ("call-read", "Reading lexer.rs and 1 more"),
        ("call-build", "Running cargo build"),
    ] {
        let call = running(key);
        let line = |pair: [&ToolDisplay; 2]| words(&chat(), Some(&call), &cache, pair.into_iter());
        assert_ne!(line([&old, &waiting]), full);
        assert_eq!(line([&latest, &old]), full);
        assert_eq!(line([&old, &latest]), full);
        assert_eq!(line([&waiting, &latest]), full);
        assert_eq!(line([&latest, &waiting]), full);
    }
}

#[test]
fn one_alfonso_can_move_to_another_chat_with_the_same_call_and_view_numbers() {
    use super::running::Inputs;
    let first = chat();
    let second = (first.0.clone(), "another-session".into());
    let started = summary_set!("03-records-started.json");
    let mut changed: Value = serde_json::from_slice(started).unwrap();
    changed["result"]["calls"]["call-build"]["start"]["title"] = json!("cargo check");
    let a = dialog(&first, started);
    let b = dialog(&second, &serde_json::to_vec(&changed).unwrap());
    let call = running("call-build");
    let cold = Cache::default();
    assert_eq!(
        words(&first, Some(&call), &cold, std::iter::once(&a)),
        "Running cargo build"
    );
    assert_eq!(
        words(&second, Some(&call), &cold, std::iter::once(&b)),
        "Running cargo check"
    );
    // The projected chat belongs to the Alfonso. Each dialog has its own
    // version counter; equal counts do not identify the same session.
    let held = Inputs::of(&first, Some(&call), &cold, &[(1, 3, &a)]);
    assert_ne!(held, Inputs::of(&second, Some(&call), &cold, &[(1, 3, &b)]));
    assert!(held.hold(&first, Some(&call), &cold, || std::iter::once((1, 3, &a))));
    assert!(!held.hold(&second, Some(&call), &cold, || std::iter::once((2, 3, &b))));
    // Nor do the same cell and count on another chat.
    assert!(!held.hold(&second, Some(&call), &cold, || std::iter::once((1, 3, &b))));
    // Nor does an equal count in another dialog's cell, on the same chat.
    assert!(!held.hold(&first, Some(&call), &cold, || std::iter::once((2, 3, &a))));
}

#[test]
fn what_the_words_are_worked_out_from_changes_only_with_their_facts() {
    use super::running::Inputs;
    let started = dialog(&chat(), summary_set!("03-records-started.json"));
    let warm = cache_from(&started);
    let call = running("call-build");
    // No call the line names: nothing to work out from.
    assert_eq!(Inputs::of(&chat(), None, &warm, &[]), Inputs::default());
    let quiet = Inputs::of(&chat(), Some(&call), &warm, &[]);
    assert_ne!(quiet, Inputs::default());
    for _ in 0..8 {
        assert_eq!(Inputs::of(&chat(), Some(&call), &warm, &[]), quiet);
    }
    // Another call, a dialog that read this one, or the same dialog drawn
    // again after a read each change them.
    assert_ne!(
        Inputs::of(&chat(), Some(&running("call-read")), &warm, &[]),
        quiet
    );
    let open = Inputs::of(&chat(), Some(&call), &warm, &[(7, 1, &started)]);
    assert_ne!(open, quiet);
    assert_ne!(
        Inputs::of(&chat(), Some(&call), &warm, &[(7, 2, &started)]),
        open
    );
    // What the poll finds compares with what was kept as `of` takes it.
    assert!(quiet.hold(&chat(), Some(&call), &warm, std::iter::empty));
    assert!(open.hold(&chat(), Some(&call), &warm, || {
        std::iter::once((7, 1, &started))
    }));
    assert!(!open.hold(&chat(), Some(&call), &warm, std::iter::empty));
    assert!(!quiet.hold(&chat(), None, &warm, std::iter::empty));
    assert!(Inputs::default().hold(&chat(), None, &warm, std::iter::empty));
    // So does a newer revision of the call's view.
    let mut newer: Value = serde_json::from_slice(&started.accepted(&views()).unwrap()).unwrap();
    let view = &mut newer["result"]["views"][PIN];
    view["templateRevision"] = json!(view["templateRevision"].as_u64().unwrap() + 1);
    let mut grown = Cache::default();
    grown.keep_page(
        &chat(),
        &views(),
        Arc::from(serde_json::to_vec(&newer).unwrap()),
    );
    assert_ne!(Inputs::of(&chat(), Some(&call), &grown, &[]), quiet);
}
