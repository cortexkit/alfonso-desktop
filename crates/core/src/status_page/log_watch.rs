//! Plans the shared supervisor log watches. The source runs the actions and
//! returns their outcomes; each window keeps its own log buffer.

use std::time::{Duration, Instant};

use super::log_buffer::{LogPageRead, LogRequest, LogSession};
use crate::wire::REOPEN_AFTER;

const LONGEST_PAUSE: Duration = Duration::from_secs(60);

/// A details opening, independent of the log filter. Use a fresh generation
/// on reopen, module change and daemon reconnect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetailsVisit<W> {
    pub window: W,
    pub module_id: String,
    pub generation: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetailsDemand<W> {
    pub visit: DetailsVisit<W>,
    /// There is no log session while a new text filter is being debounced.
    pub log: Option<LogSession<W>>,
}

/// Identifies one opening of a physical subscription, not its request. Late
/// acknowledgements, lines and ends must not reach a replacement subscription.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WatchAttempt(u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action<W> {
    Subscribe {
        attempt: WatchAttempt,
        request: LogRequest,
    },
    /// Cancel either the pending subscribe or the open watch for this attempt.
    Close(WatchAttempt),
    /// Ask this window's buffer for its newest page ticket. A buffer that has
    /// already answered or has a read in flight need not send another read.
    ReadNewest {
        attempt: WatchAttempt,
        session: LogSession<W>,
    },
}

pub enum WatchEnd<'a> {
    Clean,
    Refused(&'a str),
    Failed,
}

/// Render the notice in place of the section's rows, even if a past read had
/// already answered. No data and an empty answer are not the same as a notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionNotice {
    NotOffered,
    ModuleRemoved,
}

impl SectionNotice {
    pub fn line(self) -> &'static str {
        match self {
            Self::NotOffered => "This version of CortexKit doesn’t report it yet.",
            Self::ModuleRemoved => "This module was removed.",
        }
    }
}

fn method_not_offered(code: &str) -> bool {
    matches!(
        code,
        "unknown_method"
            | "unknown_operation"
            | "unknown_op"
            | "method_not_found"
            | "not_implemented"
    )
}

#[derive(Clone, Copy)]
enum Phase {
    Starting(WatchAttempt),
    Open(WatchAttempt),
    Waiting(Instant),
    Removed,
}

impl Phase {
    fn attempt(self) -> Option<WatchAttempt> {
        match self {
            Self::Starting(attempt) | Self::Open(attempt) => Some(attempt),
            Self::Waiting(_) | Self::Removed => None,
        }
    }
}

struct Watch {
    request: LogRequest,
    phase: Phase,
    pause: Duration,
}

struct Details<W> {
    demand: DetailsDemand<W>,
    processes_not_offered: bool,
    logs_not_offered: bool,
    newest_offered_on: Option<WatchAttempt>,
}

pub struct LogWatches<W> {
    details: Vec<Details<W>>,
    watches: Vec<Watch>,
    last_attempt: u64,
}

impl<W> Default for LogWatches<W> {
    fn default() -> Self {
        Self {
            details: Vec::new(),
            watches: Vec::new(),
            last_attempt: 0,
        }
    }
}

impl<W: Clone + Eq> LogWatches<W> {
    /// Replace the union of details demand, one entry per live window. Supply
    /// the whole union so changing one window cannot close another's watch.
    pub fn set_demand(
        &mut self,
        demand: impl IntoIterator<Item = DetailsDemand<W>>,
        now: Instant,
    ) -> Vec<Action<W>> {
        let previous = std::mem::take(&mut self.details);
        for demand in demand {
            let held = previous.iter().find(|old| old.demand.visit == demand.visit);
            self.details.push(Details {
                processes_not_offered: held.is_some_and(|held| held.processes_not_offered),
                logs_not_offered: held.is_some_and(|held| held.logs_not_offered),
                newest_offered_on: held
                    .filter(|held| held.demand.log == demand.log)
                    .and_then(|held| held.newest_offered_on),
                demand,
            });
        }
        self.poll(now)
    }

    /// Discard connection-scoped refusals and cancel old attempts. Resubmit
    /// demand with fresh visit and log session generations on the new connection.
    pub fn reconnect(&mut self) -> Vec<Action<W>> {
        self.details.clear();
        self.watches
            .drain(..)
            .filter_map(|watch| watch.phase.attempt().map(Action::Close))
            .collect()
    }

    pub fn processes_allowed(&self, visit: &DetailsVisit<W>) -> bool {
        self.details
            .iter()
            .any(|details| details.demand.visit == *visit && !details.processes_not_offered)
    }

    pub fn processes_notice(&self, visit: &DetailsVisit<W>) -> Option<SectionNotice> {
        self.details
            .iter()
            .any(|details| details.demand.visit == *visit && details.processes_not_offered)
            .then_some(SectionNotice::NotOffered)
    }

    pub fn processes_refused(&mut self, visit: &DetailsVisit<W>, code: &str) {
        if method_not_offered(code)
            && let Some(details) = self.details.iter_mut().find(|d| d.demand.visit == *visit)
        {
            details.processes_not_offered = true;
        }
    }

    /// Whether this session can issue a page read. The live watch must be
    /// attached before its first read; check this again before dispatching it.
    pub fn logs_allowed(&self, session: &LogSession<W>) -> bool {
        self.details.iter().any(|d| log_session(d) == Some(session))
            && self.watches.iter().any(|watch| {
                watch.request == session.request && matches!(watch.phase, Phase::Open(_))
            })
    }

    pub fn logs_notice(&self, visit: &DetailsVisit<W>) -> Option<SectionNotice> {
        let details = self.details.iter().find(|d| d.demand.visit == *visit)?;
        if details.logs_not_offered {
            return Some(SectionNotice::NotOffered);
        }
        let request = &log_session(details)?.request;
        self.watches
            .iter()
            .any(|watch| watch.request == *request && matches!(watch.phase, Phase::Removed))
            .then_some(SectionNotice::ModuleRemoved)
    }

    /// Call only after the buffer accepted the failed page ticket, so a late
    /// refusal cannot close the log of a newer session or page.
    pub fn logs_refused(
        &mut self,
        read: &LogPageRead<W>,
        code: &str,
        now: Instant,
    ) -> Vec<Action<W>> {
        if !method_not_offered(code) {
            return Vec::new();
        }
        if self.watches.iter().any(|watch| {
            watch.request == read.session().request && matches!(watch.phase, Phase::Removed)
        }) {
            return Vec::new();
        }
        let Some(details) = self
            .details
            .iter_mut()
            .find(|d| log_session(d) == Some(read.session()))
        else {
            return Vec::new();
        };
        details.logs_not_offered = true;
        self.poll(now)
    }

    /// The source can schedule one wake for the earliest pending retry.
    pub fn next_retry(&self) -> Option<Instant> {
        self.watches
            .iter()
            .filter_map(|watch| match watch.phase {
                Phase::Waiting(until) => Some(until),
                _ => None,
            })
            .min()
    }

    pub fn poll(&mut self, now: Instant) -> Vec<Action<W>> {
        let mut actions = Vec::new();
        self.watches.retain(|watch| {
            let wanted = self
                .details
                .iter()
                .filter_map(log_session)
                .any(|s| s.request == watch.request);
            if !wanted && let Some(attempt) = watch.phase.attempt() {
                actions.push(Action::Close(attempt));
            }
            wanted
        });
        for session in self.details.iter().filter_map(log_session) {
            if !self
                .watches
                .iter()
                .any(|watch| watch.request == session.request)
            {
                self.watches.push(Watch {
                    request: session.request.clone(),
                    phase: Phase::Waiting(now),
                    pause: REOPEN_AFTER,
                });
            }
        }
        for watch in &mut self.watches {
            if matches!(watch.phase, Phase::Waiting(until) if now >= until) {
                self.last_attempt += 1;
                let attempt = WatchAttempt(self.last_attempt);
                watch.phase = Phase::Starting(attempt);
                actions.push(Action::Subscribe {
                    attempt,
                    request: watch.request.clone(),
                });
            }
        }
        self.offer_newest(&mut actions);
        actions
    }

    /// Starting a subscription is not enough: only its acknowledgement allows
    /// the first page read. The watch can now keep lines that race the read.
    pub fn subscribed(&mut self, attempt: WatchAttempt) -> Vec<Action<W>> {
        let Some(watch) = self
            .watches
            .iter_mut()
            .find(|watch| matches!(watch.phase, Phase::Starting(id) if id == attempt))
        else {
            return Vec::new();
        };
        watch.phase = Phase::Open(attempt);
        let mut actions = Vec::new();
        self.offer_newest(&mut actions);
        actions
    }

    fn offer_newest(&mut self, actions: &mut Vec<Action<W>>) {
        for details in &mut self.details {
            let Some(session) = log_session(details) else {
                continue;
            };
            let Some(attempt) = self.watches.iter().find_map(|watch| match watch.phase {
                Phase::Open(attempt) if watch.request == session.request => Some(attempt),
                _ => None,
            }) else {
                continue;
            };
            if details.newest_offered_on != Some(attempt) {
                actions.push(Action::ReadNewest {
                    attempt,
                    session: session.clone(),
                });
                details.newest_offered_on = Some(attempt);
            }
        }
    }

    /// Capture the recipients when the source dispatches a line. Deliver with
    /// these session tags, even if a window changes its filter before applying it.
    pub fn line_targets(&mut self, attempt: WatchAttempt) -> Vec<LogSession<W>> {
        let Some(watch) = self
            .watches
            .iter_mut()
            .find(|watch| matches!(watch.phase, Phase::Open(id) if id == attempt))
        else {
            return Vec::new();
        };
        // A watch that delivered lines was working, so its next failure starts
        // a new backoff, even if the earlier attempts had repeatedly failed.
        watch.pause = REOPEN_AFTER;
        self.details
            .iter()
            .filter_map(log_session)
            .filter(|session| session.request == watch.request)
            .cloned()
            .collect()
    }

    /// Report a failure to subscribe or the result returned by `wire::ended`
    /// after a stream stops. An acknowledged subscribe can still be refused.
    pub fn ended(&mut self, attempt: WatchAttempt, end: WatchEnd<'_>, now: Instant) {
        let Some(index) = self
            .watches
            .iter()
            .position(|watch| watch.phase.attempt() == Some(attempt))
        else {
            return;
        };
        let watch = &mut self.watches[index];
        match end {
            WatchEnd::Refused("module_removed") => watch.phase = Phase::Removed,
            WatchEnd::Refused(code) if method_not_offered(code) => {
                let watch = self.watches.remove(index);
                for details in &mut self.details {
                    if log_session(details).is_some_and(|session| session.request == watch.request)
                    {
                        details.logs_not_offered = true;
                    }
                }
            }
            WatchEnd::Clean => {
                watch.pause = REOPEN_AFTER;
                watch.phase = Phase::Waiting(now + watch.pause);
            }
            WatchEnd::Refused(_) | WatchEnd::Failed => {
                watch.pause = (watch.pause * 2).min(LONGEST_PAUSE);
                watch.phase = Phase::Waiting(now + watch.pause);
            }
        }
    }
}

fn log_session<W: Eq>(details: &Details<W>) -> Option<&LogSession<W>> {
    let session = details.demand.log.as_ref()?;
    let visit = &details.demand.visit;
    (!details.logs_not_offered
        && visit.window == session.window
        && visit.module_id == session.request.module_id)
        .then_some(session)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status_page::log_buffer::{LogBuffer, LogLine, LogPage, LogSource};

    type Window = u8;

    fn query() -> LogRequest {
        LogRequest {
            module_id: "vault".into(),
            levels: Some(vec!["warn".into()]),
            text: None,
        }
    }

    fn demand(window: Window, request: LogRequest) -> DetailsDemand<Window> {
        DetailsDemand {
            visit: DetailsVisit {
                window,
                module_id: request.module_id.clone(),
                generation: 1,
            },
            log: Some(LogSession {
                window,
                request,
                generation: 1,
            }),
        }
    }

    fn session(demand: &DetailsDemand<Window>) -> LogSession<Window> {
        demand.log.clone().unwrap()
    }

    fn only_subscribe(actions: Vec<Action<Window>>, query: &LogRequest) -> WatchAttempt {
        let [Action::Subscribe { attempt, request }] = actions.as_slice() else {
            panic!("expected one subscribe and no other action, got {actions:?}");
        };
        assert_eq!(request, query);
        *attempt
    }

    fn newest(attempt: WatchAttempt, demand: &DetailsDemand<Window>) -> Action<Window> {
        Action::ReadNewest {
            attempt,
            session: session(demand),
        }
    }

    fn line(text: &str) -> LogLine {
        LogLine {
            at_ms: None,
            level: None,
            source: LogSource::Log,
            text: text.into(),
            cut: false,
        }
    }

    #[test]
    fn shared_open_and_join_read_separate_newest_pages_only_after_subscribe_answers() {
        let now = Instant::now();
        let mut watches = LogWatches::default();
        let (left, right, third) = (demand(1, query()), demand(2, query()), demand(3, query()));
        let id = only_subscribe(watches.set_demand([left.clone()], now), &query());
        assert!(!watches.logs_allowed(&session(&left)));
        assert!(
            watches
                .set_demand([left.clone(), right.clone()], now)
                .is_empty()
        );
        assert!(watches.line_targets(id).is_empty());
        let read_actions = watches.subscribed(id);
        assert_eq!(read_actions, [newest(id, &left), newest(id, &right)]);
        assert!(watches.logs_allowed(&session(&left)));
        assert!(watches.logs_allowed(&session(&right)));
        assert!(watches.subscribed(id).is_empty());
        assert_eq!(
            watches.set_demand([left.clone(), right.clone(), third.clone()], now),
            [newest(id, &third)],
        );

        let mut left_log = LogBuffer::new(1);
        let mut right_log = LogBuffer::new(2);
        left_log.set_request(Some(query()), now);
        right_log.set_request(Some(query()), now);
        let [
            Action::ReadNewest {
                session: left_tag, ..
            },
            Action::ReadNewest {
                session: right_tag, ..
            },
        ] = read_actions.as_slice()
        else {
            unreachable!("asserted the two page actions above");
        };
        let left_read = left_log.request_newest(left_tag).unwrap();
        let right_read = right_log.request_newest(right_tag).unwrap();
        let targets = watches.line_targets(id);
        assert_eq!(targets, [session(&left), session(&right), session(&third)]);
        assert!(left_log.apply_live(&targets[0], line("overlap")));
        assert!(right_log.apply_live(&targets[1], line("overlap")));
        assert!(left_log.apply_page(
            &left_read,
            LogPage {
                lines: vec![line("left"), line("overlap")],
                before: Some("left only".into())
            }
        ));
        assert!(right_log.apply_page(
            &right_read,
            LogPage {
                lines: vec![line("right")],
                before: Some("right only".into())
            }
        ));
        assert_eq!(
            *left_log.lines().unwrap(),
            [line("left"), line("overlap"), line("overlap")]
        );
        assert_eq!(
            *right_log.lines().unwrap(),
            [line("right"), line("overlap")]
        );
        assert_eq!(
            left_log.request_older().unwrap().before(),
            Some("left only")
        );
        assert_eq!(
            right_log.request_older().unwrap().before(),
            Some("right only")
        );

        assert!(watches.set_demand([right], now).is_empty());
        assert_eq!(watches.set_demand([], now), [Action::Close(id)]);
        assert!(watches.line_targets(id).is_empty());
    }

    #[test]
    fn changing_one_windows_request_keeps_the_others_watch_and_lines_running() {
        let now = Instant::now();
        let mut watches = LogWatches::default();
        let (mut left, right) = (demand(1, query()), demand(2, query()));
        let id = only_subscribe(
            watches.set_demand([left.clone(), right.clone()], now),
            &query(),
        );
        assert_eq!(
            watches.subscribed(id),
            [newest(id, &left), newest(id, &right)]
        );
        let mut left_log = LogBuffer::new(1);
        let mut right_log = LogBuffer::new(2);
        left_log.set_request(Some(query()), now);
        right_log.set_request(Some(query()), now);
        let page = right_log.request_newest(&session(&right)).unwrap();
        right_log.apply_page(
            &page,
            LogPage {
                lines: vec![line("snapshot")],
                before: None,
            },
        );
        let late = watches.line_targets(id);

        let mut replacement = query();
        replacement.levels = Some(vec!["error".into()]);
        left_log.set_request(Some(replacement.clone()), now);
        left.log = left_log.session().cloned();
        let new_id = only_subscribe(
            watches.set_demand([left.clone(), right.clone()], now),
            &replacement,
        );
        assert_eq!(watches.subscribed(new_id), [newest(new_id, &left)]);
        assert!(!left_log.apply_live(&late[0], line("late warn")));
        assert!(right_log.apply_live(&late[1], line("late warn")));
        assert_eq!(watches.line_targets(new_id), [session(&left)]);
        let continuing = watches.line_targets(id);
        assert_eq!(continuing, [session(&right)]);
        assert!(right_log.apply_live(&continuing[0], line("new warn")));
        assert_eq!(
            *right_log.lines().unwrap(),
            [line("snapshot"), line("late warn"), line("new warn")]
        );
        assert_eq!(watches.set_demand([right], now), [Action::Close(new_id)]);
    }

    #[test]
    fn changing_any_request_field_opens_a_distinct_watch() {
        let now = Instant::now();
        let mut watches = LogWatches::default();
        let base = query();
        let other_module = LogRequest {
            module_id: "memory".into(),
            ..base.clone()
        };
        let other_levels = LogRequest {
            levels: None,
            ..base.clone()
        };
        let other_text = LogRequest {
            text: Some("warning".into()),
            ..base.clone()
        };
        let requests = [base, other_module, other_levels, other_text];
        let demands =
            std::array::from_fn::<_, 4, _>(|i| demand(i as Window + 1, requests[i].clone()));
        let actions = watches.set_demand(demands.clone(), now);
        assert_eq!(actions.len(), 4);
        for ((action, expected), demand) in actions.into_iter().zip(requests).zip(demands) {
            let id = only_subscribe(vec![action], &expected);
            assert_eq!(watches.subscribed(id), [newest(id, &demand)]);
            assert_eq!(watches.line_targets(id), [session(&demand)]);
        }
    }

    #[test]
    fn new_log_generation_joins_the_same_watch_but_late_lines_keep_the_old_tag() {
        let now = Instant::now();
        let mut watches = LogWatches::default();
        let mut left = demand(1, query());
        let id = only_subscribe(watches.set_demand([left.clone()], now), &query());
        assert_eq!(watches.subscribed(id), [newest(id, &left)]);
        let late = watches.line_targets(id);
        left.log.as_mut().unwrap().generation += 1;
        assert_eq!(watches.set_demand([left.clone()], now), [newest(id, &left)]);
        assert_ne!(late, [session(&left)]);
        assert_eq!(watches.line_targets(id), [session(&left)]);
    }

    #[test]
    fn dropping_the_last_demand_cancels_even_a_pending_subscribe() {
        let now = Instant::now();
        let mut watches = LogWatches::default();
        let mut left = demand(1, query());
        let pending = only_subscribe(watches.set_demand([left.clone()], now), &query());
        assert_eq!(watches.set_demand([], now), [Action::Close(pending)]);
        left.visit.generation += 1;
        left.log.as_mut().unwrap().generation += 1;
        let next = only_subscribe(watches.set_demand([left.clone()], now), &query());
        assert_ne!(next, pending);
        assert!(watches.subscribed(pending).is_empty());
        assert!(!watches.logs_allowed(&session(&left)));
        assert_eq!(watches.reconnect(), [Action::Close(next)]);
        assert!(watches.subscribed(next).is_empty());
    }

    #[test]
    fn module_removed_end_shows_why_and_never_reopens_while_wanted() {
        let now = Instant::now();
        let mut watches = LogWatches::default();
        let left = demand(1, query());
        let id = only_subscribe(watches.set_demand([left.clone()], now), &query());
        assert_eq!(watches.subscribed(id), [newest(id, &left)]);
        watches.ended(id, WatchEnd::Refused("module_removed"), now);
        assert_eq!(
            watches.logs_notice(&left.visit).unwrap().line(),
            "This module was removed."
        );
        assert!(watches.processes_allowed(&left.visit));
        assert!(!watches.logs_allowed(&session(&left)));
        assert!(watches.line_targets(id).is_empty());
        assert_eq!(watches.next_retry(), None);
        assert!(watches.poll(now + Duration::from_secs(120)).is_empty());
        let joining = demand(2, query());
        assert!(watches.set_demand([left, joining.clone()], now).is_empty());
        assert_eq!(
            watches.logs_notice(&joining.visit),
            Some(SectionNotice::ModuleRemoved)
        );
    }

    #[test]
    fn other_refusals_back_off_like_spawn_events_up_to_sixty_seconds() {
        let mut now = Instant::now();
        let mut watches = LogWatches::default();
        let left = demand(1, query());
        let mut id = only_subscribe(watches.set_demand([left.clone()], now), &query());
        for seconds in [2, 4, 8, 16, 32, 60, 60] {
            watches.ended(id, WatchEnd::Refused("forbidden"), now);
            assert_eq!(watches.logs_notice(&left.visit), None);
            let deadline = now + Duration::from_secs(seconds);
            assert_eq!(watches.next_retry(), Some(deadline));
            assert!(watches.poll(deadline - Duration::from_millis(1)).is_empty());
            let next = only_subscribe(watches.poll(deadline), &query());
            assert_ne!(id, next);
            id = next;
            now = deadline;
        }

        assert_eq!(watches.subscribed(id), [newest(id, &left)]);
        assert_eq!(watches.line_targets(id), [session(&left)]);
        watches.ended(id, WatchEnd::Failed, now);
        assert_eq!(watches.next_retry(), Some(now + Duration::from_secs(2)));
        assert!(watches.set_demand([], now).is_empty());
        assert_eq!(watches.next_retry(), None);
        assert!(watches.poll(now + Duration::from_secs(2)).is_empty());
    }

    #[test]
    fn clean_end_reopens_after_reopen_after_and_old_attempt_cannot_affect_it() {
        let now = Instant::now();
        let mut watches = LogWatches::default();
        let left = demand(1, query());
        let first = only_subscribe(watches.set_demand([left.clone()], now), &query());
        watches.ended(first, WatchEnd::Failed, now);
        let now = now + Duration::from_secs(2);
        let second = only_subscribe(watches.poll(now), &query());
        assert_eq!(watches.subscribed(second), [newest(second, &left)]);
        watches.ended(second, WatchEnd::Clean, now);
        assert_eq!(watches.next_retry(), Some(now + REOPEN_AFTER));
        assert!(
            watches
                .poll(now + REOPEN_AFTER - Duration::from_millis(1))
                .is_empty()
        );
        let third = only_subscribe(watches.poll(now + REOPEN_AFTER), &query());
        assert_ne!(second, third);
        assert!(watches.subscribed(second).is_empty());
        assert!(watches.line_targets(second).is_empty());
        watches.ended(second, WatchEnd::Refused("unknown_method"), now);
        assert_eq!(watches.logs_notice(&left.visit), None);
        assert_eq!(watches.subscribed(third), [newest(third, &left)]);
    }

    #[test]
    fn processes_method_not_offered_stops_only_processes_until_details_reopen() {
        let now = Instant::now();
        let mut watches = LogWatches::default();
        let mut left = demand(1, query());
        let old_visit = left.visit.clone();
        let id = only_subscribe(watches.set_demand([left.clone()], now), &query());
        assert_eq!(watches.subscribed(id), [newest(id, &left)]);
        assert!(watches.processes_allowed(&left.visit));
        watches.processes_refused(&left.visit, "unknown_operation");
        assert_eq!(
            watches.processes_notice(&left.visit).unwrap().line(),
            "This version of CortexKit doesn’t report it yet."
        );
        assert!(watches.set_demand([left.clone()], now).is_empty());
        assert!(!watches.processes_allowed(&left.visit));
        assert!(watches.logs_allowed(&session(&left)));
        assert_eq!(watches.logs_notice(&left.visit), None);

        assert_eq!(watches.set_demand([], now), [Action::Close(id)]);
        left.visit.generation += 1;
        left.log.as_mut().unwrap().generation += 1;
        only_subscribe(watches.set_demand([left.clone()], now), &query());
        watches.processes_refused(&old_visit, "unknown_operation");
        assert!(watches.processes_allowed(&left.visit));
        assert_eq!(watches.processes_notice(&left.visit), None);
    }

    #[test]
    fn logs_method_not_offered_stops_reads_and_closes_the_watch_until_reconnect() {
        let now = Instant::now();
        let mut watches = LogWatches::default();
        let (mut left, right) = (demand(1, query()), demand(2, query()));
        let id = only_subscribe(
            watches.set_demand([left.clone(), right.clone()], now),
            &query(),
        );
        assert_eq!(
            watches.subscribed(id),
            [newest(id, &left), newest(id, &right)]
        );
        let mut left_log = LogBuffer::new(1);
        let mut right_log = LogBuffer::new(2);
        left_log.set_request(Some(query()), now);
        right_log.set_request(Some(query()), now);
        let left_read = left_log.request_newest(&session(&left)).unwrap();
        let right_read = right_log.request_newest(&session(&right)).unwrap();

        assert!(left_log.page_failed(&left_read));
        assert!(
            watches
                .logs_refused(&left_read, "unknown_op", now)
                .is_empty()
        );
        assert_eq!(
            watches.logs_notice(&left.visit).unwrap().line(),
            "This version of CortexKit doesn’t report it yet."
        );
        assert!(left_log.lines().is_none());
        assert!(!watches.logs_allowed(&session(&left)));
        assert!(watches.processes_allowed(&left.visit));
        assert!(watches.logs_allowed(&session(&right)));
        assert_eq!(watches.line_targets(id), [session(&right)]);

        assert!(right_log.page_failed(&right_read));
        assert_eq!(
            watches.logs_refused(&right_read, "unknown_op", now),
            [Action::Close(id)]
        );
        assert!(
            watches
                .set_demand([left.clone(), right], now + Duration::from_secs(120))
                .is_empty()
        );
        assert!(watches.reconnect().is_empty());
        left.visit.generation += 1;
        left.log.as_mut().unwrap().generation += 1;
        let fresh = only_subscribe(watches.set_demand([left.clone()], now), &query());
        assert_ne!(fresh, id);
        assert!(
            watches
                .logs_refused(&left_read, "unknown_op", now)
                .is_empty()
        );
        assert_eq!(watches.subscribed(fresh), [newest(fresh, &left)]);
        assert!(watches.logs_allowed(&session(&left)));
        assert_eq!(watches.logs_notice(&left.visit), None);
    }

    #[test]
    fn method_not_offered_watch_end_shows_one_notice_and_filter_edits_do_not_revive_it() {
        for code in [
            "unknown_method",
            "unknown_operation",
            "unknown_op",
            "method_not_found",
            "not_implemented",
        ] {
            let now = Instant::now();
            let mut watches = LogWatches::default();
            let (mut left, right) = (demand(1, query()), demand(2, query()));
            let id = only_subscribe(
                watches.set_demand([left.clone(), right.clone()], now),
                &query(),
            );
            assert_eq!(
                watches.subscribed(id),
                [newest(id, &left), newest(id, &right)]
            );
            watches.ended(id, WatchEnd::Refused(code), now);
            for window in [&left, &right] {
                assert_eq!(
                    watches.logs_notice(&window.visit).unwrap().line(),
                    "This version of CortexKit doesn’t report it yet."
                );
                assert!(watches.processes_allowed(&window.visit));
                assert!(!watches.logs_allowed(&session(window)));
            }
            assert_eq!(watches.next_retry(), None);
            assert!(watches.poll(now + Duration::from_secs(60)).is_empty());

            let mut replacement = session(&left);
            replacement.request.text = Some("filter".into());
            replacement.generation += 1;
            left.log = None;
            assert!(
                watches
                    .set_demand([left.clone(), right.clone()], now)
                    .is_empty()
            );
            assert_eq!(
                watches.logs_notice(&left.visit),
                Some(SectionNotice::NotOffered)
            );
            left.log = Some(replacement);
            assert!(
                watches
                    .set_demand(
                        [left.clone(), right.clone()],
                        now + Duration::from_millis(300)
                    )
                    .is_empty()
            );
            assert_eq!(
                watches.logs_notice(&left.visit),
                Some(SectionNotice::NotOffered)
            );

            left.visit.generation += 1;
            left.log.as_mut().unwrap().generation += 1;
            let next_request = session(&left).request;
            let next_id = only_subscribe(
                watches.set_demand([left.clone(), right.clone()], now),
                &next_request,
            );
            assert_eq!(watches.subscribed(next_id), [newest(next_id, &left)]);
            assert_eq!(watches.logs_notice(&left.visit), None);
            assert_eq!(
                watches.logs_notice(&right.visit),
                Some(SectionNotice::NotOffered)
            );
        }
    }
}
