//! Every read an opened call's page sends, counted exactly: each step names
//! the whole list of reads due, so a read sent twice shows up as one too
//! many. The replies and notices are Chat Views' recorded ones, each set a
//! folder of the repository's `fixtures/` with a README of its cases:
//! `phone-reader-tool-live-v1` (a command as it runs, with its published
//! page in `phone-reader-tool-live-v2`), `phone-reader-tool-display-v12` (a
//! held command and a watch that names only calls and pins) and
//! `phone-reader-tool-versions-v6` (a view that grows). A case none of them
//! recorded is built in their shape.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::*;
use crate::wire::tool_display::{
    Display, Record, SlotState, WatchPlan, live_frame, live_watch_plan, template_digest,
};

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
fn v6(name: &str) -> Vec<u8> {
    fixture("phone-reader-tool-versions-v6", name)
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
    crate::wire::transcript::page(page)
        .unwrap()
        .messages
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

    fn frame(&mut self, frame: &[u8]) {
        let frame = live_frame(frame).unwrap();
        self.opening.notice(&self.display, &frame);
    }

    fn listening(&self) -> bool {
        self.opening.listening(&self.display)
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
fn records() -> Read {
    Read::Records(key(), vec![CALL.into()])
}
fn detail() -> Read {
    Read::Detail(key(), CALL.into())
}
fn page() -> Read {
    let views = json_of(&v1("02-views"));
    Read::Template(
        views["result"]["views"][&the_call().pin]["page"]
            .as_str()
            .unwrap()
            .into(),
    )
}
fn live_notice(call: &str, seq: i64) -> Vec<u8> {
    bytes(json!({ "callKey": call, "liveSeq": seq }))
}
fn live_seq(window: &Window) -> Option<u64> {
    window
        .display
        .kept_live(&key(), CALL)
        .and_then(|live| live["seq"].as_u64())
}

/// The recorded command's page opened in a window, with its first reads
/// answered: the start record, and the live output at seq 2.
fn opened() -> Window {
    let mut window = Window::open(key(), the_call());
    assert_eq!(window.due(), [views()]);
    window.landed_cleanly(&views(), &v1("02-views"));
    assert_eq!(window.due(), [page(), records(), detail()]);
    window.landed_cleanly(&page(), &v2("13-template-page"));
    window.landed_cleanly(&records(), &v1("05-records-running"));
    window.landed_cleanly(&detail(), &v1("07-detail-live"));
    assert_eq!(window.due(), []);
    window
}

#[test]
fn the_recorded_command_is_read_once_for_each_notice_until_it_is_final() {
    let (start, record, ended) = (
        v1("04-watch-start"),
        v1("08-watch-record"),
        v1("10-watch-detail"),
    );
    assert!(
        start == record && record == ended,
        "three notices with the same bytes"
    );

    let mut window = Window::open(key(), the_call());
    let first = window.dispatch();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].read, views());
    assert!(!first[0].refresh && !first[0].uncached);
    assert!(!window.listening(), "nothing is known of the view yet");
    window.landed_cleanly(&views(), &v1("02-views"));
    // The watch opens before the page's first reads are sent: they answer
    // its catch-up.
    window.frame(&v1("03-watch-open"));
    let first = window.dispatch();
    assert_eq!(
        first.iter().map(|due| &due.read).collect::<Vec<_>>(),
        [&page(), &records(), &detail()]
    );
    assert!(first.iter().all(|due| !due.refresh && !due.uncached));
    assert!(!window.listening(), "the page template is not held yet");
    window.landed_cleanly(&page(), &v2("13-template-page"));
    assert!(window.listening());
    window.landed_cleanly(&records(), &v1("05-records-running"));
    window.landed_cleanly(&detail(), &v1("07-detail-live"));
    assert_eq!(window.due(), []);

    // Each notice naming the call, after the reads it could ride on went
    // out, is read again, however alike their bytes.
    window.frame(&start);
    let again = window.dispatch();
    assert_eq!(
        again.iter().map(|due| &due.read).collect::<Vec<_>>(),
        [&records(), &detail()]
    );
    assert!(again.iter().all(|due| due.refresh && !due.uncached));
    window.landed_cleanly(&records(), &v1("05-records-running"));
    window.landed_cleanly(&detail(), &v1("07-detail-live"));
    window.frame(&v1("06-watch-live"));
    assert_eq!(window.due(), [], "seq 2 is held already");

    window.frame(&record);
    assert_eq!(window.due(), [records(), detail()]);
    window.landed_cleanly(&records(), &v1("09-records-ended"));
    window.landed_cleanly(&detail(), &v1("07-detail-live"));
    assert!(window.listening(), "the record alone is not final");

    window.frame(&ended);
    assert_eq!(window.due(), [records(), detail()]);
    window.landed_cleanly(&records(), &v1("09-records-ended"));
    window.landed_cleanly(&detail(), &v1("11-detail"));
    assert!(!window.listening(), "the record and the final detail");
    assert_eq!(window.due(), []);
    window.frame(&live_notice(CALL, 3));
    assert_eq!(window.due(), [], "live output after the final detail");
    assert!(window.errors().is_empty());
}

#[test]
fn a_notice_while_a_read_is_on_its_way_asks_for_exactly_one_more() {
    let mut window = opened();
    window.frame(&v1("04-watch-start"));
    assert_eq!(window.due(), [records(), detail()]);
    for frame in [
        v1("08-watch-record"),
        v1("10-watch-detail"),
        v1("03-watch-open"),
        live_notice(CALL, 3),
        live_notice(CALL, 4),
    ] {
        window.frame(&frame);
        assert_eq!(window.due(), [], "one read of each kind at a time");
    }
    // Even a failed read is followed by the one its notices asked for.
    let errors = window.land(&records(), Err("offline"));
    assert_eq!(errors.len(), 1);
    assert_eq!(window.due(), [records()]);
    window.landed_cleanly(&detail(), &v1("07-detail-live"));
    assert_eq!(window.due(), [detail()]);
    window.landed_cleanly(&records(), &v1("09-records-ended"));
    window.landed_cleanly(&detail(), &v1("07-detail-live"));
    assert_eq!(window.due(), [], "and no more");
}

#[test]
fn notices_before_a_read_is_sent_are_answered_by_it() {
    let mut window = Window::open(key(), the_call());
    assert_eq!(window.due(), [views()]);
    for frame in [
        v1("03-watch-open"),
        v1("04-watch-start"),
        v1("06-watch-live"),
        v1("08-watch-record"),
    ] {
        window.frame(&frame);
    }
    assert_eq!(window.due(), [], "the view is still being read");
    window.landed_cleanly(&views(), &v1("02-views"));
    assert_eq!(window.due(), [page(), records(), detail()]);
    window.landed_cleanly(&page(), &v2("13-template-page"));
    window.landed_cleanly(&records(), &v1("05-records-running"));
    window.landed_cleanly(&detail(), &v1("07-detail-live"));
    assert_eq!(window.due(), []);
    window.frame(&v1("06-watch-live"));
    assert_eq!(window.due(), [], "seq 2 was asked for and is held");
}

#[test]
fn reads_made_before_the_opening_are_not_handed_out_again() {
    // What the window read while the call was read ahead, before an
    // opening took the page over: the view and the page, and records and
    // detail reads that failed or are still on their way.
    let mut window = Window::open(key(), the_call());
    for (read, reply) in [(views(), v1("02-views")), (page(), v2("13-template-page"))] {
        assert!(window.display.land_bytes(&read, Ok(&reply[..])).is_empty());
        window.opening.read_before(read);
    }
    window.opening.read_before(records());
    window.opening.read_before(detail());
    assert_eq!(window.due(), [], "each was asked for once already");
    assert!(!window.opening.reading(&window.display));
    // A notice still asks for what it names, as a refresh.
    window.frame(&v1("04-watch-start"));
    let again = window.dispatch();
    assert_eq!(
        again.iter().map(|due| &due.read).collect::<Vec<_>>(),
        [&records(), &detail()]
    );
    assert!(again.iter().all(|due| due.refresh));
}

#[test]
fn a_live_notice_asks_only_for_the_detail_and_only_above_the_mark() {
    let mut window = opened();
    assert_eq!(live_seq(&window), Some(2));
    for frame in [
        live_notice(CALL, 1),
        live_notice(CALL, 2),
        live_notice("ck_other", 9),
        live_notice(CALL, -3),
        bytes(json!({"callKey": CALL, "liveSeq": 7.5})),
        bytes(json!({"callKey": CALL, "liveSeq": "8"})),
        bytes(json!({"callKeys": [CALL], "callKey": CALL, "liveSeq": 9})),
        bytes(json!({"callKeys": ["ck_other"]})),
    ] {
        window.frame(&frame);
        assert_eq!(window.due(), [], "{}", String::from_utf8_lossy(&frame));
    }

    window.frame(&live_notice(CALL, 5));
    assert_eq!(window.due(), [detail()], "never the records");
    window.frame(&live_notice(CALL, 5));
    window.frame(&live_notice(CALL, 4));
    // The reply is behind what was asked for: it is taken as the newest
    // snapshot held, and nothing reads again until something new is named.
    window.landed_cleanly(
        &detail(),
        &bytes(json!({"result":{"live":{"output":"three","seq":3}}})),
    );
    assert_eq!(live_seq(&window), Some(3));
    assert_eq!(window.due(), []);
    window.frame(&live_notice(CALL, 5));
    assert_eq!(window.due(), [], "seq 5 was asked for already");

    window.frame(&live_notice(CALL, 6));
    assert_eq!(window.due(), [detail()]);
    // Live output that can't be read keeps the last that could, and asks
    // for nothing.
    window.landed_cleanly(
        &detail(),
        &bytes(json!({"result":{"live":{"output":"x","seq":-6}}})),
    );
    assert_eq!(live_seq(&window), Some(3));
    assert_eq!(window.due(), []);
    window.frame(&live_notice(CALL, 6));
    assert_eq!(window.due(), []);

    // Snapshots that land out of order keep the newest.
    window.frame(&live_notice(CALL, 8));
    assert_eq!(window.due(), [detail()]);
    window.frame(&live_notice(CALL, 9));
    window.landed_cleanly(
        &detail(),
        &bytes(json!({"result":{"live":{"output":"nine","seq":9}}})),
    );
    assert_eq!(window.due(), [detail()], "seq 9 came while seq 8 was read");
    window.landed_cleanly(
        &detail(),
        &bytes(json!({"result":{"live":{"output":"eight","seq":8}}})),
    );
    assert_eq!(live_seq(&window), Some(9));
    assert_eq!(window.due(), []);
}

// The held command, on a watch that names only calls and pins, as one
// from before live output does.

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
fn records12() -> Read {
    Read::Records(key12(), vec!["ck_ls".into()])
}
fn detail12() -> Read {
    Read::Detail(key12(), "ck_ls".into())
}
fn absent() -> Vec<u8> {
    reply(json!({}))
}
fn listed() -> Vec<u8> {
    reply(json!({"detail": {"output": "listed"}}))
}

/// The held command's page opened, its first reads answered: the held
/// record, and no detail yet.
fn opened12() -> Window {
    let mut window = Window::open(key12(), ls());
    assert_eq!(window.due(), [views12()]);
    window.landed_cleanly(&views12(), &views12_reply());
    let page = Read::Template(page12().0);
    assert_eq!(window.due(), [page.clone(), records12(), detail12()]);
    window.landed_cleanly(&page, &page12().1);
    window.landed_cleanly(&records12(), &v12("05-records"));
    window.landed_cleanly(&detail12(), &absent());
    window
}

fn held_record(window: &Window) -> Record {
    window.display.record(&key12(), "ck_ls").unwrap().clone()
}

#[test]
fn a_held_command_is_followed_until_its_completion_and_its_detail() {
    let mut window = opened12();
    let first = held_record(&window);
    assert_eq!(first.record.as_ref().unwrap()["outcome"], "held");
    assert!(first.completion.is_none());
    assert!(window.listening(), "a held record waits for its completion");
    assert_eq!(window.due(), [], "an absent detail is never asked again");

    window.frame(&v12("07-records-watch-open"));
    assert_eq!(window.due(), [records12(), detail12()]);
    window.landed_cleanly(&records12(), &v12("05-records"));
    window.landed_cleanly(&detail12(), &absent());
    window.frame(&v12("08-records-watch-hint"));
    assert_eq!(window.due(), [], "another call");

    window.frame(&v12("12-records-watch-completion"));
    assert_eq!(window.due(), [records12(), detail12()]);
    window.landed_cleanly(&records12(), &v12("13-records-after-completion"));
    window.landed_cleanly(&detail12(), &absent());
    let completed = held_record(&window);
    assert_eq!(completed.record, first.record);
    assert_eq!(completed.completion.as_ref().unwrap()["outcome"], "success");
    assert!(window.listening(), "the detail is not final yet");
    assert_eq!(window.due(), []);

    // The record and its completion are held, so the next notice reads
    // only the detail.
    window.frame(&v12("14-records-watch-detail"));
    assert_eq!(window.due(), [detail12()]);
    window.landed_cleanly(&detail12(), &listed());
    assert!(!window.listening());
    window.frame(&v12("14-records-watch-detail"));
    window.frame(&v12("07-records-watch-open"));
    assert_eq!(window.due(), [], "everything the page reads is final");

    // A pins notice reads the view again, bounded by the revision held.
    // Unchanged, it asks for no template and no records.
    window.frame(&v12("09-records-watch-pins"));
    let held_view = Read::Views(vec![ls().pin], BTreeMap::from([(ls().pin, 1)]));
    assert_eq!(window.due(), std::slice::from_ref(&held_view));
    window.landed_cleanly(&held_view, &v12("03-views-held"));
    assert_eq!(window.due(), []);

    // A view that grows has the records read once more, final as they are.
    window.frame(&v12("09-records-watch-pins"));
    assert_eq!(window.due(), std::slice::from_ref(&held_view));
    let mut grown = json_of(&views12_reply());
    grown["result"]["views"][&ls().pin]["templateRevision"] = json!(2);
    window.landed_cleanly(&held_view, &bytes(grown));
    assert_eq!(
        window.due(),
        [records12()],
        "no template: the page is the same"
    );
    window.landed_cleanly(&records12(), &v12("15-records-after-detail"));
    assert_eq!(held_record(&window).completion, completed.completion);
    assert!(!window.listening());
    assert_eq!(window.due(), []);
    assert!(window.errors().is_empty());
}

#[test]
fn a_detail_the_records_announce_is_read_once() {
    let mut window = Window::open(key12(), ls());
    assert_eq!(window.due(), [views12()]);
    window.landed_cleanly(&views12(), &views12_reply());
    let page = Read::Template(page12().0);
    assert_eq!(window.due(), [page.clone(), records12(), detail12()]);
    window.landed_cleanly(&page, &page12().1);
    // The detail read answered before the detail was stored; the records
    // read after.
    window.landed_cleanly(&detail12(), &absent());
    window.landed_cleanly(&records12(), &v12("15-records-after-detail"));
    assert!(window.listening(), "the detail is announced, not held");
    assert_eq!(window.due(), [detail12()]);
    window.landed_cleanly(&detail12(), &listed());
    assert!(!window.listening());
    assert_eq!(window.due(), []);

    // The other order: the records announce the detail while the detail
    // read is on its way, and the reply is the final detail.
    let mut window = Window::open(key12(), ls());
    window.due();
    window.landed_cleanly(&views12(), &views12_reply());
    window.due();
    window.landed_cleanly(&page, &page12().1);
    window.landed_cleanly(&records12(), &v12("15-records-after-detail"));
    window.landed_cleanly(&detail12(), &listed());
    assert_eq!(window.due(), [], "the final detail answered it");

    // The same, but the detail read on its way was served before the
    // detail was stored: it is read once more.
    let mut window = Window::open(key12(), ls());
    window.due();
    window.landed_cleanly(&views12(), &views12_reply());
    window.due();
    window.landed_cleanly(&page, &page12().1);
    window.landed_cleanly(&records12(), &v12("15-records-after-detail"));
    window.landed_cleanly(&detail12(), &absent());
    assert_eq!(window.due(), [detail12()]);
    window.landed_cleanly(&detail12(), &listed());
    assert_eq!(window.due(), []);

    // Or it failed: as after any failed read, nothing more is asked for
    // until something new asks.
    let mut window = Window::open(key12(), ls());
    window.due();
    window.landed_cleanly(&views12(), &views12_reply());
    window.due();
    window.landed_cleanly(&page, &page12().1);
    window.landed_cleanly(&records12(), &v12("15-records-after-detail"));
    assert_eq!(window.land(&detail12(), Err("offline")).len(), 1);
    assert_eq!(window.due(), [], "a failed detail read does not spin");
    assert!(window.listening(), "the detail is announced, not held");
}

/// How long ago a call finished words a waiting slot, as loading or as not
/// kept; it never stops the page listening, so a late record still lands.
#[test]
fn the_loading_window_words_a_slot_and_never_ends_the_listening() {
    let mut window = Window::open(key12(), ls());
    let finished = ls().finished_at_ms.unwrap();
    window.due();
    window.landed_cleanly(&views12(), &views12_reply());
    let row = Read::Template(
        json_of(&v12("04-template.request"))["params"]["digest"]
            .as_str()
            .unwrap()
            .into(),
    );
    assert!(
        window
            .display
            .land_bytes(&row, Ok(&v12("04-template")))
            .is_empty()
    );
    let page = Read::Template(page12().0);
    assert_eq!(window.due(), [page.clone(), records12(), detail12()]);
    window.landed_cleanly(&page, &page12().1);
    window.landed_cleanly(
        &records12(),
        &reply(json!({"calls": {}, "loadingWindowMs": 5000})),
    );
    window.landed_cleanly(&detail12(), &absent());
    let slot = |window: &Window, now: u64| match window.display.row(&key12(), &ls(), now, "UTC") {
        Display::Rich { slots, .. } => slots.iter().map(|slot| slot.state).collect::<Vec<_>>(),
        plain => panic!("a provider row, not {plain:?}"),
    };
    assert_eq!(slot(&window, finished + 1), [SlotState::Loading]);
    assert_eq!(slot(&window, finished + 60_000), [SlotState::NotKept]);
    assert!(window.listening());
    assert_eq!(window.due(), [], "and nothing is polled");

    window.frame(&v12("12-records-watch-completion"));
    assert_eq!(window.due(), [records12(), detail12()]);
    window.landed_cleanly(&records12(), &v12("13-records-after-completion"));
    window.landed_cleanly(&detail12(), &listed());
    assert_eq!(slot(&window, finished + 60_000), []);
    assert!(!window.listening());
}

#[test]
fn a_final_detail_before_any_live_output_and_a_command_with_no_final_detail() {
    // The final detail lands first; live output named after it is never read.
    let mut window = Window::open(key(), the_call());
    window.due();
    window.landed_cleanly(&views(), &v1("02-views"));
    assert_eq!(window.due(), [page(), records(), detail()]);
    window.landed_cleanly(&page(), &v2("13-template-page"));
    window.landed_cleanly(&detail(), &v1("11-detail"));
    window.landed_cleanly(&records(), &v1("05-records-running"));
    assert!(window.listening(), "the record is still to come");
    window.frame(&v1("06-watch-live"));
    assert_eq!(window.due(), []);
    window.frame(&v1("08-watch-record"));
    assert_eq!(window.due(), [records()], "the detail is final");
    window.landed_cleanly(&records(), &v1("09-records-ended"));
    assert!(!window.listening());
    assert_eq!(window.display.kept_live(&key(), CALL), None);

    // The command ended without a final detail: its last live output is
    // what the page shows, and the page keeps listening without asking.
    let mut window = opened();
    window.frame(&v1("08-watch-record"));
    assert_eq!(window.due(), [records(), detail()]);
    window.landed_cleanly(&records(), &v1("09-records-ended"));
    window.landed_cleanly(&detail(), &v1("07-detail-live"));
    assert!(window.listening());
    assert_eq!(window.due(), []);
    assert_eq!(live_seq(&window), Some(2));
}

// A view that grows under its pin (`phone-reader-tool-versions-v6`): the
// grown view declares a completion member the first reply was served
// without.

fn test6() -> Call {
    call_of(&v6("01-page"), "ck_test")
}
fn views6() -> Read {
    Read::Views(vec![test6().pin], BTreeMap::new())
}
fn held6() -> Read {
    Read::Views(vec![test6().pin], BTreeMap::from([(test6().pin, 1)]))
}
fn page6() -> Read {
    let views = json_of(&v6("02-views"));
    Read::Template(
        views["result"]["views"][&test6().pin]["page"]
            .as_str()
            .unwrap()
            .into(),
    )
}
fn records6() -> Read {
    Read::Records(key12(), vec!["ck_test".into()])
}
fn detail6() -> Read {
    Read::Detail(key12(), "ck_test".into())
}
fn pins6() -> Vec<u8> {
    bytes(json!({ "pins": [test6().pin] }))
}
/// Whether the held completion carries the member the grown view declares.
fn tail(display: &ToolDisplay) -> Option<bool> {
    display
        .record(&key12(), "ck_test")
        .and_then(|record| record.completion.as_ref())
        .map(|completion| completion.get("tail").is_some())
}
/// The call's page opened with its first records read still on its way.
/// `phone-reader-tool-versions-v6` publishes no template for its page, so
/// that read fails.
fn opened6() -> Window {
    let mut window = Window::open(key12(), test6());
    assert_eq!(window.due(), [views6()]);
    window.landed_cleanly(&views6(), &v6("02-views"));
    assert_eq!(window.due(), [page6(), records6(), detail6()]);
    assert_eq!(window.land(&page6(), Err("not found")).len(), 1);
    window.landed_cleanly(&detail6(), &absent());
    window
}
fn grow(window: &mut Window) {
    window.frame(&pins6());
    assert_eq!(window.due(), [held6()]);
    let (op, params) = held6().request();
    let (_, _, body) = crate::wire::request(op, &params);
    assert_eq!(json_of(&body), json_of(&v6("04-views-grown.request")));
    window.landed_cleanly(&held6(), &v6("04-views-grown"));
}

#[test]
fn a_view_that_grows_reads_the_records_once_more_under_the_new_view() {
    // It grows while the first records read is on its way: that reply
    // lands as served, and one read under the new view follows it.
    let mut window = opened6();
    grow(&mut window);
    assert_eq!(window.due(), [], "one records read at a time");
    window.landed_cleanly(&records6(), &v6("03-records"));
    assert_eq!(tail(&window.display), Some(false));
    assert_eq!(window.due(), [records6()]);
    window.landed_cleanly(&records6(), &v6("05-records-grown"));
    assert_eq!(
        tail(&window.display),
        Some(true),
        "the reply sent before the view grew left the new read to reinterpret it"
    );
    assert_eq!(window.due(), []);

    // It grows after the first reply landed.
    let mut window = opened6();
    window.landed_cleanly(&records6(), &v6("03-records"));
    assert_eq!(window.due(), []);
    grow(&mut window);
    assert_eq!(window.due(), [records6()]);
    window.landed_cleanly(&records6(), &v6("05-records-grown"));
    assert_eq!(tail(&window.display), Some(true));
    assert_eq!(window.due(), []);

    // The read under the new view fails, or leaves the call out: what is
    // held stays, and nothing is asked again until a notice asks.
    let calls_left_out = reply(json!({"calls": {}, "loadingWindowMs": 5000}));
    for left_out in [false, true] {
        let replacement = if left_out {
            Ok(&calls_left_out[..])
        } else {
            Err("offline")
        };
        let mut window = opened6();
        window.landed_cleanly(&records6(), &v6("03-records"));
        grow(&mut window);
        assert_eq!(window.due(), [records6()]);
        window.land(&records6(), replacement);
        assert_eq!(tail(&window.display), Some(false), "left out: {left_out}");
        assert_eq!(window.due(), []);
        window.frame(&bytes(json!({ "callKeys": ["ck_test"] })));
        assert_eq!(window.due(), [records6(), detail6()]);
        window.landed_cleanly(&records6(), &v6("05-records-grown"));
        window.landed_cleanly(&detail6(), &absent());
        assert_eq!(tail(&window.display), Some(true), "left out: {left_out}");
    }

    // An answer at an older revision than the one held is ignored, and
    // asks for no records.
    let mut window = opened6();
    window.landed_cleanly(&records6(), &v6("03-records"));
    grow(&mut window);
    assert_eq!(window.due(), [records6()]);
    window.landed_cleanly(&records6(), &v6("05-records-grown"));
    window.frame(&pins6());
    let held = Read::Views(vec![test6().pin], BTreeMap::from([(test6().pin, 2)]));
    assert_eq!(window.due(), std::slice::from_ref(&held));
    window.landed_cleanly(&held, &v6("02-views"));
    assert_eq!(window.due(), []);
}

/// Replies to records reads sent before and after the view grew, landing in
/// either order: only the one sent after may reinterpret the held members,
/// and the other never takes them back.
#[test]
fn only_a_reply_sent_under_the_new_view_reinterprets_what_is_held() {
    for newer_first in [false, true] {
        let mut window = opened6();
        let older = window.on_the_way.remove(0);
        assert_eq!(older.read, records6());
        grow(&mut window);
        let newer = window.display.sending();
        let land = |display: &mut ToolDisplay, sent: Sent, name: &str| {
            assert!(
                display
                    .land_sent(&records6(), sent, Ok(&v6(name)))
                    .is_empty()
            );
        };
        if newer_first {
            land(&mut window.display, newer, "05-records-grown");
            land(&mut window.display, older.token, "03-records");
        } else {
            land(&mut window.display, older.token, "03-records");
            land(&mut window.display, newer, "05-records-grown");
        }
        assert_eq!(
            tail(&window.display),
            Some(true),
            "newer first: {newer_first}"
        );
    }
}

#[test]
fn a_view_that_grows_never_brings_a_start_back_over_the_record() {
    let mut window = opened();
    window.frame(&v1("08-watch-record"));
    assert_eq!(window.due(), [records(), detail()]);
    window.landed_cleanly(&records(), &v1("09-records-ended"));
    window.landed_cleanly(&detail(), &v1("07-detail-live"));
    window.frame(&bytes(json!({ "pins": [the_call().pin] })));
    let held = Read::Views(vec![the_call().pin], BTreeMap::from([(the_call().pin, 1)]));
    assert_eq!(window.due(), std::slice::from_ref(&held));
    let mut grown = json_of(&v1("02-views"));
    grown["result"]["views"][&the_call().pin]["templateRevision"] = json!(2);
    window.landed_cleanly(&held, &bytes(grown));
    assert_eq!(
        window.due(),
        [records()],
        "read again though the record is held"
    );
    window.landed_cleanly(&records(), &v1("05-records-running"));
    let record = window.display.record(&key(), CALL).unwrap();
    assert_eq!(record.record.as_ref().unwrap()["exitCode"], 0);
    assert_eq!(window.display.kept_start(&key(), CALL), None);
    assert_eq!(window.due(), []);
}

// Failures, absence, wrong answers and old replies.

#[test]
fn failures_never_spin_and_keep_one_error_of_each_kind() {
    let mut window = opened();
    window.frame(&v1("04-watch-start"));
    assert_eq!(window.due(), [records(), detail()]);
    assert_eq!(window.land(&records(), Err("offline")).len(), 1);
    let refused = br#"{"code":"unavailable","message":"later","detail":null}"#;
    assert_eq!(window.land(&detail(), Ok(refused)).len(), 1);
    assert_eq!(window.errors().len(), 2);
    assert_eq!(window.errors()[0], "offline");
    assert_eq!(window.due(), [], "a failure asks for nothing");

    window.frame(&v1("08-watch-record"));
    assert_eq!(window.due(), [records(), detail()]);
    window.land(&records(), Err("still offline"));
    window.landed_cleanly(&detail(), &v1("07-detail-live"));
    assert_eq!(
        window.errors(),
        ["still offline"],
        "one error of each kind, and the detail's is gone"
    );
    assert_eq!(window.due(), []);

    window.frame(&v1("10-watch-detail"));
    assert_eq!(window.due(), [records(), detail()]);
    window.landed_cleanly(&records(), &v1("09-records-ended"));
    window.landed_cleanly(&detail(), &v1("11-detail"));
    assert!(window.errors().is_empty());
    assert_eq!(window.due(), []);
}

#[test]
fn wrong_absent_and_conflicting_answers_ask_for_nothing_more() {
    let mut window = opened();
    window.frame(&v1("08-watch-record"));
    assert_eq!(window.due(), [records(), detail()]);
    // A reply about another call only: the call is absent from it.
    window.landed_cleanly(
        &records(),
        &reply(json!({"calls": {"ck_other": {"detail": true, "record": {"exitCode": 1}}}, "loadingWindowMs": 5000})),
    );
    window.landed_cleanly(&detail(), &absent());
    assert_eq!(window.display.record(&key(), "ck_other"), None);
    assert!(
        window
            .display
            .record(&key(), CALL)
            .unwrap()
            .record
            .is_none()
    );
    assert_eq!(
        live_seq(&window),
        Some(2),
        "an absent detail keeps the live output"
    );
    assert_eq!(window.due(), []);

    window.frame(&v1("08-watch-record"));
    assert_eq!(window.due(), [records(), detail()]);
    window.landed_cleanly(&records(), &v1("09-records-ended"));
    window.landed_cleanly(&detail(), &v1("07-detail-live"));
    // A record that differs from the one held is refused whole.
    window.frame(&v1("10-watch-detail"));
    assert_eq!(window.due(), [records(), detail()]);
    window.landed_cleanly(
        &records(),
        &reply(json!({"calls": {CALL: {"detail": true, "record": {"exitCode": 1}}}, "loadingWindowMs": 5000})),
    );
    window.landed_cleanly(&detail(), &v1("07-detail-live"));
    let record = window.display.record(&key(), CALL).unwrap();
    assert_eq!(record.record.as_ref().unwrap()["exitCode"], 0);
    assert!(!record.detail, "the refused snapshot brings nothing");
    assert_eq!(window.due(), []);

    // A reply that lands twice is taken once.
    window.frame(&v1("10-watch-detail"));
    let due = window.dispatch();
    window.on_the_way.clear();
    let sent = due.iter().find(|due| due.read == records()).unwrap();
    let land = |window: &mut Window, result: Result<&[u8], String>| {
        window
            .opening
            .landed(&mut window.display, &sent.read, sent.token, result)
    };
    assert_eq!(land(&mut window, Err("offline".into())).len(), 1);
    assert!(land(&mut window, Ok(&v1("09-records-ended"))).is_empty());
    assert_eq!(
        window.errors(),
        ["offline"],
        "the second landing changed nothing"
    );
    assert_eq!(window.due(), []);
}

/// A link that drops takes its reads with it. A reply that still arrives
/// from it carries a token no read on its way has, so it can't finish the
/// read the new link sent.
#[test]
fn a_reply_from_a_dropped_link_cannot_finish_the_new_read() {
    let mut window = opened();
    window.frame(&v1("08-watch-record"));
    let old = window.dispatch();
    assert_eq!(old.len(), 2);
    window.on_the_way.clear();
    window.opening.relinked();
    let new = window.dispatch();
    assert_eq!(
        new.iter().map(|due| &due.read).collect::<Vec<_>>(),
        [&records(), &detail()],
        "each is asked again on the new link"
    );
    assert!(
        new.iter()
            .zip(&old)
            .all(|(new, old)| new.token != old.token)
    );
    for due in &old {
        let reply = if due.read == records() {
            v1("09-records-ended")
        } else {
            v1("11-detail")
        };
        let errors = window
            .opening
            .landed(&mut window.display, &due.read, due.token, Ok(&reply));
        assert!(errors.is_empty());
    }
    let record = window.display.record(&key(), CALL).unwrap();
    assert!(record.record.is_none(), "the old link's reply is not taken");
    assert_eq!(live_seq(&window), Some(2));
    window.frame(&v1("10-watch-detail"));
    assert_eq!(window.due(), [], "the new reads are still on their way");
    window.landed_cleanly(&records(), &v1("09-records-ended"));
    window.landed_cleanly(&detail(), &v1("07-detail-live"));
    assert_eq!(
        window.due(),
        [records(), detail()],
        "the notice that came meanwhile asks once"
    );

    // A first read lost with its link is sent again as a first read.
    let mut window = Window::open(key(), the_call());
    assert_eq!(window.due(), [views()]);
    window.on_the_way.clear();
    window.opening.relinked();
    let again = window.dispatch();
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].read, views());
    assert!(!again[0].refresh);
}

// Opening, reopening and sharing.

#[test]
fn reconnect_during_reentry_still_checks_the_view_past_the_cache() {
    let mut window = opened();
    window.opening.reentered();
    let before = window.dispatch();
    assert!(matches!(before[0].read, Read::Views(..)) && before[0].uncached);
    window.on_the_way.clear();
    window.opening.relinked();
    let next = window.dispatch();
    assert_eq!(next.len(), 3);
    assert_eq!(next[0].read, before[0].read);
    assert_ne!(next[0].token, before[0].token);
    assert!(
        next[0].uncached,
        "the dropped link never validated the cached view"
    );
}

#[test]
fn reconnect_does_not_consume_the_refresh_required_by_a_new_pin() {
    let mut window = opened6();
    window.landed_cleanly(&records6(), &v6("03-records"));
    assert_eq!(tail(&window.display), Some(false));
    grow(&mut window);
    assert_eq!(window.due(), [records6()]);
    let old = window.on_the_way.pop().unwrap();
    window.opening.relinked();
    assert_eq!(
        window.due(),
        [records6()],
        "need the completion under the new pin"
    );
    window.opening.landed(
        &mut window.display,
        &old.read,
        old.token,
        Ok(&v6("03-records")),
    );
    window.landed_cleanly(&records6(), &v6("05-records-grown"));
    assert_eq!(tail(&window.display), Some(true));
    assert_eq!(window.due(), []);
}

#[test]
fn reentry_after_a_failed_template_read_can_show_the_unchanged_page() {
    let mut window = Window::open(key(), the_call());
    assert_eq!(window.due(), [views()]);
    window.landed_cleanly(&views(), &v1("02-views"));
    assert_eq!(window.due(), [page(), records(), detail()]);
    window.land(&page(), Err("offline"));
    window.landed_cleanly(&records(), &v1("05-records-running"));
    window.landed_cleanly(&detail(), &v1("07-detail-live"));
    assert!(!window.listening());
    assert_eq!(window.due(), []);
    window.opening.reentered();
    let mut retry = window.due();
    let check = retry.iter().find(|r| matches!(r, Read::Views(..))).unwrap();
    window.landed_cleanly(check, &reply(json!({"views": {}})));
    retry.extend(window.due());
    assert_eq!(retry.iter().filter(|r| **r == page()).count(), 1);
    window.landed_cleanly(&page(), &v2("13-template-page"));
    assert!(window.listening());
    assert_eq!(window.due(), []);
}

#[test]
fn a_pin_refresh_for_a_completed_call_is_reissued_on_the_new_connection() {
    let mut window = opened12();
    window.frame(&v12("12-records-watch-completion"));
    assert_eq!(window.due(), [records12(), detail12()]);
    window.landed_cleanly(&records12(), &v12("13-records-after-completion"));
    window.landed_cleanly(&detail12(), &absent());
    let completed = held_record(&window);
    assert!(completed.record.is_some() && completed.completion.is_some());
    window.frame(&v12("09-records-watch-pins"));
    let view = Read::Views(vec![ls().pin], BTreeMap::from([(ls().pin, 1)]));
    assert_eq!(window.due(), std::slice::from_ref(&view));
    let mut grown = json_of(&views12_reply());
    grown["result"]["views"][&ls().pin]["templateRevision"] = json!(2);
    window.landed_cleanly(&view, &bytes(grown));
    assert_eq!(window.due(), [records12()]);
    window.on_the_way.clear();
    window.opening.relinked();
    assert_eq!(
        window.due(),
        [records12()],
        "the new view still needs its records"
    );
    window.landed_cleanly(&records12(), &v12("13-records-after-completion"));
    assert_eq!(window.due(), []);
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
    let held = Read::Views(vec![the_call().pin], BTreeMap::from([(the_call().pin, 1)]));
    let mut window = Window::open(key(), the_call());
    assert_eq!(window.due(), [views()]);
    window.landed_cleanly(&views(), &v1("02-views"));
    assert_eq!(window.due(), [page(), records(), detail()]);
    window.land(&page(), Err("offline"));
    window.landed_cleanly(&records(), &v1("05-records-running"));
    window.landed_cleanly(&detail(), &v1("07-detail-live"));
    assert_eq!(window.due(), []);

    // The one more read fails: nothing asks again until the next return.
    window.opening.reentered();
    assert_eq!(window.due(), [held.clone(), page(), records(), detail()]);
    window.land(&page(), Err("still offline"));
    window.landed_cleanly(&held, &reply(json!({"views": {}})));
    window.landed_cleanly(&records(), &v1("05-records-running"));
    window.landed_cleanly(&detail(), &v1("07-detail-live"));
    assert_eq!(window.due(), []);
    assert!(!window.listening());

    // A link that drops the reads of the next return hands all of them on.
    window.opening.reentered();
    assert_eq!(window.due(), [held.clone(), page(), records(), detail()]);
    window.on_the_way.clear();
    window.opening.relinked();
    let again = window.dispatch();
    assert_eq!(
        again
            .iter()
            .map(|due| (&due.read, due.uncached))
            .collect::<Vec<_>>(),
        [
            (&held, true),
            (&page(), false),
            (&records(), false),
            (&detail(), false)
        ]
    );
    window.landed_cleanly(&page(), &v2("13-template-page"));
    window.landed_cleanly(&held, &reply(json!({"views": {}})));
    window.landed_cleanly(&records(), &v1("05-records-running"));
    window.landed_cleanly(&detail(), &v1("07-detail-live"));
    assert!(window.listening());
    assert_eq!(window.due(), []);

    // Held now: a return reads no template.
    window.opening.reentered();
    assert_eq!(window.due(), [held.clone(), records(), detail()]);

    // A template this build does not draw is never asked for again.
    let (digest, unsupported) = unsupported_page();
    let mut views_reply = json_of(&v1("02-views"));
    views_reply["result"]["views"][&the_call().pin]["page"] = json!(digest);
    let template = Read::Template(digest.clone());
    let mut window = Window::open(key(), the_call());
    assert_eq!(window.due(), [views()]);
    window.landed_cleanly(&views(), &bytes(views_reply));
    assert_eq!(window.due(), [template.clone(), records(), detail()]);
    assert_eq!(window.land(&template, Ok(&unsupported)).len(), 1);
    assert!(window.display.unsupported_template(&digest));
    window.landed_cleanly(&records(), &v1("05-records-running"));
    window.landed_cleanly(&detail(), &v1("07-detail-live"));
    window.opening.reentered();
    assert_eq!(window.due(), [held, records(), detail()]);
}

#[test]
fn a_provisional_selection_that_returns_checks_its_view_past_the_cache() {
    let mut window = opened();
    window.opening.reentered();
    let held = Read::Views(vec![the_call().pin], BTreeMap::from([(the_call().pin, 1)]));
    let due = window.dispatch();
    assert_eq!(
        due.iter()
            .map(|due| (&due.read, due.uncached))
            .collect::<Vec<_>>(),
        [(&held, true), (&records(), false), (&detail(), false)]
    );
    window.landed_cleanly(&held, &reply(json!({"views": {}})));
    window.landed_cleanly(&records(), &v1("09-records-ended"));
    window.landed_cleanly(&detail(), &v1("11-detail"));
    assert_eq!(window.due(), []);

    // An ordinary open of the final call asks for nothing at all.
    let mut again = Opening::new(key(), the_call());
    assert_eq!(again.due(&mut window.display), []);
    assert!(!again.reading(&window.display));
    assert!(!again.listening(&window.display));
}

#[test]
fn a_watch_that_ends_and_opens_again_costs_one_catch_up() {
    let mut window = opened();
    for _ in 0..2 {
        // Each subscription's opening frame asks once; its end asks nothing.
        window.frame(&v1("03-watch-open"));
        assert_eq!(window.due(), [records(), detail()]);
        window.landed_cleanly(&records(), &v1("05-records-running"));
        window.landed_cleanly(&detail(), &v1("07-detail-live"));
        assert_eq!(window.due(), []);
    }
}

#[test]
fn two_windows_on_one_call_share_one_watch_and_read_once_each() {
    let mut windows = [opened(), opened()];
    assert_eq!(
        live_watch_plan(0, &[(1, key()), (2, key())], &[]),
        WatchPlan {
            close: Vec::new(),
            open: vec![key()]
        }
    );
    for window in &mut windows {
        window.frame(&v1("08-watch-record"));
        assert_eq!(window.due(), [records(), detail()]);
        window.landed_cleanly(&records(), &v1("09-records-ended"));
        window.landed_cleanly(&detail(), &v1("11-detail"));
        assert!(!window.listening());
        assert_eq!(window.due(), []);
    }
    let none = WatchPlan {
        close: Vec::new(),
        open: Vec::new(),
    };
    assert_eq!(live_watch_plan(0, &[(2, key())], &[key()]), none);
    assert_eq!(
        live_watch_plan(0, &[], &[key()]),
        WatchPlan {
            close: vec![key()],
            open: Vec::new()
        },
        "no window asks any more"
    );
}

#[test]
fn live_watches_take_what_transcripts_leave_newest_selection_first() {
    let chat = |n: u8| -> Key { ("broca".into(), format!("s{n}")) };
    let demands = [
        (5, chat(1)),
        (9, chat(4)),
        (7, chat(3)),
        (9, chat(2)),
        (3, chat(2)),
    ];
    assert_eq!(
        live_watch_plan(21, &demands, &[]).open,
        [chat(2), chat(4), chat(3)],
        "a tie keeps key order"
    );
    assert_eq!(
        live_watch_plan(23, &demands, &[chat(3), chat(1), chat(5)]),
        WatchPlan {
            close: vec![chat(5), chat(1), chat(3)],
            open: vec![chat(2)]
        },
        "close those asked for by no window, then the oldest selections"
    );
    for transcripts in [24, 30] {
        assert_eq!(
            live_watch_plan(transcripts, &demands, &[chat(2)]),
            WatchPlan {
                close: vec![chat(2)],
                open: Vec::new()
            },
            "{transcripts} transcript watches leave no room"
        );
    }
    // Without room for a watch the page still makes its first reads.
    let mut window = Window::open(key(), the_call());
    assert_eq!(window.due(), [views()]);
}

mod resumed;
