use actions::{AccessChange, ActionKey, UnpairPress};
use alfonso_core::gate::Press;
use alfonso_core::panes::computers::{self as cards, actions, introductions, remote};
use alfonso_core::wire::{
    computers::Share,
    remote_pairing::{Class, Write},
};
use remote::{Action, Adding, AnswerPress, CancelPress};
use rune::{Key, KeyEvent, Tx};

use crate::shared_clock;
use crate::state::Which;
use crate::{source::computer_actions as wire, state::App, views::Component};

/// The visible control a physical hold belongs to.
#[derive(Clone)]
pub(crate) enum Access {
    Permission(String, Class),
    /// Whether the computer may add other computers here.
    Computers(String),
    Vault(String),
}

impl Access {
    pub(crate) fn note_change(&self, s: &mut App) {
        let id = match self {
            Self::Permission(id, _) | Self::Computers(id) => id,
            Self::Vault(_) => return,
        };
        let change = (id.clone(), self.key());
        if s.panes.computers.last_permission.as_ref() != Some(&change) {
            s.panes.computers.last_permission = Some(change);
        }
    }

    pub(crate) fn key(&self) -> String {
        match self {
            Self::Permission(id, class) => actions::permission_key(id, *class),
            Self::Computers(id) => introductions::computer_permission_key(id),
            Self::Vault(id) => actions::vault_key(id),
        }
    }

    pub(crate) fn button(&self, pane: u64) -> String {
        format!("computers-{pane}-{}", self.key())
    }

    pub(super) fn change(&self, s: &App, which: impl Which, pane: u64) -> Option<AccessChange> {
        let target = match self {
            Self::Computers(id) | Self::Permission(id, _) | Self::Vault(id) => id,
        };
        if super::removal::on_way(s, target) {
            return None;
        }
        match self {
            Self::Computers(fingerprint) => {
                if !paired_and_open(s, which, pane, fingerprint) {
                    return None;
                }
                introductions::computer_permission_change(
                    &s.data.computers,
                    &s.data.remote_pairing,
                    fingerprint,
                )
            }
            Self::Permission(fingerprint, class) => {
                if !paired_and_open(s, which, pane, fingerprint) {
                    return None;
                }
                let device = cards::details(s.data.computers.inventory.as_ref(), fingerprint);
                actions::permission_change(&s.data.remote_pairing, fingerprint, device, *class)
            }
            Self::Vault(fingerprint) => {
                let device = cards::details(s.data.computers.inventory.as_ref(), fingerprint)?;
                if device.vault_held != Some(true) {
                    return None;
                }
                actions::vault_change(&s.data.remote_pairing, fingerprint)
            }
        }
    }

    pub(crate) fn still_holding(
        &self,
        s: &App,
        which: impl Which,
        pane: u64,
        write: &Write,
    ) -> bool {
        self.change(s, which, pane)
            .is_some_and(|plan| plan.hold.is_some() && plan.write == *write)
    }
}

/// Whether the open row of `pane` is that of the paired computer
/// `fingerprint`, whose switches it then shows.
fn paired_and_open(s: &App, which: impl Which, pane: u64, fingerprint: &str) -> bool {
    super::visible_open(s, which, pane) == Some(fingerprint)
        && super::pairing::computer(s, fingerprint)
            .is_some_and(|computer| computer.state == "paired")
}

pub(super) enum AccessInput {
    Press,
    Down,
    Key(String),
}

pub(super) fn access(
    s: &mut App,
    pane: u64,
    access: Access,
    input: AccessInput,
    press: Press,
    tx: &mut Tx,
) {
    let Some(change) = access.change(s, tx.window_key(), pane) else {
        return;
    };
    if change.hold.is_some() {
        let key = match input {
            AccessInput::Press => return,
            AccessInput::Down => None,
            AccessInput::Key(key) => Some(key),
        };
        if !matches!(access, Access::Vault(_)) {
            super::paired_controls::clear_ready(s, pane, tx);
        }
        s.begin_computer_hold(pane, access, change, key, press, tx);
    } else if !matches!(input, AccessInput::Down)
        && s.allows_press(tx.window_key(), &access.key(), &change.operation, press)
    {
        access.note_change(s);
        wire::send(s, change.write);
    }
}

pub(super) fn press_kind(s: &mut App, key: &str, tx: &Tx) -> Press {
    if tx.key_repeat() {
        Press::Refused
    } else {
        s.press_kind(key, tx)
    }
}

/// A press on Unpair in the row of the computer `fingerprint`. A
/// computer with dependent devices or sign-ins is asked about first
/// ([`super::unpair`]); any other is unpaired by a second press.
pub(super) fn unpair(s: &mut App, pane: u64, fingerprint: &str, tx: &mut Tx) {
    // One at a time: the button of each other computer is off meanwhile.
    if s.data.computers.unpair_under_way() || super::removal::on_way(s, fingerprint) {
        return;
    }
    if super::unpair::open(s, pane, fingerprint, tx) {
        return;
    }
    let key = format!("unpair-{fingerprint}");
    let press = press_kind(s, &key, tx);
    let armed = s
        .windows
        .get(tx.window_key())
        .panes
        .computers
        .panes
        .get(&pane)
        .and_then(|p| p.armed.as_ref())
        .filter(|(_, until)| tx.clock() < *until)
        .map(|(id, _)| id.as_str());
    let now = crate::gate::now(s);
    let mut does = actions::unpair_press(fingerprint, armed, press);
    if let UnpairPress::Arm = does
        && let UnpairPress::Send(operation) =
            actions::unpair_press(fingerprint, Some(fingerprint), press)
        && s.confirmed(tx.window_key(), &operation, press)
    {
        does = UnpairPress::Send(operation);
    }
    match does {
        UnpairPress::Arm
            if s.windows
                .get(tx.window_key())
                .gate
                .check_press(press, now)
                .is_ok() =>
        {
            let lasts = actions::unpair_armed_for(&s.data.computers, fingerprint);
            let until = tx.clock() + lasts.as_secs_f64();
            let own = &mut s.windows.get_mut(tx.window_key()).panes.computers;
            own.panes.entry(pane).or_default().armed = Some((fingerprint.into(), until));
            tx.wake_at(until);
        }
        UnpairPress::Send(operation)
            if s.allows_press(tx.window_key(), &key, &operation, press) =>
        {
            let own = &mut s.windows.get_mut(tx.window_key()).panes.computers;
            own.panes.entry(pane).or_default().armed = None;
            wire::unpair(s, fingerprint.into());
        }
        _ => {}
    }
}

pub(super) fn share(s: &mut App, fingerprint: &str, share: Share, tx: &Tx) {
    if super::removal::on_way(s, fingerprint) {
        return;
    }
    let key = format!("share-{fingerprint}-{}-{}", share.module, share.share);
    let enable = cards::turns_on(&share);
    let press = press_kind(s, &key, tx);
    if s.allows_press(
        tx.window_key(),
        &key,
        &actions::share_operation(fingerprint, &share, enable),
        press,
    ) {
        let change = (
            fingerprint.to_owned(),
            share.module.clone(),
            share.share.clone(),
        );
        if s.panes.computers.last_share.as_ref() != Some(&change) {
            s.panes.computers.last_share = Some(change);
        }
        wire::share(s, fingerprint.into(), share, enable);
    }
}

pub(super) fn start(s: &mut App, pane: u64, fingerprint: &str, tx: &Tx) {
    if super::removal::on_way(s, fingerprint) {
        return;
    }
    if s.panes.computers.adding_open(&s.data.remote_pairing)
        || press_kind(s, &format!("add-to-{fingerprint}"), tx) == Press::Refused
    {
        return;
    }
    wire::put_away(&mut s.data);
    let window = s.windows.id_of(tx.window_key());
    s.panes.computers.adding = Some((window, pane, Adding::choose(fingerprint)));
    s.panes.computers.candidates_due = true;
    s.panes.computers.match_armed = None;
    s.wake_for_poll();
}

pub(super) fn pick(s: &mut App, pane: u64, index: Option<usize>, tx: &Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(adding) = s.panes.computers.adding_on(window, pane) else {
        return;
    };
    let Some(device) = adding.pick(index, &s.data.remote_pairing).cloned() else {
        return;
    };
    let send = adding.open_attempt(&device);
    let key = format!("add-device-{}", device.fingerprint);
    let press = press_kind(s, &key, tx);
    if s.allows_press(tx.window_key(), &key, &send.operation, press) {
        wire::send(s, send.write);
        if let Some((_, _, adding)) = &mut s.panes.computers.adding {
            adding.picked(&device);
        }
        s.wake_for_poll();
    }
}

pub(super) fn attempt(s: &mut App, pane: u64, action: Action, tx: &mut Tx) {
    let key = action_key(action);
    let press = press_kind(s, key, tx);
    let window = s.windows.id_of(tx.window_key());
    if press == Press::Refused || s.panes.computers.adding_on(window, pane).is_none() {
        return;
    }
    let state = &s.data.remote_pairing;
    match action {
        Action::Match | Action::Mismatch => {
            let clock = shared_clock::now(s, tx);
            let armed = s
                .panes
                .computers
                .match_armed
                .is_some_and(|until| clock.seconds() < until);
            match remote::answer_press(state, matches!(action, Action::Match), armed, press) {
                AnswerPress::Ignore => {}
                AnswerPress::Arm
                    if s.windows
                        .get(tx.window_key())
                        .gate
                        .check_press(press, crate::gate::now(s))
                        .is_ok() =>
                {
                    let until = clock.seconds() + actions::ARMED_FOR.as_secs_f64();
                    s.panes.computers.match_armed = Some(until);
                    tx.wake_at(clock.wake(until));
                }
                AnswerPress::Arm => {}
                AnswerPress::Send(send) => {
                    s.panes.computers.match_armed = None;
                    if s.allows_press(tx.window_key(), key, &send.operation, press) {
                        wire::send(s, send.write);
                    }
                }
            }
        }
        Action::Cancel => {
            match remote::cancel_press(s.panes.computers.adding_on(window, pane), state) {
                CancelPress::Ignore => {}
                CancelPress::CloseChooser => close(s),
                CancelPress::Send(send) => {
                    s.panes.computers.match_armed = None;
                    if s.allows_press(tx.window_key(), key, &send.operation, press) {
                        wire::send(s, send.write);
                    }
                }
            }
        }
        Action::Done if !s.panes.computers.adding_open(state) => close(s),
        Action::Check if remote::check_again(s.panes.computers.adding_on(window, pane), state) => {
            wire::check_again(&mut s.data);
            tx.wake_after(std::time::Duration::ZERO);
        }
        _ => {}
    }
}

pub(super) fn close(s: &mut App) {
    s.panes.computers.adding = None;
    s.panes.computers.match_armed = None;
    s.panes.computers.candidates_due = false;
    wire::put_away(&mut s.data);
}

pub(super) fn action_key(action: Action) -> &'static str {
    match action {
        Action::Match => "add-match",
        Action::Mismatch => "add-no-match",
        Action::Cancel => "add-cancel",
        Action::Done => "add-done",
        Action::Check => "add-check",
    }
}

pub(super) fn key(s: &mut App, pane: u64, name: &str, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let paired = super::cursor_computer(s, window, pane).filter(|c| c.state == "paired");
    let computer_open = paired
        .is_some_and(|c| super::visible_open(s, window, pane) == Some(c.fingerprint.as_str()));
    let Some(action) = actions::action_key(
        name,
        computer_open,
        super::adding_visible(s, window, pane),
        &s.data.remote_pairing,
    ) else {
        return false;
    };
    match action {
        ActionKey::Add => {
            if let Some(computer) = paired.cloned() {
                start(s, pane, &computer.fingerprint, tx);
            }
        }
        ActionKey::Pick => pick(s, pane, None, tx),
        ActionKey::Attempt(action) => attempt(s, pane, action, tx),
        ActionKey::Vault => {
            let id = s
                .windows
                .get(tx.window_key())
                .panes
                .computers
                .panes
                .get(&pane)
                .and_then(|p| p.id.as_deref());
            let Some(device) =
                cards::picked_device(&s.data.computers, id).filter(|d| d.vault_held == Some(true))
            else {
                return false;
            };
            let press = s.key_press(tx);
            access(
                s,
                pane,
                Access::Vault(device.fingerprint),
                AccessInput::Key(name.into()),
                press,
                tx,
            );
        }
    }
    true
}

pub(super) fn release_key(s: &mut App, event: &KeyEvent, tx: &mut Tx) -> bool {
    if let Some(input) = super::paired_controls::activation(&event.key) {
        return s.release_computer_hold(Some(input), tx);
    }
    let Key::Text(name) = &event.key else {
        return false;
    };
    s.release_computer_hold(Some(name), tx)
}

fn showing(s: &App, which: impl Which, pane: u64, fingerprint: &str) -> bool {
    s.shown_panes(which).contains(&(pane, Component::Computers))
        && cards::shows_computer(
            &s.data.computers,
            s.windows
                .get(which)
                .panes
                .computers
                .panes
                .get(&pane)
                .is_some_and(|p| p.show_removed),
            fingerprint,
        )
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    // Each window's poll keeps its own panes' disclosures and readied
    // controls.
    let window = s.windows.id_of(tx.window_key());
    let panes = s.shown_panes(window);
    let shown: Vec<u64> = panes
        .iter()
        .filter(|(_, component)| *component == Component::Computers)
        .map(|(pane, _)| *pane)
        .collect();
    // A pane notes what it draws, so it has a place for that from its first
    // poll on.
    for pane in &shown {
        if !s
            .windows
            .get(window)
            .panes
            .computers
            .panes
            .contains_key(pane)
        {
            let own = &mut s.windows.get_mut(window).panes.computers;
            own.panes.entry(*pane).or_default();
        }
    }
    super::sight::poll(s, window, &shown, tx);
    super::main_computer::reveal_resume(s, window, &shown, tx);
    let restored: Vec<_> = s
        .windows
        .get(window)
        .panes
        .computers
        .panes
        .iter()
        .filter_map(|(&pane, pick)| {
            pick.pair_again
                .as_ref()
                .filter(|id| {
                    !shown.contains(&pane)
                        || !s.panes.computers.account.pairings_ended.contains(*id)
                })
                .map(|_| pane)
        })
        .collect();
    for pane in restored {
        if let Some(pick) = s
            .windows
            .get_mut(window)
            .panes
            .computers
            .panes
            .get_mut(&pane)
        {
            pick.pair_again = None;
        }
    }
    let gone: Vec<_> = s
        .windows
        .get(window)
        .panes
        .computers
        .panes
        .iter()
        .filter_map(|(&pane, pick)| {
            (pick.open.is_some()
                && (!panes.contains(&(pane, Component::Computers))
                    || super::visible_open(s, window, pane).is_none()))
            .then_some(pane)
        })
        .collect();
    let mut changed = !gone.is_empty() | super::main_computer::poll(s, tx);
    for pane in gone {
        super::put_away(s, window, pane, None);
    }
    super::approvers::poll(s);
    super::device_access::poll(s);
    let linked = s.data.links.ready_computers();
    if linked != s.panes.computers.linked {
        s.panes.computers.linked = linked;
        changed = true;
    }
    // The Add under way shows in the pane and window it started in, so
    // every window's poll asks the same of it: whether that window shows
    // it. An Add whose window has closed ends with it.
    if s.panes
        .computers
        .adding
        .as_ref()
        .is_some_and(|(at, _, _)| !s.windows.has(*at))
    {
        close(s);
        changed = true;
    }
    let showing_add = s
        .panes
        .computers
        .adding
        .as_ref()
        .is_some_and(|(at, pane, adding)| showing(s, *at, *pane, &adding.target));
    let visible_add = s
        .panes
        .computers
        .adding
        .as_ref()
        .is_some_and(|(at, pane, _)| super::adding_visible(s, *at, *pane).is_some());
    let picking = s
        .panes
        .computers
        .adding
        .as_ref()
        .is_some_and(|(_, _, adding)| adding.picking());
    let chooser_due = showing_add
        && visible_add
        && picking
        && s.panes.computers.candidates_due
        && std::mem::take(&mut s.panes.computers.candidates_due);
    changed |= wire::poll(s, chooser_due, showing_add && !picking);
    changed |= super::rename::poll(s, tx);
    changed |= super::unpair::poll(s, tx);
    changed |= super::removal::poll(s, tx);
    let now = tx.clock();
    let mut expired = false;
    // Which readied controls ran out, decided through a shared borrow: the
    // Computers pane's state is borrowed mutably only to let them go.
    let ran_out: Vec<u64> = s
        .windows
        .get(window)
        .panes
        .computers
        .panes
        .iter()
        .filter_map(|(&pane, pick)| {
            let (_, until) = pick.armed.as_ref()?;
            if *until <= now || !panes.contains(&(pane, Component::Computers)) {
                Some(pane)
            } else {
                tx.wake_at(*until);
                None
            }
        })
        .collect();
    for pane in ran_out {
        let own = &mut s.windows.get_mut(window).panes.computers;
        if let Some(pick) = own.panes.get_mut(&pane) {
            pick.armed = None;
            expired = true;
        }
    }
    let mut copied_over = Vec::new();
    for (&pane, pick) in &s.windows.get(window).panes.computers.panes {
        if let Some((_, Some(until))) = pick.copied {
            if until <= now {
                copied_over.push(pane);
            } else {
                tx.wake_at(until);
            }
        }
    }
    for pane in copied_over {
        let own = &mut s.windows.get_mut(window).panes.computers;
        if let Some(pick) = own.panes.get_mut(&pane) {
            pick.copied = None;
            expired = true;
        }
    }
    if let Some(until) = s.panes.computers.match_armed {
        let clock = shared_clock::now(s, tx);
        if clock.seconds() >= until
            || !showing_add
            || !visible_add
            || !remote::has_code(&s.data.remote_pairing)
        {
            s.panes.computers.match_armed = None;
            expired = true;
        } else {
            tx.wake_at(clock.wake(until));
        }
    }
    changed || expired
}
