//! Where a resumed web search's row and head take its query from: only what
//! the app holds for that exact chat, call and pin, a final record from any
//! holder over a start from any. The chat, views and records are Chat
//! Views' recorded `phone-reader-search-views-v2` set.

use std::sync::Arc;

use alfonso_core::panes::call_dialog::cache::{Cache, CallAnswer, CallKey};
use alfonso_core::wire::tool_display::{Call, Read, ToolDisplay};
use alfonso_core::wire::transcript::{ExactMessage, Key, Message, Part, page};
use serde_json::{Value, json};

use super::search_titles::stored_query;
use crate::chat::items::Resumed;

macro_rules! search_set {
    ($file:literal) => {
        &include_bytes!(concat!(
            "../../../fixtures/phone-reader-search-views-v2/",
            $file
        ))[..]
    };
}

const RESUMED: &str = "sample-web-card-resume";
const QUERY: &str = "recent public library opening times";

fn chat() -> Key {
    ("broca".into(), "alfonso:head".into())
}

fn other() -> Key {
    ("broca".into(), "alfonso:other".into())
}

fn messages() -> Vec<Message> {
    page(search_set!("00-page.json")).unwrap().messages
}

fn call(key: &str) -> Call {
    messages()
        .iter()
        .flat_map(|message| &message.parts)
        .filter_map(Call::of)
        .find(|call| call.key == key)
        .unwrap()
}

fn pin() -> String {
    call(RESUMED).pin
}

fn place(chat: Key) -> Resumed {
    Resumed {
        chat,
        call: RESUMED.into(),
        pin: pin(),
    }
}

fn views() -> Read {
    Read::Views(vec![pin()], Default::default())
}

fn records(on: &Key) -> Read {
    Read::Records(on.clone(), vec![RESUMED.into()])
}

fn running() -> &'static [u8] {
    search_set!("02-records-running.json")
}

/// The recorded records reply with the resumed call's own record replaced
/// by `record`, or the recorded one when `None`.
fn finished(record: Option<Value>) -> Vec<u8> {
    let mut reply: Value = serde_json::from_slice(search_set!("03-records-finished.json")).unwrap();
    if let Some(record) = record {
        reply["result"]["calls"][RESUMED]["record"] = record;
    }
    serde_json::to_vec(&reply).unwrap()
}

/// What a call dialog open on chat `on` holds once it read the view and
/// `reply` to its records read, if any.
fn dialog(on: &Key, reply: Option<&[u8]>) -> ToolDisplay {
    let mut display = ToolDisplay::default();
    let views_reply = search_set!("01-views.json");
    assert!(display.land_bytes(&views(), Ok(views_reply)).is_empty());
    if let Some(reply) = reply {
        assert!(display.land_bytes(&records(on), Ok(reply)).is_empty());
    }
    display
}

/// A cache as a closed dialog on `chat` left it: the search view's summary
/// when `view`, and, when given, the records reply it settled on for the
/// resumed call, with the call's whole message naming it under `named`.
fn cache_with(chat: &Key, view: bool, record: Option<(&[u8], &str)>) -> Cache {
    let mut cache = Cache::default();
    if view {
        cache.keep_page(chat, &views(), Arc::from(search_set!("01-views.json")));
    }
    if let Some((reply, named)) = record {
        let mut message = messages()
            .into_iter()
            .find(|message| message.message_id == "m22")
            .unwrap();
        let Some(Part::Tool { schema_pin, .. }) = message.parts.first_mut() else {
            panic!("the resume call's message holds the call")
        };
        *schema_pin = Some(named.into());
        let accepted = dialog(chat, Some(reply)).accepted(&records(chat)).unwrap();
        cache.keep_call(
            chat,
            CallKey::Provider(RESUMED.into()),
            CallAnswer {
                exact: Some((
                    Arc::new(ExactMessage {
                        message,
                        unavailable: None,
                    }),
                    100,
                )),
                pages: vec![(records(chat), Arc::from(accepted))],
                complete: true,
                ended: true,
                ..CallAnswer::default()
            },
        );
    }
    cache
}

/// A dialog open on `call` in chat `on`, holding `reply` to its records.
fn open(on: Key, call: Call, reply: Option<&[u8]>) -> (Key, Call, ToolDisplay) {
    let display = dialog(&on, reply);
    (on, call, display)
}

fn said(resumed: &Resumed, cache: &Cache, open: &[(Key, Call, ToolDisplay)]) -> Option<String> {
    stored_query(resumed, cache, || {
        open.iter().map(|(on, call, display)| (on, call, display))
    })
}

#[test]
fn a_resumed_search_names_no_query_until_its_own_record_is_held() {
    let cache = cache_with(&chat(), true, None);
    assert_eq!(said(&place(chat()), &cache, &[]), None);
    // A dialog that holds the view but no record of the call.
    let viewed = [open(chat(), call(RESUMED), None)];
    assert_eq!(said(&place(chat()), &cache, &viewed), None);
    // Its start record, then its final one.
    for reply in [running(), &finished(None)] {
        let held = [open(chat(), call(RESUMED), Some(reply))];
        assert_eq!(said(&place(chat()), &cache, &held).as_deref(), Some(QUERY));
    }
    // The dialog closed: the record the cache kept still names it.
    let kept = cache_with(&chat(), true, Some((&finished(None), &pin())));
    assert_eq!(said(&place(chat()), &kept, &[]).as_deref(), Some(QUERY));
}

#[test]
fn a_final_record_from_any_holder_stands_over_a_start_from_any() {
    for (record, expected) in [
        (
            json!({"outcome": "success", "query": "library opening hours", "results": 2}),
            Some("library opening hours"),
        ),
        (
            json!({"outcome": "error", "query": "docs for [redacted]", "refusal": "invalid_query"}),
            Some("docs for [redacted]"),
        ),
        (json!({"outcome": "success", "results": 2}), None),
    ] {
        let reply = finished(Some(record.clone()));
        // The final record kept by the cache, a dialog still on its start.
        let kept = cache_with(&chat(), true, Some((&reply, &pin())));
        let started = [open(chat(), call(RESUMED), Some(running()))];
        let words = said(&place(chat()), &kept, &started);
        assert_eq!(words.as_deref(), expected, "{record}");
        // The final record in another dialog beside it.
        let cache = cache_with(&chat(), true, None);
        let both = [
            open(chat(), call(RESUMED), Some(running())),
            open(chat(), call(RESUMED), Some(&reply)),
        ];
        let words = said(&place(chat()), &cache, &both);
        assert_eq!(words.as_deref(), expected, "{record}");
    }
}

#[test]
fn a_record_held_for_another_chat_call_or_pin_is_no_record() {
    let reply = finished(None);
    let code_pin = call("sample-code-results").pin;
    // A dialog on another chat, one on another call, and one on the same
    // key under another pin.
    let mut repinned = call(RESUMED);
    repinned.pin = code_pin.clone();
    let elsewhere = [
        open(other(), call(RESUMED), Some(&reply)),
        open(chat(), call("sample-web-card-pending"), Some(&reply)),
        open(chat(), repinned, Some(&reply)),
    ];
    let cache = cache_with(&chat(), true, None);
    assert_eq!(said(&place(chat()), &cache, &elsewhere), None);
    // A record the cache kept for another chat, or under another pin.
    let other_chat = cache_with(&other(), true, Some((&reply, &pin())));
    assert_eq!(said(&place(chat()), &other_chat, &[]), None);
    let other_pin = cache_with(&chat(), true, Some((&reply, &code_pin)));
    assert_eq!(said(&place(chat()), &other_pin, &[]), None);
    // A row of another chat is looked up in that chat only.
    let kept = cache_with(&chat(), true, Some((&reply, &pin())));
    assert_eq!(said(&place(other()), &kept, &[]), None);
}

#[test]
fn without_the_views_summary_no_record_names_a_query() {
    let kept = cache_with(&chat(), false, Some((&finished(None), &pin())));
    assert_eq!(said(&place(chat()), &kept, &[]), None);
}
