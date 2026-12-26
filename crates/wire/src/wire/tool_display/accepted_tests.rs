//! What a display gives back for a cache to keep ([`ToolDisplay::accepted`]):
//! only what it settled on, which lands unchanged in a fresh display. The
//! replies are Chat Views' `phone-reader-tool-live-v1`, or built in its
//! shape where a case needs one it never recorded.

use super::*;

const CALL: &str = "ck_test";

fn sample(name: &str) -> Vec<u8> {
    std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/phone-reader-tool-live-v1")
            .join(format!("{name}.json")),
    )
    .unwrap()
}
fn key() -> Key {
    ("broca".into(), "alfonso:head".into())
}
fn pin() -> String {
    let views: Value = serde_json::from_slice(&sample("02-views")).unwrap();
    views["result"]["views"]
        .as_object()
        .unwrap()
        .keys()
        .next()
        .unwrap()
        .clone()
}
fn views_read() -> Read {
    Read::Views(vec![pin()], BTreeMap::new())
}
fn records_read() -> Read {
    Read::Records(key(), vec![CALL.into()])
}
fn detail_read() -> Read {
    Read::Detail(key(), CALL.into())
}
fn reply(result: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({ "result": result })).unwrap()
}
fn ended(record: Value, detail: bool) -> Vec<u8> {
    reply(json!({"calls":{CALL:{"detail":detail,"record":record}},"loadingWindowMs":5000}))
}
fn land(state: &mut ToolDisplay, read: &Read, bytes: &[u8]) {
    let errors = match read {
        Read::Records(chat, _) => state.land_records(chat, bytes),
        _ => state.land_bytes(read, Ok(bytes)),
    };
    assert!(errors.is_empty(), "{errors:?}");
}

/// Lands what `state` gives back for `read` in a fresh display.
fn again(state: &ToolDisplay, read: &Read) -> Option<ToolDisplay> {
    let bytes = state.accepted(read)?;
    let mut fresh = ToolDisplay::default();
    land(&mut fresh, read, &bytes);
    Some(fresh)
}

#[test]
fn only_what_the_call_settled_on_is_given_back_and_lands_unchanged() {
    let mut state = ToolDisplay::default();
    land(&mut state, &views_read(), &sample("02-views"));
    let fresh = again(&state, &views_read()).expect("the held view");
    assert_eq!(fresh.pin(&pin()), state.pin(&pin()));
    assert!(
        state
            .accepted(&Read::Template("sha256:any".into()))
            .is_none()
    );

    // While the command runs, the start record stands in and there is no
    // detail; neither is given back.
    state.land_records(&key(), &sample("05-records-running"));
    land(&mut state, &detail_read(), &reply(json!({})));
    assert!(state.kept_start(&key(), CALL).is_some());
    assert_eq!(state.accepted(&records_read()), None);
    assert_eq!(state.accepted(&detail_read()), None);

    // The record and the final detail are, and land as they are held.
    state.land_records(&key(), &sample("09-records-ended"));
    land(&mut state, &detail_read(), &sample("11-detail"));
    let records = state.accepted(&records_read()).expect("the record");
    let detail = state.accepted(&detail_read()).expect("the final detail");
    let fresh = again(&state, &records_read()).unwrap();
    assert_eq!(fresh.record(&key(), CALL), state.record(&key(), CALL));
    assert_eq!(fresh.kept_start(&key(), CALL), None);
    let fresh = again(&state, &detail_read()).unwrap();
    assert_eq!(
        fresh.kept_detail(&key(), CALL),
        state.kept_detail(&key(), CALL)
    );

    // Late bodies that still serve the start, or say no
    // detail is kept, change nothing given back.
    state.land_records(&key(), &sample("05-records-running"));
    land(&mut state, &detail_read(), &reply(json!({})));
    assert_eq!(state.accepted(&records_read()), Some(records));
    assert_eq!(state.accepted(&detail_read()), Some(detail));
}

#[test]
fn no_detail_counts_only_beside_a_settled_record_that_names_none() {
    let empty = reply(json!({}));
    let success = json!({"description":"Run the module tests","exitCode":0,"outcome":"success"});

    // Running, with no record yet: a detail may still come.
    let mut state = ToolDisplay::default();
    state.land_records(&key(), &sample("05-records-running"));
    land(&mut state, &detail_read(), &empty);
    assert_eq!(state.accepted(&detail_read()), None);

    // The record says a detail can be read: the empty answer is behind it.
    let mut state = ToolDisplay::default();
    state.land_records(&key(), &ended(success.clone(), true));
    land(&mut state, &detail_read(), &empty);
    assert_eq!(state.accepted(&detail_read()), None);

    // The record says none can be: no detail is what the call keeps.
    let mut state = ToolDisplay::default();
    state.land_records(&key(), &ended(success, false));
    land(&mut state, &detail_read(), &empty);
    let fresh = again(&state, &detail_read()).expect("the settled absence");
    assert_eq!(fresh.kept_detail(&key(), CALL), Some(&Value::Null));
}

#[test]
fn a_held_outcome_is_settled_only_with_its_completion() {
    let held = json!({"description":"Run the module tests","outcome":"held"});
    let mut state = ToolDisplay::default();
    state.land_records(&key(), &ended(held.clone(), false));
    assert_eq!(state.accepted(&records_read()), None);
    land(
        &mut state,
        &records_read(),
        &reply(
            json!({"calls":{CALL:{"detail":false,"record":held,"completion":{"exitCode":0}}},
                     "loadingWindowMs":5000}),
        ),
    );
    let fresh = again(&state, &records_read()).expect("the record and its completion");
    assert_eq!(fresh.record(&key(), CALL), state.record(&key(), CALL));
}

#[test]
fn the_newest_view_is_given_back_and_a_withdrawn_one_is_not() {
    let mut state = ToolDisplay::default();
    let mut grown: Value = serde_json::from_slice(&sample("02-views")).unwrap();
    grown["result"]["views"][pin()]["templateRevision"] = json!(2);
    land(
        &mut state,
        &views_read(),
        &serde_json::to_vec(&grown).unwrap(),
    );
    // An older revision landing late is not taken.
    land(&mut state, &views_read(), &sample("02-views"));
    let fresh = again(&state, &views_read()).unwrap();
    assert!(matches!(fresh.pin(&pin()), Some(PinView::View(view)) if view.template_revision == 2));

    land(
        &mut state,
        &views_read(),
        &reply(json!({"views":{pin(): "unknown"}})),
    );
    let fresh = again(&state, &views_read()).unwrap();
    assert_eq!(fresh.pin(&pin()), Some(&PinView::Unknown));
    land(
        &mut state,
        &views_read(),
        &reply(json!({"views":{pin(): "unavailable"}})),
    );
    assert_eq!(state.accepted(&views_read()), None);
}
