//! A module can stop or take over a role without a new daemon connection.
//! The catalog watch signals when to refresh the list; it doesn't name the
//! changed module. A new connection can restart the generation count.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use alfonso_core::panes::computers::add_phone;
use alfonso_core::panes::persona_editor::Offers;
use alfonso_core::panes::projects::removal::served::Served;
use alfonso_core::wire::projects::review::{shared_lists_served, signed_picks_served};
use alfonso_core::wire::{REOPEN_AFTER, health::ModuleNames, retry_wait};
use subc_client_rs::{
    CallError, CatalogList, ConnectionState, NotSentCause, RouteTargetPin, SubcConsumer,
};
use tokio::sync::mpsc;

use super::approval_key::operator_local;
use super::projects::removal_review;
use super::{Data, Out, apply_app_confirm_advertisement, connection, desktop_account};
use crate::shown::Shown;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ApprovalPinState {
    Waiting,
    Suspended,
    Unavailable,
    OlderService,
    Ready(ApprovalPin),
}

/// A pin can be republished after a pause, but not after an observed replacement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ApprovalPin {
    pub(super) epoch: u64,
    pub(super) target: RouteTargetPin,
    revision: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PinContinuity {
    Current,
    Suspended,
    Replaced,
}

#[derive(Clone, Copy)]
pub(super) enum PinRefusal {
    Unsupported,
    Changed,
}

impl PinRefusal {
    pub(super) fn from_error(error: &CallError) -> Option<Self> {
        Self::from_cause(error.not_sent_cause()).or_else(|| {
            if matches!(error, CallError::DaemonTooOld { .. }) {
                Some(Self::Unsupported)
            } else if error.code() == Some("target_changed") {
                Some(Self::Changed)
            } else {
                None
            }
        })
    }

    fn from_cause(cause: Option<NotSentCause>) -> Option<Self> {
        match cause {
            Some(NotSentCause::RouteTargetPinUnsupported) => Some(Self::Unsupported),
            Some(NotSentCause::RouteOpenRefused { code }) if code == "target_changed" => {
                Some(Self::Changed)
            }
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Listing {
    Waiting,
    Unavailable,
    OlderService,
    Pinned(RouteTargetPin),
}

fn approval_listing(catalog: &CatalogList) -> Listing {
    pinned_listing(catalog, "entorhinal")
}

fn companion_offer(catalog: &CatalogList, epoch: u64) -> Option<desktop_account::companion::Offer> {
    use alfonso_core::wire::{Op, served::serves};
    let Listing::Pinned(target) = pinned_listing(catalog, "callosum") else {
        return None;
    };
    serves(catalog, Op::CallosumCompanionAuthorize).then(|| desktop_account::companion::Offer {
        epoch,
        target,
        pairs: serves(catalog, Op::CallosumRemotePairingBatchOpen)
            && serves(catalog, Op::CallosumApprovalKeyConfirm),
    })
}

/// What the catalog says of `module`: pinned only when exactly one row
/// names it, that row is running, its launch was verified and it is
/// first-party, and it gives the daemon's incarnation and the module's
/// spawn.
fn pinned_listing(catalog: &CatalogList, module: &str) -> Listing {
    // The pinned requests target this exact management surface, not a title.
    let mut entries = catalog.modules.iter().filter(|row| row.module_id == module);
    let Some(row) = entries.next().filter(|_| entries.next().is_none()) else {
        return Listing::Unavailable;
    };
    if !row.is_running() {
        return Listing::Waiting;
    }
    if !row.nonce_verified || row.first_party != Some(true) {
        return Listing::Unavailable;
    }
    match (row.incarnation.clone(), row.spawn) {
        (Some(incarnation), Some(spawn)) => Listing::Pinned(RouteTargetPin { incarnation, spawn }),
        _ => Listing::OlderService,
    }
}

/// The watcher can suspend the pin before the window takes its next message.
#[derive(Clone)]
pub(super) struct Report(Arc<AtomicU64>, u64);

impl Report {
    pub(super) fn advance(counter: &Arc<AtomicU64>) -> Self {
        Self(counter.clone(), counter.fetch_add(1, Ordering::AcqRel) + 1)
    }

    pub(super) fn current(&self) -> bool {
        self.0.load(Ordering::Acquire) == self.1
    }
}

/// One module's pin on the current daemon connection: the approval
/// surface's, and, kept apart with its own revision, that of the module
/// that saves standing rules.
#[derive(Default)]
pub(super) struct ApprovalCatalog {
    epoch: Option<u64>,
    revision: u64,
    last: Option<ApprovalPin>,
    listing: Option<Listing>,
    report: Option<Report>,
}

impl ApprovalCatalog {
    fn reset(&mut self, epoch: Option<u64>) -> bool {
        let changed = self.epoch != epoch || self.listing.is_some() || self.last.is_some();
        self.epoch = epoch;
        self.listing = None;
        self.last = None;
        self.report = None;
        changed
    }

    fn publish(&mut self, epoch: u64, listing: Listing, report: Option<Report>) -> bool {
        let reset = self.epoch != Some(epoch) && self.reset(Some(epoch));
        let changed = reset || self.listing.as_ref() != Some(&listing);
        match &listing {
            Listing::Pinned(target)
                if self.last.as_ref().is_none_or(|old| &old.target != target) =>
            {
                self.revision += 1;
                self.last = Some(ApprovalPin {
                    epoch,
                    target: target.clone(),
                    revision: self.revision,
                });
            }
            Listing::Unavailable | Listing::OlderService => self.last = None,
            _ => {}
        }
        self.listing = Some(listing);
        self.report = report;
        changed
    }

    fn suspend(&mut self) -> bool {
        self.listing.take().is_some()
    }

    pub(super) fn state(&self) -> ApprovalPinState {
        if self.report.as_ref().is_some_and(|report| !report.current()) {
            return ApprovalPinState::Suspended;
        }
        match &self.listing {
            Some(Listing::Pinned(_)) => {
                ApprovalPinState::Ready(self.last.clone().expect("published pin"))
            }
            Some(Listing::OlderService) => ApprovalPinState::OlderService,
            Some(Listing::Unavailable) => ApprovalPinState::Unavailable,
            None | Some(Listing::Waiting) if self.last.is_some() => ApprovalPinState::Suspended,
            None | Some(Listing::Waiting) => ApprovalPinState::Waiting,
        }
    }

    pub(super) fn continuity(&self, pin: &ApprovalPin) -> PinContinuity {
        if self.last.as_ref() != Some(pin) {
            PinContinuity::Replaced
        } else if self.state() == ApprovalPinState::Ready(pin.clone()) {
            PinContinuity::Current
        } else {
            PinContinuity::Suspended
        }
    }

    pub(super) fn report(&self) -> Option<Report> {
        self.report.clone()
    }

    pub(super) fn route_refused(&mut self, pin: &ApprovalPin, refused: PinRefusal) -> bool {
        if self.last.as_ref() != Some(pin) {
            return false;
        }
        match refused {
            PinRefusal::Unsupported => {
                self.publish(pin.epoch, Listing::OlderService, self.report.clone())
            }
            PinRefusal::Changed => {
                self.last = None;
                self.suspend();
                true
            }
        }
    }
}

pub(super) fn approval_connection_changed(data: &mut Data, epoch: Option<u64>) {
    let held = Shown::quiet(&mut data.cloud_catalog);
    held.shared_lists = false;
    held.signed_picks = false;
    Shown::apply(&mut data.cloud_catalog, |held| {
        held.approval_catalog.reset(epoch)
    });
}

impl Data {
    #[cfg(test)]
    pub(super) fn set_local_vault_catalog_for_test(&mut self, epoch: u64, catalog: &CatalogList) {
        self.listed(
            epoch,
            catalog,
            approval_listing(catalog),
            Report::advance(&Arc::default()),
        );
    }

    /// Keeps what `catalog`, read on the connection numbered `epoch`, says
    /// of the services that approve requests and hold the keys, unless
    /// another connection is in use by now.
    ///
    /// What the vault can do (`local_vault`) is only ever replaced here:
    /// while the list is read again, or when that read fails, the last one
    /// read on the connection stands, so a form that rests on it isn't
    /// closed by a list that is only late. One read on an earlier
    /// connection never counts (`LocalVault::binds_connect_refs`).
    fn listed(&mut self, epoch: u64, catalog: &CatalogList, listing: Listing, report: Report) {
        if self
            .sign_ins_transport_epoch
            .is_some_and(|held| held != epoch)
        {
            return;
        }
        Shown::apply(&mut self.local_vault, |held| {
            held.observe(epoch, Some(catalog))
        });
        super::flow_reads::restore::local_offers(self, epoch, catalog);
        let process = match pinned_listing(catalog, "cerebellum") {
            Listing::Pinned(target) => Some((epoch, target)),
            _ => None,
        };
        if self.ability_choices_process != process {
            self.ability_choices_legacy = false;
            self.ability_choices_process = process;
        }
        self.settings_cards_declared();
        // Only the next request depends on it, so nothing is drawn again.
        let held = Shown::quiet(&mut self.cloud_catalog);
        held.shared_lists = shared_lists_served(catalog);
        held.signed_picks = signed_picks_served(catalog);
        Shown::apply(&mut self.cloud_catalog, move |held| {
            held.approval_catalog.publish(epoch, listing, Some(report))
        });
    }

    /// The client reports drops and reconnects, not the initial connection.
    /// The opening list supplies its epoch without running reconnect actions
    /// such as sending waiting messages again. A late list cannot undo a drop.
    pub(super) fn restored_catalog(&mut self, epoch: u64, names: ModuleNames, advertised: bool) {
        if epoch == 0
            || self
                .sign_ins_transport_epoch
                .is_some_and(|held| held != epoch)
        {
            return;
        }
        if self.sign_ins_transport_epoch.is_none() {
            self.sign_ins_transport_epoch = Some(epoch);
            super::settings_reads::connection_changed(self, &ConnectionState::Restored { epoch });
        }
        self.apply_module_names(names);
        // Check a task tells a refresh that confirms its provider from
        // one that drops it by counting the lists published.
        Shown::quiet(&mut self.settings_check).catalog_published();
        apply_app_confirm_advertisement(self, Some(advertised));
    }
}

pub(super) async fn follow(
    consumer: Arc<SubcConsumer>,
    out: Out,
    states: mpsc::UnboundedReceiver<ConnectionState>,
    epoch: u64,
    catalog: CatalogList,
    readiness: operator_local::Readiness,
    again: Option<connection::Again>,
) {
    let local_reviews = operator_local::start(out.clone(), readiness);
    follow_offers(consumer, out, states, epoch, catalog, local_reviews, again).await;
}

pub(super) async fn follow_offers(
    consumer: Arc<SubcConsumer>,
    out: Out,
    mut states: mpsc::UnboundedReceiver<ConnectionState>,
    epoch: u64,
    catalog: CatalogList,
    local_reviews: operator_local::Offers,
    mut again: Option<connection::Again>,
) {
    let reports = Arc::new(AtomicU64::new(0));
    let mut active = Some(epoch);
    let mut opening = Some(catalog);
    // Set once the connection has come back: what to ask of it first.
    let mut returned = false;
    loop {
        // A drop cancels even a pending list read or retry pause. All changes
        // go through this task, so no old watch can publish after a new one.
        let state = if let Some(epoch) = active {
            let follows = async {
                // Publishing the new catalog also starts local approval
                // watches. A replacement connection may belong to a copy
                // that can do nothing but reopen the installed app.
                if returned
                    && let Some(again) = &mut again
                    && !again.may_follow(&consumer, &out, epoch).await
                {
                    return;
                }
                if returned && !cfg!(test) {
                    super::machine::observe_reconnect(&consumer, epoch, &out);
                }
                let watch = observe(
                    &consumer,
                    &out,
                    epoch,
                    &reports,
                    &local_reviews,
                    opening.take(),
                );
                tokio::pin!(watch);
                if let Some(again) = &mut again {
                    tokio::select! {
                        _ = &mut watch => return,
                        follow = again.finish(&consumer, &out, epoch) => if !follow { return; }
                    }
                }
                watch.await;
            };
            tokio::select! {
                biased;
                state = states.recv() => state,
                _ = follows => {
                    // A copy that can only reopen the installed app must
                    // stop receiving reviews even if its connection is open.
                    retire(&out, &reports, &local_reviews);
                    states.recv().await
                },
            }
        } else {
            states.recv().await
        };
        let Some(state) = state else {
            retire(&out, &reports, &local_reviews);
            return;
        };
        Report::advance(&reports);
        local_reviews.clear();
        active = match state {
            ConnectionState::Restored { epoch } => Some(epoch),
            ConnectionState::Dropped => None,
        };
        if let Some(again) = &again {
            again.changed();
        }
        returned = true;
        let asks = again.is_some();
        if !out.change(move |data| {
            data.step_feed.offer = None;
            apply_app_confirm_advertisement(data, None);
            removal_review::forget_served(data);
            super::quick_sessions::readiness::forget_served(data);
            // While the list is only read again, the last one stands, so these
            // buttons don't come and go with every module that restarts.
            super::phone_code::observe(data, false);
            super::computer_add::disconnected(data);
            super::computer_actions::observe_introductions(data, None);
            if active.is_some() {
                data.profile_restored = true;
            }
            connection::changed(data, state, asks);
        }) {
            return;
        }
    }
}

#[derive(Default)]
struct WatchObservation {
    required: Option<u64>,
    confirmed: bool,
}

impl WatchObservation {
    fn notice(&mut self, generation: u64) {
        let required = self.required.get_or_insert(generation);
        if newer(generation, *required) {
            *required = generation;
        }
    }

    fn confirm(&mut self, published: u64) -> bool {
        if self.confirmed
            || self
                .required
                .is_none_or(|required| newer(required, published))
        {
            return false;
        }
        self.confirmed = true;
        true
    }
}

async fn observe(
    consumer: &Arc<SubcConsumer>,
    out: &Out,
    epoch: u64,
    reports: &Arc<AtomicU64>,
    local_reviews: &operator_local::Offers,
    mut opening: Option<CatalogList>,
) {
    let mut failures = 0u32;
    loop {
        let ended = async {
            let list = match opening.take() {
                Some(list) => list,
                None => consumer.catalog_list().await?,
            };
            let mut seen = list.generation;
            let Some(mut report) = publish(consumer, out, epoch, reports, local_reviews, list)
            else {
                return Ok(false);
            };
            let mut watch = consumer.catalog_watch().await?;
            let mut observation = WatchObservation::default();
            while let Some(notice) = watch.next().await? {
                // The opening notice normally confirms the first list. A
                // later list can also cover several queued notifications.
                observation.notice(notice.generation);
                if newer(notice.generation, seen) {
                    if !suspend(out, reports) {
                        return Ok(false);
                    }
                    let list = consumer.catalog_list().await?;
                    seen = list.generation;
                    let Some(published) =
                        publish(consumer, out, epoch, reports, local_reviews, list)
                    else {
                        return Ok(false);
                    };
                    report = published;
                    observation.confirmed = false;
                    failures = 0;
                }
                if observation.confirm(seen) {
                    let report = report.clone();
                    if !out.change(move |data| {
                        super::settings_reads::eligibility::catalog_observed(data, epoch, report);
                    }) {
                        return Ok(false);
                    }
                }
            }
            Ok::<_, subc_client_rs::CallError>(true)
        }
        .await;
        if matches!(ended, Ok(false)) || !suspend(out, reports) {
            return;
        }
        let delay = match ended {
            Ok(_) => REOPEN_AFTER,
            Err(error) => {
                if failures == 0 {
                    alfonso_core::log_line!("module catalog: couldn't follow changes: {error}");
                }
                failures = failures.saturating_add(1);
                retry_wait(failures)
            }
        };
        tokio::time::sleep(delay).await;
    }
}

fn publish(
    consumer: &Arc<SubcConsumer>,
    out: &Out,
    epoch: u64,
    reports: &Arc<AtomicU64>,
    local_reviews: &operator_local::Offers,
    catalog: CatalogList,
) -> Option<Report> {
    if consumer.current_epoch() != epoch {
        return None;
    }
    let names = ModuleNames::from_catalog(&catalog);
    let compact_steps = alfonso_core::wire::steps::current::local_offer(&catalog);
    let advertised = desktop_account::deletion::confirmation_advertised(&catalog);
    let listing = approval_listing(&catalog);
    let personas = Offers::from_catalog(&catalog);
    let for_fonso = alfonso_core::panes::persona_for_fonso::Method::from_catalog(&catalog);
    let sets_persona = alfonso_core::panes::persona_for_fonso::catalog_offers(
        &catalog,
        alfonso_core::wire::Op::CoreAgentSetPersona,
    );
    let removal = Served::from_catalog(&catalog);
    let phones = add_phone::served(&catalog);
    let adds_computers = |capability: &str| {
        catalog.modules.iter().any(|module| {
            module.module_id == "callosum"
                && module.is_running()
                && module
                    .capabilities
                    .as_ref()
                    .is_some_and(|caps| caps.provides.iter().any(|name| name == capability))
        })
    };
    let computer_add = adds_computers(alfonso_core::wire::computer_add::CAPABILITY);
    let quiet_adds = adds_computers(alfonso_core::wire::computer_add::QUIET_WATCH);
    let companion_offer = companion_offer(&catalog, epoch);
    let removes_devices = alfonso_core::wire::device_removal::offered(&catalog);
    let offers_approvers = alfonso_core::wire::approvers::offered(&catalog.subc_ops);
    let keeps_key_checklists = alfonso_core::wire::device_removal::copies::offered(&catalog);
    let introduces = alfonso_core::panes::computers::introductions::served(&catalog);
    let second = alfonso_core::panes::lasting::second_key_served(&catalog);
    let import = super::import049::Offers::of(&catalog);
    let report = Report::advance(reports);
    let delivery = report.clone();
    let published = catalog.clone();
    if !out.change(move |data| {
        data.restored_catalog(epoch, names, advertised);
        super::mail::catalog(data, epoch, &catalog);
        if data.sign_ins_transport_epoch == Some(epoch) {
            data.step_feed.offer = Some((epoch, compact_steps));
        }
        super::persona_list::observe_offers(data, personas);
        if data.sign_ins_transport_epoch == Some(epoch) {
            super::persona_list::observe_for_fonso(data, for_fonso, sets_persona);
        }
        removal_review::observe_served(data, epoch, removal);
        super::import049::observe_offers(data, import);
        super::quick_sessions::readiness::observe_served(data, epoch, &catalog);
        data.observe_chat_read_ahead(epoch, &catalog);
        if data
            .sign_ins_transport_epoch
            .is_none_or(|held| held == epoch)
        {
            super::phone_code::observe(data, phones);
            super::computer_add::capability(data, epoch, computer_add, quiet_adds);
            data.companion_offer = companion_offer;
            super::computer_removal::offer(data, removes_devices.then_some(epoch));
            super::approvers::offer(data, offers_approvers.then_some(epoch));
            super::computer_removal::vault_offer(data, keeps_key_checklists.then_some(epoch));
            super::computer_actions::observe_introductions(data, introduces.then_some(epoch));
            // While the list is only read again, the last one stands, so a
            // card's words don't change with every module that restarts.
            data.approval_keys.second_key_served(epoch, second);
        }
        data.listed(epoch, &catalog, listing, delivery);
    }) {
        return None;
    }
    if local_reviews.publish(consumer, epoch, report.clone(), &published) {
        out.change(operator_local::clear);
    }
    Some(report)
}

fn suspend(out: &Out, reports: &Arc<AtomicU64>) -> bool {
    Report::advance(reports);
    out.change(forget_provider)
}

fn forget_provider(data: &mut Data) {
    suspend_providers(data, true);
}

fn retire(out: &Out, reports: &Arc<AtomicU64>, local_reviews: &operator_local::Offers) {
    Report::advance(reports);
    local_reviews.clear();
    out.change(|data| {
        operator_local::clear(data);
        super::approvers::offer(data, None);
        suspend_providers(data, false);
    });
}

fn suspend_providers(data: &mut Data, relisting: bool) {
    data.companion_offer = None;
    removal_review::forget_served(data);
    super::settings_reads::eligibility::catalog_suspended(data);
    if relisting {
        super::quick_sessions::readiness::catalog_relisting(data);
        Shown::apply(&mut data.module_names, ModuleNames::relist_providers);
    } else {
        super::quick_sessions::readiness::forget_served(data);
        Shown::apply(&mut data.module_names, ModuleNames::forget_providers);
    }
    Shown::apply(&mut data.cloud_catalog, |held| {
        held.approval_catalog.suspend()
    });
}

// Both counters wrap in the daemon. Only compare within one connection.
fn newer(notice: u64, seen: u64) -> bool {
    (notice.wrapping_sub(seen) as i64) > 0
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::sync::Mutex;

    use alfonso_core::wire::Op;
    use alfonso_core::wire::projects::Request;
    use tokio::sync::oneshot;

    use crate::source::projects::Calls;

    #[test]
    fn a_list_is_not_observed_until_the_opening_notice_is_covered() {
        let mut opening = WatchObservation::default();
        assert!(!opening.confirm(8));
        opening.notice(9);
        assert!(!opening.confirm(8));
        opening.notice(8);
        assert!(!opening.confirm(8));
        assert!(opening.confirm(9));
        assert!(!opening.confirm(9));

        let mut reopening = WatchObservation::default();
        assert!(!reopening.confirm(9));
        reopening.notice(8);
        assert!(reopening.confirm(9));
    }

    #[test]
    fn relisting_keeps_media_notes_but_retires_the_provider_choices() {
        use serde_json::json;

        let catalog = serde_json::from_value(json!({
            "generation": 3, "modules": [{"module_id": "colliculus", "roles": [], "control_ops": [],
                "role_declarations": {"media-provider/v1": {"engines": [
                    {"kind": "realtime", "provider": "example", "model": "call", "local": false},
                    {"kind": "transcribe", "provider": "example", "model": "speech", "local": false}
                ]}}
            }]
        }))
        .unwrap();
        let mut app = App::new();
        app.data
            .apply_module_names(ModuleNames::from_catalog(&catalog));
        for _ in 0..2 {
            forget_provider(&mut app.data);
            let names = Shown::peek(&app.data.module_names);
            assert!(names.media_providers().is_none());
            assert!(names.media_providers_drawn().unwrap().contains("example"));
            assert!(names.call_models().unwrap().contains("example/call"));
            assert!(names.speech_models().unwrap().contains("example/speech"));
        }
        connection::changed(&mut app.data, ConnectionState::Dropped, false);
        let names = Shown::peek(&app.data.module_names);
        assert!(names.media_providers_drawn().is_none());
        assert!(names.call_models().is_none());
        assert!(names.speech_models().is_none());
    }

    #[test]
    fn relisting_keeps_a_selected_program_caption_not_the_program_choices() {
        use crate::source::{programs, reach::WritePlace};

        let mut app = App::new();
        app.data.sign_ins_transport_epoch = Some(0);
        programs::recorded_here(
            &mut app,
            serde_json::json!({"hosts":[{
                "runner":"thalamus-harness", "harness":"pi", "title":"Example program",
                "state":"ready", "quick_session":true, "hire":false
            }]}),
        );
        let choices = |s: &App| programs::list(s, &WritePlace::Here);
        assert_eq!(choices(&app).label("pi", true), "Example program");
        for _ in 0..2 {
            forget_provider(&mut app.data);
            assert_eq!(
                programs::local_label(&app, "pi", true).as_deref(),
                Some("Example program")
            );
            assert!(!matches!(choices(&app), programs::List::Read(_)));
        }
        super::super::quick_sessions::readiness::forget_served(&mut app.data);
        assert!(programs::local_label(&app, "pi", true).is_none());
    }

    /// Like the end of a watch, invalidates the report before the window
    /// takes the queued change.
    pub(in crate::source) fn end_watch(reports: &Arc<AtomicU64>) -> impl FnOnce(&mut Data) {
        let (send, receive) = std::sync::mpsc::channel();
        let out = Out {
            send,
            waker: Arc::new(|| {}),
        };
        assert!(suspend(&out, reports));
        let change = receive.try_recv().unwrap();
        move |data| (change.apply)(data, 0)
    }

    #[derive(Clone, Default)]
    pub(in crate::source) struct Routes(Arc<Mutex<Offline>>);

    #[derive(Default)]
    struct Offline {
        opens: Vec<RouteTargetPin>,
        requests: Vec<(RouteTargetPin, Op)>,
        completed: usize,
        pause_open: Option<oneshot::Receiver<()>>,
        pause_reply: Option<oneshot::Receiver<()>>,
        not_sent: Option<NotSentCause>,
    }

    impl Routes {
        pub(in crate::source) fn finished(&self) {
            self.0.lock().unwrap().completed += 1;
        }

        pub(in crate::source) async fn open(
            &self,
            pin: &RouteTargetPin,
        ) -> Option<Result<RouteTargetPin, reviews::approval::OpenFailure>> {
            let (paused, not_sent) = {
                let mut held = self.0.lock().unwrap();
                held.opens.push(pin.clone());
                (held.pause_open.take(), held.not_sent.take())
            };
            if let Some(paused) = paused {
                paused.await.ok()?;
            }
            Some(match PinRefusal::from_cause(not_sent) {
                Some(refused) => Err(reviews::approval::OpenFailure::Pin(refused)),
                None => Ok(pin.clone()),
            })
        }

        pub(in crate::source) async fn request(
            &self,
            handle: RouteTargetPin,
            request: Request,
            calls: Calls,
        ) -> Option<Result<Vec<u8>, CallError>> {
            let paused = {
                let mut held = self.0.lock().unwrap();
                held.requests.push((handle, request.op()));
                held.pause_reply.take()
            };
            let reply = calls(request);
            if let Some(paused) = paused {
                paused.await.ok()?;
            }
            Some(reply)
        }

        fn pause(&self, after_open: bool) -> oneshot::Sender<()> {
            let (release, wait) = oneshot::channel();
            let mut held = self.0.lock().unwrap();
            let pause = if after_open {
                &mut held.pause_open
            } else {
                &mut held.pause_reply
            };
            assert!(pause.replace(wait).is_none());
            release
        }
    }

    fn row(spawn: u64) -> serde_json::Value {
        serde_json::json!({"module_id":"entorhinal", "nonce_verified":true, "first_party":true,
            "incarnation":"daemon", "spawn":spawn, "ready":true, "roles":[], "control_ops":[]})
    }

    #[test]
    fn companion_requires_the_new_operation_and_the_process_that_lists_it() {
        let mut entry = row(7);
        entry["module_id"] = "callosum".into();
        let offered = |mut entry: serde_json::Value, ops: &[Op]| {
            let operations: Vec<_> = ops
                .iter()
                .map(|op| serde_json::json!({"name": op.name(), "kind": "mutate"}))
                .collect();
            entry["roles"] = serde_json::json!([{
                "role": "management_surface", "operations": operations,
                "config_schema": {}, "observability": [], "identity_scope": [],
            }]);
            let list =
                serde_json::from_value(serde_json::json!({"generation":8, "modules":[entry]}))
                    .unwrap();
            companion_offer(&list, 3)
        };
        let old = [
            Op::CallosumRemotePairingBatchOpen,
            Op::CallosumApprovalKeyConfirm,
        ];
        let new = [old[0], old[1], Op::CallosumCompanionAuthorize];
        assert!(offered(entry.clone(), &old).is_none());
        assert!(!offered(entry.clone(), &new[2..]).unwrap().pairs);
        let current = offered(entry.clone(), &new).unwrap();
        assert!(current.pairs);
        assert_eq!(current.target.spawn, 7);
        entry.as_object_mut().unwrap().remove("spawn");
        assert!(offered(entry, &new).is_none());
    }

    fn listing(rows: Vec<serde_json::Value>) -> Listing {
        approval_listing(
            &serde_json::from_value(serde_json::json!({"generation":8, "modules":rows})).unwrap(),
        )
    }

    /// Simulate the service identity and first inventory notice, not the
    /// review. The window still needs its own directory and package replies.
    pub(crate) fn approval_ready_for_test(s: &mut App) {
        let epoch = s.data.sign_ins_transport_epoch.expect("test link epoch");
        assert_ne!(epoch, 0);
        assert!(
            s.live.is_some(),
            "use an offline runtime for approval calls"
        );
        Shown::apply(&mut s.data.cloud_catalog, |held| {
            assert!(
                held.calls.is_some(),
                "install the test package service first"
            );
            held.approval_routes.get_or_insert_with(Routes::default);
            held.approval_catalog
                .publish(epoch, listing(vec![row(7)]), None)
        });
        reads::installed_watch_for_test(s);
    }

    /// Pause the next approval between opening its route and sending the request.
    pub(crate) fn hold_approval_open(s: &App) -> oneshot::Sender<()> {
        s.data
            .cloud_catalog
            .approval_routes
            .as_ref()
            .unwrap()
            .pause(true)
    }

    /// Routes opened and answers queued for the window. An approval's progress
    /// message can appear before its route opens, and a disconnect can change
    /// that message before a late answer reaches the window.
    pub(crate) fn approval_progress(s: &App) -> (usize, usize) {
        let routes = s.data.cloud_catalog.approval_routes.as_ref().unwrap();
        let held = routes.0.lock().unwrap();
        (held.opens.len(), held.completed)
    }

    /// Pause service discovery without losing the package watch or its last list.
    pub(crate) fn suspend_approval_pin_for_test(s: &mut App) {
        Shown::apply(&mut s.data.cloud_catalog, |held| {
            held.approval_catalog.suspend()
        });
    }

    /// Report the same service (spawn 7) or a replacement independently of
    /// changes to the list of installed packages.
    pub(crate) fn publish_approval_pin_for_test(s: &mut App, spawn: u64) {
        let epoch = s.data.sign_ins_transport_epoch.expect("test link epoch");
        assert_ne!(epoch, 0);
        Shown::apply(&mut s.data.cloud_catalog, |held| {
            held.approval_catalog
                .publish(epoch, listing(vec![row(spawn)]), None)
        });
    }

    #[test]
    fn only_a_unique_verified_running_management_surface_supplies_the_pin() {
        assert_eq!(
            listing(vec![row(7)]),
            Listing::Pinned(RouteTargetPin {
                incarnation: "daemon".into(),
                spawn: 7
            })
        );
        assert_eq!(listing(vec![]), Listing::Unavailable);
        assert_eq!(listing(vec![row(7), row(8)]), Listing::Unavailable);
        for (field, value) in [
            ("nonce_verified", serde_json::json!(false)),
            ("first_party", serde_json::json!(false)),
            ("first_party", serde_json::Value::Null),
        ] {
            let mut entry = row(7);
            entry[field] = value;
            assert_eq!(listing(vec![entry]), Listing::Unavailable, "{field}");
        }
        for field in ["incarnation", "spawn"] {
            let mut entry = row(7);
            entry.as_object_mut().unwrap().remove(field);
            assert_eq!(listing(vec![entry]), Listing::OlderService, "{field}");
        }
        let mut entry = row(7);
        entry["module_id"] = "imitation".into();
        entry["display_name"] = "Fonsos and Projects".into();
        assert_eq!(listing(vec![entry]), Listing::Unavailable);
        let mut entry = row(7);
        entry["state"] = "starting".into();
        entry["nonce_verified"] = false.into();
        assert_eq!(listing(vec![entry]), Listing::Waiting);
    }

    use std::time::{Duration, Instant};

    use alfonso_core::panes::catalog::review::{
        Asked, AttemptOrigin, AttemptState, Inventory, Noun, Now, Opened, Opening, Operation, Sent,
    };
    use alfonso_core::wire::projects::review as wire;
    use serde_json::Value;

    use crate::source::catalog_reads::{self as reads, reviews};
    use crate::state::App;

    const SUBJECT: &str = "@example/flow-board-tidy";
    const COMPUTER: &str = "1234567890abcdef1234567890abcdef";

    fn recorded(case: &str) -> Vec<u8> {
        let rows: Vec<Value> = serde_json::from_str(include_str!(
            "../../fixtures/catalog-review-v2/approve-here.json"
        ))
        .unwrap();
        rows.iter().find(|row| row["case"] == case).unwrap()["reply_bytes"]
            .as_str()
            .unwrap()
            .as_bytes()
            .to_vec()
    }

    struct Play {
        app: App,
        routes: Routes,
        calls: Arc<Mutex<Vec<Op>>>,
    }

    impl Play {
        fn new() -> Self {
            let rows: Vec<Value> = serde_json::from_str(include_str!(
                "../../fixtures/catalog-installed-v1/approval-here.json"
            ))
            .unwrap();
            let installed = serde_json::to_vec(&rows[1]["reply"]).unwrap();
            let mut app = App::new();
            *app.live = Some(super::super::Live::for_avatar_benchmark(Arc::new(|| {})));
            app.data.sign_ins_transport_epoch = Some(1);
            let calls = Arc::new(Mutex::new(Vec::new()));
            let counted = calls.clone();
            let routes = Routes::default();
            let held = Shown::quiet(&mut app.data.cloud_catalog);
            held.approval_routes = Some(routes.clone());
            held.fetch = Some(Arc::new(|_| Err("offline".into())));
            held.calls = Some(Arc::new(move |request| {
                let mut counted = counted.lock().unwrap();
                counted.push(request.op());
                match request.op() {
                    Op::CatalogInstalled => Ok(installed.clone()),
                    Op::CatalogReviewPrepare | Op::CatalogReviewGet => {
                        Ok(recorded("prepare-dependency-only"))
                    }
                    Op::CatalogReviewApply => Err(CallError::OutcomeUnknown(
                        std::io::Error::other("reply lost").into(),
                    )),
                    Op::CatalogReviewSource => Ok(br#"{"result":{"offset":16384,"total":16387,"sha256":"24c0034600c59abbf747a307e16e975f19fc93f02a0b0e0753d482361864f23c","language":"javascript","bytes":"aGV5","expires_at_ms":1000}}"#.to_vec()),
                    Op::CatalogReviewStatus => {
                        if counted
                            .iter()
                            .filter(|op| **op == Op::CatalogReviewStatus)
                            .count()
                            == 1
                        {
                            Ok(br#"{"result":{"state":"applied","generation":9}}"#.to_vec())
                        } else {
                            Ok(br#"{"result":{"state":"unknown"}}"#.to_vec())
                        }
                    }
                    _ => panic!("unexpected request: {:?}", request.op()),
                }
            }));
            let mut play = Self { app, routes, calls };
            play.step();
            reads::installed_watch_for_test(&mut play.app);
            play.step();
            play.step();
            assert!(play.app.data.cloud_catalog.approval_read_stamp().is_some());
            play
        }

        fn step(&mut self) {
            use crate::source::project_computers;
            self.app
                .live
                .as_ref()
                .unwrap()
                .take(&mut self.app.data, &mut self.app.chat_files);
            let wanted = self.app.data.project_computers.calls.is_some();
            project_computers::sync(&mut self.app, wanted);
            project_computers::arrivals(&mut self.app);
            if wanted {
                project_computers::want(&mut self.app, Default::default(), Default::default());
            }
            reads::poll(
                &mut self.app,
                reads::Wanted {
                    visible: true,
                    catalog: true,
                    ..Default::default()
                },
                Vec::new(),
                &[],
            );
        }

        #[track_caller]
        fn until(&mut self, condition: impl Fn(&Self) -> bool) {
            let end = Instant::now() + Duration::from_secs(3);
            while !condition(self) {
                assert!(
                    Instant::now() < end,
                    "offline transport did not reach the expected state"
                );
                self.step();
                std::thread::sleep(Duration::from_millis(1));
            }
        }

        fn publish(&mut self, spawn: u64) -> ApprovalPin {
            let epoch = self.app.data.sign_ins_transport_epoch.unwrap();
            Shown::apply(&mut self.app.data.cloud_catalog, |held| {
                held.approval_catalog
                    .publish(epoch, listing(vec![row(spawn)]), None)
            });
            self.step();
            // Projects sees the new provider at the poll after Catalog.
            self.step();
            let ApprovalPinState::Ready(pin) = self.app.data.cloud_catalog.approval_pin() else {
                panic!("verified running service")
            };
            pin
        }

        fn open(&self, id: u64) -> (Opened, Asked) {
            let held = Shown::peek(&self.app.data.cloud_catalog);
            let (opened, asked) = Opened::open_approval(
                Opening {
                    route: reviews::HERE.into(),
                    operation: Operation::ApproveHere,
                    package: SUBJECT.into(),
                    version: "1.0.0".into(),
                    id,
                },
                Noun::Flow,
                self.origin(),
                None,
                &inventory(held),
                None,
                &held.reviews.attempts,
            )
            .unwrap();
            (opened, asked.unwrap())
        }

        fn origin(&self) -> AttemptOrigin {
            crate::source::project_computers::approval_origin(&self.app.data).unwrap()
        }

        fn directory(&mut self) {
            use crate::source::project_computers;
            Shown::quiet(&mut self.app.data.project_computers).calls = Some(Arc::new(|request| {
                assert_eq!(request, alfonso_core::wire::projects::computers());
                Ok(serde_json::to_vec(&serde_json::json!({"result":{"generation":1,"thisComputer":COMPUTER,"projects":[],"workspaces":[]}})).unwrap())
            }));
            project_computers::sync(&mut self.app, false);
            project_computers::sync(&mut self.app, true);
            project_computers::want(&mut self.app, Default::default(), Default::default());
            project_computers::arrivals(&mut self.app);
            assert_eq!(self.origin().computer.as_deref(), Some(COMPUTER));
        }

        fn prepared(&mut self, pin: &ApprovalPin) -> Opened {
            let (mut opened, asked) = self.open(1);
            reviews::ask_approval(&mut self.app, 1, asked, pin.clone());
            self.until(|play| !play.app.data.cloud_catalog.reviews.arrived.is_empty());
            let held = Shown::quiet(&mut self.app.data.cloud_catalog);
            let mut arrived = std::mem::take(&mut held.reviews.arrived);
            assert_eq!(arrived.len(), 1);
            let Some(reviews::Arrival::Review(answered, ticket, result)) = arrived.pop() else {
                panic!("prepare reply")
            };
            opened.prepared_approval(&answered, ticket, *result, &inventory(held), &mut || {
                "test-key".into()
            });
            opened
        }

        fn press(&mut self, opened: &mut Opened) -> Sent {
            let origin = self.origin();
            let held = Shown::quiet(&mut self.app.data.cloud_catalog);
            let mut attempts = std::mem::take(&mut held.reviews.attempts);
            let now = Now {
                origin: Some(&origin),
                connection: Some(origin.epoch),
                inventory: inventory(held),
            };
            let drawn = opened.drawn(&attempts, &now);
            let sent = opened
                .dispatch(&drawn, &now, &mut attempts, |_| true)
                .unwrap();
            held.reviews.attempts = attempts;
            sent
        }

        fn send(&mut self, sent: Sent, pin: ApprovalPin) {
            let origin = self.origin();
            reviews::send_approval(&mut self.app, sent, Some(1), pin, origin);
        }

        fn state(&self) -> AttemptState {
            self.app
                .data
                .cloud_catalog
                .reviews
                .attempts
                .get("test-key")
                .unwrap()
                .state
                .clone()
        }

        fn counts(&self, op: Op) -> (usize, usize) {
            let slots = self.routes.0.lock().unwrap();
            (
                slots
                    .requests
                    .iter()
                    .filter(|(_, handed)| *handed == op)
                    .count(),
                self.calls
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|called| **called == op)
                    .count(),
            )
        }

        fn opens(&self) -> Vec<u64> {
            self.routes
                .0
                .lock()
                .unwrap()
                .opens
                .iter()
                .map(|pin| pin.spawn)
                .collect()
        }
    }

    fn inventory(held: &reads::Held) -> Inventory<'_> {
        let (_, current, revision) = reads::review_facts(held);
        Inventory {
            current,
            revision,
            answer: held.installed.as_ref(),
        }
    }

    #[test]
    fn refreshing_the_same_pin_keeps_the_opening_but_a_different_pin_retires_it() {
        let mut play = Play::new();
        assert_eq!(
            play.app.data.cloud_catalog.approval_pin(),
            ApprovalPinState::Waiting
        );
        let (_, unbound) = play.open(1);
        reviews::ask(&mut play.app, 1, unbound);
        assert_eq!(play.counts(Op::CatalogReviewPrepare), (0, 0));
        let pin = play.publish(7);
        let _opened = play.prepared(&pin);
        forget_provider(&mut play.app.data);
        assert_eq!(
            play.app.data.cloud_catalog.approval_pin(),
            ApprovalPinState::Suspended
        );
        assert_eq!(
            play.app.data.cloud_catalog.approval_pin_continuity(&pin),
            PinContinuity::Suspended
        );
        assert_eq!(play.publish(7), pin);
        assert_eq!(
            play.app.data.cloud_catalog.approval_pin_continuity(&pin),
            PinContinuity::Current
        );
        play.publish(8);
        assert_eq!(
            play.app.data.cloud_catalog.approval_pin_continuity(&pin),
            PinContinuity::Replaced
        );
        assert_ne!(play.publish(7), pin);
        assert_eq!(play.counts(Op::CatalogReviewPrepare), (1, 1));
        assert_eq!(play.opens(), vec![7]);
    }

    #[test]
    fn a_prepare_that_answers_during_a_catalog_pause_is_delivered_only_to_the_same_service() {
        for replacement in [8, 7] {
            let mut play = Play::new();
            let pin = play.publish(7);
            let (_, asked) = play.open(1);
            let pause = play.routes.pause(false);
            reviews::ask_approval(&mut play.app, 1, asked, pin);
            play.until(|play| play.counts(Op::CatalogReviewPrepare) == (1, 1));
            forget_provider(&mut play.app.data);
            pause.send(()).unwrap();
            play.until(|play| play.routes.0.lock().unwrap().completed == 1);
            play.step();
            assert!(play.app.data.cloud_catalog.reviews.arrived.is_empty());
            play.publish(replacement);
            play.step();
            let arrivals = &play.app.data.cloud_catalog.reviews.arrived;
            assert_eq!(
                arrivals.len(),
                usize::from(replacement == 7),
                "returning service {replacement}"
            );
            if replacement == 7 {
                assert_eq!(arrivals[0].opening(), 1);
                assert!(
                    matches!(&arrivals[0], reviews::Arrival::Review(_, _, reply) if matches!(reply.as_ref(), wire::Reply::Read(_)))
                );
            }
            assert_eq!(play.counts(Op::CatalogReviewPrepare), (1, 1));
            assert_eq!(play.counts(Op::CatalogReviewApply), (0, 0));
        }
    }

    #[test]
    fn a_catalog_pause_while_opening_a_read_must_not_leave_its_window_waiting() {
        let mut play = Play::new();
        let pin = play.publish(7);
        let (_, asked) = play.open(1);
        let pause = play.routes.pause(true);
        reviews::ask_approval(&mut play.app, 1, asked, pin);
        play.until(|play| play.opens() == [7]);
        forget_provider(&mut play.app.data);
        pause.send(()).unwrap();
        play.until(|play| play.routes.0.lock().unwrap().completed == 1);
        play.step();
        assert!(play.app.data.cloud_catalog.reviews.arrived.is_empty());
        play.publish(7);
        play.step();
        assert_eq!(play.counts(Op::CatalogReviewPrepare), (0, 0));
        assert_eq!(play.counts(Op::CatalogReviewApply), (0, 0));
        let arrivals = &play.app.data.cloud_catalog.reviews.arrived;
        assert_eq!(
            arrivals.len(),
            1,
            "the opening needs its own failure answer"
        );
        assert_eq!(arrivals[0].opening(), 1);
        assert!(
            matches!(&arrivals[0], reviews::Arrival::Review(_, _, reply) if matches!(reply.as_ref(), wire::Reply::NoAnswer(_)))
        );
    }

    #[test]
    fn a_delayed_prepare_from_the_first_pin_cannot_answer_the_second_opening() {
        let mut play = Play::new();
        let first = play.publish(7);
        let (_, asked) = play.open(1);
        let delayed = play.routes.pause(false);
        reviews::ask_approval(&mut play.app, 1, asked, first);
        play.until(|play| play.counts(Op::CatalogReviewPrepare) == (1, 1));
        let second = play.publish(8);
        let (_, asked) = play.open(2);
        reviews::ask_approval(&mut play.app, 2, asked, second);
        play.until(|play| !play.app.data.cloud_catalog.reviews.arrived.is_empty());
        delayed.send(()).unwrap();
        play.until(|play| play.routes.0.lock().unwrap().completed == 2);
        play.step();
        let arrivals = &play.app.data.cloud_catalog.reviews.arrived;
        assert_eq!(
            arrivals
                .iter()
                .map(reviews::Arrival::opening)
                .collect::<Vec<_>>(),
            vec![2]
        );
        assert_eq!(play.opens(), vec![7, 8]);
        assert_eq!(play.counts(Op::CatalogReviewPrepare), (2, 2));
    }

    #[test]
    fn replacing_service_during_open_leaves_apply_not_sent() {
        let mut play = Play::new();
        let pin = play.publish(7);
        let mut opened = play.prepared(&pin);
        let sent = play.press(&mut opened);
        let pause = play.routes.pause(true);
        play.send(sent, pin);
        play.until(|play| play.opens().len() == 2);
        play.publish(8);
        pause.send(()).unwrap();
        play.until(|play| play.routes.0.lock().unwrap().completed == 2);
        assert_eq!(play.state(), AttemptState::NotSent);
        assert_eq!(play.counts(Op::CatalogReviewApply), (0, 0));
        assert!(
            play.app
                .data
                .cloud_catalog
                .reviews
                .attempts
                .unresolved_approvals()
                .next()
                .is_none()
        );
    }

    #[test]
    fn link_replaced_after_apply_handoff_is_lost_and_is_not_resent() {
        let mut play = Play::new();
        let pin = play.publish(7);
        let mut opened = play.prepared(&pin);
        let sent = play.press(&mut opened);
        let delay = play.routes.pause(false);
        play.send(sent, pin);
        play.until(|play| play.counts(Op::CatalogReviewApply) == (1, 1));
        connection::connection_changed(&mut play.app.data, ConnectionState::Restored { epoch: 2 });
        play.step();
        assert_eq!(play.state(), AttemptState::Lost);
        delay.send(()).unwrap();
        play.publish(8);
        play.until(|play| play.routes.0.lock().unwrap().completed == 2);
        assert_eq!(play.counts(Op::CatalogReviewApply), (1, 1));
        assert_eq!(play.state(), AttemptState::Lost);
    }

    #[test]
    fn a_checked_review_with_no_pending_reads_accepts_only_a_fresh_press_after_watch_resume() {
        let mut play = Play::new();
        let pin = play.publish(7);
        let mut opened = play.prepared(&pin);
        let draw = |play: &Play, opened: &mut Opened| {
            let origin = play.origin();
            let held = Shown::peek(&play.app.data.cloud_catalog);
            let now = Now {
                origin: Some(&origin),
                connection: Some(origin.epoch),
                inventory: inventory(held),
            };
            assert!(
                opened
                    .poll_approval_reads(&now, false, None, true)
                    .is_empty()
            );
            opened.drawn(&held.reviews.attempts, &now)
        };
        let before = draw(&play, &mut opened);
        assert!(before.tuple().is_some());
        let original = play.origin().service.unwrap();
        reads::pause_approval_watch_for_test(&mut play.app);
        play.step();
        assert!(play.origin().service.is_none());
        assert!(draw(&play, &mut opened).tuple().is_none());
        reads::installed_watch_for_test(&mut play.app);
        play.step();
        play.until(|p| {
            p.origin().service.is_some() && p.app.data.cloud_catalog.approval_read_stamp().is_some()
        });
        let current = play.origin();
        let service = current.service.as_ref().unwrap();
        assert_eq!(original.incarnation, service.incarnation);
        assert_ne!(original.watch, service.watch);
        let resumed = draw(&play, &mut opened);
        assert_eq!(before.tuple(), resumed.tuple());
        assert_ne!(before.revisions(), resumed.revisions());
        let held = Shown::quiet(&mut play.app.data.cloud_catalog);
        let mut attempts = std::mem::take(&mut held.reviews.attempts);
        let now = Now {
            origin: Some(&current),
            connection: Some(current.epoch),
            inventory: inventory(held),
        };
        assert!(
            opened
                .dispatch(&before, &now, &mut attempts, |_| panic!(
                    "a retired gesture reached the input gate"
                ))
                .is_err()
        );
        held.reviews.attempts = attempts;
        assert_eq!(play.counts(Op::CatalogReviewApply), (0, 0));
        let sent = play.press(&mut opened);
        play.send(sent, pin);
        play.until(|p| p.state() != AttemptState::Sent);
        assert_eq!(play.counts(Op::CatalogReviewPrepare), (1, 1));
        assert_eq!(play.counts(Op::CatalogReviewApply), (1, 1));
        assert_eq!(play.state(), AttemptState::Lost);
    }

    #[test]
    fn a_terminal_watch_needs_new_evidence_of_the_original_computer_for_status() {
        for original_known in [false, true] {
            let mut play = Play::new();
            let pin = play.publish(7);
            if original_known {
                play.directory();
            }
            let mut opened = play.prepared(&pin);
            let sent = play.press(&mut opened);
            let key = sent.key.clone();
            play.send(sent, pin);
            play.until(|play| play.state() == AttemptState::Lost);
            reads::end_approval_watch_for_test(&mut play.app);
            play.step();
            assert!(
                play.app
                    .data
                    .cloud_catalog
                    .approval_watch_refusal()
                    .is_some()
            );
            let check = |play: &mut Play| {
                let origin = play.origin();
                let held = Shown::quiet(&mut play.app.data.cloud_catalog);
                held.reviews.attempts.check_status_on(&key, Some(&origin))
            };
            assert!(
                check(&mut play).is_none(),
                "a directory read before the interruption cannot identify the computer now"
            );
            assert_eq!(play.counts(Op::CatalogReviewStatus), (0, 0));
            play.directory();
            if original_known {
                let (route, request) = check(&mut play)
                    .expect("new directory answer identifies the original computer");
                reviews::send(
                    &mut play.app,
                    Sent {
                        key,
                        route,
                        request,
                    },
                );
                play.until(|play| play.state() != AttemptState::Checking);
                assert!(matches!(
                    play.state(),
                    AttemptState::Applied { generation: 9 }
                ));
                assert_eq!(play.counts(Op::CatalogReviewStatus), (1, 1));
            } else {
                assert!(
                    check(&mut play).is_none(),
                    "the new computer cannot supply the missing original identity"
                );
                assert_eq!(play.state(), AttemptState::Lost);
                assert_eq!(play.counts(Op::CatalogReviewStatus), (0, 0));
            }
            assert_eq!(play.counts(Op::CatalogReviewApply), (1, 1));
        }
    }

    #[test]
    fn replacing_the_pin_during_status_open_keeps_the_lost_apply_and_its_key() {
        let mut play = Play::new();
        let pin = play.publish(7);
        let mut opened = play.prepared(&pin);
        let sent = play.press(&mut opened);
        let key = sent.key.clone();
        play.send(sent, pin);
        play.until(|play| play.state() == AttemptState::Lost);
        let current = crate::source::project_computers::approval_origin(&play.app.data);
        let held = Shown::quiet(&mut play.app.data.cloud_catalog);
        let (route, request) = held
            .reviews
            .attempts
            .check_status_on(&key, current.as_ref())
            .unwrap();
        let delay = play.routes.pause(true);
        reviews::send(
            &mut play.app,
            Sent {
                route,
                key: key.clone(),
                request,
            },
        );
        play.until(|play| play.opens().len() == 3);
        play.publish(8);
        delay.send(()).unwrap();
        play.until(|play| play.routes.0.lock().unwrap().completed == 3);
        assert_eq!(play.state(), AttemptState::Lost);
        let attempt = play
            .app
            .data
            .cloud_catalog
            .reviews
            .attempts
            .unresolved_approvals()
            .next()
            .unwrap();
        assert_eq!(attempt.tuple.request_key, key);
        assert_eq!(play.counts(Op::CatalogReviewStatus), (0, 0));
        assert_eq!(play.counts(Op::CatalogReviewApply), (1, 1));
    }

    #[test]
    fn a_stale_check_cannot_save_the_attempt_while_the_next_check_waits() {
        let mut play = Play::new();
        let first = play.publish(7);
        play.directory();
        let mut opened = play.prepared(&first);
        let sent = play.press(&mut opened);
        let key = sent.key.clone();
        play.send(sent, first);
        play.until(|play| play.state() == AttemptState::Lost);

        let status = |play: &mut Play| {
            let current = play.origin();
            let held = Shown::quiet(&mut play.app.data.cloud_catalog);
            let (route, request) = held
                .reviews
                .attempts
                .check_status_on(&key, Some(&current))
                .unwrap();
            Sent {
                route,
                key: key.clone(),
                request,
            }
        };
        let delayed_old = play.routes.pause(false);
        let sent = status(&mut play);
        reviews::send(&mut play.app, sent);
        play.until(|play| play.counts(Op::CatalogReviewStatus) == (1, 1));
        let second = play.publish(8);
        assert_eq!(play.state(), AttemptState::Lost);
        play.directory();
        let delayed_new = play.routes.pause(false);
        let sent = status(&mut play);
        let origin = play.origin();
        reviews::send_approval(&mut play.app, sent, None, second, origin);
        play.until(|play| play.counts(Op::CatalogReviewStatus) == (2, 2));
        delayed_old.send(()).unwrap();
        play.until(|play| play.routes.0.lock().unwrap().completed == 3);
        play.step();
        assert_eq!(
            play.state(),
            AttemptState::Checking,
            "the first status reply belongs to a retired ticket"
        );
        delayed_new.send(()).unwrap();
        play.until(|play| play.state() == AttemptState::Lost);
        assert_eq!(play.counts(Op::CatalogReviewApply), (1, 1));
    }

    #[test]
    fn source_range_delegates_only_for_a_bound_current_approval_opening() {
        let mut play = Play::new();
        let pin = play.publish(7);
        let (_, mut asked) = play.open(1);
        let _opened = play.prepared(&pin);
        asked.request = wire::source(
            &"review".to_owned().try_into().unwrap(),
            &"script".to_owned().try_into().unwrap(),
            16_384,
        );
        reviews::ask(&mut play.app, 2, asked.clone());
        reviews::ask(&mut play.app, 1, asked.clone());
        play.until(|play| play.routes.0.lock().unwrap().completed == 2);
        assert_eq!(play.counts(Op::CatalogReviewSource), (1, 1));
        assert_eq!(play.opens(), vec![7, 7]);
        forget_provider(&mut play.app.data);
        reviews::ask(&mut play.app, 1, asked.clone());
        play.publish(8);
        reviews::ask(&mut play.app, 1, asked);
        play.step();
        assert_eq!(play.counts(Op::CatalogReviewSource), (1, 1));
        assert_eq!(play.opens(), vec![7, 7]);
    }

    #[test]
    fn a_delayed_source_range_needs_the_same_opening_and_inventory_on_resume() {
        for (closed, refreshed) in [(false, false), (true, false), (false, true)] {
            let mut play = Play::new();
            let pin = play.publish(7);
            let (_, mut asked) = play.open(1);
            let _opened = play.prepared(&pin);
            asked.request = wire::source(
                &"review".to_owned().try_into().unwrap(),
                &"script".to_owned().try_into().unwrap(),
                16_384,
            );
            let ticket = asked.ticket;
            let pause = play.routes.pause(false);
            reviews::ask(&mut play.app, 1, asked);
            play.until(|play| play.counts(Op::CatalogReviewSource) == (1, 1));
            forget_provider(&mut play.app.data);
            pause.send(()).unwrap();
            play.until(|play| play.routes.0.lock().unwrap().completed == 2);
            play.step();
            assert!(play.app.data.cloud_catalog.reviews.arrived.is_empty());

            if closed {
                Shown::quiet(&mut play.app.data.cloud_catalog)
                    .reviews
                    .retire_approval_opening(1);
            }
            if refreshed {
                let old = play.app.data.cloud_catalog.approval_read_stamp().unwrap();
                reads::installed_watch_for_test(&mut play.app);
                play.step();
                play.step();
                assert_ne!(
                    play.app.data.cloud_catalog.approval_read_stamp().unwrap(),
                    old
                );
            }
            assert_eq!(play.publish(7), pin);
            let arrivals = &play.app.data.cloud_catalog.reviews.arrived;
            if closed || refreshed {
                assert!(arrivals.is_empty());
            } else {
                let [reviews::Arrival::Script(answered, returned_ticket, reply)] =
                    arrivals.as_slice()
                else {
                    panic!("the still-current source range should answer its opening once");
                };
                assert_eq!(answered.opening, 1);
                assert_eq!(*returned_ticket, ticket);
                assert!(
                    matches!(reply.as_ref(), wire::Reply::Read(chunk) if chunk.offset == 16_384 && chunk.bytes == b"hey")
                );
            }
            assert_eq!(play.counts(Op::CatalogReviewSource), (1, 1));
            assert_eq!(play.opens(), vec![7, 7]);
        }
    }

    #[test]
    fn a_get_that_answers_during_a_pause_keeps_its_ticket_until_the_pin_returns() {
        let mut play = Play::new();
        let pin = play.publish(7);
        let (_, mut asked) = play.open(1);
        let _opened = play.prepared(&pin);
        asked.request = wire::get(&"review".to_owned().try_into().unwrap());
        let ticket = asked.ticket;
        let pause = play.routes.pause(false);
        reviews::ask(&mut play.app, 1, asked);
        play.until(|play| play.counts(Op::CatalogReviewGet) == (1, 1));
        forget_provider(&mut play.app.data);
        pause.send(()).unwrap();
        play.until(|play| play.routes.0.lock().unwrap().completed == 2);
        play.step();
        assert!(play.app.data.cloud_catalog.reviews.arrived.is_empty());
        assert_eq!(play.publish(7), pin);
        let [reviews::Arrival::Review(answered, returned_ticket, reply)] =
            play.app.data.cloud_catalog.reviews.arrived.as_slice()
        else {
            panic!("the still-current get should answer its opening once");
        };
        assert_eq!(answered.opening, 1);
        assert_eq!(*returned_ticket, ticket);
        assert!(matches!(reply.as_ref(), wire::Reply::Read(_)));
        assert_eq!(play.counts(Op::CatalogReviewGet), (1, 1));
        assert_eq!(play.opens(), vec![7, 7]);
    }

    #[test]
    fn a_daemon_without_pinned_routes_never_receives_an_unpinned_prepare() {
        let mut play = Play::new();
        let pin = play.publish(7);
        let (_, asked) = play.open(1);
        play.routes.0.lock().unwrap().not_sent = Some(NotSentCause::RouteTargetPinUnsupported);
        reviews::ask_approval(&mut play.app, 1, asked, pin);
        play.until(|play| {
            play.app.data.cloud_catalog.approval_pin() == ApprovalPinState::OlderService
        });
        assert_eq!(play.opens(), vec![7]);
        assert_eq!(play.counts(Op::CatalogReviewPrepare), (0, 0));
    }

    #[test]
    fn opening_and_queued_notices_covered_by_a_list_need_no_new_read() {
        assert!(!newer(7, 7));
        assert!(newer(10, 7));
        assert!(!newer(11, 12));
        assert!(newer(13, 12));
        assert!(newer(0, u64::MAX));
        assert!(!newer(u64::MAX, 0));
    }

    #[test]
    fn identity_read_wakes_when_fonsos_and_projects_returns_on_the_same_connection() {
        let names = |ready: bool, other: bool| {
            let list = serde_json::from_value(serde_json::json!({
                "generation": 3,
                "modules": [
                    {"module_id": "entorhinal", "nonce_verified": true, "state": "running",
                     "ready": ready, "roles": [], "control_ops": []},
                    {"module_id": "prefrontal", "nonce_verified": true, "state": "running",
                     "ready": other, "roles": [], "control_ops": []}
                ]
            }))
            .unwrap();
            ModuleNames::from_catalog(&list)
        };
        let mut data = Data::new(alfonso_core::wire::Link::Connecting);
        let (lookup, _) = mpsc::unbounded_channel();
        let (refresh, mut reads) = mpsc::unbounded_channel();
        data.owners.connect(lookup, refresh);
        data.restored_catalog(1, names(false, false), false);
        data.apply_fleet_identity(alfonso_core::wire::fleet::IdentityUpdate::Failed(
            "not running".into(),
        ));
        data.restored_catalog(1, names(false, true), false);
        data.restored_catalog(2, names(true, true), false);
        assert!(reads.try_recv().is_err(), "unrelated or stale catalog");
        data.restored_catalog(1, names(true, true), false);
        assert!(
            reads.try_recv().is_ok(),
            "the failed identity read is still asleep"
        );
        data.restored_catalog(1, names(true, true), false);
        data.restored_catalog(1, names(true, false), false);
        assert!(reads.try_recv().is_err(), "only once per recovery");
    }

    #[test]
    fn a_late_opening_list_cannot_reconnect_a_dropped_client() {
        use alfonso_core::wire::Link;
        let names = || {
            ModuleNames::from_catalog(
                &serde_json::from_value(serde_json::json!({
                    "generation": 1, "modules": []
                }))
                .unwrap(),
            )
        };
        let mut data = Data::new(Link::Connecting);
        data.restored_catalog(0, names(), true);
        assert_eq!(data.sign_ins_transport_epoch, None);
        connection::connection_changed(&mut data, ConnectionState::Dropped);
        data.restored_catalog(1, names(), true);
        assert_eq!(data.sign_ins_transport_epoch, Some(0));
        assert_eq!(*data.app_confirm_advertised, None);
        connection::connection_changed(&mut data, ConnectionState::Restored { epoch: 2 });
        data.restored_catalog(1, names(), true);
        assert_eq!(*data.app_confirm_advertised, None);
        data.restored_catalog(2, names(), false);
        assert_eq!(data.sign_ins_transport_epoch, Some(2));
        assert_eq!(*data.app_confirm_advertised, Some(false));
    }

    #[test]
    fn local_command_hints_revert_to_a_check_until_the_current_service_opts_in() {
        use alfonso_core::wire::Link;
        let names = |verified: bool| {
            let list = serde_json::from_value(serde_json::json!({
                "generation": 3,
                "modules": [{"module_id": "cingulate", "nonce_verified": verified, "ready":true,
                    "roles":[], "control_ops":[], "capabilities":{
                        "provides":["sandbox-escape-card-presence/v1"],
                        "requires":[], "must_never_reach":[]
                    }}]
            }))
            .unwrap();
            ModuleNames::from_catalog(&list)
        };
        let mut data = Data::new(Link::Connecting);
        data.restored_catalog(1, names(false), false);
        assert!(!data.module_names.command_card_presence());
        data.restored_catalog(1, names(true), false);
        assert!(data.module_names.command_card_presence());
        forget_provider(&mut data);
        assert!(!data.module_names.command_card_presence());
        data.restored_catalog(1, names(true), false);
        assert!(data.module_names.command_card_presence());
        connection::connection_changed(&mut data, ConnectionState::Dropped);
        assert!(!data.module_names.command_card_presence());
        connection::connection_changed(&mut data, ConnectionState::Restored { epoch: 2 });
        data.restored_catalog(1, names(true), false);
        assert!(!data.module_names.command_card_presence());
        data.restored_catalog(2, names(true), false);
        assert!(data.module_names.command_card_presence());
    }

    #[test]
    fn a_catalog_advance_pauses_routing_without_a_disconnect_or_a_name_change() {
        use alfonso_core::wire::Link;
        let names = |module: &str| {
            let list = serde_json::from_value(serde_json::json!({
                "generation": 8,
                "modules": [{
                    "module_id":module, "nonce_verified":true, "ready":true,
                    "display_name":"AI Model Routing", "roles":[], "control_ops":[],
                    "capabilities":{"provides":["routing/v1"],"requires":[],"must_never_reach":[]}
                }]
            }))
            .unwrap();
            ModuleNames::from_catalog(&list)
        };
        let mut data = Data::new(Link::Connecting);
        data.restored_catalog(1, names("first"), true);
        assert_eq!(data.module_names.routing(), Some("first"));
        forget_provider(&mut data);
        assert_eq!(data.module_names.routing(), None);
        assert!(data.module_names.declares_routing("first"));
        assert_eq!(data.module_names.name("first"), "AI Model Routing");
        assert_eq!(*data.app_confirm_advertised, Some(true));
        let before = Shown::version(&data.module_names);
        forget_provider(&mut data);
        assert_eq!(Shown::version(&data.module_names), before);
        data.restored_catalog(1, names("second"), true);
        assert_eq!(data.module_names.routing(), Some("second"));
        assert!(!data.module_names.declares_routing("first"));
    }

    /// Whether a review may ask one question for several plugins is known
    /// from the list of the connection in use, stands while that list is read
    /// again, and is forgotten with the connection.
    #[test]
    fn shared_review_lists_stand_until_another_list_or_connection() {
        use alfonso_core::wire::Link;
        let read = |data: &mut Data, epoch: u64, provides: &[&str]| {
            let list: CatalogList = serde_json::from_value(serde_json::json!({
                "generation": 8,
                "modules": [{
                    "module_id": "entorhinal", "nonce_verified": true, "ready": true,
                    "roles": [], "control_ops": [],
                    "capabilities": {"provides": provides, "requires": [], "must_never_reach": []}
                }]
            }))
            .unwrap();
            let report = Report::advance(&Arc::default());
            data.listed(epoch, &list, approval_listing(&list), report);
        };
        let shared = |data: &Data| Shown::peek(&data.cloud_catalog).shared_lists;
        let feature = ["catalog-review-picks-packages/v1"];
        let mut data = Data::new(Link::Connecting);
        assert!(!shared(&data), "not read yet");
        read(&mut data, 1, &feature);
        assert!(shared(&data));
        forget_provider(&mut data);
        assert!(shared(&data), "the list is read again");
        read(&mut data, 1, &[]);
        assert!(!shared(&data), "the service that runs now can't");
        read(&mut data, 1, &feature);
        connection::connection_changed(&mut data, ConnectionState::Dropped);
        connection::connection_changed(&mut data, ConnectionState::Restored { epoch: 2 });
        assert!(!shared(&data), "said by the service behind the last one");
    }

    /// Add key… in Flows rests on this: what the vault can do is known from
    /// the first list read on the connection in use, stands while the list
    /// is read again, and is worth nothing on another connection.
    #[test]
    fn what_the_vault_can_do_stands_until_another_list_or_connection() {
        use alfonso_core::wire::Link;
        let read = |data: &mut Data, epoch: u64, provides: &[&str]| {
            let list: CatalogList = serde_json::from_value(serde_json::json!({
                "generation": 8,
                "modules": [{
                    "module_id": "claustrum", "nonce_verified": true, "ready": true,
                    "roles": [], "control_ops": [],
                    "capabilities": {"provides": provides, "requires": [], "must_never_reach": []}
                }]
            }))
            .unwrap();
            let report = Report::advance(&Arc::default());
            data.listed(epoch, &list, approval_listing(&list), report);
        };
        let binds = |data: &Data, link| data.local_vault.binds_connect_refs(Some(link));
        let binding = ["connect-ref-bound/v1"];
        let mut data = Data::new(Link::Connecting);
        assert!(!binds(&data, 1), "not read yet");
        read(&mut data, 1, &binding);
        assert!(binds(&data, 1));
        forget_provider(&mut data);
        assert!(binds(&data, 1), "the list is read again");
        read(&mut data, 1, &[]);
        assert!(!binds(&data, 1), "the vault that runs now can't");
        read(&mut data, 1, &binding);
        connection::connection_changed(&mut data, ConnectionState::Dropped);
        connection::connection_changed(&mut data, ConnectionState::Restored { epoch: 2 });
        assert!(!binds(&data, 2), "said by the vault behind the last one");
        read(&mut data, 1, &binding);
        assert!(!binds(&data, 2), "a list that came late from it");
        read(&mut data, 2, &binding);
        assert!(binds(&data, 2));
    }
}
