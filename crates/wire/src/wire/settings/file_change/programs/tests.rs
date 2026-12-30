use serde_json::json;
use subc_control::config::ConfigPlanView;

use super::*;
use crate::wire::settings::{decode_plan, plan_of};

fn sample(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/config-plan-programs-v1-pretag")
        .join(format!("{name}.json"));
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn decode(value: &Value) -> PlanView {
    decode_plan(value.to_string().as_bytes()).unwrap()
}

#[test]
fn config_plan_program_recordings_account_for_both_views_of_the_change() {
    for (name, count, policy) in [
        ("added", 1, true),
        ("path-changed", 1, true),
        ("file-changed", 1, false),
        ("options-changed", 1, true),
        ("removed", 1, true),
        ("switched-off", 1, true),
        ("release-replaced-by-hand", 1, false),
        ("reserved-capabilities-changed", 0, true),
        ("two-at-once", 2, true),
    ] {
        let reply = sample(name);
        let plan = decode(&reply);
        let capture = read(&plan).unwrap_or_else(|error| panic!("{name}: {error:?}"));
        assert_eq!(capture.programs.len(), count, "{name}");
        assert_eq!(capture.policy_changed, policy, "{name}");
        assert!(capture.settings_files.is_empty(), "{name}");
        assert!(
            capture
                .programs
                .iter()
                .all(|program| !program.unchecked_file),
            "{name}"
        );
        // The live call decodes a typed view before the app reads it. Without
        // this check a raw recording could pass while the live app drops data.
        let mut full = reply["view"].clone();
        // The recorder removes transport bookkeeping. Restore the empty
        // containers to exercise the published type without altering any
        // entry, file, field or before/after value in the sample.
        full["plan"]["input_vector"] = json!({"inputs":{}});
        let apply = &mut full["plan"]["changeset"]["apply_plan"];
        for field in ["previous", "snapshot", "reviewed_programs"] {
            apply[field] = json!({});
        }
        let view: ConfigPlanView =
            serde_json::from_value(full).unwrap_or_else(|error| panic!("{name}: {error}"));
        let live = plan_of(view).unwrap();
        assert_eq!(read(&live), Ok(capture), "{name}");
    }
}

#[test]
fn config_plan_program_review_refuses_unknown_shapes_and_disagreements() {
    let change = "/view/plan/changeset";
    for (pointer, replacement, expected) in [
        (
            "/launch_manifests/my-weather/entry/new/value/program",
            json!("/other"),
            Incomplete::Contradiction,
        ),
        (
            "/launch_manifests/my-weather/origin",
            json!({"kind":"future"}),
            Incomplete::Shape,
        ),
        (
            "/policy_changes/0/path",
            json!("other.jsonc"),
            Incomplete::OtherFile,
        ),
        (
            "/apply_plan/review",
            json!({"supervisor_reconcile":true,"future_effect":true}),
            Incomplete::Shape,
        ),
    ] {
        let mut reply = sample("added");
        *reply.pointer_mut(&format!("{change}{pointer}")).unwrap() = replacement;
        assert_eq!(read(&decode(&reply)), Err(expected), "{pointer}");
    }
    let mut reply = sample("added");
    let changes = reply.pointer_mut(change).unwrap();
    changes["launch_manifests"]["my-weather"]["future"] = Value::Bool(true);
    assert_eq!(read(&decode(&reply)), Err(Incomplete::Shape));
    let mut reply = sample("added");
    let changes = reply.pointer_mut(change).unwrap();
    let row = changes["policy_changes"][0].clone();
    changes["policy_changes"].as_array_mut().unwrap().push(row);
    assert_eq!(read(&decode(&reply)), Err(Incomplete::OtherFile));
}

#[test]
fn config_plan_programs_need_file_evidence_only_when_a_new_file_would_run() {
    let change = "/view/plan/changeset/launch_manifests/my-weather";
    for (name, path) in [
        ("added", "/home/me/tools/weather"),
        ("path-changed", "/home/me/tools/weather-new"),
    ] {
        let mut reply = sample(name);
        reply
            .pointer_mut(change)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove(&format!("program:{path}"));
        assert!(
            read(&decode(&reply)).unwrap().programs[0].unchecked_file,
            "{name}"
        );
    }
    let mut reply = sample("file-changed");
    let file =
        &mut reply.pointer_mut(change).unwrap()["program:/home/me/tools/weather"]["new"]["value"];
    file.as_object_mut().unwrap().remove("raw");
    assert!(read(&decode(&reply)).unwrap().programs[0].unchecked_file);
}

#[test]
fn config_plan_program_and_daemon_document_keep_unknown_settings() {
    let mut reply = sample("added");
    let changes = &mut reply["view"]["plan"]["changeset"];
    let others = json!({"future_setting": "new behavior"});
    changes["policy_changes"][0]["new"]["value"]["modules"]["my-weather"]["future"] =
        others.clone();
    changes["launch_manifests"]["my-weather"]["entry"]["new"]["value"]["future"] = others.clone();
    changes["policy_changes"][0]["new"]["value"]["storage"] = json!({"local":true});
    let capture = read(&decode(&reply)).unwrap();
    let other = &capture.programs[0].other[0];
    assert_eq!(other.path, ["future"]);
    assert_eq!(other.old, None);
    assert_eq!(other.new, Some(others));
    assert_eq!(capture.other[0].path, ["storage"]);
    assert_eq!(capture.other[0].new, Some(json!({"local":true})));
}
