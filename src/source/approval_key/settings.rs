//! Approving a change of settings from this computer: the one state every
//! window shares for it, the check of the person that signs an approval,
//! and the one call that sends it. Core's rules
//! (`alfonso_core::settings_card_approval`) decide each step; the ask
//! dialog takes what comes back (`panes::ask_dialog::settings_card`).

use std::sync::Arc;

use alfonso_core::approval_registration::first_allow::SetupRun;
use alfonso_core::approval_registration::{LiveRoute, LiveRoutes, LocalAction};
use alfonso_core::settings_card_approval::{
    Accepted, Current, Origin, Paired, Rules, SigningJob, SigningResult,
};
use alfonso_core::wire::conn::Conn;
use alfonso_core::wire::consent::{
    AnswerDelivery, AnswerRequest, Features, answer_delivery, read_card_again,
};
use alfonso_core::wire::{call_options, health::ModuleNames, withheld};
use subc_client_rs::{CallError, SubcConsumer};
use tokio::sync::watch;

use super::{ApprovalKeys, Live, Planned, store};
use crate::shown::Shown;
use crate::source::{ApprovalReply, Data};
use crate::state::WindowId;

/// What the app holds of settings approvals made on this computer.
#[derive(Default)]
pub(crate) struct Settings {
    rules: Rules,
    /// What this computer's approvals watch should declare. It can change
    /// without reopening the daemon connection.
    asks: Option<watch::Sender<Features>>,
    shared_choices: Shown<Features>,
    listed_revision: Shown<u64>,
    #[cfg(test)]
    test_account: bool,
    /// What came back, for the ask dialog's next poll.
    returned: Vec<Returned>,
    /// A card opened and this computer's registration is to be read again.
    reread: bool,
    /// Where a picture's card stands. Its window can approve nothing, so
    /// the rules would only ever say that the phone must.
    pub(crate) scene: Option<alfonso_core::panes::approval_key::CardStage>,
    pub(crate) scene_accepted: Option<Accepted>,
}

/// One step that ended away from the window.
pub(crate) enum Returned {
    /// The check of the person ended for the press made on `card` in dialog
    /// opening `opening` of `window`.
    Signed {
        result: Box<SigningResult>,
        card: String,
        window: WindowId,
        opening: u64,
    },
    /// The signed answer never left this computer's hands.
    NeverLeft(Arc<AnswerRequest>),
}

impl Settings {
    pub(crate) fn accepted(&self) -> impl Iterator<Item = &Accepted> {
        self.scene_accepted.iter().chain(self.rules.accepted())
    }

    fn ask_for_cards(&self, names: &ModuleNames) {
        // While the declaration isn't known the list stays as it is asked
        // for, so a service restarting beside Approvals takes no card away.
        if let (Some(asks), Some(on)) = (&self.asks, names.settings_approval()) {
            asks.send_if_modified(|asked| std::mem::replace(&mut asked.settings, on) != on);
        }
    }

    /// What the local watch and any other read of its list declare.
    pub(crate) fn features(&self) -> Features {
        Features {
            settings: self
                .asks
                .as_ref()
                .is_some_and(|asks| asks.borrow().settings),
            ..*self.shared_choices
        }
    }

    pub(crate) fn observe_shared_choices(&mut self, option_grants: bool) {
        if self.shared_choices.option_grants == option_grants {
            return;
        }
        self.publish_features(Features {
            option_grants,
            ..*self.shared_choices
        });
    }

    fn observe_recovery(&mut self, recovery_epoch: Option<u64>) {
        if self.shared_choices.recovery_epoch == recovery_epoch {
            return;
        }
        self.publish_features(Features {
            recovery_epoch,
            ..*self.shared_choices
        });
    }

    fn publish_features(&mut self, features: Features) {
        let revision = self.shared_choices.revision + 1;
        *self.shared_choices = Features {
            revision,
            ..features
        };
        if let Some(asks) = &self.asks {
            asks.send_modify(|asked| {
                *asked = Features {
                    settings: asked.settings,
                    ..*self.shared_choices
                };
            });
        }
    }

    pub(in crate::source) fn accepts_list(&mut self, requested: Features, full: bool) -> bool {
        if requested.revision != self.shared_choices.revision {
            return false;
        }
        if full && *self.listed_revision != requested.revision {
            *self.listed_revision = requested.revision;
        }
        *self.listed_revision == requested.revision
    }

    pub(crate) fn current_list(&self) -> bool {
        *self.listed_revision == self.shared_choices.revision
    }

    #[cfg(test)]
    pub(crate) fn test_account(&mut self, in_account: bool) {
        self.test_account = true;
        self.observe_shared_choices(in_account);
        *self.listed_revision = self.shared_choices.revision;
    }

    #[cfg(test)]
    pub(crate) fn test_account_held(&self) -> bool {
        self.test_account
    }
}

fn registry<'a>(data: &'a Data, id: &str) -> Option<&'a alfonso_core::wire::projects::Listing> {
    match data.approvals.computer_of(id) {
        None => data.projects.registry.as_ref(),
        Some(computer) => crate::source::project_computers::for_settings(data, computer),
    }
}

/// A project's name from the filing computer's registry.
pub(crate) fn project_name(data: &Data, card: &str, project: &str) -> Option<String> {
    registry(data, card)
        .and_then(|list| list.project(project))
        .map(|row| row.name.trim())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
}

/// A workspace's name from the same registry.
pub(crate) fn workspace_name(data: &Data, card: &str, workspace: &str) -> Option<String> {
    registry(data, card)
        .and_then(|list| list.workspace(workspace))
        .map(|row| row.name.trim())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
}

impl Data {
    /// The approvals watch started, and follows `asks`.
    pub(in crate::source) fn settings_cards_follow(&mut self, asks: watch::Sender<Features>) {
        asks.send_replace(self.approval_keys.settings.features());
        self.approval_keys.settings.asks = Some(asks);
        self.settings_cards_declared();
    }

    /// Whether this app can offer permissions that count across computers.
    pub(crate) fn signs_shared_permissions(&self) -> bool {
        self.approval_keys.settings.features().option_grants
    }

    /// Closing the channel ends `consent::watch_here` even during a retry
    /// pause. The watch owns a connection that outlives the app's right to
    /// use it. Other computers have their own watches.
    pub(in crate::source) fn stop_local_approval_watch(&mut self) {
        self.approval_keys.settings.asks = None;
    }

    /// The modules' declarations were read again.
    pub(in crate::source) fn settings_cards_declared(&mut self) {
        let epoch = self.sign_ins_transport_epoch.filter(|epoch| *epoch != 0);
        let recovery = epoch.filter(|_| self.local_vault.asks_to_give_recovery_key(epoch));
        let settings = &mut self.approval_keys.settings;
        settings.observe_recovery(recovery);
        settings.ask_for_cards(Shown::peek(&self.module_names));
    }

    pub(crate) fn approval_declarations(&self) -> Features {
        self.approval_keys.settings.features()
    }

    /// Reads what an approval of card `id` rests on at `now_ms`, for a draw.
    pub(crate) fn settings_card<T>(
        &self,
        id: &str,
        now_ms: i64,
        read: impl FnOnce(&Current<'_>, &Rules) -> T,
    ) -> T {
        let _ = self.approval_keys.seen();
        self.with_settings(id, true, now_ms, |current| {
            read(current, &self.approval_keys.settings.rules)
        })
    }

    /// Drawing, pressing and returning from the system prompt must agree on
    /// the computer, registration and project names, not just the card id.
    fn with_settings<T>(
        &self,
        id: &str,
        held: bool,
        now_ms: i64,
        run: impl FnOnce(&Current<'_>) -> T,
    ) -> T {
        let approvals = &self.approvals;
        let computer = approvals.computer_of(id);
        let registration = &self.approval_keys.registration;
        let paired = computer.and_then(|computer| {
            let route = super::fleet_allow::live_route(self, computer)?;
            Paired::from_watch(
                approvals,
                id,
                &route,
                registration,
                self.known_computer_name(computer)?,
            )
        });
        let origin = match computer {
            Some(_) => Origin::There(paired.as_ref()),
            None => Origin::Here,
        };
        let current = Current {
            card: approvals.cards.get(id).filter(|_| held),
            origin,
            epoch: self.sign_ins_transport_epoch,
            advertised: self.module_names.settings_approval(),
            registration,
            project_name: &|project| project_name(self, id, project),
            workspace_name: &|workspace| workspace_name(self, id, workspace),
            naming: computer.is_none() && self.projects.registry.is_none() && !self.projects.failed,
            now_ms: approvals.clock_of(id).their_time(now_ms),
        };
        run(&current)
    }

    /// [`Self::settings_card`] for a step that changes the rules, outside a
    /// draw. With `held` false the card counts as gone.
    pub(crate) fn settings_step<T>(
        &mut self,
        id: &str,
        held: bool,
        now_ms: i64,
        step: impl FnOnce(&Current<'_>, &mut Rules) -> T,
    ) -> T {
        let mut rules = std::mem::take(&mut self.approval_keys.settings.rules);
        let done = self.with_settings(id, held, now_ms, |current| step(current, &mut rules));
        self.approval_keys.settings.rules = rules;
        self.approval_keys.changed();
        done
    }

    pub(crate) fn settings_answered(&mut self, request: &AnswerRequest, now: i64, taken: bool) {
        self.approval_keys
            .settings
            .rules
            .answered(request, now, taken);
        self.approval_keys.changed();
    }
}

impl ApprovalKeys {
    pub(in crate::source) fn observe_settings_watch(
        &mut self,
        empty: bool,
        saw: impl Fn(&str) -> bool,
    ) {
        if self.settings.rules.observe_watch(empty, saw) {
            self.changed();
        }
    }

    /// Only a registration read over this link can support a signed answer.
    /// The ordinary device list need not have made such a read yet.
    pub(crate) fn paired_settings_opened(&mut self, computer: &str) {
        if !self.look_only && !self.rules_read_waiting(computer) {
            self.planned.push(Planned::ReadStatus(computer.to_owned()));
        }
    }

    /// A settings card of this computer opened: ask it once more, at the
    /// next poll, what it has registered. Connected Devices may have been
    /// updated since the last read and name this computer now. What was read
    /// before stands until the answer.
    pub(crate) fn settings_card_opened(&mut self) {
        self.settings.reread = !self.look_only;
    }

    /// That read, over the very connection the rules are bound to, so what
    /// permission reviews rest on stays read there too.
    pub(super) fn settings_reread(
        &mut self,
        routes: &dyn LiveRoutes,
    ) -> Option<(LiveRoute, LocalAction)> {
        std::mem::take(&mut self.settings.reread)
            .then(|| self.registration_changed(|rules| rules.read_local_status_on(routes)))
            .flatten()
    }

    /// The signer for one approval of a card titled `title`.
    pub(crate) fn settings_signer(
        &self,
        title: &str,
        computer: Option<&str>,
    ) -> Option<store::Signer> {
        store::Signer::for_settings(
            self.store.clone(),
            self.opener.clone(),
            self.system,
            self.daemon.clone(),
            title,
            computer,
        )
    }

    /// Plans the check and signature of one press.
    pub(crate) fn sign_settings(
        &mut self,
        job: SigningJob,
        signer: store::Signer,
        card: String,
        window: WindowId,
        opening: u64,
    ) {
        self.planned.push(Planned::SettingsSign {
            job: Box::new(job),
            signer,
            card,
            window,
            opening,
        });
        self.changed();
    }

    /// What came back since the last poll.
    pub(crate) fn settings_returned(&mut self) -> Vec<Returned> {
        std::mem::take(&mut self.settings.returned)
    }
}

impl Live {
    pub(super) fn settings_sign(
        &self,
        job: SigningJob,
        signer: store::Signer,
        card: String,
        window: WindowId,
        opening: u64,
    ) {
        let out = self.out.clone();
        self.runtime.spawn_blocking(move || {
            let result = Box::new(job.run(&signer));
            out.change(move |data| {
                data.approval_keys.settings.returned.push(Returned::Signed {
                    result,
                    card,
                    window,
                    opening,
                });
            });
        });
    }

    /// Reads this computer's own list once more for card `id`, whose
    /// Approve set this computer's approvals up as `run` a moment ago, over
    /// the very connection that was set up on. False when that connection
    /// is already another one.
    pub(super) fn reread_settings_card(&self, data: &Data, id: &str, run: SetupRun) -> bool {
        let Some((epoch, consumer)) = self.shared_consumer(data) else {
            return false;
        };
        let (out, id) = (self.out.clone(), id.to_owned());
        let features = data.approval_keys.settings.features();
        self.runtime.spawn(async move {
            let conn = Conn::Here(consumer.clone());
            let mut read = read_card_again(&conn, &id, features).await;
            if consumer.current_epoch() != epoch {
                read = Err("this computer’s connection changed".into());
            }
            out.change(move |data| {
                let read = if data.approval_keys.settings.features().revision == features.revision {
                    read
                } else {
                    Err("this computer’s connection changed".into())
                };
                data.approval_keys.first_reread(run, read);
            });
        });
        true
    }

    /// Reuse the paired answer transport, including its cancellation on a
    /// change of link. Never send a paired signature on the local connection.
    pub(crate) fn send_paired_settings(
        &self,
        data: &mut Data,
        request: Arc<AnswerRequest>,
        there: &Paired,
    ) -> bool {
        let computer = there.computer();
        if !data.approvals.held_on(request.id(), Some(computer))
            || !super::fleet_allow::live_route(data, computer)
                .is_some_and(|route| there.matches(&route))
        {
            return false;
        }
        self.send_approval(data, request)
    }

    /// Sends a signed approval once, over the very connection to this
    /// computer its registration was read on. False when that connection is
    /// already another one, and nothing left.
    pub(crate) fn send_settings_approval(&self, data: &Data, request: Arc<AnswerRequest>) -> bool {
        if !data.approvals.held_on(request.id(), None) {
            return false;
        }
        let Some((epoch, consumer)) = self.shared_consumer(data) else {
            return false;
        };
        let out = self.out.clone();
        let features = data.approval_declarations();
        self.runtime.spawn(async move {
            let sent = request.clone();
            let sent = tokio::spawn(async move {
                let (target, identity, body) = sent.route_parts();
                let body = features.answer_body(&Conn::Here(consumer.clone()), &body);
                send_once(&consumer, epoch, (target, identity, body)).await
            })
            .await
            .unwrap_or_else(|error| Ok(Err(CallError::OutcomeUnknown(error.into()))));
            out.change(move |data| match sent {
                Err(error) => {
                    alfonso_core::log_line!("settings approval: it didn't leave: {error}");
                    data.approval_keys
                        .settings
                        .returned
                        .push(Returned::NeverLeft(request));
                }
                Ok(reply) => {
                    let result: AnswerDelivery = answer_delivery(reply);
                    data.approval_replies
                        .push(ApprovalReply { request, result });
                }
            });
        });
        true
    }
}

/// The reply to a request in its `parts`, or why it never left. The client's managed call
/// can send a request again after a refused route or a reconnect; a request
/// on a route opened for it alone leaves at most once, and only over the
/// connection at `epoch`.
pub(super) async fn send_once(
    consumer: &SubcConsumer,
    epoch: u64,
    parts: alfonso_core::wire::Request,
) -> Result<Result<Vec<u8>, CallError>, CallError> {
    let moved = || withheld("this computer’s connection changed");
    if consumer.current_epoch() != epoch {
        return Err(moved());
    }
    let (target, identity, body) = parts;
    let options = call_options();
    let route = consumer
        .open_route(target, identity, options.clone())
        .await?;
    if consumer.current_epoch() != epoch {
        return Err(moved());
    }
    match consumer.request(&route, body, options).await {
        Err(CallError::StaleRouteHandle(_)) => Err(moved()),
        reply => Ok(reply),
    }
}

#[cfg(test)]
impl Data {
    /// Runs the planned check and signature on the key store in memory, as
    /// the computer would, leaving the result for the next poll.
    pub(crate) fn test_settings_sign(&mut self) {
        let keys = &mut self.approval_keys;
        let at = keys
            .planned
            .iter()
            .position(|work| matches!(work, Planned::SettingsSign { .. }))
            .expect("a planned settings signature");
        let Planned::SettingsSign {
            job,
            signer,
            card,
            window,
            opening,
        } = keys.planned.remove(at)
        else {
            unreachable!()
        };
        keys.settings.returned.push(Returned::Signed {
            result: Box::new(job.run(&signer)),
            card,
            window,
            opening,
        });
    }
}
