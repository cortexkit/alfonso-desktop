//! Answering a paired computer's approvals from this computer: setting this
//! computer up for it (Connected Devices on this computer, then the other
//! computer's vault), turning that off, the presence requests the other
//! computer sends, and Allow on its vault access cards.
//!
//! Core's rules decide every step (`approval_registration`,
//! `presence_approval`, `vault_card_approval`) and each write's gate
//! operation; this file runs the calls they plan over the link each names,
//! runs the key store's work off the window's thread, and hands each answer
//! back to the rules. Nothing here sends again by itself.
//!
//! Each paired computer is asked once per link what it holds for this
//! desktop (`consent_key_status`, a read), which also gives the pairing's
//! facts. A computer that holds a key for it gets one presence watch, whose
//! end is checked and which opens again after a growing pause. The key
//! store is opened on first need: when a screen in sight must say whether
//! this computer is set up, at the first set-up, or when a request arrives;
//! never at start.

mod after_pairing;
pub(crate) mod card_demand;
pub(crate) mod filing;
pub(crate) mod first_allow;
pub(crate) mod fleet_allow;
mod fleet_ready;
pub(crate) mod grant;
mod here;
mod here_vault;
pub(crate) mod keyboard;
pub(crate) mod lasting;
mod lasting_ready;
mod live_routes;
pub(crate) mod local_setup;
pub(crate) mod operator_local;
pub(crate) mod owner;
pub(crate) mod permission_page;
pub(crate) mod presence_ui;
pub(crate) mod presses;
pub(crate) mod recovery_transfer;
pub(crate) mod renewal;
pub(crate) mod second_key;
pub(crate) mod settings;
pub(crate) mod store;
pub(crate) mod vault;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use alfonso_core::approval_registration::{
    Action, Busy, Cleanup, ConnectedDevices, Failure, KeyAction, KeyFailure, KeyKind, Keys,
    LocalAction, LocalNote, LocalState, LocalTarget, MadeKey, Pairing, PairingStamp, Permission,
    PermissionNote, Rules as Registration, Slot, Ticket, Vault,
};
use alfonso_core::operator_review::ReceiptClock;
use alfonso_core::panes::approval_key::{Facts, Here, KeyState, Permit, Remote, System};
use alfonso_core::panes::details_dialog::remote_actions::Approval;
use alfonso_core::presence_approval as presence;
use alfonso_core::vault_card_approval as vault_cards;
use alfonso_core::wire::conn::{CancelWrite, Conn, PresenceReplyRoute, Write};
use alfonso_core::wire::consent::served_time::Clock;
use alfonso_core::wire::paired_approval::registration::{
    ConfirmRefusal, PhoneKeysRefusal, RemoveRefusal, StatusObservation, StatusRefusal, StatusReply,
    consent_key_status, decode_confirm, decode_phone_keys, decode_remove,
    decode_status_observation,
};
use alfonso_core::wire::paired_approval::{PairingFacts, Plan, ReplyError};
use alfonso_core::wire::{Op, call_options, maybe_sent};
use subc_client_rs::{CallError, SubscribeOptions};
use tokio::task::AbortHandle;

use super::{Data, Live};
use crate::shown::Shown;
use crate::source::desktop_account::AccountKey;

pub(crate) use presence_ui::Request;

fn filing_now(clock: Clock, local_now: i64) -> u64 {
    clock.their_time(local_now).max(0) as u64
}

/// The first pause before a presence watch that ended opens again.
const FIRST_PAUSE: Duration = Duration::from_secs(2);
const LONGEST_PAUSE: Duration = Duration::from_secs(60);

/// Separate the redraw signals so a ticking countdown doesn't invalidate
/// the Computers page or the list of pending approvals, and an answer to a
/// permission review redraws only that review.
#[derive(Default)]
pub struct ApprovalCells {
    seen: Shown<u64>,
    pub(crate) waiting: Shown<Vec<alfonso_core::panes::approvals_panel::PresenceRow>>,
    pub(crate) clock: Shown<i64>,
    /// What each window's permission review draws for answering, by the
    /// window's number.
    pub(crate) grant: Shown<BTreeMap<u64, grant::Drawn>>,
}

#[cfg(test)]
impl ApprovalCells {
    pub(crate) fn cell_versions(
        &self,
        touch: bool,
    ) -> impl IntoIterator<Item = crate::shown_fields::CellVersion> {
        crate::shown_fields::snapshot!(ApprovalCells, self, touch, seen, waiting, clock, grant)
    }
}

/// Everything this computer knows of answering its paired computers'
/// approvals. Screens read it through [`ApprovalKeys::view`] and
/// [`ApprovalKeys::seen`], which a change writes.
pub(crate) struct ApprovalKeys {
    pub(crate) recovery_transfers: recovery_transfer::Transfers,
    pub(crate) cells: ApprovalCells,
    pub(crate) registration: Registration,
    pub(crate) shared_reviews: crate::source::settings_reads::shared::Registrations,
    /// Connection whose description answered, even when it gave no machine id.
    described_epoch: Option<u64>,
    pub(crate) presence: presence::Rules,
    /// Full reviews seen since the window last checked waiting presses, even
    /// if a later frame withdrew the review before the window could see it.
    review_arrivals: Vec<alfonso_core::gate::PresenceFacts>,
    local_reviews: Option<operator_local::Published>,
    /// What the windows' full review dialogs answer through: the app's one
    /// system check, each press's handoff, and the reviews the person
    /// closed. Only tests open a full review yet.
    full_reviews: presence_ui::review_gate::Desk,
    dismissal_dir: Option<std::path::PathBuf>,
    dismissals: crate::snapshot_writer::Writes,
    pub(crate) vault_cards: vault_cards::Rules,
    /// Approvals of this computer's own settings.
    pub(crate) settings: settings::Settings,
    /// The presses that sign the permissions of approval cards.
    pub(crate) lasting: lasting::Lasting,
    /// The second key, with which a press alone gives an everyday permission.
    pub(crate) second: second_key::SecondKey,
    /// What came back for the Permissions page's dialogs that confirm and
    /// lift.
    page_returned: Vec<permission_page::Returned>,
    pub(crate) store: store::Store,
    pub(crate) opener: store::Opener,
    /// Taken by each change to the key store for as long as it runs.
    changes: StoreChanges,
    /// Cleanup dispatched to the store worker. Dropping the job or its
    /// queued answer stops it blocking new card reads.
    cleanup_out: Weak<()>,
    /// What the key store held when last looked at.
    key: KeyState,
    /// The approval key's fingerprint, in hex, once the store was looked at.
    approval_fingerprint: Option<String>,
    /// The store was looked at, or is being looked at now.
    looked: bool,
    /// One background look may be outstanding, including its queued reply.
    look_out: Weak<()>,
    #[cfg(test)]
    looks_started: usize,
    pub(crate) system: System,
    computers: BTreeMap<String, Computer>,
    planned: Vec<Planned>,
    /// The presence requests the screens show, by computer and request id.
    pub(crate) requests: BTreeMap<(String, String), Request>,
    /// This desktop's account key, which Connected Devices registers the
    /// approval key under: the last one the account gave, until it says this
    /// desktop isn't joined or gives another.
    device_key: Option<[u8; 32]>,
    /// Whether the account said which key this desktop has at the last poll.
    /// While it couldn't, the key kept from before binds no read.
    device_read: bool,
    /// The account key a test's stand-in pairing was made with, which the
    /// poll takes as the account's own while the test's account gives none.
    #[cfg(test)]
    device_for_test: Option<[u8; 32]>,
    /// The daemon's check, where this system leaves the check to the app.
    pub(crate) daemon: Option<store::DaemonCheck>,
    /// No call leaves: a picture or a window a script drives.
    pub(crate) look_only: bool,
    /// Let a window test take the planned calls and supply their replies.
    /// Unlike a look-only window, its card can own a setup attempt.
    #[cfg(test)]
    pub(crate) manual_replies: bool,
    /// The paired computer and card whose Approve press waits for that
    /// computer's presence request, so only that card shows the wait.
    pub(crate) pressed: Option<(String, String)>,
    /// The presses a closed window left unanswered: none can let a request
    /// through, but each makes another press on its pairing ambiguous until
    /// it is over.
    pub(crate) orphans: Vec<alfonso_core::gate::Unanswered>,
    /// The cards a paired computer's own list said left it since the last
    /// poll, each by that computer and the card's id: proof that a press on
    /// one waits for nothing more.
    pub(crate) cards_left: Vec<(String, String)>,
    /// What a paired vault card says about its last Allow that the vault
    /// card rules don't hold, by card id: it wasn't sent.
    pub(crate) vault_notes: BTreeMap<String, String>,
    /// The connection to this computer's own Connected Devices the rules
    /// were last told of: this computer as the inventory names it, and the
    /// connection's epoch.
    here_target: Option<LocalTarget>,
    /// What this computer's vault heard about the key, and over which
    /// connection.
    vault_told: Option<here_vault::Told>,
    /// How often this computer's own status was read again since the read
    /// that failed, and when that was last, in the app's clock.
    here_retry: Option<(usize, i64)>,
    /// The consumer this computer's reads are bound to, and their answers.
    bound: live_routes::Bound,
    /// The lifetime of the agreeing local route, including while its dialog
    /// is hidden. Visits hold this weakly so they cannot extend its lifetime.
    here_visit: Option<std::rc::Rc<()>>,
    /// The span during which the account has been able to name its key.
    device_visit: Option<std::rc::Rc<()>>,
    local_card_read: Option<Ticket>,
    /// One pending list for this computer and each paired computer, shared by all windows.
    grant_lists: BTreeMap<Option<String>, card_demand::flight::Flight>,
    /// The grant answer rules every window's permission review answers
    /// through.
    grant: grant::Driver,
    /// Answers to the rules' reads bound to a paired computer's link, for
    /// the poll to settle.
    paired_answers: Vec<(Ticket, live_routes::PairedStatus)>,
    /// How many answers to this computer's status reads the window took.
    #[cfg(test)]
    local_answers: usize,
    /// Counts paired status answers taken by the poll, including stale ones.
    #[cfg(test)]
    paired_answers_taken: usize,
    /// Counts ordinary status answers, which arrive without a rules ticket.
    #[cfg(test)]
    background_answers_taken: usize,
    /// Stands in for this computer's connection in a test.
    #[cfg(test)]
    here_for_test: Option<Arc<dyn here::HereLink>>,
    /// Numbers each background status read, so an answer to one that was
    /// set aside is known as such.
    reads: u64,
    /// The approval rows open in a Computers pane some window shows, by the
    /// row's id there, as the last poll found them. A row that opens reads
    /// its computer's status once.
    rows_shown: BTreeSet<String>,
    /// The seat that started each set-up under way, which alone may finish
    /// a typed confirmation it leads to.
    owners: owner::Owners,
    /// What a picture shows for this computer's own row instead of the
    /// rules' state.
    here_scene: Option<HereView>,
    /// What paired fleet cards' signed Allows read from here.
    fleet: fleet_allow::FleetAllows,
    /// The first Allow on this computer, which sets approvals up here, and
    /// whether the person turned approvals off here themselves.
    pub(crate) first: first_allow::FirstAllows,
    /// The shared settings to confirm with this computer's new key.
    renewal: renewal::Renewals,
    /// The key made for a pairing that takes the app along, until that
    /// pairing takes it: none inside when it couldn't be made.
    made_for_pairing: Option<Option<alfonso_core::approval_registration::ApprovalKey>>,
    /// A window test's stand-in for the daemon serves the vault as well.
    #[cfg(test)]
    pub(crate) vault_in_test: bool,
}

/// One paired computer, as this desktop knows it.
#[derive(Default)]
struct Computer {
    /// The link binding the poll last found for this computer.
    link: Option<u64>,
    /// The link whose initial read has been accounted for. A one-shot
    /// check counts even if it fails; only `replay` confirms fresh facts.
    read_for: Option<u64>,
    /// The background status read that is out, if one is.
    reading: Option<StatusRead>,
    /// A status read is wanted now, whatever the pause after a failed one:
    /// the row opened in sight, or a press there ended.
    wanted: bool,
    /// The read the registration rules made for a press or after a lost
    /// answer, while it may still be out; no background read goes with it.
    rules_read: Option<Ticket>,
    /// The status-only rules read shared by permission reviews, if any.
    card_read: Option<Ticket>,
    lasting_retry: Option<lasting_ready::Retry>,
    /// The link binding `last_status` was read over, while it may be applied
    /// to the rules again when the key store is looked at or the account key
    /// changes. A write planned since, a failed read since or another link
    /// makes it obsolete, so it can't restore what those made unknown.
    replay: Option<u64>,
    /// When a failed background read may go again, and the pause after
    /// that, so a read that failed on a working link is tried again rather
    /// than waiting for the link to change.
    status_retry: Option<(i64, Duration)>,
    /// How many calls the registration rules have planned for this
    /// computer. A status read sent before the latest one may describe the
    /// state before it, so its reply is set aside and the read made again.
    writes: u64,
    /// What Connected Devices last said it holds for this desktop, which
    /// also names the pairing; none until read.
    last_status: Option<StatusReply>,
    typed_expired: bool,
    watch: Option<PresenceRun>,
    /// When the presence watch may open again, and the pause after that.
    reopen: Option<(i64, Duration)>,
    /// What a picture shows instead of the rules' state.
    scene: Option<View>,
    /// The link the poll last found for this computer, held weakly: what
    /// tells a link replaced under the same binding number from the one
    /// before it.
    seen: Option<live_routes::SeenLink>,
    /// Moves each time this computer's link goes, changes or is seen lost,
    /// and each time this desktop's account key goes, so a read bound to
    /// the link before can't settle after.
    losses: u64,
    /// The link losses and pairing last checked for retiring grant evidence.
    grant_losses: u64,
    grant_pairing: Option<PairingStamp>,
    /// The rules' status read bound to this computer's link, from when it is
    /// issued until its answer is settled or it is set aside.
    bound: Option<live_routes::PairedRead>,
}

struct PresenceRun {
    visit: Arc<()>,
    link: u64,
    task: AbortHandle,
    started: i64,
    ready: bool,
    // The attempted parameters confer no authority. The first notice names
    // the mode that actually opened, after any refusals and fallback.
    watch: Option<presence::Watch>,
}

impl PresenceRun {
    fn may_carry_reviews(&self) -> bool {
        self.watch
            .as_ref()
            .map_or(self.ready, |watch| watch.mode().reviews())
    }
}

impl Computer {
    /// A read of this computer failed at `now`: the next one waits a pause,
    /// longer after each failure in a row. Gives the pause.
    fn pause_after_failure(&mut self, now: i64) -> Duration {
        let pause = self
            .status_retry
            .map_or(FIRST_PAUSE, |(_, pause)| (pause * 2).min(LONGEST_PAUSE));
        self.status_retry = Some((now + pause.as_millis() as i64, pause));
        pause
    }
}

/// One background status read that is out: its number, the link binding it
/// went over, and how many calls the rules had planned for the computer
/// when it went.
#[derive(Clone, Copy)]
struct StatusRead {
    number: u64,
    link: u64,
    writes: u64,
}

/// Work the rules planned, run by the poll, which has the connection.
enum Planned {
    Run(Action),
    /// A step for this computer's own registration.
    Local(LocalAction),
    Look,
    /// Make the approval key a "They match" allowed, if there is none.
    MakeForPairing,
    Sign {
        job: presence::SigningJob<store::Signer>,
        unsigned: Arc<Mutex<Option<store::Unsigned>>>,
        key: (String, String),
    },
    /// An answer to a presence request, with the computer link generation
    /// of the watch that delivered the request: the answer goes over that
    /// link only, none when no watch was open.
    Answer(Plan, presence::Receipt, (String, String), Option<u64>),
    /// Delete both keys, once nothing is known to use them.
    DeleteKeys(Cleanup),
    /// Read again what a computer holds, after a write whose answer was lost.
    ReadStatus(String),
    /// Draw again after a pause, when a watch may open again.
    WakeIn(Duration),
    /// Sign a paired vault card's envelope after this computer's check.
    /// `link` is the computer link generation of the card's computer when
    /// Allow was pressed (none if it had no link then): the grant and the
    /// choice that follow go over that link only.
    VaultSign {
        job: vault_cards::SigningJob,
        signer: store::Signer,
        card: String,
        link: Option<u64>,
    },
    /// Send the signed envelope to that computer's vault, over the link
    /// Allow was pressed over.
    VaultSend(vault_cards::VaultRequest, String, Option<u64>),
    /// Record the card's choice there, once the vault has granted it, over
    /// the link Allow was pressed over.
    Choice(vault_cards::ChoiceIntent, Option<u64>),
    /// Sign what the Permissions page's dialog showed, after this computer's
    /// check, for the dialog opening that pressed.
    PageSign {
        job: Box<alfonso_core::permission_sign::SigningJob>,
        signer: store::Signer,
        opening: permission_page::Opening,
    },
    /// Sign the permissions that a card's answer or ticks give, after this
    /// computer's check, for the opening that pressed.
    LastingSign {
        job: Box<alfonso_core::permission_sign::SigningJob>,
        signer: store::Signer,
        asker: lasting::Asker,
    },
    /// Sign the statement about the second key, after a question of its own.
    SecondSign {
        job: Box<alfonso_core::second_key::StatementJob>,
        signer: store::Signer,
    },
    /// Sign the approval of a settings card on this computer's own list,
    /// after this computer's check, for the dialog opening that pressed.
    SettingsSign {
        job: Box<alfonso_core::settings_card_approval::SigningJob>,
        signer: store::Signer,
        card: String,
        window: crate::state::WindowId,
        opening: u64,
    },
}

/// What one paired computer's screens draw from, owned, so a picture can
/// stand one in.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct View {
    pub(crate) key: KeyState,
    /// This app's own fingerprint, as the paired computer last named it.
    pub(crate) app: Option<String>,
    pub(crate) remote: Remote,
    pub(crate) devices: Option<ConnectedDevices>,
    pub(crate) vault: Option<Vault>,
    pub(crate) busy: Option<Busy>,
    pub(crate) setup_failure: Option<KeyFailure>,
    pub(crate) turn_off_failure: Option<Failure<RemoveRefusal>>,
    pub(crate) typed: Option<String>,
    pub(crate) typed_expired: bool,
    /// What permission approvals there rely on; none before the computer is
    /// paired here, which reads as the first read still being out.
    pub(crate) permission: Option<Permission>,
    /// Why the last Set up again there ended without a change.
    pub(crate) permission_note: Option<PermissionNote>,
    /// The whole summary of Set up again's typed confirmation.
    pub(crate) again_typed: Option<String>,
}

impl View {
    /// What the row says about permission approvals on the computer.
    pub(crate) fn permit(&self) -> Permit<'_> {
        Permit {
            permission: self.permission.unwrap_or(Permission::Reading),
            note: self.permission_note.clone(),
            typed: self.again_typed.as_deref(),
        }
    }

    pub(crate) fn facts<'a>(&'a self, other: &'a str, here: &'a str, system: System) -> Facts<'a> {
        Facts {
            other,
            here,
            app: self.app.as_deref(),
            system,
            key: self.key,
            remote: self.remote,
            devices: self.devices.clone(),
            vault: self.vault.as_ref(),
            busy: self.busy,
            setup_failure: self.setup_failure,
            turn_off_failure: self.turn_off_failure.as_ref(),
            typed: self.typed.as_deref(),
            typed_expired: self.typed_expired,
        }
    }
}

/// What this computer's own row draws from, owned, so a picture can stand
/// one in.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct HereView {
    pub(crate) key: KeyState,
    pub(crate) state: LocalState,
    pub(crate) note: Option<LocalNote>,
    /// The whole summary of the typed confirmation waiting for Confirm.
    pub(crate) typed: Option<String>,
    /// A read over the current connection confirmed this desktop's current
    /// key registered, so Turn off acts on it.
    pub(crate) registered: bool,
    /// The Credential Vault keeps this computer's key, or would make it.
    pub(crate) vault: bool,
}

impl HereView {
    pub(crate) fn here(&self, system: System) -> Here<'_> {
        Here {
            system,
            key: self.key,
            state: self.state,
            note: self.note.clone(),
            typed: self.typed.as_deref(),
            registered: self.registered,
            vault: self.vault,
        }
    }
}

impl Default for ApprovalKeys {
    fn default() -> Self {
        Self {
            cells: ApprovalCells::default(),
            recovery_transfers: Default::default(),
            shared_reviews: Default::default(),
            described_epoch: None,
            registration: Registration::new(alfonso_core::approval_registration::Keys {
                approval: Slot::Missing,
                deposit: Slot::Missing,
            }),
            presence: presence::Rules::default(),
            local_reviews: None,
            full_reviews: Default::default(),
            dismissal_dir: None,
            dismissals: Default::default(),
            vault_cards: vault_cards::Rules::default(),
            settings: settings::Settings::default(),
            lasting: lasting::Lasting::default(),
            second: second_key::SecondKey::default(),
            page_returned: Vec::new(),
            store: store::Store::default(),
            opener: store::Opener::System { window: None },
            changes: StoreChanges::default(),
            cleanup_out: Weak::new(),
            key: KeyState::Unknown,
            approval_fingerprint: None,
            looked: false,
            look_out: Weak::new(),
            #[cfg(test)]
            looks_started: 0,
            system: System::this(),
            computers: BTreeMap::new(),
            planned: Vec::new(),
            requests: BTreeMap::new(),
            review_arrivals: Vec::new(),
            device_key: None,
            device_read: false,
            #[cfg(test)]
            device_for_test: None,
            daemon: None,
            look_only: false,
            #[cfg(test)]
            manual_replies: false,
            pressed: None,
            orphans: Vec::new(),
            cards_left: Vec::new(),
            vault_notes: BTreeMap::new(),
            here_target: None,
            vault_told: None,
            here_retry: None,
            bound: live_routes::Bound::default(),
            here_visit: None,
            device_visit: None,
            local_card_read: None,
            grant_lists: BTreeMap::new(),
            grant: grant::Driver::default(),
            paired_answers: Vec::new(),
            #[cfg(test)]
            local_answers: 0,
            #[cfg(test)]
            paired_answers_taken: 0,
            #[cfg(test)]
            background_answers_taken: 0,
            #[cfg(test)]
            here_for_test: None,
            reads: 0,
            rows_shown: BTreeSet::new(),
            owners: owner::Owners::default(),
            here_scene: None,
            fleet: fleet_allow::FleetAllows::default(),
            first: first_allow::FirstAllows::default(),
            renewal: renewal::Renewals::default(),
            made_for_pairing: None,
            #[cfg(test)]
            vault_in_test: false,
        }
    }
}

impl ApprovalKeys {
    /// Whether an answer this app signed for the request `id` is still on its way.
    pub(crate) fn answer_under_way(&self, id: &str) -> bool {
        self.grant.answer_under_way(id)
    }

    /// Whether the reply to such an answer can still come ([`grant::Driver::reply_is_due`]).
    pub(crate) fn reply_is_due(&self, id: &str) -> bool {
        self.grant.reply_is_due(id)
    }

    pub(crate) fn load_dismissals(&mut self, dir: &std::path::Path, now: i64) {
        self.dismissal_dir = Some(dir.to_owned());
        if let Err(error) = self.presence.load_dismissed(dir, now.max(0) as u64) {
            alfonso_core::log_line!("could not read closed confirmations: {error}");
        }
    }

    pub(crate) fn dismiss_shared(&mut self, key: &(String, String), now: i64, clock: Clock) {
        let Some(closed) =
            self.presence
                .dismiss_shared(&key.0, &key.1, filing_now(clock, now), now.max(0) as u64)
        else {
            return;
        };
        if let Some(dir) = self.dismissal_dir.clone() {
            let snapshot = closed.clone();
            if let Err(error) = self.dismissals.queue(move || match snapshot.write(&dir) {
                Ok(()) => true,
                Err(error) => {
                    alfonso_core::log_line!("could not save closed confirmations: {error}");
                    false
                }
            }) {
                alfonso_core::log_line!("could not start saving closed confirmations: {error}");
            }
        }
        self.requests.remove(key);
        self.changed();
    }

    /// Marks every screen that draws from here to be built again.
    pub(crate) fn changed(&mut self) {
        *self.cells.seen += 1;
    }

    /// Read by a draw, so the draw is built again when anything here changes.
    pub(crate) fn seen(&self) -> u64 {
        *self.cells.seen
    }

    /// What one paired computer's row and cards show. Asking for it is a
    /// need for the key store's state, which is looked at once.
    pub(crate) fn view(&self, computer: &str) -> View {
        let _ = self.seen();
        let held = self.computers.get(computer);
        if let Some(scene) = held.and_then(|held| held.scene.clone()) {
            return scene;
        }
        let remote = match held.and_then(|held| held.last_status.as_ref()) {
            None => Remote::Unknown,
            Some(StatusReply::None(_)) => Remote::None,
            Some(StatusReply::Registered(facts)) => Remote::Registered {
                ours: self.approval_fingerprint.as_deref()
                    == Some(facts.approval_key_fingerprint.as_str()),
            },
        };
        let pairing = held
            .and_then(|held| held.last_status.as_ref())
            .map(|status| match status {
                StatusReply::Registered(facts) => &facts.pairing,
                StatusReply::None(pairing) => pairing,
            });
        View {
            key: self.key,
            app: pairing.map(|pairing| pairing.device_fingerprint.clone()),
            remote,
            devices: self.registration.connected_devices(computer),
            vault: self.registration.vault(computer).cloned(),
            busy: self.registration.busy(computer),
            setup_failure: self.registration.setup_failure(computer),
            turn_off_failure: self.registration.turn_off_failure(computer).cloned(),
            typed: self
                .registration
                .confirmation_summary(computer)
                .map(str::to_owned),
            typed_expired: held.is_some_and(|held| held.typed_expired),
            permission: self.registration.permission(computer),
            permission_note: self.registration.permission_note(computer),
            again_typed: self
                .registration
                .setup_again_confirmation(computer)
                .map(|(_, summary)| summary.to_owned()),
        }
    }

    /// Opening a card borrows the registration check. It isn't a press on
    /// the Computers row: keep the row's last result visible. Only the row
    /// uses this projection; actions and other cards still see the check.
    pub(crate) fn row_view(&self, computer: &str) -> View {
        let mut view = self.view(computer);
        if view.busy == Some(Busy::Checking) && self.card_read_out(computer) {
            view.busy = None;
        }
        view
    }

    /// Whether `computer`'s row has something to say: the poll has a link to
    /// it, so a read can answer, or the rules know it as paired here, or a
    /// picture stands one in. A computer with neither has no row yet.
    pub(crate) fn routed(&self, computer: &str) -> bool {
        let _ = self.seen();
        self.computers
            .get(computer)
            .is_some_and(|held| held.link.is_some() || held.scene.is_some())
            || self.registration.permission(computer).is_some()
    }

    /// The inventory can name this computer before its connection is ready.
    /// Keep the row visible, but offer no action until that connection answers.
    pub(crate) fn here_view(&self) -> HereView {
        let _ = self.seen();
        if let Some(scene) = &self.here_scene {
            return scene.clone();
        }
        let rules = &self.registration;
        HereView {
            key: self.key,
            state: rules.local_state().unwrap_or(LocalState::Reading),
            note: rules.local_note(),
            typed: rules
                .local_confirmation()
                .map(|(_, summary)| summary.to_owned()),
            // Turn off stays only while the rules would let it act on the
            // registration a read over this connection confirmed.
            registered: rules.prepare_local_turn_off().is_some(),
            vault: rules.vault_keeps_key(),
        }
    }

    /// Whether this computer has no key store of its own, so that nothing here
    /// can sign the answer to a paired computer's request.
    pub(crate) fn no_key_store(&self) -> bool {
        let _ = self.seen();
        self.key == KeyState::NoStore
    }

    /// Whether Connected Devices on `computer` has said what it holds for this desktop
    /// (or a picture stands one in). Until then a card from it looks as it does without
    /// that answer rather than guess that this computer isn't set up.
    pub(crate) fn known(&self, computer: &str) -> bool {
        let view = self.view(computer);
        view.remote != Remote::Unknown || view.devices.is_some()
    }

    /// Whether `computer`'s presence watch is open, so the end of a request
    /// whose answer's result never came can still arrive on it.
    pub(crate) fn watch_open(&self, computer: &str) -> bool {
        // Short requests have always allowed waiting on a subscription that
        // has not yet delivered. This does not open a review generation.
        self.presence.watching(computer) || self.watch_link(computer).is_some()
    }

    /// A failed setup can be retried on the link that supplied the pairing.
    /// This does not establish readiness to grant: only a successful status
    /// read that still applies and an open watch do that in `details_readiness`.
    pub(crate) fn setup_link(&self, computer: &str, link: Option<u64>) -> bool {
        self.computers.get(computer).is_some_and(|held| {
            held.scene.is_some()
                || (link.is_some() && held.read_for == link && held.last_status.is_some())
        })
    }

    /// Only a successful observation on this link identifies the current
    /// pairing. A cached reply can outlive a reconnect or a failed refresh.
    pub(crate) fn status_current(&self, computer: &str, link: Option<u64>) -> bool {
        self.computers.get(computer).is_some_and(|held| {
            held.scene.is_some()
                || (link.is_some() && held.replay == link && held.last_status.is_some())
        })
    }

    /// Whether this computer can answer `computer`'s confirmation requests
    /// for a paired Details change, over its computer link generation
    /// itself, with no watch to wait for.
    pub(crate) fn details_readiness(&self, computer: &str, link: Option<u64>) -> Approval {
        let held = self.computers.get(computer);
        let view = self.view(computer);
        let facts = view.facts("", "", self.system);
        if held.is_some_and(|held| held.scene.is_some()) {
            return Approval::of(&facts, true, true);
        }
        let status_current = self.status_current(computer, link);
        let watch_current = link.is_some()
            && self.watch_open(computer)
            && held.is_some_and(|held| {
                held.watch
                    .as_ref()
                    .is_some_and(|run| Some(run.link) == link)
            });
        Approval::of(&facts, status_current, watch_current)
    }

    fn pairing_facts(&self, computer: &str) -> Option<&PairingFacts> {
        match self.computers.get(computer)?.last_status.as_ref()? {
            StatusReply::Registered(facts) => Some(&facts.pairing),
            StatusReply::None(facts) => Some(facts),
        }
    }

    /// The registration id of the pairing with `computer`, once Connected
    /// Devices there has said it. Pairing again gives a new one.
    pub(crate) fn pairing_id(&self, computer: &str) -> Option<&str> {
        Some(&self.pairing_facts(computer)?.pairing_id)
    }

    /// A screen in sight needs to know what the key store holds.
    pub(crate) fn need_keys(&mut self) {
        if !self.looked {
            self.look_again();
        }
    }

    /// Demand from an opening or a focus change retries a failed look, not
    /// a successful search that found an empty slot or no system store.
    pub(crate) fn retry_unavailable_key(&mut self) -> bool {
        self.looked && matches!(self.key, KeyState::Unknown) && self.look_again()
    }

    fn look_again(&mut self) -> bool {
        if self.look_only
            || self.look_out.strong_count() != 0
            || self
                .planned
                .iter()
                .any(|work| matches!(work, Planned::Look))
        {
            return false;
        }
        self.looked = true;
        self.planned.push(Planned::Look);
        self.changed();
        true
    }

    pub(crate) fn key_lookup_pending(&self) -> bool {
        let _ = self.seen();
        !self.looked
            || self.look_out.strong_count() != 0
            || self
                .planned
                .iter()
                .any(|work| matches!(work, Planned::Look))
    }

    /// A picture's stand-in for one computer's state.
    pub(crate) fn scene(&mut self, computer: &str, view: View) {
        self.looked = true;
        self.computers.entry(computer.into()).or_default().scene = Some(view);
        self.changed();
    }

    /// A picture's stand-in for this computer's own row.
    pub(crate) fn scene_here(&mut self, view: HereView) {
        self.looked = true;
        self.here_scene = Some(view);
        self.changed();
    }

    /// The store was looked at: the rules learn its keys.
    fn looked_at(&mut self, keys: Keys, password_only: Option<bool>) {
        self.key = match (&keys.approval, password_only) {
            (Slot::Found(_), Some(password_only)) => KeyState::Found { password_only },
            (Slot::Missing | Slot::HalfMade(_), _) => KeyState::Missing,
            (Slot::Blocked(KeyFailure::NoStore), _) => KeyState::NoStore,
            _ => KeyState::Unknown,
        };
        self.approval_fingerprint = match &keys.approval {
            Slot::Found(key) => Some(hex::encode(key.fingerprint())),
            _ => None,
        };
        self.fleet_key_looked_at(&keys.approval);
        self.observe_keys(keys);
        // A status read before the keys were known couldn't tell whether the
        // key there is this one; apply what it said again.
        let computers: Vec<_> = self.computers.keys().cloned().collect();
        for computer in computers {
            self.observe_remote(&computer);
        }
        self.changed();
    }

    /// Applies `computer`'s saved status to the rules again, unless it is
    /// obsolete ([`Computer::replay`]).
    fn observe_remote(&mut self, computer: &str) {
        let Some(reply) = self
            .computers
            .get(computer)
            .filter(|held| held.replay.is_some())
            .and_then(|held| held.last_status.clone())
        else {
            return;
        };
        self.registration_changed(|rules| rules.observe_status(computer, &reply));
    }
}

impl ApprovalKeys {
    /// Keeps the rule's plan to run once the poll has the connection. Every
    /// planned call, the rules' own status reads included, moves the
    /// computer's count, so a status read sent before it is set aside. A
    /// step for a set-up under way continues it, and a typed confirmation
    /// that no live seat owns is forgotten ([`owner`]).
    pub(crate) fn plan(&mut self, action: Option<Action>) {
        if let Some(action) = action {
            let computer = action.ticket().computer().to_owned();
            let held = self.computers.entry(computer.clone()).or_default();
            held.writes += 1;
            // What the computer said before this call no longer describes it.
            held.replay = None;
            self.fleet_call_planned(&computer);
            self.continued(action.ticket());
            self.planned.push(Planned::Run(action));
        }
        self.forget_unowned();
        self.changed();
    }

    /// What Connected Devices on `computer` said it holds for this desktop,
    /// in answer to background read `read`. Only the read that is out for
    /// that computer now counts: an answer to one set aside, as when its
    /// link was replaced or the computer was unpaired and paired again,
    /// changes nothing at all. A reply older than a later write is set aside
    /// and the read made again; a failed read is tried again after a growing
    /// pause.
    fn status_read(
        &mut self,
        computer: &str,
        read: u64,
        reply: Result<StatusObservation, Failure<StatusRefusal>>,
        now: i64,
    ) {
        #[cfg(test)]
        {
            self.background_answers_taken += 1;
        }
        let Some(held) = self.computers.get_mut(computer) else {
            return;
        };
        let Some(StatusRead {
            link: number,
            writes,
            ..
        }) = held.reading.take_if(|out| out.number == read)
        else {
            return;
        };
        if held.writes != writes {
            held.read_for = None;
            self.fleet_read_set_aside(computer, read);
            return;
        }
        if let Some(retry) = &mut held.lasting_retry {
            retry.supersede_failure();
        }
        // A paired fleet card shown since the read was sent takes what it
        // says of this desktop's readiness there.
        self.fleet_status_answered(computer, read, writes, reply.as_ref().ok().cloned());
        let Some(held) = self.computers.get_mut(computer) else {
            return;
        };
        match reply {
            Ok(observation) => {
                held.read_for = Some(number);
                held.status_retry = None;
                held.replay = Some(number);
                // A key there needs this computer's own key looked at, to
                // say whether it is the same one.
                if matches!(observation.reply, StatusReply::Registered(_)) {
                    self.need_keys();
                }
                let held = self.computers.entry(computer.into()).or_default();
                held.last_status = Some(observation.reply.clone());
                self.pair(computer);
                self.observe_remote(computer);
                // Only this fresh answer counts for permissions; the saved
                // reply above is applied again when the keys change.
                self.registration_changed(|rules| {
                    rules.observe_fresh_status(computer, number, &Ok(observation))
                });
            }
            Err(error) => {
                held.replay = None;
                let pause = held.pause_after_failure(now);
                self.planned.push(Planned::WakeIn(pause));
                alfonso_core::log_line!(
                    "approval key: {computer} didn't say what it holds: {error:?}"
                );
                self.registration_changed(|rules| {
                    rules.observe_fresh_status(computer, number, &Err(error))
                });
            }
        }
        self.changed();
    }

    /// Records the pairing with the rules once its facts and this desktop's
    /// account key are both known.
    fn pair(&mut self, computer: &str) {
        let (Some(device_key), Some(facts)) = (self.device_key, self.pairing_facts(computer))
        else {
            return;
        };
        let pairing = Pairing {
            computer: computer.into(),
            remote_static_key: facts.computer.clone(),
            pairing_id: facts.pairing_id.clone(),
            device_key,
        };
        self.registration_changed(|rules| rules.pair(pairing));
    }

    /// Whether `computer` may send presence requests here, so its watch is
    /// worth holding open.
    fn may_ask(&self, computer: &str) -> bool {
        matches!(
            self.computers
                .get(computer)
                .and_then(|held| held.last_status.as_ref()),
            Some(StatusReply::Registered(_))
        ) || self.registration.connected_devices(computer) == Some(ConnectedDevices::Registered)
    }

    /// The computer link generation `computer`'s presence watch is open
    /// over, if one is: the link its requests arrived on.
    fn watch_link(&self, computer: &str) -> Option<u64> {
        let held = self.computers.get(computer)?;
        held.watch.as_ref().map(|run| run.link)
    }

    fn presence_received(
        &mut self,
        computer: &str,
        visit: &Arc<()>,
        mode: presence::PresenceWatchMode,
        bytes: &[u8],
        delivery: (ReceiptClock, Option<PresenceReplyRoute>),
        (now, monotonic, clock): (i64, Instant, Clock),
    ) {
        let Some(run) = self.presence_run(computer, visit) else {
            return;
        };
        if mode.reviews() && !run.ready {
            self.retire_presence(computer);
            return;
        }
        let watch = match &run.watch {
            Some(watch) if watch.mode() == mode => watch.clone(),
            Some(_) => {
                self.retire_presence(computer);
                return;
            }
            None => {
                alfonso_core::log_line!(
                    "approval key: {computer} sends its requests here ({mode:?})"
                );
                let watch = self.presence.open_watch_with_mode(computer, mode);
                self.presence_run(computer, visit).unwrap().watch = Some(watch.clone());
                watch
            }
        };
        if mode.reviews() || mode.results() {
            self.computers.get_mut(computer).unwrap().reopen = None;
            let result = self.presence.watch_event_at(
                &watch,
                &self.registration,
                bytes,
                delivery,
                filing_now(clock, now),
                monotonic,
            );
            match result {
                Ok(update) => {
                    if matches!(
                        update.review,
                        Some(
                            presence::ReviewChange::Opened | presence::ReviewChange::FullCollision
                        )
                    ) && let Some(facts) = presence_ui::review_pairing(self, computer)
                        && !self.review_arrivals.contains(&facts)
                    {
                        self.review_arrivals.push(facts);
                    }
                    if let Some(presence::ReviewChange::Ended { identities, reason }) =
                        &update.review
                    {
                        presence_ui::review_gate::ended(self, identities, reason, monotonic);
                    }
                    presence_ui::review_answers::stop_ended(self, Some(monotonic));
                    if let Some(exit) = update.short_exit {
                        self.exited(exit, now);
                    }
                    if let Some(outcome) = update.outcome {
                        presence_ui::answer_outcome(self, outcome);
                    }
                }
                Err(_) => {
                    alfonso_core::log_line!("approval key: a presence notice couldn't be read")
                }
            }
            self.changed();
        } else {
            self.presence_event(&watch, bytes, now, clock);
        }
    }

    fn presence_run(&mut self, computer: &str, visit: &Arc<()>) -> Option<&mut PresenceRun> {
        self.computers
            .get_mut(computer)?
            .watch
            .as_mut()
            .filter(|run| Arc::ptr_eq(&run.visit, visit))
    }

    fn retire_presence(&mut self, computer: &str) {
        if let Some(run) = self
            .computers
            .get_mut(computer)
            .and_then(|held| held.watch.take())
        {
            if let Some(watch) = &run.watch {
                self.presence.watch_finished(watch, Ok(()));
            }
            run.task.abort();
            presence_ui::review_answers::stop_ended(self, None);
            self.changed();
        }
    }

    fn presence_event(&mut self, watch: &presence::Watch, bytes: &[u8], now: i64, clock: Clock) {
        // A watch that delivers is a healthy one: its next end starts the
        // pauses afresh.
        let plan = watch.plan();
        let computer = plan.target_fingerprint();
        if let Some(held) = self.computers.get_mut(computer) {
            held.reopen = None;
        }
        let pairing = self.pairing_facts(computer).cloned().or_else(|| {
            self.registration
                .last_known_facts(computer)
                .map(|facts| facts.pairing.clone())
        });
        match self
            .presence
            .watch_event(watch, pairing.as_ref(), bytes, filing_now(clock, now))
        {
            Ok(Some(exit)) => self.exited(exit, now),
            Ok(None) => {}
            Err(_) => alfonso_core::log_line!("approval key: a presence notice couldn't be read"),
        }
        self.changed();
    }

    fn presence_ended(
        &mut self,
        computer: &str,
        visit: &Arc<()>,
        end: Result<(), CallError>,
        now: i64,
    ) {
        let Some(run) = self.presence_run(computer, visit) else {
            return;
        };
        // A watch that stayed open a long while was healthy, so the pauses
        // after a failure start again from the first.
        let healthy = now - run.started >= LONGEST_PAUSE.as_millis() as i64;
        let end = if let Some(watch) = run.watch.clone() {
            let Some(end) = self.presence.watch_finished(&watch, end) else {
                return;
            };
            end
        } else {
            end
        };
        let held = self.computers.get_mut(computer).unwrap();
        held.watch = None;
        let pause = match (&end, held.reopen) {
            (Err(_), Some((_, pause))) if !healthy => (pause * 2).min(LONGEST_PAUSE),
            _ => FIRST_PAUSE,
        };
        if end.is_err() {
            alfonso_core::log_line!("approval key: a presence watch ended with an error");
        }
        held.reopen = Some((now + pause.as_millis() as i64, pause));
        self.planned.push(Planned::WakeIn(pause));
        self.changed();
    }

    /// A request left the queue: answered here, ended there, or expired.
    fn exited(&mut self, exit: presence::Exit, now: i64) {
        let key = (exit.computer.clone(), exit.request_id.clone());
        presence_ui::exited(self, key, &exit.reason, now);
    }

    fn signed(
        &mut self,
        key: (String, String),
        result: presence::SigningResult,
        unsigned: Option<store::Unsigned>,
        now: i64,
        clock: Clock,
    ) {
        match self
            .presence
            .finish_signing(&self.registration, result, filing_now(clock, now))
        {
            Ok(send) => {
                let (plan, receipt) = send.into_parts();
                alfonso_core::log_line!("approval key: request {} signed, sending", key.1);
                presence_ui::sending(self, &key);
                let link = self.watch_link(&key.0);
                self.planned.push(Planned::Answer(plan, receipt, key, link));
            }
            Err(error) => {
                let system = self.system;
                presence_ui::not_signed(self, &key, error, unsigned, system, (now, clock));
            }
        }
        self.changed();
    }

    /// The answer to request `key` came back, or didn't. An end says why; a
    /// refusal, a known non-send, or a lost result reopens or holds the
    /// request as core decided, and the screen says which.
    fn answered(
        &mut self,
        key: (String, String),
        receipt: &presence::Receipt,
        reply: Result<Vec<u8>, CallError>,
        now: i64,
        clock: Clock,
    ) {
        let not_sent = matches!(reply, Err(CallError::NotSent(_)));
        alfonso_core::log_line!(
            "approval key: the answer to request {} {}",
            key.1,
            match &reply {
                Ok(_) => "was replied to",
                Err(CallError::NotSent(_)) => "wasn't sent",
                Err(_) => "came back with an error",
            }
        );
        match self
            .presence
            .answer_finished(receipt, reply, filing_now(clock, now))
        {
            // Expired before the answer arrived: say so, not just "expired".
            Some(exit) if matches!(exit.reason, presence::ExitReason::Expired) => {
                presence_ui::ended_with(
                    self,
                    &key,
                    alfonso_core::panes::approval_key::EXPIRED_BEFORE_ANSWER,
                    now,
                );
            }
            Some(exit) => self.exited(exit, now),
            None => presence_ui::answer_returned(self, &key, not_sent),
        }
        self.changed();
    }

    /// Requests from `computer` can't be answered here any more (Turn off,
    /// or the computers unpaired): they leave every screen now, and are
    /// kept unseen until their hard end so they aren't taken again.
    fn drop_requests(&mut self, computer: &str) {
        for held in self.requests.values_mut() {
            if held.computer == computer
                && !matches!(
                    held.phase,
                    presence_ui::Phase::Ended { .. } | presence_ui::Phase::NotCounted(_)
                )
            {
                held.phase = presence_ui::Phase::Dropped;
            }
        }
    }

    /// The registration rules' answer, and the work it leads to.
    fn settled(&mut self, next: Option<Action>) {
        self.plan(next);
    }

    /// Forgets every computer no longer paired here, with what was read
    /// from it and the reads still out there: if it is paired again, it
    /// starts afresh, and an old answer finds nothing to change.
    fn forget_unpaired(&mut self, paired: &[String]) {
        let gone: Vec<String> = self
            .computers
            .iter()
            .filter(|(computer, held)| !paired.contains(computer) && held.scene.is_none())
            .map(|(computer, _)| computer.clone())
            .collect();
        for computer in gone {
            self.retire_presence(&computer);
            self.computers.remove(&computer);
            self.registration_changed(|rules| rules.unpair(&computer));
            self.drop_requests(&computer);
            self.fleet_unpaired(&computer);
            self.changed();
        }
    }

    /// The background status reads due now, by computer and the read's
    /// number, each marked as out: one per computer at a time, and none
    /// while the rules' own read is out there. A read is due over a link not
    /// read over yet, once the pause after a failed read is over, and at
    /// once when the row opened in sight or a press there ended. `ready`
    /// gives each paired computer's link binding number now.
    fn reads_due(&mut self, ready: &[(String, u64)], now: i64) -> Vec<(String, u64)> {
        // A computer with no link now keeps nothing that was read or is out
        // over the old one.
        for (computer, held) in &mut self.computers {
            if !ready.iter().any(|(listed, _)| listed == computer) {
                held.link = None;
                held.reading = None;
                held.replay = None;
            }
        }
        let mut due = Vec::new();
        for (computer, number) in ready {
            let rules_reading = self.rules_read_waiting(computer);
            let rules_writing = self.rules_writing(computer);
            let held = self.computers.entry(computer.clone()).or_default();
            // A new link is read at once, whatever the pause after a failure
            // over the old one.
            if held.link != Some(*number) {
                held.link = Some(*number);
                held.status_retry = None;
            }
            // A read out over another link describes that link, and so does
            // a status saved from one: neither counts now.
            if held.reading.is_some_and(|out| out.link != *number) {
                held.reading = None;
            }
            if held.replay.is_some_and(|link| link != *number) {
                held.replay = None;
            }
            if rules_reading {
                // A card read takes the row's place only if it answers.
                if held.rules_read.is_none() || held.rules_read != held.card_read {
                    held.wanted = false;
                }
                continue;
            }
            if rules_writing {
                // An answer to a read sent now might describe what was there
                // before the write: what is wanted is read once it settles.
                continue;
            }
            // Due over a link not read yet, and again once the pause after a
            // failed read is over, even when an earlier read answered.
            let stale = held.read_for != Some(*number) || held.status_retry.is_some();
            let retry_due = held.status_retry.is_none_or(|(at, _)| now >= at);
            if held.reading.is_none() && (held.wanted || (stale && retry_due)) {
                self.reads += 1;
                held.wanted = false;
                held.reading = Some(StatusRead {
                    number: self.reads,
                    link: *number,
                    writes: held.writes,
                });
                // Until it answers, what that computer holds is unanswered.
                self.registration_changed(|rules| rules.observe_status_read(computer, *number));
                due.push((computer.clone(), self.reads));
            }
        }
        due
    }

    /// Whether a read the rules made of `computer` is queued here or out
    /// there, for a press, Check again or a lost answer.
    fn rules_read_waiting(&self, computer: &str) -> bool {
        let queued = self.planned.iter().any(|work| match work {
            Planned::Run(Action::ReadStatus(ticket, _)) => {
                ticket.computer() == computer && self.registration.is_out(ticket)
            }
            Planned::ReadStatus(queued) => queued == computer,
            _ => false,
        });
        queued
            || self
                .computers
                .get(computer)
                .and_then(|held| held.rules_read.as_ref())
                .is_some_and(|ticket| self.registration.is_out(ticket))
    }

    /// The status path waits for the rules' own checks as well as writes.
    fn rules_writing(&self, computer: &str) -> bool {
        self.rules_write_pending(computer)
            || self.registration.busy(computer) == Some(Busy::Checking)
    }

    /// A step that can change the key or registration, not a standalone status check.
    fn rules_write_pending(&self, computer: &str) -> bool {
        let queued = self.planned.iter().any(|work| {
            matches!(work, Planned::Run(action)
                if action.ticket().computer() == computer
                    && !matches!(action, Action::ReadStatus(..)))
        });
        queued
            || matches!(
                self.registration.busy(computer),
                Some(Busy::SettingUp | Busy::TurningOff)
            )
            || self.registration.permission(computer)
                == Some(alfonso_core::approval_registration::Permission::SettingUpAgain)
    }

    /// Whether a background read of `computer` is out now.
    fn background_read_out(&self, computer: &str) -> bool {
        self.computers
            .get(computer)
            .is_some_and(|held| held.reading.is_some())
    }

    /// The rules' read with `ticket` went out.
    fn rules_read_sent(&mut self, ticket: &Ticket) {
        if let Some(held) = self.computers.get_mut(ticket.computer()) {
            held.rules_read = Some(ticket.clone());
        }
    }

    /// The rules' read with `ticket` answered; call it before the rules take
    /// the answer. Only the read they still wait for says what the computer
    /// holds: one set aside, as when its link was replaced, describes the
    /// old link. A press or a lost write gets one check. Even on failure
    /// it supersedes any queued background retry: the person can check
    /// again, and a new connection still gets its own initial read.
    fn rules_read_answered(
        &mut self,
        ticket: &Ticket,
        reply: &Result<StatusObservation, Failure<StatusRefusal>>,
    ) {
        let current = self.registration.is_out(ticket);
        self.fleet_rules_read_answered(ticket, reply.as_ref().ok());
        let Some(held) = self.computers.get_mut(ticket.computer()) else {
            return;
        };
        if held.rules_read.as_ref() == Some(ticket) {
            held.rules_read = None;
        }
        let card = held.card_read.take_if(|read| read == ticket).is_some();
        if !current {
            return;
        }
        // A failed card read must not consume the row's request or change
        // the deadline of a retry already scheduled by an ordinary read.
        if card && reply.is_err() {
            held.replay = None;
            return;
        }
        held.read_for = ticket.link();
        held.status_retry = None;
        match reply {
            Ok(observation) => {
                if card {
                    held.wanted = false;
                }
                held.last_status = Some(observation.reply.clone());
                held.replay = ticket.link();
            }
            Err(_) => held.replay = None,
        }
    }

    fn removed(
        &mut self,
        ticket: &alfonso_core::approval_registration::Ticket,
        computer: &str,
        result: Option<
            Result<
                alfonso_core::wire::paired_approval::registration::RemoveReply,
                Failure<RemoveRefusal>,
            >,
        >,
        paired: Vec<String>,
    ) {
        match result {
            Some(result) => {
                let gone = self.registration_changed(|rules| rules.remove_finished(ticket, result));
                // The press ended: what that computer holds now is read once.
                if let Some(held) = self.computers.get_mut(computer) {
                    held.wanted = true;
                }
                if gone {
                    self.drop_requests(computer);
                    if let Some(held) = self.computers.get_mut(computer)
                        && let Some(StatusReply::Registered(facts)) = &held.last_status
                    {
                        held.last_status = Some(StatusReply::None(facts.pairing.clone()));
                    }
                    // The keys go once nothing is known to use them: no
                    // paired computer, not this computer's own Connected
                    // Devices, and no request out anywhere.
                    if let Some(cleanup) = self.registration_changed(|rules| {
                        rules.queue_cleanup(paired.iter().map(String::as_str))
                    }) {
                        self.planned.push(Planned::DeleteKeys(cleanup));
                    }
                }
            }
            // The answer was lost: the computer may or may not hold the key.
            // Ask it, a read, rather than send the removal again.
            None => {
                self.registration_changed(|rules| rules.cancel(ticket));
                self.planned.push(Planned::ReadStatus(computer.into()));
            }
        }
        self.changed();
    }
}

fn confirm_result(
    reply: Result<Vec<u8>, CallError>,
) -> Result<alfonso_core::wire::paired_approval::registration::ConfirmReply, Failure<ConfirmRefusal>>
{
    match reply {
        Ok(bytes) => decode_confirm(&bytes).map_err(Failure::from),
        Err(CallError::Module(body)) => Err(match ConfirmRefusal::from_error(&body) {
            Ok(refusal) => Failure::Refused(refusal),
            Err(error) => Failure::from(error),
        }),
        // This goes to this computer's own Connected Devices, over a client
        // that can send it again after an attempt that may have arrived, so
        // `NotSent` alone is no proof.
        Err(error) if !maybe_sent(&error) => Err(Failure::Unreachable),
        // It may have arrived: Connected Devices is read before anything else.
        Err(_) => Err(Failure::Refused(ConfirmRefusal::OutcomeUnknown)),
    }
}

fn status_result(
    reply: Result<Vec<u8>, CallError>,
) -> Result<StatusObservation, Failure<StatusRefusal>> {
    match reply {
        Ok(bytes) => decode_status_observation(&bytes).map_err(Failure::from),
        Err(CallError::Module(body)) => Err(Failure::Refused(StatusRefusal::from_error(
            &body.code,
            body.detail.as_ref(),
        ))),
        Err(_) => Err(Failure::Unreachable),
    }
}

fn vault_result(
    reply: Result<Vec<u8>, CallError>,
) -> Result<
    alfonso_core::wire::paired_approval::registration::PhoneKeysReply,
    Failure<PhoneKeysRefusal>,
> {
    match reply {
        Ok(bytes) => decode_phone_keys(&bytes).map_err(Failure::from),
        Err(CallError::Module(body)) => Err(Failure::Refused(PhoneKeysRefusal::from_error(
            &body.code,
            body.detail.as_ref(),
        ))),
        Err(CallError::NotSent(_)) => Err(Failure::Unreachable),
        Err(_) => Err(Failure::Refused(PhoneKeysRefusal::OutcomeUnknown)),
    }
}

/// None when the answer was lost and the removal may have happened.
fn remove_result(
    reply: Result<Vec<u8>, CallError>,
) -> Option<
    Result<alfonso_core::wire::paired_approval::registration::RemoveReply, Failure<RemoveRefusal>>,
> {
    Some(match reply {
        Ok(bytes) => match decode_remove(&bytes) {
            Err(ReplyError::Malformed) => return None,
            other => other.map_err(Failure::from),
        },
        Err(CallError::Module(body)) => Err(Failure::Refused(RemoveRefusal(body.code))),
        Err(CallError::NotSent(_)) => Err(Failure::Unreachable),
        Err(_) => return None,
    })
}

/// A plan's request over the connection it names; none over any other.
fn request(plan: &Plan, conn: &Conn) -> Option<(Op, serde_json::Value)> {
    plan.for_connection(conn)
        .ok()
        .map(|(op, params)| (op, params.clone()))
}

/// The set-up chains the approvals row `row` can own: this computer's own
/// set-up on its row, or a paired computer's Set up and Set up again on its.
fn row_chains(row: &str) -> [Option<owner::Chain>; 2] {
    if row == alfonso_core::panes::computers::LOCAL_ROW {
        [Some(owner::Chain::Here), None]
    } else {
        [
            Some(owner::Chain::SetUp(row.to_owned())),
            Some(owner::Chain::SetUpAgain(row.to_owned())),
        ]
    }
}

impl ApprovalKeys {
    /// The typed confirmation waiting on approvals row `row` (a paired
    /// computer's fingerprint, or this computer's own row) that the row in
    /// Computers pane `pane` of `window` owns: its chain and the attempt it
    /// answered. None while none waits there or another surface owns it.
    pub(crate) fn owned_by_row(
        &self,
        window: crate::state::WindowId,
        pane: u64,
        row: &str,
    ) -> Option<(owner::Chain, Ticket)> {
        let seat = owner::Seat {
            window,
            surface: owner::Surface::Row(pane),
            control: String::new(),
        };
        row_chains(row).into_iter().flatten().find_map(|chain| {
            let attempt = self.attempt(&chain).flatten()?;
            self.owned_on(&chain, &seat, &attempt)
                .then_some((chain, attempt))
        })
    }
}

/// Settles as refused, with nothing sent, each typed confirmation whose
/// owning approvals row measured at its last draw that it couldn't show the
/// summary whole, as that row's Cancel would. Only that very attempt ends,
/// and only while the same row still owns it: a newer confirmation on the
/// row, one another surface owns, or one never measured stays as it is.
pub(crate) fn settle_unshown(s: &mut crate::state::App) {
    for unshown in crate::panes::computers::take_unshown(s) {
        let keys = &mut s.data.approval_keys;
        let Some((chain, attempt)) = keys.owned_by_row(unshown.window, unshown.pane, &unshown.row)
        else {
            continue;
        };
        if attempt != unshown.attempt {
            continue;
        }
        match &chain {
            owner::Chain::SetUp(_) => keys.registration_changed(|rules| rules.cancel(&attempt)),
            owner::Chain::SetUpAgain(_) => {
                keys.registration_changed(|rules| rules.cancel_setup_again(&attempt));
            }
            owner::Chain::Here => {
                keys.registration_changed(|rules| rules.cancel_local_confirmation(&attempt));
            }
        }
        keys.ended(&chain);
    }
}

/// The approval rows open in a Computers pane that a window on screen
/// shows, by the row's id there: this computer's own row
/// ([`alfonso_core::panes::computers::LOCAL_ROW`]) or a paired computer's
/// fingerprint. A window a script drives counts for none, so it starts no
/// read.
pub(crate) fn rows_in_sight(s: &crate::state::App) -> BTreeSet<String> {
    let mut rows = BTreeSet::new();
    for which in s.windows.ids() {
        let window = s.windows.get(which);
        if !window.on_screen || window.gate.looks_only() {
            continue;
        }
        for (pane, component) in s.shown_panes(which) {
            if component == crate::views::Component::Computers
                && let Some(row) = crate::panes::computers::visible_open(s, which, pane)
            {
                rows.insert(row.to_owned());
            }
        }
    }
    rows
}

/// A newly opened or reactivated approval review may need the system store
/// to be searched again. Opening menus or drawing another frame cannot do it.
pub(crate) fn retry_key_for_review(s: &mut crate::state::App, which: crate::state::WindowId) {
    let window = s.windows.get(which);
    if !window.on_screen
        || window.gate.looks_only()
        || s.run().looks_only()
        || s.run().draws_pictures()
    {
        return;
    }
    let Some(crate::dialog::Dialog::Ask(opened)) = Shown::peek(&window.dialog) else {
        return;
    };
    let paired = s.data.approvals.computer_of(&opened.id).is_some();
    let needs_key = s.data.approvals.cards.get(&opened.id).is_some_and(|card| {
        card.answers_by_review()
            || card.offers_records()
            || card.kind == alfonso_core::panes::ask_dialog::approval::SETTINGS_STEP_KIND
            || paired
                && (card.fleet.is_some()
                    || card.require_presence == Some(true)
                    || card.sandbox_escape.is_some())
    });
    if needs_key && s.data.approval_keys.retry_unavailable_key() {
        s.wake_for_poll();
    }
}

impl crate::state::App {
    /// The transfer review checks that a retry names the original pairing.
    /// The offline lost-reply scene needs a sample pairing ID to show the
    /// retry button, but has no live connection and needs no approval key.
    pub(crate) fn scene_pairing(
        &mut self,
        computer: &str,
        pairing: alfonso_core::wire::paired_approval::PairingFacts,
    ) {
        if self.run().uses_sample_data() && self.sample() && self.live.is_none() {
            let keys = &mut self.data.approval_keys;
            keys.computers
                .entry(computer.into())
                .or_default()
                .last_status = Some(StatusReply::None(pairing));
            keys.changed();
        }
    }
}

impl Live {
    /// Asks each paired computer what it holds for this desktop, keeps one
    /// presence watch for each that may ask, follows this computer's own
    /// registration over its own connection, and runs what the rules
    /// planned. `account_key` is this desktop's account key as the account
    /// says it now; `rows`
    /// are the approval rows open in a Computers pane some window shows
    /// ([`rows_in_sight`]).
    pub(crate) fn run_approval_keys(
        &self,
        data: &mut Data,
        account_key: AccountKey,
        rows: BTreeSet<String>,
        now: i64,
    ) {
        if data.approval_keys.look_only {
            return;
        }
        #[cfg(test)]
        if data.approval_keys.manual_replies {
            return;
        }
        let keys = &mut data.approval_keys;
        // A window test's stand-in pairing names the account key it was made
        // with, which the test's account doesn't give: it stands in for that.
        #[cfg(test)]
        let account_key = match (account_key, keys.device_for_test) {
            (AccountKey::Unread, Some(key)) => AccountKey::Known(hex::encode(key)),
            (account_key, _) => account_key,
        };
        let given = match &account_key {
            AccountKey::Known(key) => hex::decode(key)
                .ok()
                .and_then(|key| <[u8; 32]>::try_from(key).ok()),
            AccountKey::Gone | AccountKey::Unread => None,
        };
        // Only the account's word that this desktop isn't joined, or another
        // key, replaces the key it gave last. A look that failed, or a key
        // that isn't one, keeps it, though no read is bound to it until the
        // account says it again.
        let (device_key, device_read) = match account_key {
            AccountKey::Known(_) if given.is_some() => (given, true),
            AccountKey::Gone => (None, true),
            AccountKey::Known(_) | AccountKey::Unread => (keys.device_key, false),
        };
        keys.device_read = device_read;
        let device_visit_lost = if !device_read || device_key.is_none() {
            keys.device_visit.take().is_some()
        } else {
            keys.device_visit.get_or_insert_with(Default::default);
            false
        };
        // The key this desktop's reads of a paired computer were bound to
        // went, or became another: nothing read with it may vouch for the
        // key that comes, even the same one coming back.
        let device_lost = keys.device_key.is_some() && keys.device_key != device_key;
        if keys.device_key != device_key {
            keys.device_key = device_key;
            let computers: Vec<_> = keys.computers.keys().cloned().collect();
            for computer in computers {
                keys.pair(&computer);
                keys.observe_remote(&computer);
            }
        }
        let here = self.here_route(data);
        let advertised = *Shown::peek(&data.app_confirm_advertised) == Some(true);
        let this_computer = Shown::peek(&data.computers)
            .inventory
            .as_ref()
            .and_then(|inventory| inventory.fingerprint.clone());
        let target = here
            .as_ref()
            .zip(this_computer)
            .map(|(here, computer)| LocalTarget {
                computer,
                epoch: here.epoch,
            });
        let device = data.approval_keys.current_device();
        let routes = self.routes(
            &data.sign_ins_transport_epoch,
            Shown::peek(&data.computers),
            Shown::peek(&data.computer_bindings),
            device.as_ref(),
        );
        let keys = &mut data.approval_keys;
        // On Linux the daemon checks the person (`app.confirm`): only while
        // the current connection offers it, never one kept from before.
        let check = keys.system != System::Linux || (advertised && here.is_some());
        // A connection whose reads are bound to another consumer sets aside
        // what the earlier one had under way, its check of the person too,
        // before anything here is settled or sent.
        let discovery = keys.observe_routes(target, check, &routes);
        if discovery.is_some() {
            keys.here_visit = Some(std::rc::Rc::new(()));
        } else if alfonso_core::approval_registration::LiveRoutes::here(&routes).is_none() {
            keys.here_visit = None;
        }
        if keys.system == System::Linux && !check {
            keys.daemon = None;
        } else if keys.daemon.is_none()
            && keys.system == System::Linux
            && let Some(consumer) = self.consumer.get().cloned()
        {
            keys.daemon = Some(store::DaemonCheck {
                runtime: self.runtime.handle().clone(),
                consumer,
            });
        }
        let ready: Vec<(String, u64, Conn)> = Shown::peek(&data.computer_bindings)
            .iter()
            .filter_map(|(computer, binding)| {
                super::computer_lists::paired_conn(data, binding)
                    .map(|conn| (computer.to_owned(), binding.number, conn))
            })
            .collect();
        let paired: Vec<String> = data.links.paired_computers().into_iter().collect();
        let lost = data.links.account.take_lost();
        let keys = &mut data.approval_keys;
        // A link lost or replaced, even at the same number, and the account
        // key going, end what the old link had under way before the rules
        // learn the links as they are now.
        keys.follow_links(&ready, &lost, device_lost);
        // The rules learn each paired computer's link before any read goes
        // out, so every read is bound to the link it goes over.
        if keys.registration_changed(|rules| {
            rules.observe_links(
                ready
                    .iter()
                    .map(|(computer, number, _)| (computer.as_str(), *number)),
            )
        }) {
            keys.changed();
        }
        keys.retire_lost_grant_routes(
            Shown::quiet(&mut data.approvals),
            device_lost || device_visit_lost,
        );
        // A paired fleet card's Allow drawn before this desktop's account
        // key went or changed, or before a link the account saw drop, never
        // stands after, even when the same link and key come back.
        if device_lost || device_visit_lost || !lost.is_empty() {
            keys.fleet_inputs_changed();
        }
        keys.forget_unpaired(&paired);
        let opened: Vec<String> = rows.difference(&keys.rows_shown).cloned().collect();
        keys.rows_shown = rows;
        // A row that opened while a card read was out can use its answer,
        // even in the frame that takes the reply.
        for row in &opened {
            if let Some(held) = keys.computers.get_mut(row) {
                held.wanted = true;
            }
        }
        // Answers to the rules' bound reads settle against the links as they
        // are now, before anything else is read.
        keys.settle_bound(&routes);
        let rediscovery = keys.rediscover(&routes);
        let reread = keys.settings_reread(&routes);
        for (route, action) in discovery.into_iter().chain(rediscovery).chain(reread) {
            self.run_local_on(route, action);
        }
        keys.retire_card_reads();
        #[cfg(test)]
        {
            keys.paired_answers_taken += keys.paired_answers.len();
        }
        keys.settle_paired(&routes, now);
        if opened
            .iter()
            .any(|row| row == alfonso_core::panes::computers::LOCAL_ROW)
        {
            let read = keys.registration_changed(|rules| rules.read_local_status());
            keys.plan_local(read);
        }
        let (read, again) = keys.local_retry(now);
        keys.plan_local_retry(read);
        if keys.registration.vault_question_due() {
            let read = keys.registration_changed(|rules| rules.read_vault_key());
            keys.plan_local(read);
        }
        if let Some(again) = again {
            // A quiet window has nothing else that would wake it for this.
            let out = self.out.clone();
            self.runtime.spawn(async move {
                tokio::time::sleep(again).await;
                out.change(|_| {});
            });
        }
        let links: Vec<(String, u64)> = ready
            .iter()
            .map(|(computer, number, _)| (computer.clone(), *number))
            .collect();
        for (computer, read) in keys.reads_due(&links, now) {
            if let Some((_, number, conn)) = ready.iter().find(|(listed, ..)| *listed == computer) {
                keys.fleet_read_sent(&computer, read, *number, conn);
                self.read_status_there(&computer, read, conn.clone());
            }
        }
        for (computer, number, conn) in &ready {
            let held = keys.computers.entry(computer.clone()).or_default();
            let current = held.watch.as_ref().is_some_and(|run| run.link == *number);
            let due = held.reopen.is_none_or(|(at, _)| now >= at);
            if !current && due && keys.may_ask(computer) {
                keys.retire_presence(computer);
                let visit = Arc::new(());
                let ready = self.readiness.allowed();
                let task =
                    self.follow_presence(conn.clone(), visit.clone(), computer.clone(), ready);
                keys.computers.get_mut(computer).unwrap().watch = Some(PresenceRun {
                    visit,
                    link: *number,
                    task,
                    started: now,
                    ready,
                    watch: None,
                });
                // A waiting card can offer its grants as soon as the watch
                // reopens, even if the computer has no new requests yet.
                keys.changed();
            }
        }
        let keys = &mut data.approval_keys;
        // A typed confirmation's token lasts two minutes; one that ran out
        // sends the row or card back to Set up, saying so.
        let typed: Vec<String> = keys
            .computers
            .keys()
            .filter(|computer| keys.registration.confirmation_summary(computer).is_some())
            .cloned()
            .collect();
        keys.expire_setup_challenges(std::time::Instant::now());
        for computer in typed {
            if keys.registration.confirmation_summary(&computer).is_none() {
                keys.computers.entry(computer).or_default().typed_expired = true;
                keys.changed();
            }
        }
        self.settle_grant_keys(data, now);
        self.tell_vault(data, here.as_ref());
        self.follow_second_key(data, here.as_ref(), &ready, device_lost, now);
        let planned = std::mem::take(&mut data.approval_keys.planned);
        for work in planned {
            if let Some(work) = self.guard_grant_work(data, work, now) {
                self.run_planned(data, work, &ready, &paired, here.as_ref());
            }
        }
    }

    fn read_status_there(&self, computer: &str, read: u64, conn: Conn) {
        let plan = consent_key_status(computer);
        let Some((op, params)) = request(&plan, &conn) else {
            return;
        };
        let (out, computer) = (self.out.clone(), computer.to_owned());
        self.runtime.spawn(async move {
            let reply = status_result(conn.call(op, &params, call_options()).await);
            out.change_at(move |data, now| {
                data.approval_keys.status_read(&computer, read, reply, now)
            });
        });
    }

    /// The write that carries `plan` to the computer it names, over that
    /// computer's link only while it is still at generation `link`, with the
    /// request for it; none when there is no such link now, and then nothing
    /// is sent. The link's replacement, or the computer's unpairing, stops
    /// the write before it is sent ([`Live::write_to_computer`]).
    fn write_there(
        &self,
        data: &mut Data,
        plan: &Plan,
        link: Option<u64>,
    ) -> Option<(Op, serde_json::Value, Write)> {
        let cancel = Arc::<CancelWrite>::default();
        let write = self.write_to_computer(data, plan.target_fingerprint(), link?, &cancel)?;
        let (op, params) = request(plan, write.conn())?;
        Some((op, params, write))
    }

    /// Follows one opening of a computer's presence watch until it ends,
    /// then reports how it ended, so it opens again after a pause.
    fn follow_presence(
        &self,
        conn: Conn,
        visit: Arc<()>,
        computer: String,
        ready: bool,
    ) -> AbortHandle {
        let out = self.out.clone();
        self.runtime
            .spawn(async move {
                let end = match conn
                    .watch_presence(ready, SubscribeOptions::default())
                    .await
                {
                    Ok(mut stream) => {
                        while let Some((mode, bytes)) = stream.next_presence().await {
                            let receipt = ReceiptClock::new(crate::state::now_ms(), Instant::now());
                            let reply_route = stream.presence_reply_route();
                            let visit = visit.clone();
                            let computer = computer.clone();
                            if !out.change_at(move |data, now| {
                                let clock = data.approvals.clock_on(Some(&computer));
                                data.approval_keys.presence_received(
                                    &computer,
                                    &visit,
                                    mode,
                                    &bytes,
                                    (receipt, reply_route),
                                    (now, Instant::now(), clock),
                                )
                            }) {
                                return;
                            }
                        }
                        stream.ended().await
                    }
                    Err(error) => Err(error),
                };
                out.change_at(move |data, now| {
                    data.approval_keys
                        .presence_ended(&computer, &visit, end, now)
                });
            })
            .abort_handle()
    }

    fn run_planned(
        &self,
        data: &mut Data,
        work: Planned,
        ready: &[(String, u64, Conn)],
        paired: &[String],
        here: Option<&here::Here>,
    ) {
        let out = self.out.clone();
        let keys = &mut data.approval_keys;
        match work {
            Planned::WakeIn(pause) => self.wake_in(pause),
            Planned::Local(action) => self.run_local(data, action, here),
            Planned::VaultSign {
                job,
                signer,
                card,
                link,
            } => self.vault_sign(job, signer, card, link),
            Planned::VaultSend(request, card, link) => self.vault_send(data, request, card, link),
            Planned::Choice(intent, link) => self.vault_choice(data, intent, link),
            Planned::PageSign {
                job,
                signer,
                opening,
            } => self.page_sign(*job, signer, opening),
            Planned::LastingSign { job, signer, asker } => self.lasting_sign(*job, signer, asker),
            Planned::SecondSign { job, signer } => self.second_sign(*job, signer),
            Planned::SettingsSign {
                job,
                signer,
                card,
                window,
                opening,
            } => self.settings_sign(*job, signer, card, window, opening),
            Planned::Look if keys.opener.waits_for_window() => {
                keys.planned.push(Planned::Look);
            }
            Planned::Look => {
                if keys.look_out.strong_count() != 0 {
                    return;
                }
                let looking = Arc::new(());
                keys.look_out = Arc::downgrade(&looking);
                #[cfg(test)]
                {
                    keys.looks_started += 1;
                }
                let (store, opener) = (keys.store.clone(), keys.opener.clone());
                self.runtime.spawn_blocking(move || {
                    let (found, password_only) = store::look(&store, &opener);
                    out.change(move |data| {
                        drop(looking);
                        data.approval_keys.looked_at(found, password_only);
                    });
                });
            }
            Planned::MakeForPairing => {
                let (store, opener, changes) = (
                    keys.store.clone(),
                    keys.opener.clone(),
                    keys.changes.clone(),
                );
                self.runtime.spawn_blocking(move || {
                    let made = after_pairing::make(&changes, &store, &opener);
                    out.change(move |data| data.approval_keys.made(made));
                });
            }
            Planned::DeleteKeys(cleanup) => {
                let cleaning = Arc::new(());
                keys.cleanup_out = Arc::downgrade(&cleaning);
                let (store, opener, changes) = (
                    keys.store.clone(),
                    keys.opener.clone(),
                    keys.changes.clone(),
                );
                self.runtime.spawn_blocking(move || {
                    // The rules check again, once this deletion holds the
                    // store, that nothing has come to use the keys since it
                    // was planned.
                    let asked = out.clone();
                    let ticket = cleanup.clone();
                    let result = delete_in_turn(&changes, &store, &opener, move || {
                        ask_window(&asked, move |data| {
                            let paired: Vec<String> =
                                data.links.paired_computers().into_iter().collect();
                            let keys = &mut data.approval_keys;
                            let expected = keys.registration_changed(|rules| {
                                rules.begin_cleanup(&ticket, paired.iter().map(String::as_str))
                            });
                            keys.changed();
                            expected
                        })
                        .flatten()
                    });
                    out.change(move |data| {
                        let keys = &mut data.approval_keys;
                        if let Some((found, password_only)) = result {
                            keys.registration_changed(|rules| {
                                rules.cleanup_finished(&cleanup, found.clone())
                            });
                            keys.looked_at(found, password_only);
                        }
                        drop(cleaning);
                    });
                });
            }
            Planned::ReadStatus(computer) => {
                // One read of a computer at a time: while a background read
                // of it is out, this one waits to be issued.
                if keys.background_read_out(&computer) || keys.card_read_out(&computer) {
                    keys.planned.push(Planned::ReadStatus(computer));
                    return;
                }
                if let Some(action) = self.issue_paired_read(data, &computer) {
                    self.run_planned(data, Planned::Run(action), ready, paired, here);
                }
            }
            Planned::Sign { job, unsigned, key } => {
                self.runtime.spawn_blocking(move || {
                    let result = job.run();
                    let why = unsigned.lock().ok().and_then(|mut held| held.take());
                    out.change_at(move |data, now| {
                        let clock = data.approvals.clock_on(Some(&key.0));
                        data.approval_keys.signed(key, result, why, now, clock)
                    });
                });
            }
            Planned::Answer(plan, receipt, key, link) => {
                let Some((op, params, write)) = self.write_there(data, &plan, link) else {
                    // Nothing was sent: the request stays open to answer again.
                    out.change_at(move |data, now| {
                        let reply = Err(alfonso_core::wire::no_paired_link());
                        let clock = data.approvals.clock_on(Some(&key.0));
                        data.approval_keys
                            .answered(key, &receipt, reply, now, clock)
                    });
                    return;
                };
                data.approval_keys.presence.short_answer_dispatched(
                    &receipt,
                    &params,
                    Instant::now(),
                );
                self.runtime.spawn(async move {
                    let reply = send_change(&write, op, &params).await;
                    out.change_at(move |data, now| {
                        let clock = data.approvals.clock_on(Some(&key.0));
                        data.approval_keys
                            .answered(key, &receipt, reply, now, clock)
                    });
                });
            }
            Planned::Run(action) => self.run_action(data, action, ready, paired, here),
        }
    }

    /// Runs one paired computer's step, only while the rules still wait for
    /// it. A link that changed since it was planned ended it there
    /// ([`Registration::observe_links`]). Set up again's confirmation goes
    /// only while the connection to this computer it was planned for is
    /// still the current one; otherwise it ends as not sent.
    fn run_action(
        &self,
        data: &mut Data,
        action: Action,
        ready: &[(String, u64, Conn)],
        paired: &[String],
        here: Option<&here::Here>,
    ) {
        let out = self.out.clone();
        let keys = &mut data.approval_keys;
        // The link may have changed between queuing a follow-up and this
        // poll. In that case even a request on the local daemon is stale.
        if !keys.registration.is_out(action.ticket()) {
            if keys.paired_read(action.ticket()) {
                keys.retire_paired_read(action.ticket());
            }
            return;
        }
        let epoch = action.ticket().epoch();
        let rehomed = epoch.is_some()
            && (epoch != here.map(|here| here.epoch)
                || epoch != keys.here_target.as_ref().map(|target| target.epoch));
        match action {
            Action::Key(ticket, kind, step) => {
                let (store, opener, changes) = (
                    keys.store.clone(),
                    keys.opener.clone(),
                    keys.changes.clone(),
                );
                self.runtime.spawn_blocking(move || {
                    // A repair deletes what is left of a half-made key: the
                    // rules check again, once this work holds the store,
                    // that nothing else relies on it.
                    let asked = out.clone();
                    let begun = ticket.clone();
                    let Some((made, found, password_only)) =
                        key_in_turn(&changes, &store, &opener, kind, step, move || {
                            ask_window(&asked, move |data| {
                                let paired: Vec<String> =
                                    data.links.paired_computers().into_iter().collect();
                                let keys = &mut data.approval_keys;
                                let begins = keys.registration_changed(|rules| {
                                    rules.begin_key(&begun, paired.iter().map(String::as_str))
                                });
                                keys.changed();
                                begins
                            })
                            .unwrap_or(false)
                        })
                    else {
                        return;
                    };
                    out.change(move |data| {
                        let keys = &mut data.approval_keys;
                        let next =
                            keys.registration_changed(|rules| rules.key_finished(&ticket, made));
                        keys.settled(next);
                        keys.looked_at(found, password_only);
                    });
                });
            }
            Action::Confirm(ticket, plan) => {
                let Some((op, params, conn)) = self
                    .here_conn()
                    .filter(|_| !rehomed)
                    .and_then(|conn| request(&plan, &conn).map(|(op, params)| (op, params, conn)))
                else {
                    let next = keys.registration_changed(|rules| {
                        rules.confirm_finished(
                            &ticket,
                            Err(Failure::Unreachable),
                            std::time::Instant::now(),
                        )
                    });
                    return keys.settled(next);
                };
                let options = plan.options();
                self.runtime.spawn(async move {
                    let reply = confirm_result(conn.call(op, &params, options).await);
                    out.change(move |data| {
                        let keys = &mut data.approval_keys;
                        // Set up again's answer over a connection to this
                        // computer since replaced settles nothing; the
                        // rules ended it with that connection.
                        if epoch.is_some()
                            && epoch != keys.here_target.as_ref().map(|target| target.epoch)
                        {
                            return;
                        }
                        let next = keys.registration_changed(|rules| {
                            rules.confirm_finished(&ticket, reply, std::time::Instant::now())
                        });
                        keys.settled(next);
                    });
                });
            }
            Action::ReadStatus(ticket, plan) => {
                // One read of a computer at a time: while a background read
                // of it is out, this one waits for it, so it goes after that
                // read and after every write before it.
                if keys.background_read_out(ticket.computer()) {
                    keys.planned
                        .push(Planned::Run(Action::ReadStatus(ticket, plan)));
                    return;
                }
                // The rules' own read is bound to the link it was issued for.
                if keys.paired_read(&ticket) {
                    return self.send_paired_read(data, ticket, plan);
                }
                // A read goes over the link it was issued for or not at all,
                // never another one.
                let Some((op, params, conn)) = there_over(&plan, ticket.link(), ready) else {
                    let next = keys.registration_changed(|rules| {
                        rules.status_finished(&ticket, Err(Failure::Unreachable))
                    });
                    return keys.settled(next);
                };
                keys.rules_read_sent(&ticket);
                keys.fleet_rules_read_sent(&ticket, &conn);
                self.runtime.spawn(async move {
                    let reply = status_result(conn.call(op, &params, call_options()).await);
                    out.change(move |data| {
                        let keys = &mut data.approval_keys;
                        keys.rules_read_answered(&ticket, &reply);
                        let next = keys
                            .registration_changed(|rules| rules.status_finished(&ticket, reply));
                        keys.settled(next);
                    });
                });
            }
            // Whatever the vault answers, set-up's read for permissions
            // follows.
            Action::RegisterWithVault(ticket, plan) => {
                let link = link_now(&plan, ready);
                let Some((op, params, write)) = self.write_there(data, &plan, link) else {
                    let keys = &mut data.approval_keys;
                    let next = keys.registration_changed(|rules| {
                        rules.vault_finished(&ticket, Err(Failure::Unreachable))
                    });
                    return keys.settled(next);
                };
                self.runtime.spawn(async move {
                    let reply = vault_result(send_change(&write, op, &params).await);
                    out.change(move |data| {
                        let keys = &mut data.approval_keys;
                        let next =
                            keys.registration_changed(|rules| rules.vault_finished(&ticket, reply));
                        keys.settled(next);
                    });
                });
            }
            Action::Remove(ticket, plan) => {
                let computer = plan_computer(&plan);
                let paired = paired.to_vec();
                let link = link_now(&plan, ready);
                let Some((op, params, write)) = self.write_there(data, &plan, link) else {
                    return data.approval_keys.removed(
                        &ticket,
                        &computer,
                        Some(Err(Failure::Unreachable)),
                        paired,
                    );
                };
                self.runtime.spawn(async move {
                    let reply = remove_result(send_change(&write, op, &params).await);
                    out.change(move |data| {
                        data.approval_keys
                            .removed(&ticket, &computer, reply, paired)
                    });
                });
            }
        }
    }
}

fn plan_computer(plan: &Plan) -> String {
    plan.target_fingerprint().to_owned()
}

/// Taken by each change to the key store for as long as it runs, so changes
/// run one at a time and each starts from what the one before left.
#[derive(Clone, Default)]
struct StoreChanges(Arc<Mutex<()>>);

/// One change's hold on the key store; the store work below asks for it, so
/// none runs outside a change's turn.
struct Turn<'a> {
    _held: MutexGuard<'a, ()>,
}

impl StoreChanges {
    /// Waits for the change running now to end, then holds the store until
    /// the returned turn is dropped.
    fn take(&self) -> Turn<'_> {
        Turn {
            _held: self.0.lock().unwrap_or_else(PoisonError::into_inner),
        }
    }

    /// The store's turn now, unless a change holds it.
    fn try_take(&self) -> Option<Turn<'_>> {
        self.0.try_lock().ok().map(|held| Turn { _held: held })
    }
}

/// From a job off the window's thread, has the window's state answer
/// `ask` and waits for the answer; none once the window is gone.
fn ask_window<T: Send + 'static>(
    out: &super::Out,
    ask: impl FnOnce(&mut Data) -> T + Send + 'static,
) -> Option<T> {
    let (answer, answered) = std::sync::mpsc::sync_channel(1);
    out.change(move |data| {
        let _ = answer.send(ask(data));
    });
    answered.recv().ok()
}

/// One set-up's key work. It waits for its turn at the store, and only
/// then asks `begin` whether it still goes ahead, so the rules decide with
/// nothing else changing the store until this work ends. Returns the work's
/// result and a look at the store after it; none when it didn't begin.
fn key_in_turn(
    changes: &StoreChanges,
    store: &store::Store,
    opener: &store::Opener,
    kind: KeyKind,
    step: KeyAction,
    begin: impl FnOnce() -> bool,
) -> Option<(Result<MadeKey, KeyFailure>, Keys, Option<bool>)> {
    let turn = changes.take();
    begin().then(|| make_key(&turn, store, opener, kind, step))
}

/// The deletion of both keys. It waits for its turn at the store, and only
/// then asks `begin` for the exact keys it may delete, none if it no longer
/// goes ahead. Returns a look at the store afterwards; none when it didn't
/// begin.
fn delete_in_turn(
    changes: &StoreChanges,
    store: &store::Store,
    opener: &store::Opener,
    begin: impl FnOnce() -> Option<Keys>,
) -> Option<(Keys, Option<bool>)> {
    let turn = changes.take();
    let expected = begin()?;
    Some(delete_if_unchanged(&turn, store, opener, &expected))
}

/// Makes or repairs a key in a change's turn. A repair deletes what is left
/// of a half-made key, so it first looks again and changes nothing unless
/// the slot is still exactly the half-made one it was planned for. Returns
/// the work's result and a look at the store after it.
fn make_key(
    _turn: &Turn<'_>,
    store: &store::Store,
    opener: &store::Opener,
    kind: KeyKind,
    step: KeyAction,
) -> (Result<MadeKey, KeyFailure>, Keys, Option<bool>) {
    if let KeyAction::RepairHalfMade(public) = step {
        let (found, password_only) = store::look(store, opener);
        let unchanged = match kind {
            KeyKind::Approval => found.approval == Slot::HalfMade(public),
            KeyKind::Deposit => found.deposit == Slot::HalfMade(public),
        };
        if !unchanged {
            return (Err(KeyFailure::Backend), found, password_only);
        }
    }
    let made = store::make(store, opener, kind, step);
    let (found, password_only) = store::look(store, opener);
    (made, found, password_only)
}

/// Deletes both keys in a change's turn, only if a look now finds exactly
/// `expected`, the keys the rules planned to delete; a key changed, made or
/// unreadable since keeps both. Returns a look at the store afterwards.
fn delete_if_unchanged(
    _turn: &Turn<'_>,
    store: &store::Store,
    opener: &store::Opener,
    expected: &Keys,
) -> (Keys, Option<bool>) {
    let (found, password_only) = store::look(store, opener);
    if found != *expected {
        return (found, password_only);
    }
    if let Err(error) = store::delete_both(store, opener) {
        alfonso_core::log_line!("approval key: the keys weren't removed: {error}");
    }
    store::look(store, opener)
}

/// The computer link generation the poll found for the computer the plan
/// names. A registration step runs only while the rules still wait for it,
/// and a link that changed since it was planned ended it
/// ([`Registration::observe_links`]), so this is the generation the step
/// was planned on.
fn link_now(plan: &Plan, ready: &[(String, u64, Conn)]) -> Option<u64> {
    ready
        .iter()
        .find(|(computer, ..)| computer == plan.target_fingerprint())
        .map(|(_, number, _)| *number)
}

/// Sends one of the paired computer's changes (vault registration, Turn
/// off, a presence answer) as a change, never as a read: a paired computer
/// refuses a change that comes as a read. It goes once; nothing here sends
/// it again.
async fn send_change(
    write: &Write,
    op: Op,
    params: &serde_json::Value,
) -> Result<Vec<u8>, CallError> {
    write.call(op, params, call_options()).await
}

/// The request over the ready link to the computer the plan names, only
/// while that link is still the one with binding number `link`.
fn there_over(
    plan: &Plan,
    link: Option<u64>,
    ready: &[(String, u64, Conn)],
) -> Option<(Op, serde_json::Value, Conn)> {
    let (_, _, conn) = ready.iter().find(|(computer, number, _)| {
        computer == plan.target_fingerprint() && Some(*number) == link
    })?;
    request(plan, conn).map(|(op, params)| (op, params, conn.clone()))
}

#[cfg(test)]
tests_in! { source: mod owner_tests; }
#[cfg(test)]
tests_in! { source: mod route_tests; }
#[cfg(test)]
tests_in! { source: mod tests; }

#[cfg(test)]
mod paired_presence_transport_tests {
    use super::*;
    use presence::PresenceWatchMode::{Reviews, Shared, Targeted};

    #[test]
    fn paired_presence_transport_discards_changed_back_authority_and_keeps_the_receipt_deadline() {
        let all: serde_json::Value = serde_json::from_str(include_str!(
            "../../fixtures/presence-review-vectors-v1.0/cases.json"
        ))
        .unwrap();
        let mut sample = all["any_approve"]["notice"].clone();
        let computer = "fixture-peer";
        let pairing = PairingFacts {
            computer: sample["computer"].as_str().unwrap().into(),
            device_fingerprint: TEST_DEVICE_FINGERPRINT.into(),
            pairing_id: sample["pairing_id"].as_str().unwrap().into(),
        };
        sample["device_fingerprint"] = pairing.device_fingerprint.clone().into();
        sample["remaining_ms"] = 5_000.into();
        let bare = serde_json::to_string(&sample).unwrap();
        let wrapped = format!("{{\"result\":{bare}}}");
        let dup = format!(
            "{{\"result\":{{\"request_id\":\"duplicate\",{}}}",
            &bare[1..]
        );
        let wall = sample["expires_at_ms"].as_i64().unwrap() - 10_000;
        let received = Instant::now();
        let later = received + Duration::from_secs(2);
        let mut keys = ApprovalKeys::default();
        keys.test_bind(computer, &pairing, true);
        let original = keys.registration.presence_binding(computer).unwrap();

        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let start = |keys: &mut ApprovalKeys, ready| {
            let visit = Arc::new(());
            keys.computers.get_mut(computer).unwrap().watch = Some(PresenceRun {
                visit: visit.clone(),
                link: 1,
                started: wall,
                ready,
                task: runtime.spawn(async {}).abort_handle(),
                watch: None,
            });
            visit
        };
        let feed = |keys: &mut ApprovalKeys, visit: &Arc<()>, mode, text: &str, stamp| {
            keys.presence_received(
                computer,
                visit,
                mode,
                text.as_bytes(),
                (ReceiptClock::new(wall, stamp), None),
                (wall, later, Clock::default()),
            );
        };
        for mode in [Shared, Targeted, Reviews] {
            let visit = start(&mut keys, false);
            feed(&mut keys, &visit, mode, &bare, received);
            assert_eq!(
                keys.presence.review_rows(&keys.registration, later).count(),
                0
            );
            assert_eq!(
                keys.presence
                    .rows(&keys.registration, |_| wall as u64)
                    .count(),
                0
            );
            keys.retire_presence(computer);
        }

        let old = start(&mut keys, true);
        assert!(!keys.presence.watching(computer));
        feed(&mut keys, &old, Reviews, &dup, received);
        assert_eq!(
            keys.presence.review_rows(&keys.registration, later).count(),
            0
        );
        feed(&mut keys, &old, Reviews, &wrapped, received);
        let row = keys
            .presence
            .review_rows(&keys.registration, later)
            .next()
            .unwrap();
        assert_eq!(row.deadline.remaining(later), Duration::from_secs(3));
        let authority = row.authority.unwrap().clone();

        // The same key returns before any driver poll or UI update.
        keys.registration_changed(|rules| {
            rules.observe_status(computer, &StatusReply::None(pairing))
        });
        keys.registration_changed(|rules| {
            rules.observe_status(computer, &StatusReply::Registered(original.facts.clone()))
        });
        assert!(keys.registration.presence_binding(computer) == Some(original));
        assert!(keys.presence_run(computer, &old).is_none());
        assert!(
            keys.presence
                .review_for_answer(&authority, &keys.registration, later)
                .is_none()
        );

        let fresh = start(&mut keys, true);
        feed(&mut keys, &old, Reviews, &bare, later);
        assert!(!keys.presence.watching(computer));
        feed(&mut keys, &fresh, Reviews, &bare, later);
        let row = keys
            .presence
            .review_rows(&keys.registration, later)
            .next()
            .unwrap();
        assert_eq!(row.deadline.remaining(later), Duration::from_secs(3));
        assert!(row.authority.is_some_and(|new| *new != authority));
        keys.presence_ended(computer, &old, Ok(()), wall);
        assert!(keys.presence.watching(computer));
    }
}

/// A status reply that says nothing about permission approvals, as one
/// without the eligibility fields decodes.
#[cfg(test)]
fn unverified(reply: StatusReply) -> StatusObservation {
    StatusObservation {
        reply,
        eligibility: alfonso_core::wire::paired_approval::registration::Eligibility::Unverified,
    }
}

/// This desktop's account device key in window tests. Connected Devices
/// names it by the first 16 bytes of its SHA-256 in hex, which a pairing
/// fixture's `device_fingerprint` gives when it is this desktop's:
/// [`TEST_DEVICE_FINGERPRINT`].
#[cfg(test)]
pub(crate) const TEST_DEVICE_KEY: [u8; 32] = [6; 32];
#[cfg(test)]
pub(crate) const TEST_DEVICE_FINGERPRINT: &str = "e802086ad6a1e16b78352ad7296d2aab";

/// Stand-ins for a window test: a key store in memory, a pairing bound as
/// Connected Devices would report it, and notices fed as the watch would.
#[cfg(test)]
impl ApprovalKeys {
    /// Records `computer` as paired under `pairing_id`, with this desktop's
    /// test account key as the device that answers there
    /// ([`TEST_DEVICE_FINGERPRINT`]), and nothing else: no key store, no
    /// registration, no status read.
    pub(crate) fn test_pair(&mut self, computer: &str, pairing_id: &str) {
        let pairing = alfonso_core::approval_registration::Pairing {
            computer: computer.into(),
            remote_static_key: "01".repeat(32),
            pairing_id: pairing_id.into(),
            device_key: TEST_DEVICE_KEY,
        };
        self.registration_changed(|rules| {
            rules.pair(pairing);
        });
    }

    /// Forgets the pairing with `computer`, as an unpairing does.
    pub(crate) fn test_unpair(&mut self, computer: &str) {
        self.registration_changed(|rules| {
            rules.unpair(computer);
        });
    }

    /// Makes this desktop's keys in a store in memory and records `computer`
    /// as paired; registered there with them when `registered`.
    pub(crate) fn test_bind(
        &mut self,
        computer: &str,
        facts: &alfonso_core::wire::paired_approval::PairingFacts,
        registered: bool,
    ) {
        self.test_store(true);
        let reply = if registered {
            StatusReply::Registered(
                alfonso_core::wire::paired_approval::registration::RegisteredFacts {
                    pairing: facts.clone(),
                    approval_key_fingerprint: self.approval_fingerprint.clone().unwrap(),
                },
            )
        } else {
            StatusReply::None(facts.clone())
        };
        self.test_read(computer, 1, 0, Ok(unverified(reply)), 0);
    }

    /// A key store in memory, looked at, with this desktop's keys in it or
    /// `made` false with none, and this desktop's test account key.
    pub(crate) fn test_store(&mut self, made: bool) {
        use alfonso_approval_key::{GuardKind, KeyForm, memory::MemoryStore};
        let memory = MemoryStore::default();
        if made {
            let opened = memory.open(KeyForm::P256, GuardKind::BiometryOrPassword);
            opened.make_approval_if_absent(&store::slot()).unwrap();
            opened.make_deposit_if_absent(&store::slot()).unwrap();
        }
        self.opener = store::Opener::Memory(memory, KeyForm::P256, GuardKind::BiometryOrPassword);
        let (found, password_only) = store::look(&self.store, &self.opener);
        self.looked = true;
        self.looked_at(found, password_only);
        self.device_key = Some(TEST_DEVICE_KEY);
        self.device_for_test = Some(TEST_DEVICE_KEY);
    }

    /// A background status read of `computer` goes out over link `link`
    /// after `writes` writes started there, and answers `reply`.
    fn test_read(
        &mut self,
        computer: &str,
        link: u64,
        writes: u64,
        reply: Result<StatusObservation, Failure<StatusRefusal>>,
        now: i64,
    ) {
        let read = self.test_read_out(computer, link, writes);
        self.status_read(computer, read, reply, now);
    }

    /// Marks a background status read of `computer` as out over link
    /// `link`, as the poll does when it sends one, and gives its number. The
    /// poll has told the rules of that link first, as it does before every
    /// read, so the answer counts for permission approvals.
    fn test_read_out(&mut self, computer: &str, link: u64, writes: u64) -> u64 {
        self.test_link(computer, link);
        self.reads += 1;
        self.computers.entry(computer.into()).or_default().reading = Some(StatusRead {
            number: self.reads,
            link,
            writes,
        });
        self.reads
    }

    /// The poll finds `computer`'s link at binding `link` and tells the
    /// rules, with every other computer's link as it last found it. A
    /// changed link forgets what was read over the old one.
    fn test_link(&mut self, computer: &str, link: u64) {
        self.computers.entry(computer.into()).or_default().link = Some(link);
        let links: Vec<(String, u64)> = self
            .computers
            .iter()
            .filter_map(|(computer, held)| held.link.map(|link| (computer.clone(), link)))
            .collect();
        if self.registration_changed(|rules| {
            rules.observe_links(
                links
                    .iter()
                    .map(|(computer, link)| (computer.as_str(), *link)),
            )
        }) {
            self.changed();
        }
    }

    pub(crate) fn test_open_watch(&mut self, computer: &str) -> presence::Watch {
        self.presence.open_watch(computer)
    }

    /// `computer` as Connected Devices there reports it once this desktop is
    /// registered under the pairing `facts`, read over its computer link
    /// generation `link`, with a presence watch open over that link, which
    /// the returned watch stands for: approvals for paired changes are
    /// ready. The first computer set up makes this desktop's keys in memory;
    /// later ones share them.
    pub(crate) fn test_ready_over(
        &mut self,
        computer: &str,
        facts: &alfonso_core::wire::paired_approval::PairingFacts,
        link: u64,
    ) -> presence::Watch {
        if self.approval_fingerprint.is_none() {
            self.test_bind(computer, facts, true);
        }
        self.device_key = Some(TEST_DEVICE_KEY);
        self.device_for_test = Some(TEST_DEVICE_KEY);
        let reply = StatusReply::Registered(
            alfonso_core::wire::paired_approval::registration::RegisteredFacts {
                pairing: facts.clone(),
                approval_key_fingerprint: self.approval_fingerprint.clone().unwrap(),
            },
        );
        let writes = self.test_writes(computer);
        self.test_read(computer, link, writes, Ok(unverified(reply)), 0);
        let watch = self.presence.open_watch(computer);
        self.test_watch_over(computer, watch.clone(), link);
        watch
    }

    /// Records `watch` as `computer`'s open presence watch over the
    /// computer link generation `link`, as the poll does when it opens one.
    pub(crate) fn test_watch_over(&mut self, computer: &str, watch: presence::Watch, link: u64) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let task = runtime.spawn(async {}).abort_handle();
        self.computers.entry(computer.into()).or_default().watch = Some(PresenceRun {
            visit: Arc::new(()),
            link,
            task,
            started: 0,
            ready: false,
            watch: Some(watch),
        });
    }

    /// The watch ends as a stream that closed would.
    pub(crate) fn test_watch_ended(&mut self, computer: &str, watch: &presence::Watch, now: i64) {
        if let Some(run) = self
            .computers
            .get(computer)
            .and_then(|held| held.watch.as_ref())
            && run.watch.as_ref() == Some(watch)
        {
            let visit = run.visit.clone();
            self.presence_ended(computer, &visit, Ok(()), now);
        } else {
            self.presence.watch_finished(watch, Ok(()));
        }
    }

    /// The vault took this desktop's keys, as its registration reply says,
    /// and the read for permissions set-up makes next found them registered
    /// there, as the source would run it.
    pub(crate) fn test_vault_stored(&mut self) {
        self.test_vault_stored_with(unverified);
    }

    /// The same, where the read also says that the key counts for permissions.
    pub(crate) fn test_vault_stored_for_permissions(&mut self) {
        use alfonso_core::wire::paired_approval::registration::Eligibility;
        self.test_vault_stored_with(|reply| StatusObservation {
            reply,
            eligibility: Eligibility::Eligible { since_ms: 1 },
        });
    }

    fn test_vault_stored_with(&mut self, observed: fn(StatusReply) -> StatusObservation) {
        let Some(Action::RegisterWithVault(ticket, _)) = self.test_take_action() else {
            panic!("set-up registers with the vault next");
        };
        let read = self.registration_changed(|rules| {
            rules.vault_finished(
                &ticket,
                Ok(alfonso_core::wire::paired_approval::registration::PhoneKeysReply::Stored),
            )
        });
        let Some(Action::ReadStatus(read, _)) = read else {
            panic!("set-up reads what the computer holds after the vault");
        };
        let facts = self
            .registration
            .presence_binding(ticket.computer())
            .expect("registered there")
            .facts;
        let reply = Ok(observed(StatusReply::Registered(facts)));
        self.rules_read_answered(&read, &reply);
        let next = self.registration_changed(|rules| rules.status_finished(&read, reply));
        self.settled(next);
    }

    pub(crate) fn test_notice(
        &mut self,
        watch: &presence::Watch,
        notice: &serde_json::Value,
        now: i64,
    ) {
        self.test_notice_on(watch, notice, now, Clock::default());
    }

    pub(crate) fn test_notice_on(
        &mut self,
        watch: &presence::Watch,
        notice: &serde_json::Value,
        now: i64,
        clock: Clock,
    ) {
        let bytes = serde_json::to_vec(notice).unwrap();
        if watch.mode().results() {
            let computer = watch.plan().target_fingerprint().to_owned();
            let visit = self.computers[&computer]
                .watch
                .as_ref()
                .unwrap()
                .visit
                .clone();
            let monotonic = Instant::now();
            self.presence_received(
                &computer,
                &visit,
                watch.mode(),
                &bytes,
                (ReceiptClock::new(now, monotonic), None),
                (now, monotonic, clock),
            );
        } else {
            self.presence_event(watch, &bytes, now, clock);
        }
    }

    /// What is waiting for the connection, in order, by kind.
    pub(crate) fn test_planned(&self) -> Vec<&'static str> {
        self.planned
            .iter()
            .map(|work| match work {
                Planned::Run(Action::Key(..)) => "key",
                Planned::Run(Action::Confirm(..)) => "confirm",
                Planned::Run(Action::ReadStatus(..)) => "status",
                Planned::Run(Action::RegisterWithVault(..)) => "vault",
                Planned::Run(Action::Remove(..)) => "remove",
                Planned::Local(LocalAction::Key(..)) => "local key",
                Planned::Local(LocalAction::Status(..)) => "local status",
                Planned::Local(LocalAction::Register(..)) => "local register",
                Planned::Local(LocalAction::Remove(..)) => "local remove",
                Planned::Local(LocalAction::Look(..)) => "local look",
                Planned::Local(LocalAction::VaultStatus(..)) => "vault key status",
                Planned::Local(LocalAction::VaultCreate(..)) => "vault key create",
                Planned::Local(LocalAction::VaultDelete(..)) => "vault key delete",
                Planned::Look => "look",
                Planned::MakeForPairing => "make key",
                Planned::Sign { .. } => "sign",
                Planned::Answer(..) => "answer",
                Planned::DeleteKeys(_) => "delete keys",
                Planned::ReadStatus(_) => "read status",
                Planned::WakeIn(_) => "wake",
                Planned::VaultSign { .. } => "vault sign",
                Planned::VaultSend(..) => "vault send",
                Planned::Choice(..) => "choice",
                Planned::SettingsSign { .. } => "settings sign",
                Planned::LastingSign { .. } => "lasting sign",
                Planned::SecondSign { .. } => "second key sign",
                Planned::PageSign { .. } => "page sign",
            })
            .collect()
    }

    /// Takes the first planned registration call, as the source would run it.
    pub(crate) fn test_take_action(&mut self) -> Option<Action> {
        let at = self
            .planned
            .iter()
            .position(|work| matches!(work, Planned::Run(..)))?;
        match self.planned.remove(at) {
            Planned::Run(action) => Some(action),
            _ => None,
        }
    }

    /// Takes the local registration request leaving for Connected Devices.
    pub(crate) fn test_take_local_register(
        &mut self,
    ) -> Option<(alfonso_core::approval_registration::Ticket, String)> {
        let at = self
            .planned
            .iter()
            .position(|work| matches!(work, Planned::Local(LocalAction::Register(..))))?;
        match self.planned.remove(at) {
            Planned::Local(LocalAction::Register(ticket, _)) => {
                let (found, _) = store::look(&self.store, &self.opener);
                let Slot::Found(key) = found.approval else {
                    panic!("the registration needs a key")
                };
                Some((ticket, hex::encode(key.fingerprint())))
            }
            _ => unreachable!(),
        }
    }

    pub(crate) fn test_local_orphaned(
        &self,
        ticket: &alfonso_core::approval_registration::Ticket,
    ) -> bool {
        self.orphaned(ticket)
    }

    /// Plays the registration reply and, if requested, its confirming read.
    pub(crate) fn test_local_registered(
        &mut self,
        ticket: &alfonso_core::approval_registration::Ticket,
        reply: Result<
            alfonso_core::wire::paired_approval::local::LocalRegistration,
            Failure<ConfirmRefusal>,
        >,
    ) {
        use alfonso_core::wire::paired_approval::local::LocalStatus;
        let registered = reply.as_ref().ok().cloned();
        let next = self.registration_changed(|rules| {
            rules.local_register_finished(ticket, reply, Instant::now())
        });
        match (next, registered) {
            (Some(LocalAction::Status(read, _)), Some(registered)) => {
                self.registration_changed(|rules| {
                    rules.local_status_finished(&read, Ok(LocalStatus::Registered(registered)))
                });
            }
            (next, _) => self.plan_local(next),
        }
    }

    /// Answers a planned confirm as Connected Devices did.
    pub(crate) fn test_confirmed(
        &mut self,
        ticket: &alfonso_core::approval_registration::Ticket,
        reply: Result<
            alfonso_core::wire::paired_approval::registration::ConfirmReply,
            Failure<ConfirmRefusal>,
        >,
    ) {
        let next = self.registration_changed(|rules| {
            rules.confirm_finished(ticket, reply, std::time::Instant::now())
        });
        self.settled(next);
    }

    /// The facts this desktop registered under, once it is registered.
    pub(crate) fn test_registered(
        &self,
        computer: &str,
    ) -> Option<alfonso_core::wire::paired_approval::registration::RegisteredFacts> {
        Some(self.registration.presence_binding(computer)?.facts)
    }

    /// This desktop's approval key's fingerprint, in hex.
    pub(crate) fn test_fingerprint(&self) -> String {
        self.approval_fingerprint.clone().unwrap_or_default()
    }

    /// Runs the first planned signature as the source would, or cancels it
    /// as a person cancelling the system's check would, and settles it.
    pub(crate) fn test_sign(&mut self, cancel: bool, now: i64) {
        self.test_sign_on(cancel, now, Clock::default());
    }

    pub(crate) fn test_sign_on(&mut self, cancel: bool, now: i64, clock: Clock) {
        let at = self
            .planned
            .iter()
            .position(|work| matches!(work, Planned::Sign { .. }))
            .expect("a planned signature");
        let Planned::Sign { job, unsigned, key } = self.planned.remove(at) else {
            unreachable!()
        };
        let result = if cancel { job.cancel() } else { job.run() };
        let why = unsigned.lock().ok().and_then(|mut held| held.take());
        self.signed(key, result, why, now, clock);
    }

    /// Settles the first planned answer with `reply`, as its call came back.
    pub(crate) fn test_answer(&mut self, reply: Result<Vec<u8>, CallError>, now: i64) {
        let at = self
            .planned
            .iter()
            .position(|work| matches!(work, Planned::Answer(..)))
            .expect("a planned answer");
        let Planned::Answer(_, receipt, key, _) = self.planned.remove(at) else {
            unreachable!()
        };
        self.answered(key, &receipt, reply, now, Clock::default());
    }

    /// Simulate a reply to the planned signed answer without running a write.
    pub(crate) fn test_answer_dispatched(&mut self, computer: &str, now: i64) -> serde_json::Value {
        let at = self
            .planned
            .iter()
            .position(|work| matches!(work, Planned::Answer(..)))
            .unwrap();
        let Planned::Answer(plan, receipt, key, _) = self.planned.remove(at) else {
            unreachable!()
        };
        let params = plan.for_test_connection(Some(computer)).unwrap().1.clone();
        self.presence
            .short_answer_dispatched(&receipt, &params, Instant::now());
        self.answered(key, &receipt, Ok(b"{}".to_vec()), now, Clock::default());
        params
    }

    /// What Connected Devices said in a status read sent after `writes`.
    pub(crate) fn test_status(
        &mut self,
        computer: &str,
        writes: u64,
        reply: Result<StatusReply, Failure<StatusRefusal>>,
        now: i64,
    ) {
        self.test_read(computer, 2, writes, reply.map(unverified), now);
    }

    /// What Connected Devices on `computer` says it holds now, read over its
    /// computer link generation `link`.
    pub(crate) fn test_status_over(&mut self, computer: &str, link: u64, reply: StatusReply) {
        let writes = self.test_writes(computer);
        self.test_read(computer, link, writes, Ok(unverified(reply)), 0);
    }

    pub(crate) fn test_writes(&self, computer: &str) -> u64 {
        self.computers.get(computer).map_or(0, |held| held.writes)
    }

    /// A registration write starts for `computer`.
    pub(crate) fn test_write(&mut self, computer: &str) {
        self.computers.entry(computer.into()).or_default().writes += 1;
    }

    pub(crate) fn test_status_retry(&self, computer: &str) -> Option<(i64, Duration)> {
        self.computers.get(computer)?.status_retry
    }

    pub(crate) fn test_last_status(&self, computer: &str) -> Option<StatusReply> {
        self.computers.get(computer)?.last_status.clone()
    }

    pub(crate) fn test_drop_requests(&mut self, computer: &str) {
        self.drop_requests(computer);
        self.changed();
    }

    pub(crate) fn test_reopen(&mut self, computer: &str, reopen: Option<(i64, Duration)>) {
        self.computers.entry(computer.into()).or_default().reopen = reopen;
    }

    pub(crate) fn test_reopen_of(&self, computer: &str) -> Option<(i64, Duration)> {
        self.computers.get(computer)?.reopen
    }

    /// Answers a planned Turn off with no reply at all: it may have gone.
    pub(crate) fn test_removal_lost(&mut self, computer: &str) {
        let Some(Action::Remove(ticket, _)) = self.test_take_action() else {
            panic!("Turn off plans one removal");
        };
        self.removed(&ticket, computer, None, vec![computer.to_owned()]);
    }

    /// Answers a planned Turn off as Connected Devices did: removed.
    pub(crate) fn test_removed(&mut self, computer: &str) {
        let Some(Action::Remove(ticket, _)) = self.test_take_action() else {
            panic!("Turn off plans one removal");
        };
        let reply = alfonso_core::wire::paired_approval::registration::RemoveReply::Removed;
        self.removed(
            &ticket,
            computer,
            Some(Ok(reply)),
            vec![computer.to_owned()],
        );
    }
}

/// The store work a deletion or a repair runs, against a key store in
/// memory: each deletes only what the store still holds exactly as planned,
/// and changes to the store take turns.
#[cfg(test)]
mod store_changes {
    use super::*;
    use alfonso_approval_key::{
        GuardKind, KeyForm, KeyKind as StoredKind,
        memory::{Failure as Injected, MemoryStore},
    };

    fn in_memory() -> (MemoryStore, store::Store, store::Opener) {
        let memory = MemoryStore::default();
        let opener =
            store::Opener::Memory(memory.clone(), KeyForm::P256, GuardKind::BiometryOrPassword);
        (memory, store::Store::default(), opener)
    }

    /// Both keys made, and what a look at them finds.
    fn made(memory: &MemoryStore, store: &store::Store, opener: &store::Opener) -> Keys {
        let opened = memory.open(KeyForm::P256, GuardKind::BiometryOrPassword);
        opened.make_approval_if_absent(&store::slot()).unwrap();
        opened.make_deposit_if_absent(&store::slot()).unwrap();
        let (keys, _) = store::look(store, opener);
        assert!(matches!(keys.approval, Slot::Found(_)));
        assert!(matches!(keys.deposit, Slot::Found(_)));
        keys
    }

    /// The approval key left with its public record and no private key.
    fn half_made(memory: &MemoryStore) {
        let opened = memory.open(KeyForm::P256, GuardKind::BiometryOrPassword);
        memory
            .fail_next(
                &store::slot(),
                StoredKind::Approval,
                Injected::PartialDelete,
            )
            .unwrap();
        assert!(opened.delete(&store::slot(), StoredKind::Approval).is_err());
    }

    #[test]
    fn a_store_turn_waits_for_the_window_and_changes_nothing_when_it_closes() {
        use std::{sync::mpsc, thread};
        // Stop between queuing the question and taking it. Closing the
        // window drops the inbox, so the store must not wait for an answer
        // or take a missing one as permission to proceed.
        for close in [true, false] {
            let (memory, store, opener) = in_memory();
            let planned = made(&memory, &store, &opener);
            let changes = StoreChanges::default();
            let (wake, awoken) = mpsc::channel();
            let (send, inbox) = mpsc::channel();
            let out = crate::source::Out {
                send,
                waker: Arc::new(move || wake.send(()).unwrap()),
            };
            let (done, ended) = mpsc::channel();
            let job = {
                let (store, opener, changes, planned) = (
                    store.clone(),
                    opener.clone(),
                    changes.clone(),
                    planned.clone(),
                );
                thread::spawn(move || {
                    let result = delete_in_turn(&changes, &store, &opener, || {
                        ask_window(&out, move |_| planned)
                    });
                    done.send(result.is_some()).unwrap();
                })
            };
            awoken.recv_timeout(Duration::from_secs(5)).unwrap();
            assert!(changes.try_take().is_none());
            assert_eq!(store::look(&store, &opener).0, planned);
            if close {
                drop(inbox);
            } else {
                let change = inbox.try_recv().unwrap();
                let mut data = Data::new(alfonso_core::wire::Link::Unavailable("offline".into()));
                (change.apply)(&mut data, 0);
            }
            assert_eq!(ended.recv_timeout(Duration::from_secs(5)).unwrap(), !close);
            job.join().unwrap();
            assert!(changes.try_take().is_some());
            let (found, _) = store::look(&store, &opener);
            if close {
                assert_eq!(found, planned);
            } else {
                assert_eq!(found.approval, Slot::Missing);
                assert_eq!(found.deposit, Slot::Missing);
            }
        }
    }

    #[test]
    fn a_deletion_removes_the_keys_only_while_the_store_holds_exactly_what_was_planned() {
        // Nothing changed: both keys go.
        let (memory, store, opener) = in_memory();
        let planned = made(&memory, &store, &opener);
        let changes = StoreChanges::default();
        let (after, _) = delete_if_unchanged(&changes.take(), &store, &opener, &planned);
        assert_eq!(after.approval, Slot::Missing);
        assert_eq!(after.deposit, Slot::Missing);

        // The approval key was made again since: neither key goes.
        let (memory, store, opener) = in_memory();
        let planned = made(&memory, &store, &opener);
        let opened = memory.open(KeyForm::P256, GuardKind::BiometryOrPassword);
        opened.delete(&store::slot(), StoredKind::Approval).unwrap();
        opened.make_approval_if_absent(&store::slot()).unwrap();
        let (now, _) = store::look(&store, &opener);
        assert_ne!(now, planned);
        let (after, _) = delete_if_unchanged(&changes.take(), &store, &opener, &planned);
        assert_eq!(after, now, "a changed key is kept, and so is the other");

        // The store couldn't be read as the deletion began: nothing goes.
        let (memory, store, opener) = in_memory();
        let planned = made(&memory, &store, &opener);
        memory
            .fail_next(
                &store::slot(),
                StoredKind::Approval,
                Injected::FindUnavailable,
            )
            .unwrap();
        let (after, _) = delete_if_unchanged(&changes.take(), &store, &opener, &planned);
        assert!(matches!(after.approval, Slot::Blocked(_)));
        assert_eq!(store::look(&store, &opener).0, planned, "both keys kept");
    }

    #[test]
    fn a_repair_deletes_nothing_unless_the_slot_is_still_half_made() {
        let changes = StoreChanges::default();
        let repair = KeyAction::RepairHalfMade(None);

        // Still half-made: what is left goes and a whole key is made.
        let (memory, store, opener) = in_memory();
        made(&memory, &store, &opener);
        half_made(&memory);
        assert_eq!(
            store::look(&store, &opener).0.approval,
            Slot::HalfMade(None)
        );
        let (result, after, _) =
            make_key(&changes.take(), &store, &opener, KeyKind::Approval, repair);
        let Ok(MadeKey::Approval(key)) = result else {
            panic!("the repair made a key");
        };
        assert_eq!(after.approval, Slot::Found(key));

        // Whole again, or gone, by the time the repair begins: nothing is
        // deleted or made.
        for gone in [false, true] {
            let (memory, store, opener) = in_memory();
            let before = made(&memory, &store, &opener);
            if gone {
                memory
                    .open(KeyForm::P256, GuardKind::BiometryOrPassword)
                    .delete(&store::slot(), StoredKind::Approval)
                    .unwrap();
            }
            let (now, _) = store::look(&store, &opener);
            let (result, after, _) =
                make_key(&changes.take(), &store, &opener, KeyKind::Approval, repair);
            assert_eq!(result.err(), Some(KeyFailure::Backend));
            assert_eq!(after, now);
            assert_eq!(store::look(&store, &opener).0, now);
            assert_eq!(after.deposit, before.deposit);
        }

        // A repair planned for a slot that named its public key never
        // matches the store, which names none: nothing is deleted.
        let (memory, store, opener) = in_memory();
        made(&memory, &store, &opener);
        half_made(&memory);
        let (result, after, _) = make_key(
            &changes.take(),
            &store,
            &opener,
            KeyKind::Approval,
            KeyAction::RepairHalfMade(Some([3; 32])),
        );
        assert_eq!(result.err(), Some(KeyFailure::Backend));
        assert_eq!(after.approval, Slot::HalfMade(None));
    }

    /// Each change asks the rules whether it still goes ahead only once it
    /// holds the store, so no other change runs between their answer and its
    /// work, and it lets go of the store when it ends.
    #[test]
    fn each_change_asks_to_begin_only_while_it_holds_the_store() {
        let changes = StoreChanges::default();
        let held = changes.take();
        assert!(
            changes.try_take().is_none(),
            "no second change while one holds the store"
        );
        drop(held);

        // A deletion told to go ahead deletes exactly the keys it was given.
        let (memory, store, opener) = in_memory();
        let planned = made(&memory, &store, &opener);
        let (after, _) = delete_in_turn(&changes, &store, &opener, || {
            assert!(
                changes.try_take().is_none(),
                "the store is held while the rules are asked"
            );
            Some(planned.clone())
        })
        .expect("the deletion began");
        assert_eq!(after.approval, Slot::Missing);
        assert_eq!(after.deposit, Slot::Missing);
        assert!(changes.try_take().is_some(), "the store is let go");

        // Told it no longer goes ahead, it deletes nothing.
        let (memory, store, opener) = in_memory();
        let planned = made(&memory, &store, &opener);
        assert!(delete_in_turn(&changes, &store, &opener, || None).is_none());
        assert_eq!(store::look(&store, &opener).0, planned);
        assert!(changes.try_take().is_some());

        // A repair likewise.
        let (memory, store, opener) = in_memory();
        made(&memory, &store, &opener);
        half_made(&memory);
        let repair = KeyAction::RepairHalfMade(None);
        let refused = key_in_turn(&changes, &store, &opener, KeyKind::Approval, repair, || {
            assert!(changes.try_take().is_none());
            false
        });
        assert!(refused.is_none());
        assert_eq!(
            store::look(&store, &opener).0.approval,
            Slot::HalfMade(None)
        );
        let (result, after, _) =
            key_in_turn(&changes, &store, &opener, KeyKind::Approval, repair, || {
                assert!(changes.try_take().is_none());
                true
            })
            .expect("the repair began");
        assert!(matches!(result, Ok(MadeKey::Approval(_))));
        assert!(matches!(after.approval, Slot::Found(_)));
        assert!(changes.try_take().is_some());
    }
}
