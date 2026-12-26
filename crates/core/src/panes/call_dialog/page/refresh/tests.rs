//! Every read an opened call's page sends, counted exactly: each step names
//! the whole list of reads due, so a read sent twice shows up as one too
//! many. The replies are Chat Views' recorded ones, each set a
//! folder of the repository's `fixtures/` with a README of its cases:
//! `phone-reader-tool-live-v1` (a command as it runs, with its published
//! page in `phone-reader-tool-live-v2`) and `phone-reader-tool-display-v12` (a
//! held command). What they recorded of a call's records is on its entry here, by
//! the same names. A case none of them recorded is built in their shape.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::*;
use crate::wire::tool_display::{Display, SlotState, entry_records, template_digest};

fn fixture(set: &str, name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(set)
        .join(format!("{name}.json"));
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}
fn v1(name: &str) -> Vec<u8> {
    fixture("phone-reader-tool-live-v1", name)
}
fn v2(name: &str) -> Vec<u8> {
    fixture("phone-reader-tool-live-v2", name)
}
fn v12(name: &str) -> Vec<u8> {
    fixture("phone-reader-tool-display-v12", name)
}
fn json_of(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap()
}
fn bytes(value: Value) -> Vec<u8> {
    serde_json::to_vec(&value).unwrap()
}
fn reply(result: Value) -> Vec<u8> {
    bytes(json!({ "result": result }))
}
fn call_of(page: &[u8], key: &str) -> Call {
    crate::wire::transcript::page_messages(page)
        .iter()
        .flat_map(|message| message.parts.iter().filter_map(Call::of))
        .find(|call| call.key == key)
        .unwrap()
}

/// A tool page of this build's catalog, served by its digest as a
/// published one is, for a set that published none.
fn test_page(source: &str) -> (String, Vec<u8>) {
    let catalog = occipital_lang::CatalogDescriptor::tool_templates();
    let document = json!({
        "schema": "occipital.template/1", "profile": "tool_page", "executionDialect": "1.0",
        "catalog": {"version": catalog.version, "digest": format!("sha256:{}", catalog.digest)},
        "reads": [], "source": source,
    });
    (
        template_digest(&document),
        reply(json!({ "template": document })),
    )
}

/// One window's opening of a call, with its own display, keeping every
/// read handed out until its reply lands.
struct Window {
    display: ToolDisplay,
    opening: Opening,
    on_the_way: Vec<Dispatch>,
}

impl Window {
    fn open(chat: Key, call: Call) -> Self {
        Self {
            display: ToolDisplay::default(),
            opening: Opening::new(chat, call),
            on_the_way: Vec::new(),
        }
    }

    /// The reads due now, which are then on their way.
    fn due(&mut self) -> Vec<Read> {
        self.dispatch().into_iter().map(|due| due.read).collect()
    }

    fn dispatch(&mut self) -> Vec<Dispatch> {
        let due = self.opening.due(&mut self.display);
        self.on_the_way.extend(due.iter().cloned());
        due
    }

    /// Lands the reply to the read of that value on its way.
    fn land(&mut self, read: &Read, result: Result<&[u8], &str>) -> Vec<String> {
        let at = self
            .on_the_way
            .iter()
            .position(|due| &due.read == read)
            .unwrap_or_else(|| panic!("{read:?} is not on its way"));
        let due = self.on_the_way.remove(at);
        self.opening.landed(
            &mut self.display,
            &due.read,
            due.token,
            result.map_err(String::from),
        )
    }

    fn landed_cleanly(&mut self, read: &Read, reply: &[u8]) {
        let errors = self.land(read, Ok(reply));
        assert!(errors.is_empty(), "{read:?}: {errors:?}");
    }

    /// The call's entry says `members` of its records from now on.
    fn entry(&mut self, members: Value) {
        let records = entry_records(members.as_object().unwrap()).unwrap();
        let (chat, call) = (self.opening.chat().clone(), self.opening.call().key.clone());
        self.display.land_entry(&chat, &call, records);
        self.opening.entry_changed();
    }

    /// The entry has what a recorded reply has of the call.
    fn entry_as(&mut self, reply: &[u8]) {
        let key = self.opening.call().key.clone();
        self.entry(json_of(reply)["result"]["calls"][key].clone());
    }

    fn can_change(&self) -> bool {
        self.opening.can_change(&self.display)
    }

    fn errors(&self) -> Vec<String> {
        self.opening.errors().map(String::from).collect()
    }
}

// The recorded command.

const CALL: &str = "ck_test";

fn key() -> Key {
    ("broca".into(), "alfonso:head".into())
}
fn the_call() -> Call {
    call_of(&v1("01-page"), CALL)
}
fn views() -> Read {
    Read::Views(vec![the_call().pin], BTreeMap::new())
}
fn held_views() -> Read {
    Read::Views(vec![the_call().pin], BTreeMap::from([(the_call().pin, 1)]))
}
fn detail() -> Read {
    Read::Detail(key(), CALL.into())
}
fn page() -> Read {
    let views = json_of(&v1("02-views"));
    let page = &views["result"]["views"][&the_call().pin]["page"];
    Read::Template(page.as_str().unwrap().into())
}
fn absent() -> Vec<u8> {
    reply(json!({}))
}
/// The ended command, whose detail can be read.
fn ended() -> Value {
    json!({"detail": true, "record": {"exitCode": 0, "outcome": "success"}})
}

/// The recorded command's page opened in a window while it runs, with its first
/// reads answered.
fn opened() -> Window {
    let mut window = Window::open(key(), the_call());
    window.entry_as(&v1("05-records-running"));
    assert_eq!(window.due(), [views()]);
    window.landed_cleanly(&views(), &v1("02-views"));
    assert_eq!(window.due(), [page()]);
    window.landed_cleanly(&page(), &v2("13-template-page"));
    assert_eq!(window.due(), []);
    window
}

#[test]
fn the_recorded_command_brings_its_detail_once() {
    let mut window = Window::open(key(), the_call());
    window.entry_as(&v1("05-records-running"));
    let first = window.dispatch();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].read, views());
    assert!(!first[0].refresh && !first[0].uncached);
    assert!(!window.can_change(), "nothing is known of the view yet");
    window.landed_cleanly(&views(), &v1("02-views"));
    let first = window.dispatch();
    assert_eq!(first.len(), 1, "the record names no detail");
    assert_eq!(first[0].read, page());
    assert!(!first[0].refresh && window.opening.reading(&window.display));
    window.landed_cleanly(&page(), &v2("13-template-page"));
    assert!(window.can_change() && !window.opening.reading(&window.display));
    assert_eq!(window.due(), []);

    // Its record comes, and then its detail can be read.
    window.entry_as(&v1("09-records-ended"));
    assert_eq!(window.due(), []);
    window.entry(ended());
    assert!(window.can_change(), "the detail is still to come");
    let detail_read = window.dispatch();
    assert_eq!(detail_read.len(), 1);
    assert_eq!(detail_read[0].read, detail());
    assert!(detail_read[0].refresh, "the page is drawn meanwhile");
    assert!(!window.opening.reading(&window.display));
    window.landed_cleanly(&detail(), &v1("11-detail"));
    assert!(!window.can_change(), "the record and the final detail");
    // The same entry under a higher version, as after a restart of Chat Views.
    window.entry(ended());
    window.entry_as(&v1("05-records-running"));
    assert_eq!(window.due(), []);
    assert!(window.errors().is_empty());
}

/// Each window opens the call for itself.
#[test]
fn two_windows_on_one_call_read_its_detail_once_each() {
    for mut window in [opened(), opened()] {
        window.entry(ended());
        assert_eq!(window.due(), [detail()]);
        window.entry(ended());
        assert_eq!(window.due(), [], "it is on its way");
        window.landed_cleanly(&detail(), &v1("11-detail"));
        assert_eq!(window.due(), []);
    }
}

#[test]
fn a_call_that_has_ended_is_read_whole_before_its_page_draws() {
    let mut window = Window::open(key(), the_call());
    window.entry(ended());
    assert_eq!(window.due(), [views()]);
    window.landed_cleanly(&views(), &v1("02-views"));
    let first = window.dispatch();
    let reads: Vec<_> = first.iter().map(|due| &due.read).collect();
    assert_eq!(reads, [&page(), &detail()]);
    assert!(first.iter().all(|due| !due.refresh));
    window.landed_cleanly(&page(), &v2("13-template-page"));
    assert!(window.opening.reading(&window.display));
    window.landed_cleanly(&detail(), &v1("11-detail"));
    assert!(!window.opening.reading(&window.display));
    assert_eq!(window.due(), []);
}

/// A detail that is there while the call runs is read, and once more when the call
/// has ended, since it can have been replaced. The end can come while the first
/// read is on its way.
#[test]
fn a_detail_read_while_the_call_ran_is_read_once_more_at_its_end() {
    let output = |words: &str| reply(json!({"detail": {"output": words}}));
    let held = json!({"detail": true, "record": {"outcome": "held"}});
    let whole = json!({"detail": true, "completion": {"exitCode": 0}});
    for ends_meanwhile in [false, true] {
        let mut window = opened();
        window.entry(held.clone());
        assert_eq!(window.due(), [detail()]);
        if ends_meanwhile {
            window.entry(whole.clone());
            assert_eq!(window.due(), [], "one read at a time");
        }
        window.landed_cleanly(&detail(), &output("so far"));
        if !ends_meanwhile {
            assert_eq!(window.due(), []);
            // What else changes while it runs isn't news of a detail.
            window.entry(held.clone());
            assert_eq!(window.due(), []);
            window.entry(whole.clone());
        }
        assert_eq!(window.due(), [detail()], "meanwhile: {ends_meanwhile}");
        window.landed_cleanly(&detail(), &output("all of it"));
        assert_eq!(window.due(), []);
        assert!(!window.can_change());
        let kept = window.display.kept_detail(&key(), CALL).unwrap();
        assert_eq!(kept["output"], "all of it");
    }
}

/// Most tools publish the view of a call only once its first call began, so a
/// view that isn't there is asked for with each change of the call, its end
/// included.
#[test]
fn a_view_that_isnt_there_is_asked_for_with_each_change() {
    let mut window = Window::open(key(), the_call());
    assert_eq!(window.due(), [views()]);
    for answer in ["unavailable", "unknown"] {
        let none = reply(json!({"views": {the_call().pin: answer}}));
        window.landed_cleanly(&views(), &none);
        assert_eq!(window.due(), [], "{answer}: nothing asks again by itself");
        window.entry_as(&v1("05-records-running"));
        let again = window.dispatch();
        assert_eq!(again.len(), 1, "{answer}");
        assert_eq!(again[0].read, views());
    }
    window.entry_as(&v1("05-records-running"));
    assert_eq!(window.due(), [], "one read at a time");
    window.landed_cleanly(&views(), &v1("02-views"));
    assert_eq!(window.due(), [page()], "there is one now");
    window.landed_cleanly(&page(), &v2("13-template-page"));
    window.entry(ended());
    assert_eq!(
        window.due(),
        [detail()],
        "the view is held, and only the detail due"
    );
}

#[test]
fn reads_made_before_the_opening_are_not_handed_out_again() {
    // What the window read while the call was read ahead, before an
    // opening took the page over: the view and the page, and a detail
    // that failed or is still on its way.
    let mut window = Window::open(key(), the_call());
    window.entry(ended());
    for (read, reply) in [(views(), v1("02-views")), (page(), v2("13-template-page"))] {
        assert!(window.display.land_bytes(&read, Ok(&reply[..])).is_empty());
        window.opening.read_before(&window.display, read);
    }
    window.opening.read_before(&window.display, detail());
    assert_eq!(window.due(), [], "each was asked for once already");
    assert!(!window.opening.reading(&window.display));
}

/// The call was read ahead while it ran, and has ended by the time it is opened.
#[test]
fn a_detail_read_ahead_before_the_end_is_read_once_more() {
    let mut window = Window::open(key(), the_call());
    window.entry(json!({"detail": true, "record": {"outcome": "held"}}));
    for (read, reply) in [
        (views(), v1("02-views")),
        (page(), v2("13-template-page")),
        (detail(), v1("11-detail")),
    ] {
        assert!(window.display.land_bytes(&read, Ok(&reply[..])).is_empty());
    }
    window.entry(json!({"detail": true, "completion": {"exitCode": 0}}));
    window.opening.read_before(&window.display, detail());
    let again = window.dispatch();
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].read, detail());
    assert!(again[0].refresh);
}

// The held command.

fn key12() -> Key {
    ("opencode2".into(), "ses_head".into())
}
fn ls() -> Call {
    call_of(&v12("01-page-with-call-keys"), "ck_ls")
}
/// `phone-reader-tool-display-v12` published no template for this page, so
/// the page is a test page.
fn page12() -> (String, Vec<u8>) {
    test_page("<TextContent text={view.detail.output ?? \"none\"} />\n")
}
fn views12() -> Read {
    Read::Views(vec![ls().pin], BTreeMap::new())
}
fn views12_reply() -> Vec<u8> {
    let mut views = json_of(&v12("02-views"));
    views["result"]["views"][&ls().pin]["page"] = json!(page12().0);
    bytes(views)
}
fn detail12() -> Read {
    Read::Detail(key12(), "ck_ls".into())
}
fn listed() -> Vec<u8> {
    reply(json!({"detail": {"output": "listed"}}))
}

#[test]
fn a_held_command_is_followed_until_its_completion_and_its_detail() {
    let mut window = Window::open(key12(), ls());
    window.entry_as(&v12("05-records"));
    assert_eq!(window.due(), [views12()]);
    window.landed_cleanly(&views12(), &views12_reply());
    let page = Read::Template(page12().0);
    assert_eq!(window.due(), std::slice::from_ref(&page));
    window.landed_cleanly(&page, &page12().1);
    let record = |window: &Window| window.display.record(&key12(), "ck_ls").unwrap().clone();
    assert_eq!(record(&window).record.unwrap()["outcome"], "held");
    assert!(record(&window).completion.is_none());
    assert!(
        window.can_change(),
        "a held record waits for its completion"
    );

    window.entry_as(&v12("13-records-after-completion"));
    assert_eq!(record(&window).completion.unwrap()["outcome"], "success");
    assert_eq!(window.due(), []);
    window.entry_as(&v12("15-records-after-detail"));
    assert_eq!(window.due(), [detail12()]);
    window.landed_cleanly(&detail12(), &listed());
    assert!(!window.can_change());
    assert_eq!(window.due(), []);
    assert!(window.errors().is_empty());
}

/// How long ago a call finished words a waiting slot, as loading or as not
/// kept; a late record still lands. Chat Views said how long that is with each
/// reply, always the same, and the list doesn't say it.
#[test]
fn the_loading_window_words_a_slot_and_a_late_record_fills_it() {
    let mut window = Window::open(key12(), ls());
    let finished = ls().finished_at_ms.unwrap();
    window.entry(json!({"detail": false}));
    window.due();
    window.landed_cleanly(&views12(), &views12_reply());
    let row = json_of(&v12("04-template.request"));
    let row = Read::Template(row["params"]["digest"].as_str().unwrap().into());
    let template = v12("04-template");
    assert!(window.display.land_bytes(&row, Ok(&template)).is_empty());
    let slot = |window: &Window, now: u64| match window.display.row(&key12(), &ls(), now, "UTC") {
        Display::Rich { slots, .. } => slots.iter().map(|slot| slot.state).collect::<Vec<_>>(),
        plain => panic!("a provider row, not {plain:?}"),
    };
    assert_eq!(slot(&window, finished + 1), [SlotState::Loading]);
    assert_eq!(slot(&window, finished + 5_001), [SlotState::NotKept]);
    window.entry_as(&v12("13-records-after-completion"));
    assert_eq!(slot(&window, finished + 60_000), []);
}

// Failures, absence and old replies.

#[test]
fn failures_never_spin_and_keep_one_error_of_each_kind() {
    let mut window = opened();
    window.entry(ended());
    assert_eq!(window.due(), [detail()]);
    assert_eq!(window.land(&detail(), Err("offline")).len(), 1);
    assert_eq!(window.errors(), ["offline"]);
    assert_eq!(window.due(), [], "a failure asks for nothing");

    // The next change of the entry asks once more.
    window.entry(ended());
    let again = window.dispatch();
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].read, detail());
    let refused = br#"{"code":"unavailable","message":"later","detail":null}"#;
    assert_eq!(window.land(&detail(), Ok(refused)).len(), 1);
    assert_eq!(window.errors().len(), 1);
    window.entry(ended());
    assert_eq!(window.due(), [detail()]);
    window.landed_cleanly(&detail(), &v1("11-detail"));
    assert!(window.errors().is_empty());
    window.entry(ended());
    assert_eq!(window.due(), []);
}

#[test]
fn an_answer_without_a_detail_asks_for_nothing_more_and_a_reply_lands_once() {
    let mut window = opened();
    window.entry(ended());
    let due = window.dispatch();
    window.on_the_way.clear();
    let land = |window: &mut Window, reply: &[u8]| {
        let (read, token) = (&due[0].read, due[0].token);
        let display = &mut window.display;
        window.opening.landed(display, read, token, Ok(reply))
    };
    assert!(land(&mut window, &absent()).is_empty());
    assert_eq!(window.due(), []);
    assert!(land(&mut window, &v1("11-detail")).is_empty());
    let kept = window.display.kept_detail(&key(), CALL);
    assert_eq!(
        kept,
        Some(&Value::Null),
        "the second landing changed nothing"
    );
}

/// A link that drops takes its reads with it. A reply that still arrives
/// from it carries a token no read on its way has, so it can't finish the
/// read the new link sent.
#[test]
fn a_reply_from_a_dropped_link_cannot_finish_the_new_read() {
    let mut window = opened();
    window.entry(ended());
    let old = window.dispatch();
    window.on_the_way.clear();
    window.opening.relinked();
    let new = window.dispatch();
    assert_eq!(new.len(), 1, "it is asked again on the new link");
    assert_eq!((&new[0].read, new[0].refresh), (&detail(), true));
    assert_ne!(new[0].token, old[0].token);
    let errors = window.opening.landed(
        &mut window.display,
        &old[0].read,
        old[0].token,
        Ok(&v1("11-detail")),
    );
    assert!(errors.is_empty());
    assert_eq!(window.display.kept_detail(&key(), CALL), None);
    assert_eq!(window.due(), [], "the new read is still on its way");
    window.landed_cleanly(&detail(), &v1("11-detail"));
    assert_eq!(window.due(), []);

    // First reads lost with their link are sent again as first reads.
    let mut window = Window::open(key(), the_call());
    window.entry(ended());
    window.due();
    window.landed_cleanly(&views(), &v1("02-views"));
    assert_eq!(window.due(), [page(), detail()]);
    window.on_the_way.clear();
    window.opening.relinked();
    let again = window.dispatch();
    let reads: Vec<_> = again.iter().map(|due| (&due.read, due.refresh)).collect();
    assert_eq!(reads, [(&page(), false), (&detail(), false)]);
}

// Opening and coming back.

#[test]
fn reconnect_during_reentry_still_checks_the_view_past_the_cache() {
    let mut window = opened();
    window.opening.reentered();
    let before = window.dispatch();
    assert_eq!(before.len(), 1);
    assert_eq!((&before[0].read, before[0].uncached), (&held_views(), true));
    window.on_the_way.clear();
    window.opening.relinked();
    let next = window.dispatch();
    assert_eq!(next.len(), 1);
    assert_eq!(next[0].read, before[0].read);
    assert_ne!(next[0].token, before[0].token);
    assert!(
        next[0].uncached,
        "the dropped link never validated the cached view"
    );
}

/// A template written for a catalog this build does not draw. Reading it
/// again can only bring the same bytes.
fn unsupported_page() -> (String, Vec<u8>) {
    let document = json!({
        "schema": "occipital.template/1", "profile": "tool_page", "executionDialect": "1.0",
        "catalog": {"version": "0.0", "digest": "sha256:00"},
        "reads": [], "source": "<TextContent text=\"older\" />\n",
    });
    (
        template_digest(&document),
        reply(json!({ "template": document })),
    )
}

#[test]
fn a_return_asks_once_more_only_for_a_template_still_missing() {
    let held = held_views();
    let nothing_new = reply(json!({"views": {}}));
    let mut window = Window::open(key(), the_call());
    assert_eq!(window.due(), [views()]);
    window.landed_cleanly(&views(), &v1("02-views"));
    assert_eq!(window.due(), [page()]);
    window.land(&page(), Err("offline"));
    assert!(!window.can_change());
    assert_eq!(window.due(), []);

    // The one more read fails: nothing asks again until the next return.
    window.opening.reentered();
    assert_eq!(window.due(), [held.clone(), page()]);
    window.land(&page(), Err("still offline"));
    window.landed_cleanly(&held, &nothing_new);
    assert_eq!(window.due(), []);

    // A link that drops the reads of the next return hands all of them on.
    window.opening.reentered();
    assert_eq!(window.due(), [held.clone(), page()]);
    window.on_the_way.clear();
    window.opening.relinked();
    let again = window.dispatch();
    let reads: Vec<_> = again.iter().map(|due| (&due.read, due.uncached)).collect();
    assert_eq!(reads, [(&held, true), (&page(), false)]);
    window.landed_cleanly(&page(), &v2("13-template-page"));
    window.landed_cleanly(&held, &nothing_new);
    assert!(window.can_change());
    assert_eq!(window.due(), []);

    // Held now: a return reads no template.
    window.opening.reentered();
    assert_eq!(window.due(), std::slice::from_ref(&held));

    // A template this build does not draw is never asked for again.
    let (digest, unsupported) = unsupported_page();
    let mut views_reply = json_of(&v1("02-views"));
    views_reply["result"]["views"][&the_call().pin]["page"] = json!(digest);
    let template = Read::Template(digest.clone());
    let mut window = Window::open(key(), the_call());
    assert_eq!(window.due(), [views()]);
    window.landed_cleanly(&views(), &bytes(views_reply));
    assert_eq!(window.due(), std::slice::from_ref(&template));
    assert_eq!(window.land(&template, Ok(&unsupported)).len(), 1);
    assert!(window.display.unsupported_template(&digest));
    window.opening.reentered();
    assert_eq!(window.due(), [held]);
}

#[test]
fn a_return_reads_a_detail_again_only_while_it_isnt_final() {
    let mut window = opened();
    window.entry(json!({"detail": true, "record": {"outcome": "held"}}));
    assert_eq!(window.due(), [detail()]);
    window.landed_cleanly(&detail(), &v1("11-detail"));
    window.opening.reentered();
    assert_eq!(window.due(), [held_views(), detail()]);
    window.landed_cleanly(&held_views(), &reply(json!({"views": {}})));
    window.landed_cleanly(&detail(), &v1("11-detail"));
    window.entry(json!({"detail": true, "completion": {"exitCode": 0}}));
    assert_eq!(window.due(), [detail()]);
    window.landed_cleanly(&detail(), &v1("11-detail"));
    window.opening.reentered();
    assert_eq!(window.due(), [held_views()]);
    window.landed_cleanly(&held_views(), &reply(json!({"views": {}})));

    // An ordinary open of the final call asks for nothing at all.
    let mut again = Opening::new(key(), the_call());
    assert_eq!(again.due(&mut window.display), []);
    assert!(!again.reading(&window.display));
    assert!(!again.can_change(&window.display));
}

mod resumed;
