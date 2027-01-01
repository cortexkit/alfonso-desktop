use alfonso_chat::list::shared::{Answer, Held, Taken};
use alfonso_wire::{clock::Zone, wire::transcript::LastRun};
use serde_json::Value;

fn read(name: &str) -> Value {
    let path = format!("{}/../../fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn from_page(page: &Value) -> LastRun {
    let page: Answer = serde_json::from_value(page.clone()).unwrap();
    let mut list = Held::new();
    assert_eq!(list.opened(&page), Taken::Done);
    serde_json::from_value(list.chat().unwrap().content["lastRun"].clone()).unwrap()
}

fn reset(run: &LastRun) -> Option<i64> {
    run.account_limit_reset().map(|reset| reset.resets_at_ms())
}

#[test]
fn a_hold_and_a_previous_completed_turn_are_not_delivery_receipts() {
    let replies = read("chat-pool-projections-1228/broca-pool-8708d283");
    for group in ["quota-hold", "reserve-hold", "previous"] {
        for mode in ["dated", "without-member", "count-only"] {
            let raw = &replies[group][mode]["lastRun"];
            let run: LastRun = serde_json::from_value(raw.clone()).unwrap();
            if group == "previous" {
                assert_eq!(raw, &replies["previous"]["dated"]["lastRun"]);
                assert_eq!(raw["state"], "completed");
                assert_eq!(reset(&run), None);
                continue;
            }
            let wait = if mode == "count-only" {
                604_800_000
            } else {
                259_200_000
            };
            assert_eq!(raw["awaits"]["nextMs"], 1_800_000_000_000_i64 + wait);
            assert_eq!(raw["error"]["resetsAtMs"], 4_102_444_800_000_i64);
            let expected = match mode {
                "dated" => Some(1_800_259_200_000),
                "count-only" if group == "reserve-hold" => None,
                _ => Some(4_102_444_800_000),
            };
            assert_eq!(reset(&run), expected, "{group} {mode}");
        }
    }
}

#[test]
fn public_chat_views_delivers_the_same_replies_without_pool_metadata() {
    fn remove_pool(value: &mut Value) -> usize {
        match value {
            Value::Object(map) => {
                usize::from(map.remove("poolReset").is_some())
                    + map.values_mut().map(remove_pool).sum::<usize>()
            }
            Value::Array(values) => values.iter_mut().map(remove_pool).sum(),
            _ => 0,
        }
    }
    let mut replies = read("chat-pool-projections-1228/broca-pool-8708d283");
    assert_eq!(remove_pool(&mut replies), 16);
    assert_eq!(read("chat-pool-projections-1228/broca-pool-012"), replies);
}

#[test]
fn projected_pool_reset() {
    let pages = read("chat-pool-projections-1228/thal-reset-103");
    assert_eq!(pages.as_object().unwrap().len(), 5);
    for (name, expected) in [
        ("gateway-hold", Some(1_900_000)),
        ("paused", Some(1_007_000)),
        ("reserve-1", None),
        ("reserve-2", None),
        ("reserve-3", Some(1_767_225_640_000)),
    ] {
        assert_eq!(reset(&from_page(&pages[name])), expected, "{name}");
    }
    for name in [
        "first_known_reset",
        "multiple_accounts_no_time",
        "one_account_no_time",
        "no_snapshot",
    ] {
        let recording = read(&format!("chat-list-pool-reset-v2/{name}"));
        for state in ["waiting", "ended"] {
            let expected = match (name, state) {
                ("first_known_reset", _) => Some(1_900_000_300_000),
                ("no_snapshot" | "one_account_no_time", "ended") => Some(1_900_086_400_000),
                _ => None,
            };
            assert_eq!(
                reset(&from_page(&recording[state])),
                expected,
                "{name} {state}"
            );
        }
    }
}

#[test]
fn a_reset_crossing_midnight_uses_the_readers_calendar() {
    let page = read("chat-pool-projections-1228/thal-reset-103");
    let reset = from_page(&page["reserve-3"]).account_limit_reset().unwrap();
    let at = 1_767_225_640_000;
    // At 00:00:40 UTC on New Year's Day, New York is still on December 31.
    let zone = Zone::Local;
    let text = |now, zone| {
        reset
            .sentence(now, zone, sentences::Language::English)
            .unwrap()
    };
    assert_eq!(text(at - 1, zone), "Next account reset in under a minute.");
    assert_eq!(reset.next_wake(at - 1, zone), Some(at));
    assert!(text(at, Zone::Utc).contains("00:00"));
    assert_eq!(reset.next_wake(at, zone), None);
    assert!(text(at + 86_400_000, Zone::Utc).contains("on Thu at 00:00"));
    if std::env::var("TZ").as_deref() == Ok("America/New_York") {
        assert!(text(at, zone).contains("19:00"));
        assert!(text(at + 86_400_000, zone).contains("on Wed at 19:00"));
    }
}
