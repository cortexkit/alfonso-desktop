use serde_json::{Value, json};

use super::*;

fn turn_on() -> Value {
    serde_json::from_str(fixture!("ability-access-v8/ability-turn-on.json")).unwrap()
}

#[test]
fn an_ability_cards_picks_read_through_the_shared_reader() {
    let sections = sections(&turn_on()["params"]["card_picks"]["sections"]).unwrap();
    assert_eq!(sections.len(), 1);
    let calendar = &sections[0];
    assert_eq!(calendar.key, "calendar");
    assert_eq!(calendar.label, "Calendars it may read");
    assert_eq!((calendar.min, calendar.max), (0, 1));
    assert_eq!(calendar.options[0].id, "s898b9c42b6ecab7008ef9553");
    assert_eq!(calendar.options[0].label, "Work");
    assert_eq!(
        calendar.item_noun.as_deref(),
        Some("calendar"),
        "the pinned turn-on card names what its list holds"
    );
    assert!(!calendar.one());
}

#[test]
fn approvals_records_read_with_their_camel_case_members() {
    let cases: Value =
        serde_json::from_str(fixture!("consent-card-picks-v1.1/cases.json")).unwrap();
    let record = &cases["desktop_pending"]["reply"]["body"]["result"];
    let read = sections(&record["cardPicks"]["sections"]).unwrap();
    assert_eq!(read.len(), 2);
    assert_eq!((read[0].min, read[0].max), (1, 2));
    assert_eq!((read[1].min, read[1].max), (0, 1));
    // A noun, once sent, is read in either spelling.
    let mut later = record["cardPicks"]["sections"].clone();
    later[0]["itemNoun"] = json!("calendar");
    later[1]["item_noun"] = json!("chat");
    let read = sections(&later).unwrap();
    assert_eq!(read[0].item_noun.as_deref(), Some("calendar"));
    assert_eq!(read[1].item_noun.as_deref(), Some("chat"));
}

#[test]
fn lists_that_cant_say_exactly_what_was_picked_are_unusable() {
    let section = |key: &str, min: u32, max: u32, ids: &[&str]| {
        json!({
            "key": key, "label": "L", "min": min, "max": max,
            "options": ids.iter().map(|id| json!({"id": id, "label": id})).collect::<Vec<_>>(),
        })
    };
    assert!(sections(&json!([section("a", 0, 1, &["x"])])).is_ok());
    for bad in [
        json!([section("a", 0, 1, &["x"]), section("a", 0, 1, &["y"])]),
        json!([section("a", 0, 2, &["x", "x"])]),
        json!([section("a", 2, 1, &["x", "y"])]),
        json!([section("a", 0, 0, &["x"])]),
        json!([section("", 0, 1, &["x"])]),
        json!({"sections": []}),
        json!([{"key": "a", "min": 0, "max": 1, "options": []}]),
    ] {
        assert!(sections(&bad).is_err(), "{bad}");
    }
}

#[test]
fn selections_name_every_section_and_only_offered_ids_in_picked_order() {
    let read = sections(&json!([
        {"key": "a", "label": "A", "min": 1, "max": 2,
         "options": [{"id": "x", "label": "X"}, {"id": "y", "label": "Y"}]},
        {"key": "b", "label": "B", "min": 0, "max": 1,
         "options": [{"id": "z", "label": "Z"}]},
    ]))
    .unwrap();
    let picked = Selections::from([
        (
            "a".to_owned(),
            vec!["y".to_owned(), "gone".to_owned(), "x".to_owned()],
        ),
        ("old".to_owned(), vec!["z".to_owned()]),
    ]);
    let sent = selections(&read, &picked);
    assert_eq!(
        sent,
        Selections::from([
            ("a".to_owned(), vec!["y".to_owned(), "x".to_owned()]),
            ("b".to_owned(), vec![]),
        ])
    );
    assert!(meets(&read, &sent));
    assert!(!meets(&read, &selections(&read, &Selections::new())));
}
