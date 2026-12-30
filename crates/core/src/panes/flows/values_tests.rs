//! The values a copy was set up with, in its details, and a flow whose one
//! time is over.

use serde_json::{Value, json};

use super::values::values;
use super::*;
use crate::wire::flows;

const MINUTE: i64 = 60_000;
/// 1 May 2026, 00:00 UTC.
const MIDNIGHT: i64 = 1_777_593_600_000;

/// The recorded reminder, which runs at half past twelve that night, with
/// `change` made to it as Basal sends it.
fn reminder(change: impl FnOnce(&mut Value)) -> Flow {
    let mut reply: Value =
        serde_json::from_str(fixture!("flows-phone-v1.13/overview-own-remind-at.json")).unwrap();
    change(&mut reply["flows"][0]);
    let (overview, unread) = flows::overview(&reply).unwrap();
    assert!(unread.is_empty(), "{unread:?}");
    overview.flows.into_iter().next().unwrap()
}

/// Flows whose template for a reminder asks for `params`.
fn asking(params: Value) -> Flows {
    let mut held = Flows::default();
    held.templates = Some(flows::templates(&json!({"templates": [
        {"name": "remind-at", "version": 1, "params": params},
    ]})));
    held
}

fn at() -> NameClock {
    NameClock {
        now: MIDNIGHT,
        zone: Zone::Utc,
    }
}

fn lines(found: &values::Values) -> Vec<(&str, &str)> {
    found
        .lines
        .iter()
        .map(|fact| (&*fact.label, fact.value.as_str()))
        .collect()
}

/// A value stands under its template's title for it, with the template's
/// word for a choice; one without a title under its own name in words. The
/// time a flow runs at has a line already.
#[test]
fn a_copys_values_read_in_its_templates_words() {
    let held = asking(json!([
        {"name": "note", "title": "Note"},
        {"name": "at", "title": "When"},
        {"name": "tone", "title": "Tone", "labels": {"short": "Quick"}},
    ]));
    let flow = reminder(|row| {
        row["params"] = json!({
            "at": "2026-05-01T00:30:00Z",
            "main_branch": "master",
            "note": "Pay the electricity bill",
            "often": true,
            "quiet_until": "2026-05-02T08:00:00Z",
            "tone": "short",
            "unset": null,
            "watch": ["reviews", "comments"],
        });
    });
    let found = values(&held, &flow, &Model::sample(0), at());
    assert_eq!(
        lines(&found),
        [
            ("Note", "Pay the electricity bill"),
            ("Tone", "Quick"),
            ("Main branch", "master"),
            ("Often", "Yes"),
            ("Quiet until", "Tomorrow at 08:00"),
            ("Watch", "reviews, comments"),
        ]
    );
    assert!(found.long.is_empty());
}

/// Words that don't fit beside their name get a section above everything
/// that copies of one template share.
#[test]
fn what_a_reminder_says_at_length_stands_first() {
    let note = "Call the dentist about Thursday, and ask whether the X-ray from May is enough.";
    let mut held = asking(json!([{"name": "note", "title": "Note"}]));
    let flow = reminder(|row| row["params"] = json!({"note": note}));
    pick(&mut held, flow.id.clone());
    held.lists.insert(
        None,
        Ok(Overview {
            flows: vec![flow],
            ..Overview::default()
        }),
    );
    let model = Model::sample(0);
    let names = ModuleNames::default();
    let selection = Selection {
        query: "",
        alone: false,
        clock: at(),
    };
    let view = details(
        &held,
        selection,
        &model,
        &names,
        MIDNIGHT,
        Instant::now(),
        Zone::Utc,
    )
    .ok()
    .unwrap();
    let Some(Section::Value { name, words }) = view.sections.first() else {
        panic!("the note comes first");
    };
    assert_eq!((name.as_str(), words.as_str()), ("Note", note));
}

#[test]
fn same_title_reminders_show_their_own_scheduled_time_in_the_list() {
    let mut held = Flows::default();
    let name = json!({"text": "Reminder", "parts": [{"text": "Reminder"}]});
    let first = reminder(|row| row["name"] = name.clone());
    let second = reminder(|row| {
        row["name"] = name;
        row["flow_id"] = json!("a-second-reminder");
        row["when"]["schedule"]["at"] = json!("2026-05-01T00:45:00Z");
    });
    held.lists.insert(
        None,
        Ok(Overview {
            flows: vec![first, second],
            ..Overview::default()
        }),
    );
    held.opened
        .insert(crate::wire::flows::GroupKey("remind-at".into()));
    let mut model = Model::sample(0);
    model.now = MIDNIGHT;
    let list = list(&held, &model, &ModuleNames::default(), "", at())
        .ok()
        .unwrap();
    let mut rows: Vec<_> = list
        .items
        .iter()
        .filter_map(|row| match row {
            ListItem::Flow(card) => Some(card),
            _ => None,
        })
        .collect();
    rows.sort_by(|a, b| a.id.cmp(&b.id));
    let [second, first] = rows.as_slice() else {
        panic!("expected both reminders");
    };
    assert_eq!(first.title, "Reminder");
    assert_eq!(second.title, "Reminder");
    for (row, time) in [(first, "1 May at 00:30"), (second, "1 May at 00:45")] {
        let line = row.quiet();
        assert!(line.starts_with(&format!("Waiting · {time}")), "{line}");
        assert_eq!(line.matches(time).count(), 1);
        assert!(row.spoken().contains(time));
    }
}

/// After a short delay, describe the schedule rather than guessing whether
/// a reminder has started.
#[test]
fn a_reminder_whose_time_went_by_unused_waits_no_longer() {
    let half_past = MIDNIGHT + 30 * MINUTE;
    let says = |flow: &Flow, now| {
        let mut model = Model::sample(0);
        model.now = now;
        display_state(flow, &model)
    };
    let flow = reminder(|_| {});
    assert_eq!(says(&flow, half_past - MINUTE), "Waiting");
    assert_eq!(says(&flow, half_past + 2 * MINUTE), "Waiting");
    assert_eq!(says(&flow, half_past + 4 * MINUTE), "Scheduled time passed");
    // One that repeats has a next time, whatever its first one was.
    let often = reminder(|row| row["when"] = json!({"schedule": {"interval": "5m"}}));
    assert_eq!(says(&often, half_past + 4 * MINUTE), "Waiting");
    let paused = reminder(|row| row["state"] = json!("disabled"));
    assert_ne!(
        says(&paused, half_past + 4 * MINUTE),
        "Scheduled time passed"
    );
}

/// A flow that a persona brings can come with its template's own text in the
/// place of the time. Its own values fill it in; without them the page says
/// that it doesn't know the time, and never shows the text.
#[test]
fn a_schedule_never_shows_its_templates_placeholders() {
    let runs = |params: Value, typed: bool| {
        let flow = reminder(|row| {
            row["trigger"] = json!("cron $params.at, $params.zone");
            row["params"] = params;
            row["when"] = if typed {
                json!({"schedule": {"cron": "$params.at", "tz": "$params.zone"}})
            } else {
                Value::Null
            };
        });
        when_words(&flow, at(), "UTC", &ModuleNames::default())
    };
    for typed in [true, false] {
        assert_eq!(
            runs(
                json!({"at": "30 9 * * 1-5", "zone": "Europe/Madrid"}),
                typed
            )
            .as_deref(),
            Some("Weekdays at 09:30 (Europe/Madrid)"),
        );
        assert_eq!(
            runs(json!({}), typed).as_deref(),
            Some("On a schedule that isn\u{2019}t shown here yet"),
        );
    }
}
