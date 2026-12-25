//! Chat Views' recorded replies for a command as it runs and then ends
//! (`phone-reader-tool-live-v1`), and the row and page it published for that
//! command (`phone-reader-tool-live-v2`), read through the app's own
//! request builders, decoders and display.

use std::{collections::BTreeMap, path::Path};

use alfonso_core::wire::{
    Op, request,
    tool_display::{
        Call, DetailReply, Display, LiveFrame, Notice, PinView, Read, Record, ToolDisplay,
        ViewAnswer, detail, detail_reply, live_frame, live_watch_params, notice, records, views,
    },
    transcript::{self, Key},
};
use serde_json::{Value, json};

const CALL: &str = "ck_test";
const EXCHANGES: [&str; 11] = [
    "01-page",
    "02-views",
    "03-watch-open",
    "04-watch-start",
    "05-records-running",
    "06-watch-live",
    "07-detail-live",
    "08-watch-record",
    "09-records-ended",
    "10-watch-detail",
    "11-detail",
];

fn file(set: &str, name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(set)
        .join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}
fn v1(name: &str) -> Vec<u8> {
    file("phone-reader-tool-live-v1", &format!("{name}.json"))
}
fn v2(name: &str) -> Vec<u8> {
    file("phone-reader-tool-live-v2", &format!("{name}.json"))
}
fn json_of(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap()
}
fn key() -> Key {
    ("broca".into(), "alfonso:head".into())
}
fn the_call() -> Call {
    let page = transcript::page(&v1("01-page")).unwrap();
    let calls: Vec<_> = page
        .messages
        .iter()
        .flat_map(|message| message.parts.iter().filter_map(Call::of))
        .collect();
    assert_eq!(calls.len(), 1);
    calls.into_iter().next().unwrap()
}

/// Each request names the operation the app sends for it, with the params
/// the app builds. The app leaves the harness out for Broca, as its
/// transcript reader always has, and Chat Views reads a missing harness as
/// Broca; so a missing one is read as Broca before comparing.
#[test]
fn every_recorded_request_is_the_one_the_app_builds() {
    let call = the_call();
    let ops = [
        Op::OccipitalTranscriptPage,
        Op::OccipitalToolViews,
        Op::OccipitalToolRecords,
        Op::OccipitalToolDetail,
        Op::OccipitalToolRecordsWatch,
    ];
    for name in EXCHANGES {
        let recorded = json_of(&v1(&format!("{name}.request")));
        let method = recorded["method"].as_str().unwrap();
        let op = ops
            .into_iter()
            .find(|op| op.name() == method)
            .unwrap_or_else(|| panic!("{name}: no operation sends {method}"));
        let expected = &recorded["params"];
        let (built_op, built) = match op {
            // The transcript page is the transcript reader's request, with
            // its own page size; it names the same chat.
            Op::OccipitalTranscriptPage => {
                assert_eq!(
                    (&expected["harness"], &expected["session"]),
                    (&json!(key().0), &json!(key().1)),
                    "{name}"
                );
                continue;
            }
            Op::OccipitalToolViews => {
                Read::Views(vec![call.pin.clone()], BTreeMap::new()).request()
            }
            Op::OccipitalToolRecords => Read::Records(key(), vec![call.key.clone()]).request(),
            Op::OccipitalToolDetail => Read::Detail(key(), call.key.clone()).request(),
            Op::OccipitalToolRecordsWatch => (op, live_watch_params(&key())),
            _ => unreachable!(),
        };
        assert_eq!(built_op, op, "{name}");
        let (_, _, body) = request(op, &built);
        assert_eq!(json_of(&body)["method"], method, "{name}");
        let mut built = built;
        if op != Op::OccipitalToolViews && built.get("harness").is_none() {
            built["harness"] = json!("broca");
        }
        assert_eq!(&built, expected, "{name}");
    }
}

#[test]
fn every_recorded_reply_reads_through_the_app_s_decoders() {
    let call = the_call();
    assert_eq!(call.key, CALL);
    assert_eq!(call.finished_at_ms, None, "the call is still running");
    assert!(call.facts["phase"].is_null(), "and the page has no status");

    let views = views(&v1("02-views")).unwrap();
    assert!(views.skipped.is_empty());
    let Some(ViewAnswer::Kept(PinView::View(view))) = views.values.get(&call.pin) else {
        panic!("the call's view")
    };
    assert_eq!(
        view.page.as_deref(),
        Some("sha256:696f4f82c940d99afbef6bcea998ce338b26e3c34621183281b21ab6213cce21")
    );
    assert_eq!(
        view.row.as_deref(),
        Some("sha256:dc4b1a7b77c5754a3461f6467430cf9cbb72ed41b8eaaab3ead777edbc8146da")
    );

    for (name, expected) in [
        ("03-watch-open", Notice::Calls(Vec::new())),
        ("04-watch-start", Notice::Calls(vec![CALL.into()])),
        ("08-watch-record", Notice::Calls(vec![CALL.into()])),
        ("10-watch-detail", Notice::Calls(vec![CALL.into()])),
    ] {
        let bytes = v1(name);
        assert_eq!(notice(&bytes).unwrap(), expected, "{name}");
        assert_eq!(
            live_frame(&bytes).unwrap(),
            LiveFrame::Notice(expected),
            "{name}"
        );
    }
    assert_eq!(
        live_frame(&v1("06-watch-live")).unwrap(),
        LiveFrame::Live {
            call: CALL.into(),
            seq: 2
        }
    );
    assert!(notice(&v1("06-watch-live")).is_err());

    let running = records(&v1("05-records-running")).unwrap();
    assert!(running.calls.skipped.is_empty());
    assert_eq!(running.loading_window_ms, 5000);
    assert_eq!(
        running.calls.values.get(CALL),
        Some(&Record {
            record: None,
            completion: None,
            detail: false
        })
    );
    assert_eq!(
        running.starts,
        BTreeMap::from([(CALL.into(), json!({"description":"Run the module tests"}))])
    );

    assert_eq!(detail(&v1("07-detail-live")).unwrap(), Value::Null);
    assert_eq!(
        detail_reply(&v1("07-detail-live")).unwrap(),
        DetailReply {
            detail: Value::Null,
            live: Some(json!({"output":"running 12 tests\ntest a ... ok\n","seq":2}))
        }
    );

    let ended = records(&v1("09-records-ended")).unwrap();
    assert!(ended.calls.skipped.is_empty());
    assert_eq!(
        ended.calls.values.get(CALL),
        Some(&Record {
            record: Some(
                json!({"description":"Run the module tests","durationMs":61200,"exitCode":0,"outcome":"success"})
            ),
            completion: None,
            detail: false
        })
    );
    assert!(ended.starts.is_empty());

    let done = json!({"output":"running 12 tests\ntest a ... ok\ntest result: ok. 12 passed\n"});
    assert_eq!(detail(&v1("11-detail")).unwrap(), done);
    assert_eq!(
        detail_reply(&v1("11-detail")).unwrap(),
        DetailReply {
            detail: done,
            live: None
        }
    );
}

/// The words a row's header and badge, or a page's text, show in order.
fn words(display: &Display) -> Vec<String> {
    use alfonso_core::panes::call_dialog::page::{TreeNode, string};
    fn walk(nodes: &[TreeNode], out: &mut Vec<String>) {
        for node in nodes {
            if let TreeNode::Component {
                props, children, ..
            } = node
            {
                for prop in ["title", "text"] {
                    if props.iter().any(|(name, _)| name.as_str() == prop) {
                        out.push(string(props, prop));
                    }
                }
                walk(children, out);
            }
        }
    }
    let Display::Rich { tree, .. } = display else {
        panic!("a provider display, not {display:?}")
    };
    let mut out = Vec::new();
    walk(&tree.blocks, &mut out);
    out
}

/// The published row reads only the record, and the published page reads
/// the final detail's output, or else the live output.
#[test]
fn the_published_row_and_page_follow_the_recorded_command() {
    let call = the_call();
    let mut state = ToolDisplay::default();
    let read = Read::Views(vec![call.pin.clone()], BTreeMap::new());
    assert!(state.land_bytes(&read, Ok(&v1("02-views"))).is_empty());
    let Some(PinView::View(view)) = state.pin(&call.pin).cloned() else {
        panic!("the call's view")
    };
    for (name, digest) in [
        ("12-template-row", view.row),
        ("13-template-page", view.page),
    ] {
        let read = Read::Template(digest.clone().unwrap());
        let recorded = json_of(&v2(&format!("{name}.request")));
        let (op, params) = read.request();
        assert_eq!(op.name(), recorded["method"], "{name}");
        assert_eq!(params, recorded["params"], "{name}");
        assert!(
            state.land_bytes(&read, Ok(&v2(name))).is_empty(),
            "{name} matches its digest"
        );
    }

    let now = 1_793_500_002_000;
    let row = |state: &ToolDisplay| state.row(&key(), &call, now, "UTC");
    let page = |state: &ToolDisplay| words(&state.page(&key(), &call, None, now, "UTC"));
    let records_read = Read::Records(key(), vec![CALL.into()]);
    let detail_read = Read::Detail(key(), CALL.into());
    let waiting =
        |display: &Display| matches!(display, Display::Rich { slots, .. } if slots.len() == 1);
    let before = row(&state);
    assert_eq!(words(&before), ["cargo test"]);
    assert!(waiting(&before), "the row waits for the record");

    assert!(
        state
            .land_bytes(&records_read, Ok(&v1("05-records-running")))
            .is_empty()
    );
    assert_eq!(
        state.kept_start(&key(), CALL),
        Some(&json!({"description":"Run the module tests"}))
    );
    assert_eq!(
        row(&state),
        before,
        "the published row reads no start record, so it draws as before"
    );
    assert_eq!(page(&state), [""]);

    let running = "running 12 tests\ntest a ... ok\n";
    assert!(
        state
            .land_bytes(&detail_read, Ok(&v1("07-detail-live")))
            .is_empty()
    );
    assert_eq!(page(&state), [running]);
    assert_eq!(row(&state), before, "a row never shows live output");

    assert!(
        state
            .land_bytes(&records_read, Ok(&v1("09-records-ended")))
            .is_empty()
    );
    let ended = row(&state);
    assert_eq!(words(&ended), ["cargo test", "Done"]);
    assert!(!waiting(&ended));
    assert_eq!(
        page(&state),
        [running],
        "the record alone keeps the live output"
    );

    assert!(
        state
            .land_bytes(&detail_read, Ok(&v1("11-detail")))
            .is_empty()
    );
    let done = ["running 12 tests\ntest a ... ok\ntest result: ok. 12 passed\n"];
    assert_eq!(page(&state), done);
    assert!(
        state
            .land_bytes(&detail_read, Ok(&v1("07-detail-live")))
            .is_empty()
    );
    assert_eq!(page(&state), done, "a late live snapshot changes nothing");
    assert_eq!(row(&state), ended);
}
