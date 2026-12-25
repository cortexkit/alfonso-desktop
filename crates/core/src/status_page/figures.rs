//! Display values derived from the status page's supervisor readings.

use std::time::Instant;

use crate::model::{ago_phrase, number};

/// A displayed figure. No number and a reported zero are distinct.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Figure(Option<String>);

impl Figure {
    pub fn text(&self) -> &str {
        self.0.as_deref().unwrap_or("—")
    }

    pub fn spoken(&self) -> &str {
        self.0.as_deref().unwrap_or("not reported")
    }
}

/// A pid can be reused, so it only identifies a process together with its start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ProcessKey {
    pub pid: u32,
    pub start_time_ms: i64,
}

#[derive(Clone, Copy, Debug)]
struct CpuSample {
    received_at: Instant,
    cpu_ms: u64,
    process: Option<ProcessKey>,
}

impl CpuSample {
    fn percent_since(self, previous: Self) -> Option<f64> {
        if self.process != previous.process {
            return None;
        }
        let elapsed = self
            .received_at
            .checked_duration_since(previous.received_at)?;
        let cpu_ms = self.cpu_ms.checked_sub(previous.cpu_ms)?;
        if elapsed.is_zero() {
            return None;
        }
        Some(cpu_ms as f64 / (elapsed.as_secs_f64() * 1_000.) * 100.)
    }
}

/// One CPU series for a module total or a process row. Keep this with the read
/// state: the baseline must advance even when there is no display change.
#[derive(Debug, Default)]
pub struct CpuNow {
    previous: Option<CpuSample>,
    shown: Figure,
}

impl CpuNow {
    pub fn shown(&self) -> &Figure {
        &self.shown
    }

    /// Apply a successful aggregate reply using its monotonic receipt time.
    /// Returns true only if the displayed figure changed. Pass `at_least` only
    /// when the daemon says the reading is a lower bound.
    pub fn observe(&mut self, received_at: Instant, cpu_ms: Option<u64>, at_least: bool) -> bool {
        self.apply(received_at, cpu_ms, None, at_least)
    }

    /// Like [`Self::observe`], but a process cannot have a rate without its
    /// full identity and a previous sample of that same process.
    pub fn observe_process(
        &mut self,
        received_at: Instant,
        process: Option<ProcessKey>,
        cpu_ms: Option<u64>,
        at_least: bool,
    ) -> bool {
        self.apply(
            received_at,
            cpu_ms.filter(|_| process.is_some()),
            process,
            at_least,
        )
    }

    fn apply(
        &mut self,
        received_at: Instant,
        cpu_ms: Option<u64>,
        process: Option<ProcessKey>,
        at_least: bool,
    ) -> bool {
        let sample = cpu_ms.map(|cpu_ms| CpuSample {
            received_at,
            cpu_ms,
            process,
        });
        let previous = std::mem::replace(&mut self.previous, sample);
        let percent = sample
            .zip(previous)
            .and_then(|(new, old)| new.percent_since(old));
        let shown = Figure(percent.map(|percent| cpu_text(percent, at_least)));
        if self.shown == shown {
            return false;
        }
        self.shown = shown;
        true
    }
}

fn cpu_text(percent: f64, at_least: bool) -> String {
    let prefix = if at_least { "≥" } else { "" };
    if percent == 0. {
        format!("{prefix}0%")
    } else if percent < 10. {
        format!("{prefix}{percent:.1}%")
    } else {
        format!("{prefix}{}%", number(percent.round()))
    }
}

/// The number of cores used on average during the reported coverage.
pub fn last_hour(cpu_ms: Option<u64>, covered_ms: Option<u64>) -> Figure {
    Figure(
        cpu_ms
            .zip(covered_ms.filter(|&ms| ms > 0))
            .map(|(cpu, covered)| format!("{:.2} cores", cpu as f64 / covered as f64)),
    )
}

pub fn memory(bytes: Option<u64>) -> Figure {
    Figure(bytes.map(|bytes| {
        if bytes < 1_000_000_000 {
            format!("{} MB", (bytes as f64 / 1_000_000.).round())
        } else {
            format!("{:.1} GB", bytes as f64 / 1_000_000_000.)
        }
    }))
}

/// Use the model's minute clock and the running root's start from the spawn
/// snapshot. No other process can establish the module's uptime.
pub fn uptime(now: i64, root_start_time_ms: Option<i64>) -> Figure {
    Figure(root_start_time_ms.map(|start| {
        let minutes = elapsed_ms(now, start) / 60_000;
        if minutes < 60 {
            format!("{minutes}m")
        } else {
            format!("{}h {}m", minutes / 60, minutes % 60)
        }
    }))
}

/// A start or exit's age against the same model clock as uptime.
pub fn terminal_age(now: i64, at_ms: Option<i64>) -> Figure {
    Figure(at_ms.map(|at| ago_phrase(elapsed_ms(now, at), 0)))
}

fn elapsed_ms(now: i64, then: i64) -> i64 {
    now.saturating_sub(then).max(0)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const TWO_SECONDS: Duration = Duration::from_secs(2);

    #[test]
    fn cpu_now_is_a_percent_of_one_core_over_the_actual_reply_interval() {
        let t = Instant::now();
        let mut cpu = CpuNow::default();
        cpu.observe(t, Some(100_000), false);
        assert!(cpu.observe(t + Duration::from_millis(1_250), Some(102_500), false));
        assert_eq!(cpu.shown().text(), "200%");
    }

    #[test]
    fn cpu_now_on_first_read_is_missing_even_for_a_reported_counter() {
        let mut cpu = CpuNow::default();
        assert!(!cpu.observe(Instant::now(), Some(50_000), false));
        assert_eq!(cpu.shown().text(), "—");
    }

    #[test]
    fn cpu_now_is_missing_after_counter_falls_and_recovers_from_the_new_baseline() {
        let t = Instant::now();
        let mut cpu = CpuNow::default();
        cpu.observe(t, Some(100_000), false);
        cpu.observe(t + TWO_SECONDS, Some(101_000), false);
        assert_eq!(cpu.shown().text(), "50%");

        assert!(cpu.observe(t + 2 * TWO_SECONDS, Some(1_000), false));
        assert_eq!(cpu.shown().text(), "—");

        assert!(cpu.observe(t + 3 * TWO_SECONDS, Some(1_050), false));
        assert_eq!(cpu.shown().text(), "2.5%");
    }

    #[test]
    fn cpu_now_is_missing_for_zero_or_negative_elapsed_time() {
        let t = Instant::now();
        for invalid in [t, t + TWO_SECONDS] {
            let mut cpu = CpuNow::default();
            cpu.observe(t, Some(100_000), false);
            cpu.observe(t + TWO_SECONDS, Some(101_000), false);
            assert_eq!(cpu.shown().text(), "50%");

            assert!(cpu.observe(invalid, Some(101_500), false));
            assert_eq!(cpu.shown().text(), "—");
        }
    }

    #[test]
    fn cpu_now_is_missing_for_a_process_key_not_yet_seen() {
        let t = Instant::now();
        let key = ProcessKey {
            pid: 24,
            start_time_ms: 10_000,
        };
        for replacement in [
            ProcessKey {
                start_time_ms: 20_000,
                ..key
            },
            ProcessKey { pid: 25, ..key },
        ] {
            let mut cpu = CpuNow::default();
            cpu.observe_process(t, Some(key), Some(1_000), false);
            cpu.observe_process(t + TWO_SECONDS, Some(key), Some(2_000), false);
            assert_eq!(cpu.shown().text(), "50%");

            assert!(cpu.observe_process(
                t + 2 * TWO_SECONDS,
                Some(replacement),
                Some(3_000),
                false
            ));
            assert_eq!(cpu.shown().text(), "—");
            assert!(cpu.observe_process(
                t + 3 * TWO_SECONDS,
                Some(replacement),
                Some(4_000),
                false
            ));
            assert_eq!(cpu.shown().text(), "50%");
        }
    }

    #[test]
    fn a_missing_counter_or_process_key_cannot_supply_a_baseline() {
        let t = Instant::now();
        let mut cpu = CpuNow::default();
        cpu.observe(t, Some(0), false);
        cpu.observe(t + TWO_SECONDS, None, false);
        assert!(!cpu.observe(t + 2 * TWO_SECONDS, Some(500), false));
        assert_eq!(cpu.shown().text(), "—");

        cpu.observe_process(t + 3 * TWO_SECONDS, None, Some(700), false);
        assert!(!cpu.observe_process(t + 4 * TWO_SECONDS, None, Some(800), false));
        assert_eq!(cpu.shown().text(), "—");
    }

    #[test]
    fn identical_cumulative_replies_write_a_changed_display_of_zero_percent() {
        let t = Instant::now();
        let mut cpu = CpuNow::default();
        cpu.observe(t, Some(50_000), false);
        cpu.observe(t + TWO_SECONDS, Some(51_000), false);
        assert_eq!(cpu.shown().text(), "50%");

        assert!(cpu.observe(t + 2 * TWO_SECONDS, Some(51_000), false));
        assert_eq!(cpu.shown().text(), "0%");
        assert!(!cpu.observe(t + 3 * TWO_SECONDS, Some(51_000), false));
    }

    #[test]
    fn equal_display_text_does_not_write_but_still_advances_the_sample() {
        let t = Instant::now();
        let step = Duration::from_secs(10);
        let mut cpu = CpuNow::default();
        cpu.observe(t, Some(10_000), false);
        assert!(cpu.observe(t + step, Some(10_234), false));
        assert_eq!(cpu.shown().text(), "2.3%");

        assert!(!cpu.observe(t + 2 * step, Some(10_467), false));
        assert!(cpu.observe(t + 3 * step, Some(10_767), false));
        assert_eq!(cpu.shown().text(), "3.0%");
    }

    #[test]
    fn cpu_display_groups_thousands_and_marks_only_reported_lower_bounds() {
        let t = Instant::now();
        let mut cpu = CpuNow::default();
        cpu.observe(t, Some(100_000), true);
        assert_eq!(cpu.shown().text(), "—");
        cpu.observe(t + TWO_SECONDS, Some(152_320), true);
        assert_eq!(cpu.shown().text(), "≥2,616%");
        assert!(cpu.observe(t + 2 * TWO_SECONDS, Some(204_640), false));
        assert_eq!(cpu.shown().text(), "2,616%");
    }

    #[test]
    fn last_hour_is_cores_over_covered_time_and_requires_positive_coverage() {
        assert_eq!(last_hour(Some(90_000), Some(60_000)).text(), "1.50 cores");
        assert_eq!(last_hour(Some(90_000), Some(0)).text(), "—");
        assert_eq!(last_hour(Some(90_000), None).text(), "—");
        assert_eq!(last_hour(None, Some(60_000)).text(), "—");
    }

    #[test]
    fn memory_uses_decimal_megabytes_and_gigabytes() {
        assert_eq!(memory(Some(47_500_000)).text(), "48 MB");
        assert_eq!(memory(Some(1_000_000_000)).text(), "1.0 GB");
        assert_eq!(memory(Some(4_800_000_000)).text(), "4.8 GB");
    }

    #[test]
    fn missing_figures_are_spoken_as_not_reported_and_do_not_equal_zero() {
        let missing = memory(None);
        let zero = memory(Some(0));
        assert_eq!(missing.text(), "—");
        assert_eq!(missing.spoken(), "not reported");
        assert_eq!(zero.text(), "0 MB");
        assert_eq!(zero.spoken(), "0 MB");
        assert_ne!(missing, zero);
        assert_eq!(last_hour(Some(0), Some(60_000)).text(), "0.00 cores");
    }

    #[test]
    fn uptime_counts_from_the_running_root_to_the_model_minute() {
        const MINUTE: i64 = 60_000;
        let start = 1_792_843_200_000;
        let now = start + 68 * MINUTE;
        assert_eq!(uptime(now, Some(start)).text(), "1h 8m");
        assert_eq!(uptime(now + MINUTE, Some(start)).text(), "1h 9m");
        assert_eq!(uptime(now, None).text(), "—");
        assert_eq!(uptime(now, Some(now)).text(), "0m");
    }

    #[test]
    fn starts_and_exits_age_with_the_same_model_minute() {
        const MINUTE: i64 = 60_000;
        let now = 1_792_843_200_000;
        let started = now - 12 * MINUTE;
        let exited = now - 2 * MINUTE;
        assert_eq!(terminal_age(now, Some(started)).text(), "12m ago");
        assert_eq!(terminal_age(now, Some(exited)).text(), "2m ago");
        assert_eq!(terminal_age(now + MINUTE, Some(started)).text(), "13m ago");
        assert_eq!(terminal_age(now + MINUTE, Some(exited)).text(), "3m ago");
        assert_eq!(terminal_age(now, None).text(), "—");
    }
}
