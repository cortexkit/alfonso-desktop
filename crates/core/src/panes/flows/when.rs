//! When a flow runs, in words. The Flows page shows them, and so does the page
//! that lists the flows, skills and files of one agent (a Fonso).
//!
//! The run facts Basal sends beside a flow's trigger (`when`) give the words
//! of a simple schedule or of one event. A Basal that sends none leaves its
//! trigger to be read, whose schedules and single events have a fixed form.
//! Anything else shows as Basal wrote it.

use chrono::Datelike as _;

use super::{NameClock, module_name};
use crate::clock::Zone;
use crate::model::{clock, day};
use crate::times::{cron_words, trigger_words};
use crate::wire::flows::{Event, Flow, Schedule, When};
use crate::wire::health::ModuleNames;

/// The events said in words of their own, by the module that sends each and
/// the event's name: the ones whose meaning is confirmed.
const EVENTS: [(&str, &str, &str); 2] = [
    (
        "plexus",
        "pull_request_review",
        "A pull request gets feedback",
    ),
    (
        "magic-context",
        "memory_keeper_list",
        "When Magic Context sends its memory review",
    ),
];

/// What Basal's typed run facts say starts a flow.
pub(crate) enum Shape<'w> {
    Schedule(&'w Schedule),
    Events(&'w [Event]),
    /// A schedule and events together, or neither.
    Other,
}

pub(crate) fn shape(when: &When) -> Shape<'_> {
    let events = when.events.as_deref().filter(|events| !events.is_empty());
    match (&when.schedule, events) {
        (Some(schedule), None) => Shape::Schedule(schedule),
        (None, Some(events)) => Shape::Events(events),
        _ => Shape::Other,
    }
}

/// The instant at which `flow` runs, when it runs at one instant alone.
pub(super) fn only_time(flow: &Flow) -> Option<i64> {
    let schedule = flow.display.when.as_ref()?.schedule.as_ref()?;
    (schedule.cron.is_none() && schedule.interval.is_none())
        .then(|| schedule.at_ms())
        .flatten()
}

pub const TIME_PASSED: &str = "Scheduled time passed";

/// A one-time schedule can be in the past with no completed run. Allow
/// three minutes for a late start before saying the scheduled time passed;
/// the listing doesn't tell us whether a late run is already pending.
pub(crate) fn missed(flow: &Flow, now: i64) -> bool {
    const LATE_MS: i64 = 3 * 60 * 1000;
    flow.state == "enabled"
        && flow.hold.is_none()
        && flow.last_run.is_none()
        && only_time(flow).is_some_and(|at| at.saturating_add(LATE_MS) < now)
}

/// The viewer's time zone by its IANA name, such as "Europe/Madrid", which a
/// schedule's own zone is compared with. Tests and pictures run in UTC.
pub fn zone_name(zone: Zone) -> String {
    match zone {
        Zone::Utc => "UTC".to_owned(),
        Zone::Local => crate::analytics::spend::zone(),
    }
}

/// When the flow runs: short words for a simple schedule or one event, else
/// the trigger as Basal wrote it. None when Basal wrote none.
pub fn when_words(
    flow: &Flow,
    clock_at: NameClock,
    zone_name: &str,
    names: &ModuleNames,
) -> Option<String> {
    let trigger = filled(flow, &flow.trigger);
    let supplied = || (!trigger.trim().is_empty()).then(|| trigger.clone());
    let words = match &flow.display.when {
        None => supplied().map(|trigger| read_trigger(&trigger, zone_name, names)),
        Some(when) => match shape(when) {
            Shape::Schedule(schedule) => {
                let part = |part: &Option<String>| part.as_deref().map(|part| filled(flow, part));
                let schedule = Schedule {
                    cron: part(&schedule.cron),
                    interval: part(&schedule.interval),
                    at: part(&schedule.at),
                    tz: part(&schedule.tz),
                };
                schedule_words(&schedule, clock_at, zone_name)
            }
            Shape::Events([event]) => Some(event_words(event, names)),
            Shape::Events(_) | Shape::Other => None,
        }
        .or_else(supplied),
    };
    words.map(|words| {
        if words.contains(PLACEHOLDER) {
            UNKNOWN_TIME.to_owned()
        } else {
            words
        }
    })
}

/// How a template's manifest names a value that each copy brings: "$params.at".
const PLACEHOLDER: &str = "$params.";
/// Said for a schedule whose values the service didn't fill in.
const UNKNOWN_TIME: &str = "On a schedule that isn\u{2019}t shown here yet";

/// `text` with the values that `flow` was set up with in the places its
/// template keeps for them. A flow that a persona brings can come with the
/// template's own text. A name without a value stays.
fn filled(flow: &Flow, text: &str) -> String {
    let mut text = text.to_owned();
    if !text.contains(PLACEHOLDER) {
        return text;
    }
    let values = flow.display.params.iter().flatten();
    let mut values: Vec<_> = values
        .filter_map(|(name, value)| Some((name, value.as_str()?)))
        .collect();
    // The longer name first: "at" also begins "at_night".
    values.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
    for (name, value) in values {
        text = text.replace(&format!("{PLACEHOLDER}{name}"), value);
    }
    text
}

/// A trigger with no run facts beside it. Basal writes one event as
/// "on <module> <event>".
fn read_trigger(trigger: &str, zone_name: &str, names: &ModuleNames) -> String {
    let parts: Vec<&str> = trigger.split_whitespace().collect();
    match parts.as_slice() {
        ["on", module, name] => event_words(
            &Event {
                module: (*module).to_owned(),
                name: (*name).to_owned(),
            },
            names,
        ),
        _ => trigger_words(trigger, zone_name),
    }
}

/// A simple schedule in words: "Every 5 minutes" for an interval in
/// seconds, minutes, hours or days; "Tomorrow at 10:00", or the date and
/// time, for one instant, in the viewer's calendar; and what
/// [`cron_words`] says of a cron. None for any other schedule.
pub fn schedule_words(schedule: &Schedule, clock_at: NameClock, zone_name: &str) -> Option<String> {
    match (&schedule.cron, &schedule.interval, &schedule.at) {
        (Some(cron), None, None) => cron_words(cron, schedule.tz.as_deref(), zone_name),
        (None, Some(interval), None) => interval_words(interval),
        (None, None, Some(_)) => instant(schedule.at_ms()?, clock_at),
        _ => None,
    }
}

/// "Every minute" or "Every 5 minutes", for an interval written as a whole
/// number and one unit: `s`, `m`, `h` or `d`.
fn interval_words(interval: &str) -> Option<String> {
    if interval.len() < 2 || !interval.is_ascii() {
        return None;
    }
    let (count, unit) = interval.split_at(interval.len() - 1);
    let unit = match unit {
        "s" => "second",
        "m" => "minute",
        "h" => "hour",
        "d" => "day",
        _ => return None,
    };
    let digits = count.bytes().all(|byte| byte.is_ascii_digit());
    match count.parse::<u64>().ok().filter(|_| digits)? {
        0 => None,
        1 => Some(format!("Every {unit}")),
        count => Some(format!("Every {count} {unit}s")),
    }
}

/// One event in words: what it means where that is known, else its own name
/// and the module that sends it, by the name the person knows it by.
pub fn event_words(event: &Event, names: &ModuleNames) -> String {
    let known = EVENTS
        .iter()
        .find(|(module, name, _)| event.module == *module && event.name == *name);
    if let Some((_, _, words)) = known {
        return (*words).to_owned();
    }
    let module = crate::module_names::plain(&event.module)
        .map_or_else(|| module_name(names, &event.module), str::to_owned);
    format!("An event from {module}: {}", event.name)
}

/// An instant in the viewer's calendar: "Tomorrow at 10:00", or its date
/// and time, "1 May at 00:30", with the year when it isn't this year's.
pub fn instant(ms: i64, clock_at: NameClock) -> Option<String> {
    let (at, now) = (clock_at.zone.at(ms)?, clock_at.zone.at(clock_at.now)?);
    let time = clock(ms, clock_at.zone);
    if (at.date_naive() - now.date_naive()).num_days() == 1 {
        return Some(format!("Tomorrow at {time}"));
    }
    let date = day(ms, clock_at.zone);
    Some(if at.year() == now.year() {
        format!("{date} at {time}")
    } else {
        format!("{date} {} at {time}", at.year())
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const CLOCK: NameClock = NameClock {
        now: 0,
        zone: Zone::Utc,
    };

    /// The first flow of the recorded overview `sample`, with `change` made to
    /// it as Basal sends it.
    fn flow(sample: &str, change: impl FnOnce(&mut serde_json::Value)) -> Flow {
        let mut reply: serde_json::Value = serde_json::from_str(sample).unwrap();
        change(&mut reply["flows"][0]);
        let (overview, unread) = crate::wire::flows::overview(&reply).unwrap();
        assert!(unread.is_empty(), "{unread:?}");
        overview.flows.into_iter().next().unwrap()
    }

    fn said(flow: &Flow) -> Option<String> {
        when_words(flow, CLOCK, "UTC", &ModuleNames::default())
    }

    /// An event reads in words, with Basal's run facts or, from an older
    /// Basal, without them; one this app doesn't know by its own name and
    /// the module's plain one.
    #[test]
    fn an_event_reads_in_words_known_or_not() {
        const SAMPLE: &str = fixture!("flows-phone-v1/overview-managed-by-persona.json");
        let known = Some("A pull request gets feedback".to_owned());
        assert_eq!(said(&flow(SAMPLE, |_| {})), known);
        let old = |flow: &mut serde_json::Value| {
            flow.as_object_mut().unwrap().remove("when");
        };
        assert_eq!(said(&flow(SAMPLE, old)), known);
        let other = Some("An event from Service Connections: issue_opened".to_owned());
        let renamed = |flow: &mut serde_json::Value| {
            flow["when"]["events"][0]["name"] = json!("issue_opened");
            flow["trigger"] = json!("on plexus issue_opened");
        };
        assert_eq!(said(&flow(SAMPLE, renamed)), other);
        assert_eq!(
            said(&flow(SAMPLE, |flow| {
                renamed(flow);
                old(flow);
            })),
            other
        );
        // A trigger of another form stays as it came.
        let odd = |flow: &mut serde_json::Value| {
            old(flow);
            flow["trigger"] = json!("on plexus a, on plexus b");
        };
        assert_eq!(
            said(&flow(SAMPLE, odd)).as_deref(),
            Some("on plexus a, on plexus b")
        );
        // Without a trigger or run facts, nothing is said.
        let none = |flow: &mut serde_json::Value| {
            old(flow);
            flow["trigger"] = json!("");
        };
        assert_eq!(said(&flow(SAMPLE, none)), None);
    }
}
