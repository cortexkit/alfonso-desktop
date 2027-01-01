//! Reads the Runs tab of every window that shows it, and follows the
//! Spending Tracker's Runs watch while any of them reads.
//!
//! The rules of what each window reads are core's ([`Live`]); this module
//! works out what each window shows, sends the reads core asks for over
//! this computer's daemon connection, and hands each answer back to the
//! window it was asked for. Each window's Runs are a key of their own, so
//! an answer for one window draws that window again and no other.

use std::sync::Arc;
use std::time::{Duration, Instant};

use alfonso_core::analytics::runs::live::{self, Link, Live as Planner, Receipt, Sight, Window};
use alfonso_core::analytics::{Analytics, Tab};
use alfonso_core::model::Source;
use alfonso_core::wire::runs::v2::{self, Read, ScopedRead};
use alfonso_core::wire::{self, Op, REOPEN_AFTER, retry_wait};
use subc_client_rs::{CallError, SubcConsumer, SubscribeOptions};
use tokio::sync::oneshot;

use super::{Data, Live, Out};
use crate::shown::{Change, Shown, ShownBy};
use crate::state::{App, WindowId};
use crate::views::Component;

/// Every window's Runs, and the watch they share.
pub(crate) struct Held<W = WindowId> {
    pub(crate) live: Planner<W>,
    arrivals: Vec<Arrival<W>>,
    /// The watch under way, if any.
    watch: Option<Watch>,
    /// How many watches have begun: each is numbered, so the events of one
    /// that was stopped are never taken for its successor's.
    begun: u64,
}

impl<W> Default for Held<W> {
    fn default() -> Self {
        Held {
            live: Planner::default(),
            arrivals: Vec::new(),
            watch: None,
            begun: 0,
        }
    }
}

/// A watch under way, over one connection. Dropping it stops the watch,
/// during its pause after a failure too.
struct Watch {
    number: u64,
    connection: u64,
    _stop: oneshot::Sender<()>,
}

/// What the watch reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// It opened, at first or again after it ended.
    Attached,
    /// Something the Runs reads show may have changed.
    Notice,
}

type Apply<W> = Box<dyn FnOnce(&mut Planner<W>, &W, &Receipt<'_>, Instant) -> bool + Send>;

enum Arrival<W> {
    Read(W, Link, Apply<W>),
    Watch(u64, Link, Event),
}

impl<W: Clone + Eq + std::hash::Hash> Arrival<W> {
    fn page(
        window: W,
        sent: Link,
        ticket: v2::Ticket,
        reply: Result<v2::ScopedListPage, v2::ScopedFailure>,
    ) -> Self {
        Self::Read(
            window,
            sent,
            Box::new(move |live, id, receipt, clock| {
                live.apply_scoped_page(id, receipt, ticket, reply, clock)
            }),
        )
    }

    fn rows(window: W, sent: Link, ticket: v2::Ticket, reply: ReplyOf<v2::RowsReply>) -> Self {
        Self::Read(
            window,
            sent,
            Box::new(move |live, id, receipt, _| {
                live.apply_scoped_rows(id, receipt, ticket, reply)
            }),
        )
    }

    fn detail(
        window: W,
        sent: Link,
        ticket: v2::DetailTicket,
        reply: ReplyOf<v2::ScopedDetail>,
    ) -> Self {
        Self::Read(
            window,
            sent,
            Box::new(move |live, id, receipt, _| {
                live.apply_scoped_detail(id, receipt, ticket, reply)
            }),
        )
    }
}

#[derive(Clone, Copy)]
enum Route {
    Missing,
    Disconnected(u64),
    Connected(Link),
}

impl Route {
    fn current(consumer: Option<&Arc<SubcConsumer>>, reported_epoch: Option<u64>) -> Self {
        let Some(consumer) = consumer else {
            return Self::Missing;
        };
        // The consumer keeps its address even when the daemon link comes back.
        let connection = Arc::as_ptr(consumer) as usize as u64;
        Self::at_epoch(connection, consumer.current_epoch(), reported_epoch)
    }

    fn at_epoch(connection: u64, epoch: u64, reported_epoch: Option<u64>) -> Self {
        if reported_epoch.is_none_or(|reported| reported != 0 && reported == epoch) {
            Self::Connected(Link { connection, epoch })
        } else {
            Self::Disconnected(connection)
        }
    }

    fn link(self) -> Option<Link> {
        match self {
            Self::Connected(link) => Some(link),
            _ => None,
        }
    }
}

impl<W: Clone + Eq + std::hash::Hash> Held<W> {
    /// Starts the watch when some window reads its list and none is under
    /// way over that connection, and stops it once none reads. A watch over
    /// another connection than the windows read over is replaced, and its
    /// events are no longer taken. One that failed and waits before opening
    /// again is still under way: only the windows decide when it stops.
    /// `start` begins a watch with the number given and returns the sender
    /// that stops it.
    fn keep_watch(&mut self, start: impl FnOnce(u64) -> oneshot::Sender<()>) {
        match (self.live.watch_connection(), &self.watch) {
            (Some(wanted), Some(watch)) if watch.connection == wanted => {}
            (Some(wanted), _) => {
                self.begun += 1;
                self.watch = Some(Watch {
                    number: self.begun,
                    connection: wanted,
                    _stop: start(self.begun),
                });
            }
            (None, _) => self.stop_watch(),
        }
    }

    /// Stops the watch, as when there is no connection to watch over.
    fn stop_watch(&mut self) {
        self.watch = None;
    }

    /// Takes an event of watch `number`, unless that watch was stopped.
    fn watch_event(&mut self, number: u64, event: Event) {
        if self.watch.as_ref().map(|watch| watch.number) != Some(number) {
            return;
        }
        match event {
            Event::Attached => self.live.attached(),
            Event::Notice => self.live.notice(),
        }
    }

    /// The window can change dates or computers while a reply waits in the
    /// queue. Check what it shows now against the list that requested the
    /// reply, before replacing that list or starting another read.
    fn take_arrivals(
        &mut self,
        analytics: &Analytics,
        sights: &[(W, Sight)],
        route: impl Fn() -> Route,
        clock: Instant,
    ) -> Vec<W> {
        let mut keys = Vec::new();
        for arrival in std::mem::take(&mut self.arrivals) {
            let link = route().link();
            match arrival {
                Arrival::Watch(number, sent, event) => {
                    if link == Some(sent) {
                        self.watch_event(number, event);
                    }
                }
                Arrival::Read(window, sent, apply) => {
                    let Some((_, sight)) = sights.iter().find(|(id, _)| *id == window) else {
                        continue;
                    };
                    let receipt = Receipt {
                        analytics,
                        sight: *sight,
                        link,
                        sent,
                    };
                    let changed = apply(&mut self.live, &window, &receipt, clock);
                    if changed && !keys.contains(&window) {
                        keys.push(window);
                    }
                }
            }
        }
        keys
    }

    fn sync(&mut self, sights: Vec<(W, Sight)>, route: Route, analytics: &Analytics) -> Vec<W> {
        match route {
            Route::Disconnected(connection) => {
                self.live.sync_disconnected(sights, connection, analytics)
            }
            _ => self.live.sync_scoped(sights, route.link(), analytics),
        }
    }
}

/// What window `which` shows of Runs: the tab in an Analytics pane, over
/// the dates Analytics shows, or nothing.
pub(crate) fn sight(s: &App, which: WindowId) -> Sight {
    let shown = s.data.analytics.tab == Tab::Runs
        && s.shown_panes(which)
            .iter()
            .any(|(_, component)| *component == Component::Analytics);
    if !shown {
        return Sight::Hidden;
    }
    Sight::Shown(live::range(
        s.data.analytics.span,
        crate::panes::analytics::at(s),
    ))
}

/// A hidden window doesn't need live rows. A look-only window can be drawn
/// without a screen, so it still reads the selected tab, never sample data.
pub(crate) fn sights(s: &App) -> Vec<(WindowId, Sight)> {
    s.windows
        .ids()
        .into_iter()
        .map(|id| {
            let window = s.windows.get(id);
            let live =
                s.model.source == Source::Live && (window.on_screen || window.gate.looks_only());
            (id, if live { sight(s, id) } else { Sight::Hidden })
        })
        .collect()
}

/// Window `which`'s Runs, as its draw reads them: a change to another
/// window's Runs doesn't draw this one again.
pub(crate) fn window(s: &App, which: WindowId) -> Option<&Window> {
    ShownBy::of(&s.data.runs_tab, &which).live.window(&which)
}

/// The catalog ids of the models the rows of window `which`'s Runs list
/// in sight name, so their names are read. Only those rows are looked at,
/// however long the list: this runs on every poll.
pub(crate) fn model_ids(s: &App, which: WindowId) -> Vec<String> {
    let Some(listing) = window(s, which).and_then(Window::listing) else {
        return Vec::new();
    };
    let mut ids: Vec<String> = Vec::new();
    for model in listing.visible_rows().flat_map(|row| &row.models) {
        if let Some(id) = &model.model {
            let id = alfonso_core::wire::model_names::id(id, model.provider.as_deref());
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    ids
}

/// Changes window `which`'s Runs as a press in it does, draws that window
/// again when `edit` says something changed, and has the poll send what
/// became due.
pub(crate) fn edit(s: &mut App, which: WindowId, edit: impl FnOnce(&mut Window) -> bool) {
    let mut changed = false;
    ShownBy::apply(&mut s.data.runs_tab, |held| {
        changed = edit(held.live.window_mut(which));
        if changed {
            Change::Keys(vec![which])
        } else {
            Change::None
        }
    });
    if changed {
        s.wake_for_poll();
    }
}

/// Records the rows window `which` drew of its Runs list. The rows in
/// sight decide which are refreshed after a change, so a change wakes the
/// poll that sends those reads; nothing drawn changes until they answer.
pub(crate) fn in_sight(s: &mut App, which: WindowId, rows: std::ops::Range<usize>) {
    // A window that has just closed can still lay out its last frame.
    if !s.windows.has(which) {
        return;
    }
    let held = ShownBy::quiet(&mut s.data.runs_tab);
    if held.live.window(&which).is_some() && held.live.window_mut(which).in_sight(rows) {
        s.wake_for_poll();
    }
}

/// Records whether the last call loaded in window `which`'s open detail,
/// or the end of its empty list of calls, is in sight. The next page of
/// calls is read only while it is, so a change wakes the poll that sends
/// that read; nothing drawn changes until it answers.
pub(crate) fn calls_in_sight(s: &mut App, which: WindowId, in_sight: bool) {
    if !s.windows.has(which) {
        return;
    }
    let held = ShownBy::quiet(&mut s.data.runs_tab);
    let open = held
        .live
        .window(&which)
        .is_some_and(|runs| runs.detail().is_some());
    if open && held.live.window_mut(which).calls_end_in_sight(in_sight) {
        s.wake_for_poll();
    }
}

impl Data {
    fn take_runs_arrivals(
        &mut self,
        sights: &[(WindowId, Sight)],
        route: impl Fn() -> Route,
        clock: Instant,
    ) -> bool {
        let analytics = Shown::peek(&self.analytics);
        let mut changed = false;
        ShownBy::apply(&mut self.runs_tab, |held| {
            let keys = held.take_arrivals(analytics, sights, route, clock);
            changed = !keys.is_empty();
            Change::Keys(keys)
        });
        changed
    }

    fn sync_runs(&mut self, sights: Vec<(WindowId, Sight)>, route: Route) -> bool {
        let analytics = Shown::peek(&self.analytics);
        let mut changed = false;
        ShownBy::apply(&mut self.runs_tab, |held| {
            let keys = held.sync(sights, route, analytics);
            changed = !keys.is_empty();
            Change::Keys(keys)
        });
        changed
    }

    #[cfg(test)]
    fn apply_runs_detail(
        &mut self,
        window: WindowId,
        ticket: v2::DetailTicket,
        reply: ReplyOf<v2::Detail>,
    ) {
        ShownBy::apply(&mut self.runs_tab, |held| {
            if held.live.apply_detail(&window, ticket, reply) {
                Change::Keys(vec![window])
            } else {
                Change::None
            }
        });
    }
}

impl Out {
    fn runs_arrival(&self, arrival: Arrival<WindowId>) {
        self.change(move |data| ShownBy::quiet(&mut data.runs_tab).arrivals.push(arrival));
    }
}

type ReplyOf<T> = Result<T, v2::Failure>;

impl Live {
    /// Brings every window's Runs up to what it shows, keeps the watch to
    /// the windows that read, and sends every read that is due.
    pub(crate) fn read_runs_tab(
        &self,
        data: &mut Data,
        sights: Vec<(WindowId, Sight)>,
        clock: Instant,
    ) -> (bool, Option<Duration>) {
        let consumer = self.consumer.get();
        let reported_epoch = data.sign_ins_transport_epoch;
        let current = || Route::current(consumer, reported_epoch);
        let replies_changed = data.take_runs_arrivals(&sights, current, clock);
        let route = current();
        let changed = data.sync_runs(sights, route) || replies_changed;
        let held = ShownBy::quiet(&mut data.runs_tab);
        let (Some(consumer), Some(sent)) = (consumer, route.link()) else {
            held.stop_watch();
            return (changed, None);
        };
        held.keep_watch(|number| {
            let (stop, stopped) = oneshot::channel();
            let (out, watch_consumer) = (self.out.clone(), consumer.clone());
            self.runtime
                .spawn(follow(consumer.clone(), stopped, move |event| {
                    let link = Link {
                        epoch: watch_consumer.current_epoch(),
                        ..sent
                    };
                    out.runs_arrival(Arrival::Watch(number, link, event));
                }));
            stop
        });
        // Starting a read is bookkeeping: what a window draws changes when
        // the answer comes.
        for (window, read) in held.live.scoped_reads(clock) {
            let (out, consumer) = (self.out.clone(), consumer.clone());
            self.runtime.spawn(async move {
                let arrival = match read {
                    ScopedRead::Page(ticket, request) => {
                        let reply = v2::read_list_scoped(&consumer, &request).await;
                        Arrival::page(window, sent, ticket, reply)
                    }
                    ScopedRead::Rows(ticket, request) => {
                        let reply = v2::read_rows(&consumer, &request).await;
                        Arrival::rows(window, sent, ticket, reply)
                    }
                };
                out.runs_arrival(arrival);
            });
        }
        // An open detail's first page of calls, or the next one while its
        // calls are shown and the last is in sight. Its answer is taken
        // only by the same detail, for the same execution, visit and range.
        for (window, ticket, request) in held.live.scoped_detail_reads() {
            let (out, consumer) = (self.out.clone(), consumer.clone());
            self.runtime.spawn(async move {
                let reply = v2::read_detail_scoped(&consumer, &request).await;
                out.runs_arrival(Arrival::detail(window, sent, ticket, reply));
            });
        }
        let due = held.live.read_wait(clock);
        let mut display_changed = false;
        let mut display_due = None;
        ShownBy::apply(&mut data.runs_tab, |held| {
            let (keys, next) = held.live.advance_display(clock);
            display_changed = !keys.is_empty();
            display_due = next;
            Change::Keys(keys)
        });
        (
            changed || display_changed,
            due.into_iter().chain(display_due).min(),
        )
    }
}

/// Follows `usage.runs.subscribe` (version 2) until `stopped`. A clean end
/// opens it again after a moment; a refusal, a lost route or a notice this
/// app can't read after a growing pause. Subscribing succeeds before the
/// Spending Tracker has looked at the request, so its refusal comes only as
/// how the stream ended. Every notice counts, even one that repeats a
/// cursor or a revision: a change of prices notifies too.
async fn follow(
    consumer: Arc<SubcConsumer>,
    mut stopped: oneshot::Receiver<()>,
    deliver: impl Fn(Event) + Send,
) {
    let mut failures = 0u32;
    loop {
        let (target, identity, body) =
            wire::request(Op::UsageRunsSubscribe, &v2::subscribe_params());
        let options = SubscribeOptions {
            event_buffer: 8,
            ..Default::default()
        };
        let ended: Result<(), String> = tokio::select! {
            _ = &mut stopped => return,
            subscribed = consumer.subscribe(target, identity, body, options) => match subscribed {
                Err(error) => Err(reason(&error)),
                Ok(mut stream) => {
                    deliver(Event::Attached);
                    loop {
                        tokio::select! {
                            _ = &mut stopped => return,
                            frame = stream.events().recv() => match frame {
                                Some(bytes) => match v2::notice(&bytes) {
                                    Ok(_) => {
                                        failures = 0;
                                        deliver(Event::Notice);
                                    }
                                    Err(why) => break Err(why),
                                },
                                None => break wire::ended(&mut stream).await.map_err(|error| reason(&error)),
                            }
                        }
                    }
                }
            }
        };
        let wait = match &ended {
            Ok(()) => REOPEN_AFTER,
            Err(why) => {
                failures = failures.saturating_add(1);
                alfonso_core::log_line!("runs: the watch ended: {why}");
                retry_wait(failures)
            }
        };
        tokio::select! {
            _ = &mut stopped => return,
            () = tokio::time::sleep(wait) => {}
        }
    }
}

/// Why the watch ended, for the log: a refusal's code, never its message.
fn reason(error: &CallError) -> String {
    match error {
        CallError::Module(refusal) => format!("refused: {}", refusal.code),
        other => wire::out_of_reach("astrocyte", other),
    }
}

/// Fills window `which`'s Runs with `pages` for a picture, as if each had
/// answered in turn, over `range` and `include_unmanaged`, the ones after
/// the first after a notice from the watch. Nothing is sent: a picture has
/// no connection, and its window reads nothing.
pub(crate) fn hold_for_scene(
    s: &mut App,
    which: WindowId,
    range: v2::Range,
    include_unmanaged: bool,
    pages: Vec<ReplyOf<Vec<u8>>>,
) {
    ShownBy::apply(&mut s.data.runs_tab, |held| {
        held.live
            .window_mut(which)
            .set_include_unmanaged(include_unmanaged);
        held.live
            .sync(vec![(which, Sight::Shown(Ok(range)))], Some(0));
        for (at, body) in pages.into_iter().enumerate() {
            if at > 0 {
                held.live.notice();
            }
            for (window, read) in held.live.reads() {
                if let Read::Page(ticket, request) = read {
                    let page = body
                        .clone()
                        .and_then(|body| v2::ListPage::decode(&body, &request.query));
                    held.live.apply_page(&window, ticket, page);
                }
            }
        }
        Change::Keys(vec![which])
    });
}

/// Answers window `which`'s open detail for a picture, as if each of
/// `pages` had answered in turn: the first page of calls, then each
/// further one once the calls are shown with the last in sight. The calls
/// stay shown when there is more than one page. Nothing is sent.
pub(crate) fn hold_detail_for_scene(s: &mut App, which: WindowId, pages: Vec<ReplyOf<Vec<u8>>>) {
    ShownBy::apply(&mut s.data.runs_tab, |held| {
        for (at, body) in pages.into_iter().enumerate() {
            if at > 0 {
                let runs = held.live.window_mut(which);
                runs.expand_calls(true);
                runs.calls_end_in_sight(true);
            }
            for (window, ticket, request) in held.live.detail_reads() {
                let detail = body
                    .clone()
                    .and_then(|body| v2::Detail::decode(&body, &request.key, request.range));
                held.live.apply_detail(&window, ticket, detail);
            }
        }
        Change::Keys(vec![which])
    });
}

/// The detail reads due now in every window, taken as the poll would send
/// them, so a test can answer each as a connection would, late or never.
#[cfg(test)]
pub(crate) fn take_detail_reads(
    s: &mut App,
) -> Vec<(WindowId, v2::DetailTicket, v2::DetailRequest)> {
    ShownBy::quiet(&mut s.data.runs_tab).live.detail_reads()
}

/// Hands a test's answer to a detail read back, as the connection's would
/// come.
#[cfg(test)]
pub(crate) fn answer_detail(
    s: &mut App,
    window: WindowId,
    ticket: v2::DetailTicket,
    reply: ReplyOf<v2::Detail>,
) {
    s.data.apply_runs_detail(window, ticket, reply);
}

/// A notice from the watch, after which every list page due in window
/// `which` answers with `body`, as a test's connection would. Refreshes of
/// rows in sight stay unanswered.
#[cfg(test)]
pub(crate) fn notice_with_page(s: &mut App, which: WindowId, body: &[u8]) {
    ShownBy::apply(&mut s.data.runs_tab, |held| {
        held.live.notice();
        for (window, read) in held.live.reads() {
            if let Read::Page(ticket, request) = read
                && window == which
            {
                let page = v2::ListPage::decode(body, &request.query);
                held.live.apply_page(&window, ticket, page);
            }
        }
        Change::Keys(vec![which])
    });
}

#[cfg(test)]
tests_in! { source: mod tests; }

#[cfg(test)]
mod scoped_tests {
    use super::*;
    use crate::panes::analytics::runs_scenes::{self, PAID_FIRST, PAID_NEXT, RECORDED};
    use alfonso_core::wire::analytics::computers::Computers;
    use serde_json::{Value, json};

    const LINK: Link = Link {
        connection: 7,
        epoch: 40,
    };
    const CONNECTED: Route = Route::Connected(LINK);
    const FLEET: &str = include_str!("../../fixtures/analytics-fleet-v1/cases.json");
    const FLEET_RANGE: v2::Range = v2::Range {
        from_ms: 0,
        to_ms: 3_600_000,
    };
    const LOCAL: Sight = Sight::Shown(Ok(RECORDED));
    const ALL: Sight = Sight::Shown(Ok(FLEET_RANGE));

    fn app() -> App {
        let mut app = App::with_config(
            crate::state::Options {
                sample: true,
                ..Default::default()
            },
            None,
            true,
        );
        *app.data.analytics = Analytics::this_computer();
        app
    }

    fn fleet_frame(name: &str) -> Value {
        let cases: Value = serde_json::from_str(FLEET).unwrap();
        cases["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["name"] == name)
            .unwrap()["exchanges"][0]
            .clone()
    }

    fn fleet_first() -> Value {
        fleet_frame("runs-interleaved-two-page-walk-with-tie")
    }

    fn expect_head<W: std::fmt::Debug>(
        read: (W, ScopedRead),
    ) -> (W, v2::Ticket, v2::ScopedListRequest) {
        let (window, ScopedRead::Page(ticket, request)) = read else {
            panic!("expected a page")
        };
        assert!(request.params().unwrap().get("after").is_none());
        (window, ticket, request)
    }

    fn take_list<W: Clone + Eq + std::hash::Hash + std::fmt::Debug>(
        held: &mut Held<W>,
        clock: Instant,
    ) -> (W, v2::Ticket, v2::ScopedListRequest) {
        let [read]: [_; 1] = held.live.scoped_reads(clock).try_into().unwrap();
        expect_head(read)
    }

    fn page<W: Clone + Eq + std::hash::Hash>(
        held: &mut Held<W>,
        (window, ticket, request): (W, v2::Ticket, v2::ScopedListRequest),
        body: &[u8],
    ) {
        held.arrivals.push(Arrival::page(
            window,
            LINK,
            ticket,
            v2::ScopedListPage::decode(body, &request),
        ));
    }

    fn detail<W: Clone + Eq + std::hash::Hash>(
        held: &mut Held<W>,
        (window, ticket, request): (W, v2::DetailTicket, v2::ScopedDetailRequest),
        body: &[u8],
    ) {
        held.arrivals.push(Arrival::detail(
            window,
            LINK,
            ticket,
            v2::ScopedDetail::decode(body, &request),
        ));
    }

    #[test]
    fn shared_credit_capability_changes_restart_the_runs_walk_at_page_one() {
        use alfonso_core::wire::health::ModuleNames;

        let names = |supported: bool| {
            let provides = if supported {
                vec!["shared-credit-history/v1"]
            } else {
                vec![]
            };
            ModuleNames::from_catalog(&serde_json::from_value(json!({
                "generation": 1,
                "modules": [{
                    "module_id": "astrocyte", "nonce_verified": true, "ready": true,
                    "roles": [], "control_ops": [],
                    "capabilities": {"provides": provides, "requires": [], "must_never_reach": []}
                }]
            })).unwrap())
        };
        let fixture: Value = serde_json::from_slice(include_bytes!(
            "../../fixtures/shared-credit-history-v1/disputed-runs.json"
        ))
        .unwrap();
        let pages = fixture["pages"].as_array().unwrap();
        let body =
            |index: usize| serde_json::to_vec(&json!({"result": pages[index]["result"]})).unwrap();
        let sight = Sight::Shown(Ok(v2::Range {
            from_ms: pages[0]["params"]["from_ms"].as_i64().unwrap(),
            to_ms: pages[0]["params"]["to_ms"].as_i64().unwrap(),
        }));
        let clock = Instant::now();

        for (supported, round_trip) in [(false, false), (true, false), (true, true)] {
            let mut s = app();
            let window = s.windows.first_id();
            let data = &mut *s.data;
            let all = vec![(window, sight)];
            data.analytics.set_computers(Computers::All);
            data.restored_catalog(LINK.epoch, names(supported), false);
            assert!(data.sync_runs(all.clone(), CONNECTED));
            let held = ShownBy::quiet(&mut data.runs_tab);
            let head = take_list(held, clock);
            assert_eq!(
                head.2
                    .params()
                    .unwrap()
                    .get("credit_history")
                    .and_then(Value::as_str),
                supported.then_some("shared")
            );
            page(held, head, &body(0));
            assert!(data.take_runs_arrivals(&all, || CONNECTED, clock));
            let held = ShownBy::quiet(&mut data.runs_tab);
            held.live.window_mut(window).in_sight(0..1);
            let [(owner, ScopedRead::Page(ticket, continuation))]: [_; 1] =
                held.live.scoped_reads(clock).try_into().unwrap()
            else {
                panic!("expected a continuation");
            };
            let params = continuation.params().unwrap();
            assert_eq!(params["after"], pages[1]["params"]["after"]);
            assert_eq!(
                params.get("credit_history").and_then(Value::as_str),
                supported.then_some("shared")
            );
            page(held, (owner, ticket, continuation), &body(1));

            data.restored_catalog(LINK.epoch, names(!supported), false);
            let current = if round_trip { supported } else { !supported };
            if round_trip {
                data.restored_catalog(LINK.epoch, names(supported), false);
            }
            assert!(!data.take_runs_arrivals(&all, || CONNECTED, clock));
            assert!(data.sync_runs(all, CONNECTED));
            assert!(window_listing(data, window).totals().is_none());
            let (_, _, head) = take_list(ShownBy::quiet(&mut data.runs_tab), clock);
            assert_eq!(
                head.params()
                    .unwrap()
                    .get("credit_history")
                    .and_then(Value::as_str),
                current.then_some("shared")
            );
        }
    }

    #[test]
    fn queued_runs_page_is_rejected_before_sync_when_no_longer_current() {
        let clock = Instant::now();
        let body = runs_scenes::recorded_list(&[PAID_FIRST]);
        for case in [
            "date",
            "hidden",
            "closed",
            "scope visit",
            "epoch",
            "dropped",
        ] {
            let mut s = app();
            let window = s.windows.first_id();
            let data = &mut *s.data;
            assert_eq!(data.analytics.computers(), Computers::This);
            assert!(data.sync_runs(vec![(window, LOCAL)], CONNECTED));
            let held = ShownBy::quiet(&mut data.runs_tab);
            let read = take_list(held, clock);
            assert!(read.2.params().unwrap().get("computers").is_none());
            assert!(v2::ScopedListPage::decode(&body, &read.2).is_ok());
            page(held, read, &body);

            let (mut current, mut route) = (vec![(window, LOCAL)], CONNECTED);
            match case {
                "date" => current[0].1 = ALL,
                "hidden" => current[0].1 = Sight::Hidden,
                "closed" => current.clear(),
                "scope visit" => {
                    data.analytics.set_computers(Computers::All);
                    data.analytics.set_computers(Computers::This);
                }
                "epoch" => {
                    route = Route::at_epoch(LINK.connection, LINK.epoch + 1, Some(LINK.epoch + 1))
                }
                "dropped" => route = Route::at_epoch(LINK.connection, LINK.epoch, Some(0)),
                _ => unreachable!(),
            }
            let before = ShownBy::version(&data.runs_tab);
            assert!(
                !data.take_runs_arrivals(&current, || route, clock),
                "published a stale Runs page after {case}"
            );
            assert_eq!(ShownBy::version(&data.runs_tab), before);
            assert!(window_listing(data, window).totals().is_none());
        }
    }

    fn window_listing(data: &Data, window: WindowId) -> &v2::Listing {
        ShownBy::peek(&data.runs_tab)
            .live
            .window(&window)
            .unwrap()
            .listing()
            .unwrap()
    }

    #[test]
    fn runs_reattaches_with_the_same_local_visit_even_after_an_observed_drop() {
        let clock = Instant::now();
        for observed_drop in [false, true] {
            let mut s = app();
            let window = s.windows.first_id();
            let data = &mut *s.data;
            let sights = [(window, LOCAL)];
            data.sync_runs(sights.to_vec(), CONNECTED);
            let held = ShownBy::quiet(&mut data.runs_tab);
            let read = take_list(held, clock);
            page(held, read, &runs_scenes::recorded_list(&[PAID_FIRST]));
            assert!(data.take_runs_arrivals(&sights, || CONNECTED, clock));
            let visit = window_listing(data, window).visit_number();
            let key = runs_scenes::detail_key(PAID_FIRST);
            let held = ShownBy::quiet(&mut data.runs_tab);
            held.live.window_mut(window).select(key.clone());
            assert!(held.live.window_mut(window).open_detail(key.clone()));
            let [old]: [_; 1] = held.live.scoped_detail_reads().try_into().unwrap();
            let old_params = old.2.params().unwrap();
            assert!(old_params.get("computers").is_none());
            assert_eq!(old_params["key"], json!(key));
            assert_eq!(old_params["to_ms"], RECORDED.to_ms);
            assert!(v2::ScopedDetail::decode(PAID_FIRST, &old.2).is_ok());
            detail(held, old, PAID_FIRST);

            let restored = Route::at_epoch(LINK.connection, LINK.epoch + 1, Some(LINK.epoch + 1));
            let down = Route::at_epoch(LINK.connection, LINK.epoch, Some(0));
            assert!(!data.take_runs_arrivals(
                &sights,
                || if observed_drop { down } else { restored },
                clock
            ));
            if observed_drop {
                data.sync_runs(sights.to_vec(), down);
                let held = ShownBy::quiet(&mut data.runs_tab);
                assert!(held.live.scoped_reads(clock).is_empty());
                assert!(held.live.scoped_detail_reads().is_empty());
                assert_eq!(held.live.watch_connection(), None);
                assert_eq!(held.live.read_wait(clock), None);
            }
            data.sync_runs(sights.to_vec(), restored);
            let listing = window_listing(data, window);
            assert_eq!(listing.visit_number(), visit);
            assert_eq!(listing.scope().connection, LINK.connection);
            assert_eq!(listing.selected(), Some(&key));
            assert_eq!(listing.rows().count(), 1);
            let held = ShownBy::quiet(&mut data.runs_tab);
            let pages = held.live.window(&window).unwrap().detail().unwrap();
            assert_eq!(pages.key(), &key);
            assert!(
                pages.detail().is_none(),
                "only the new attachment may answer"
            );
            let [(_, ScopedRead::Page(_, top))]: [_; 1] =
                held.live.scoped_reads(clock).try_into().unwrap()
            else {
                panic!("expected a top page")
            };
            assert!(top.params().unwrap().get("after").is_none());
            let [(_, _, new)]: [_; 1] = held.live.scoped_detail_reads().try_into().unwrap();
            assert_eq!(new.params().unwrap(), old_params);
            assert_eq!(held.live.read_wait(clock), None, "This has no timer");
        }
    }

    #[test]
    fn runs_scope_change_publishes_the_clear_before_the_fleet_reply() {
        let clock = Instant::now();
        let mut s = app();
        let window = s.windows.first_id();
        let data = &mut *s.data;
        data.sync_runs(vec![(window, LOCAL)], CONNECTED);
        let held = ShownBy::quiet(&mut data.runs_tab);
        let read = take_list(held, clock);
        page(held, read, &runs_scenes::recorded_list(&[PAID_FIRST]));
        assert!(data.take_runs_arrivals(&[(window, LOCAL)], || CONNECTED, clock));
        assert_eq!(window_listing(data, window).totals().unwrap().executions, 1);
        data.analytics.set_computers(Computers::All);
        let before = ShownBy::version(&data.runs_tab);
        let sights = [(window, ALL)];
        assert!(data.sync_runs(sights.to_vec(), CONNECTED));
        assert_ne!(ShownBy::version(&data.runs_tab), before);
        assert!(window_listing(data, window).totals().is_none());
        assert!(window_listing(data, window).selected().is_none());
        let held = ShownBy::quiet(&mut data.runs_tab);
        let read = take_list(held, clock);
        let frame = fleet_first();
        let params = read.2.params().unwrap();
        for name in ["computers", "from_ms", "to_ms", "v"] {
            assert_eq!(params[name], frame["request"]["params"][name]);
        }
        let body = serde_json::to_vec(&frame["reply"]).unwrap();
        page(held, read, &body);
        let applied = clock + Duration::from_secs(60);
        assert!(data.take_runs_arrivals(&sights, || CONNECTED, applied));
        let listing = window_listing(data, window);
        assert_eq!(listing.totals().unwrap().cost[0].nanos, 144);
        assert!(!listing.coverage().unwrap().partial());
        let held = ShownBy::quiet(&mut data.runs_tab);
        assert_eq!(held.live.read_wait(applied), Some(Duration::from_secs(300)));
        let due = applied + Duration::from_secs(300);
        assert!(
            held.live
                .scoped_reads(due - Duration::from_nanos(1))
                .is_empty()
        );
        take_list(held, due);
        assert_eq!(held.live.read_wait(due), None);
        assert!(held.live.scoped_reads(due).is_empty());
    }

    #[test]
    fn two_all_runs_windows_share_one_local_watch_and_stopped_or_hidden_lists_do_not_read() {
        let start = Instant::now();
        let mut analytics = Analytics::default();
        analytics.set_computers(Computers::All);
        let both = [(1, ALL), (2, ALL)];
        let mut held = Held::<u8>::default();
        let mut watches = Vec::new();
        let mut keep_watch = |held: &mut Held<u8>| {
            held.keep_watch(|number| {
                watches.push(number);
                oneshot::channel().0
            })
        };
        assert_eq!(held.sync(both.to_vec(), CONNECTED, &analytics), [1, 2]);
        keep_watch(&mut held);
        keep_watch(&mut held);
        let reads = held.live.scoped_reads(start);
        assert_eq!(reads.len(), 2);
        let body = serde_json::to_vec(&fleet_first()["reply"]).unwrap();
        for read in reads {
            let read = expect_head(read);
            let id = read.0;
            page(&mut held, read, &body);
            assert_eq!(
                held.take_arrivals(&analytics, &both, || CONNECTED, start),
                [id]
            );
            assert!(held.live.window_mut(id).in_sight(0..1));
        }
        assert!(held.live.scoped_reads(start).is_empty());
        let sights = [(1, ALL), (2, Sight::Hidden)];
        assert_eq!(held.sync(sights.to_vec(), CONNECTED, &analytics), [2]);
        keep_watch(&mut held);
        assert_eq!(watches, [1]);
        held.arrivals.push(Arrival::Watch(1, LINK, Event::Notice));
        assert!(
            held.take_arrivals(&analytics, &sights, || CONNECTED, start)
                .is_empty()
        );
        let (window, ticket, _) = take_list(&mut held, start);
        assert_eq!(window, 1);
        let reply = Err(v2::Failure::Refused {
            code: v2::Refusal::NotPermitted,
            message: "refused".into(),
        }
        .into());
        held.arrivals
            .push(Arrival::page(window, LINK, ticket, reply));
        assert_eq!(
            held.take_arrivals(&analytics, &sights, || CONNECTED, start),
            [1]
        );
        assert!(held.live.window(&1).unwrap().listing().unwrap().stopped());
        for event in [Event::Notice, Event::Attached] {
            held.arrivals.push(Arrival::Watch(1, LINK, event));
        }
        let later = start + Duration::from_secs(600);
        assert!(
            held.take_arrivals(&analytics, &sights, || CONNECTED, later)
                .is_empty()
        );
        assert!(held.live.scoped_reads(later).is_empty());
        assert!(held.live.scoped_detail_reads().is_empty());
        assert_eq!(held.live.read_wait(later), None);
    }

    #[test]
    fn only_this_runs_watch_can_request_visible_rows() {
        let mut held = Held::<u8>::default();
        let analytics = Analytics::this_computer();
        let sights = [(1, LOCAL)];
        let clock = Instant::now();
        held.sync(sights.to_vec(), CONNECTED, &analytics);
        let read = take_list(&mut held, clock);
        page(&mut held, read, &runs_scenes::recorded_list(&[PAID_FIRST]));
        assert_eq!(
            held.take_arrivals(&analytics, &sights, || CONNECTED, clock),
            [1]
        );
        held.live.window_mut(1).in_sight(0..1);
        held.keep_watch(|_| oneshot::channel().0);
        held.arrivals.push(Arrival::Watch(1, LINK, Event::Notice));
        assert!(
            held.take_arrivals(&analytics, &sights, || CONNECTED, clock)
                .is_empty()
        );
        let [
            (_, ScopedRead::Page(..)),
            (_, ScopedRead::Rows(ticket, ask)),
        ]: [_; 2] = held.live.scoped_reads(clock).try_into().unwrap()
        else {
            panic!("expected a recheck and a local rows read")
        };
        assert_eq!(ask.keys, [runs_scenes::detail_key(PAID_FIRST)]);
        assert_eq!(ask.query.range, RECORDED);
        assert!(ask.params().unwrap().get("computers").is_none());
        let mut body: Value =
            serde_json::from_slice(&runs_scenes::recorded_list(&[PAID_FIRST])).unwrap();
        body["result"]["rows"][0]["status"] = json!("running");
        body["result"]["left"] = json!([]);
        let reply = v2::RowsReply::decode(&serde_json::to_vec(&body).unwrap());
        held.arrivals.push(Arrival::rows(1, LINK, ticket, reply));
        assert_eq!(
            held.take_arrivals(&analytics, &sights, || CONNECTED, clock),
            [1]
        );
        assert_eq!(
            held.live
                .window(&1)
                .unwrap()
                .listing()
                .unwrap()
                .rows()
                .next()
                .unwrap()
                .status,
            v2::Status::Running
        );
        assert!(held.live.scoped_reads(clock).is_empty());
    }

    #[test]
    fn runs_transcript_action_withholds_even_the_same_local_key_when_held_by_all() {
        use crate::dialog::{run_detail, run_transcript};

        let clock = Instant::now();
        let key = runs_scenes::detail_key(PAID_FIRST);
        for computers in [Computers::This, Computers::All] {
            let mut s = app();
            let window = s.windows.first_id();
            s.data.analytics.set_computers(computers);
            runs_scenes::recorded_steps(&mut s);
            runs_scenes::hold_worker_session(&mut s);
            let sights = [(window, LOCAL)];
            s.data.sync_runs(sights.to_vec(), CONNECTED);
            let held = ShownBy::quiet(&mut s.data.runs_tab);
            let read = take_list(held, clock);
            let mut body: Value =
                serde_json::from_slice(&runs_scenes::recorded_list(&[PAID_FIRST])).unwrap();
            if computers == Computers::All {
                body["result"]["computers"] = json!([
                    {"computer": key.computer, "name": null, "included": true, "revision": 1}
                ]);
            }
            page(held, read, &serde_json::to_vec(&body).unwrap());
            assert!(s.data.take_runs_arrivals(&sights, || CONNECTED, clock));
            edit(&mut s, window, |runs| runs.select(key.clone()));
            assert!(run_detail::open_in(&mut s, window, 1));

            run_transcript::open_for_scene(&mut s, window, 1);
            assert_eq!(
                run_transcript::shown_chat(&s, window).is_some(),
                computers == Computers::This,
                "the same key from the listing can reach the local reader only on This"
            );
            if computers == Computers::This {
                // Return to the detail so the same action can be tried once
                // its own reply has replaced the listing row.
                s.close_dialog(window);
            }

            let held = ShownBy::quiet(&mut s.data.runs_tab);
            let [read]: [_; 1] = held.live.scoped_detail_reads().try_into().unwrap();
            let params = read.2.params().unwrap();
            assert_eq!(params["key"], json!(key));
            let mut body: Value = serde_json::from_slice(PAID_FIRST).unwrap();
            if computers == Computers::All {
                assert_eq!(params["computers"], "fleet");
                body["result"]["computers"] = json!([
                    {"computer": key.computer, "name": null, "included": true}
                ]);
            } else {
                assert!(params.get("computers").is_none());
            }
            detail(held, read, &serde_json::to_vec(&body).unwrap());
            assert!(s.data.take_runs_arrivals(&sights, || CONNECTED, clock));
            let held = ShownBy::quiet(&mut s.data.runs_tab);
            let runs = held.live.window_mut(window);
            assert_eq!(runs.detail().unwrap().detail().unwrap().items.len(), 1);
            runs.expand_calls(true);
            runs.calls_end_in_sight(true);
            let [read]: [_; 1] = held.live.scoped_detail_reads().try_into().unwrap();
            assert!(read.2.params().unwrap().get("after").is_some());
            if computers == Computers::This {
                detail(held, read, PAID_NEXT);
                assert!(s.data.take_runs_arrivals(&sights, || CONNECTED, clock));
                assert_eq!(
                    super::window(&s, window)
                        .unwrap()
                        .detail()
                        .unwrap()
                        .detail()
                        .unwrap()
                        .items
                        .len(),
                    2
                );
            } else {
                assert_eq!(read.2.params().unwrap()["computers"], "fleet");
            }
            run_transcript::open_for_scene(&mut s, window, 1);
            assert_eq!(
                run_transcript::opened(&s, window).is_some(),
                computers == Computers::This
            );
            assert_eq!(
                run_transcript::shown_chat(&s, window).is_some(),
                computers == Computers::This
            );
        }
    }
}
