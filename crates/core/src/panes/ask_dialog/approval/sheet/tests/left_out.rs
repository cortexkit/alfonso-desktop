use std::path::Path;

use serde_json::json;

use super::*;

fn request(extra: Value) -> Value {
    let mut card = json!({
        "elicitationId": "read-inventory",
        "kind": "tool_permission",
        "state": "pending",
        "title": "Fonso permission",
        "prompt": "Maple wants to read inventory.txt",
        "options": [
            {"id": "allow_once", "effect": "grant", "label": "Allow once"},
            {"id": "allow_scope", "effect": "grant", "label": "Always allow"},
            {"id": "deny", "effect": "decline", "label": "Don't allow"}
        ]
    });
    card.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    card
}

fn left_out(raw: &Value, folds: &Folds) -> Option<LeftOut> {
    let card = consent::card(raw).unwrap();
    let ask = crate::live::tests_approval(&card);
    view(&card, &ask, folds).left_out(&card)
}

fn missing(raw: &Value, folds: &Folds) -> Vec<String> {
    left_out(raw, folds).map_or_else(Vec::new, |left| left.values)
}

#[test]
fn the_heading_says_also_only_when_the_card_names_nothing_of_it() {
    let heading = |extra| {
        left_out(&request(extra), &Folds::default())
            .unwrap()
            .heading
    };
    let further = json!({"paths": ["/example/orchard/ledger.csv"]});
    assert_eq!(heading(further), "This request also covers");
    // The question has this file's short name, and one more is named nowhere.
    let short = json!({"paths": ["/example/orchard/inventory.txt"]});
    assert_eq!(heading(short), "This request covers");
    let mixed = json!({"paths": ["/example/orchard/inventory.txt", "/example/a/ledger.csv"]});
    assert_eq!(heading(mixed), "This request covers");
}

#[test]
fn unnamed_command_is_left_out() {
    let raw = request(json!({"command": "wc -l inventory.txt"}));
    assert_eq!(missing(&raw, &Folds::default()), ["wc -l inventory.txt"]);
}

#[test]
fn unnamed_path_is_left_out() {
    let raw = request(json!({
        "paths": ["/example/orchard/inventory.txt", "/example/orchard/ledger.csv"],
        "facts": [{"label": "Folder", "value": "/example/orchard"}]
    }));
    assert_eq!(
        missing(&raw, &Folds::default()),
        ["/example/orchard/ledger.csv"]
    );
}

#[test]
fn unnamed_pattern_is_left_out_only_for_a_lasting_yes() {
    let mut raw = request(json!({"pattern": "/example/orchard/**"}));
    assert_eq!(missing(&raw, &Folds::default()), ["/example/orchard/**"]);
    raw["options"].as_array_mut().unwrap().remove(1);
    assert!(missing(&raw, &Folds::default()).is_empty());
}

#[test]
fn a_longer_path_does_not_name_the_allowed_path() {
    let raw = request(json!({
        "paths": ["/example/orchard"],
        "facts": [{"label": "Paths", "value": "/example/orchard/notes"}]
    }));
    assert_eq!(missing(&raw, &Folds::default()), ["/example/orchard"]);
}

#[test]
fn an_ellipsized_path_does_not_name_the_allowed_path() {
    let raw = request(json!({
        "paths": ["/example/orchard/2027/log"],
        "facts": [{"label": "Paths", "value": "/example/…/log"}]
    }));
    assert_eq!(
        missing(&raw, &Folds::default()),
        ["/example/orchard/2027/log"]
    );
}

#[test]
fn hidden_and_direction_changing_characters_are_visible_in_a_left_out_path() {
    let path = "/example/orchard/plan\u{200b}\u{202e}.txt";
    let raw = request(json!({
        "paths": [path],
        "facts": [{"label": "Paths", "value": path}]
    }));
    assert_eq!(
        missing(&raw, &Folds::default()),
        [r"/example/orchard/plan\u{200B}\u{202E}.txt"]
    );
}

#[test]
fn a_value_in_the_closed_fold_is_left_out() {
    let raw = request(json!({
        "command": "2027-01-02T03:04:05Z",
        "facts": [{"label": "Timestamp", "value": "2027-01-02T03:04:05Z"}]
    }));
    assert_eq!(missing(&raw, &Folds::default()), ["2027-01-02T03:04:05Z"]);
    assert!(
        missing(
            &raw,
            &Folds {
                details: Some(true),
                ..Folds::default()
            }
        )
        .is_empty()
    );
}

#[test]
fn a_plain_drive_name_does_not_cover_a_whole_drive_pattern() {
    let mut raw = request(json!({
        "pattern": r"C:\**",
        "facts": [{"label": "Covers", "value": "C:"}]
    }));
    assert_eq!(missing(&raw, &Folds::default()), [r"C:\**"]);
    raw["options"][1]["label"] = json!("Always allow changes in C:");
    assert_eq!(missing(&raw, &Folds::default()), [r"C:\**"]);
    raw["facts"][0]["value"] = json!(r"C:\ and everything in it");
    assert!(missing(&raw, &Folds::default()).is_empty());
}

#[test]
fn the_root_covers_everything_under_it() {
    let raw = request(json!({
        "pattern": "/**",
        "facts": [{"label": "Covers", "value": "/ and everything in it"}]
    }));
    assert!(missing(&raw, &Folds::default()).is_empty());
}

#[test]
fn a_share_root_can_be_named_with_or_without_its_closing_separator() {
    for folder in [r"\\server\share", r"\\server\share\"] {
        let raw = request(json!({
            "pattern": r"\\server\share\**",
            "facts": [{"label": "Covers", "value": format!("{folder} and everything in it")}]
        }));
        assert!(missing(&raw, &Folds::default()).is_empty(), "{folder}");
    }
}

#[test]
fn every_recorded_pending_tool_permission_names_what_it_allows() {
    fn check(value: &Value, at: &str, count: &mut usize) {
        match value {
            Value::Object(object) => {
                if value["kind"] == "tool_permission" && value["state"] == "pending" {
                    *count += 1;
                    let left = missing(value, &Folds::default());
                    assert!(
                        left.is_empty(),
                        "{at} ({}): {left:?}",
                        value["elicitationId"]
                    );
                }
                for (key, member) in object {
                    check(member, &format!("{at}/{key}"), count);
                }
            }
            Value::Array(values) => {
                for (i, member) in values.iter().enumerate() {
                    check(member, &format!("{at}/{i}"), count);
                }
            }
            _ => {}
        }
    }

    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let mut count = 0;
    for set in [
        "answer-history-v1.1",
        "answer-history-v1.4-pretag",
        "consent-phone-v1",
        "folder-choice-v1",
        "phone-ordinary-cards-v1.4",
        "served-time-v1",
        "session-cards-v1",
        "windows-paths-v1.2",
    ] {
        let mut files: Vec<_> = std::fs::read_dir(fixtures.join(set))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|file| file.extension().is_some_and(|ext| ext == "json"))
            .collect();
        files.sort();
        for file in files {
            let value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
            check(
                &value,
                &file.strip_prefix(&fixtures).unwrap().display().to_string(),
                &mut count,
            );
        }
    }
    assert!(count >= 51, "only {count} recorded cards were checked");
}
