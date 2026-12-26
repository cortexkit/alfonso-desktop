//! The calendar used to word an already known time.

use chrono::{
    DateTime, FixedOffset, Local, MappedLocalTime, NaiveDate, NaiveDateTime, Offset, TimeZone, Utc,
};

#[derive(Clone, Copy, Debug, Default)]
pub enum Zone {
    #[default]
    Local,
    Utc,
}

impl Zone {
    pub fn at(self, ms: i64) -> Option<DateTime<Self>> {
        self.timestamp_millis_opt(ms).single()
    }
}

/// Keep the zone as well as the offset: a calendar may cross a daylight-saving
/// change, so a date on another day must ask the zone for its own offset.
#[derive(Clone, Copy, Debug)]
pub struct ZoneOffset(Zone, FixedOffset);

impl Offset for ZoneOffset {
    fn fix(&self) -> FixedOffset {
        self.1
    }
}

impl std::fmt::Display for ZoneOffset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.1.fmt(f)
    }
}

impl TimeZone for Zone {
    type Offset = ZoneOffset;

    fn from_offset(offset: &Self::Offset) -> Self {
        offset.0
    }

    fn offset_from_local_date(&self, local: &NaiveDate) -> MappedLocalTime<Self::Offset> {
        match self {
            Self::Local => Local
                .offset_from_local_date(local)
                .map(|offset| ZoneOffset(*self, offset)),
            Self::Utc => Utc
                .offset_from_local_date(local)
                .map(|offset| ZoneOffset(*self, offset.fix())),
        }
    }

    fn offset_from_local_datetime(&self, local: &NaiveDateTime) -> MappedLocalTime<Self::Offset> {
        match self {
            Self::Local => Local
                .offset_from_local_datetime(local)
                .map(|offset| ZoneOffset(*self, offset)),
            Self::Utc => Utc
                .offset_from_local_datetime(local)
                .map(|offset| ZoneOffset(*self, offset.fix())),
        }
    }

    fn offset_from_utc_date(&self, utc: &NaiveDate) -> Self::Offset {
        ZoneOffset(
            *self,
            match self {
                Self::Local => Local.offset_from_utc_date(utc),
                Self::Utc => Utc.offset_from_utc_date(utc).fix(),
            },
        )
    }

    fn offset_from_utc_datetime(&self, utc: &NaiveDateTime) -> Self::Offset {
        ZoneOffset(
            *self,
            match self {
                Self::Local => Local.offset_from_utc_datetime(utc),
                Self::Utc => Utc.offset_from_utc_datetime(utc).fix(),
            },
        )
    }
}

/// A time of day, such as "14:05", in the computer's time zone.
pub fn clock(ms: i64, zone: Zone) -> String {
    clock_format(ms, "%H:%M", zone)
}

/// A local time of day including seconds, for a message-by-message log.
pub fn clock_seconds(ms: i64, zone: Zone) -> String {
    clock_format(ms, "%H:%M:%S", zone)
}

fn clock_format(ms: i64, format: &str, zone: Zone) -> String {
    zone.at(ms)
        .map(|t| t.format(format).to_string())
        .unwrap_or_default()
}

/// A day, such as "24 Oct", in the computer's time zone.
pub fn day(ms: i64, zone: Zone) -> String {
    clock_format(ms, "%-d %b", zone)
}

/// The calendar day `ms` falls on, for telling days apart.
pub fn day_of(ms: i64, zone: Zone) -> Option<chrono::NaiveDate> {
    zone.at(ms).map(|t| t.date_naive())
}

/// When a message was written, as the line beside it says it: the time of
/// day alone for one written today ("17:26"), and the day before it for an
/// older one ("12 Nov 17:26"), with the year when that isn't this year. In
/// the computer's time zone; `now` tells today from other days.
pub fn written_at(ms: i64, now: i64, zone: Zone) -> String {
    dated(ms, now, zone, "%H:%M")
}

/// From when something can be done, in the form of [`written_at`]: the moment
/// `ms`, rounded up to a whole minute, because in the minute it falls in it can
/// still be too early.
pub fn from_minute(ms: i64, now: i64, zone: Zone) -> String {
    written_at(ms.saturating_add(59_999), now, zone)
}

/// [`written_at`] with the seconds, for a message-by-message log:
/// "17:26:05" today, "12 Nov 17:26:05" on another day.
pub fn written_at_seconds(ms: i64, now: i64, zone: Zone) -> String {
    dated(ms, now, zone, "%H:%M:%S")
}

/// The rule of [`written_at`], with `time` the format of the time of day.
fn dated(ms: i64, now: i64, zone: Zone, time: &str) -> String {
    let (Some(then), Some(now)) = (zone.at(ms), zone.at(now)) else {
        return String::new();
    };
    use chrono::Datelike as _;
    let format = if then.date_naive() == now.date_naive() {
        time.to_owned()
    } else if then.year() == now.year() {
        format!("%-d %b {time}")
    } else {
        format!("%-d %b %Y {time}")
    };
    then.format(&format).to_string()
}

#[cfg(test)]
mod written_at_tests {
    use super::{clock, day, written_at};

    #[test]
    fn today_reads_as_the_time_and_other_days_name_the_day() {
        let day_ms = 86_400_000;
        // Noon local time, so a day either side stays on its own date
        // whatever the computer's time zone.
        let now = chrono::Local::now()
            .date_naive()
            .and_hms_opt(12, 0, 0)
            .unwrap()
            .and_local_timezone(chrono::Local)
            .unwrap()
            .timestamp_millis();
        assert_eq!(
            written_at(now - 60_000, now, super::Zone::Local),
            clock(now - 60_000, super::Zone::Local)
        );
        let yesterday = now - day_ms;
        assert_eq!(
            written_at(yesterday, now, super::Zone::Local),
            format!(
                "{} {}",
                day(yesterday, super::Zone::Local),
                clock(yesterday, super::Zone::Local)
            )
        );
        let long_ago = now - 400 * day_ms;
        let said = written_at(long_ago, now, super::Zone::Local);
        let year = chrono::DateTime::from_timestamp_millis(long_ago)
            .unwrap()
            .with_timezone(&chrono::Local)
            .format("%Y")
            .to_string();
        assert!(said.contains(&year), "{said} doesn't name its year");
        assert!(
            said.ends_with(&clock(long_ago, super::Zone::Local)),
            "{said}"
        );
    }

    /// Milliseconds at a moment in UTC, so the words are known exactly.
    fn utc(y: i32, m: u32, d: u32, h: u32, min: u32, s: u32) -> i64 {
        chrono::NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(h, min, s)
            .unwrap()
            .and_utc()
            .timestamp_millis()
    }

    #[test]
    fn a_moment_from_which_something_holds_is_never_said_too_early() {
        use super::from_minute;
        let zone = super::Zone::Utc;
        let now = utc(2026, 12, 4, 18, 0, 0);
        let at = |hour, minute, second| utc(2026, 12, 4, hour, minute, second);
        assert_eq!(from_minute(at(19, 26, 0), now, zone), "19:26");
        assert_eq!(from_minute(at(19, 26, 0) + 1, now, zone), "19:27");
        assert_eq!(from_minute(at(19, 26, 59), now, zone), "19:27");
        assert_eq!(from_minute(at(23, 59, 1), now, zone), "5 Dec 00:00");
    }

    #[test]
    fn the_seconds_form_follows_the_same_rule_of_days_and_years() {
        use super::written_at_seconds;
        let zone = super::Zone::Utc;
        let now = utc(2026, 12, 4, 18, 0, 0);
        assert_eq!(
            written_at_seconds(utc(2026, 12, 4, 17, 26, 5), now, zone),
            "17:26:05"
        );
        assert_eq!(
            written_at_seconds(utc(2026, 11, 12, 17, 26, 5), now, zone),
            "12 Nov 17:26:05"
        );
        assert_eq!(
            written_at_seconds(utc(2025, 11, 12, 17, 26, 5), now, zone),
            "12 Nov 2025 17:26:05"
        );
        assert_eq!(
            written_at(utc(2025, 11, 12, 17, 26, 5), now, zone),
            "12 Nov 2025 17:26"
        );
    }
}
