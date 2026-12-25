use chrono::{DateTime, Datelike};

use crate::wire::spend_limits::Status;

const LABEL_OFFSET_MS: i64 = 48 * 60 * 60 * 1_000;

/// The Spending Tracker's current month label, reporting zone and known reset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Period {
    month: String,
    time_zone: String,
    resets_at_ms: i64,
}

impl Period {
    /// Labels the tracker's reported monthly reset without estimating one.
    pub fn from_status(status: &Status, wall_now_ms: i64) -> Option<Self> {
        let time_zone = status
            .time_zone
            .as_deref()
            .filter(|zone| !zone.trim().is_empty())?;
        let resets_at_ms = status.overall.month.as_ref()?.resets_at_ms?;
        if resets_at_ms <= wall_now_ms {
            return None;
        }

        // Local midnight can fall on either side of the UTC month boundary.
        // Step back into the month that is ending without changing the reset.
        let label = DateTime::from_timestamp_millis(resets_at_ms.checked_sub(LABEL_OFFSET_MS)?)?;
        let year = label.year();
        if !(1..=9999).contains(&year) {
            return None;
        }
        Some(Self {
            month: format!("{year:04}-{:02}", label.month()),
            time_zone: time_zone.to_owned(),
            resets_at_ms,
        })
    }

    pub fn month(&self) -> &str {
        &self.month
    }

    pub fn time_zone(&self) -> &str {
        &self.time_zone
    }

    pub fn resets_at_ms(&self) -> i64 {
        self.resets_at_ms
    }

    pub fn matches(&self, month: &str, time_zone: &str) -> bool {
        self.month == month && self.time_zone == time_zone
    }
}

#[cfg(test)]
mod tests {
    use chrono::{TimeZone, Utc};
    use serde_json::{Value, json};

    use super::*;
    use crate::wire::spend_limits::status_reply;

    const STATUS: &[u8] = fixture_bytes!("budget-owner-v1.2/status-day-one.reply.json");

    fn edited_status(edit: impl FnOnce(&mut Value)) -> Status {
        let mut reply: Value = serde_json::from_slice(STATUS).unwrap();
        edit(&mut reply["result"]);
        status_reply(&serde_json::to_vec(&reply).unwrap())
            .unwrap()
            .0
    }

    fn ms(time: &str) -> i64 {
        DateTime::parse_from_rfc3339(time)
            .unwrap()
            .timestamp_millis()
    }

    #[test]
    fn labels_the_recorded_monthly_reset() {
        let (status, _) = status_reply(STATUS).unwrap();
        let period = Period::from_status(&status, ms("2026-01-03T00:00:00Z")).unwrap();
        assert_eq!(period.month(), "2026-01");
        assert_eq!(period.time_zone(), "UTC");
        assert_eq!(period.resets_at_ms(), ms("2026-02-01T00:00:00Z"));
    }

    #[test]
    fn labels_resets_east_and_west_of_utc_across_the_year_boundary() {
        for (reset, zone) in [
            ("2026-01-01T00:00:00+14:00", "Pacific/Kiritimati"),
            ("2026-01-01T00:00:00-11:00", "Pacific/Pago_Pago"),
        ] {
            let reset = ms(reset);
            let status = edited_status(|reply| {
                reply["time_zone"] = json!(zone);
                reply["overall"]["month"]["resets_at_ms"] = json!(reset);
            });
            let period = Period::from_status(&status, reset - 1).unwrap();
            assert_eq!(period.month(), "2025-12", "zone {zone}");
            assert_eq!(period.time_zone(), zone);
            assert_eq!(period.resets_at_ms(), reset);
        }
    }

    #[test]
    fn label_changes_at_exactly_48_hours_after_a_utc_month_boundary() {
        for (reset, expected) in [
            ("2026-02-02T23:59:59.999Z", "2026-01"),
            ("2026-02-03T00:00:00Z", "2026-02"),
        ] {
            let reset = ms(reset);
            let status = edited_status(|reply| {
                reply["overall"]["month"]["resets_at_ms"] = json!(reset);
            });
            let period = Period::from_status(&status, reset - 1).unwrap();
            assert_eq!(period.month(), expected);
            assert_eq!(period.resets_at_ms(), reset);
        }
    }

    #[test]
    fn rejects_a_reset_at_or_before_wall_now() {
        let (status, _) = status_reply(STATUS).unwrap();
        let reset = ms("2026-02-01T00:00:00Z");
        assert!(Period::from_status(&status, reset).is_none());
        assert!(Period::from_status(&status, reset + 1).is_none());
    }

    #[test]
    fn rejects_an_absent_or_malformed_monthly_reset() {
        for reset in [None, Some(json!("1769904000000")), Some(json!(1.5))] {
            let status = edited_status(|reply| {
                let month = reply["overall"]["month"].as_object_mut().unwrap();
                if let Some(reset) = reset {
                    month.insert("resets_at_ms".to_owned(), reset);
                } else {
                    month.remove("resets_at_ms");
                }
            });
            assert!(Period::from_status(&status, 0).is_none());
        }
    }

    #[test]
    fn rejects_a_label_outside_the_four_digit_year_range() {
        let (mut status, _) = status_reply(STATUS).unwrap();
        for (year, month, expected) in [(10_000, 1, Some("9999-12")), (10_000, 2, None)] {
            let reset = Utc
                .with_ymd_and_hms(year, month, 1, 0, 0, 0)
                .unwrap()
                .timestamp_millis();
            status.overall.month.as_mut().unwrap().resets_at_ms = Some(reset);
            let period = Period::from_status(&status, reset - 1);
            assert_eq!(period.as_ref().map(Period::month), expected);
        }
    }

    #[test]
    fn rejects_an_absent_blank_or_non_string_zone() {
        for zone in [None, Some(json!(" \t")), Some(json!(0))] {
            let status = edited_status(|reply| {
                if let Some(zone) = zone {
                    reply["time_zone"] = zone;
                } else {
                    reply.as_object_mut().unwrap().remove("time_zone");
                }
            });
            assert!(Period::from_status(&status, 0).is_none());
        }
    }

    #[test]
    fn compares_the_zone_exactly_without_trimming_or_case_folding() {
        let status = edited_status(|reply| reply["time_zone"] = json!(" UTC "));
        let period = Period::from_status(&status, 0).unwrap();
        assert_eq!(period.time_zone(), " UTC ");
        assert!(period.matches("2026-01", " UTC "));
        assert!(!period.matches("2026-01", "UTC"));
        assert!(!period.matches("2026-01", " utc "));
        assert!(!period.matches("2026-02", " UTC "));
    }
}
