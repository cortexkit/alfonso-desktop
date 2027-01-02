//! The Catalog place's reads: the catalog's package list and its open MCP
//! directory, read over HTTPS from the catalog's host, the directory's
//! icons from the same host, Entorhinal's record of what this computer
//! has installed, and each project's memory pack (`projects`). The review
//! of an install or an update, its one write and each paired computer's
//! own installed list are read and sent from `reviews`; what uses an
//! installed package and its removal from `manage`. Desktop never retries
//! a Catalog write automatically.
//!
//! The hosted catalog is read when the place, a memory pack picker, an
//! Alfonso's configuration page (whose plugins take their words from it)
//! or Sign-ins & keys (whose rows take their names and pictures from it)
//! comes into a window's sight, and on a later visit once the copy the
//! catalog's web servers keep for a minute has expired (an earlier read
//! would get the same bytes). A live desktop also checks the public and installed
//! lists on their own schedules, even with no Catalog view in sight. A failed
//! read keeps the last good list. The local installed list and package uses can
//! also refresh when the daemon reports a change.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use alfonso_core::panes::catalog::update::auto_updates::AutoUpdates;
use alfonso_core::panes::catalog::used_by::UsedByReads;
use alfonso_core::panes::catalog::{
    remove::Removals,
    review::{Attempt, AttemptOrigin},
};
use alfonso_core::wire::cloud_catalog::{
    self as catalog, Body, Failure, Freshness, Get, Reply, browse, directory::Directory,
};
use alfonso_core::wire::projects::catalog_remove::{PlanAnswer, RemoveAnswer};
use alfonso_core::wire::projects::installed_watch;
use alfonso_core::wire::projects::kinds::{Answer, Installed};
use alfonso_core::wire::projects::review::{InstalledList, PendingError};
use rune::Image;

use super::module_catalog::ApprovalCatalog;
pub(crate) use super::module_catalog::{ApprovalPin, ApprovalPinState, PinContinuity};
use crate::{shown::Shown, state::App};

mod local;
#[cfg(test)]
pub(crate) use super::module_catalog::tests::{
    approval_progress, approval_ready_for_test, hold_approval_open, publish_approval_pin_for_test,
    suspend_approval_pin_for_test,
};
pub(crate) use local::scene as local_scene;
#[cfg(test)]
pub(super) use local::test_watch as installed_watch_for_test;

#[cfg(test)]
pub(super) fn pause_approval_watch_for_test(s: &mut App) {
    let held = Shown::quiet(&mut s.data.cloud_catalog);
    held.events.push(Event::Local(local::Event::Watch(
        held.local.watch_visit(),
        0,
        local::WatchEvent::Interrupted,
    )));
}

#[cfg(test)]
pub(super) fn end_approval_watch_for_test(s: &mut App) {
    let held = Shown::quiet(&mut s.data.cloud_catalog);
    held.events.push(Event::Local(local::Event::Watch(
        held.local.watch_visit(),
        0,
        local::WatchEvent::Refused(installed_watch::Refusal::Denied),
    )));
}
pub(crate) mod automatic;
pub(crate) mod manage;
mod projects;
pub(crate) mod reviews;
mod update_check;
mod update_page;
pub(crate) use projects::{Contexts, answer as context_answer};
pub(super) use update_page::refresh_updates;

pub(crate) fn update_check_waiting(s: &App) -> bool {
    s.data.cloud_catalog.update_page.check_waiting
}

/// Whether a read is out, or how the last one ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Reading {
    #[default]
    Idle,
    Out,
    Failed,
}

/// How much the last attempt established, not whether the list qualifies for approval.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum CheckState {
    #[default]
    Unread,
    Reading,
    Failed,
    Incomplete,
    Checked,
}

#[derive(Default)]
pub(crate) struct Check {
    pub(crate) state: CheckState,
    pub(crate) deadline: Option<Instant>,
    completed: u64,
    /// Arrival time of a complete reply, not the time someone opens Updates.
    checked_at: Option<i64>,
    requested_at: Option<u64>,
}

impl Check {
    fn set_state(&mut self, state: CheckState) -> bool {
        std::mem::replace(&mut self.state, state) != state
    }

    fn answered(&mut self, now: Instant, state: CheckState, usable: bool) -> bool {
        self.deadline = Some(browse::next_check(now));
        self.completed += u64::from(usable);
        self.set_state(state)
    }

    fn request(&mut self) {
        self.requested_at.get_or_insert(self.completed);
    }

    fn pending(&mut self) -> bool {
        if self.requested_at.is_some_and(|at| at != self.completed) {
            self.requested_at = None;
        }
        self.requested_at.is_some()
    }
}

#[derive(Clone, Debug)]
pub(crate) struct WakeToken(Arc<AtomicBool>);

impl WakeToken {
    fn fire(&self, wake: impl FnOnce()) -> bool {
        if self.0.swap(false, Ordering::AcqRel) {
            wake();
            true
        } else {
            false
        }
    }
}

pub(crate) struct CheckWake {
    pub(crate) deadline: Instant,
    token: WakeToken,
    _stop: Option<tokio::sync::oneshot::Sender<()>>,
}

impl Drop for CheckWake {
    fn drop(&mut self) {
        self.token.0.store(false, Ordering::Release);
    }
}

#[cfg(test)]
pub(crate) enum WakeEvent {
    Arm(Instant, WakeToken),
    Dispose(WakeToken),
    Fire(WakeToken),
}

/// The side, in device pixels, that an icon is decoded at: its largest place,
/// the head of a package's page, on a screen with three pixels to a point.
/// Packages bring theirs at 512 pixels and more, and a megabyte for each of
/// hundreds would stay for as long as the app runs.
const ICON_SIDE: u32 = 3 * crate::ui::scale::PACKAGE_LOGO as u32;

/// An icon of the directory, by the digest that names it.
#[derive(Clone)]
pub(crate) enum Icon {
    Out,
    Ready(Image),
    /// The read failed, or its bytes weren't the ones the digest names.
    Unusable,
}

pub(crate) enum Event {
    /// How the change of the automatic updates switch sent as this attempt
    /// was answered.
    Automatic(
        alfonso_core::panes::catalog::update::auto_updates::AttemptId,
        alfonso_core::wire::projects::automatic::Answer,
    ),
    List(browse::List, Result<Vec<browse::Package>, Failure>),
    Directory(Result<Directory, Failure>),
    Local(local::Event),
    Icon(String, Option<Vec<u8>>),
    /// A review's read answered, or its approval or status read ended.
    Review(reviews::Event),
    /// What the read of a project's context answered, by the visit it was
    /// sent in and the project's id.
    Context(
        u64,
        String,
        Option<alfonso_core::panes::catalog::in_use::ProjectPack>,
    ),
    /// What removing the package named first would do.
    Plan(String, PlanAnswer),
    /// How the removal sent under this key ended.
    Remove(String, RemoveAnswer),
}

/// What the place has read, shared by every window.
#[derive(Default)]
pub(crate) struct Held {
    opening_index_answer: Option<bool>,
    opening_installed_answer: Option<bool>,
    /// Last inputs shown on Updates. Directory icon arrivals, for example,
    /// must not compare all installed packages again.
    update_page: update_page::Projection,
    discovery: update_check::Driver,
    /// The automatic updates switch as this computer's service last reported
    /// it, whether it may be shown, and the one change of it in flight. Only
    /// ticketed discovery reads of the installed inventory feed it; it lasts
    /// for the app process and is never saved.
    auto_updates: AutoUpdates,
    /// What the answer to the last change of the switch said, with the round
    /// of update discovery it was answered in; the words stop showing when
    /// that round ends.
    switch_note: Option<automatic::Feedback>,
    /// What stands in the switch's place after the last change's answer,
    /// until the read sent after that answer comes back.
    switch_answered: Option<automatic::Waiting>,
    /// The last list that answered; `None` before one has.
    pub packages: Option<Vec<browse::Package>>,
    /// Each page's ETag, sent back on the next read.
    pages: browse::List,
    pub list: Reading,
    list_out: bool,
    list_fresh: Freshness,
    pub(crate) public_check: Check,
    pub(crate) installed_check: Check,
    pub(crate) last_public_success: Option<Instant>,
    pub(crate) check_wake: Option<CheckWake>,
    /// The directory as last read, and whether a read has answered yet.
    pub directory: Directory,
    pub directory_read: bool,
    pub directory_state: Reading,
    directory_fresh: Freshness,
    /// What Entorhinal says is installed; `None` before it answers.
    pub installed: Option<Answer<Vec<Installed>>>,
    /// The same list's rows with whether each is ready on this computer,
    /// for a saved choice's result; `Err` when the answer couldn't be read
    /// that way.
    pub(crate) readiness_here: Option<Result<InstalledList, ()>>,
    local: local::Reads,
    /// The reviews of installs and updates this session, their approvals,
    /// and each paired computer's installed list.
    pub(crate) reviews: reviews::Reviews,
    pub(super) approval_catalog: ApprovalCatalog,
    /// Whether this computer's Agents and Projects can ask one question for
    /// several plugins of a review, as the module list of the daemon
    /// connection in use says. While that list is only read again the last
    /// answer stands: a review prepared under it must be read back under it.
    pub(super) shared_lists: bool,
    /// The same for whether a list of it can carry the permissions that its
    /// ticks give, for the person to sign.
    pub(super) signed_picks: bool,
    #[cfg(test)]
    pub(super) approval_routes: Option<super::module_catalog::tests::Routes>,
    /// Each project's memory pack and kind, read this visit.
    pub contexts: Contexts,
    /// What uses each installed package picked, read from Entorhinal.
    pub used_by: UsedByReads,
    /// The removals the person asked for, and the key each went out under.
    pub removals: Removals,
    /// Reads an answer calls for, started once the answers are applied:
    /// the plan again after a change, and what uses a package after it
    /// changed.
    follow_ups: Vec<manage::FollowUp>,
    pub icons: HashMap<String, Icon>,
    /// The logos a picture of the app holds, by the digest that names each,
    /// until its window has started and can decode them.
    pub sample_logos: Vec<(String, std::sync::Arc<[u8]>)>,
    /// Whether some window shows the place or a pack picker, as last polled.
    visible: bool,
    /// Whether some window shows a page that only takes names and pictures
    /// from the list, as last polled.
    names: bool,
    /// Whether the directory was read on this visit.
    directory_visited: bool,
    /// A press of Try again, for the next poll.
    pub(crate) again: bool,
    events: Vec<Event>,
    /// Stands in for the catalog's host in a test, answering each request.
    #[cfg(test)]
    pub(crate) fetch: Option<Fetch>,
    /// Stands in for Entorhinal in a test.
    #[cfg(test)]
    pub(crate) calls: Option<crate::source::projects::Calls>,
    #[cfg(test)]
    held_reply: Option<(alfonso_core::wire::Op, Option<Event>)>,
    /// Stands in for the paired computers' connections in a test.
    #[cfg(test)]
    pub(crate) paired_calls: Option<reviews::PairedCalls>,
    /// Stands in for the paired computers' connections in a test, for the
    /// reviews of approvals there.
    #[cfg(test)]
    pub(crate) paired_review_calls: Option<reviews::PairedReviewCalls>,
    #[cfg(test)]
    pub(crate) check_eligible: bool,
    #[cfg(test)]
    pub(crate) check_wakes: Option<Vec<WakeEvent>>,
}

/// A prepared review and each chunk of package source code describe one
/// version of the installed list. Discard these replies if the list changes
/// or its stream of updates breaks, even if the same review is still open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ApprovalReadStamp {
    origin: AttemptOrigin,
    inventory: u64,
}

impl Held {
    /// Why this computer's last attempt to build its packages failed, from
    /// the same installed answer as `installed`; none after a good build or
    /// before an answer could be read.
    pub(crate) fn pending_error_here(&self) -> Option<&PendingError> {
        match &self.readiness_here {
            Some(Ok(list)) => list.pending_error.as_ref(),
            _ => None,
        }
    }

    pub(crate) fn approval_pin(&self) -> ApprovalPinState {
        match self.approval_catalog.state() {
            ApprovalPinState::Ready(pin)
                if self
                    .approval_origin()
                    .is_none_or(|origin| origin.epoch != pin.epoch) =>
            {
                ApprovalPinState::Waiting
            }
            state => state,
        }
    }

    pub(crate) fn approval_pin_continuity(&self, pin: &ApprovalPin) -> PinContinuity {
        if self
            .approval_origin()
            .is_none_or(|origin| origin.epoch != pin.epoch)
        {
            PinContinuity::Replaced
        } else {
            self.approval_catalog.continuity(pin)
        }
    }

    pub(crate) fn approval_origin(&self) -> Option<AttemptOrigin> {
        self.local.approval_origin()
    }

    pub(crate) fn approval_watch_refusal(&self) -> Option<installed_watch::Refusal> {
        self.local.approval_watch_refusal()
    }

    pub(crate) fn approval_read_stamp(&self) -> Option<ApprovalReadStamp> {
        if !self.local.current() || self.approval_watch_refusal().is_some() {
            return None;
        }
        let origin = self.approval_origin()?;
        origin.service.as_ref()?;
        Some(ApprovalReadStamp {
            origin,
            inventory: self.local.revision,
        })
    }
}

#[cfg(test)]
pub(crate) type Fetch = std::sync::Arc<dyn Fn(Get) -> Result<Reply, Failure> + Send + Sync>;

/// What the poll wants read, from what the windows show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Wanted {
    /// A window shows the place, a pack picker, or an Alfonso's
    /// configuration page, whose plugins take their words from the list.
    pub visible: bool,
    /// A window shows Sign-ins & keys, which takes the plugins' titles and
    /// pictures from the public list, or a card or an answer about a package,
    /// which takes its picture. They need nothing else of this place.
    pub names: bool,
    /// Catalog or a package review needs a current installed list. A review
    /// from Settings can need this without the public list being visible.
    pub catalog: bool,
    /// A window shows the open directory.
    pub directory: bool,
    /// A window shows what a saved choice is like on each computer.
    pub results: bool,
}

/// The one client for the catalog's host: no cookies, no credential, no
/// redirects, a deadline to connect and one for the whole read.
fn client() -> Result<&'static reqwest::Client, Failure> {
    static CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            crate::tls::internet_http()
                .map_err(|error| error.to_string())?
                .redirect(reqwest::redirect::Policy::none())
                .https_only(true)
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(30))
                .build()
                .map_err(|error| error.to_string())
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// How long a request that got no answer waits before it is sent again.
const SECOND_TRY: Duration = Duration::from_millis(500);

/// What `send` answers, asked a second time after a moment when the first
/// try fails: one lost connection must not leave the page saying that the
/// catalog can't be reached until the person presses a button. Only for
/// reads, which may go out twice.
async fn answered<T, E, F>(send: impl Fn() -> F) -> Result<T, E>
where
    F: std::future::Future<Output = Result<T, E>>,
{
    match send().await {
        Ok(answer) => Ok(answer),
        Err(_) => {
            tokio::time::sleep(SECOND_TRY).await;
            send().await
        }
    }
}

/// Runs one request to the catalog's host.
async fn fetch(get: Get) -> Result<Reply, Failure> {
    crate::tls::no_internet_in_tests().await;
    let client = client()?;
    let mut response = answered(|| {
        let mut request = client.get(get.url());
        if let Some(etag) = get.if_none_match() {
            request = request.header(reqwest::header::IF_NONE_MATCH, etag);
        }
        request.send()
    })
    .await
    .map_err(|error| error.to_string())?;
    let status = response.status().as_u16();
    if catalog::redirected(status) {
        return Err(format!("{} answered a redirect ({status})", get.path()));
    }
    let etag = response
        .headers()
        .get(reqwest::header::ETAG)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let mut body = Body::new(&get, response.content_length())?;
    while let Some(piece) = response.chunk().await.map_err(|error| error.to_string())? {
        body.push(&piece)?;
    }
    Ok(Reply {
        status,
        etag,
        body: body.bytes(),
    })
}

/// Starts a read on the app's runtime, or answers it at once in a test.
fn spawn<F>(s: &mut App, read: F)
where
    F: std::future::Future<Output = Event> + Send + 'static,
{
    let Some(live) = s.live.as_ref() else {
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let event = read.await;
        out.change(move |data| Shown::quiet(&mut data.cloud_catalog).events.push(event));
    });
}

/// Whether reads can start: the app runs with its connection's runtime, or
/// a test stands in for the host.
fn can_read(s: &App) -> bool {
    #[cfg(test)]
    if Shown::peek(&s.data.cloud_catalog).fetch.is_some() {
        return true;
    }
    s.live.is_some()
}

#[cfg(test)]
fn now_for_test<T>(future: impl std::future::Future<Output = T>) -> T {
    use std::task::{Context, Poll, Waker};
    let mut future = std::pin::pin!(future);
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("a test's replies are ready at once"),
    }
}

fn read_list(s: &mut App, show: bool) {
    Shown::apply(&mut s.data.cloud_catalog, |held| {
        held.list_out = true;
        if show && held.list != Reading::Failed {
            held.list = Reading::Out;
        }
        held.public_check.set_state(CheckState::Reading) || show
    });
    let held = Shown::quiet(&mut s.data.cloud_catalog);
    let mut pages = held.pages.clone();
    #[cfg(test)]
    if let Some(fetch) = held.fetch.clone() {
        let result = now_for_test(pages.read(|get| std::future::ready(fetch(get))));
        held.events.push(Event::List(pages, result));
        s.wake_for_poll();
        return;
    }
    spawn(s, async move {
        let result = pages.read(fetch).await;
        Event::List(pages, result)
    });
}

pub(super) fn updates_allowed(s: &App) -> bool {
    let held = Shown::peek(&s.data.cloud_catalog);
    let live = s.live.is_some();
    #[cfg(test)]
    let live = live || held.check_eligible;
    live && s.run().desktop(|| ()).is_some()
        && !s.run().draws_pictures()
        && !s.sample()
        && !held.local.has_scene()
        && !s.windows.iter().any(|window| window.gate.looks_only())
}

/// Records a service refresh for Updates, or the requested legacy list reads
/// when Updates has no source. The caller wakes an idle app.
pub(crate) fn request(s: &mut App, public: bool, installed: bool) {
    if Shown::peek(&s.data.updates).is_some() {
        local::request_discovery(s);
        return;
    }
    if updates_allowed(s) {
        let held = Shown::quiet(&mut s.data.cloud_catalog);
        if public {
            held.public_check.request();
        }
        if installed {
            held.installed_check.request();
        }
    }
}

fn arm_check(s: &mut App, now: Instant, deadline: Option<Instant>) {
    let held = Shown::quiet(&mut s.data.cloud_catalog);
    if held.check_wake.as_ref().map(|wake| wake.deadline) == deadline {
        return;
    }
    if let Some(wake) = held.check_wake.take() {
        #[cfg(test)]
        if let Some(events) = &mut held.check_wakes {
            events.push(WakeEvent::Dispose(wake.token.clone()));
        }
        drop(wake);
    }
    let Some(deadline) = deadline else { return };
    let token = WakeToken(Arc::new(AtomicBool::new(true)));
    #[cfg(test)]
    if let Some(events) = &mut held.check_wakes {
        events.push(WakeEvent::Arm(deadline, token.clone()));
        held.check_wake = Some(CheckWake {
            deadline,
            token,
            _stop: None,
        });
        return;
    }
    let Some(live) = s.live.as_ref() else { return };
    let (stop, stopped) = tokio::sync::oneshot::channel();
    let waker = live.out.waker.clone();
    let sleeping = token.clone();
    let delay = deadline.duration_since(now);
    live.runtime.spawn(async move {
        tokio::select! {
            biased;
            _ = stopped => {}
            () = tokio::time::sleep(delay) => { sleeping.fire(|| waker()); }
        }
    });
    held.check_wake = Some(CheckWake {
        deadline,
        token,
        _stop: Some(stop),
    });
}

#[cfg(test)]
pub(crate) fn fire_check_wake(s: &mut App, token: &WakeToken) -> bool {
    let fired = token.fire(|| s.wake_for_poll());
    if fired && let Some(events) = &mut Shown::quiet(&mut s.data.cloud_catalog).check_wakes {
        events.push(WakeEvent::Fire(token.clone()));
    }
    fired
}

fn read_directory(s: &mut App) {
    let held = Shown::quiet(&mut s.data.cloud_catalog);
    held.directory_state = Reading::Out;
    held.directory_visited = true;
    let mut directory = held.directory.clone();
    #[cfg(test)]
    if let Some(fetch) = held.fetch.clone() {
        let result = now_for_test(directory.read(|get| std::future::ready(fetch(get))));
        held.events
            .push(Event::Directory(result.map(|()| directory)));
        s.wake_for_poll();
        return;
    }
    spawn(s, async move {
        Event::Directory(directory.read(fetch).await.map(|()| directory))
    });
}

fn read_icon(s: &mut App, sha256: String) {
    let Some(get) = catalog::icon(&sha256) else {
        return;
    };
    let held = Shown::quiet(&mut s.data.cloud_catalog);
    held.icons.insert(sha256.clone(), Icon::Out);
    #[cfg(test)]
    if let Some(fetch) = held.fetch.clone() {
        let body = fetch(get).ok().filter(|reply| reply.status == 200);
        held.events
            .push(Event::Icon(sha256, body.map(|reply| reply.body)));
        s.wake_for_poll();
        return;
    }
    spawn(s, async move {
        let body = fetch(get).await.ok().filter(|reply| reply.status == 200);
        Event::Icon(sha256, body.map(|reply| reply.body))
    });
}

/// Whether a write can go out: the app has its link to the daemon, or a
/// test stands in for Entorhinal.
pub(crate) fn can_write(s: &App) -> bool {
    #[cfg(test)]
    if Shown::peek(&s.data.cloud_catalog).calls.is_some() {
        return true;
    }
    s.live
        .as_ref()
        .is_some_and(|live| live.consumer.get().is_some())
}

#[cfg(test)]
pub(crate) fn hold_test_reply(s: &mut App, op: alfonso_core::wire::Op) {
    let held = Shown::quiet(&mut s.data.cloud_catalog);
    assert!(held.calls.is_some() || held.paired_review_calls.is_some());
    assert!(held.held_reply.replace((op, None)).is_none());
}

#[cfg(test)]
pub(crate) fn release_test_reply(s: &mut App) {
    let held = Shown::quiet(&mut s.data.cloud_catalog);
    let (_, reply) = held.held_reply.take().expect("a held reply");
    held.events.push(reply.expect("the stand-in was called"));
    s.wake_for_poll();
}

#[cfg(test)]
fn post_test_reply(s: &mut App, op: alfonso_core::wire::Op, event: Event) {
    let held = Shown::quiet(&mut s.data.cloud_catalog);
    if let Some((method, reply)) = &mut held.held_reply
        && *method == op
    {
        assert!(reply.replace(event).is_none());
    } else {
        held.events.push(event);
        s.wake_for_poll();
    }
}

/// Hands `request` to this computer's connection, or to a test's stand-in,
/// and its answer back as an event. False when there is no connection to
/// hand it to, so nothing was sent and no answer will come.
fn write<F>(s: &mut App, request: alfonso_core::wire::projects::Request, answer: F) -> bool
where
    F: FnOnce(Result<Vec<u8>, subc_client_rs::CallError>) -> Event + Send + 'static,
{
    #[cfg(test)]
    if let Some(call) = Shown::peek(&s.data.cloud_catalog).calls.clone() {
        let op = request.op();
        let event = answer(call(request));
        post_test_reply(s, op, event);
        return true;
    }
    let Some(consumer) = s
        .live
        .as_ref()
        .and_then(|live| live.consumer.get().cloned())
    else {
        return false;
    };
    spawn(s, async move { answer(request.call(&consumer).await) });
    true
}

/// For a picture: the package logo `png` as the Catalog's host answers it,
/// by the digest that names it. The next poll takes it, since a scene is
/// laid out before the window can make pictures.
pub(crate) fn scene_icon(s: &mut App, png: Vec<u8>) -> String {
    let digest = alfonso_core::wire::upload::sha256(&png);
    let held = Shown::quiet(&mut s.data.cloud_catalog);
    held.icons.insert(digest.clone(), Icon::Out);
    held.events.push(Event::Icon(digest.clone(), Some(png)));
    digest
}

/// Reads a picture's list of what's installed at once, as its stand-in
/// answers it: the first poll asks, the second takes the answer.
pub(crate) fn scene_settle(s: &mut App) {
    let wanted = Wanted {
        visible: true,
        catalog: true,
        ..Wanted::default()
    };
    poll(s, wanted, Vec::new(), &[]);
    poll(s, wanted, Vec::new(), &[]);
}

/// What a press on a review's Install is checked against now, besides the
/// installed list itself (`Held::installed`): this computer's connection,
/// while it is up; whether the list is current; and the list's revision.
pub(crate) fn review_facts(held: &Held) -> (Option<u64>, bool, u64) {
    (
        held.local.epoch(),
        held.local.current(),
        held.local.revision,
    )
}

/// A failed or interrupted read can leave a perfectly good list for browsing.
/// It cannot tell a persona editor what to pin or which base it previewed.
pub(crate) fn persona_inventory(s: &App) -> Option<u64> {
    let held = Shown::peek(&s.data.cloud_catalog);
    if s.live.is_some()
        && (held.approval_read_stamp().is_none() || local::watch_event_pending(held))
    {
        return None;
    }
    held.installed.as_ref()?.read()?;
    Some(held.local.revision)
}

/// Applies what arrived. True when a pane draws something new. Each value
/// a pane draws is written only when it differs from the one held.
fn arrivals(s: &mut App, now: Instant) -> bool {
    let events = std::mem::take(&mut Shown::quiet(&mut s.data.cloud_catalog).events);
    let mut changed = false;
    // Whether a review's read answered, for the poll of the window whose
    // dialog asked for it.
    let mut arrived = false;
    let mut approval_reads = Vec::new();
    let mut pinned = Vec::new();
    for event in events {
        if let Event::Review(reviews::Event::Pinned(answer)) = event {
            if answer.is_read() {
                pinned.push(*answer);
            } else {
                changed |= reviews::approval::write_arrived(s, *answer);
            }
            continue;
        }
        if let Event::Review(reviews::Event::Remote(computer, number, arrival)) = event {
            arrived |= reviews::remote::arrived(s, &computer, number, arrival);
            continue;
        }
        if matches!(event, Event::Review(reviews::Event::Arrived(_, Some(_)))) {
            // A notice later in the same drain can retire the inventory
            // that a prepare or source range was asked against.
            approval_reads.push(event);
            continue;
        }
        arrived |= matches!(event, Event::Review(reviews::Event::Arrived(..)));
        if let Event::Icon(sha256, body) = event {
            let image = body
                .filter(|body| catalog::icon_matches(&sha256, body))
                .and_then(|body| Shown::peek(&s.creatures).picture_at(body.into(), ICON_SIDE));
            s.data
                .cloud_catalog
                .icons
                .insert(sha256, image.map_or(Icon::Unusable, Icon::Ready));
            changed = true;
            continue;
        }
        let received = matches!(
            event,
            Event::List(..) | Event::Local(local::Event::Installed(..))
        )
        .then(|| s.app_clock_ms());
        use alfonso_core::wire::projects::review::{Code, Reply};
        let cannot_ask = match &event {
            Event::Automatic(_, alfonso_core::wire::projects::automatic::Answer::Unavailable) => {
                true
            }
            Event::Remove(
                _,
                alfonso_core::wire::projects::catalog_remove::RemoveAnswer::CannotAsk(_),
            ) => true,
            Event::Review(reviews::Event::Applied(_, reply)) => {
                matches!(reply.as_ref(), Reply::Refused(refusal) if refusal.code() == Code::OperatorPresenceUnavailable)
            }
            Event::Review(reviews::Event::Status(_, reply)) => {
                matches!(reply.as_ref(), Reply::Refused(refusal) if refusal.code() == Code::OperatorPresenceUnavailable)
            }
            _ => false,
        };
        let prompt = s.data.operator_prompt_after_refusal(cannot_ask).cloned();
        if cannot_ask {
            s.wake_for_poll();
        }
        let before_installed = s.data.cloud_catalog.installed_check.completed;
        let opening = s.data.first_reads.wants(super::first_reads::Place::Catalog);
        Shown::apply(&mut s.data.cloud_catalog, |held| {
            if opening && let Event::List(_, result) = &event {
                held.opening_index_answer = Some(result.is_ok());
                if held.list == Reading::Idle {
                    // This first look can join a read another page asked for.
                    // Its refusal belongs to the Catalog when it opens, too.
                    held.list = Reading::Out;
                }
            }
            let before = [held.public_check.completed, held.installed_check.completed];
            let differs = apply(held, event, now, prompt.as_ref());
            if let Some(at) = received {
                for (check, previous) in [&mut held.public_check, &mut held.installed_check]
                    .into_iter()
                    .zip(before)
                {
                    if check.completed != previous {
                        check.checked_at = (check.state == CheckState::Checked).then_some(at);
                    }
                }
            }
            changed |= differs;
            differs
        });
        let held = Shown::quiet(&mut s.data.cloud_catalog);
        if opening && before_installed != held.installed_check.completed {
            held.opening_installed_answer =
                Some(held.installed.as_ref().and_then(Answer::read).is_some());
        }
    }
    let held = Shown::quiet(&mut s.data.cloud_catalog);
    for event in approval_reads {
        if let Event::Review(reviews::Event::Arrived(arrival, Some(stamp))) = event
            && held.approval_read_stamp().as_ref() == Some(&stamp)
        {
            held.reviews.queue_approval_arrival(arrival, stamp);
            arrived = true;
        }
    }
    if arrived {
        s.wake_for_poll();
    }
    changed |= reviews::approval::arrivals(s, pinned);
    manage::follow_up(s);
    changed
}

/// Applies one answer to `held`; true when what a pane draws changed.
fn apply(
    held: &mut Held,
    event: Event,
    now: Instant,
    prompt: Option<&alfonso_core::wire::settings::lifecycle::OperatorPrompt>,
) -> bool {
    match event {
        Event::List(pages, Ok(packages)) => {
            held.list_out = false;
            let state = if pages.is_complete() {
                held.last_public_success = Some(now);
                CheckState::Checked
            } else {
                CheckState::Incomplete
            };
            let checked = held.public_check.answered(now, state, true);
            held.pages = pages;
            held.list_fresh.answered(now);
            let differs = held.list != Reading::Idle || held.packages.as_ref() != Some(&packages);
            held.list = Reading::Idle;
            held.packages = Some(packages);
            differs || checked
        }
        Event::List(_, Err(error)) => {
            alfonso_core::log_line!("catalog list: {error}");
            held.list_out = false;
            let shown = held.list == Reading::Out;
            if shown {
                held.list = Reading::Failed;
            }
            held.public_check.answered(now, CheckState::Failed, true) || shown
        }
        Event::Directory(Ok(directory)) => {
            held.directory_fresh.answered(now);
            let differs = held.directory_state != Reading::Idle
                || !held.directory_read
                || held.directory != directory;
            held.directory_state = Reading::Idle;
            held.directory_read = true;
            held.directory = directory;
            differs
        }
        Event::Directory(Err(error)) => {
            alfonso_core::log_line!("catalog directory: {error}");
            held.directory_state = Reading::Failed;
            true
        }
        Event::Local(event) => local::apply(held, event, now),
        Event::Automatic(attempt, answer) => automatic::answered(held, attempt, answer, prompt),
        Event::Icon(..) => false,
        Event::Review(reviews::Event::Applied(key, reply)) if is_local_approval(held, &key) => {
            local_outcome(held, &key, |attempts| attempts.apply_answered(&key, *reply))
        }
        Event::Review(reviews::Event::Status(key, reply)) if is_local_approval(held, &key) => {
            local_outcome(held, &key, |attempts| {
                attempts.status_answered(&key, *reply)
            })
        }
        Event::Review(event) => {
            // Apply the invalidation in arrival order, so a reply from before
            // the write cannot satisfy a refresh requested after the write.
            let recheck = matches!(
                event,
                reviews::Event::Applied(..) | reviews::Event::Status(..)
            );
            let changed = reviews::apply(held, event);
            (recheck && local::recheck(held)) || changed
        }
        Event::Context(visit, id, answer) => held.contexts.answered(visit, id, answer, now),
        Event::Plan(package, answer) => held.removals.planned(&package, answer),
        Event::Remove(key, answer) => {
            let answered = held.removals.answered(&key, answer);
            held.follow_ups.extend(manage::after_removal(&answered));
            (answered.finished.is_some() && local::recheck(held)) || answered.changed
        }
    }
}

fn local_outcome(
    held: &mut Held,
    key: &str,
    answer: impl FnOnce(&mut alfonso_core::panes::catalog::review::Attempts) -> bool,
) -> bool {
    let current = held.approval_origin();
    local_outcome_on(held, key, current.as_ref(), answer)
}

fn local_outcome_on(
    held: &mut Held,
    key: &str,
    current: Option<&AttemptOrigin>,
    answer: impl FnOnce(&mut alfonso_core::panes::catalog::review::Attempts) -> bool,
) -> bool {
    let attempts = &mut held.reviews.attempts;
    if !attempts
        .get(key)
        .is_some_and(|attempt| attempt.is_on(current))
        || !answer(attempts)
    {
        return false;
    }
    let saved = current.is_some_and(|current| {
        attempts.confirm_receipt(
            key,
            current,
            attempts
                .get(key)
                .and_then(|attempt| attempt.computer_name.clone()),
            held.local.revision,
        )
    });
    if saved
        || attempts
            .get(key)
            .is_some_and(Attempt::refusal_invalidates_inventory)
    {
        local::recheck_after_approval(held);
    }
    true
}

/// The review window learns that approval is no longer needed while
/// loading the review or its source. The installed list was already polled
/// this frame, so wake it even if the person makes no further input.
pub(crate) fn approval_read_invalidated_inventory(s: &mut App) {
    Shown::apply(&mut s.data.cloud_catalog, local::recheck_after_approval);
    s.wake_for_poll();
}

/// A local approval changes neither the saved fleet choice nor the installed
/// lists read from paired computers.
fn is_local_approval(held: &Held, key: &str) -> bool {
    held.reviews
        .attempts
        .get(key)
        .is_some_and(|attempt| !attempt.tuple.operation.is_fleet())
}

/// Starts the reads the windows want, and applies what arrived. `wanted`
/// is what every window shows; `icons` the directory icons rows in sight
/// asked for.
/// `picked` names the package each window's side shows.
pub(crate) fn poll(s: &mut App, wanted: Wanted, icons: Vec<String>, picked: &[String]) -> bool {
    poll_at(s, wanted, icons, picked, Instant::now())
}

pub(crate) fn poll_at(
    s: &mut App,
    wanted: Wanted,
    icons: Vec<String>,
    picked: &[String],
    now: Instant,
) -> bool {
    use super::first_reads::Place::Catalog;
    if s.data.first_reads.needs_call(Catalog) {
        let held = Shown::quiet(&mut s.data.cloud_catalog);
        held.opening_index_answer = None;
        held.opening_installed_answer = None;
        s.data.first_reads.asked(Catalog);
    }
    let opening = s.data.first_reads.wants(Catalog);
    let allowed = updates_allowed(s);
    let service = Shown::peek(&s.data.updates).is_some();
    let (automatic, reconnect, mut changed) = local::sync(s, wanted, allowed);
    local::consume_press(s, now);
    let can_read = can_read(s);
    let held = Shown::quiet(&mut s.data.cloud_catalog);
    let visible = wanted.visible && can_read;
    let arriving = visible && !held.visible;
    if held.visible != visible {
        held.visible = visible;
        held.directory_visited = false;
    }
    let again = visible && std::mem::take(&mut held.again);
    let visit_list = again || (arriving && held.list_fresh.due(now));
    let names = wanted.names && can_read;
    let names_arriving = names && !held.names;
    held.names = names;
    // The page that takes only names from the list shows nothing of the read
    // itself, so the Catalog isn't told to draw it as reading.
    let read_names = names_arriving && !visit_list && !held.list_out && held.list_fresh.due(now);
    let joins_list = visit_list && held.list_out;
    if joins_list && held.list == Reading::Idle {
        s.data.cloud_catalog.list = Reading::Out;
        changed = true;
    }
    changed |= arrivals(s, now);
    let held = Shown::peek(&s.data.cloud_catalog);
    let read_opening = opening
        && can_read
        && held.packages.is_none()
        && held.opening_index_answer.is_none()
        && !held.list_out;
    if visit_list && !joins_list {
        read_list(s, true);
        changed = true;
    } else if read_opening {
        read_list(s, true);
    } else if read_names {
        read_list(s, false);
    }
    let held = Shown::peek(&s.data.cloud_catalog);
    if automatic {
        let public =
            can_read && !held.list_out && browse::check_due(held.public_check.deadline, now);
        let installed = !held.local.out()
            && (reconnect || browse::check_due(held.installed_check.deadline, now));
        if public || installed {
            request(s, public, installed);
        }
    }
    let held = Shown::quiet(&mut s.data.cloud_catalog);
    if !allowed || service {
        held.public_check.requested_at = None;
        held.installed_check.requested_at = None;
    }
    if held.public_check.pending() {
        held.public_check.requested_at = None;
        if can_read && !held.list_out {
            read_list(s, false);
            changed = true;
        }
    }
    changed |= local::poll_at(s, picked, now);
    let held = Shown::peek(&s.data.cloud_catalog);
    if opening {
        let index = held
            .packages
            .is_some()
            .then_some(true)
            .or(held.opening_index_answer);
        let installed = held
            .installed
            .as_ref()
            .and_then(Answer::read)
            .is_some()
            .then_some(true)
            .or(held.opening_installed_answer);
        if let Some((index, installed)) = index.zip(installed) {
            s.data.first_reads.answered(Catalog, index && installed);
        }
    }
    let deadline = if service {
        held.discovery.schedule.wake_at(now)
    } else if automatic {
        [
            (can_read && !held.list_out).then_some(held.public_check.deadline),
            (!held.local.out()).then_some(held.installed_check.deadline),
        ]
        .into_iter()
        .flatten()
        .flatten()
        .filter(|&deadline| deadline > now)
        .min()
    } else {
        None
    };
    arm_check(s, now, deadline);
    reviews::poll_paired(s, wanted.results);
    if visible {
        if arriving {
            crate::panes::projects::read_kinds(s);
            // Coming to the page asks for a list that couldn't be read at
            // once; while the page stays, its pause decides.
            Shown::quiet(&mut s.data.projects)
                .again
                .at_once(&super::projects::Owed::List);
        }
        crate::panes::projects::read_list(s);
        projects::poll(s, arriving, now);
        let held = &s.data.cloud_catalog;
        if wanted.directory
            && held.directory_state != Reading::Out
            && (again || (!held.directory_visited && held.directory_fresh.due(now)))
        {
            read_directory(s);
        }
    }
    // A package review can be in sight while the Catalog itself is closed.
    if can_read {
        for sha256 in icons {
            if !s.data.cloud_catalog.icons.contains_key(&sha256) {
                read_icon(s, sha256);
            }
        }
    }
    changed
}

/// The service's typed offers, with coverage and their inventory stamp.
/// None while the local connection is being replaced. A test or a picture
/// that set a stand-in reads that instead ([`stand_in_offers`]).
pub(crate) fn discovered_updates(
    s: &App,
) -> Option<&alfonso_core::panes::catalog::update::service::Projection> {
    // Both the Catalog and Settings buttons belong to this exact reading,
    // even if the latest offer has the same words as the previous one.
    let held = &*s.data.cloud_catalog;
    if let Some(offers) = held.discovery.stand_in().filter(|_| offers_stood_in(s)) {
        return Some(offers);
    }
    (local::discovery_current(s) && !local::watch_event_pending(held))
        .then(|| held.discovery.projection())
        .flatten()
}

/// The offers to draw: the last ones that were current, also while they are
/// read again. Whether one of them may still be acted on is for
/// [`discovered_updates`] to say at the press.
pub(crate) fn drawn_updates(
    s: &App,
) -> Option<&alfonso_core::panes::catalog::update::service::Projection> {
    let held = &*s.data.cloud_catalog;
    held.discovery.drawn().or_else(|| discovered_updates(s))
}

/// Lets `change` set, replace, invalidate or clear the offers a test or a
/// picture shows in place of the service's. Neither runs the service's
/// check, so the stand-in is the projection that check would make, built
/// from typed offers. The panes that draw offers are built again.
pub(crate) fn stand_in_offers(
    s: &mut App,
    change: impl FnOnce(&mut Option<alfonso_core::panes::catalog::update::service::Projection>),
) {
    Shown::apply(&mut s.data.cloud_catalog, |held| {
        change(held.discovery.stand_in_mut());
        held.discovery
            .draw_current(held.discovery.stand_in().cloned());
        true
    });
}

pub(crate) fn picture_switch(
    s: &mut App,
    setting: &alfonso_core::wire::projects::automatic::Setting,
    answer: Option<alfonso_core::wire::projects::automatic::Answer>,
) {
    Shown::apply(&mut s.data.cloud_catalog, |held| {
        automatic::stand_in_value(held, setting, answer);
        true
    });
}

/// Has a window test that runs no service read the automatic updates switch
/// as `setting` (None for a reply without a readable one), as one read sent
/// now over a stand-in for this computer's connection whose watch follows
/// the service. The switch's state judges it like any read.
#[cfg(test)]
pub(crate) fn stand_in_switch(
    s: &mut App,
    setting: Option<alfonso_core::wire::projects::automatic::Setting>,
) {
    use alfonso_core::panes::catalog::review::ServiceContinuity;
    use alfonso_core::panes::catalog::update::auto_updates::{NoticeSerial, RouteFacts};
    Shown::apply(&mut s.data.cloud_catalog, |held| {
        let route = held
            .local
            .test_route
            .get_or_insert_with(|| RouteFacts {
                connection: 1,
                epoch: 1,
                service: Some(ServiceContinuity {
                    incarnation: "stand-in".into(),
                    watch: 1,
                }),
                notice_pending: false,
                notices: NoticeSerial { visit: 1, seen: 0 },
            })
            .clone();
        let issue = held.auto_updates.issue();
        held.auto_updates.accepted(issue, &route, setting.as_ref());
        true
    });
}

/// Has the switch's stand-in read again: over a new link, or with a read
/// that fails.
#[cfg(test)]
pub(crate) fn read_switch_again(s: &mut App, new_link: bool) {
    Shown::apply(&mut s.data.cloud_catalog, |held| {
        if new_link {
            let route = held.local.test_route.as_mut().expect("a stand-in's link");
            route.connection += 1;
            route.epoch += 1;
        } else {
            let issue = held.auto_updates.issue();
            held.auto_updates.read_failed(issue);
        }
        true
    });
}

/// Whether a stand-in's offers can be shown: only in a test, or in a run
/// that draws the sample fleet or pictures, which never reaches the
/// service. A run that may reach it shows the service's offers alone.
fn offers_stood_in(s: &App) -> bool {
    cfg!(test) || s.sample() || s.run().draws_pictures()
}

#[cfg(test)]
mod scheduler_tests {
    use super::*;
    use alfonso_core::wire::Op;
    use serde_json::{Value, json};
    use std::sync::Mutex;
    use std::sync::atomic::AtomicUsize;

    #[derive(Default)]
    struct Requests {
        public: Mutex<Vec<Get>>,
        installed: AtomicUsize,
    }

    #[test]
    fn a_request_without_an_answer_is_sent_once_more_and_no_further() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let sent = AtomicUsize::new(0);
        let answer = |failures: usize| {
            sent.store(0, Ordering::Relaxed);
            runtime.block_on(answered(|| {
                let nth = sent.fetch_add(1, Ordering::Relaxed);
                async move { if nth < failures { Err(nth) } else { Ok(nth) } }
            }))
        };
        assert_eq!(answer(0), Ok(0));
        assert_eq!(sent.load(Ordering::Relaxed), 1);
        assert_eq!(answer(1), Ok(1), "the second try's answer counts");
        assert_eq!(answer(2), Err(1), "a second failure is the answer");
        assert_eq!(sent.load(Ordering::Relaxed), 2);
    }

    fn desktop() -> (App, Arc<Requests>) {
        let run = crate::instance::Run::classify(false, false, false, false, false);
        let mut app = App::with_clock(Default::default(), None, run, run.clock_with(true, || 0));
        let asked = Arc::new(Requests::default());
        let held = Shown::quiet(&mut app.data.cloud_catalog);
        held.check_eligible = true;
        held.check_wakes = Some(Vec::new());

        let records: Value =
            serde_json::from_str(include_str!("../../fixtures/catalog-browse-v1/browse.json"))
                .unwrap();
        let record = &records["complete"];
        let etag = record["headers"]["etag"].as_str().unwrap().to_owned();
        let body = record["body"].as_str().unwrap().as_bytes().to_vec();
        let public = asked.clone();
        held.fetch = Some(Arc::new(move |get| {
            let replay = get.if_none_match() == Some(etag.as_str());
            public.public.lock().unwrap().push(get);
            Ok(if replay {
                Reply {
                    status: 304,
                    etag: None,
                    body: Vec::new(),
                }
            } else {
                Reply {
                    status: 200,
                    etag: Some(etag.clone()),
                    body: body.clone(),
                }
            })
        }));

        let records: Value = serde_json::from_str(include_str!(
            "../../fixtures/catalog-installed-v1/empty.json"
        ))
        .unwrap();
        let reply = serde_json::to_vec(&records[0]["reply"]).unwrap();
        let installed = asked.clone();
        held.calls = Some(Arc::new(move |request| {
            assert_eq!(request.op(), Op::CatalogInstalled);
            assert_eq!(request.params(), &json!({}));
            installed.installed.fetch_add(1, Ordering::Relaxed);
            Ok(reply.clone())
        }));
        (app, asked)
    }

    fn hidden(app: &mut App, now: Instant) -> bool {
        poll_at(app, Wanted::default(), Vec::new(), &[], now)
    }

    fn take_events(app: &mut App) -> Vec<Event> {
        std::mem::take(&mut Shown::quiet(&mut app.data.cloud_catalog).events)
    }

    #[test]
    fn catalog_scheduler_one_wake_issues_both_due_reads_in_one_poll() {
        let (mut app, asked) = desktop();
        let wakes = Arc::new(AtomicUsize::new(0));
        let calls = wakes.clone();
        app.test_poll_waker = Some(Arc::new(move || {
            calls.fetch_add(1, Ordering::Relaxed);
        }));
        let now = Instant::now();
        assert!(hidden(&mut app, now));
        assert!(hidden(&mut app, now));
        let deadline = now + Duration::from_secs(600);
        let [WakeEvent::Arm(armed, token)] = app.data.cloud_catalog.check_wakes.as_deref().unwrap()
        else {
            panic!("one wake after both replies")
        };
        assert_eq!(*armed, deadline);
        let token = token.clone();
        assert!(!hidden(&mut app, deadline - Duration::from_secs(1)));
        assert_eq!(asked.public.lock().unwrap().len(), 1);
        assert_eq!(asked.installed.load(Ordering::Relaxed), 1);
        request(&mut app, true, true);
        let before = wakes.load(Ordering::Relaxed);
        assert!(fire_check_wake(&mut app, &token));
        assert_eq!(wakes.load(Ordering::Relaxed), before + 1);
        assert!(hidden(&mut app, deadline));
        let public = asked.public.lock().unwrap();
        assert_eq!(public.len(), 2);
        assert_eq!(public[0], browse::page(None));
        assert_eq!(public[1].path(), "/v1/browse");
        assert_eq!(
            public[1].if_none_match(),
            Some("\"ee4de025ba33b04504500e6e8a81c2a3ed7e96b7df77afd82a7747c5e2dd7e5b\"")
        );
        drop(public);
        assert_eq!(asked.installed.load(Ordering::Relaxed), 2);
        assert!(hidden(&mut app, deadline));
        assert_eq!(app.data.cloud_catalog.last_public_success, Some(deadline));
        let [
            _,
            WakeEvent::Fire(fired),
            WakeEvent::Dispose(disposed),
            WakeEvent::Arm(next, newest),
        ] = app.data.cloud_catalog.check_wakes.as_deref().unwrap()
        else {
            panic!("one fresh wake after both deadline replies")
        };
        assert!(Arc::ptr_eq(&fired.0, &token.0));
        assert!(Arc::ptr_eq(&disposed.0, &token.0));
        assert_eq!(*next, deadline + Duration::from_secs(600));
        let newest = newest.clone();
        app.data.sign_ins_transport_epoch = Some(0);
        assert!(hidden(&mut app, deadline));
        assert!(app.data.cloud_catalog.check_wake.is_none());
        let before = wakes.load(Ordering::Relaxed);
        assert!(!fire_check_wake(&mut app, &newest));
        assert_eq!(wakes.load(Ordering::Relaxed), before);
        assert!(!hidden(&mut app, deadline));
        assert_eq!(asked.installed.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn catalog_scheduler_joined_request_survives_an_obsolete_installed_reply() {
        let (mut app, asked) = desktop();
        let now = Instant::now();
        hidden(&mut app, now);
        let mut events = take_events(&mut app);
        let held = Shown::quiet(&mut app.data.cloud_catalog);
        held.events.push(events.remove(0));
        hidden(&mut app, now);
        request(&mut app, false, true);
        assert!(!hidden(&mut app, now));
        let held = Shown::quiet(&mut app.data.cloud_catalog);
        held.events.push(Event::Review(reviews::Event::Applied(
            "approved".into(),
            Box::new(alfonso_core::wire::projects::review::Reply::NoAnswer(
                subc_client_rs::CallError::OutcomeUnknown("lost".into()),
            )),
        )));
        held.events.extend(events);
        hidden(&mut app, now);
        assert_eq!(asked.installed.load(Ordering::Relaxed), 2);
        assert_eq!(asked.public.lock().unwrap().len(), 1);
        assert_eq!(review_facts(&app.data.cloud_catalog).0, None);
        hidden(&mut app, now);
        let held = Shown::peek(&app.data.cloud_catalog);
        assert_eq!(held.installed_check.state, CheckState::Checked);
        assert_eq!(
            held.installed_check.completed, 1,
            "obsolete reply was counted"
        );
        assert!(!review_facts(held).1);
    }

    #[test]
    fn catalog_scheduler_verification_preserves_currency_until_evidence_changes() {
        let (mut app, asked) = desktop();
        let wanted = Wanted {
            visible: true,
            catalog: true,
            ..Wanted::default()
        };
        let now = Instant::now();
        let step = |app: &mut App, offset| {
            poll_at(
                app,
                wanted,
                Vec::new(),
                &[],
                now + Duration::from_secs(offset),
            )
        };
        step(&mut app, 0);
        step(&mut app, 0);
        let before = review_facts(&app.data.cloud_catalog);
        assert!(before.1);
        step(&mut app, 600);
        assert_eq!(
            review_facts(&app.data.cloud_catalog),
            before,
            "verification alone withdrew currency"
        );
        step(&mut app, 600);
        assert_eq!(
            review_facts(&app.data.cloud_catalog),
            before,
            "identical verification retired the press"
        );

        request(&mut app, false, true);
        step(&mut app, 601);
        let held_reply = take_events(&mut app);
        let [Event::Local(local::Event::Installed(..))] = &held_reply[..] else {
            panic!("one installed verification reply")
        };
        let visit = app.data.cloud_catalog.local.watch_visit();
        let notify = |app: &mut App| {
            Shown::quiet(&mut app.data.cloud_catalog)
                .events
                .push(Event::Local(local::resync(visit)));
        };
        let version = Shown::version(&app.data.cloud_catalog);
        notify(&mut app);
        assert!(step(&mut app, 601));
        assert!(!review_facts(&app.data.cloud_catalog).1);
        assert_ne!(Shown::version(&app.data.cloud_catalog), version);
        let version = Shown::version(&app.data.cloud_catalog);
        notify(&mut app);
        assert!(!step(&mut app, 601));
        assert_eq!(Shown::version(&app.data.cloud_catalog), version);
        assert_eq!(asked.installed.load(Ordering::Relaxed), 3);
        Shown::quiet(&mut app.data.cloud_catalog)
            .events
            .extend(held_reply);
        step(&mut app, 601);
        assert!(!review_facts(&app.data.cloud_catalog).1);
        step(&mut app, 601);
        assert!(review_facts(&app.data.cloud_catalog).1);
        assert_eq!(asked.installed.load(Ordering::Relaxed), 4);
    }
}
