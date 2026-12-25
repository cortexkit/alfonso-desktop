//! Counts what made the window poll return true, without asking Rune to draw.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::panic::Location;
use std::sync::{Mutex, OnceLock};
#[cfg(feature = "tooling")]
use std::{sync::mpsc, thread, time::Duration};

pub(crate) type Site = (&'static str, u32);

fn site(at: &Location<'static>) -> Site {
    (at.file(), at.line())
}

static LOG: OnceLock<Mutex<Table>> = OnceLock::new();
thread_local! {
    static WRITES: Cell<u64> = const { Cell::new(0) };
    static IN_ARRIVAL: Cell<bool> = const { Cell::new(false) };
    // Only token changes made by the inbox closure belong to its producer.
    static ARRIVAL_WRITES: RefCell<BTreeMap<Site, u64>> = const { RefCell::new(BTreeMap::new()) };
    #[cfg(test)]
    static TEST_LOG: RefCell<Option<Mutex<Table>>> = const { RefCell::new(None) };
}

pub(crate) fn wrote(at: &Location<'static>, count: u64) {
    WRITES.with(|writes| writes.set(writes.get().wrapping_add(count)));
    if IN_ARRIVAL.get() {
        ARRIVAL_WRITES.with_borrow_mut(|sites| *sites.entry(site(at)).or_default() += count);
    }
}

fn with_log(run: impl FnOnce(Option<&Mutex<Table>>)) {
    #[cfg(not(test))]
    run(LOG.get());
    #[cfg(test)]
    TEST_LOG.with_borrow(|test| run(test.as_ref().or_else(|| LOG.get())));
}

pub(crate) fn arrival(at: &Location<'static>, apply: impl FnOnce()) {
    crate::hang_watch::arrival(at);
    with_log(|log| {
        let Some(log) = log else {
            apply();
            return;
        };
        let before = WRITES.get();
        IN_ARRIVAL.set(true);
        apply();
        IN_ARRIVAL.set(false);
        let wrote = WRITES.get() != before;
        let sites = ARRIVAL_WRITES.take();
        let mut log = log.lock().unwrap();
        let producer = log.producers.entry(site(at)).or_default();
        producer.arrivals += 1;
        producer.wrote += u64::from(wrote);
        for (site, count) in sites {
            *log.writes.entry(site).or_default() += count;
        }
    });
}

/// Arrivals started by the current window poll, including an arrival whose
/// handler has not returned yet. The watchdog never waits for this lock.
#[derive(Default)]
pub(crate) struct HangArrivals(Mutex<BTreeMap<Site, u64>>);

impl HangArrivals {
    pub(crate) fn reset(&self, enter: impl FnOnce()) {
        let mut counts = self.0.lock().unwrap();
        counts.clear();
        // The watchdog must not pair the new counts with the old scope.
        enter();
    }

    pub(crate) fn count(&self, at: &Location<'static>) {
        *self.0.lock().unwrap().entry(site(at)).or_default() += 1;
    }

    pub(crate) fn describe(&self, still: impl FnOnce() -> bool) -> Option<String> {
        let counts = self.0.try_lock().ok()?;
        if !still() {
            return None;
        }
        let snapshot = counts
            .iter()
            .map(|(&site, &count)| (site, count))
            .collect::<Vec<_>>();
        drop(counts);
        if snapshot.is_empty() {
            return Some("none".into());
        }
        Some(
            snapshot
                .into_iter()
                .map(|((file, line), count)| format!("{}:{line}={count}", file.replace('\\', "/")))
                .collect::<Vec<_>>()
                .join(", "),
        )
    }
}

pub(crate) fn record(poll: impl FnOnce(&mut Table)) {
    with_log(|log| {
        if let Some(log) = log {
            poll(&mut log.lock().unwrap());
        }
    });
}

#[derive(Clone, Default)]
pub(crate) struct Table {
    pub(crate) app: Polls,
    pub(crate) window: Polls,
    pub(crate) producers: BTreeMap<Site, Producer>,
    pub(crate) writes: BTreeMap<Site, u64>,
}

#[derive(Clone, Default)]
pub(crate) struct Polls {
    pub(crate) polls: u64,
    pub(crate) changed: u64,
    pub(crate) terms: BTreeMap<&'static str, u64>,
}

impl Polls {
    pub(crate) fn count(
        &mut self,
        changed: bool,
        terms: impl IntoIterator<Item = (&'static str, bool)>,
    ) {
        self.polls += 1;
        self.changed += u64::from(changed);
        for (term, value) in terms {
            *self.terms.entry(term).or_default() += u64::from(value);
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Producer {
    pub(crate) arrivals: u64,
    pub(crate) wrote: u64,
}

impl Table {
    pub(crate) fn render(&self) -> String {
        let mut block = String::new();
        for (name, poll) in [("App::poll", &self.app), ("poll_window", &self.window)] {
            writeln!(block, "{name}: polls {} true {}", poll.polls, poll.changed).unwrap();
            for (term, count) in ranked(
                poll.terms.iter().map(|(&term, &count)| (term, count)),
                |count| *count,
            ) {
                writeln!(block, "  {term}: {count}").unwrap();
            }
        }
        // A site's file is as the compiler wrote it, with `\` on Windows.
        // The log names it with `/` on every system, so a line reads and
        // compares the same wherever the app ran.
        let named = |file: &str| file.replace('\\', "/");
        writeln!(block, "producers:").unwrap();
        for ((file, line), producer) in ranked(
            self.producers
                .iter()
                .map(|(&site, &producer)| (site, producer)),
            |producer| producer.arrivals,
        ) {
            let Producer { arrivals, wrote } = producer;
            writeln!(
                block,
                "  {}:{line}: arrivals {arrivals} wrote {wrote} wrote nothing {}",
                named(file),
                arrivals - wrote
            )
            .unwrap();
        }
        writeln!(block, "write sites:").unwrap();
        for ((file, line), count) in ranked(
            self.writes.iter().map(|(&site, &count)| (site, count)),
            |count| *count,
        ) {
            writeln!(block, "  {}:{line}: {count}", named(file)).unwrap();
        }
        block
    }
}

fn ranked<K: Ord + Copy, V>(
    entries: impl Iterator<Item = (K, V)>,
    count: impl Fn(&V) -> u64,
) -> Vec<(K, V)> {
    let mut entries: Vec<_> = entries.collect();
    entries.sort_unstable_by_key(|(key, value)| (std::cmp::Reverse(count(value)), *key));
    entries
}

#[cfg(feature = "tooling")]
static REPORTER: Mutex<Option<(mpsc::Sender<()>, thread::JoinHandle<()>)>> = Mutex::new(None);

#[cfg(feature = "tooling")]
pub(crate) fn start() {
    let log = LOG.get_or_init(Mutex::default);
    let (stop, done) = mpsc::channel();
    // Reporting does not register a deadline with Rune or wake the window.
    let reporter = thread::spawn(move || {
        loop {
            let minute =
                done.recv_timeout(Duration::from_secs(60)) == Err(mpsc::RecvTimeoutError::Timeout);
            let reason = if minute { "minute" } else { "end" };
            let snapshot = log.lock().unwrap().clone();
            alfonso_core::log_line!("poll log ({reason}, cumulative)\n{}", snapshot.render());
            if !minute {
                break;
            }
        }
    });
    *REPORTER.lock().unwrap() = Some((stop, reporter));
}

/// Writes the last report, if one was asked for. The app's last step calls it
/// (`placement::last_step`), since nothing after a quit is reached in `main`.
#[cfg(feature = "tooling")]
pub(crate) fn finish() {
    let reporter = REPORTER.lock().unwrap().take();
    if let Some((stop, reporter)) = reporter {
        let _ = stop.send(());
        let _ = reporter.join();
    }
}

#[cfg(test)]
pub(crate) fn capture(run: impl FnOnce()) -> Table {
    TEST_LOG.set(Some(Mutex::default()));
    run();
    TEST_LOG.take().unwrap().into_inner().unwrap()
}

#[cfg(test)]
pub(crate) fn write_count() -> u64 {
    WRITES.get()
}
