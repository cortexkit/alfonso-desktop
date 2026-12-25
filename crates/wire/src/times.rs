//! How a time or a span is worded on pages and in lists. Anything that
//! belongs to one page only stays with that page.

use chrono::{DateTime, Datelike as _, NaiveDate};

use crate::clock::Zone;
use crate::model::written_at;

/// An instant in the zone it is read in.
pub fn local(ms: i64, zone: Zone) -> Option<DateTime<Zone>> {
    zone.at(ms)
}

/// How many calendar days `then` is after `today`.
pub fn days_from(today: NaiveDate, then: NaiveDate) -> i64 {
    (then - today).num_days()
}

/// A day as the list words it: "Sat 5 Dec", with the year when it isn't
/// this year's.
pub fn day_words(at: &DateTime<Zone>, today: NaiveDate) -> String {
    if at.year() == today.year() {
        at.format("%a %-d %b").to_string()
    } else {
        at.format("%a %-d %b %Y").to_string()
    }
}

/// When a restore point was taken or a run started: "Today 03:12",
/// "Yesterday 03:05", "Sat 5 Dec 07:41".
pub fn when(ms: i64, now: i64, zone: Zone) -> String {
    let (Some(at), Some(today)) = (local(ms, zone), local(now, zone)) else {
        return String::new();
    };
    let clock = at.format("%H:%M");
    match days_from(today.date_naive(), at.date_naive()) {
        0 => format!("Today {clock}"),
        -1 => format!("Yesterday {clock}"),
        _ => format!("{} {clock}", day_words(&at, today.date_naive())),
    }
}

/// When a restore point was taken, within a sentence: "today at 08:00",
/// "yesterday at 03:05", "Sat 5 Dec at 07:41".
pub fn taken_at(ms: i64, now: i64, zone: Zone) -> String {
    let (Some(at), Some(today)) = (local(ms, zone), local(now, zone)) else {
        return String::new();
    };
    let clock = at.format("%H:%M");
    match days_from(today.date_naive(), at.date_naive()) {
        0 => format!("today at {clock}"),
        -1 => format!("yesterday at {clock}"),
        _ => format!("{} at {clock}", day_words(&at, today.date_naive())),
    }
}

/// How long a run took: "1 min 40 s", "45 s", "1 h 2 min".
pub fn duration(ms: i64) -> String {
    let seconds = (ms.max(0) + 500) / 1000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    match (hours, minutes) {
        (0, 0) => format!("{seconds} s"),
        (0, _) if seconds == 0 => format!("{minutes} min"),
        (0, _) => format!("{minutes} min {seconds} s"),
        (_, 0) => format!("{hours} h"),
        _ => format!("{hours} h {minutes} min"),
    }
}

/// When a reply in a thread was written: the time of day alone today,
/// "Yesterday" and the time the day before, else its day too.
pub fn reply_time(at: i64, now: i64, zone: Zone) -> String {
    let yesterday = zone
        .at(at)
        .zip(zone.at(now))
        .is_some_and(|(then, now)| now.date_naive().pred_opt() == Some(then.date_naive()));
    match zone.at(at).filter(|_| yesterday) {
        Some(then) => format!("Yesterday {}", then.format("%H:%M")),
        None => written_at(at, now, zone),
    }
}

/// When a flow runs, from the trigger Basal writes: a schedule comes as
/// "cron <expression>, <zone>" and reads as [`cron_words`] says it. Any
/// other trigger, and a schedule this app can't say better, stays as it came.
pub fn trigger_words(trigger: &str, viewer: &str) -> String {
    trigger
        .strip_prefix("cron ")
        .map(|rest| rest.split_once(", ").unwrap_or((rest, "")))
        .and_then(|(cron, zone)| cron_words(cron, Some(zone), viewer))
        .unwrap_or_else(|| trigger.to_owned())
}

/// A cron schedule in words: "Every 10 minutes", "Every 3 hours", "Daily at
/// 08:00", "Weekdays at 09:30" or "Every Monday at 09:30". A time of day is
/// the schedule's own wall time and names its zone (UTC when it names none)
/// unless that is `viewer`'s; an interval runs as often in every zone. None
/// for any other schedule.
pub fn cron_words(cron: &str, zone: Option<&str>, viewer: &str) -> Option<String> {
    const DAYS: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    let fields: Vec<&str> = cron.split_whitespace().collect();
    let [minute, hour, "*", "*", weekday] = fields.as_slice() else {
        return None;
    };
    let below = |text: &str, end: usize| {
        let digits = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
        text.parse::<usize>().ok().filter(|n| digits && *n < end)
    };
    let every = |field: &str, end| {
        let step = field.strip_prefix("*/")?;
        below(step, end).filter(|step| *step > 0)
    };
    let repeats = |count: usize, unit: &str| match count {
        1 => format!("Every {unit}"),
        _ => format!("Every {count} {unit}s"),
    };
    if *weekday == "*" {
        match (*minute, *hour) {
            ("*", "*") => return Some(repeats(1, "minute")),
            (minute, "*") => {
                return match every(minute, 60) {
                    Some(count) => Some(repeats(count, "minute")),
                    None => below(minute, 60).map(|_| repeats(1, "hour")),
                };
            }
            (minute, hour) => {
                if let Some(count) = every(hour, 24) {
                    return below(minute, 60).map(|_| repeats(count, "hour"));
                }
            }
        }
    }
    let (minute, hour) = (below(minute, 60)?, below(hour, 24)?);
    let days = match *weekday {
        "*" => "Daily".to_owned(),
        "1-5" => "Weekdays".to_owned(),
        // Sunday is both 0 and 7.
        day => format!("Every {}", DAYS[below(day, 8)? % 7]),
    };
    let words = format!("{days} at {hour:02}:{minute:02}");
    let zone = zone
        .map(str::trim)
        .filter(|zone| !zone.is_empty())
        .unwrap_or("UTC");
    Some(if zone == viewer {
        words
    } else {
        format!("{words} ({zone})")
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_schedule_reads_in_words() {
        for (trigger, said) in [
            // An interval runs as often in every zone, so it names none.
            ("cron * * * * *, UTC", "Every minute"),
            ("cron */10 * * * *, UTC", "Every 10 minutes"),
            ("cron 0 */3 * * *, Europe/Madrid", "Every 3 hours"),
            ("cron 15 * * * *, UTC", "Every hour"),
            // A time of day names its zone unless it is the reader's.
            ("cron 30 9 * * *, Europe/Madrid", "Daily at 09:30"),
            ("cron 30 9 * * *, UTC", "Daily at 09:30 (UTC)"),
            ("cron 30 9 * * 1-5, Europe/Madrid", "Weekdays at 09:30"),
            ("cron 0 8 * * 1, UTC", "Every Monday at 08:00 (UTC)"),
            ("cron 0 8 * * 7, UTC", "Every Sunday at 08:00 (UTC)"),
            // One that names no zone runs in UTC.
            ("cron 0 9 * * *", "Daily at 09:00 (UTC)"),
        ] {
            assert_eq!(super::trigger_words(trigger, "Europe/Madrid"), said);
        }
        // A shape this app can't say better, and a trigger that isn't a
        // schedule, stay as they came.
        for trigger in [
            "cron 0 9 1 * *, UTC",
            "cron 0 8 * * 1-6, UTC",
            "cron 0 8 * * MON-FRI, UTC",
            "cron 0 8,20 * * *, UTC",
            "cron 60 8 * * *, UTC",
            "cron 0 24 * * *, UTC",
            "cron 0 8 * * 8, UTC",
            "cron */0 * * * *, UTC",
            "cron 0 8 * *, UTC",
            "every 1 minute",
            "on plexus pull_request_review",
        ] {
            assert_eq!(super::trigger_words(trigger, "UTC"), trigger);
        }
    }
}
