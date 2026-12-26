//! Tests of `crate::wire::computers` that need a page: its words, rows or controls.

use crate::panes::computers::actions::computer_changes;
use crate::panes::computers::shown;
use crate::panes::computers::shows_computer;
use crate::wire::SnapshotEvent;
use crate::wire::computers::*;
use crate::wire::pairing::fixtures::answer;
use crate::wire::pairing::fixtures::case;
use serde_json::Value;

#[tokio::test]
async fn computers_unpair_refreshes_the_list_and_shows_each_refusal_on_its_row() {
    for (id, words) in [
        ("unpair_success", None),
        (
            "unpair_store_rollback",
            Some("Unpairing did not finish. Nothing changed."),
        ),
        (
            "unpair_unknown_fingerprint",
            Some("This computer is not paired any more."),
        ),
        (
            "unpair_not_direct",
            Some("Connected Devices takes this only from an app on this computer."),
        ),
    ] {
        let fixture = case(id);
        let sent = &fixture["request"]["params"];
        let fingerprint = sent["fingerprint"].as_str().unwrap();
        let candidates_fixture = case("candidates_synced");
        let mut list = candidates_fixture["reply"].clone();
        // The rollback fixture targets a computer absent from the recorded candidate list.
        if id == "unpair_store_rollback" {
            list["devices"][1]["fingerprint"] = fingerprint.into();
        }
        let read = |list: &Value| list_reply(&serde_json::to_vec(list).unwrap());
        let (before, unreadable) = read(&list).unwrap();
        assert!(unreadable.is_empty());
        let mut state = Computers::default();
        state.begin_read();
        state.apply_candidates(SnapshotEvent::Read(Ok((before.clone(), unreadable))));
        state.apply_candidates(SnapshotEvent::Notice(before, Vec::new()));
        assert!(!state.due());
        assert!(shows_computer(&state, false, fingerprint), "{id}");

        state.begin_unpair(fingerprint);
        let result = send_unpair_using(fingerprint, async |op, params| {
            assert_eq!(op.name(), fixture["request"]["method"]);
            assert_eq!(params, *sent);
            answer(fixture)
        })
        .await;
        state.apply_unpair(fingerprint.into(), result);
        assert!(state.due(), "{id}: the next read must be due immediately");
        assert!(
            shows_computer(&state, false, fingerprint),
            "{id}: wait for the read"
        );

        // The acknowledgement contains no inventory; simulate the next list read.
        if words.is_none() {
            list["devices"]
                .as_array_mut()
                .unwrap()
                .retain(|d| d["fingerprint"] != fingerprint);
        }
        state.begin_read();
        state.apply_candidates(SnapshotEvent::Read(read(&list)));
        let changes = computer_changes(&state, fingerprint);
        assert!(!changes.unpairing, "{id}");
        assert_eq!(changes.unpair_failure, words, "{id}");
        assert_eq!(
            shows_computer(&state, false, fingerprint),
            words.is_some(),
            "{id}"
        );
        let rows = shown(&state, false);
        assert_eq!(rows.len(), if words.is_some() { 3 } else { 2 }, "{id}");
        if words.is_some() {
            assert_eq!(rows[0].state, "paired", "{id}");
            assert!(
                computer_changes(&state, &rows[1].fingerprint)
                    .unpair_failure
                    .is_none(),
                "{id}"
            );
        }
    }
}

/// The recorded device rows become a phone's words on the Computers page:
/// the version after the resting summary when named, and nothing at all
/// where it isn't named or while the switch is off.
#[test]
fn recorded_app_version_reads_into_the_phone_row_words() {
    use crate::computer_labels::Names;
    use crate::panes::computers::{VERSION, device_rows, summary_with_version};

    let vectors: Value =
        serde_json::from_str(fixture!("app-version-v1/devices-read.json")).unwrap();
    let case = |name: &str| {
        vectors["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["name"] == name)
            .unwrap_or_else(|| panic!("recorded case {name}"))["reply"]
            .clone()
    };

    let (known, unreadable) = inventory(&serde_json::to_vec(&case("known")).unwrap()).unwrap();
    assert!(unreadable.is_empty());
    let (unknown, unreadable) = inventory(&serde_json::to_vec(&case("unknown")).unwrap()).unwrap();
    assert!(unreadable.is_empty());

    let names = Names::default();
    let known_row = &device_rows(&known.devices, &names, None, true)
        .unwrap()
        .rows[0];
    assert_eq!(known_row.summary, "Phone · Waiting for it to connect");
    assert_eq!(known_row.version.as_deref(), Some("1.1 (553)"));
    assert_eq!(
        summary_with_version(&known_row.summary, known_row.version.as_deref()),
        "Phone · Waiting for it to connect · 1.1 (553)"
    );

    let unknown_row = &device_rows(&unknown.devices, &names, None, true)
        .unwrap()
        .rows[0];
    assert_eq!(unknown_row.version, None);
    assert_eq!(unknown_row.summary, known_row.summary);
    assert_eq!(
        summary_with_version(&unknown_row.summary, unknown_row.version.as_deref()),
        unknown_row.summary
    );

    let off = &device_rows(&known.devices, &names, None, false)
        .unwrap()
        .rows[0];
    assert_eq!(
        off.version, None,
        "nothing stands there while the switch is off"
    );
    assert_eq!(VERSION, "Version");
}
