//! Service Connections' overview of the services outside this computer
//! (`alfonso_core::wire::connections`), for the Catalog and Sign-ins &
//! keys: read when either comes into a window's sight, followed by one
//! `connections.watch` while one stays in sight, and read again at each of
//! the watch's frames, as `alfonso_core::panes::connections::Follow` says.
//! A failed read keeps the last good overview and is tried again after a
//! growing pause while a page stays in sight; never in the background. A
//! frame of the watch during that pause reads at once instead: only a
//! working Service Connections sends one, and it says the overview changed.
//!
//! The watch tells the tool lists of plugin servers (`connection_tools`)
//! when it ends and when it works again. A watch that ended, or was stopped
//! when both pages left sight, opens again naming no digest, so Service
//! Connections answers with a first frame naming the current one: that
//! frame, and nothing earlier, says the watch works again. Subscribing
//! proves nothing, since a refusal comes only as how the stream ends.
//!
//! Also the one write of its own: a search provider's monthly limit, sent
//! once at a press the input gate let through, and never again by itself.
//! Its answer goes to the form on Sign-ins & keys, and the overview is read
//! again so the provider's line shows what Service Connections now has. The
//! changes to a plugin server's tools (`connection_tools`) go out through
//! the same calls, each waiting as long as its change needs.

use std::sync::Arc;
use std::time::Duration;

use alfonso_core::panes::catalog::ask_for_access::{Changes, SignIn};
use alfonso_core::panes::connections::Follow;
use alfonso_core::panes::connections::tools::shared::Stamp;
use alfonso_core::panes::connections::tools::target::Target;
use alfonso_core::wire::connections::ask_for_access::{self, SetError};
use alfonso_core::wire::connections::tools::{List, ListError, Refusal, Refused};
use alfonso_core::wire::connections::{
    self as wire, LimitRefusal, LimitSet, Overview, ToolTargets,
};
use alfonso_core::wire::{REOPEN_AFTER, Request, call, call_options, retry_wait};
use subc_client_rs::{CallError, CallOptions, SubcConsumer, SubscribeOptions};
use tokio::sync::oneshot;

use super::connection_tools;
use crate::shown::Shown;

pub(crate) mod add_server;
use crate::state::App;
use crate::views::Component;

pub(crate) enum Event {
    /// What a read of the overview came to, with when it was sent.
    Overview(Stamp, Result<(Overview, ToolTargets), OverviewFailure>),
    /// A frame of the watch numbered first, naming the overview's digest now.
    Frame(u64, String),
    /// The watch numbered first works again after it ended: its first frame
    /// since, naming the overview's digest now.
    Reopened(u64, String),
    /// The watch numbered first ended, however, after it worked.
    Ended(u64),
    /// How the monthly limit's write numbered first ended.
    Limit(u64, Result<LimitSet, LimitRefusal>),
    AccessPreference(SignIn, Result<bool, SetError>),
    /// What the tool list of a target, sent at the stamp given, came to.
    Tools(Target, Stamp, Result<List, ListError>),
    /// What the change to a tool, sent at the stamp given, came to.
    Wrote(Stamp, Result<(), Refusal>),
    /// What one approval of several tools, sent at the stamp given, came to.
    Approved(Stamp, Result<(), Refused>),
    /// What an overview read an added server asked for, sent at the stamp
    /// given, came to. The watch's own reads are `Overview`.
    Read(Stamp, Result<(Overview, ToolTargets), String>),
    /// How the key's create for an added server's press ended.
    Created(
        alfonso_core::panes::catalog::add_server::reserve::AttemptId,
        Result<Vec<u8>, CallError>,
    ),
    /// How the add of a server ended.
    Added(
        alfonso_core::panes::catalog::add_server::reserve::AttemptId,
        Result<Vec<u8>, CallError>,
    ),
    /// What the vault's list, read for a key an add may use again, came to.
    Inventory(
        alfonso_core::panes::catalog::add_server::dialog::InventoryRead,
        Result<Vec<u8>, CallError>,
    ),
    /// How the add of a program in this computer's MCP server settings
    /// ended: the opening that pressed, the press's number, and the reply.
    Adopted(u64, u64, Result<Vec<u8>, CallError>),
    /// What a read for the pages that set up a program run on this computer
    /// came to, or its adapter's watch.
    Program(add_server::stdio::Event),
}

pub(crate) enum OverviewFailure {
    Damaged(alfonso_core::wire::DamagedRead),
    Other(String),
}

fn overview_reply(
    reply: Result<Vec<u8>, CallError>,
) -> Result<(Overview, ToolTargets), OverviewFailure> {
    if let Err(error) = &reply
        && let Some(damage) = alfonso_core::wire::DamagedRead::from_call(wire::MODULE_ID, error)
    {
        return Err(OverviewFailure::Damaged(damage));
    }
    wire::overview_and_targets(reply).map_err(OverviewFailure::Other)
}

/// What Service Connections said, shared by every window.
#[derive(Default)]
pub(crate) struct Held {
    /// The last overview that answered; `None` before one has.
    pub overview: Option<Overview>,
    /// The plugin connections the last overview that answered lets tool
    /// lists be read through.
    pub(crate) targets: ToolTargets,
    /// The last read failed. With no overview held, Sign-ins & keys says
    /// Service Connections can't be read.
    pub failed: bool,
    pub damage: Option<alfonso_core::wire::DamagedRead>,
    follow: Follow,
    /// Reads that failed in a row, which set the pause before the next.
    failures: u32,
    /// The overview read `follow` counts as out, by the stamp it was sent
    /// with. An answer to any other read is one given up for a newer read,
    /// and is dropped.
    reading: Option<Stamp>,
    /// The read out is waiting out its pause after a failure. Dropping this
    /// ends the pause, and the read is never sent.
    paused: Option<oneshot::Sender<()>>,
    /// Whether some window shows either page, as last polled.
    visible: bool,
    /// The running watch: dropping it ends the watch.
    watch: Option<oneshot::Sender<()>>,
    /// The number of the last watch started, so what an earlier one sent
    /// after it was stopped is dropped.
    watches: u64,
    /// The watch ended, or was stopped, and hasn't worked since: the next
    /// one opens naming no digest.
    recover: bool,
    /// An overview whose connections and programs not added yet didn't
    /// change was kept without telling the pages, while no window showed
    /// Sign-ins & keys: the Catalog draws only those. That page is told
    /// once it comes into sight.
    unshown: bool,
    /// The number of the last monthly limit's write, so an answer finds the
    /// write it answers.
    pub(crate) writes: u64,
    pub(crate) access_preferences: Changes,
    /// The servers being added at an address, and their holds.
    pub(crate) adding: add_server::Adding,
    events: Vec<Event>,
    /// Stands in for Service Connections in a test, answering each request.
    #[cfg(test)]
    pub(crate) calls: Option<Calls>,
    /// The requests the test's stand-in left unanswered, oldest first, by
    /// method, with what each answer becomes.
    #[cfg(test)]
    held_for_test: Vec<(String, Answer)>,
    /// The watch a test drives, in place of a subscription.
    #[cfg(test)]
    watch_for_test: Option<TestWatch>,
    /// Every request the test's stand-in was handed, oldest first, by
    /// method, with how long its call would wait for an answer.
    #[cfg(test)]
    waits_for_test: Vec<(String, Duration)>,
}

/// What a request's answer becomes, once it comes.
#[cfg(test)]
type Answer = Box<dyn FnOnce(Result<Vec<u8>, CallError>) -> Event + Send>;

/// A test's stand-in for Service Connections: the answer to each request,
/// or `None` to leave it unanswered until the test hands one over
/// (`answer_held_for_test`, `answer_limit_for_test`).
#[cfg(test)]
pub(crate) type Calls = Arc<dyn Fn(&Request) -> Option<Result<Vec<u8>, CallError>> + Send + Sync>;

/// Whether some window shows the Catalog or Sign-ins & keys, whose rows
/// show what the overview says, or holds the configuration page of an
/// Alfonso on this computer: a grant of a local server's plugin there names
/// the digest the overview gives for that server. Gmail rules also need the
/// sending connection's name, even if none of those has been opened.
fn wanted(s: &App) -> bool {
    if Shown::peek(&s.data.permissions).has_gmail() && super::permission_reads::in_sight(s) {
        return true;
    }
    s.windows.ids().into_iter().any(|window| {
        crate::dialog::persona_config::wants_catalog(s, window)
            || s.shown_panes(window).iter().any(|(_, component)| {
                matches!(
                    component,
                    Component::Catalog | Component::Package | Component::SignIns
                )
            })
    })
}

/// Whether some window shows Sign-ins & keys, the one page that draws
/// what the overview says beyond its connections.
fn sign_ins_shown(s: &App) -> bool {
    s.windows.ids().into_iter().any(|window| {
        s.shown_panes(window)
            .iter()
            .any(|(_, component)| *component == Component::SignIns)
    })
}

/// Whether some window wants the vault's route kept open so `s.panes.sign_ins.vault`
/// holds the vault's list. Either the Catalog's side (while the overview names
/// a plugin's sign-in or key, or a connection to a server's address that can be
/// signed in to again, so its row names that key and its Sign in again runs on
/// the route), or AI Model Routing's own page while a tab names an account
/// routing gave no label ([`super::routing_page::wants_vault`]). Both go
/// through Sign-ins & keys' existing reader and state, never a second reader.
pub(crate) fn wants_vault(s: &App) -> bool {
    use alfonso_core::panes::connections::Shown as Health;
    let names_a_key = Shown::peek(&s.data.connections)
        .overview
        .as_ref()
        .is_some_and(|overview| {
            overview.connections.iter().any(|connection| {
                connection.plugin.is_some()
                    && (connection.credential.is_some()
                        || (connection.url.is_some()
                            && matches!(
                                Health::of(connection.state),
                                Some(Health::NeedsSignIn | Health::NotWorking)
                            )))
            })
        });
    let catalog_wants = names_a_key
        && s.windows.ids().into_iter().any(|window| {
            s.shown_panes(window)
                .iter()
                .any(|(_, component)| matches!(component, Component::Catalog | Component::Package))
        });
    catalog_wants || super::routing_page::wants_vault(s)
}

fn consumer(s: &App) -> Option<Arc<SubcConsumer>> {
    s.live
        .as_ref()
        .and_then(|live| live.consumer.get().cloned())
}

/// Whether reads can start: the app has its link to the daemon, or a test
/// stands in for Service Connections.
fn can_read(s: &App) -> bool {
    #[cfg(test)]
    if Shown::peek(&s.data.connections).calls.is_some() {
        return true;
    }
    consumer(s).is_some()
}

/// Runs `request` on the app's runtime after `after`, or answers it at once
/// in a test, and hands what it came to, as `answer` makes it, to the
/// window's next poll. False when it can't go: there is no link.
pub(super) fn send<F>(s: &mut App, request: Request, after: Duration, answer: F) -> bool
where
    F: FnOnce(Result<Vec<u8>, CallError>) -> Event + Send + 'static,
{
    send_with(s, request, after, call_options(), answer)
}

/// [`send`], with the call waiting as `options` say.
pub(super) fn send_with<F>(
    s: &mut App,
    request: Request,
    after: Duration,
    options: CallOptions,
    answer: F,
) -> bool
where
    F: FnOnce(Result<Vec<u8>, CallError>) -> Event + Send + 'static,
{
    send_until(s, request, after, options, None, false, answer)
}

/// [`send_with`], given up while it waits out `after` once `stopped` ends:
/// then it is never sent and nothing is handed on.
fn send_until<F>(
    s: &mut App,
    request: Request,
    after: Duration,
    options: CallOptions,
    stopped: Option<oneshot::Receiver<()>>,
    once: bool,
    answer: F,
) -> bool
where
    F: FnOnce(Result<Vec<u8>, CallError>) -> Event + Send + 'static,
{
    #[cfg(test)]
    if let Some(call) = Shown::peek(&s.data.connections).calls.clone() {
        // A test has no clock to wait on: a read paused after a failure
        // stays out until the test moves on.
        if !after.is_zero() {
            return true;
        }
        let body: serde_json::Value = serde_json::from_slice(&request.2).unwrap_or_default();
        // The adapter of local programs takes `{"op": …}`. It shares its
        // operations' names with the vault, so its own name goes before them.
        let method = match (body["method"].as_str(), body["op"].as_str()) {
            (Some(method), _) => method.to_owned(),
            (None, Some(op)) => format!("{} {op}", alfonso_core::wire::mcp_adapter::MODULE_ID),
            (None, None) => String::new(),
        };
        Shown::quiet(&mut s.data.connections)
            .waits_for_test
            .push((method.clone(), options.timeout));
        match call(&request) {
            Some(reply) => {
                let event = answer(reply);
                Shown::quiet(&mut s.data.connections).events.push(event);
                s.wake_for_poll();
            }
            None => {
                Shown::quiet(&mut s.data.connections)
                    .held_for_test
                    .push((method, Box::new(answer)));
            }
        }
        return true;
    }
    let (Some(consumer), Some(live)) = (consumer(s), s.live.as_ref()) else {
        return false;
    };
    let out = live.out.clone();
    let epoch = consumer.current_epoch();
    live.runtime.spawn(async move {
        if !after.is_zero() {
            let pause = tokio::time::sleep(after);
            match stopped {
                Some(stopped) => tokio::select! {
                    _ = stopped => return,
                    () = pause => {}
                },
                None => pause.await,
            }
        }
        let (target, identity, body) = request;
        let reply = if once {
            // A request sent on an open route cannot be resent by the client
            // after the daemon says it was never forwarded.
            let send_once = async {
                if consumer.current_epoch() != epoch {
                    return Err(alfonso_core::wire::withheld("the connection changed"));
                }
                let route = consumer
                    .open_route(target, identity, options.clone())
                    .await?;
                if consumer.current_epoch() != epoch {
                    return Err(alfonso_core::wire::withheld("the connection changed"));
                }
                consumer.request(&route, body, options).await
            };
            send_once.await
        } else {
            call(&consumer, target, identity, body, options).await
        };
        let event = answer(reply);
        out.change(move |data| Shown::quiet(&mut data.connections).events.push(event));
    });
    true
}

/// Reads the overview after `after`; its `Follow` has marked the read out.
/// The read is stamped now, before any pause, so its answer is never taken
/// for fresher than it is.
fn read(s: &mut App, after: Duration) {
    let sent = connection_tools::overview_sent(s);
    let paused = !after.is_zero();
    let (stop, stopped) = oneshot::channel();
    let held = Shown::quiet(&mut s.data.connections);
    held.reading = Some(sent);
    held.paused = paused.then_some(stop);
    if !send_until(
        s,
        wire::overview(),
        after,
        call_options(),
        paused.then_some(stopped),
        false,
        move |reply| Event::Overview(sent, overview_reply(reply)),
    ) {
        // No read went: the next poll that can read starts over.
        let held = Shown::quiet(&mut s.data.connections);
        held.reading = None;
        held.paused = None;
        held.follow.answered(None);
        held.visible = false;
    }
}

/// Whether a frame of the watch naming `digest` starts a read: as `Follow`
/// says, now or once the read out answers. A read waiting out its pause
/// after a failure, or about to, goes now instead: only a working Service
/// Connections sends a frame, and waiting out a pause of up to ten minutes
/// would leave the pages showing the connections as they were before it.
fn frame_reads(held: &mut Held, digest: &str, pause: &mut Duration) -> bool {
    if held.paused.take().is_some() {
        // The paused read is given up, so an answer it may still bring is
        // dropped; the read sent now stands in as the one `Follow` counts
        // as out.
        held.reading = None;
        *pause = Duration::ZERO;
        return true;
    }
    if !pause.is_zero() {
        // A read failed among these arrivals, and its retry starts after
        // them: it starts with no pause.
        *pause = Duration::ZERO;
        return true;
    }
    held.follow.frame(digest)
}

/// Reads the overview again now, or once the read that is out answers. For
/// when Service Connections refused a grant because a local server's
/// program changed: the next press must name the digest it has now.
pub(crate) fn read_overview_again(s: &mut App) {
    if can_read(s) && Shown::quiet(&mut s.data.connections).follow.read() {
        read(s, Duration::ZERO);
    }
}

/// Sends the monthly limit `limit` of the search provider `provider` as the
/// write numbered `id`. The caller has let the person's press through the
/// input gate and marked the form as sending. False when it can't go.
pub(crate) fn send_limit(s: &mut App, id: u64, provider: &str, limit: Option<u64>) -> bool {
    send(
        s,
        wire::set_monthly_limit(provider, limit),
        Duration::ZERO,
        move |reply| Event::Limit(id, wire::limit_reply(reply)),
    )
}

/// Sends the choice the person's press authorized, once.
pub(crate) fn set_access_preference(s: &mut App, sign_in: SignIn, on: bool) {
    let request = ask_for_access::set(&sign_in.connection_id, on);
    Shown::apply(&mut s.data.connections, |held| {
        held.access_preferences.sending(sign_in.clone());
        true
    });
    let pending = sign_in.clone();
    if !send_until(
        s,
        request,
        Duration::ZERO,
        call_options(),
        None,
        true,
        move |reply| {
            let answer = ask_for_access::set_reply(&pending.connection_id, reply);
            Event::AccessPreference(pending, answer)
        },
    ) {
        Shown::apply(&mut s.data.connections, |held| {
            held.access_preferences
                .settled(&sign_in, Err(SetError::Unreached), None)
        });
    }
}

/// A frame of the watch, as a test's stand-in for Service Connections
/// sends it. The watch the window started takes it as a subscription would.
#[cfg(test)]
pub(crate) fn frame_for_test(s: &mut App, digest: &str) {
    delayed_frame_for_test(s, digest)(s);
}

/// Deliver a frame queued by the subscription before the window left the page.
#[cfg(test)]
pub(crate) fn delayed_frame_for_test(s: &mut App, digest: &str) -> impl FnOnce(&mut App) + use<> {
    let held = Shown::quiet(&mut s.data.connections);
    let event = match held.watch_for_test.as_mut() {
        Some(watch) => watch.frame(digest),
        None => Some(Event::Frame(held.watches, digest.to_owned())),
    };
    move |s| {
        Shown::quiet(&mut s.data.connections).events.extend(event);
        s.wake_for_poll();
    }
}

/// The test's watch ended as `ended` says, as a subscription's end would
/// be taken, and opened again at once: a test has no clock to wait on.
#[cfg(test)]
pub(crate) fn watch_ends_for_test(s: &mut App, ended: Result<(), String>) {
    let held = Shown::quiet(&mut s.data.connections);
    let Some(watch) = held.watch_for_test.as_mut() else {
        panic!("no watch is running");
    };
    let (event, _wait) = watch.lifecycle.ended(&ended);
    let asks = watch.lifecycle.asks(&watch.digest).to_owned();
    watch.asked.push(asks);
    held.events.extend(event);
    s.wake_for_poll();
}

/// Every request the test's stand-in was handed, oldest first, by method,
/// with how long its call would wait for an answer.
#[cfg(test)]
pub(crate) fn waits_for_test(s: &App) -> Vec<(String, Duration)> {
    Shown::peek(&s.data.connections).waits_for_test.clone()
}

/// The digest each subscription of the test's watch named, oldest first;
/// empty while no watch runs.
#[cfg(test)]
pub(crate) fn watch_asked_for_test(s: &App) -> Vec<String> {
    Shown::peek(&s.data.connections)
        .watch_for_test
        .as_ref()
        .map(|watch| watch.asked.clone())
        .unwrap_or_default()
}

/// Answers the oldest request of `method` the test's stand-in left
/// unanswered with `reply`. False when none is waiting.
#[cfg(test)]
pub(crate) fn answer_held_for_test(
    s: &mut App,
    method: &str,
    reply: Result<Vec<u8>, CallError>,
) -> bool {
    answer_nth_held_for_test(s, method, 0, reply)
}

/// Answers one pending call without answering older calls of the same method.
#[cfg(test)]
pub(crate) fn answer_nth_held_for_test(
    s: &mut App,
    method: &str,
    index: usize,
    reply: Result<Vec<u8>, CallError>,
) -> bool {
    let held = Shown::quiet(&mut s.data.connections);
    let Some((at, _)) = held
        .held_for_test
        .iter()
        .enumerate()
        .filter(|(_, (asked, _))| asked == method)
        .nth(index)
    else {
        return false;
    };
    let (_, answer) = held.held_for_test.remove(at);
    held.events.push(answer(reply));
    s.wake_for_poll();
    true
}

/// The answer to the monthly limit's write numbered `id`, which a test's
/// stand-in left unanswered.
#[cfg(test)]
pub(crate) fn answer_limit_for_test(s: &mut App, id: u64, reply: Result<Vec<u8>, CallError>) {
    Shown::quiet(&mut s.data.connections)
        .events
        .push(Event::Limit(id, wire::limit_reply(reply)));
    s.wake_for_poll();
}

/// Where a watch stands between its subscriptions, followed alike by the
/// running watch and by a test's stand-in for it: the digest each
/// subscription names, what a frame and an end deliver, and how long to
/// wait before opening again.
struct Lifecycle {
    /// The watch's number, which everything it delivers carries.
    number: u64,
    /// It ended, or started after an earlier one was stopped, and no frame
    /// has come since: each subscription names no digest, and the first
    /// frame says it works again.
    recovering: bool,
    /// Ends in a row that weren't clean, which set the pause before the
    /// next subscription.
    failures: u32,
}

impl Lifecycle {
    fn new(number: u64, recovering: bool) -> Self {
        Self {
            number,
            recovering,
            failures: 0,
        }
    }

    /// The digest the next subscription names: `held`, or none while
    /// recovering. No digest never matches, so Service Connections answers
    /// at once with a frame naming the current one, changed or not.
    fn asks<'a>(&self, held: &'a str) -> &'a str {
        if self.recovering { "" } else { held }
    }

    /// What a frame naming `named` delivers. While recovering, only a frame
    /// that names a digest says the watch works again, and it is delivered
    /// as that one event, so the reopening and the frame share one read.
    fn frame(&mut self, named: String) -> Option<Event> {
        if self.recovering {
            if named.is_empty() {
                return None;
            }
            self.recovering = false;
            self.failures = 0;
            return Some(Event::Reopened(self.number, named));
        }
        self.failures = 0;
        Some(Event::Frame(self.number, named))
    }

    /// What the end of a subscription, as `ended` says, delivers: that the
    /// watch ended, once, when it worked until then, so a watch refused
    /// again and again delivers nothing more; and how long to wait before
    /// opening it again.
    fn ended(&mut self, ended: &Result<(), String>) -> (Option<Event>, Duration) {
        let wait = match ended {
            Ok(()) => REOPEN_AFTER,
            Err(reason) => {
                self.failures = self.failures.saturating_add(1);
                alfonso_core::log_line!("connections.watch ended: {reason}");
                retry_wait(self.failures)
            }
        };
        let worked = !std::mem::replace(&mut self.recovering, true);
        (worked.then_some(Event::Ended(self.number)), wait)
    }
}

/// The watch a test drives (`frame_for_test`, `watch_ends_for_test`) in
/// place of a subscription.
#[cfg(test)]
struct TestWatch {
    lifecycle: Lifecycle,
    /// The digest held when it started, or the last one a frame named.
    digest: String,
    /// The digest each subscription named, oldest first.
    asked: Vec<String>,
}

#[cfg(test)]
impl TestWatch {
    fn frame(&mut self, named: &str) -> Option<Event> {
        let event = self.lifecycle.frame(named.to_owned());
        if event.is_some() {
            named.clone_into(&mut self.digest);
        }
        event
    }
}

/// Starts the watch, from the digest of the overview held, or naming none
/// when an earlier watch ended or was stopped and hasn't worked since.
fn watch(s: &mut App) {
    let Some(digest) = Shown::peek(&s.data.connections)
        .follow
        .held()
        .map(str::to_owned)
    else {
        return;
    };
    #[cfg(test)]
    if Shown::peek(&s.data.connections).calls.is_some() {
        let held = Shown::quiet(&mut s.data.connections);
        held.watches += 1;
        let lifecycle = Lifecycle::new(held.watches, held.recover);
        let asked = vec![lifecycle.asks(&digest).to_owned()];
        held.watch = Some(oneshot::channel().0);
        held.watch_for_test = Some(TestWatch {
            lifecycle,
            digest,
            asked,
        });
        return;
    }
    let (Some(consumer), Some(live)) = (consumer(s), s.live.as_ref()) else {
        return;
    };
    let held = Shown::peek(&s.data.connections);
    let lifecycle = Lifecycle::new(held.watches + 1, held.recover);
    let (stop, stopped) = oneshot::channel();
    let out = live.out.clone();
    live.runtime
        .spawn(follow(consumer, digest, lifecycle, stopped, move |event| {
            out.change(move |data| Shown::quiet(&mut data.connections).events.push(event));
        }));
    let held = Shown::quiet(&mut s.data.connections);
    held.watches += 1;
    held.watch = Some(stop);
}

/// Follows `connections.watch` from `digest` until `stopped`, handing what
/// `lifecycle` makes of each frame and end to `deliver`. A clean end opens
/// it again after a moment; a refusal or a lost route after a growing
/// pause. Subscribing succeeds before Service Connections has looked at the
/// request, so its refusal comes only as how the stream ended.
async fn follow(
    consumer: Arc<SubcConsumer>,
    mut digest: String,
    mut lifecycle: Lifecycle,
    mut stopped: oneshot::Receiver<()>,
    deliver: impl Fn(Event) + Send,
) {
    loop {
        let (target, identity, body) = wire::watch(lifecycle.asks(&digest));
        let options = SubscribeOptions {
            event_buffer: 8,
            ..Default::default()
        };
        let ended: Result<(), String> = match consumer
            .subscribe(target, identity, body, options)
            .await
        {
            Err(error) => Err(alfonso_core::wire::out_of_reach(wire::MODULE_ID, &error)),
            Ok(mut stream) => loop {
                tokio::select! {
                    _ = &mut stopped => return,
                    frame = stream.events().recv() => match frame {
                        Some(bytes) => match wire::frame_digest(&bytes) {
                            Ok(named) => {
                                if let Some(event) = lifecycle.frame(named.clone()) {
                                    digest = named;
                                    deliver(event);
                                }
                            }
                            Err(reason) => break Err(reason),
                        },
                        None => {
                            break alfonso_core::wire::ended(&mut stream)
                                .await
                                .map_err(|error| match error {
                                    CallError::Module(refusal) => format!(
                                        "refused: code={:?} message={:?}",
                                        refusal.code, refusal.message
                                    ),
                                     other => alfonso_core::wire::out_of_reach(wire::MODULE_ID, &other),
                                });
                        }
                    }
                }
            },
        };
        let (event, wait) = lifecycle.ended(&ended);
        if let Some(event) = event {
            deliver(event);
        }
        tokio::select! {
            _ = &mut stopped => return,
            () = tokio::time::sleep(wait) => {}
        }
    }
}

/// Applies what arrived, starts the reads and the watch the windows want,
/// and ends the watch once no window shows either page. True when a page
/// draws something new.
pub(crate) fn poll(s: &mut App) -> bool {
    // Before anything is read on a new link, the holds and dialogs of added
    // servers hear that the link changed.
    let relinked = add_server::follow_link(s);
    let changed = arrivals(s) | relinked | add_server::stdio::poll(s);
    // Sign-ins & keys, back in sight, draws what was kept from it.
    if Shown::peek(&s.data.connections).unshown && sign_ins_shown(s) {
        Shown::apply(&mut s.data.connections, |held| {
            std::mem::take(&mut held.unshown)
        });
    }
    // Decided on the overview just applied and before any tool list is
    // read, so no list goes to a target the overview no longer names.
    let tools = connection_tools::show(s);
    if !can_read(s) {
        return changed | tools;
    }
    let wanted = wanted(s);
    let held = Shown::quiet(&mut s.data.connections);
    if held.visible != wanted {
        held.visible = wanted;
        // Coming into sight reads the overview at once; going out of sight
        // ends the watch.
        let arriving = wanted && held.follow.read();
        if !wanted && held.watch.take().is_some() {
            // Nothing tells what changes while no watch runs, so the next
            // one opens naming no digest, and tool lists wait for it.
            held.recover = true;
            #[cfg(test)]
            {
                held.watch_for_test = None;
            }
            connection_tools::watch_ended(s);
        }
        if arriving {
            read(s, Duration::ZERO);
        }
    }
    let held = Shown::peek(&s.data.connections);
    if held.visible && held.watch.is_none() && held.follow.held().is_some() {
        watch(s);
    }
    // A tool area waits for an overview that no read since the watch last
    // changed will bring.
    if connection_tools::wants_overview(s) && Shown::quiet(&mut s.data.connections).follow.read() {
        read(s, Duration::ZERO);
    }
    connection_tools::read_lists(s);
    changed | tools
}

fn arrivals(s: &mut App) -> bool {
    let events = std::mem::take(&mut Shown::quiet(&mut s.data.connections).events);
    // With no window on Sign-ins & keys, only the Catalog draws what the
    // overview says, and only its connections.
    let catalog_only = !sign_ins_shown(s);
    let mut changed = false;
    // A read starts after the answers are applied, at most one at a time,
    // and after `pause` when the last one failed.
    let mut start = false;
    let mut pause = Duration::ZERO;
    // Between leaving the page and starting a new watch the number still
    // belongs to the stopped watch. Its last frame cannot end recovery.
    let held = Shown::peek(&s.data.connections);
    let current = held.watch.as_ref().map(|_| held.watches);
    for event in events {
        match event {
            Event::Overview(sent, result) => {
                let held = Shown::quiet(&mut s.data.connections);
                if held.reading != Some(sent) {
                    // A read given up for a newer one, which is out now.
                    continue;
                }
                held.reading = None;
                held.paused = None;
                let digest = result
                    .as_ref()
                    .ok()
                    .map(|(overview, _)| overview.digest.clone());
                // What an added server's dialog follows, whoever's read it was.
                let answered = result.as_ref().ok().map(|(overview, _)| overview.clone());
                Shown::apply(&mut s.data.connections, |held| {
                    start |= held.follow.answered(digest.as_deref());
                    let differs = match result {
                        Ok((overview, targets)) => {
                            held.failures = 0;
                            let changed_preferences =
                                held.access_preferences.overview(sent, &overview);
                            // A malformed duplicate can revoke a target even
                            // when the decoded connection rows look unchanged.
                            let changed_targets = held.targets != targets;
                            held.targets = targets;
                            let differs = changed_targets
                                || held.failed
                                || held.overview.as_ref() != Some(&overview);
                            // A search count or a bot changed, which no
                            // window draws: kept without drawing the
                            // Catalog again. The Catalog draws the
                            // programs not added yet too.
                            let unshown = catalog_only
                                && !changed_targets
                                && !held.failed
                                && held.overview.as_ref().is_some_and(|old| {
                                    old.connections == overview.connections
                                        && old.not_added == overview.not_added
                                        && old.connections_complete == overview.connections_complete
                                });
                            held.failed = false;
                            held.damage = None;
                            held.overview = Some(overview);
                            if differs && unshown && !changed_preferences {
                                held.unshown = true;
                                false
                            } else {
                                differs || changed_preferences
                            }
                        }
                        // A failed read keeps the last good overview.
                        Err(reason) => {
                            let damage = match reason {
                                OverviewFailure::Damaged(damage) => {
                                    alfonso_core::log_line!("connections.overview: store damaged");
                                    Some(damage)
                                }
                                OverviewFailure::Other(reason) => {
                                    alfonso_core::log_line!("connections.overview: {reason}");
                                    None
                                }
                            };
                            held.failures = held.failures.saturating_add(1);
                            let differs = !held.failed || held.damage != damage;
                            held.failed = true;
                            held.damage = damage;
                            if held.visible && !start && held.follow.read() {
                                start = true;
                                pause = retry_wait(held.failures);
                            }
                            differs
                        }
                    };
                    changed |= differs;
                    differs
                });
                changed |= connection_tools::overview_answered(s, sent, answered.as_ref());
                changed |= add_server::overview_answered(s, sent, answered.as_ref());
            }
            Event::Frame(watch, digest) if Some(watch) == current => {
                changed |= connection_tools::frame(s, &digest);
                start |= frame_reads(Shown::quiet(&mut s.data.connections), &digest, &mut pause);
            }
            Event::Reopened(watch, digest) if Some(watch) == current => {
                Shown::quiet(&mut s.data.connections).recover = false;
                changed |= connection_tools::reopened(s, &digest);
                // One read answers for the reopening and the frame alike.
                start |= frame_reads(Shown::quiet(&mut s.data.connections), &digest, &mut pause);
            }
            Event::Ended(watch) if Some(watch) == current => {
                Shown::quiet(&mut s.data.connections).recover = true;
                changed |= connection_tools::watch_ended(s);
            }
            // Sent by a watch stopped since.
            Event::Frame(..) | Event::Reopened(..) | Event::Ended(_) => {}
            Event::Limit(id, answer) => {
                changed |= crate::panes::sign_ins::limit_answered(s, id, &answer);
                // What Service Connections has now, whatever the answer.
                start |= Shown::quiet(&mut s.data.connections).follow.read();
            }
            Event::AccessPreference(sign_in, answer) => {
                Shown::apply(&mut s.data.connections, |held| {
                    let settled = held
                        .access_preferences
                        .settled(&sign_in, answer, held.reading);
                    if settled {
                        start |= held.follow.read();
                    }
                    changed |= settled;
                    settled
                });
            }
            Event::Tools(target, sent, answer) => {
                let listing = answer.as_ref().ok().map(|list| list.listing);
                changed |= connection_tools::list_answered(s, &target, sent, answer);
                changed |= add_server::stdio::side::tools_answered(
                    s,
                    &target.connection_id,
                    sent,
                    listing,
                );
            }
            Event::Wrote(sent, result) => {
                changed |= connection_tools::settled(s, sent, result);
            }
            Event::Approved(sent, result) => {
                changed |= connection_tools::approved(s, sent, &result);
            }
            Event::Read(sent, result) => {
                add_server::read_answered(s, sent, &result);
                changed = true;
            }
            Event::Created(attempt, reply) => {
                add_server::created(s, attempt, reply);
                changed = true;
            }
            Event::Added(attempt, reply) => {
                add_server::added(s, attempt, reply);
                changed = true;
            }
            Event::Inventory(read, reply) => {
                add_server::inventory_answered(s, read, &reply);
                changed = true;
            }
            Event::Adopted(opening, attempt, reply) => {
                add_server::adopted(s, opening, attempt, reply);
                changed = true;
            }
            Event::Program(event) => changed |= add_server::stdio::arrived(s, event),
        }
    }
    if start {
        read(s, pause);
    }
    changed
}
