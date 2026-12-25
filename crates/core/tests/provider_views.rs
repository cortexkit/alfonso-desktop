//! Chat Views' recording of Code Tools and Browser and Computer Use together.
//! Resolve each template by its digest: two edits have different pages and
//! several views share the same row.

use std::collections::BTreeSet;
use std::path::Path;

use alfonso_core::wire::tool_display::{Call, Display, PinView, Read, ToolDisplay};
use alfonso_core::wire::transcript::{self, Part};
use serde_json::{Value, json};

const ROOT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/phone-reader-provider-views-v1"
);

fn bytes(name: &str) -> Vec<u8> {
    std::fs::read(Path::new(ROOT).join(format!("{name}.json"))).unwrap()
}

fn params(name: &str) -> Value {
    serde_json::from_slice::<Value>(&bytes(&format!("{name}.request"))).unwrap()["params"].clone()
}

fn land(state: &mut ToolDisplay, read: Read, name: &str) {
    let mut expected: Value = serde_json::from_slice(&bytes(&format!("{name}.request"))).unwrap();
    if matches!(read, Read::Records(..) | Read::Detail(..)) {
        // Desktop omits the harness for the default runner.
        assert_eq!(
            expected["params"]
                .as_object_mut()
                .unwrap()
                .remove("harness"),
            Some(json!("broca"))
        );
    }
    let (op, body) = read.request();
    assert_eq!(
        expected,
        json!({"method": op.name(), "params": body}),
        "{name}"
    );
    let skipped = state.landed(&read, Ok(bytes(name)));
    assert!(skipped.is_empty(), "{name}: {skipped:?}");
}

#[test]
fn the_recorded_calls_keep_their_own_rows_pages_and_completions() {
    let page = transcript::page(&bytes("01-page")).unwrap();
    assert!(page.unreadable.is_empty());
    let session = ("broca".into(), "alfonso:head".into());
    let mut calls = Vec::new();
    let mut keys = Vec::new();
    for part in page.messages.iter().flat_map(|m| &m.parts) {
        let Part::Tool {
            call_key: Some(id), ..
        } = part
        else {
            continue;
        };
        keys.push(id.clone());
        if id == "read-30-lines" {
            // This call has neither a view pin nor a provider record.
            assert!(Call::of(part).is_none());
        } else {
            calls.push(Call::of(part).unwrap_or_else(|| panic!("missing call {id}")));
        }
    }
    assert_eq!((keys.len(), calls.len()), (15, 14));
    let mut state = ToolDisplay::default();
    state.shown(&session, calls.clone());
    let pins: Vec<String> = serde_json::from_value(params("02-views")["pins"].clone()).unwrap();
    assert_eq!(pins.len(), 10);
    land(
        &mut state,
        Read::Views(pins.clone(), Default::default()),
        "02-views",
    );
    let mut digests = BTreeSet::new();
    for pin in pins {
        let Some(PinView::View(view)) = state.pin(&pin) else {
            panic!("missing view {pin}")
        };
        digests.insert(view.row.clone().unwrap());
        digests.insert(view.page.clone().unwrap());
    }
    assert_eq!(digests.len(), 18);
    for line in include_str!("../../../fixtures/phone-reader-provider-views-v1/SHA256SUMS").lines()
    {
        let file = line.split_whitespace().nth(1).unwrap();
        let Some(name) = file
            .strip_suffix(".request.json")
            .filter(|n| n.starts_with("05-"))
        else {
            continue;
        };
        let digest = params(name)["digest"].as_str().unwrap().to_owned();
        assert!(digests.remove(&digest), "unexpected template {name}");
        land(&mut state, Read::Template(digest.clone()), name);
        assert!(state.kept_template(&digest).is_some(), "{name}");
    }
    assert!(digests.is_empty(), "missing templates {digests:?}");
    land(
        &mut state,
        Read::Records(session.clone(), keys),
        "03-records",
    );
    assert!(state.record(&session, "read-30-lines").is_none());
    let mut details = 0;
    for call in &calls {
        let id = &call.key;
        let record = state
            .record(&session, id)
            .unwrap_or_else(|| panic!("no record for {id}"));
        assert!(record.record.is_some(), "{id}");
        let complete = matches!(
            id.as_str(),
            "bash-finished" | "bash-failed" | "bash-stopped"
        ) || id.ends_with("-refused");
        assert_eq!(record.completion.is_some(), complete, "{id}");
        if record.detail {
            state.open(&session, id);
            land(
                &mut state,
                Read::Detail(session.clone(), id.clone()),
                &format!("04-detail-{id}"),
            );
            assert!(state.kept_detail(&session, id).is_some(), "{id}");
            details += 1;
        }
        assert!(
            matches!(
                state.row(&session, call, 40_000, "UTC"),
                Display::Rich { .. }
            ),
            "row: {id}"
        );
        assert!(
            matches!(
                state.page(&session, call, None, 40_000, "UTC"),
                Display::Rich { .. }
            ),
            "page: {id}"
        );
    }
    assert_eq!(details, 9);
}
