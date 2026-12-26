//! Chat Views' recorded replies for a command as it runs and then ends
//! (`phone-reader-tool-live-v1`), and the row and page it published for that
//! command (`phone-reader-tool-live-v2`), read through the app's own
//! request builders, decoders and display.

use std::{collections::BTreeMap, path::Path};

use alfonso_core::wire::{
    Op, request,
    tool_display::{
        Call, Display, PinView, Read, Record, ToolDisplay, ViewAnswer, detail, records, views,
    },
    transcript::{self, Key},
};
use serde_json::{Value, json};

const CALL: &str = "ck_test";
/// What the app still asks for of the set.
const EXCHANGES: [&str; 2] = ["02-views", "11-detail"];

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
    let messages = transcript::page_messages(&v1("01-page"));
    let calls: Vec<_> = messages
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
    let ops = [Op::OccipitalToolViews, Op::OccipitalToolDetail];
    for name in EXCHANGES {
        let recorded = json_of(&v1(&format!("{name}.request")));
        let method = recorded["method"].as_str().unwrap();
        let op = ops
            .into_iter()
            .find(|op| op.name() == method)
            .unwrap_or_else(|| panic!("{name}: no operation sends {method}"));
        let expected = &recorded["params"];
        let (built_op, built) = match op {
            Op::OccipitalToolViews => {
                Read::Views(vec![call.pin.clone()], BTreeMap::new()).request()
            }
            Op::OccipitalToolDetail => Read::Detail(key(), call.key.clone()).request(),
            _ => unreachable!(),
        }
        .unwrap();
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

/// The published row reads only the record. The published page reads the final
/// detail's output, and names live output, of which it finds none.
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
        let (op, params) = read.request().unwrap();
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
    let detail_read = Read::Detail(key(), CALL.into());
    let waiting =
        |display: &Display| matches!(display, Display::Rich { slots, .. } if slots.len() == 1);
    let before = row(&state);
    assert_eq!(words(&before), ["cargo test"]);
    assert!(waiting(&before), "the row waits for the record");

    assert!(
        state
            .land_records(&key(), &v1("05-records-running"))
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

    assert!(
        state
            .land_records(&key(), &v1("09-records-ended"))
            .is_empty()
    );
    let ended = row(&state);
    assert_eq!(words(&ended), ["cargo test", "Done"]);
    assert!(!waiting(&ended));
    assert_eq!(page(&state), [""], "the record alone has no output");

    assert!(
        state
            .land_bytes(&detail_read, Ok(&v1("11-detail")))
            .is_empty()
    );
    let done = ["running 12 tests\ntest a ... ok\ntest result: ok. 12 passed\n"];
    assert_eq!(page(&state), done);
    assert_eq!(row(&state), ended);
}
