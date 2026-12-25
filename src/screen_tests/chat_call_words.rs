//! An open chat's stretch lines worded from their calls' views and records,
//! read by the chat itself with no call dialog open: Chat Views' recorded
//! `phone-reader-basal-tool-views-v2` set (Automations' `flow` and
//! `codemode` calls), served by a recorder standing in for the daemon.

use rune::Runtime;
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use super::paired_reads::{Paired, drawn, window_with_recorder};
use crate::chat::levels::Level;
use crate::source::reach::fake::Recorder;
use crate::state::{App, FIRST};
use crate::views::Component;

const PAGE: &str = "session.transcript_page";
const TRANSCRIPT_WATCH: &str = "session.transcript_watch";
const VIEWS: &str = "display.views";
const RECORDS: &str = "session.tool_records";
const RECORDS_WATCH: &str = "session.tool_records_watch";

const FLOW_PIN: &str =
    "tp1:flow:0495edd026837798a2a042d0fc3f21fe556edae807c90a12ed910ab48ee26162:1";
const PROGRAM_PIN: &str =
    "tp1:codemode:30a862f90a3a50d71e4d33f7c96a5b171bce128bc6a864f0ca68b117e220119e:1";
const KEYS: [&str; 5] = [
    "flow-list",
    "flow-enable",
    "program-failed",
    "program-ok",
    "program-held",
];

macro_rules! basal {
    ($file:literal) => {
        &include_bytes!(concat!(
            "../../fixtures/phone-reader-basal-tool-views-v2/",
            $file
        ))[..]
    };
}

/// The recorded records answer without `flow-enable`'s: its record hasn't
/// been written yet.
fn records_before_enable() -> Vec<u8> {
    let mut records: Value = serde_json::from_slice(basal!("03-records.json")).unwrap();
    records["result"]["calls"]
        .as_object_mut()
        .unwrap()
        .remove("flow-enable");
    serde_json::to_vec(&records).unwrap()
}

/// The design sample's focused Alfonso alone in a chat pane at `level`, its
/// chat answered with the recorded page, views and `records`; `more` sets
/// the recorder up further. Returns the chat's transcript watch, kept open,
/// and its records watch.
fn window(
    level: Level,
    records: Vec<u8>,
    more: impl FnOnce(&Recorder),
) -> (Paired, UnboundedSender<Vec<u8>>, UnboundedSender<Vec<u8>>) {
    let mut watches = None;
    let w = window_with_recorder(|s, agent, here| {
        s.show_pane_alone(agent.to_owned(), Component::Chat);
        s.chats.remove(agent);
        s.chat_pick(FIRST, agent, level);
        here.reply(PAGE, basal!("01-page.json").to_vec())
            .reply(VIEWS, basal!("02-views.json").to_vec())
            .reply(RECORDS, records)
            .events("session.display_watch", Vec::new())
            .events("session.notices_watch", Vec::new());
        more(here);
        watches = Some((
            here.live_events(TRANSCRIPT_WATCH),
            here.live_events(RECORDS_WATCH),
        ));
    });
    let (transcript, records) = watches.unwrap();
    (w, transcript, records)
}

/// Whether a stretch line reads exactly `words`.
fn line_reads(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|node| !node.exiting && node.text.as_deref() == Some(words))
}

/// The parameters of each read of `method` sent so far, in order.
fn sent(w: &Paired, method: &str) -> Vec<Value> {
    w.here
        .asked()
        .into_iter()
        .filter(|asked| asked.method == method && !asked.watch)
        .map(|asked| asked.params)
        .collect()
}

fn sorted(values: &Value) -> Vec<String> {
    let mut values: Vec<String> = values
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap().to_owned())
        .collect();
    values.sort();
    values
}

/// Runs polls and frames with nothing new to read, as a chat at rest does.
fn rest(w: &mut Paired) {
    let agent = w.agent.clone();
    for _ in 0..6 {
        w.rt.update(|s, _| s.sync_home_chat_for_test(&agent));
        w.idle();
    }
}

#[test]
fn a_chat_with_no_dialog_words_its_automations_calls_once_views_and_records_arrive() {
    let mut resume = None;
    let (mut w, _transcript, _records) = window(
        Level::Activity,
        basal!("03-records.json").to_vec(),
        |here| resume = Some(here.pause_reply(VIEWS)),
    );
    // Until the views answer, the app's own words: Activity shows the
    // flows, as Other tools, and the programs.
    w.until("the line in the app's own words", |rt| {
        line_reads(rt, "Set 2 timers, Ran 3 programs")
    });
    let here = w.here.clone();
    w.until("the views asked for", move |_| {
        here.asked().iter().any(|asked| asked.method == VIEWS)
    });
    assert!(
        sent(&w, RECORDS).is_empty(),
        "no record is read before its view"
    );
    resume.unwrap().send(()).unwrap();
    // Once the views and records answer, the library's: the flow listed is
    // housekeeping, which Activity hides, and the one enabled changed it.
    w.until("the line in the library's words", |rt| {
        line_reads(rt, "Changed 1 flow, Ran 3 programs")
    });
    assert!(!drawn(&w.rt, "Set 2 timers"));
    // One views read for both pins the line's calls name, and one records
    // read for every call in it whose view serves a summary.
    let views = sent(&w, VIEWS);
    assert_eq!(views.len(), 1, "{views:?}");
    let mut pins = vec![FLOW_PIN.to_owned(), PROGRAM_PIN.to_owned()];
    pins.sort();
    assert_eq!(sorted(&views[0]["pins"]), pins);
    let records = sent(&w, RECORDS);
    assert_eq!(records.len(), 1, "{records:?}");
    let mut keys = KEYS.map(str::to_owned).to_vec();
    keys.sort();
    assert_eq!(sorted(&records[0]["callKeys"]), keys);
    // Every call has its final record: nothing is read again, and the
    // chat's records watch is never asked for.
    rest(&mut w);
    assert_eq!(sent(&w, VIEWS).len(), 1);
    assert_eq!(sent(&w, RECORDS).len(), 1);
    assert!(!w.here.watching_method(RECORDS_WATCH));
    assert!(line_reads(&w.rt, "Changed 1 flow, Ran 3 programs"));
}

#[test]
fn a_record_the_watch_names_rewords_the_line_once() {
    let (mut w, _transcript, watch) = window(Level::Activity, records_before_enable(), |_| {});
    // The flow enabled has no record yet: the library has only its tool's
    // name for it.
    w.until("the enable worded by its tool", |rt| {
        line_reads(rt, "Used flow, Ran 3 programs")
    });
    let here = w.here.clone();
    w.until("the records watch open", move |_| {
        here.watching_method(RECORDS_WATCH)
    });
    rest(&mut w);
    assert_eq!(
        sent(&w, RECORDS).len(),
        1,
        "a running call isn't read again by itself"
    );
    // Its record is written and the watch names it.
    w.here
        .replace_reply_when(RECORDS, json!({}), basal!("03-records.json"));
    watch
        .send(serde_json::to_vec(&json!({"callKeys": ["flow-enable"]})).unwrap())
        .unwrap();
    w.until("the enable worded by its record", |rt| {
        line_reads(rt, "Changed 1 flow, Ran 3 programs")
    });
    let records = sent(&w, RECORDS);
    assert_eq!(records.len(), 2, "{records:?}");
    assert_eq!(records[1]["callKeys"], json!(["flow-enable"]));
    rest(&mut w);
    assert_eq!(sent(&w, RECORDS).len(), 2, "the record landed once");
    assert_eq!(sent(&w, VIEWS).len(), 1);
}

#[test]
fn a_chat_whose_lines_are_out_of_sight_or_whose_window_only_looks_reads_nothing() {
    let (mut w, _transcript, _records) = window(
        Level::Conversation,
        basal!("03-records.json").to_vec(),
        |_| {},
    );
    let agent = w.agent.clone();
    // Conversation shows no stretch: no line is in sight to word.
    w.until("the person's words", |rt| drawn(rt, "Run the checks."));
    rest(&mut w);
    assert!(sent(&w, VIEWS).is_empty());
    assert!(sent(&w, RECORDS).is_empty());
    // A window that only looks shows the line, but its calls' views and
    // records are never read for it.
    w.rt.update(|s, _| {
        s.windows.get_mut(FIRST).gate.look_only();
        s.chat_pick(FIRST, &agent, Level::Activity);
    });
    w.until("the line in the app's own words", |rt| {
        line_reads(rt, "Set 2 timers, Ran 3 programs")
    });
    rest(&mut w);
    assert!(sent(&w, VIEWS).is_empty());
    assert!(sent(&w, RECORDS).is_empty());
    assert!(line_reads(&w.rt, "Set 2 timers, Ran 3 programs"));
}
