//! Who may finish a set-up that waits for a typed confirmation, and what
//! every other screen shows meanwhile.
//!
//! A set-up press starts a chain of steps (making a key, registering it,
//! then the vault): a paired computer's Set up or Set up again, or this
//! computer's own Set up. The seat of that press owns the chain: the
//! window, the surface the press was made on (the approvals row in one
//! Computers pane, a paired card, or the "Confirm it's you" dialog) and the
//! control. When Connected Devices asks for a typed confirmation, only that
//! surface shows its words with Confirm and Cancel, and only a Confirm or
//! Cancel drawn there for that very attempt acts on it. Every other surface
//! is an observer: it says where to finish ([`Observer`]) and offers nothing
//! for that attempt. An observer never extends, inherits or cancels a chain.
//!
//! When the owning surface goes (its row is collapsed or hidden, its pane
//! leaves Computers, its card or dialog closes, or its window closes), the
//! chain stops where it stands: a waiting confirmation is forgotten with
//! nothing sent, a step still out is set aside as possibly applied, so the
//! keys stay protected until a read says what it left, and no further step
//! goes out. A confirmation no live seat owns is forgotten the same way.

use std::collections::BTreeMap;

use alfonso_core::approval_registration::{
    LocalNote, LocalState, LocalTarget, Permission, PermissionNote, PreparedLocal,
    PreparedSetupAgain, Ticket,
};
use alfonso_core::gate::{Operation, Press};
use alfonso_core::panes::approval_key::{KeyState, Observer, RowAction};
use alfonso_core::panes::computers::LOCAL_ROW;
use alfonso_core::panes::computers::approvers::Own;
use alfonso_core::wire::paired_approval::PairingFacts;
use alfonso_core::wire::paired_approval::registration::StatusReply;

use super::{ApprovalKeys, View, presses};
use crate::dialog::Dialog;
use crate::state::{App, WindowId};
use crate::views::Component;

pub(crate) fn here_approver(s: &App) -> Option<Own> {
    let keys = &s.data.approval_keys;
    let view = keys.here_view();
    if view.state != LocalState::On || !matches!(view.key, KeyState::Found { .. }) {
        return None;
    }
    // On establishes that Connected Devices registered the key we hold. The
    // vault's own key, if any, belongs to the vault rather than to this app.
    if view.vault {
        return None;
    }
    s.data.approvers.own(keys.approval_fingerprint.as_deref()?)
}

impl ApprovalKeys {
    /// The fingerprint of the approval key this app signs with, if it has one.
    pub(crate) fn own_fingerprint(&self) -> Option<&str> {
        self.approval_fingerprint.as_deref()
    }

    pub(crate) fn scene_own_approver(&mut self, fingerprint: &str) {
        if self.here_scene.is_some() {
            self.approval_fingerprint = Some(fingerprint.to_owned());
            self.changed();
        }
    }
}

pub(in crate::source::approval_key) mod grant_setup;
pub(crate) use grant_setup::{GrantControl, capture_grant};

/// A set-up that one press started and that may wait for a typed
/// confirmation.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Chain {
    /// A paired computer's set-up, by the computer's fingerprint.
    SetUp(String),
    /// A paired computer's Set up again, by the computer's fingerprint.
    SetUpAgain(String),
    /// This computer's own set-up with its Connected Devices.
    Here,
}

impl Chain {
    /// The Computers row the chain belongs to, by its id there.
    pub(super) fn row(&self) -> &str {
        match self {
            Self::SetUp(computer) | Self::SetUpAgain(computer) => computer,
            Self::Here => LOCAL_ROW,
        }
    }

    /// The chains a Computers row can own, by the row's id.
    fn of_row(row: &str) -> Vec<Self> {
        if row == LOCAL_ROW {
            vec![Self::Here]
        } else {
            vec![
                Self::SetUp(row.to_owned()),
                Self::SetUpAgain(row.to_owned()),
            ]
        }
    }
}

/// Where in a window a control that can start or finish set-up is drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Surface {
    /// The approvals row in the Computers pane with this number.
    Row(u64),
    /// The paired card with this id, open in the ask dialog.
    Card(String),
    CatalogReview(u64),
    ConnectionRule(u64),
    PermissionConfirm(u64),
    /// One opening of a permission review, not the ordinary approval card.
    Grant {
        serial: u64,
        id: String,
    },
    /// The "Confirm it's you" dialog for this presence request, by its
    /// computer and request id.
    Dialog((String, String)),
    /// The review of a limit for all computers, in this opening.
    Limit(crate::source::settings_reads::shared::Owner),
}

/// The window, surface and control a press was made on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Seat {
    pub(crate) window: WindowId,
    pub(crate) surface: Surface,
    pub(crate) control: String,
}

/// One chain's owner and where the chain stands.
struct Owned {
    seat: Seat,
    /// The chain's newest step. A typed confirmation answered it, when one
    /// waits; cancelling it sets aside the step still out.
    ticket: Ticket,
    /// The owning surface went: nothing of the chain goes out any more.
    gone: bool,
    grant: Option<grant_setup::Attempt>,
}

/// The owner of each chain under way.
#[derive(Default)]
pub(crate) struct Owners(
    BTreeMap<Chain, Owned>,
    Vec<grant_setup::KeyReply>,
    grant_setup::Rereads,
);

impl ApprovalKeys {
    /// A press on `seat` started `chain` with the step `ticket`. The seat
    /// owns it from now on, in place of any earlier chain on the same row.
    pub(super) fn started(&mut self, chain: Chain, seat: Seat, ticket: &Ticket) {
        let row = chain.row().to_owned();
        self.owners.0.retain(|held, _| held.row() != row);
        self.owners.0.insert(
            chain,
            Owned {
                seat,
                ticket: ticket.clone(),
                gone: false,
                grant: None,
            },
        );
        self.changed();
    }

    /// The rules planned the paired step `ticket`. Paired status reads made
    /// in the background never come this way, so every step planned for a
    /// computer whose chain is under way continues that chain.
    pub(super) fn continued(&mut self, ticket: &Ticket) {
        for (chain, owned) in &mut self.owners.0 {
            if matches!(chain, Chain::SetUp(computer) | Chain::SetUpAgain(computer)
                if computer == ticket.computer())
            {
                owned.ticket = ticket.clone();
            }
        }
    }

    /// The rules planned this computer's own key work or registration
    /// `ticket`. Reads are left out: a background read can go while a
    /// confirmation waits, and must not take its place as the newest step.
    pub(super) fn continued_here(&mut self, ticket: &Ticket) {
        if let Some(owned) = self.owners.0.get_mut(&Chain::Here) {
            owned.ticket = ticket.clone();
        }
    }

    /// Whether this computer's registration `ticket` belongs to a chain
    /// whose owner went, so it must not go out.
    pub(super) fn orphaned(&self, ticket: &Ticket) -> bool {
        self.owners
            .0
            .get(&Chain::Here)
            .is_some_and(|owned| owned.gone && owned.ticket == *ticket)
    }

    /// `chain` ended where its owner ended it: nothing of it is out or waits.
    pub(super) fn ended(&mut self, chain: &Chain) {
        if let Some(owned) = self.owners.0.remove(chain) {
            self.grant_setup_over(chain, &owned);
        }
        self.changed();
    }

    /// A press on the row `row` other than set-up began: whatever set-up
    /// chain the row had is over, so nothing that press plans continues it.
    pub(super) fn row_moved_on(&mut self, row: &str) {
        self.owners.0.retain(|chain, _| chain.row() != row);
    }

    /// The typed confirmation waiting for `chain`: the attempt it answered,
    /// or none inside while one waits that no chain here started.
    pub(super) fn attempt(&self, chain: &Chain) -> Option<Option<Ticket>> {
        let rules = &self.registration;
        match chain {
            Chain::SetUp(computer) => {
                rules.confirmation_summary(computer)?;
                // The rules keep set-up's attempt to themselves. It is the
                // chain's newest step, once that step has been answered.
                Some(
                    self.owners
                        .0
                        .get(chain)
                        .filter(|owned| !rules.is_out(&owned.ticket))
                        .map(|owned| owned.ticket.clone()),
                )
            }
            Chain::SetUpAgain(computer) => rules
                .setup_again_confirmation(computer)
                .map(|(attempt, _)| Some(attempt.clone())),
            Chain::Here => rules
                .local_confirmation()
                .map(|(attempt, _)| Some(attempt.clone())),
        }
    }

    /// The seat that owns the typed confirmation waiting for `chain`: none
    /// while none waits, and none inside while one waits that no live seat
    /// owns.
    fn owner_of(&self, chain: &Chain) -> Option<Option<&Seat>> {
        let attempt = self.attempt(chain)?;
        Some(
            self.owners
                .0
                .get(chain)
                .filter(|owned| !owned.gone && attempt.as_ref() == Some(&owned.ticket))
                .map(|owned| &owned.seat),
        )
    }

    /// Whether `seat` owns `chain` and the typed confirmation that answered
    /// `attempt` still waits for it: Confirm acts only then, on the very
    /// control that started the chain.
    pub(super) fn owns(&self, chain: &Chain, seat: &Seat, attempt: &Ticket) -> bool {
        if matches!(seat.surface, Surface::Grant { .. }) {
            return self.owned_on(chain, seat, attempt);
        }
        self.owner_of(chain) == Some(Some(seat))
            && self.attempt(chain) == Some(Some(attempt.clone()))
    }

    /// Whether `seat`'s surface, in its window, owns `chain` and the typed
    /// confirmation that answered `attempt` still waits: Cancel beside the
    /// owner's Confirm acts only then.
    pub(super) fn owned_on(&self, chain: &Chain, seat: &Seat, attempt: &Ticket) -> bool {
        self.owner_of(chain)
            .flatten()
            .is_some_and(|owner| owner.window == seat.window && owner.surface == seat.surface)
            && self.attempt(chain) == Some(Some(attempt.clone()))
    }

    /// Whether `seat` owns the typed confirmation of this computer's own
    /// set-up that answered `attempt`.
    pub(crate) fn owns_local(&self, seat: &Seat, attempt: &Ticket) -> bool {
        self.owns(&Chain::Here, seat, attempt)
    }

    /// The attempt of the typed confirmation waiting for one of `chains`
    /// that `surface` in `window` owns, with its chain.
    fn owned_attempt(
        &self,
        chains: &[Chain],
        window: WindowId,
        surface: &Surface,
    ) -> Option<(Chain, Ticket)> {
        chains.iter().find_map(|chain| {
            let owner = self.owner_of(chain)??;
            if owner.window != window || owner.surface != *surface {
                return None;
            }
            Some((chain.clone(), self.attempt(chain)??))
        })
    }

    /// Whether a step of `chain` is out or its typed confirmation waits.
    fn alive(&self, chain: &Chain, owned: &Owned) -> bool {
        let waits = self.attempt(chain) == Some(Some(owned.ticket.clone()));
        match chain {
            Chain::SetUp(_) | Chain::SetUpAgain(_) => {
                waits || self.registration.is_out(&owned.ticket)
            }
            Chain::Here => {
                waits
                    || self.registration.local_state() == Some(LocalState::SettingUp)
                    || owned.grant.is_some() && self.registration.local_read_out(&owned.ticket)
            }
        }
    }

    /// The owner of `chain` went: a typed confirmation waiting for it is
    /// forgotten with nothing sent, a paired step still out is set aside as
    /// possibly applied, and this computer's registration that key work
    /// would lead to doesn't go ([`Self::orphaned`]).
    fn depart(&mut self, chain: &Chain) {
        let Some(owned) = self.owners.0.get_mut(chain) else {
            return;
        };
        owned.gone = true;
        let ticket = owned.ticket.clone();
        // Let handed-off grant setup work report its actual result. The
        // dispatch check stops any unsent follow-up from the retired owner.
        if owned.grant.is_some() && self.attempt(chain) != Some(Some(ticket.clone())) {
            self.changed();
            return;
        }
        match chain {
            Chain::SetUp(_) => self.registration_changed(|rules| rules.cancel(&ticket)),
            Chain::SetUpAgain(_) => {
                if !self.registration_changed(|rules| rules.cancel_setup_again(&ticket)) {
                    self.registration_changed(|rules| rules.cancel(&ticket));
                }
            }
            Chain::Here => {
                self.registration_changed(|rules| rules.cancel_local_confirmation(&ticket));
            }
        }
        self.changed();
    }

    /// Every chain `window` owns stops where it stands: the window closes.
    pub(super) fn window_closing(&mut self, window: WindowId) {
        let owned: Vec<Chain> = self
            .owners
            .0
            .iter()
            .filter(|(_, owned)| !owned.gone && owned.seat.window == window)
            .map(|(chain, _)| chain.clone())
            .collect();
        for chain in owned {
            self.depart(&chain);
        }
        super::first_allow::window_closing(self, window);
    }

    /// Forgets, with nothing sent, every typed confirmation that no live
    /// seat owns: its owner went while the step it answered was out.
    pub(super) fn forget_unowned(&mut self) {
        let mut chains: Vec<Chain> = vec![Chain::Here];
        for computer in self.computers.keys() {
            chains.push(Chain::SetUp(computer.clone()));
            chains.push(Chain::SetUpAgain(computer.clone()));
        }
        for chain in chains {
            if self.owner_of(&chain) != Some(None) {
                continue;
            }
            let attempt = self.attempt(&chain).flatten();
            self.registration_changed(|rules| match (&chain, attempt) {
                (Chain::SetUp(_), Some(attempt)) => rules.cancel(&attempt),
                (Chain::SetUp(computer), None) => rules.cancel_confirmation(computer),
                (Chain::SetUpAgain(_), Some(attempt)) => {
                    rules.cancel_setup_again(&attempt);
                }
                (Chain::Here, Some(attempt)) => {
                    rules.cancel_local_confirmation(&attempt);
                }
                (Chain::SetUpAgain(_) | Chain::Here, None) => {}
            });
            self.changed();
        }
    }
}

/// Runs at each poll: a chain whose steps are all over is forgotten, and
/// one whose owning surface went stops where it stands.
pub(crate) fn sweep(s: &mut App) {
    let chains: Vec<Chain> = s.data.approval_keys.owners.0.keys().cloned().collect();
    for chain in chains {
        let keys = &s.data.approval_keys;
        let Some(owned) = keys.owners.0.get(&chain) else {
            continue;
        };
        if !keys.alive(&chain, owned) {
            let keys = &mut s.data.approval_keys;
            if let Some(owned) = keys.owners.0.remove(&chain) {
                keys.grant_setup_over(&chain, &owned);
            }
            continue;
        }
        if !owned.gone && !present(s, &owned.seat, chain.row()) {
            s.data.approval_keys.depart(&chain);
        }
        grant_setup::sweep(s, &chain);
    }
    s.data.approval_keys.forget_unowned();
}

/// Whether `row` is open in Computers pane `pane` of `window`, on the page
/// that window shows.
fn in_sight(s: &App, window: WindowId, pane: u64, row: &str) -> bool {
    s.shown_panes(window)
        .contains(&(pane, Component::Computers))
        && crate::panes::computers::visible_open(s, window, pane) == Some(row)
}

/// Whether the window `window` names is open and the person's, not a
/// script's or a picture's.
fn persons_window(s: &App, window: WindowId) -> bool {
    s.windows
        .find(window)
        .is_some_and(|held| !held.gate.looks_only())
        && !s.data.approval_keys.look_only
}

/// Whether `dialog` is the dialog for `surface`.
fn shows(s: &App, dialog: &Dialog, surface: &Surface) -> bool {
    match (dialog, surface) {
        (Dialog::Ask(opened), Surface::Card(id)) => opened.id == *id,
        (Dialog::CatalogReview(opened), Surface::CatalogReview(id)) => opened.opening_id() == *id,
        (Dialog::ConnectionRules(opened), Surface::ConnectionRule(id)) => opened.shows_add(*id),
        (Dialog::PermissionConfirm(opened), Surface::PermissionConfirm(id)) => {
            opened.serial() == *id
        }
        (Dialog::Ask(opened), Surface::Grant { serial, id }) => {
            opened.serial() == *serial && opened.id == *id && opened.permission_place(s).is_some()
        }
        (Dialog::Presence(opened), Surface::Dialog(key)) => opened.key == *key,
        (Dialog::Budget(opened), Surface::Limit(owner)) => opened.reviews_limit(*owner),
        _ => false,
    }
}

/// Whether the owner's surface is still there for `row`: its row open in
/// its pane, or its card or dialog open, if under another dialog. A window
/// behind other windows still holds it: only the person closing or leaving
/// that surface ends it.
fn present(s: &App, seat: &Seat, row: &str) -> bool {
    if !persons_window(s, seat.window) {
        return false;
    }
    let window = s.windows.get(seat.window);
    match &seat.surface {
        Surface::Row(pane) => in_sight(s, seat.window, *pane, row),
        surface => {
            (*window.dialog)
                .as_ref()
                .is_some_and(|dialog| shows(s, dialog, surface))
                || window
                    .covered_dialogs
                    .iter()
                    .any(|(dialog, _)| shows(s, dialog, surface))
        }
    }
}

/// Whether `seat`'s surface is on screen for `row` and on top in its window
/// now, so a press on it can be the person's: no dialog covers a row, and a
/// card or dialog is the one on top.
pub(super) fn shown(s: &App, seat: &Seat, row: &str) -> bool {
    if !persons_window(s, seat.window) || !s.windows.get(seat.window).on_screen {
        return false;
    }
    let window = s.windows.get(seat.window);
    match &seat.surface {
        Surface::Row(pane) => window.dialog.is_none() && in_sight(s, seat.window, *pane, row),
        surface => (*window.dialog)
            .as_ref()
            .is_some_and(|dialog| shows(s, dialog, surface)),
    }
}

/// What `surface` in `window` shows while `owner` owns a typed
/// confirmation: nothing different for the owner itself, and otherwise
/// where to finish. One that no live seat owns is about to be forgotten;
/// meanwhile no surface offers it.
fn observer(owner: Option<&Seat>, window: WindowId, surface: &Surface) -> Option<Observer> {
    match owner {
        Some(seat) if seat.window == window && seat.surface == *surface => None,
        Some(seat) if seat.window == window => Some(Observer::SameWindow),
        _ => Some(Observer::OtherWindow),
    }
}

/// What the approvals row for `computer` (a paired computer's fingerprint,
/// or [`LOCAL_ROW`]) in Computers pane `pane` of `which` shows in place of
/// its own words, while a typed confirmation that another surface owns
/// waits for it.
pub(crate) fn row_observer(
    s: &App,
    which: WindowId,
    computer: &str,
    pane: u64,
) -> Option<Observer> {
    let keys = &s.data.approval_keys;
    let _ = keys.seen();
    Chain::of_row(computer)
        .iter()
        .find_map(|chain| observer(keys.owner_of(chain)?, which, &Surface::Row(pane)))
}

/// What paired card `card` from `computer`, open in `which`, shows in
/// place of set-up while a typed confirmation that another surface owns
/// waits for that computer's set-up.
pub(crate) fn card_observer(
    s: &App,
    which: WindowId,
    computer: &str,
    card: &str,
) -> Option<Observer> {
    let keys = &s.data.approval_keys;
    let _ = keys.seen();
    let owner = keys.owner_of(&Chain::SetUp(computer.to_owned()))?;
    observer(owner, which, &Surface::Card(card.to_owned()))
}

/// [`card_observer`] for card `card` on this computer's own list, whose
/// set-up is this computer's own.
pub(crate) fn card_observer_here(s: &App, which: WindowId, card: &str) -> Option<Observer> {
    let keys = &s.data.approval_keys;
    let _ = keys.seen();
    let owner = keys.owner_of(&Chain::Here)?;
    observer(owner, which, &Surface::Card(card.to_owned()))
}

/// The local set-up step a card on this computer's own list can press now:
/// Set up, or Confirm with the attempt whose typed confirmation it answers.
pub(crate) fn local_step(s: &App) -> Option<(PreparedLocal, Option<Ticket>)> {
    let rules = &s.data.approval_keys.registration;
    match rules.local_confirmation() {
        Some((attempt, _)) => Some((rules.prepare_local_confirm()?, Some(attempt.clone()))),
        None => Some((rules.prepare_local_setup()?, None)),
    }
}

/// What the "Confirm it's you" dialog for presence request `request`, open
/// in `which`, shows in place of set-up while a typed confirmation that
/// another surface owns waits for that computer's set-up.
pub(crate) fn dialog_observer(
    s: &App,
    which: WindowId,
    request: &(String, String),
) -> Option<Observer> {
    let keys = &s.data.approval_keys;
    let _ = keys.seen();
    let owner = keys.owner_of(&Chain::SetUp(request.0.clone()))?;
    observer(owner, which, &Surface::Dialog(request.clone()))
}

/// The attempt of the typed confirmation of `computer`'s set-up that
/// `surface` in `which` owns: what its Cancel is drawn for.
pub(crate) fn owned_setup(
    s: &App,
    which: WindowId,
    computer: &str,
    surface: &Surface,
) -> Option<Ticket> {
    let chains = [Chain::SetUp(computer.to_owned())];
    s.data
        .approval_keys
        .owned_attempt(&chains, which, surface)
        .map(|(_, attempt)| attempt)
}

/// A control on a Computers approvals row as it was drawn: its window, pane
/// and row, the action it showed (none for Cancel), and what the row was
/// drawn from. Its press acts only while all of that still holds.
#[derive(Clone, PartialEq)]
pub(crate) struct RowPress {
    window: WindowId,
    surface: Surface,
    row: String,
    action: Option<RowAction>,
    drawn: Drawn,
}

/// What a row's control was drawn from.
#[derive(Clone, PartialEq)]
enum Drawn {
    VaultRetry(alfonso_core::approval_registration::PreparedSetup, Bound),
    /// A paired computer's row: what its screens showed, what was known of
    /// permission approvals there, the attempt of the typed confirmation
    /// this row owns, with its chain, and who and what the control acts on.
    Paired {
        view: View,
        permission: Option<Permission>,
        note: Option<PermissionNote>,
        owned: Option<(Chain, Ticket)>,
        bound: Bound,
    },
    /// Set up again, or its Confirm with the attempt this row owns, as the
    /// rules prepared it, and who and what it acts on.
    Again(PreparedSetupAgain, Option<Ticket>, Bound),
    /// This computer's Set up, Turn off, or Confirm with the attempt this
    /// row owns, as the rules prepared it: for the connection, the read and
    /// the approval slot it was drawn from.
    Local(PreparedLocal, Option<Ticket>),
    /// This computer's row: what it said, the attempt of the typed
    /// confirmation this row owns, the connection to this computer it was
    /// read over, and the approval key the store showed.
    Here {
        state: Option<LocalState>,
        note: Option<LocalNote>,
        owned: Option<Ticket>,
        target: Option<LocalTarget>,
        approval: Option<String>,
    },
    /// The control can do nothing now.
    Nothing,
}

/// Who and what a paired computer's row control acts on, beyond what the
/// row shows. A pairing replaced by one that looks the same, another link,
/// another account device key or another approval key each make a drawn
/// control stale. A background read that answers the same over the same
/// link changes none of it.
#[derive(Clone, PartialEq)]
struct Bound {
    /// The link the poll last found to the computer, and the one the status
    /// the row shows was read over.
    link: Option<u64>,
    read_over: Option<u64>,
    /// The pairing that status names: the computer's static key, this
    /// desktop's device fingerprint there and the pairing id.
    pairing: Option<PairingFacts>,
    /// This desktop's account device key.
    device_key: Option<[u8; 32]>,
    /// The approval key the store last showed, in hex.
    approval: Option<String>,
    /// What Set up, its Confirm or Turn off would ask the gate to let
    /// through: the pairing and the keys, as the rules prepare it.
    operation: Option<Operation>,
}

impl Bound {
    fn of(keys: &ApprovalKeys, computer: &str, action: Option<RowAction>) -> Self {
        let held = keys.computers.get(computer);
        let rules = &keys.registration;
        Self {
            link: held.and_then(|held| held.link),
            read_over: held.and_then(|held| held.replay),
            pairing: held
                .and_then(|held| held.last_status.as_ref())
                .map(|reply| match reply {
                    StatusReply::Registered(facts) => facts.pairing.clone(),
                    StatusReply::None(pairing) => pairing.clone(),
                }),
            device_key: keys.device_key,
            approval: keys.approval_fingerprint.clone(),
            operation: match action {
                Some(RowAction::SetUp | RowAction::Confirm) => rules
                    .prepare_setup(computer)
                    .map(|prepared| prepared.operation()),
                Some(RowAction::TurnOff) => rules
                    .prepare_turn_off(computer)
                    .map(|prepared| prepared.operation()),
                Some(RowAction::SetUpAgain) => rules
                    .prepare_setup_again(computer)
                    .map(|prepared| prepared.operation()),
                None | Some(RowAction::CheckAgain | RowAction::Busy) => None,
            },
        }
    }
}

impl RowPress {
    pub(crate) fn capture_vault_retry(
        s: &App,
        which: WindowId,
        computer: &str,
        pane: u64,
    ) -> Option<Self> {
        let keys = &s.data.approval_keys;
        let prepared = keys.registration.prepare_vault_retry(computer)?;
        Some(Self {
            window: which,
            surface: Surface::Row(pane),
            row: computer.to_owned(),
            action: None,
            drawn: Drawn::VaultRetry(prepared, Bound::of(keys, computer, None)),
        })
    }
    /// The control showing `action` (none for Cancel) on the approvals row
    /// for `computer` in Computers pane `pane` of `which`, as drawn now.
    pub(crate) fn capture(
        s: &App,
        which: WindowId,
        computer: &str,
        pane: u64,
        action: Option<RowAction>,
    ) -> Self {
        Self {
            window: which,
            surface: Surface::Row(pane),
            row: computer.to_owned(),
            action,
            drawn: drawn(
                &s.data.approval_keys,
                which,
                computer,
                &Surface::Row(pane),
                action,
            ),
        }
    }

    /// The person pressed the control, drawn as `control`, in `which`. It
    /// acts only on the surface it was drawn on, while it is in sight and on
    /// top, the row shows it from the same state, no other surface owns a
    /// confirmation waiting there, and the press is a single one by the
    /// person; a stale, covered or repeated press does nothing.
    pub(crate) fn press(&self, s: &mut App, which: WindowId, control: &str, press: Press) {
        if let Some(seat) = self.checked_seat(s, which, control) {
            self.dispatch(s, seat, press);
        }
    }

    fn checked_seat(&self, s: &App, which: WindowId, control: &str) -> Option<Seat> {
        let seat = Seat {
            window: self.window,
            surface: self.surface.clone(),
            control: control.to_owned(),
        };
        if which != self.window
            || !shown(s, &seat, &self.row)
            || Chain::of_row(&self.row).iter().any(|chain| {
                s.data
                    .approval_keys
                    .owner_of(chain)
                    .is_some_and(|owner| observer(owner, which, &self.surface).is_some())
            })
            || !self.still_drawn(&s.data.approval_keys)
        {
            return None;
        }
        Some(seat)
    }

    fn still_drawn(&self, keys: &ApprovalKeys) -> bool {
        if let Drawn::VaultRetry(prepared, bound) = &self.drawn {
            return keys.registration.prepare_vault_retry(&self.row).as_ref() == Some(prepared)
                && Bound::of(keys, &self.row, None) == *bound;
        }
        drawn(keys, self.window, &self.row, &self.surface, self.action) == self.drawn
    }

    /// What Set up, Set up again or Confirm asks the gate to let through,
    /// for a permission review's setup control.
    fn setup_operation(&self) -> Option<Operation> {
        match (&self.drawn, self.action) {
            (Drawn::Paired { bound, .. }, Some(RowAction::SetUp))
            | (
                Drawn::Paired {
                    bound,
                    owned: Some((Chain::SetUp(_), _)),
                    ..
                },
                Some(RowAction::Confirm),
            ) => bound.operation.clone(),
            (Drawn::Again(prepared, None, _), Some(RowAction::SetUpAgain))
            | (Drawn::Again(prepared, Some(_), _), Some(RowAction::Confirm)) => {
                Some(prepared.operation())
            }
            (Drawn::Local(prepared, None), Some(RowAction::SetUp))
            | (Drawn::Local(prepared, Some(_)), Some(RowAction::Confirm)) => {
                Some(prepared.operation())
            }
            _ => None,
        }
    }

    fn dispatch(&self, s: &mut App, seat: Seat, press: Press) {
        let row = self.row.as_str();
        match (&self.drawn, self.action) {
            (Drawn::VaultRetry(prepared, _), None) => {
                presses::retry_vault(s, seat, prepared.clone(), press)
            }
            (Drawn::Paired { .. }, Some(RowAction::SetUp)) => presses::set_up(s, seat, row, press),
            (Drawn::Paired { .. }, Some(RowAction::TurnOff)) => {
                presses::turn_off(s, seat.window, row, &seat.control, press)
            }
            (
                Drawn::Paired {
                    owned: Some((Chain::SetUp(_), attempt)),
                    ..
                },
                Some(RowAction::Confirm),
            ) => presses::confirm_setup(s, seat, row, attempt, press),
            (
                Drawn::Paired {
                    owned: Some((chain, attempt)),
                    ..
                },
                None,
            ) => presses::cancel(s, seat, chain, attempt, press),
            (Drawn::Paired { .. } | Drawn::Here { .. }, Some(RowAction::CheckAgain)) => {
                presses::check_again(s, seat, row, press)
            }
            (
                Drawn::Again(prepared, attempt, _),
                Some(RowAction::SetUpAgain | RowAction::Confirm),
            ) => presses::set_up_again(s, seat, row, prepared.clone(), attempt.as_ref(), press),
            (
                Drawn::Local(prepared, attempt),
                Some(
                    RowAction::SetUp
                    | RowAction::SetUpAgain
                    | RowAction::TurnOff
                    | RowAction::Confirm,
                ),
            ) => presses::local(s, seat, prepared.clone(), attempt.as_ref(), press),
            (
                Drawn::Here {
                    owned: Some(attempt),
                    ..
                },
                None,
            ) => presses::cancel(s, seat, &Chain::Here, attempt, press),
            _ => {}
        }
    }
}

/// What the control showing `action` on `computer`'s row in pane `pane` of
/// `which` is drawn from now.
fn drawn(
    keys: &ApprovalKeys,
    which: WindowId,
    computer: &str,
    surface: &Surface,
    action: Option<RowAction>,
) -> Drawn {
    let rules = &keys.registration;
    let owned = keys.owned_attempt(&Chain::of_row(computer), which, surface);
    let attempt = || owned.as_ref().map(|(_, attempt)| attempt.clone());
    if computer == LOCAL_ROW {
        let prepared = match action {
            Some(RowAction::SetUp) => rules.prepare_local_setup(),
            Some(RowAction::TurnOff) => rules.prepare_local_turn_off(),
            Some(RowAction::Confirm) => rules.prepare_local_confirm(),
            None | Some(RowAction::CheckAgain) => {
                return Drawn::Here {
                    state: rules.local_state(),
                    note: rules.local_note(),
                    owned: attempt(),
                    target: keys.here_target.clone(),
                    approval: keys.approval_fingerprint.clone(),
                };
            }
            Some(RowAction::SetUpAgain) => rules.prepare_local_replace(),
            Some(RowAction::Busy) => None,
        };
        return prepared.map_or(Drawn::Nothing, |prepared| Drawn::Local(prepared, attempt()));
    }
    let again = matches!(owned, Some((Chain::SetUpAgain(_), _)));
    let bound = || Bound::of(keys, computer, action);
    match action {
        Some(RowAction::Busy) => Drawn::Nothing,
        Some(RowAction::SetUpAgain) => rules
            .prepare_setup_again(computer)
            .map_or(Drawn::Nothing, |prepared| {
                Drawn::Again(prepared, None, bound())
            }),
        Some(RowAction::Confirm) if again => rules
            .prepare_setup_again_confirm(computer)
            .map_or(Drawn::Nothing, |prepared| {
                Drawn::Again(prepared, attempt(), bound())
            }),
        _ => Drawn::Paired {
            view: keys.view(computer),
            permission: rules.permission(computer),
            note: rules.permission_note(computer),
            owned,
            bound: bound(),
        },
    }
}
