//! Chat Views used to omit the mode on an ordered stream. Its explicit
//! declaration must not change any block, handover or end-of-turn decision.
use alfonso_core::wire::transcript::display;
use serde_json::Value;
use std::{fs, path::Path};

#[test]
fn the_ordered_mode_preserves_all_three_recorded_sequences() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    for (set, revision, count, marked) in [
        ("chat-arrival", 2, 39, 14),
        ("reply-method", 4, 37, 8),
        ("closing-word", 3, 26, 7),
    ] {
        let folder = |v| fixtures.join(format!("phone-reader-{set}-v{v}"));
        let current = folder(revision);
        let prior = folder(revision - 1);
        let mut compared = 0;
        let manifest = fs::read_to_string(current.join("SHA256SUMS")).unwrap();
        assert_eq!(manifest.lines().count(), count, "{set}");
        for line in manifest.lines() {
            let name = line.split_whitespace().last().unwrap();
            let read = |dir: &Path| -> Value {
                serde_json::from_slice(&fs::read(dir.join(name)).unwrap()).unwrap()
            };
            let (mut new, old) = (read(&current), read(&prior));
            if new == old {
                continue;
            }
            // Read replies wrap the baseline; watch notices are bare.
            let body = |v: &Value| serde_json::to_vec(v.get("result").unwrap_or(v)).unwrap();
            let decoded = display(&body(&new)).unwrap();
            assert_eq!(decoded, display(&body(&old)).unwrap(), "{set}/{name}");
            let record = if new.get("result").is_some() {
                &mut new["result"]
            } else {
                &mut new
            };
            assert_eq!(record["mode"], "ordered", "{set}/{name}");
            record.as_object_mut().unwrap().remove("mode");
            assert_eq!(new, old, "{set}/{name}");
            compared += 1;
        }
        assert_eq!(compared, marked, "{set}");
    }
}

#[test]
fn every_previous_watch_and_read_still_decodes_the_same_with_an_explicit_mode() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let old = fixtures.join("phone-reader-ordered-v7");
    let new = fixtures.join("phone-reader-ordered-v9");
    let names = fs::read_to_string(old.join("SHA256SUMS")).unwrap();
    let mut changed = 0;
    assert_eq!(names.lines().count(), 125);
    for line in names.lines() {
        let (_, name) = line.split_once("  ").unwrap();
        let before = fs::read(old.join(name)).unwrap();
        let after = fs::read(new.join(name)).unwrap();
        if before == after {
            continue;
        }
        let body = |bytes: &[u8]| {
            let reply: Value = serde_json::from_slice(bytes).unwrap();
            reply.get("result").cloned().unwrap_or(reply)
        };
        let previous = body(&before);
        let mut current = body(&after);
        let decode = |v: &Value| display(&serde_json::to_vec(v).unwrap()).unwrap();
        assert_eq!(decode(&current), decode(&previous), "{name}");
        assert_eq!(
            current.as_object_mut().unwrap().remove("mode"),
            Some(Value::from("ordered"))
        );
        assert_eq!(current, previous, "{name}");
        changed += 1;
    }
    assert_eq!(changed, 66);
}
