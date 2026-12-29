//! The cost dialog's life: opening it for one saved API key, the person's
//! edits, the one save its Save sends, and what the vault's answer does.
//! What the dialog may offer, and the exact request it saves, are the
//! coordinator's (`alfonso_core::sign_ins::cost`); the dialog draws the
//! coordinator's words for its opening and keeps only what the person is
//! typing.
//!
//! Opening, editing and closing send nothing but the catalog's read of the
//! units the provider prices, which an open dialog repeats once the catalog
//! trusts a withdrawn list again. Save's own press passes the input gate (a
//! screen reader's after the computer check as well) and then admits the
//! one request the press reviewed, once. A save that went outlives its
//! dialog: its answer still raises the barrier on the key, rereads the
//! list and retires the key's balance.

use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use alfonso_core::gate::Operation;
use alfonso_core::sign_ins::cost::face::{self, Face};
use alfonso_core::sign_ins::cost::{
    AllowanceInput, BalanceWork, Choice, DispatchEffects, DispatchOutcome, DispatchTicket,
    EditDelivery, InventorySequence, LookupTicket, OpeningToken, Owner as WindowOwner, Prepared,
    Reread,
};
use alfonso_core::sign_ins::state::Effect;
use alfonso_core::wire::catalog::charge_units;
use alfonso_core::wire::connectors::cost::Unit;
use alfonso_core::wire::plans;
use rune::{LiveRegion, TextEdit, Tx};

use super::super::{State, route};
use super::dialog::{AMOUNT, UNIT};
use crate::dialog::Dialog;
use crate::dialog::one_holder::Held;
use crate::shown::Shown;
use crate::source::screen_reader::{self, Target};
use crate::state::{App, WindowId};
use crate::ui::action::Painted;

/// The name Save gives the input gate and the computer check.
pub(crate) const SAVE: &str = "save-key-cost";

/// A cost dialog's opening, by the window it is drawn in.
pub(in crate::panes::sign_ins) struct Editing {
    window: WindowId,
    owner: WindowOwner,
    token: OpeningToken,
}

/// A save the vault hasn't answered yet, and the dialog that sent it.
pub(in crate::panes::sign_ins) struct Saving {
    ticket: Arc<DispatchTicket>,
    window: WindowId,
    token: OpeningToken,
}

impl Saving {
    pub(super) fn key(&self) -> &str {
        self.ticket.credential_key()
    }
}

/// Where the dialog is in its one save.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    /// The person may change the choice and save it.
    Editing,
    /// Its save went and the vault hasn't answered: nothing can be changed,
    /// and Close leaves the save to finish.
    Saving,
    /// The vault refused the save because the key had changed, and changed
    /// nothing. The list is read again, and what it says of the key decides
    /// whether the person can press Save once more.
    Rereading,
    /// The opening is over: only Close remains.
    Ended,
    /// Its save was acknowledged, or its connection changed, while another
    /// dialog covered it: it closes as soon as it is on top again, giving
    /// the keyboard back as its own Close does.
    Closing,
}

/// The radio choice a press picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pick {
    Default,
    PayPerUse,
    Covered,
}

/// The binding of the Save button last drawn to the revision it showed.
#[derive(Default)]
pub(crate) struct SaveButton {
    pub(crate) last: Weak<Painted<u64>>,
    pub(crate) revision: u64,
}

/// One cost dialog, over the window it opened in.
pub struct Opened {
    /// The control that opened the dialog, which takes the keyboard back
    /// when it closes.
    pub(crate) return_focus: String,
    owner: WindowOwner,
    key: String,
    token: OpeningToken,
    /// The connection the dialog opened on; none in a scene.
    epoch: Option<u64>,
    /// The allowance's amount as typed, kept while the box is unticked.
    pub(crate) amount: TextEdit,
    unit: Unit,
    /// Whether "Monthly free allowance" was last ticked.
    ticked: bool,
    /// What the coordinator says of the opening, as last drawn.
    pub(crate) drawn: Face,
    /// The choice it opened on.
    began: Choice,
    /// Save would prepare the drawn choice against the current list.
    pub(crate) ready: bool,
    pub(crate) phase: Phase,
    /// What the vault's answer, or a change to the key, came to.
    pub(crate) notice: Option<&'static str>,
    /// The vault's own sentence about a refused save, in the place of
    /// `notice`.
    sentence: Option<String>,
    /// A notice the dialog's own window hasn't said aloud yet.
    announce: Option<&'static str>,
    /// How many times what the dialog shows has changed. A press acts only
    /// in the revision it was drawn for.
    pub(crate) revision: u64,
    pub(crate) save: RefCell<SaveButton>,
    /// Which opening of the dialog this is, for Save's key.
    pub(crate) opening: u64,
    /// Who charges for the key, when the dialog asks how a key that was just
    /// saved is paid rather than changes it. It then offers no default and
    /// no allowance, and nothing is picked at first.
    pub(super) company: Option<String>,
}

impl Opened {
    /// Whether another choice was made and no save of it went out.
    pub(crate) fn holds_changes(&self) -> bool {
        self.phase == Phase::Editing && self.drawn.choice != self.began
    }
}

impl Opened {
    pub(crate) fn key(&self) -> &str {
        &self.key
    }

    /// Whether it asks how a key that was just saved is paid.
    pub(crate) fn asks(&self) -> bool {
        self.company.is_some()
    }

    pub(crate) fn epoch(&self) -> Option<u64> {
        self.epoch
    }

    /// What the vault's answer, or a change to the key, came to, in words.
    pub(crate) fn said(&self) -> Option<&str> {
        self.sentence.as_deref().or(self.notice)
    }

    /// The choice the inputs make with the radio choice `pick`.
    fn choice(&self, pick: Pick) -> Choice {
        match pick {
            Pick::Default => Choice::Default,
            Pick::Covered => Choice::CoveredByPlan,
            Pick::PayPerUse => Choice::PayPerUse(self.ticked.then(|| AllowanceInput {
                amount: self.amount.text.clone(),
                unit: self.unit,
            })),
        }
    }
}

fn opened(s: &App, window: WindowId) -> Option<&Opened> {
    match s.windows.find(window)?.dialog.as_ref()? {
        Dialog::KeyCost(opened) => Some(opened),
        _ => None,
    }
}

fn opened_mut(s: &mut App, window: WindowId) -> Option<&mut Opened> {
    if !s.windows.has(window) {
        return None;
    }
    match s.windows.get_mut(window).dialog.as_mut()? {
        Dialog::KeyCost(opened) => Some(opened),
        _ => None,
    }
}

/// Only replies and connection changes can reach an editor under another
/// dialog. Presses use `opened`, which sees only the top dialog.
fn held<'a>(s: &'a App, window: WindowId, token: &OpeningToken) -> Option<&'a Opened> {
    let state = s.windows.find(window)?;
    state
        .dialog
        .iter()
        .chain(state.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .find_map(|dialog| match dialog {
            Dialog::KeyCost(opened) if opened.token == *token => Some(opened.as_ref()),
            _ => None,
        })
}

/// The cost dialog of `token` in the window `window`, on top or covered,
/// for its save's answer or a connection change to settle.
fn held_mut<'a>(s: &'a mut App, window: WindowId, token: &OpeningToken) -> Option<&'a mut Opened> {
    if opened(s, window).is_some_and(|top| top.token == *token) {
        return opened_mut(s, window);
    }
    s.windows
        .find_mut(window)?
        .covered_dialogs
        .iter_mut()
        .find_map(|(dialog, _)| match dialog {
            Dialog::KeyCost(opened) if opened.token == *token => Some(opened.as_mut()),
            _ => None,
        })
}

/// The windows and tokens of every cost dialog, on top or covered, that
/// isn't over yet.
fn live_openings(s: &App) -> Vec<(WindowId, OpeningToken)> {
    let mut live = Vec::new();
    for window in s.windows.ids() {
        let state = s.windows.get(window);
        for dialog in state
            .dialog
            .iter()
            .chain(state.covered_dialogs.iter().map(|(dialog, _)| dialog))
        {
            if let Dialog::KeyCost(opened) = dialog
                && !matches!(opened.phase, Phase::Ended | Phase::Closing)
            {
                live.push((window, opened.token.clone()));
            }
        }
    }
    live
}

/// Retires the covered cost dialog of `token` in `window`: its editor goes
/// at once, and the dialog closes once it is on top again.
fn retire_covered(s: &mut App, window: WindowId, token: &OpeningToken) {
    let Some(opened) = held_mut(s, window, token) else {
        return;
    };
    let owner = opened.owner;
    opened.phase = Phase::Closing;
    opened.ready = false;
    opened.revision += 1;
    let cost = &mut Shown::quiet(&mut s.panes.sign_ins).cost;
    cost.editing.retain(|opening| opening.token != *token);
    let _ = cost.coordinator.close(owner, token);
}

/// Whether a window asks how a key that was just saved is paid.
pub(super) fn asks_in_sight(s: &App) -> bool {
    s.windows
        .ids()
        .into_iter()
        .any(|window| opened(s, window).is_some_and(Opened::asks))
}

/// Whether a cost dialog is open, or its save waits for the vault's answer.
/// Either needs the vault's list and connection to stay.
pub(crate) fn under_way(state: &State) -> bool {
    !state.cost.editing.is_empty() || !state.cost.saving.is_empty()
}

/// Whether the cost of `key` can be changed here now: a writable API key of
/// this computer the vault lists once and with one value, synced or not, with
/// no save of it unanswered.
/// It reads only, so the row's draw may ask it.
pub(crate) fn can_open(state: &State, key: &str) -> bool {
    let cost = &state.cost;
    !cost.saving.iter().any(|saving| saving.key() == key)
        && cost
            .snapshot(&state.vault)
            .is_some_and(|snapshot| cost.coordinator.can_open(snapshot, key))
}

/// Opens the dialog for `key` over the window `tx` runs in, from the
/// control `from`. When another window holds the key's dialog, that window
/// comes forward instead and nothing opens here. Opening sends only the
/// catalog's read of the provider's priced units.
pub(crate) fn open(s: &mut App, key: &str, from: String, tx: &mut Tx) {
    if tx.key_repeat() || s.forward_to_holder(&Held::KeyCost(key.to_owned()), tx) {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let shown = s.windows.get(window);
    if shown.dialog.is_some() || shown.menu.is_some() {
        return;
    }
    let Some(lookup) = make(s, window, key, from) else {
        return;
    };
    if let Some(lookup) = lookup {
        ask_units(s, window, lookup);
    }
    tx.instant();
}

/// Sends the catalog the read `lookup` of the units a provider prices, for
/// the dialog in `window`.
fn ask_units(s: &mut App, window: WindowId, lookup: LookupTicket) {
    let epoch = Shown::peek(&s.panes.sign_ins).route.epoch();
    if let (Some(epoch), false) = (epoch, s.windows.get(window).gate.looks_only()) {
        let request = lookup.request().clone();
        route::launch_cost(s, epoch, request, move |reply| {
            route::Arrival::CostUnits(epoch, lookup, reply)
        });
    }
}

/// Opens the coordinator's editor for `key` in the window `window` and the
/// dialog over it. Returns the catalog read the opening asks for, if any.
fn make(
    s: &mut App,
    window: WindowId,
    key: &str,
    return_focus: String,
) -> Option<Option<LookupTicket>> {
    let owner = WindowOwner(s.windows.number(window));
    let state = Shown::quiet(&mut s.panes.sign_ins);
    if !can_open(state, key) {
        return None;
    }
    let epoch = state.route.epoch();
    let State { cost, vault, .. } = state;
    let snapshot = cost.snapshot(vault)?;
    let created = cost.coordinator.open(owner, snapshot, key).ok()?;
    let face = cost.coordinator.editor_face(owner, &created.token).ok()?;
    let ready = face.can_save;
    let (amount, unit) = match &face.choice {
        Choice::PayPerUse(Some(input)) => (input.amount.clone(), input.unit),
        _ => (String::new(), Unit::Usd),
    };
    cost.editing.push(Editing {
        window,
        owner,
        token: created.token.clone(),
    });
    let opened = Opened {
        opening: crate::dialog::next_opening(),
        return_focus,
        owner,
        key: key.to_owned(),
        token: created.token,
        epoch,
        amount: TextEdit::new(amount.as_str()),
        unit,
        ticked: matches!(face.choice, Choice::PayPerUse(Some(_))),
        announce: face.withdrawn,
        began: face.choice.clone(),
        drawn: face,
        ready,
        phase: Phase::Editing,
        notice: None,
        sentence: None,
        revision: 0,
        save: RefCell::default(),
        company: None,
    };
    s.open_dialog(window, Dialog::KeyCost(Box::new(opened)));
    Some(created.lookup)
}

/// Opens the dialog over `window` to ask how `key`, which was just saved, is
/// paid. `company` is who would charge for it. Returns whether it opened: the
/// vault's list has to be current. Opening it sends nothing.
pub(in crate::panes::sign_ins) fn ask(
    s: &mut App,
    window: WindowId,
    key: &str,
    company: String,
) -> bool {
    // The units an allowance can be counted in aren't asked for: this dialog
    // offers none.
    if make(s, window, key, String::new()).is_none() {
        return false;
    }
    let Some(opened) = opened_mut(s, window) else {
        return false;
    };
    opened.company = Some(company);
    opened.announce = None;
    true
}

/// Opens the dialog for `key` over the scene's window, which only looks:
/// nothing it shows can send.
pub(crate) fn open_in_scene(s: &mut App, key: &str) {
    let scene = s.windows.id_of(crate::state::SCENE);
    let _ = make(s, scene, key, String::new());
}

/// A scene's edit: the choice the scene shows, as the person's inputs.
pub(crate) fn scene_edit(s: &mut App, pick: Pick, ticked: bool, amount: &str, unit: Unit) {
    let window = s.windows.id_of(crate::state::SCENE);
    if let Some(opened) = opened_mut(s, window) {
        opened.ticked = ticked;
        opened.amount = TextEdit::new(amount);
        opened.unit = unit;
    }
    choose(s, window, pick);
}

/// The amount field's editor in the window `window`, while its dialog
/// takes edits.
pub(crate) fn amount_editor(s: &mut App, window: WindowId) -> Option<&mut TextEdit> {
    if !opened(s, window).is_some_and(|opened| opened.phase == Phase::Editing) {
        return None;
    }
    opened_mut(s, window).map(|opened| &mut opened.amount)
}

/// The radio choice the drawn choice is.
pub(crate) fn picked(choice: &Choice) -> Pick {
    match choice {
        Choice::Default => Pick::Default,
        Choice::PayPerUse(_) => Pick::PayPerUse,
        Choice::CoveredByPlan => Pick::Covered,
    }
}

/// The unit the allowance is counted in, as the person last chose it.
pub(crate) fn unit(opened: &Opened) -> Unit {
    opened.unit
}

/// The radio choice under the pointer or the keyboard.
pub(crate) fn pick(s: &mut App, pick: Pick, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    if choose(s, window, pick) {
        tx.instant();
    }
}

/// Ticks or unticks "Monthly free allowance".
pub(crate) fn toggle_allowance(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = opened_mut(s, window).filter(|opened| opened.phase == Phase::Editing) else {
        return;
    };
    opened.ticked = !opened.ticked;
    if choose(s, window, Pick::PayPerUse) {
        tx.instant();
    }
}

/// The amount field changed in the window `window`.
pub(crate) fn typed(s: &mut App, window: WindowId) {
    if opened(s, window).is_some_and(|opened| opened.ticked) {
        choose(s, window, Pick::PayPerUse);
    }
}

/// The unit menu's pick.
pub(crate) fn pick_unit(s: &mut App, window: WindowId, unit: Unit) {
    // A menu opened before the list was withdrawn offers that list's units.
    let Some(opened) = opened_mut(s, window)
        .filter(|opened| opened.phase == Phase::Editing && opened.drawn.withdrawn.is_none())
    else {
        return;
    };
    opened.unit = unit;
    choose(s, window, Pick::PayPerUse);
}

/// Hands the coordinator the choice `pick` makes with the dialog's inputs,
/// then words the dialog again. Returns whether what it shows changed.
fn choose(s: &mut App, window: WindowId, pick: Pick) -> bool {
    let Some(opened) = opened(s, window).filter(|opened| opened.phase == Phase::Editing) else {
        return false;
    };
    let (owner, token, choice) = (opened.owner, opened.token.clone(), opened.choice(pick));
    let cost = &mut Shown::quiet(&mut s.panes.sign_ins).cost;
    if cost.coordinator.set_choice(owner, &token, choice).is_err() {
        return false;
    }
    refresh(s, window)
}

/// Words the dialog in `window` from its opening as the coordinator holds
/// it now, starting a new revision if anything it shows changed. Returns
/// whether it did. An opening the coordinator has let go of without a
/// save's answer naming it was dropped by a list whose key no longer
/// matches: the dialog says the key changed and can only close.
fn refresh(s: &mut App, window: WindowId) -> bool {
    drop_withdrawn_unit(s, window);
    let Some(opened) = opened(s, window) else {
        return false;
    };
    match opened.phase {
        Phase::Ended | Phase::Closing => return false,
        Phase::Rereading => return reread(s, window),
        Phase::Editing | Phase::Saving => {}
    }
    let state = Shown::peek(&s.panes.sign_ins);
    let face = state
        .cost
        .coordinator
        .editor_face(opened.owner, &opened.token);
    let ready = face.as_ref().is_ok_and(|face| face.can_save) && can_open(state, &opened.key);
    let same = match &face {
        Ok(face) => *face == opened.drawn && ready == opened.ready,
        // A save under way decides what its dialog says when it is
        // answered, even if the list it caused came first.
        Err(_) => opened.phase == Phase::Saving,
    };
    // The dialog is written only when what it shows changes: a write has it
    // built again.
    if same {
        return false;
    }
    let Some(opened) = opened_mut(s, window) else {
        return false;
    };
    match face {
        Ok(face) => {
            // The withdrawn list's notice is said when it appears or its
            // words change, not each time the catalog refuses a read, and
            // never while a notice of the dialog's own stands in its place.
            if !opened.asks() && opened.notice.is_none() && face.withdrawn != opened.drawn.withdrawn
            {
                opened.announce = face.withdrawn;
            }
            opened.drawn = face;
            opened.ready = ready;
        }
        Err(_) => end(opened, face::CHANGED),
    }
    opened.revision += 1;
    true
}

/// Settles a dialog whose save the vault refused because the key had changed,
/// once the list was read again. It says what became of the key and goes on
/// with it as it is now, or ends. Returns whether what it shows changed.
fn reread(s: &mut App, window: WindowId) -> bool {
    let Some(opened) = opened(s, window) else {
        return false;
    };
    let (owner, token) = (opened.owner, opened.token.clone());
    let State { cost, vault, .. } = Shown::peek(&s.panes.sign_ins);
    let came = cost.coordinator.reread(owner, &token);
    let words = match came {
        Ok(None | Some(Reread::Waiting)) => return false,
        Ok(Some(Reread::SameCost)) => face::PRESS_AGAIN,
        Ok(Some(Reread::OtherCost)) => face::COST_ELSEWHERE,
        Err(_) => match cost.snapshot(vault) {
            None => face::VERSIONS_CHANGED,
            Some(list) if list.rows.iter().any(|row| row.id == opened.key) => face::CHANGED,
            Some(_) => face::GONE,
        },
    };
    let Ok(face) = cost.coordinator.editor_face(owner, &token) else {
        if let Some(opened) = opened_mut(s, window) {
            end(opened, words);
            opened.revision += 1;
        }
        return true;
    };
    let ready = face.can_save && can_open(Shown::peek(&s.panes.sign_ins), &opened.key);
    let Some(opened) = opened_mut(s, window) else {
        return false;
    };
    let mut asks_units = false;
    if came == Ok(Some(Reread::OtherCost)) {
        // The question how the key is paid has an answer now. What it was
        // changed to can be more than the question offers, such as an
        // allowance, so the dialog that changes a cost takes its place.
        asks_units = opened.company.take().is_some();
        let allowance = match &face.choice {
            Choice::PayPerUse(allowance) => allowance.as_ref(),
            Choice::Default | Choice::CoveredByPlan => None,
        };
        opened.ticked = allowance.is_some();
        opened.amount = TextEdit::new(allowance.map_or("", |input| input.amount.as_str()));
        opened.unit = allowance.map_or(Unit::Usd, |input| input.unit);
    }
    opened.phase = Phase::Editing;
    opened.drawn = face;
    opened.ready = ready;
    opened.notice = Some(words);
    opened.announce = Some(words);
    opened.revision += 1;
    if asks_units {
        let State { cost, vault, .. } = Shown::quiet(&mut s.panes.sign_ins);
        if let Some(snapshot) = cost.snapshot(vault)
            && let Ok(Some(lookup)) = cost.coordinator.refresh_units(owner, &token, snapshot)
        {
            ask_units(s, window, lookup);
        }
    }
    true
}

/// While the model list is withdrawn, lets go of a unit the person picked
/// from it and didn't save, with the amount typed for it: 500 tokens must not
/// turn into 500 US dollars.
fn drop_withdrawn_unit(s: &mut App, window: WindowId) {
    let Some(opened) = opened(s, window).filter(|opened| opened.phase == Phase::Editing) else {
        return;
    };
    let unit = Shown::peek(&s.panes.sign_ins).cost.coordinator.kept_unit(
        opened.owner,
        &opened.token,
        opened.unit,
    );
    if unit == opened.unit {
        return;
    }
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    opened.unit = unit;
    opened.amount = TextEdit::default();
    let (owner, token) = (opened.owner, opened.token.clone());
    let choice = opened.choice(picked(&opened.drawn.choice));
    let cost = &mut Shown::quiet(&mut s.panes.sign_ins).cost;
    let _ = cost.coordinator.set_choice(owner, &token, choice);
}

/// Tells the coordinator whether Model Catalog has withdrawn its list, after
/// a reply that may have changed it. Once the list is trusted again, each
/// open dialog asks for its units again, since the withdrawal let go of them.
pub(in crate::panes::sign_ins) fn follow_model_list(s: &mut App) {
    let State { cost, vault, .. } = Shown::quiet(&mut s.panes.sign_ins);
    let withdrawn = vault.model_list_withdrawn();
    if !cost.coordinator.set_model_list_withdrawn(withdrawn) || withdrawn {
        return;
    }
    let Some(snapshot) = cost.snapshot(vault) else {
        return;
    };
    let mut lookups = Vec::new();
    for opening in &cost.editing {
        if let Ok(Some(lookup)) =
            cost.coordinator
                .refresh_units(opening.owner, &opening.token, snapshot)
        {
            lookups.push((opening.window, lookup));
        }
    }
    for (window, lookup) in lookups {
        if s.windows.has(window) {
            ask_units(s, window, lookup);
        }
    }
}

/// Ends the dialog's opening with `words`, leaving only Close.
fn end(opened: &mut Opened, words: &'static str) {
    opened.phase = Phase::Ended;
    opened.ready = false;
    opened.notice = Some(words);
    opened.announce = Some(words);
}

/// The exact edit a press on Save reviewed: its window, opening and
/// revision, the connection it went on, and the prepared request, which
/// only the press's own continuation may admit.
struct Pressed {
    window: WindowId,
    owner: WindowOwner,
    token: OpeningToken,
    revision: u64,
    epoch: u64,
    operation: Operation,
    prepared: RefCell<Option<Prepared>>,
}

impl Pressed {
    /// The operation Save in the window `window` still offers: only while
    /// the same opening is that window's dialog at the same revision, on
    /// the same connection, and the coordinator still holds the prepared
    /// edit current.
    fn current(&self, s: &App, window: WindowId) -> Option<Operation> {
        let opened = opened(s, window)?;
        let state = Shown::peek(&s.panes.sign_ins);
        let prepared = self.prepared.borrow();
        (window == self.window
            && opened.token == self.token
            && opened.revision == self.revision
            && opened.phase == Phase::Editing
            && state.route.epoch() == Some(self.epoch)
            && state
                .cost
                .coordinator
                .prepared_is_current(self.owner, prepared.as_ref()?))
        .then(|| self.operation.clone())
    }
}

/// A press on Save, drawn as `shown`. The person's own pointer or keyboard
/// saves at once through the gate; any other press first asks the computer
/// check, and saves once it is confirmed if the dialog still offers the
/// same edit ([`screen_reader::perform`]).
pub(crate) fn save(s: &mut App, tx: &mut Tx, shown: &Painted<u64>) {
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = opened(s, window) else {
        return;
    };
    // Return and the button's activation both refer to the Save last
    // painted, never one a reply has drawn since.
    if !shown.painted()
        || !std::ptr::eq(opened.save.borrow().last.as_ptr(), shown)
        || shown.action != opened.revision
        || opened.phase != Phase::Editing
        || !opened.ready
    {
        return;
    }
    let (owner, token, revision) = (opened.owner, opened.token.clone(), opened.revision);
    let press = s.press_kind(SAVE, tx);
    let State {
        cost, vault, route, ..
    } = Shown::quiet(&mut s.panes.sign_ins);
    let Some(epoch) = route.epoch() else {
        return;
    };
    let Some(snapshot) = cost.snapshot(vault) else {
        return;
    };
    let Ok(review) = cost.coordinator.review(owner, &token) else {
        return;
    };
    let Ok(prepared) = cost.coordinator.prepare(owner, &review, snapshot) else {
        return;
    };
    let pressed = Rc::new(Pressed {
        window,
        owner,
        token,
        revision,
        epoch,
        operation: prepared.operation(),
        prepared: RefCell::new(Some(prepared)),
    });
    let current = {
        let pressed = pressed.clone();
        move |s: &App, window: WindowId| pressed.current(s, window)
    };
    // The key's facts live in the place's own state, which the connection's
    // arrivals don't touch; `current` reads them where the press acts.
    let arrival = |_: &crate::source::Data, _: &alfonso_core::model::Model| true;
    screen_reader::perform(
        s,
        tx,
        SAVE,
        face::SAVE_CHECK.to_owned(),
        press,
        Target::new(current, arrival),
        move |s, tx| commit(s, &pressed, tx),
    );
}

/// Admits the edit the press reviewed, once the gate let the press through,
/// if the dialog still offers it, and sends it.
fn commit(s: &mut App, pressed: &Pressed, tx: &mut Tx) {
    if pressed.current(s, pressed.window).is_none() || !route::can_send_cost(s, pressed.epoch) {
        return;
    }
    let Some(prepared) = pressed.prepared.borrow_mut().take() else {
        return;
    };
    let cost = &mut Shown::quiet(&mut s.panes.sign_ins).cost;
    let Ok(ticket) = cost.coordinator.admit(pressed.owner, prepared) else {
        return;
    };
    let ticket = Arc::new(ticket);
    cost.saving.push(Saving {
        ticket: ticket.clone(),
        window: pressed.window,
        token: pressed.token.clone(),
    });
    // The key's row stops offering Change cost… until the save is answered.
    Shown::apply(&mut s.panes.sign_ins, |_| true);
    if let Some(opened) = opened_mut(s, pressed.window) {
        opened.phase = Phase::Saving;
        opened.ready = false;
        // What it said of an earlier press is no longer so.
        opened.notice = None;
        opened.revision += 1;
    }
    if !route::send_cost_edit(s, pressed.epoch, ticket.clone()) {
        // The connection went between the check and the send: nothing left,
        // and the coordinator hears so at once.
        let mut effects = Vec::new();
        let now = super::monotonic(s);
        answered(s, now, &ticket, EditDelivery::NotDelivered, &mut effects);
        for effect in effects {
            super::super::actions::emit(s, Some(effect), tx);
        }
    }
    tx.instant();
}

/// The catalog's answer to an opening's read of priced units. It says how
/// the catalog's model list stands as well, as every read of the catalog
/// does; `effects` takes the reads that calls for.
pub(in crate::panes::sign_ins) fn units_answered(
    s: &mut App,
    epoch: u64,
    ticket: &LookupTicket,
    reply: route::Reply<'_>,
    effects: &mut Vec<Effect>,
) -> bool {
    let State {
        cost, vault, route, ..
    } = Shown::quiet(&mut s.panes.sign_ins);
    if route.epoch() != Some(epoch) {
        return false;
    }
    let lookup = charge_units::decode_reply(ticket.provider_id(), reply);
    let was_withdrawn = vault.model_list_withdrawn();
    if cost.coordinator.asks_the_current_list(ticket) {
        if reply.is_err_and(plans::withdrawn) {
            vault.withdraw_model_list();
        } else if !matches!(lookup, charge_units::Lookup::Failed(_)) {
            effects.extend(vault.model_list_answered());
        }
    }
    let turned = vault.model_list_withdrawn() != was_withdrawn;
    follow_model_list(s);
    let coordinator = &mut Shown::quiet(&mut s.panes.sign_ins).cost.coordinator;
    let completed = coordinator.complete_units(ticket, lookup);
    if turned {
        // The plan panel shows how the list stands too.
        Shown::apply(&mut s.panes.sign_ins, |_| true);
    }
    if !completed && !turned {
        return false;
    }
    refresh_all(s) || turned
}

/// The vault's answer to a save sent on the connection `epoch`, at `now` on
/// the cost's clock. An answer from an earlier connection is late: that
/// connection's change already settled the save as unknown.
pub(super) fn saved(
    s: &mut App,
    now: u64,
    epoch: u64,
    ticket: &Arc<DispatchTicket>,
    reply: route::Reply<'_>,
    effects: &mut Vec<Effect>,
) -> bool {
    if Shown::peek(&s.panes.sign_ins).route.epoch() != Some(epoch) {
        return false;
    }
    let delivery = match reply {
        Ok(body) => EditDelivery::Delivered(body),
        Err(_) => EditDelivery::NotDelivered,
    };
    answered(s, now, ticket, delivery, effects)
}

/// Settles one save with the coordinator and applies everything that
/// answer calls for. Returns whether one was settled, which changes what
/// the key's row offers and may retire its balance.
fn answered(
    s: &mut App,
    now: u64,
    ticket: &DispatchTicket,
    delivery: EditDelivery<'_>,
    effects: &mut Vec<Effect>,
) -> bool {
    let State { cost, vault, .. } = Shown::quiet(&mut s.panes.sign_ins);
    // An inventory issued at or before the highest list read issued so far
    // can't show what the vault kept; only a later one clears the barrier.
    let highest = InventorySequence(vault.highest_list_sequence());
    let Some(settled) = cost
        .coordinator
        .complete_dispatch(ticket, now, highest, delivery)
    else {
        return false;
    };
    if settled.reread_required {
        effects.push(vault.reread_list());
        // Whether a limit counts the key's calls may have changed with it.
        Shown::quiet(&mut s.data.spending).read_again();
    }
    apply(s, settled);
    true
}

/// What one settled save does: the dialog that sent it closes or says what
/// came of it, wherever it is in its window (on top, or covered by another
/// dialog, which stays), any other opening it ended says the key changed,
/// and the key's balance reads again.
fn apply(s: &mut App, settled: DispatchEffects) {
    let cost = &mut Shown::quiet(&mut s.panes.sign_ins).cost;
    let at = cost
        .saving
        .iter()
        .position(|saving| saving.key() == settled.credential_key);
    let sender = at.map(|at| cost.saving.remove(at));
    if let Some(ticket) = settled.balance_ticket {
        cost.work(BalanceWork::Read(ticket));
    }
    if let Some(sender) = &sender {
        settle(s, sender, settled.outcome, settled.sentence);
    }
    for (window, token) in live_openings(s) {
        if sender.as_ref().is_some_and(|sender| sender.token == token)
            || !settled.openings_ended.contains(&token)
        {
            continue;
        }
        if let Some(opened) = held_mut(s, window, &token) {
            end(opened, face::CHANGED);
            opened.revision += 1;
        }
    }
}

/// Settles the dialog that sent a save with what the save came to. An
/// acknowledged save retires that dialog alone; a check that was declined
/// or unavailable leaves it to edit again while its opening still stands; one
/// refused because the key had changed waits for the list ([`reread`]);
/// anything else ends it with its notice. Nothing is sent again.
fn settle(s: &mut App, sender: &Saving, outcome: DispatchOutcome, sentence: Option<String>) {
    let (window, token) = (sender.window, &sender.token);
    let Some(owner) = held(s, window, token).map(|editor| editor.owner) else {
        return;
    };
    let on_top = opened(s, window).is_some_and(|top| top.token == *token);
    let waits = Shown::peek(&s.panes.sign_ins)
        .cost
        .coordinator
        .reread(owner, token)
        == Ok(Some(Reread::Waiting));
    if waits {
        if let Some(opened) = held_mut(s, window, token) {
            opened.phase = Phase::Rereading;
            opened.revision += 1;
        }
        return;
    }
    let Some(notice) = face::dispatch_notice(outcome) else {
        // Whether routing asks about a key depends on how it is paid.
        crate::source::routing_page::paid::read_again(s);
        if let Some(key) = opened(s, window)
            .filter(|top| on_top && top.asks() && picked(&top.drawn.choice) == Pick::PayPerUse)
            .map(|top| top.key.clone())
        {
            super::super::after_save::paid_per_use(s, window, &key);
        } else if on_top {
            s.close_dialog(window);
        } else {
            retire_covered(s, window, token);
        }
        return;
    };
    // An opening the coordinator let go of meanwhile, by this answer or by
    // a list in which the key changed, can't be edited again.
    let alive = Shown::peek(&s.panes.sign_ins)
        .cost
        .coordinator
        .editor_face(owner, token)
        .is_ok();
    let Some(opened) = held_mut(s, window, token) else {
        return;
    };
    match (notice.ended, alive) {
        (true, _) => {
            end(opened, notice.words);
            opened.sentence = sentence;
        }
        (false, false) => end(opened, face::CHANGED),
        (false, true) => {
            opened.phase = Phase::Editing;
            opened.notice = Some(notice.words);
            opened.announce = Some(notice.words);
        }
    }
    opened.revision += 1;
    // A covered dialog is worded again once it is on top.
    if on_top {
        refresh(s, window);
    }
}

/// The connection changed or went. The coordinator let go of every opening
/// and settled each unanswered save as unknown: the dialog that sent one
/// says so, and every other cost dialog closes, as nothing it showed can be
/// saved any more; one another dialog covers closes once it is on top
/// again. The new connection's own first list read is the reread each
/// settled save asks for, and it clears their barriers.
pub(in crate::panes::sign_ins) fn connection_changed(s: &mut App, settled: Vec<DispatchEffects>) {
    for settled in settled {
        apply(s, settled);
    }
    let cost = &mut Shown::quiet(&mut s.panes.sign_ins).cost;
    cost.saving.clear();
    cost.editing.clear();
    for (window, token) in live_openings(s) {
        if opened(s, window).is_some_and(|top| top.token == token) {
            s.close_dialog(window);
        } else {
            retire_covered(s, window, &token);
        }
    }
}

/// The dialog over the window `window` is going: its opening ends with it.
/// A save it sent goes on and is answered without it.
pub(crate) fn closing(s: &mut App, window: WindowId) {
    let Some((owner, token)) = opened(s, window).map(|opened| (opened.owner, opened.token.clone()))
    else {
        return;
    };
    let cost = &mut Shown::quiet(&mut s.panes.sign_ins).cost;
    cost.editing.retain(|opening| opening.token != token);
    let _ = cost.coordinator.close(owner, &token);
}

/// Each poll: ends the openings whose dialog or window has gone, words each
/// dialog again from its opening, and says a dialog's notice in its own
/// window. Returns whether any dialog changed.
pub(in crate::panes::sign_ins) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let cost = &mut Shown::quiet(&mut s.panes.sign_ins).cost;
    let editing = std::mem::take(&mut cost.editing);
    let (kept, gone): (Vec<_>, Vec<_>) = editing
        .into_iter()
        .partition(|opening| held(s, opening.window, &opening.token).is_some());
    let cost = &mut Shown::quiet(&mut s.panes.sign_ins).cost;
    cost.editing = kept;
    for opening in gone {
        let _ = cost.coordinator.close(opening.owner, &opening.token);
    }
    let changed = refresh_all(s);
    let here = s.windows.id(tx.window_key());
    if let Some(window) = here {
        close_unit_menu(s, window, tx);
    }
    // A dialog retired while another covered it closes in its own window as
    // soon as it is on top again, giving the keyboard back as Close does.
    if here.is_some_and(|window| {
        opened(s, window).is_some_and(|opened| opened.phase == Phase::Closing)
    }) {
        crate::dialog::close_now(s, tx);
        return true;
    }
    if let Some(window) =
        here.filter(|&window| opened(s, window).is_some_and(|opened| opened.announce.is_some()))
        && let Some(words) = opened_mut(s, window).and_then(|opened| {
            let words = opened.announce.take()?;
            Some(opened.sentence.clone().unwrap_or_else(|| words.to_owned()))
        })
    {
        tx.announce(words, LiveRegion::Polite);
    }
    changed
}

/// Once the unit can't be changed, its menu closes, and the keyboard goes
/// from the unit, which it can't rest on any more, to the amount beside it.
fn close_unit_menu(s: &mut App, window: WindowId, tx: &mut Tx) {
    if opened(s, window).is_none_or(|opened| opened.drawn.withdrawn.is_none()) {
        return;
    }
    let menu = s.windows.get(window).menu.as_ref();
    let open = menu.is_some_and(|menu| menu.anchored_to(UNIT));
    if open {
        *s.windows.get_mut(window).menu = None;
    }
    if open || tx.focused() == Some(UNIT) {
        crate::ui::focus(tx, AMOUNT);
    }
}

fn refresh_all(s: &mut App) -> bool {
    let mut changed = false;
    for window in s.windows.ids() {
        changed |= refresh(s, window);
    }
    changed
}
