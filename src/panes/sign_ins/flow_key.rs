//! Add key… beside a key an automation waits for, in the automation's
//! details in Flows, and the form it opens there.
//!
//! Core holds the form and everything it sends
//! (`alfonso_core::sign_ins::state::FlowKey`), and words it; it knows a form
//! by a number only. This module knows the rest: which exact key, in which
//! pane of which window, each number stands for. It checks before every
//! press, and on every poll, that the automation still asks for that key and
//! that the request was filed on this computer, and withdraws the form once
//! either is over.
//!
//! The button needs the vault's own word that the request was filed here
//! (`secret.home`), which each window that shows such a key asks once on a
//! connection. Only then is the vault asked what the key's provider is. All
//! of it goes over the Sign-ins & keys route, which these reads alone never
//! have watch or list the vault's keys.

mod bound;
mod draw;
pub(crate) mod scenes;
#[cfg(all(test, tests_in = "sign_ins"))]
mod tests;

use std::collections::{BTreeSet, HashMap};

use alfonso_core::connect::flow::KeyDefinition;
use alfonso_core::gate::Press;
use alfonso_core::sign_ins::state::{
    Close, FlowKey, FlowKeyPress, FlowStep, Input, NameSuggestion, State as Vault, WriteId,
};
use alfonso_core::wire::flows::{HeldKey, KeyNeeded, KeyTarget};
use alfonso_core::wire::secrets;
use alfonso_core::wire::vault_approval::Authority;
use alfonso_core::wire::vault_cards::home;
use rune::{Key, KeyEvent, TextEdit, Tx};

use super::connect::Of;
use super::key_form::{KeyForm, Value, read_file};
use super::session::SecretEdit;
use super::{State, actions, route};
use crate::holder::pane_key;
use crate::panes::flow_details;
use crate::shown::Shown;
use crate::state::{App, WindowId};
use crate::views::Component;

pub(crate) use draw::{Buttons, left_open, row};

/// What the app keeps about adding automations' keys, for every window.
#[derive(Default)]
pub(super) struct Page {
    /// What this computer's vault said of itself to each window.
    homes: HashMap<WindowId, Home>,
    homes_asked: u64,
    /// The providers the vault is asked about: those of the keys shown whose
    /// requests were filed here.
    providers: Vec<String>,
    /// How many forms were opened, so that each has a number of its own.
    openings: u64,
    form: Option<Open>,
    /// A form that ended, until the window it was in took its keyboard back.
    left: Option<Left>,
    /// Whether the form held the vault's one open sign-in when last seen.
    busy: bool,
}

impl Page {
    pub(super) fn fills_in(&self) -> bool {
        self.form.is_some()
    }
}

/// One window's reads of `secret.home` over one connection.
struct Home {
    link: u64,
    asked: u64,
    /// The number of the read `vault` comes from.
    answered: u64,
    /// The vault that takes requests filed on this computer, as a request
    /// names it, by the last answer that could be read.
    vault: Option<String>,
    /// The flows whose keys the window showed since, so that picking one of
    /// them again asks the vault again.
    rows: BTreeSet<String>,
    picked_again: Option<String>,
}

/// The one open form.
struct Open {
    opening: u64,
    window: WindowId,
    pane: u64,
    /// The key it was opened for, with the very offer of it that was pressed.
    held: HeldKey,
    /// A single key as typed, until it is sent.
    secret: SecretEdit,
    /// The name for a single key whose own name belongs to another key. A
    /// key of several values has it among `values`.
    name: TextEdit,
    /// The free name the vault's list gave was put into the Name field, or
    /// something was typed there first.
    suggested: bool,
    /// A key of several values as typed; none for a single key.
    values: Option<KeyForm>,
    /// The names of the files among the values sent last, to show them again
    /// if the values come back.
    files: Vec<Option<String>>,
    /// Whether the vault asks if the key also serves voice and media.
    asks_media: bool,
    /// The answer on a single key's step, which asks before it starts.
    media: bool,
    /// The step last seen, and whether it drew a single key's field.
    step: FlowStep,
    key_field: bool,
    /// The control that had the keyboard may have gone with that step.
    moved: bool,
}

struct Left {
    opening: u64,
    window: WindowId,
    pane: u64,
    key: KeyNeeded,
}

impl Open {
    /// What `form` has typed into it so far, opened by the button `drawn`.
    fn new(form: &FlowKey, window: WindowId, pane: u64, drawn: &Offer) -> Self {
        let definition = &drawn.definition;
        Self {
            opening: form.opening(),
            window,
            pane,
            held: drawn.held.clone(),
            secret: SecretEdit::default(),
            name: TextEdit::default(),
            suggested: false,
            values: definition
                .several_values()
                .then(|| KeyForm::new(&definition.fields)),
            files: Vec::new(),
            asks_media: definition.media,
            media: false,
            step: form.step(),
            key_field: takes_key(form),
            moved: false,
        }
    }

    fn key(&self) -> &KeyNeeded {
        self.held.key()
    }

    fn flow(&self) -> &str {
        &self.key().key.flow_id
    }

    /// Whether `form` moved on since this was last brought up to it.
    fn behind(&self, form: &FlowKey) -> bool {
        self.step != form.step()
            || self.key_field != takes_key(form)
            || gives_back(form)
            || (!self.suggested && matches!(form.name_suggestion(), Some(NameSuggestion::Ready(_))))
    }

    /// Follows core's form to where it stands now: what was typed goes with
    /// its step, except what the vault turned away for its name alone, which
    /// comes back into its fields for a press under another name.
    fn follow(&mut self, vault: &mut Vault) {
        let Some(form) = vault.flow_key() else {
            return;
        };
        let (step, key_field) = (form.step(), takes_key(form));
        if (self.step, self.key_field) != (step, key_field) {
            self.moved = !key_field && step != FlowStep::Fields;
            (self.step, self.key_field) = (step, key_field);
        }
        if !self.suggested
            && let Some(NameSuggestion::Ready(free)) = form.name_suggestion()
        {
            self.suggested = true;
            let name = match &mut self.values {
                Some(values) => &mut values.label,
                None => &mut self.name,
            };
            if let Some(free) = free.filter(|_| name.text.trim().is_empty()) {
                // The field keeps the keyboard, which its editor holds.
                let focused = name.focused;
                *name = TextEdit::new(free);
                name.focused = focused;
            }
        }
        let named = form.asks_name() && step != FlowStep::TryAgain { key_rejected: true };
        match form.key_field() {
            Some(id) => {
                if let Some(kept) = vault.take_flow_key(self.opening) {
                    self.secret.put_back(id, kept);
                } else if named {
                    self.secret.carry_over(id);
                }
            }
            None if named => {}
            None => self.secret.clear(),
        }
        if matches!(step, FlowStep::Final(_)) {
            self.values = None;
        }
        if let Some(kept) = vault.take_flow_values(self.opening)
            && let Some(values) = &mut self.values
        {
            values.put_back(kept, std::mem::take(&mut self.files));
            // The keyboard goes to the name when that is what was refused.
            self.moved = vault
                .flow_key()
                .is_some_and(|form| form.name_problem(&values.label.text).is_some());
        }
    }
}

/// Whether core kept what was sent, and its fields are there to take it back.
fn gives_back(form: &FlowKey) -> bool {
    let fields = form.step() == FlowStep::Fields && !form.sending() && form.retry_label().is_none();
    form.holds_typed() && (fields || form.key_field().is_some())
}

/// Whether a single key's field is drawn. Once the save's answer is lost,
/// the form has only its words and Close.
fn takes_key(form: &FlowKey) -> bool {
    match form.step() {
        FlowStep::Starting | FlowStep::Key => true,
        FlowStep::Saving => form.problem().is_none(),
        _ => false,
    }
}

/// What the details in Flows draw of the vault's state, to tell whether a
/// change in it calls for drawing them again.
#[derive(PartialEq)]
pub(super) struct Face {
    form: Option<(u64, FlowStep, bool, bool, Option<String>)>,
    services: Vec<(Option<KeyDefinition>, Option<String>)>,
}

impl Face {
    pub(super) fn of(vault: &Vault, providers: &[String]) -> Self {
        Self {
            form: vault.flow_key().map(|form| {
                (
                    form.opening(),
                    form.step(),
                    form.sending(),
                    vault.flow_key_may_send(form.opening()),
                    form.problem().map(str::to_owned),
                )
            }),
            services: providers
                .iter()
                .map(|provider| {
                    (
                        vault.flow_key_definition(provider),
                        vault.flow_service_name(provider).map(str::to_owned),
                    )
                })
                .collect(),
        }
    }
}

/// Changes the vault's state, and has the panes that read it drawn again
/// only when what they draw changed. Says whether it did.
fn adjust(s: &mut App, providers: &[String], act: impl FnOnce(&mut State)) -> bool {
    let mut changed = false;
    Shown::apply(&mut s.panes.sign_ins, |state| {
        let before = Face::of(&state.vault, providers);
        act(state);
        changed = Face::of(&state.vault, providers) != before;
        changed
    });
    changed
}

/// The vault that takes requests filed on this computer, as such a request
/// names it. Only the fingerprint of the key this computer confirms with
/// says so, and one of zeros stands for no key at all.
fn filing_vault(home: &home::Home) -> Option<String> {
    match home.authority() {
        Authority::Confirm(id) if id.bytes().any(|digit| digit != b'0') => {
            Some(format!("fed-computer:{id}"))
        }
        _ => None,
    }
}

/// Whether this computer's vault saves at most one key under a connection,
/// by the module catalog read on the connection in use.
fn binds(s: &App) -> bool {
    s.data.local_vault.binds_connect_refs(route::open_link(s))
}

/// Whether the request for `key`, shown in `window`, was filed here.
fn filed_here(s: &App, window: WindowId, key: &KeyTarget) -> bool {
    s.panes
        .sign_ins
        .flow_keys
        .homes
        .get(&window)
        .is_some_and(|home| home.vault.as_ref() == Some(&key.vault))
}

/// The form a press on Add key… opens for `key` in `window`, and so whether
/// the button is there.
fn offered(s: &App, window: WindowId, key: &KeyTarget) -> Option<KeyDefinition> {
    filed_here(s, window, key).then_some(())?;
    s.panes.sign_ins.vault.flow_key_definition(&key.provider)
}

/// Whether pane `pane` of `window` shows the details of `held`'s flow, that
/// flow still asks for that very key, and its request was filed here.
fn stands(s: &App, window: WindowId, pane: u64, held: &HeldKey) -> bool {
    shows(s, window, pane, &held.key().key.flow_id)
        && s.data.flows.key_stands(held, s.app_clock_ms())
        && filed_here(s, window, &held.key().key)
}

fn shows(s: &App, window: WindowId, pane: u64, flow: &str) -> bool {
    s.windows.has(window)
        && flow_details::flow_in(s, window, pane).is_some_and(|shown| shown.id == flow)
}

/// The open form, while it is the one opened as `opening`.
fn opened(s: &App, opening: u64) -> Option<&Open> {
    let form = s.panes.sign_ins.flow_keys.form.as_ref();
    form.filter(|open| open.opening == opening)
}

fn opened_mut(s: &mut App, opening: u64) -> Option<&mut Open> {
    opened(s, opening)?;
    s.panes.sign_ins.flow_keys.form.as_mut()
}

/// The form open in pane `pane` of `window`.
fn open_in(s: &App, window: WindowId, pane: u64) -> Option<&Open> {
    let form = s.panes.sign_ins.flow_keys.form.as_ref();
    form.filter(|open| (open.window, open.pane) == (window, pane))
}

/// On every poll: asks the vault what the buttons in sight need, and closes
/// or withdraws the form when what it was opened for is over. Says whether
/// anything drawn changed.
pub(super) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let now = s.app_clock_ms();
    let shown: Vec<(WindowId, Vec<KeyNeeded>)> = s
        .windows
        .ids()
        .into_iter()
        .map(|window| (window, flow_details::keys_shown(s, window, now)))
        .filter(|(_, keys)| !keys.is_empty())
        .collect();
    let page = &Shown::peek(&s.panes.sign_ins).flow_keys;
    if shown.is_empty() && page.form.is_none() && page.left.is_none() && page.providers.is_empty() {
        return false;
    }
    let mut changed = read_homes(s, &shown);
    let binds = binds(s);
    let wanted: BTreeSet<&String> = shown
        .iter()
        .flat_map(|(window, keys)| keys.iter().map(move |asked| (*window, &asked.key)))
        .filter(|(window, key)| binds && filed_here(s, *window, key))
        .map(|(_, key)| &key.provider)
        .collect();
    let wanted: Vec<String> = wanted.into_iter().cloned().collect();
    let mut drawn = Shown::peek(&s.panes.sign_ins).flow_keys.providers.clone();
    drawn.extend(wanted.iter().cloned());
    let mut effects = Vec::new();
    changed |= adjust(s, &drawn, |state| {
        state.vault.observe_ref_binding(binds);
        effects = state.vault.flow_key_reads(&wanted);
        state.flow_keys.providers = wanted;
    });
    for effect in effects {
        actions::emit(s, Some(effect), tx);
    }
    changed |= check(s, tx);
    changed |= settle(s);
    follow_keyboard(s, tx);
    changed
}

/// Asks the vault who it is for each window that shows a key and hasn't
/// asked on this connection, or whose person picked the key's flow again. An
/// answer from an earlier connection counts for nothing.
fn read_homes(s: &mut App, shown: &[(WindowId, Vec<KeyNeeded>)]) -> bool {
    let link = route::open_link(s);
    let mut changed = false;
    let gone = |s: &App, window: &WindowId, home: &Home| {
        !s.windows.has(*window) || Some(home.link) != link
    };
    let homes = &Shown::peek(&s.panes.sign_ins).flow_keys.homes;
    let gone: Vec<WindowId> = homes
        .iter()
        .filter(|(window, home)| gone(s, window, home))
        .map(|(window, _)| *window)
        .collect();
    if !gone.is_empty() {
        Shown::apply(&mut s.panes.sign_ins, |state| {
            for window in &gone {
                let home = state.flow_keys.homes.remove(window);
                changed |= home.is_some_and(|home| home.vault.is_some());
            }
            changed
        });
    }
    let Some(link) = link.filter(|_| binds(s)) else {
        return changed;
    };
    for (window, keys) in shown {
        // A window a script drives sends nothing, so it needs no button.
        if s.windows.get(*window).gate.looks_only() {
            continue;
        }
        let flow = &keys[0].key.flow_id;
        let page = &mut Shown::quiet(&mut s.panes.sign_ins).flow_keys;
        let serial = page.homes_asked + 1;
        let home = page.homes.entry(*window).or_insert_with(|| Home {
            link,
            asked: 0,
            answered: 0,
            vault: None,
            rows: BTreeSet::new(),
            picked_again: None,
        });
        home.rows.insert(flow.clone());
        let again = home.picked_again.take().is_some_and(|id| id == *flow);
        if home.asked == 0 || again {
            home.asked = serial;
            page.homes_asked = serial;
            route::read_home(s, *window, serial);
        }
    }
    changed
}

/// The vault answered read number `serial` of `secret.home`. An answer that
/// failed or can't be read leaves the last good one standing.
pub(super) fn home_answered(
    s: &mut App,
    window: WindowId,
    serial: u64,
    reply: route::Reply<'_>,
) -> bool {
    let Some(home) = reply.ok().and_then(|body| secrets::decode_home(body).ok()) else {
        alfonso_core::log_line!("vault: secret.home gave no answer for a flow's key");
        return false;
    };
    let vault = filing_vault(&home);
    let mut changed = false;
    Shown::apply(&mut s.panes.sign_ins, |state| {
        if let Some(home) = state.flow_keys.homes.get_mut(&window)
            && home.answered < serial
        {
            home.answered = serial;
            changed = home.vault != vault;
            home.vault = vault;
        }
        changed
    });
    changed
}

/// Closes the form once its window no longer shows its flow's details, and
/// withdraws it once the key it adds is no longer asked for here.
fn check(s: &mut App, tx: &mut Tx) -> bool {
    let Some(open) = &Shown::peek(&s.panes.sign_ins).flow_keys.form else {
        return false;
    };
    let opening = open.opening;
    if !shows(s, open.window, open.pane, open.flow()) {
        return close(s, opening, Close::Place, Press::Refused, tx);
    }
    if stands(s, open.window, open.pane, &open.held) {
        return false;
    }
    adjust(s, &[], |state| state.vault.withdraw_flow_key(opening))
}

/// Leaves form `opening` and sends what core says that takes.
fn close(s: &mut App, opening: u64, what: Close, press: Press, tx: &mut Tx) -> bool {
    let mut closed = false;
    actions::with_input(s, press, tx, |state, input| {
        let effect = state.vault.close_flow_key(opening, what, input);
        closed = state.vault.flow_key().is_none();
        effect
    });
    closed
}

/// Follows what became of core's form: one that ended takes with it what was
/// typed for it, and the watch on its sign-in.
pub(super) fn settle(s: &mut App) -> bool {
    let state = Shown::peek(&s.panes.sign_ins);
    let busy = state.vault.flow_key_busy();
    let open = state.flow_keys.form.as_ref();
    let form = state
        .vault
        .flow_key()
        .filter(|form| open.is_some_and(|open| open.opening == form.opening()));
    let over = open.is_some() && form.is_none();
    let behind = open.zip(form).is_some_and(|(open, form)| open.behind(form));
    if !over && !behind && busy == state.flow_keys.busy {
        return false;
    }
    let state = &mut *s.panes.sign_ins;
    if state.flow_keys.busy && !busy && state.vault.panel().is_none() {
        state.route.stop_session();
    }
    let page = &mut state.flow_keys;
    page.busy = busy;
    if over && let Some(open) = page.form.take() {
        page.left = Some(Left {
            opening: open.opening,
            window: open.window,
            pane: open.pane,
            key: open.key().clone(),
        });
    }
    if behind && let Some(open) = &mut page.form {
        open.follow(&mut state.vault);
    }
    true
}

/// Moves the keyboard, in the window whose frame this is, off a control that
/// went with its form or step, and leaves it alone anywhere else.
fn follow_keyboard(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let page = &Shown::peek(&s.panes.sign_ins).flow_keys;
    if page
        .left
        .as_ref()
        .is_some_and(|left| left.window == window || !s.windows.has(left.window))
        && let Some(left) = Shown::quiet(&mut s.panes.sign_ins).flow_keys.left.take()
        && left.window == window
        && tx.focus_within(&form_key(left.opening))
    {
        give_back(s, &left, tx);
    }
    let page = &Shown::peek(&s.panes.sign_ins).flow_keys;
    if let Some(open) = &page.form
        && open.moved
        && open.window == window
    {
        let (opening, first) = (open.opening, first_control(open));
        if tx.focus_within(&form_key(opening)) {
            crate::ui::focus_when_shown(tx, first);
        }
        if let Some(open) = &mut Shown::quiet(&mut s.panes.sign_ins).flow_keys.form {
            open.moved = false;
        }
    }
}

/// The control the keyboard goes to at a step without a single key's field.
fn first_control(open: &Open) -> String {
    match open.step {
        FlowStep::TryAgain { .. } => draw::RETRY.into(),
        FlowStep::Name => draw::NAME.into(),
        FlowStep::Fields => Of::Flow(open.opening).label_key(),
        _ => draw::LEAVE.into(),
    }
}

/// Gives the keyboard to the button that opened the form, or to the details
/// when the button is gone.
fn give_back(s: &App, left: &Left, tx: &mut Tx) {
    let shown = |pane| {
        s.shown_panes(left.window)
            .contains(&(pane, Component::FlowDetails))
    };
    if !shown(left.pane) {
        return;
    }
    let button = s.panes.sign_ins.vault.flow_key_may_open()
        && flow_details::keys_shown(s, left.window, s.app_clock_ms()).contains(&left.key)
        && offered(s, left.window, &left.key.key).is_some();
    if button {
        crate::ui::focus_when_shown(tx, draw::button_key(left.pane, &left.key));
    } else {
        crate::ui::focus(tx, pane_key(left.pane));
    }
}

/// The key of the whole of form `opening`, whatever step it shows.
fn form_key(opening: u64) -> String {
    format!("flow-key-form-{opening}")
}

/// Add key… as a pane drew it: the key it is for, with the offer of it the
/// overview then made, and the form it opens. A press on a button drawn
/// before any of it changed does nothing.
#[derive(Clone, PartialEq)]
pub(super) struct Offer {
    held: HeldKey,
    definition: KeyDefinition,
}

/// A press on Add key…. A single key's sign-in starts at once, unless the
/// vault asks about voice and media first; a key of several values only
/// opens its form.
fn open(s: &mut App, pane: u64, drawn: &Offer, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    observe(s);
    let key = drawn.held.key().clone();
    if !stands(s, window, pane, &drawn.held)
        || offered(s, window, &key.key).as_ref() != Some(&drawn.definition)
    {
        return;
    }
    let control = draw::button_key(pane, &key);
    actions::control(s, &control, tx, |state, input| {
        let page = &mut state.flow_keys;
        page.openings += 1;
        let opening = page.openings;
        let press = FlowKeyPress {
            opening,
            provider: &key.key.provider,
            connect_ref: &key.key.connect_ref,
            definition: &drawn.definition,
        };
        let effect = state.vault.open_flow_key(press, input);
        let form = state.vault.flow_key()?;
        if form.opening() == opening {
            page.form = Some(Open::new(form, window, pane, drawn));
        }
        effect
    });
    settle(s);
    if let Some(open) = open_in(s, window, pane) {
        let first = match open.step {
            FlowStep::Media => Of::Flow(open.opening).media_key(),
            FlowStep::Fields => Of::Flow(open.opening).field_key(0),
            _ => draw::FIELD.to_owned(),
        };
        crate::ui::focus_when_shown(tx, first);
        tx.instant();
    }
}

/// Tells core, right before a press, whether the vault still binds keys to
/// their connections.
fn observe(s: &mut App) {
    let binds = binds(s);
    adjust(s, &[], |state| state.vault.observe_ref_binding(binds));
}

/// Checks again, at the press itself, all that form `opening` rests on, and
/// withdraws the form when any of it is over. A press does nothing more when
/// this is false.
fn still_stands(s: &mut App, opening: u64) -> bool {
    observe(s);
    let Some(open) = opened(s, opening) else {
        return false;
    };
    if !stands(s, open.window, open.pane, &open.held) {
        adjust(s, &[], |state| state.vault.withdraw_flow_key(opening));
    }
    settle(s);
    opened(s, opening).is_some() && s.panes.sign_ins.vault.flow_key_may_send(opening)
}

/// One press on form `opening` that may send, recorded under `control`.
fn press(
    s: &mut App,
    opening: u64,
    control: &str,
    tx: &mut Tx,
    act: impl FnOnce(&mut State, Input<'_>) -> Option<alfonso_core::sign_ins::state::Effect>,
) {
    if still_stands(s, opening) {
        actions::control(s, control, tx, act);
        settle(s);
    }
    follow_keyboard(s, tx);
}

/// Continue, once the person said whether the key also serves voice and
/// media: the sign-in starts with that answer.
pub(super) fn proceed(s: &mut App, opening: u64, tx: &mut Tx) {
    let Some(media) = opened(s, opening).map(|open| open.media) else {
        return;
    };
    let control = Of::Flow(opening).continue_key();
    press(s, opening, &control, tx, |state, input| {
        state.vault.continue_flow_key(opening, media, input)
    });
    focus_field(s, opening, tx);
}

/// Try again: the same start once more, or a key of several values sent
/// again unchanged after its answer was lost.
pub(super) fn retry(s: &mut App, opening: u64, tx: &mut Tx) {
    press(s, opening, draw::RETRY, tx, |state, input| {
        state.vault.retry_flow_key(opening, input)
    });
    focus_field(s, opening, tx);
}

/// Continue under the Name field, or Return in it: the sign-in starts again
/// under that name. The key itself waits for a press of its own.
fn rename(s: &mut App, opening: u64, tx: &mut Tx) {
    let Some(name) = usable_name(s, opening).map(str::to_owned) else {
        return;
    };
    press(s, opening, draw::CONTINUE, tx, |state, input| {
        state.vault.name_flow_key(opening, &name, input)
    });
    focus_field(s, opening, tx);
}

/// What the Name field of a single key holds, while the vault may take a key
/// under it now.
fn usable_name(s: &App, opening: u64) -> Option<&str> {
    let vault = &s.panes.sign_ins.vault;
    let name = &opened(s, opening)?.name.text;
    let form = vault
        .flow_key()
        .filter(|form| form.step() == FlowStep::Name)?;
    (vault.flow_key_may_send(opening) && form.name_problem(name).is_none()).then_some(name.as_str())
}

fn focus_field(s: &App, opening: u64, tx: &mut Tx) {
    if opened(s, opening).is_some_and(|open| open.step == FlowStep::Starting) {
        crate::ui::focus_when_shown(tx, draw::FIELD);
        tx.instant();
    }
}

/// Save the key: what was typed leaves the field only once the gate allows
/// the press.
fn save(s: &mut App, opening: u64, tx: &mut Tx) {
    if !can_save(s, opening) {
        return;
    }
    press(s, opening, draw::SAVE, tx, |state, input| {
        let id = state.vault.flow_key()?.key_field()?;
        let secret = &mut state.flow_keys.form.as_mut()?.secret;
        state
            .vault
            .save_flow_key(opening, || secret.take_key(id), input)
    });
}

/// Whether Save the key has something to send, and the vault would take it.
fn can_save(s: &App, opening: u64) -> bool {
    let vault = &s.panes.sign_ins.vault;
    let typed_for = vault.flow_key().and_then(|form| form.key_field());
    vault.flow_key_may_send(opening)
        && typed_for.is_some()
        && opened(s, opening).is_some_and(|open| {
            open.secret.belongs_to(typed_for) && !open.secret.text.text.trim().is_empty()
        })
}

/// Add key on a form of several values, under the name typed there, if any.
pub(super) fn create(s: &mut App, opening: u64, tx: &mut Tx) {
    if !can_add(s, opening) {
        return;
    }
    let control = Of::Flow(opening).add_key();
    press(s, opening, &control, tx, |state, input| {
        let open = state.flow_keys.form.as_mut()?;
        let (values, files) = (open.values.as_mut()?, &mut open.files);
        let (name, media) = (values.label.text.trim().to_owned(), values.media);
        let typed = || {
            *files = values.file_names();
            Some(values.take())
        };
        state
            .vault
            .create_flow_key(opening, &name, media, typed, input)
    });
}

/// Whether the button of a form of several values can be pressed: every
/// value is there under a name the vault takes, or a lost answer waits for
/// another try.
pub(super) fn can_add(s: &App, opening: u64) -> bool {
    let vault = &s.panes.sign_ins.vault;
    let Some((form, values)) = vault
        .flow_key()
        .zip(opened(s, opening).and_then(|open| open.values.as_ref()))
    else {
        return false;
    };
    vault.flow_key_may_send(opening)
        && (form.retry_label().is_some()
            || (!form.sending()
                && values.complete()
                && form.name_problem(&values.label.text).is_none()))
}

/// Cancel, Close or Esc: the form closes, and its button has the keyboard
/// again. A key step nothing was sent to is cancelled at the vault, but only
/// while the form still stood.
pub(super) fn dismiss(s: &mut App, opening: u64, what: Close, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    still_stands(s, opening);
    if opened(s, opening).is_some() {
        let press = actions::pressed(s, draw::LEAVE, tx);
        close(s, opening, what, press, tx);
        settle(s);
    }
    if opened(s, opening).is_none()
        && let Some(left) = s.panes.sign_ins.flow_keys.left.take()
    {
        give_back(s, &left, tx);
        tx.instant();
    }
}

/// Esc with the keyboard in the details pane itself. Says whether a form
/// open there took it.
pub(crate) fn escape(s: &mut App, pane: u64, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let Some(opening) = open_in(s, window, pane).map(|open| open.opening) else {
        return false;
    };
    dismiss(s, opening, Close::Escape, tx);
    true
}

/// The person leaves the page a form is on by a press, which may cancel its
/// sign-in as leaving Sign-ins & keys cancels one there.
pub(super) fn leave_page(s: &mut App, what: Close, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if let Some(open) = &Shown::peek(&s.panes.sign_ins).flow_keys.form
        && open.window == window
    {
        let opening = open.opening;
        leave(s, opening, what, tx);
    }
}

fn leave(s: &mut App, opening: u64, what: Close, tx: &mut Tx) {
    still_stands(s, opening);
    let press = if tx.key_repeat() {
        Press::Refused
    } else {
        actions::pressed(s, "flow-key-leave", tx)
    };
    close(s, opening, what, press, tx);
    settle(s);
    // The keyboard goes where the press leads, not back to the button.
    Shown::quiet(&mut s.panes.sign_ins).flow_keys.left = None;
}

/// The window `tx` runs in closes, and with it a form it shows. Nothing is
/// sent for it.
pub(super) fn window_closed(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if let Some(open) = &Shown::peek(&s.panes.sign_ins).flow_keys.form
        && open.window == window
    {
        let opening = open.opening;
        close(s, opening, Close::Window, Press::Refused, tx);
        settle(s);
    }
}

/// The person is about to pick the flow `id` in a list. Every window shows
/// the flow picked last, so a form open for another flow closes. Picking a
/// flow whose key this window showed before asks the vault again whether
/// that request was filed here.
pub(crate) fn row_selected(s: &mut App, id: &str, tx: &mut Tx) {
    let page = &Shown::peek(&s.panes.sign_ins).flow_keys;
    if let Some(open) = page.form.as_ref().filter(|open| open.flow() != id) {
        let opening = open.opening;
        leave(s, opening, Close::Place, tx);
    }
    let window = s.windows.id_of(tx.window_key());
    if let Some(home) = Shown::quiet(&mut s.panes.sign_ins)
        .flow_keys
        .homes
        .get_mut(&window)
    {
        home.picked_again = home.rows.contains(id).then(|| id.to_owned());
    }
}

/// Tab in details pane `pane`, backwards when `back`: moves through the
/// buttons and form fields of the keys its flow needs, in the order they are
/// drawn. False past either end, and when there are none, so Tab goes on to
/// the next pane.
pub(crate) fn tab_key(s: &App, pane: u64, back: bool, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let stops = draw::stops(s, window, pane);
    let at = tx
        .focused()
        .and_then(|focused| stops.iter().position(|stop| stop == focused));
    let next = match (at, back) {
        (Some(at), true) => at.checked_sub(1).and_then(|at| stops.get(at)),
        (Some(at), false) => stops.get(at + 1),
        (None, true) => None,
        (None, false) => stops.first(),
    };
    let Some(next) = next else {
        return false;
    };
    crate::ui::focus(tx, next.clone());
    tx.scroll_into_view(next.clone());
    true
}

/// The switch for voice and media was pressed.
pub(super) fn toggle_media(s: &mut App, opening: u64) {
    if media_answered(s, opening) {
        return;
    }
    if let Some(open) = opened_mut(s, opening) {
        match &mut open.values {
            Some(values) => values.media = !values.media,
            None => open.media = !open.media,
        }
    }
}

/// Whether the answer about voice and media was sent and stays: only the
/// name was refused, and the same key goes out again under another.
pub(super) fn media_answered(s: &App, opening: u64) -> bool {
    let form = s.panes.sign_ins.vault.flow_key();
    form.is_some_and(|form| form.opening() == opening && form.asks_name())
}

/// The editor of a single key's Name field, while the form asks for a name.
fn name_edit(s: &mut App, opening: u64) -> Option<&mut TextEdit> {
    let form = s.panes.sign_ins.vault.flow_key()?;
    (form.step() == FlowStep::Name).then_some(())?;
    Some(&mut opened_mut(s, opening)?.name)
}

/// The editor of a single key's field, for the start `id` that opened it.
fn secret_edit(s: &mut App, opening: u64, id: WriteId) -> Option<&mut TextEdit> {
    let vault = &s.panes.sign_ins.vault;
    (vault.flow_key()?.key_field() == Some(id)).then_some(())?;
    Some(opened_mut(s, opening)?.secret.editor(id))
}

/// The values of form `opening`, while it takes typing.
fn values_mut(s: &mut App, opening: u64) -> Option<&mut KeyForm> {
    let form = s.panes.sign_ins.vault.flow_key()?;
    (!form.sending() && form.retry_label().is_none()).then_some(())?;
    opened_mut(s, opening)?.values.as_mut()
}

pub(super) fn text_edit(s: &mut App, opening: u64, at: usize) -> Option<&mut TextEdit> {
    match values_mut(s, opening)?.values.get_mut(at)? {
        Value::Text(edit) => Some(edit),
        Value::File { .. } => None,
    }
}

pub(super) fn label_edit(s: &mut App, opening: u64) -> Option<&mut TextEdit> {
    Some(&mut values_mut(s, opening)?.label)
}

/// Choose file… on file field `at`: the computer's file picker. An answer
/// that comes after the form closed is dropped.
pub(super) fn choose_file(s: &mut App, opening: u64, at: usize, tx: &mut Tx) {
    if s.windows.get(tx.window_key()).gate.looks_only() {
        return;
    }
    let Some(values) = values_mut(s, opening) else {
        return;
    };
    values.set_file_problem(at, None);
    crate::chat::files::pick_files(s, tx, "Choose file", move |s, answer, tx| {
        if let Err(error) = &answer {
            use alfonso_core::panes::picker::{Kind, unavailable};
            if let Some(values) = values_mut(s, opening) {
                values.set_file_problem(at, Some(unavailable(Kind::File, error)));
            }
            return;
        }
        if let Ok(Some(paths)) = answer
            && let Some(path) = paths.into_iter().next()
            && chosen(s, opening, at, &path)
        {
            tx.instant();
        }
    });
}

/// The file at `path` was chosen for field `at`. It is read no further than
/// the field allows, and its bytes are never logged.
fn chosen(s: &mut App, opening: u64, at: usize, path: &std::path::Path) -> bool {
    let read = opened(s, opening)
        .and_then(|open| open.values.as_ref())
        .and_then(|values| read_file(values, at, path));
    let Some((name, file)) = read else {
        return false;
    };
    let Some(values) = values_mut(s, opening) else {
        return false;
    };
    values.choose(at, name, file);
    true
}

/// Esc on any control of form `opening`.
pub(super) fn form_escape(s: &mut App, opening: u64, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.key != Key::Escape || event.mods != rune::Mods::default() {
        return false;
    }
    dismiss(s, opening, Close::Escape, tx);
    true
}
