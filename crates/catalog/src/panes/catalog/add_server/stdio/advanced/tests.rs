//! The Advanced values: what is shown first, what is written, and what a
//! field says of a number it can't take.

use super::*;
use crate::wire::settings::decode_schema;

fn schema() -> Schema {
    decode_schema(fixture_bytes!(
        "config-settings-v1/schema-mcp-access.reply.json"
    ))
    .expect("the recorded schema")
}

#[test]
fn the_defaults_come_from_the_schema_and_zero_is_none() {
    assert_eq!(Defaults::of(None), Defaults::default());
    let mut schema = schema();
    assert_eq!(Defaults::of(Some(&schema)), Defaults::default());
    let members = schema
        .raw
        .pointer_mut("/properties/servers/patternProperties")
        .and_then(Value::as_object_mut)
        .and_then(|patterns| patterns.values_mut().next())
        .and_then(|server| server.get_mut("properties"))
        .unwrap();
    members["deadline_ms"]["default"] = json!(0);
    members["idle_ttl_ms"]["default"] = json!(90_000);
    members["cache_tools_list"]["default"] = json!(false);
    let defaults = Defaults::of(Some(&schema));
    assert_eq!(defaults.deadline_ms, 120_000);
    let mut values = Advanced::new(defaults);
    assert_eq!(values.text(Field::Deadline), "120");
    assert_eq!(values.text(Field::Idle), "1.5", "shown as it is");
    assert_eq!(
        values.problem(Field::Idle),
        None,
        "and left alone it is fine"
    );
    assert_eq!(values.limits(), Limits::default());
    values.set_remember(true);
    assert_eq!(values.limits().cache_tools_list, Some(true));
}

#[test]
fn a_value_left_alone_is_not_written() {
    let mut values = Advanced::default();
    let shown: Vec<_> = Field::ALL
        .into_iter()
        .map(|field| values.text(field))
        .collect();
    assert_eq!(shown, ["120", "5", "4"]);
    assert!(values.remember());
    let written = |values: &Advanced| {
        let mut entry = Map::new();
        values.limits().write(&mut entry);
        Value::Object(entry)
    };
    assert_eq!(written(&values), json!({}));
    assert!(values.edit(Field::Deadline, "60"));
    assert!(
        !values.edit(Field::Deadline, "60"),
        "the same text is no change"
    );
    values.edit(Field::Idle, "1");
    values.edit(Field::Largest, " 16 ");
    assert!(values.set_remember(false));
    assert_eq!(
        written(&values),
        json!({
            "deadline_ms": 60_000,
            "idle_ttl_ms": 60_000,
            "frame_ceiling_bytes": 16_777_216,
            "cache_tools_list": false,
        })
    );
    assert_eq!(
        values.limits().lines(),
        [
            ("Time limit for one request", "60 seconds".to_owned()),
            ("Stop when idle for", "1 minute".to_owned()),
            ("Largest reply", "16 MB".to_owned()),
            ("Remember its tool list", "Off".to_owned()),
        ]
    );
    // Typed back to what it was, it is left alone again.
    values.edit(Field::Deadline, "0120");
    assert_eq!(values.limits().deadline_ms, None);
}

#[test]
fn only_a_whole_number_from_one_is_taken() {
    for (field, words) in [
        (
            Field::Deadline,
            "Enter a whole number of seconds, 1 or more.",
        ),
        (Field::Idle, "Enter a whole number of minutes, 1 or more."),
        (Field::Largest, "Enter a whole number of MB, 1 or more."),
    ] {
        let mut values = Advanced::default();
        for wrong in [
            "", " ", "0", "00", "-1", "+1", "1.5", "1,000", "2m", "\u{0663}",
        ] {
            values.edit(field, wrong);
            assert_eq!(values.problem(field), Some(words), "{wrong:?}");
            assert_eq!(
                values.limits(),
                Limits::default(),
                "{wrong:?} is never written"
            );
        }
        for large in ["99999999999999999", "99999999999999999999999"] {
            values.edit(field, large);
            assert_eq!(values.problem(field), Some(TOO_MUCH), "{large}");
        }
        values.edit(field, "1");
        assert_eq!(values.problem(field), None);
        assert_eq!(values.limits().of(field), Some(field.size()));
    }
}
