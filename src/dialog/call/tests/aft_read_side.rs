//! Chat Views' recording of AFT's read-side calls, from the bounded transcript
//! page through the views, records and provider templates named by it.

use std::collections::BTreeSet;
use std::path::Path;

use alfonso_core::panes::call_dialog::page;
use alfonso_core::wire::tool_display::{self, Call, Display, PinView, Read, ToolDisplay};
use alfonso_core::wire::transcript::{self, Message, Part};
use serde_json::{Value, json};

use crate::chat::call_row;

use super::{
    Body, Tab, active_mut, has_text, hit, letter, opened, rect_of, selected, settle,
    window_for_chat,
};

mod words;

macro_rules! recording {
    ($name:literal) => {
        include_bytes!(concat!(
            "../../../../fixtures/phone-reader-aft-read-side-v1/",
            $name
        ))
    };
}

// Every call in the page, in order, and the title Desktop draws without a
// provider row template. The extra view pins don't have another call here.
const CASES: [(&str, &str); 32] = [
    ("bash-kill-already-finished", "Stop a background command"),
    ("bash-kill-not-stopped", "Stop a background command"),
    ("bash-kill-stopped", "Stop a background command"),
    ("bash-status-exit-0", "Check a background command"),
    ("bash-status-exit-101", "Check a background command"),
    ("bash-status-not-found", "Check a background command"),
    ("bash-status-running", "Check a background command"),
    ("bash-status-stopped", "Check a background command"),
    ("bash-watch-exit-0", "Wait for a background command"),
    ("bash-watch-still-running", "Wait for a background command"),
    ("bash-watch-timed-out", "Wait for a background command"),
    ("glob-files", "**/*.rs"),
    ("glob-no-files", "**/*.zig"),
    ("grep-matches", "fn "),
    ("grep-no-matches", "never_present_needle"),
    ("outline-file", "display.rs"),
    ("outline-files", "src"),
    ("outline-folder", "src"),
    ("outline-not-found", "missing.rs"),
    ("read-failed", "display.rs"),
    ("read-file", "display.rs"),
    ("read-folder", "src"),
    ("read-issue", "1919"),
    ("read-lines", "display.rs"),
    ("read-not-allowed", "notes.txt"),
    ("read-not-found", "missing.rs"),
    ("read-one-line", "display.rs"),
    ("read-picture", "shot.png"),
    ("read-pull-request", "1966"),
    ("search-no-results", "never_present_needle"),
    ("search-results", "retire"),
    ("zoom-symbols", "Read a symbol"),
];

fn recorded_calls() -> Vec<(Message, Call)> {
    let page = transcript::page(recording!("01-page.json")).unwrap();
    assert!(page.unreadable.is_empty(), "{:?}", page.unreadable);
    let calls: Vec<_> = page
        .messages
        .into_iter()
        .filter_map(|message| {
            let mut tools = message
                .parts
                .iter()
                .filter(|part| matches!(part, Part::Tool { .. }));
            let part = tools.next()?;
            let Part::Tool { tool, .. } = part else {
                unreachable!()
            };
            let call = Call::of(part).expect("the recorded tool part names a pinned call");
            assert!(tools.next().is_none(), "{}", message.message_id);
            assert_eq!(
                call.pin.split(':').nth(1),
                Some(tool.as_str()),
                "{}",
                call.key
            );
            assert!(
                call.key
                    .starts_with(&format!("{}-", tool.replace('_', "-"))),
                "{}",
                call.key
            );
            Some((message, call))
        })
        .collect();
    assert_eq!(
        calls
            .iter()
            .map(|(_, call)| call.key.as_str())
            .collect::<Vec<_>>(),
        CASES.map(|(key, _)| key),
    );
    calls
}

struct Replay {
    chat: transcript::Key,
    views: Read,
    records: Read,
}

impl Replay {
    fn new() -> Self {
        let page: Value = serde_json::from_slice(recording!("01-page.request.json")).unwrap();
        let mut views: Value = serde_json::from_slice(recording!("02-views.request.json")).unwrap();
        let mut records: Value =
            serde_json::from_slice(recording!("03-records.request.json")).unwrap();
        assert_eq!(
            page,
            json!({"method":"session.transcript_page", "params":{"harness":"broca", "limit":100, "session":"alfonso:head"}})
        );
        let chat = ("broca".into(), "alfonso:head".into());
        let pins = serde_json::from_value(views["params"]["pins"].clone()).unwrap();
        let view_read = Read::Views(pins, Default::default());
        let records_read =
            Read::Records(chat.clone(), CASES.map(|(key, _)| key.to_owned()).to_vec());
        // The producer's request routes views through the chat. Desktop asks
        // by pin alone and omits the default harness on the records request.
        let params = views["params"].as_object_mut().unwrap();
        assert_eq!(params.remove("session"), Some(json!("alfonso:head")));
        assert_eq!(params.remove("harness"), Some(json!("broca")));
        assert_eq!(
            records["params"].as_object_mut().unwrap().remove("harness"),
            Some(json!("broca"))
        );
        for (read, request) in [(&view_read, views), (&records_read, records)] {
            let (op, params) = read.request();
            assert_eq!(request, json!({"method":op.name(), "params":params}));
        }
        Self {
            chat,
            views: view_read,
            records: records_read,
        }
    }

    fn land(&self, display: &mut ToolDisplay) {
        for (read, reply) in [
            (&self.views, recording!("02-views.json").as_slice()),
            (&self.records, recording!("03-records.json").as_slice()),
        ] {
            let skipped = display.land_bytes(read, Ok(reply));
            assert!(skipped.is_empty(), "{read:?}: {skipped:?}");
        }
    }
}

struct Templates(Vec<(String, Vec<u8>)>);

impl Templates {
    fn recorded() -> Self {
        let root =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/phone-reader-aft-read-side-v1");
        let manifest = std::str::from_utf8(recording!("SHA256SUMS")).unwrap();
        let entries = manifest.lines().filter_map(|line| {
            let (_, file) = line.split_once("  ").unwrap();
            let name = file.strip_suffix(".request.json")?;
            if !name.starts_with("04-template-") {
                return None;
            }
            let request: Value =
                serde_json::from_slice(&std::fs::read(root.join(file)).unwrap()).unwrap();
            let digest = request["params"]["digest"].as_str().unwrap().to_owned();
            let (op, params) = Read::Template(digest.clone()).request();
            assert_eq!(
                request,
                json!({"method":op.name(), "params":params}),
                "{name}"
            );
            let reply = std::fs::read(root.join(format!("{name}.json"))).unwrap();
            Some((digest, reply))
        });
        Self(entries.collect())
    }

    fn land(&self, display: &mut ToolDisplay) {
        for (digest, bytes) in &self.0 {
            let skipped = display.land_bytes(&Read::Template(digest.clone()), Ok(bytes));
            assert!(skipped.is_empty(), "{digest}: {skipped:?}");
            assert!(display.kept_template(digest).is_some(), "{digest}");
        }
    }
}

#[test]
fn aft_read_side_replays_13_served_pins_and_32_stored_calls() {
    let replay = Replay::new();
    let calls = recorded_calls();
    let Read::Views(pins, _) = &replay.views else {
        unreachable!()
    };
    assert_eq!(pins.len(), 13);
    let served_pins: BTreeSet<_> = pins.iter().collect();
    let served_views = tool_display::views(recording!("02-views.json")).unwrap();
    assert_eq!(
        served_views.values.keys().collect::<BTreeSet<_>>(),
        served_pins
    );
    assert_eq!(served_pins.len(), 13);
    let used_pins: BTreeSet<_> = calls.iter().map(|(_, call)| &call.pin).collect();
    assert!(used_pins.is_subset(&served_pins));
    assert_eq!(used_pins.len(), 9);

    let mut display = ToolDisplay::default();
    replay.land(&mut display);
    let mut digests = BTreeSet::new();
    for pin in pins {
        let Some(PinView::View(view)) = display.pin(pin) else {
            panic!("missing view {pin}")
        };
        let tool = pin.split(':').nth(1).unwrap().replace('_', "-");
        assert_eq!(view.provider, "aft", "{pin}");
        assert_eq!(view.record_schema["name"], format!("aft/{tool}/1"), "{pin}");
        assert_eq!(view.template_revision, 1, "{pin}");
        assert!(view.summary.is_some(), "{pin}");
        assert!(view.reads.is_empty(), "{pin}");
        for digest in [&view.row, &view.page] {
            let digest = digest
                .as_deref()
                .unwrap_or_else(|| panic!("missing digest for {pin}"));
            assert!(display.kept_template(digest).is_none(), "{pin}: {digest}");
            digests.insert(digest.to_owned());
        }
    }
    assert_eq!(digests.len(), 18);
    assert_eq!(
        display.due(65_000),
        digests
            .iter()
            .cloned()
            .map(Read::Template)
            .collect::<Vec<_>>()
    );

    let reply: Value = serde_json::from_slice(recording!("03-records.json")).unwrap();
    assert_eq!(
        reply["result"]["calls"].as_object().unwrap().len(),
        calls.len()
    );
    for (_, call) in &calls {
        let id = &call.key;
        let record = display
            .record(&replay.chat, id)
            .unwrap_or_else(|| panic!("missing record for {id}"));
        let data = record
            .record
            .as_ref()
            .unwrap_or_else(|| panic!("missing record data for {id}"));
        assert_eq!(data, &reply["result"]["calls"][id]["record"], "{id}");
        if let Some(task) = data.get("taskId") {
            assert_eq!(call.input.get("taskId"), Some(task), "{id}");
        }
        if id == "read-not-allowed" {
            assert_eq!(call.facts["phase"], "answered");
            assert_eq!(
                data,
                &json!({"outcome":"held", "reason":"consent", "durationMs":0})
            );
            assert_eq!(
                record.completion,
                Some(json!({"outcome":"error", "reason":"consent", "durationMs":0, "heldMs":0}))
            );
        } else {
            assert!(record.completion.is_none(), "{id}");
        }
        assert!(!record.detail, "{id}");
        assert!(display.kept_detail(&replay.chat, id).is_none(), "{id}");
        assert_eq!(
            display.row(&replay.chat, call, 65_000, "UTC"),
            Display::Plain,
            "row: {id}"
        );
        assert_eq!(
            display.page(&replay.chat, call, None, 65_000, "UTC"),
            Display::Plain,
            "page: {id}"
        );
    }

    let templates = Templates::recorded();
    assert_eq!(templates.0.len(), digests.len());
    assert_eq!(
        templates
            .0
            .iter()
            .map(|(digest, _)| digest.clone())
            .collect::<BTreeSet<_>>(),
        digests
    );
    templates.land(&mut display);
    let mut mismatches = Vec::new();
    for (_, call) in &calls {
        let key = call.key.as_str();
        let Display::Rich { tree: row, .. } = display.row(&replay.chat, call, 65_000, "UTC") else {
            panic!("expected a rich row for {key}");
        };
        assert!(page::drawable(&row), "row: {key}");
        words::check_tree(&row, "ToolHeader", key, &mut mismatches);

        let (page, _) = page::evaluated(&display, &replay.chat, call, None, 65_000, "UTC")
            .unwrap_or_else(|| panic!("expected a drawable provider page for {key}"));
        words::check_tree(&page, "CardHeader", key, &mut mismatches);
        assert!(
            words::node(&page.blocks, "CodeBlock").is_none(),
            "no exact output for {key}"
        );
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

#[test]
fn aft_read_side_draws_the_normal_ui_and_paints_each_evaluated_page_separately() {
    let replay = Replay::new();
    let templates = Templates::recorded();
    for ((message, call), (key, title)) in recorded_calls().into_iter().zip(CASES) {
        let [part] = message.parts.as_slice() else {
            panic!("one part for {key}")
        };
        let row_id = call_row::id(&message.message_id, call_row::of_part(part).unwrap());
        let row_key = format!("row-{row_id}");
        let mut rt = window_for_chat((1180., 800.), message, &replay.chat.0, &replay.chat.1);
        // A saved chat cannot read a whole message or template absent from
        // the recording. It draws what is already held, without any daemon.
        rt.update(|s, _| {
            let agent = crate::rail::order(&s.model, None)[0].id.clone();
            s.chats.get_mut(&agent).unwrap().recorded = true;
        });
        settle(&mut rt, 1);
        let row = rt
            .elements()
            .into_iter()
            .find(|node| !node.exiting && node.key.as_deref() == Some(row_key.as_str()));
        assert_eq!(
            row.and_then(|node| node.label).as_deref(),
            Some(title),
            "row: {key}"
        );

        hit(&mut rt, &row_key);
        assert_eq!(
            Call::of(opened(&rt).part(&rt.state)),
            Some(call.clone()),
            "opened the wrong call for {key}"
        );
        rt.update(|s, _| {
            let display = &mut active_mut(s, crate::state::FIRST).unwrap().reads.display;
            replay.land(display);
            templates.land(display);
        });
        settle(&mut rt, 1);
        assert_eq!(selected(&rt), Tab::View, "{key}");
        assert!(
            rect_of(&rt, "call-view").is_some(),
            "missing built-in View for {key}"
        );
        assert!(
            matches!(opened(&rt).view(&rt.state), Body::Built(_)),
            "expected the built-in adapter to take precedence for {key}"
        );

        if let Some(description) = opened(&rt)
            .reads
            .display
            .record(&replay.chat, key)
            .and_then(|record| record.record.as_ref())
            .and_then(|data| data["description"].as_str())
            .filter(|_| key.starts_with("bash-status-") || key.starts_with("bash-watch-"))
        {
            assert!(
                rt.elements().iter().any(|node| !node.exiting
                    && node.key.as_deref() == Some("call-title")
                    && node.text.as_deref() == Some(description)),
                "recorded description didn't reach the View for {key}"
            );
        }

        // The Raw tab shows the bounded input from this same tool part even
        // though the full result is not part of the transcript page.
        letter(&mut rt, "2");
        assert_eq!(selected(&rt), Tab::Raw, "{key}");
        let marker = ["taskId", "target", "pattern", "query", "path"]
            .into_iter()
            .find_map(|field| call.input.get(field).and_then(Value::as_str))
            .unwrap_or("publish");
        assert!(
            has_text(&rt, marker),
            "Raw input for {key} did not draw {marker}"
        );

        // The normal View preferred the built-in adapter. Give the same
        // window the evaluated provider page explicitly to test its painter
        // without changing which View Desktop normally chooses.
        rt.update(|s, _| {
            let opened = active_mut(s, crate::state::FIRST).unwrap();
            let (tree, _) = page::evaluated(
                &opened.reads.display,
                &replay.chat,
                &call,
                None,
                65_000,
                "UTC",
            )
            .unwrap();
            opened.test_page = Some(tree);
        });
        letter(&mut rt, "1");
        assert_eq!(selected(&rt), Tab::View, "{key}");
        words::check_painted_page(&rt, key);
    }
}
