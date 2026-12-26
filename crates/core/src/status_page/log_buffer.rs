//! A single window's bounded log history. The caller owns shared watches and
//! delivers their events with the session tag that was current at dispatch.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub const PAGE_LIMIT: u32 = 200;
pub const LINE_LIMIT: usize = 5_000;
pub const TEXT_FILTER_DELAY: Duration = Duration::from_millis(300);

/// The daemon filters the log. This key is also the identity of a shared watch.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LogRequest {
    pub module_id: String,
    pub levels: Option<Vec<String>>,
    pub text: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogSource {
    Log,
    Stderr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogLine {
    pub at_ms: Option<u64>,
    pub level: Option<String>,
    pub source: LogSource,
    pub text: String,
    pub cut: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogPage {
    /// Oldest first, as returned by the daemon.
    pub lines: Vec<LogLine>,
    pub before: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogSession<W> {
    pub window: W,
    pub request: LogRequest,
    pub generation: u64,
}

/// A page's delivery tag. Unlike request identity, it distinguishes windows,
/// generations, and retries of the same cursor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogPageRead<W> {
    session: LogSession<W>,
    before: Option<String>,
    sequence: u64,
}

impl<W> LogPageRead<W> {
    pub fn session(&self) -> &LogSession<W> {
        &self.session
    }

    pub fn before(&self) -> Option<&str> {
        self.before.as_deref()
    }

    pub fn limit(&self) -> u32 {
        PAGE_LIMIT
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tail {
    Following,
    PagedBack,
    Hidden,
}

#[derive(Debug)]
pub struct LogBuffer<W> {
    window: W,
    generation: u64,
    session: Option<LogSession<W>>,
    text_deadline: Option<Instant>,
    next_page: u64,
    in_flight: Option<u64>,
    lines: VecDeque<LogLine>,
    /// The place number of the oldest held line. Each held line keeps its
    /// number while lines come and go at either end, so a list drawn from
    /// them can keep the reader's place: a page put in front numbers its
    /// lines below this, and a line let go from the front raises it.
    front: i64,
    before: Option<String>,
    loaded: bool,
    older_not_kept: bool,
    tail: Tail,
    /// While the session starts over ([`Self::restart`]): the live lines
    /// that came since, to stand after the newest page.
    rejoining: Option<Vec<LogLine>>,
}

impl<W: Clone + Eq> LogBuffer<W> {
    pub fn new(window: W) -> Self {
        Self {
            window,
            generation: 0,
            session: None,
            text_deadline: None,
            next_page: 0,
            in_flight: None,
            lines: VecDeque::new(),
            front: 0,
            before: None,
            loaded: false,
            older_not_kept: false,
            tail: Tail::Following,
            rejoining: None,
        }
    }

    /// `None` closes the log. Changing the query clears the session at once;
    /// only a text edit delays demand for the replacement query.
    pub fn set_request(&mut self, request: Option<LogRequest>, now: Instant) -> bool {
        let previous = self.session.as_ref().map(|session| &session.request);
        if previous == request.as_ref() {
            return false;
        }
        match (previous, request.as_ref()) {
            (_, None) => self.text_deadline = None,
            (Some(old), Some(new)) if old.text != new.text => {
                self.text_deadline = Some(now + TEXT_FILTER_DELAY);
            }
            _ => {}
        }
        self.start_session(request);
        true
    }

    fn start_session(&mut self, request: Option<LogRequest>) {
        self.generation += 1;
        self.session = request.map(|request| LogSession {
            window: self.window.clone(),
            request,
            generation: self.generation,
        });
        self.in_flight = None;
        self.lines.clear();
        self.front = 0;
        self.before = None;
        self.loaded = false;
        self.older_not_kept = false;
        self.tail = Tail::Following;
        self.rejoining = None;
    }

    /// The link that the session's watch and reads went over was replaced:
    /// the same request starts over. What is held stays in sight, and the
    /// newest page joins it where it ended.
    pub fn restart(&mut self) {
        let Some(session) = &mut self.session else {
            return;
        };
        self.generation += 1;
        session.generation = self.generation;
        self.in_flight = None;
        self.rejoining = (self.loaded && self.tail != Tail::Hidden).then(Vec::new);
    }

    /// The caller can schedule a single wake for this deadline.
    pub fn text_deadline(&self) -> Option<Instant> {
        self.text_deadline
    }

    /// Returns true once when the debounced session becomes ready.
    pub fn poll_text_filter(&mut self, now: Instant) -> bool {
        if self.text_deadline.is_some_and(|deadline| now >= deadline) {
            self.text_deadline = None;
            return true;
        }
        false
    }

    /// The session that currently wants a watch. Pending text edits want none.
    pub fn session(&self) -> Option<&LogSession<W>> {
        if self.text_deadline.is_some() {
            return None;
        }
        self.session.as_ref()
    }

    /// `None` means no newest page has answered, not an empty log.
    pub fn lines(&self) -> Option<&VecDeque<LogLine>> {
        self.loaded.then_some(&self.lines)
    }

    pub fn older_not_kept(&self) -> bool {
        self.loaded && self.older_not_kept
    }

    pub fn newer_hidden(&self) -> bool {
        self.tail == Tail::Hidden
    }

    /// The place number of the first line [`Self::lines`] holds; the line
    /// at index `i` is number `first_place() + i`. A line keeps its number
    /// for as long as the session holds it.
    pub fn first_place(&self) -> i64 {
        self.front
    }

    /// The caller must attach the session to its watch before asking for the
    /// snapshot, so no event is lost between the read and subscription.
    pub fn request_newest(&mut self, subscribed: &LogSession<W>) -> Option<LogPageRead<W>> {
        let wanted = !self.loaded || self.rejoining.is_some();
        if !wanted || self.session() != Some(subscribed) {
            return None;
        }
        self.request_page(None)
    }

    /// Called at the top of the log, not continuously while reading it.
    pub fn request_older(&mut self) -> Option<LogPageRead<W>> {
        if self.rejoining.is_some() {
            return None;
        }
        self.request_page(Some(self.before.clone()?))
    }

    fn request_page(&mut self, before: Option<String>) -> Option<LogPageRead<W>> {
        if self.in_flight.is_some() {
            return None;
        }
        let session = self.session()?.clone();
        self.next_page += 1;
        self.in_flight = Some(self.next_page);
        Some(LogPageRead {
            session,
            before,
            sequence: self.next_page,
        })
    }

    fn finish_page(&mut self, read: &LogPageRead<W>) -> bool {
        if self.session() != Some(read.session()) || self.in_flight != Some(read.sequence) {
            return false;
        }
        self.in_flight = None;
        // Live appends can drop the front while an older read is in flight.
        // Its cursor then no longer adjoins the oldest held line.
        read.before.is_none() || read.before == self.before
    }

    /// Releases the matching read without replacing the last good lines.
    pub fn page_failed(&mut self, read: &LogPageRead<W>) -> bool {
        self.finish_page(read)
    }

    /// Applies a current page and returns whether it was accepted.
    pub fn apply_page(&mut self, read: &LogPageRead<W>, page: LogPage) -> bool {
        if !self.finish_page(read) {
            return false;
        }
        if read.before.is_some() {
            self.prepend_older(page);
        } else if let Some(since) = self.rejoining.take() {
            self.join_newest(page, since);
        } else {
            self.install_newest(page);
        }
        true
    }

    fn install_newest(&mut self, page: LogPage) {
        // Events that raced the first read are already at the newest end.
        // Lines carry no identity, so an overlap may appear twice.
        let room = LINE_LIMIT - self.lines.len();
        self.older_not_kept |= page.lines.len() > room;
        self.before = if self.older_not_kept {
            None
        } else {
            page.before
        };
        for line in page.lines.into_iter().rev().take(room) {
            self.lines.push_front(line);
            self.front -= 1;
        }
        self.loaded = true;
    }

    /// Puts the newest `page` and the lines that came `since` after what is
    /// held. Lines carry no identity: they join where the last few held ones
    /// stand in the page. Without such a place more was written meanwhile
    /// than one page holds, and the page takes the place of all.
    fn join_newest(&mut self, page: LogPage, since: Vec<LogLine>) {
        const ALIKE: usize = 5;
        let held = self.lines.len();
        let at = (1..=page.lines.len()).rev().find(|&end| {
            let alike = ALIKE.min(end).min(held);
            alike > 0
                && page.lines[end - alike..end]
                    .iter()
                    .eq(self.lines.iter().skip(held - alike))
        });
        let mut lines = page.lines;
        match at {
            Some(end) => drop(lines.drain(..end)),
            None if held == 0 || !lines.is_empty() => {
                self.front += held as i64;
                self.lines.clear();
                self.before = page.before;
                self.older_not_kept = false;
                self.tail = Tail::Following;
            }
            None => {}
        }
        for line in lines.into_iter().chain(since) {
            self.append(line);
        }
    }

    fn prepend_older(&mut self, page: LogPage) {
        if !page.lines.is_empty() && self.tail == Tail::Following {
            self.tail = Tail::PagedBack;
        }
        let keep = page.lines.len().min(LINE_LIMIT);
        let room = LINE_LIMIT - keep;
        if self.lines.len() > room || page.lines.len() > keep {
            self.lines.truncate(room);
            self.tail = Tail::Hidden;
        }
        for line in page.lines.into_iter().take(keep).rev() {
            self.lines.push_front(line);
            self.front -= 1;
        }
        self.before = page.before;
    }

    /// Returns true if the line was kept (possibly awaiting the first page)
    /// or if the first omitted live line made the newest end hidden.
    pub fn apply_live(&mut self, session: &LogSession<W>, line: LogLine) -> bool {
        if self.session() != Some(session) || self.newer_hidden() {
            return false;
        }
        if let Some(since) = &mut self.rejoining {
            since.push(line);
            return false;
        }
        self.append(line)
    }

    fn append(&mut self, line: LogLine) -> bool {
        if self.newer_hidden() {
            return false;
        }
        if self.lines.len() == LINE_LIMIT {
            if self.tail == Tail::PagedBack {
                self.tail = Tail::Hidden;
                return true;
            }
            self.lines.pop_front();
            self.front += 1;
            self.before = None;
            self.older_not_kept = true;
        }
        self.lines.push_back(line);
        true
    }

    /// Returning to a hidden tail needs a new snapshot, not an append to the
    /// old run. Demand keeps the same watch key but gets a fresh session tag.
    pub fn reach_bottom(&mut self) -> bool {
        if !self.newer_hidden() {
            return false;
        }
        let request = self.session.as_ref().map(|session| session.request.clone());
        self.start_session(request);
        true
    }
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use super::*;

    fn query() -> LogRequest {
        LogRequest {
            module_id: "vault".into(),
            levels: None,
            text: None,
        }
    }

    fn line(number: u32) -> LogLine {
        LogLine {
            at_ms: Some(u64::from(number)),
            level: None,
            source: LogSource::Log,
            text: number.to_string(),
            cut: false,
        }
    }

    fn page(numbers: Range<u32>, before: Option<&str>) -> LogPage {
        LogPage {
            lines: numbers.map(line).collect(),
            before: before.map(str::to_owned),
        }
    }

    fn assert_run(log: &LogBuffer<u8>, expected: Range<u32>) {
        let held = log.lines().expect("newest page has answered");
        assert_eq!(held.len(), expected.len());
        for (row, number) in held.iter().zip(expected) {
            assert_eq!(row.text, number.to_string());
        }
    }

    fn opened(window: u8) -> (LogBuffer<u8>, LogSession<u8>) {
        let mut log = LogBuffer::new(window);
        assert!(log.set_request(Some(query()), Instant::now()));
        let session = log.session().unwrap().clone();
        (log, session)
    }

    fn read_newest(log: &mut LogBuffer<u8>, session: &LogSession<u8>, page: LogPage) {
        let read = log.request_newest(session).unwrap();
        assert_eq!(read.before(), None);
        assert_eq!(read.limit(), 200);
        assert!(log.apply_page(&read, page));
    }

    #[test]
    fn windows_sharing_a_request_keep_their_own_pages_and_lines() {
        let (mut left, left_session) = opened(1);
        let (mut right, right_session) = opened(2);
        assert_eq!(left_session.request, right_session.request);
        assert_eq!(left_session.generation, right_session.generation);
        assert!(right.request_newest(&left_session).is_none());
        let left_read = left.request_newest(&left_session).unwrap();
        let right_read = right.request_newest(&right_session).unwrap();
        assert!(!right.apply_page(&left_read, page(4..5, Some("left"))));
        assert!(!right.apply_live(&left_session, line(5)));
        assert!(left.apply_page(&left_read, page(4..5, Some("left"))));
        assert!(right.apply_page(&right_read, page(6..7, Some("right"))));
        let left_older = left.request_older().unwrap();
        let right_older = right.request_older().unwrap();
        assert_eq!(left_older.before(), Some("left"));
        assert_eq!(right_older.before(), Some("right"));

        assert!(left.set_request(None, Instant::now()));
        assert!(left.lines().is_none());
        assert!(right.apply_live(&right_session, line(7)));
        assert!(right.apply_page(&right_older, page(5..6, None)));
        assert_run(&right, 5..8);
    }

    /// A new link leaves the lines in sight. The newest page joins them where
    /// they ended, each held line keeps its place, and nothing of the old
    /// link is taken any more.
    #[test]
    fn a_log_over_a_new_link_goes_on_where_it_ended() {
        let (mut log, old) = opened(1);
        read_newest(&mut log, &old, page(10..20, Some("older")));
        let first = log.first_place();
        let late = log.request_older().unwrap();
        log.restart();
        assert_run(&log, 10..20);
        assert!(!log.apply_page(&late, page(5..10, None)));
        assert!(!log.apply_live(&old, line(20)));
        let new = log.session().unwrap().clone();
        assert!(log.request_older().is_none(), "the newest page comes first");
        assert!(!log.apply_live(&new, line(22)), "it waits for the page");
        assert_run(&log, 10..20);
        read_newest(&mut log, &new, page(15..22, Some("older")));
        assert_run(&log, 10..23);
        assert_eq!(log.first_place(), first);
        assert_eq!(log.request_older().unwrap().before(), Some("older"));

        // The same page again changes nothing.
        log.restart();
        let same = log.session().unwrap().clone();
        read_newest(&mut log, &same, page(15..23, Some("older")));
        assert_run(&log, 10..23);

        // More was written meanwhile than a page holds.
        log.restart();
        let far = log.session().unwrap().clone();
        read_newest(&mut log, &far, page(90..95, Some("far")));
        assert_run(&log, 90..95);
        assert!(log.first_place() > first, "other lines, other places");
        assert_eq!(log.request_older().unwrap().before(), Some("far"));
    }

    #[test]
    fn module_level_and_open_changes_clear_lines_and_reject_old_deliveries() {
        let (mut log, original) = opened(1);
        read_newest(&mut log, &original, page(10..11, Some("older")));
        let old_page = log.request_older().unwrap();
        let now = Instant::now();

        let mut filtered = query();
        filtered.levels = Some(vec!["warn".into()]);
        assert!(log.set_request(Some(filtered.clone()), now));
        let level_session = log.session().unwrap().clone();
        assert_ne!(level_session.generation, original.generation);
        assert!(log.lines().is_none());
        assert!(!log.apply_page(&old_page, page(9..10, None)));
        assert!(!log.apply_live(&original, line(11)));
        read_newest(&mut log, &level_session, page(12..13, None));

        filtered.module_id = "organizer".into();
        assert!(log.set_request(Some(filtered.clone()), now));
        let module_session = log.session().unwrap().clone();
        assert_ne!(module_session.generation, level_session.generation);
        assert!(log.lines().is_none());
        assert!(!log.apply_live(&level_session, line(13)));
        read_newest(&mut log, &module_session, page(20..21, None));
        assert!(!log.set_request(Some(filtered.clone()), now));
        assert_run(&log, 20..21);

        assert!(log.set_request(None, now));
        assert!(log.lines().is_none());
        assert!(log.session().is_none());
        assert!(!log.apply_live(&module_session, line(21)));
        assert!(log.set_request(Some(filtered), now));
        let reopened = log.session().unwrap().clone();
        assert_ne!(reopened.generation, module_session.generation);
        assert!(!log.apply_live(&module_session, line(22)));
        read_newest(&mut log, &reopened, page(23..24, None));
        assert_run(&log, 23..24);
    }

    #[test]
    fn text_filter_waits_300_ms_after_the_last_edit() {
        let (mut log, original) = opened(1);
        read_newest(&mut log, &original, page(6..7, Some("older")));
        let older = log.request_older().unwrap();
        let now = Instant::now();
        let mut edited = query();
        edited.text = Some("ab".into());
        assert!(log.set_request(Some(edited.clone()), now));
        assert_eq!(log.text_deadline(), Some(now + Duration::from_millis(300)));
        assert!(log.session().is_none());
        assert!(log.lines().is_none());
        assert!(!log.apply_page(&older, page(5..6, None)));
        assert!(!log.apply_live(&original, line(7)));

        let last_edit = now + Duration::from_millis(200);
        edited.text = Some("abc".into());
        assert!(log.set_request(Some(edited.clone()), last_edit));
        assert!(!log.poll_text_filter(now + Duration::from_millis(300)));
        assert!(!log.poll_text_filter(last_edit + Duration::from_millis(299)));
        assert!(log.session().is_none());
        assert!(log.poll_text_filter(last_edit + Duration::from_millis(300)));
        assert!(!log.poll_text_filter(last_edit + Duration::from_millis(301)));
        assert_eq!(log.text_deadline(), None);
        let ready = log.session().unwrap().clone();
        assert_eq!(ready.request, edited);
        assert_ne!(ready.generation, original.generation);
        assert!(!log.apply_live(&original, line(8)));
        read_newest(&mut log, &ready, page(10..11, None));
        assert_run(&log, 10..11);
    }

    #[test]
    fn older_reads_use_the_held_cursor_one_at_a_time_until_it_is_absent() {
        let (mut log, session) = opened(1);
        assert!(log.lines().is_none());
        assert!(log.request_older().is_none());
        let newest = log.request_newest(&session).unwrap();
        assert!(log.request_newest(&session).is_none());
        assert!(log.request_older().is_none());
        assert!(log.apply_page(&newest, page(4..6, Some("opaque:4"))));
        assert!(log.request_newest(&session).is_none());

        let older = log.request_older().unwrap();
        assert_eq!(older.before(), Some("opaque:4"));
        assert_eq!(older.limit(), 200);
        assert!(log.request_older().is_none());
        assert!(log.page_failed(&older));
        assert_run(&log, 4..6);
        let retry = log.request_older().unwrap();
        assert_eq!(retry.before(), older.before());
        assert!(!log.apply_page(&older, page(2..4, Some("wrong"))));
        assert!(log.request_older().is_none());
        assert!(log.apply_page(&retry, page(2..4, Some("opaque:2"))));

        let oldest = log.request_older().unwrap();
        assert_eq!(oldest.before(), Some("opaque:2"));
        assert!(log.apply_page(&oldest, page(0..2, None)));
        assert_run(&log, 0..6);
        assert!(log.request_older().is_none());
        assert!(!log.older_not_kept());
        assert!(!log.newer_hidden());
        assert!(!log.reach_bottom());
    }

    #[test]
    fn following_live_discards_front_and_rejects_an_older_page_that_no_longer_joins() {
        let (mut log, session) = opened(1);
        read_newest(&mut log, &session, page(1000..1200, Some("1000")));
        for number in 1200..6000 {
            assert!(log.apply_live(&session, line(number)));
        }
        assert_run(&log, 1000..6000);
        assert!(!log.older_not_kept());
        let older = log.request_older().unwrap();
        assert_eq!(older.before(), Some("1000"));

        assert!(log.apply_live(&session, line(6000)));
        assert_run(&log, 1001..6001);
        assert!(log.older_not_kept());
        assert!(!log.newer_hidden());
        assert!(!log.apply_page(&older, page(800..1000, Some("800"))));
        assert!(log.request_older().is_none());
        assert_run(&log, 1001..6001);
    }

    #[test]
    fn paging_past_cap_hides_newest_and_return_reloads_a_contiguous_live_run() {
        let (mut log, session) = opened(1);
        read_newest(&mut log, &session, page(7800..8000, Some("7800")));
        for start in (2600..7800).step_by(200).rev() {
            let read = log.request_older().unwrap();
            assert_eq!(read.before(), Some((start + 200).to_string().as_str()));
            assert!(log.apply_page(&read, page(start..start + 200, Some(&start.to_string()))));
            assert_run(&log, start..8000.min(start + 5000));
            assert_eq!(log.newer_hidden(), start < 3000);
        }
        assert!(!log.older_not_kept());
        assert!(!log.apply_live(&session, line(8000)));
        assert_run(&log, 2600..7600);

        let pending_older = log.request_older().unwrap();
        assert!(log.reach_bottom());
        let latest = log.session().unwrap().clone();
        assert_eq!(latest.request, session.request);
        assert_ne!(latest.generation, session.generation);
        assert!(log.lines().is_none());
        assert!(!log.newer_hidden());
        assert!(!log.reach_bottom());
        assert!(!log.apply_page(&pending_older, page(2400..2600, Some("2400"))));
        assert!(!log.apply_live(&session, line(8001)));
        let newest = log.request_newest(&latest).unwrap();
        assert!(log.apply_live(&latest, line(8002)));
        assert!(log.lines().is_none());
        assert!(log.apply_page(&newest, page(7802..8002, Some("7802"))));
        assert_run(&log, 7802..8003);
        assert_eq!(log.request_older().unwrap().before(), Some("7802"));
    }

    #[test]
    fn live_overflow_after_paging_back_preserves_the_oldest_end() {
        let (mut log, session) = opened(1);
        read_newest(&mut log, &session, page(400..600, Some("400")));
        let older = log.request_older().unwrap();
        assert!(log.apply_page(&older, page(200..400, Some("200"))));

        for number in 600..5200 {
            assert!(log.apply_live(&session, line(number)));
        }
        assert_run(&log, 200..5200);
        assert!(!log.newer_hidden());
        assert!(log.apply_live(&session, line(5200)));
        assert!(log.newer_hidden());
        assert!(!log.older_not_kept());
        assert!(!log.apply_live(&session, line(5201)));
        assert_run(&log, 200..5200);

        let oldest = log.request_older().unwrap();
        assert_eq!(oldest.before(), Some("200"));
        assert!(log.apply_page(&oldest, page(0..200, None)));
        assert_run(&log, 0..5000);
        assert!(log.newer_hidden());
    }

    #[test]
    fn first_page_does_not_join_live_lines_across_a_dropped_prefix() {
        let (mut log, session) = opened(1);
        let newest = log.request_newest(&session).unwrap();
        for number in 200..5201 {
            assert!(log.apply_live(&session, line(number)));
        }
        assert!(log.lines().is_none());
        assert!(log.apply_page(&newest, page(0..200, Some("0"))));
        assert_run(&log, 201..5201);
        assert!(log.older_not_kept());
        assert!(log.request_older().is_none());
    }

    #[test]
    fn cut_lines_and_optional_fields_survive_the_handoff() {
        let (mut log, session) = opened(1);
        let mut cut = line(1);
        cut.at_ms = None;
        cut.source = LogSource::Stderr;
        cut.cut = true;
        let mut live_cut = line(2);
        live_cut.level = Some(String::new());
        live_cut.cut = true;
        assert!(log.apply_live(&session, live_cut.clone()));
        assert!(log.lines().is_none());
        read_newest(
            &mut log,
            &session,
            LogPage {
                lines: vec![cut.clone()],
                before: None,
            },
        );
        assert_eq!(*log.lines().unwrap(), [cut, live_cut]);
    }

    /// Each held line's place number, by its text.
    fn assert_places_kept(log: &LogBuffer<u8>, seen: &mut std::collections::HashMap<String, i64>) {
        for (at, line) in log.lines().unwrap().iter().enumerate() {
            let place = log.first_place() + at as i64;
            let first = *seen.entry(line.text.clone()).or_insert(place);
            assert_eq!(
                first, place,
                "line {} moved from {first} to {place}",
                line.text
            );
        }
    }

    #[test]
    fn held_lines_keep_their_place_numbers_as_lines_come_and_go_at_either_end() {
        // Paging back: a live line that raced the first page, the page in
        // front of it, then older pages in front, until the cap lets go of
        // the newest line.
        let (mut log, session) = opened(1);
        assert!(log.apply_live(&session, line(5000)));
        read_newest(&mut log, &session, page(4800..5000, Some("4800")));
        let mut seen = std::collections::HashMap::new();
        assert_places_kept(&log, &mut seen);
        for start in (0..4800).step_by(200).rev() {
            let read = log.request_older().unwrap();
            assert!(log.apply_page(&read, page(start..start + 200, Some(&start.to_string()))));
            assert_places_kept(&log, &mut seen);
        }
        assert!(log.newer_hidden(), "the cap let go of the newest line");
        assert_run(&log, 0..5000);

        // Following live: past the cap each new line lets go of the oldest.
        let (mut log, session) = opened(2);
        read_newest(&mut log, &session, page(0..200, Some("0")));
        let mut seen = std::collections::HashMap::new();
        for number in 200..5100 {
            assert!(log.apply_live(&session, line(number)));
            if number % 100 == 0 {
                assert_places_kept(&log, &mut seen);
            }
        }
        assert!(log.older_not_kept(), "the cap let go of the oldest lines");
        assert_run(&log, 100..5100);
        assert_places_kept(&log, &mut seen);

        // A new session numbers its lines afresh.
        assert!(log.set_request(None, Instant::now()));
        assert_eq!(log.first_place(), 0);
    }
}
