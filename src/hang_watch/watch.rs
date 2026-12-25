//! When to say the window thread is stuck, given what it last wrote and the
//! time. Nothing here reads a clock, so a test can play any stretch through
//! it.

use std::time::Duration;

use super::{Entry, window_name};

/// How long a part lasts before the log says so, and says so again.
pub(super) const TELL_AFTER: [Duration; 3] = [
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_secs(60),
];

/// The watching thread's memory of the part it saw last.
#[derive(Default)]
pub(super) struct Watch {
    seen: Option<Seen>,
    last_cpu: Option<CpuSample>,
}

#[derive(Clone, Copy)]
struct Seen {
    word: u64,
    /// How many of the marks in [`TELL_AFTER`] the log has been told of.
    told: usize,
    cpu_start: Option<CpuSample>,
}

#[derive(Clone, Copy)]
struct CpuSample {
    at: u64,
    total: Duration,
}

impl Watch {
    /// Read the thread clock on active ticks and once when a reported stall
    /// ends, even if the thread went to sleep.
    pub(super) fn needs_cpu(&self, word: u64) -> bool {
        Entry::unpack(word).part.timed() || self.seen.is_some_and(|seen| seen.told > 0)
    }

    /// One look at the window thread's record `word`, `now_ms` after the
    /// record's anchor, when the wall clock reads `wall_ms` (milliseconds
    /// since 1970, UTC). Returns the lines to log. `stack` is asked for the
    /// stuck thread's stack only for a stretch's first line.
    ///
    /// A look that comes late, after the computer slept, says once how long
    /// the part has lasted, rather than each mark it passed meanwhile.
    pub(super) fn look(
        &mut self,
        word: u64,
        now_ms: u64,
        wall_ms: i64,
        cpu: Option<Duration>,
        stack: &mut dyn FnMut() -> Option<String>,
        arrivals: &mut dyn FnMut() -> Option<String>,
    ) -> Vec<String> {
        let mut lines = Vec::new();
        let entry = Entry::unpack(word);
        let cpu = cpu.map(|total| CpuSample { at: now_ms, total });
        let last = std::mem::replace(&mut self.last_cpu, cpu.filter(|_| entry.part.timed()));
        if let Some(seen) = self.seen
            && seen.word != word
        {
            if seen.told > 0 {
                let left = Entry::unpack(seen.word);
                // The new part began as the old one ended, or soon after
                // when the thread passed through others between two looks.
                let lasted = entry.since_ms.saturating_sub(left.since_ms);
                lines.push(format!(
                    "hang: {} moved on after {}{} {}",
                    window_name(left.window),
                    seconds(lasted),
                    cpu_words(seen.cpu_start, cpu),
                    left.part.name(),
                ));
            }
            self.seen = None;
        }
        if !entry.part.timed() {
            return lines;
        }
        let seen = self.seen.get_or_insert(Seen {
            word,
            told: 0,
            cpu_start: last.filter(|last| last.at <= entry.since_ms),
        });
        seen.cpu_start = seen.cpu_start.or(cpu);
        let lasted = now_ms.saturating_sub(entry.since_ms);
        let passed = TELL_AFTER
            .iter()
            .take_while(|mark| u128::from(lasted) >= mark.as_millis())
            .count();
        if passed > seen.told {
            let first = seen.told == 0;
            seen.told = passed;
            let since = wall_ms.saturating_sub(i64::try_from(lasted).unwrap_or(i64::MAX));
            let mut line = format!(
                "hang: {} stuck for {}{} {} (since {})",
                window_name(entry.window),
                seconds(lasted),
                cpu_words(seen.cpu_start, cpu),
                entry.part.name(),
                utc(since),
            );
            if matches!(entry.part, super::Part::Poll | super::Part::Arrivals)
                && let Some(arrivals) = arrivals()
            {
                line.push_str("; poll arrivals: ");
                line.push_str(&arrivals);
            }
            if first && let Some(stack) = stack() {
                line.push_str("; stack, innermost first: ");
                line.push_str(&stack);
            }
            lines.push(line);
        }
        lines
    }
}

/// The clock is sampled by the watchdog, not at window scope boundaries.
/// Name the sample window separately: it can start or end outside the stall.
fn cpu_words(start: Option<CpuSample>, end: Option<CpuSample>) -> String {
    if let (Some(start), Some(end)) = (start, end)
        && end.at > start.at
        && let Some(cpu) = end.total.checked_sub(start.total)
    {
        let ms = u64::try_from(cpu.as_millis()).unwrap_or(u64::MAX);
        return format!(
            " (thread CPU {} of the last {})",
            seconds(ms),
            seconds(end.at - start.at)
        );
    }
    String::new()
}

/// `ms` as seconds to a tenth: "23.4 s".
fn seconds(ms: u64) -> String {
    format!("{}.{} s", ms / 1000, ms % 1000 / 100)
}

/// `ms` after 1970 as the log's own times are written, in UTC to the
/// millisecond.
fn utc(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms).map_or_else(
        || format!("{ms} ms after 1970"),
        |at| at.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string(),
    )
}
