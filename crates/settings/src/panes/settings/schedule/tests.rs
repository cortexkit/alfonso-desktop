use super::*;

fn daily(hour: u8, minute: u8) -> Schedule {
    Schedule::Daily(Time { hour, minute })
}

fn weekly(day: u8, hour: u8, minute: u8) -> Schedule {
    Schedule::Weekly(day, Time { hour, minute })
}

#[test]
fn an_empty_schedule_is_off_and_off_writes_empty() {
    assert_eq!(read(""), Schedule::Off);
    assert_eq!(Schedule::Off.cron(), "");
    let control = Control::of("");
    assert_eq!(control.choice, Choice::Off);
    assert_eq!(control.value(), Ok(String::new()));
}

#[test]
fn every_day_and_every_week_read_and_write_back_the_same_text() {
    for (text, schedule) in [
        ("0 3 * * *", daily(3, 0)),
        ("59 23 * * *", daily(23, 59)),
        ("5 0 * * *", daily(0, 5)),
        ("30 9 * * 1", weekly(1, 9, 30)),
        ("0 18 * * 6", weekly(6, 18, 0)),
        ("15 7 * * 0", weekly(0, 7, 15)),
    ] {
        assert_eq!(read(text), schedule, "{text}");
        assert_eq!(schedule.cron(), text, "{text}");
        let control = Control::of(text);
        assert_eq!(control.choice, schedule.choice(), "{text}");
        assert_eq!(control.value().as_deref(), Ok(text), "{text}");
        assert!(!control.differs_from(text), "{text}");
    }
}

#[test]
fn day_zero_and_day_seven_both_read_as_sunday_and_sunday_writes_zero() {
    assert_eq!(read("0 3 * * 0"), weekly(0, 3, 0));
    assert_eq!(read("0 3 * * 7"), weekly(0, 3, 0));
    assert_eq!(day_name(0), "Sunday");
    assert_eq!(day_name(7), "Sunday");
    assert_eq!(Control::of("0 3 * * 7").day, 0);
    assert_eq!(read("0 3 * * 7").cron(), "0 3 * * 0");
    assert_eq!(weekly(0, 3, 0).cron(), "0 3 * * 0");
}

#[test]
fn anything_but_the_exact_simple_forms_reads_as_custom_text_as_saved() {
    for text in [
        // Odd spacing.
        "0  3 * * *",
        " 0 3 * * *",
        "0 3 * * * ",
        "0\t3 * * *",
        // Numbers written another way, or out of range.
        "00 3 * * *",
        "0 03 * * *",
        "60 3 * * *",
        "0 24 * * *",
        "0 3 * * 8",
        "0 3 * * 01",
        // More than one day, steps, ranges and other fields.
        "0 3 * * 1-5",
        "0 3 * * 1,3",
        "*/15 * * * *",
        "0 3 1 * *",
        "0 3 * 6 *",
        "0 3 * *",
        "0 3 * * * *",
        "not a schedule",
    ] {
        assert_eq!(read(text), Schedule::Custom(text.to_owned()), "{text:?}");
        let control = Control::of(text);
        assert_eq!(control.choice, Choice::Custom, "{text:?}");
        assert_eq!(control.custom, text, "{text:?}");
        assert!(!control.differs_from(text), "{text:?}");
    }
}

#[test]
fn a_custom_schedule_writes_its_text_trimmed_and_otherwise_byte_for_byte() {
    let control = Control::of("*/5  1-3 * * 1,3");
    assert_eq!(control.value().as_deref(), Ok("*/5  1-3 * * 1,3"));
    let typed = Control {
        custom: "  0 3 * * *\n".into(),
        ..Control::of("*/5 * * * *")
    };
    assert_eq!(typed.value().as_deref(), Ok("0 3 * * *"));
    // Typed under Custom, a simple form stays Custom on the control.
    assert!(typed.differs_from("0 3 * * *"));
}

#[test]
fn a_time_field_drafts_only_an_exact_twenty_four_hour_time() {
    for good in ["00:00", "03:00", "23:59", "09:05"] {
        let control = Control {
            time: good.into(),
            ..Control::of("0 3 * * *")
        };
        assert!(control.value().is_ok(), "{good}");
    }
    for bad in [
        "", "3:00", "03:0", "24:00", "03:60", "0300", "03:0a", " 03:00", "03:00:00",
    ] {
        let control = Control {
            time: bad.into(),
            ..Control::of("0 3 * * *")
        };
        assert_eq!(control.value(), Err(words::SCHEDULE_TIME), "{bad:?}");
        let weekly = Control {
            choice: Choice::Weekly,
            ..control
        };
        assert_eq!(weekly.value(), Err(words::SCHEDULE_TIME), "{bad:?}");
    }
}

#[test]
fn each_choice_writes_its_cron_text() {
    let control = Control::of("");
    assert_eq!(
        control.choose(Choice::Daily).value().as_deref(),
        Ok("0 3 * * *")
    );
    let weekly = Control {
        day: 5,
        time: "21:45".into(),
        ..control.choose(Choice::Weekly)
    };
    assert_eq!(weekly.value().as_deref(), Ok("45 21 * * 5"));
    assert_eq!(weekly.choose(Choice::Off).value().as_deref(), Ok(""));
    let custom = Control {
        custom: "*/10 * * * *".into(),
        ..weekly.choose(Choice::Custom)
    };
    assert_eq!(custom.value().as_deref(), Ok("*/10 * * * *"));
}

#[test]
fn switching_from_custom_keeps_a_plain_time_or_starts_at_three() {
    let from = |text: &str, choice| Control::of(text).choose(choice);
    assert_eq!(from("30 4 * * 1-5", Choice::Daily).time, "04:30");
    assert_eq!(from("*/5 * * * *", Choice::Daily).time, "03:00");
    assert_eq!(from("0 3,15 * * *", Choice::Daily).time, "03:00");
    assert_eq!(from("05 4 * * *", Choice::Daily).time, "03:00");
    let weekly = from("15 6 1 * 5", Choice::Weekly);
    assert_eq!((weekly.time.as_str(), weekly.day), ("06:15", 5));
    assert_eq!(from("15 6 1 * 1-5", Choice::Weekly).day, 1);
    // Every day picked from Off starts at 03:00 too.
    assert_eq!(from("", Choice::Daily).time, "03:00");
}

#[test]
fn custom_picked_from_a_simple_form_starts_from_its_text() {
    let control = Control {
        time: "22:10".into(),
        ..Control::of("0 3 * * 2")
    };
    let custom = control.choose(Choice::Custom);
    assert_eq!(custom.custom, "10 22 * * 2");
    assert!(custom.differs_from("10 22 * * 2"));
    // A time that doesn't read leaves the text the control already held.
    let bad = Control {
        time: "2:10".into(),
        ..Control::of("0 3 * * 2")
    };
    assert_eq!(bad.choose(Choice::Custom).custom, "0 3 * * 2");
}

#[test]
fn only_a_string_marked_schedule_is_a_schedule() {
    use crate::wire::settings::decode_schema;
    use serde_json::json;
    let schema = decode_schema(
        json!({"module_id": "demo", "schema_digest": "demo", "schema": {
            "type": "object", "properties": {
                "when": {"type": "string", "x-ck-kind": "schedule"},
                "plain": {"type": "string"},
                "other": {"type": "string", "x-ck-kind": "something_new"},
                "count": {"type": "integer", "x-ck-kind": "schedule"},
            }
        }})
        .to_string()
        .as_bytes(),
    )
    .unwrap();
    let field = |pointer: &str| {
        schema
            .fields
            .iter()
            .find(|field| field.pointer == pointer)
            .unwrap()
    };
    assert!(marks(field("/when")));
    assert!(!marks(field("/plain")));
    assert!(!marks(field("/other")));
    assert!(!marks(field("/count")));
}
