//! A web search resumed after its spending card was approved, in the
//! recorded chat of Chat Views' `phone-reader-search-views-v2` set: eleven
//! calls, among them the search that waited on its card
//! (`sample-web-card-pending`, refused, naming its query in its input) and
//! the call that resumed it (`sample-web-card-resume`), whose input names
//! only the resume.
//!
//! The resumed call's row and its open page say "Web search" until the
//! call's own stored record is held, then the query it names, both in
//! place. The record is on the call's entry in the chat's list, and the
//! dialog open on the call is what looks at it. Every
//! read is recorded and answered by the test from the recorded replies:
//! nothing is sent.

use alfonso_core::panes::call_dialog::Raw;
use alfonso_core::panes::call_view::resumed;

use super::*;

const RESUMED: &str = "sample-web-card-resume";
const QUERY: &str = "recent public library opening times";
// The two searches share a query but have different recorded call IDs.
const ROW: &str = "row-m22#ccall_10:call";
/// The refused search's row, which names the same query from its own input.
const PENDING_ROW: &str = "row-m16#ccall_7:call";

fn set(name: &str) -> Vec<u8> {
    fixture("phone-reader-search-views-v2", name)
}

fn search_messages() -> Vec<Message> {
    transcript::page_messages(&set("00-page"))
}

fn resumed_message() -> Message {
    search_messages()
        .into_iter()
        .find(|message| message.message_id == "m22")
        .unwrap()
}

fn resumed_id() -> CallId {
    CallId {
        message: "m22".into(),
        part: 0,
    }
}

fn search_pin(tool: &str) -> String {
    json_of(&set("01-views"))["result"]["views"]
        .as_object()
        .unwrap()
        .keys()
        .find(|pin| pin.starts_with(&format!("tp1:{tool}:")))
        .unwrap()
        .clone()
}

fn search_views() -> Read {
    Read::Views(vec![search_pin("web_search")], Default::default())
}

/// What Chat Views says of the resumed call in the reply `name`.
fn said(name: &str) -> Value {
    json_of(&set(name))["result"]["calls"][RESUMED].clone()
}

/// The search runs: its start record names the query.
fn started() -> Value {
    said("02-records-running")
}

/// The search ended with this record.
fn finished_with(record: Value) -> Value {
    json!({"start": null, "record": record, "detail": false})
}

fn finished() -> Value {
    finished_with(said("03-records-finished")["record"].clone())
}

/// Gives the sample's first Alfonso the recorded chat, as its chat pane
/// shows it with every call, recording every read the
/// windows ask for. Returns the chat's key and the Alfonso's id.
fn hold_search_chat(s: &mut App) -> (ChatKey, String) {
    let messages = search_messages();
    let agent = crate::rail::order(&s.model, None)[0];
    let id = agent.id.clone();
    s.show_alone(id.clone());
    let home: alfonso_core::wire::residence::Residence = serde_json::from_value(json!({
        "agentId": id, "activity": "idle", "pendingAskCount": 0,
        "residence": {"harness": "broca", "session": "alfonso:head", "state": "active"},
    }))
    .unwrap();
    s.data.residences.rows.insert(home.agent_id.clone(), home);
    let key = s.data.chat_of(&id).unwrap();
    s.data.hold_messages(&key, &messages);
    s.data.call_dialog_calls = Some(Vec::new());
    Shown::quiet(&mut s.data.shells).recorded = Some(Vec::new());
    // With a clock of its own, an offline window makes the chats in sight
    // from what the data layer holds on every poll, as a connected one does.
    s.test_clock = Some(std::rc::Rc::new(std::cell::Cell::new(s.model.now)));
    (key, id)
}

fn window() -> (Runtime<App>, ChatKey, String) {
    let mut rt = crate::screen_tests::window_of((1180., 800.));
    let mut held = None;
    rt.update(|s, _| held = Some(hold_search_chat(s)));
    let (key, agent) = held.unwrap();
    assert_eq!(key, ("broca".to_owned(), "alfonso:head".to_owned()));
    settle(&mut rt, 2);
    (rt, key, agent)
}

/// Whether the row keyed `row` is drawn naming `words`, and says only
/// those words.
fn row_says(rt: &Runtime<App>, row: &str, words: &str) -> bool {
    let elements = rt.elements();
    let shown = elements.iter().filter(|e| !e.exiting);
    let mut spoken = shown
        .clone()
        .filter(|e| e.key.as_deref() == Some(row))
        .map(|e| e.label.as_deref());
    spoken.next() == Some(Some(words))
        && spoken.next().is_none()
        && shown
            .filter(|e| e.path.contains(row))
            .any(|e| e.text.as_deref() == Some(words))
}

/// Whether the open call dialog's head names `words`, drawn and spoken.
fn head_says(rt: &Runtime<App>, words: &str) -> bool {
    let elements = rt.elements();
    let shown = || elements.iter().filter(|e| !e.exiting);
    shown().any(|e| e.key.as_deref() == Some("call-title") && e.text.as_deref() == Some(words))
        && shown().any(|e| {
            e.label
                .as_deref()
                .is_some_and(|label| label.starts_with(&format!("{words}, ")))
        })
}

/// Whether `words` are drawn or spoken anywhere but in the refused
/// search's row, which names them from its own input.
fn said_beside_the_pending_row(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements().iter().any(|e| {
        !e.exiting
            && !e.path.contains(PENDING_ROW)
            && e.key.as_deref() != Some(PENDING_ROW)
            && [e.text.as_deref(), e.label.as_deref()]
                .into_iter()
                .flatten()
                .any(|said| said.contains(words))
    })
}

fn open_resumed(rt: &mut Runtime<App>, key: &ChatKey) {
    let (chat, id) = (key.clone(), resumed_id());
    rt.update(move |s, tx| assert!(crate::dialog::call::reopen_stored(s, &chat, &id, tx)));
}

/// Opens the resumed call and answers its whole message and its view.
fn open_and_read_view(rt: &mut Runtime<App>, key: &ChatKey) {
    open_resumed(rt, key);
    reached(rt, "the view asked for", |rt| asked_views(rt) == 1);
    answer_whole_with(rt, resumed_message());
    answer(rt, &search_views(), &set("01-views"));
    reached(rt, "the view held", |rt| {
        opened_reads(rt)
            .display
            .pin(&search_pin("web_search"))
            .is_some()
    });
}

/// What the open dialog's Raw tab shows: the call as stored.
fn raw(rt: &Runtime<App>, key: &ChatKey) -> Raw {
    let mut messages = rt.state.data.told_messages(key).iter();
    let message = messages.find(|it| it.message_id == resumed_id().message);
    let part = &message.unwrap().parts[resumed_id().part];
    alfonso_core::panes::call_dialog::raw(&resumed_id(), part, opened_reads(rt).exact.as_ref())
        .unwrap()
}

fn idle(rt: &mut Runtime<App>) {
    for _ in 0..8 {
        settle(rt, 1);
    }
}

#[test]
fn a_resumed_search_names_its_own_stored_query_on_its_row_and_open_page() {
    let (mut rt, key, agent) = window();
    let resumed = resumed_message();
    let Part::Tool { input, .. } = &resumed.parts[0] else {
        panic!("the resumed call")
    };
    assert!(resumed::resumes_only(input.as_deref().unwrap()));
    // Before any read: its row says what it is, and the search it resumed
    // keeps its own query.
    reached(&mut rt, "the resumed row", |rt| {
        row_says(rt, ROW, "Web search")
    });
    assert!(row_says(&rt, PENDING_ROW, QUERY));
    assert!(!said_beside_the_pending_row(&rt, QUERY));
    assert_eq!(asked(&rt, |_| true), 0, "the rows read nothing");

    open_and_read_view(&mut rt, &key);
    reached(&mut rt, "the head before the record", |rt| {
        head_says(rt, "Web search")
    });
    let before = raw(&rt, &key);
    assert_eq!(
        before.input.value.as_deref(),
        Some(r#"{"resume_id":"rsm_sample"}"#)
    );

    // Its start record names the query, on its row and its head, in place.
    change(&mut rt, &key, RESUMED, started());
    reached(&mut rt, "the start's query", |rt| {
        row_says(rt, ROW, QUERY) && head_says(rt, QUERY)
    });
    change(&mut rt, &key, RESUMED, finished());
    idle(&mut rt);
    assert!(row_says(&rt, ROW, QUERY) && head_says(&rt, QUERY));
    // No detail, no template and no records were read, and no other call.
    assert_eq!(asked(&rt, |read| !matches!(read, Read::Views(..))), 0);
    assert_eq!(raw(&rt, &key), before, "Raw is the call as stored");

    // Closed, the record the call cache kept still names it, and a pane that
    // comes back to the chat takes it from there.
    close(&mut rt);
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(row_says(&rt, ROW, QUERY));
    use crate::views::Component;
    for shown in [Component::Board, Component::Chat] {
        rt.update(|s, _| s.show_pane_alone(agent.clone(), shown));
        settle(&mut rt, 2);
        assert_eq!(
            crate::screen_tests::rect_of(&rt, ROW).is_some(),
            shown == Component::Chat
        );
    }
    reached(&mut rt, "the row of the chat shown again", |rt| {
        row_says(rt, ROW, QUERY)
    });

    // Opened again: the cache answers the view.
    open_resumed(&mut rt, &key);
    reached(&mut rt, "the head from the kept record", |rt| {
        head_says(rt, QUERY)
    });
    idle(&mut rt);
    assert_eq!(asked(&rt, |_| true), 1, "only the first open read");
    assert_eq!(raw(&rt, &key), before);
}

#[test]
fn a_final_record_names_only_what_it_says_and_never_the_start_it_replaced() {
    for (record, words) in [
        (
            json!({"durationMs": 23, "outcome": "success", "provider": "exa", "results": 2}),
            "Web search",
        ),
        (
            json!({"durationMs": 23, "outcome": "success", "provider": "exa",
                "query": "library opening hours", "results": 2}),
            "library opening hours",
        ),
        (
            json!({"durationMs": 0, "outcome": "error", "query": "docs for [redacted]",
                "refusal": "invalid_query", "retryable": false}),
            "docs for [redacted]",
        ),
    ] {
        let (mut rt, key, _) = window();
        open_and_read_view(&mut rt, &key);
        change(&mut rt, &key, RESUMED, started());
        reached(&mut rt, "the start's query", |rt| {
            row_says(rt, ROW, QUERY) && head_says(rt, QUERY)
        });
        change(&mut rt, &key, RESUMED, finished_with(record.clone()));
        reached(&mut rt, "the final record's words", |rt| {
            row_says(rt, ROW, words) && head_says(rt, words)
        });
        // The start's query is neither drawn nor spoken any more, but by
        // the refused search's own row.
        assert!(!said_beside_the_pending_row(&rt, QUERY), "{record}");
    }
}

#[test]
fn two_windows_name_the_final_record() {
    let (mut rt, b) = two_windows();
    let mut key = None;
    rt.update(|s, _| key = Some(hold_search_chat(s).0));
    let key = key.unwrap();
    settle(&mut rt, 2);
    for window in [None, Some(b.clone())] {
        let (chat, id) = (key.clone(), resumed_id());
        let open = move |s: &mut App, tx: &mut rune::Tx| {
            assert!(crate::dialog::call::reopen_stored(s, &chat, &id, tx));
        };
        match window {
            None => rt.update(open),
            Some(b) => in_window(&mut rt, &b, open),
        }
    }
    let both = |rt: &mut Runtime<App>| {
        settle(rt, 1);
        rt.with_window(&b, |window| settle(window, 1));
    };
    let until = |rt: &mut Runtime<App>, what: &str, done: &dyn Fn(&mut Runtime<App>) -> bool| {
        let end = Instant::now() + Duration::from_secs(2);
        while !done(rt) {
            assert!(Instant::now() < end, "never reached {what}");
            both(rt);
            std::thread::sleep(Duration::from_millis(3));
        }
    };
    until(&mut rt, "both views asked for", &|rt| asked_views(rt) == 2);
    answer_whole_with(&rt, resumed_message());
    answer_all(&rt, &search_views(), &set("01-views"));
    change(&mut rt, &key, RESUMED, started());
    // It ends with a query the start never named.
    let changed = "library opening hours";
    let record = json!({"durationMs": 23, "outcome": "success",
        "provider": "exa", "query": changed, "results": 2});
    change(&mut rt, &key, RESUMED, finished_with(record));
    let b_says = |rt: &mut Runtime<App>, words: &str| {
        rt.with_window(&b, |window| head_says(window, words))
            .unwrap()
    };
    until(
        &mut rt,
        "both heads and the row on the final record",
        &|rt| head_says(rt, changed) && b_says(rt, changed) && row_says(rt, ROW, changed),
    );
    for _ in 0..4 {
        both(&mut rt);
    }
    assert!(head_says(&rt, changed) && b_says(&mut rt, changed));
    assert!(!said_beside_the_pending_row(&rt, QUERY));
    // Both windows close: the cache kept it.
    in_window(&mut rt, &b, |s, tx| s.close_dialog(tx.window_key()));
    rt.update(|s, tx| s.close_dialog(tx.window_key()));
    for _ in 0..4 {
        both(&mut rt);
    }
    assert!(row_says(&rt, ROW, changed));
}
