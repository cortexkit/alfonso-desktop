//! The open fix card and its gated controls. The process owns confirmation.

use std::{cell::Cell, time::Instant};

use alfonso_core::gate::Press;
use alfonso_core::hold::{TICK, Tick};
use alfonso_core::panes::computers::actions::ARMED_FOR;
use alfonso_core::panes::doctor::fix::{self as rules, Offer};
use rune::{Key, KeyEvent, Tx};

use super::{Opened, SURFACE, active_mut, findings};
use crate::dialog::Dialog;
use crate::shown::Shown;
use crate::source::doctor::fix::{Recording, Start};
use crate::state::{App, Which};

#[derive(Default)]
pub(super) struct Controls {
    pub(super) steps: Option<String>,
    pub(super) recording: Option<Recording>,
    pub(super) preview: Option<f32>,
    hold: Option<Held>,
    assistive: Option<(Offer, Instant, f64)>,
    focus_result: Cell<bool>,
}

struct Held {
    offer: Offer,
    number: u64,
    next: f64,
    until: f64,
    deadline_seen_at: Option<f64>,
    input: Input,
    placed: Option<[f32; 4]>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Input {
    Pointer,
    Return,
    Space,
}

pub(super) fn apply_key(key: &str) -> String {
    format!("doctor-apply-{key}")
}
pub(super) fn offer_key(key: &str) -> String {
    format!("doctor-offer-{key}")
}
pub(super) fn cancel_key(key: &str) -> String {
    format!("doctor-cancel-{key}")
}
pub(super) const BACK_KEY: &str = "doctor-back-to-chat";

fn opened(s: &App, which: impl Which) -> Option<&Opened> {
    let Some(Dialog::Doctor(opened)) = Shown::peek(&s.windows.get(which).dialog) else {
        return None;
    };
    Some(opened)
}

fn offer(s: &App, key: &str) -> Option<Offer> {
    let read = Shown::peek(&s.data.doctor).as_ref()?;
    if read.running() || read.fix.running() {
        return None;
    }
    read.fix.session.offer(&read.state, key)
}

fn applicable(s: &App, which: impl Which, key: &str) -> Option<Offer> {
    (opened(s, which)?.fix.steps.as_deref() == Some(key)).then_some(())?;
    offer(s, key)
}

pub(super) fn open(s: &mut App, key: &str, tx: &mut Tx) {
    if offer(s, key).is_none() {
        return;
    }
    release(s, None, tx);
    if let Some(opened) = active_mut(s, tx.window_key()) {
        opened.fix.steps = Some(key.into());
        opened.fix.assistive = None;
    }
    crate::ui::focus_when_shown(tx, apply_key(key));
}

pub(in crate::dialog) fn close(s: &mut App, which: impl Which) {
    if opened(s, which).is_some_and(|opened| opened.fix.hold.is_some()) {
        s.windows.get_mut(which).holds.let_go();
    }
    s.doctor_check.close(&mut s.data);
}

pub(super) fn escape(s: &mut App, tx: &mut Tx) -> bool {
    if let Some(key) = opened(s, tx.window_key()).and_then(|opened| opened.fix.steps.clone()) {
        release(s, None, tx);
        if let Some(opened) = active_mut(s, tx.window_key()) {
            opened.fix.steps = None;
            opened.fix.assistive = None;
        }
        crate::ui::focus_when_shown(tx, offer_key(&key));
        return true;
    }
    cancel_prompt(s, tx)
}

fn cancel_prompt(s: &mut App, tx: &mut Tx) -> bool {
    if s.doctor_check.fix.cancel(&mut s.data) {
        crate::ui::focus(tx, SURFACE);
        return true;
    }
    false
}

pub(super) fn cancel(s: &mut App, tx: &mut Tx) {
    escape(s, tx);
}

pub(super) fn apply_press(s: &mut App, key: &str, tx: &mut Tx) {
    let Some(offer) = applicable(s, tx.window_key(), key) else {
        return;
    };
    if !offer.risky() {
        if s.allows(&apply_key(key), &offer.operation(), tx) {
            start(s, offer, tx);
        }
        return;
    }
    if !tx.assistive_press() || s.windows.get(tx.window_key()).holds.is_holding() {
        tx.live_only();
        return;
    }
    crate::source::screen_reader::settle(s, tx.window_key());
    let now = crate::gate::now(s);
    let press = Press::Assistive;
    if s.windows
        .get(tx.window_key())
        .gate
        .check_press(press, now)
        .is_err()
    {
        return;
    }
    let ready = opened(s, tx.window_key())
        .and_then(|opened| opened.fix.assistive.as_ref())
        .is_some_and(|(held, until, _)| held == &offer && now <= *until);
    if ready || s.confirmed(tx.window_key(), &offer.operation(), press) {
        if let Some(opened) = active_mut(s, tx.window_key()) {
            opened.fix.assistive = None;
        }
        if s.allows_press(tx.window_key(), &apply_key(key), &offer.operation(), press) {
            start(s, offer, tx);
        }
    } else {
        let wake = tx.clock() + ARMED_FOR.as_secs_f64();
        if let Some(opened) = active_mut(s, tx.window_key()) {
            opened.fix.assistive = Some((offer, now + ARMED_FOR, wake));
        }
        tx.wake_at(wake);
    }
}

pub(super) fn assistive_ready(opened: &Opened, key: &str) -> bool {
    opened
        .fix
        .assistive
        .as_ref()
        .is_some_and(|(offer, _, _)| offer.finding().key == key)
}

pub(super) fn down(s: &mut App, key: &str, input: Input, press: Press, tx: &mut Tx) {
    let Some(offer) = applicable(s, tx.window_key(), key).filter(Offer::risky) else {
        return;
    };
    if !*s.windows.get(tx.window_key()).window_active || !tx.window_visible() {
        return;
    }
    let now = crate::gate::now(s);
    let button = apply_key(key);
    let window = s.windows.get_mut(tx.window_key());
    let Some(number) = offer.arm(&button, press, &mut window.holds, &mut window.gate, now) else {
        return;
    };
    #[cfg(test)]
    crate::gate::passed(offer.operation());
    if input != Input::Pointer {
        crate::ui::focus(tx, &button);
    }
    let placed = *s.windows.get(tx.window_key()).placed;
    let next = tx.clock() + TICK.as_secs_f64();
    if let Some(opened) = active_mut(s, tx.window_key()) {
        opened.fix.assistive = None;
        opened.fix.hold = Some(Held {
            offer,
            number,
            next,
            until: tx.clock() + rules::HOLD.as_secs_f64(),
            deadline_seen_at: None,
            input,
            placed,
        });
    }
    tx.wake_at(next);
    tx.instant();
}

pub(super) fn release(s: &mut App, input: Option<Input>, tx: &mut Tx) -> bool {
    if !opened(s, tx.window_key())
        .and_then(|opened| opened.fix.hold.as_ref())
        .is_some_and(|hold| input.is_none_or(|input| input == hold.input))
    {
        return false;
    }
    s.windows.get_mut(tx.window_key()).holds.let_go();
    if let Some(opened) = active_mut(s, tx.window_key()) {
        opened.fix.hold = None;
    }
    tx.instant();
    true
}

pub(in crate::dialog) fn key_up(s: &mut App, event: &KeyEvent, tx: &mut Tx) -> bool {
    key_input(&event.key).is_some_and(|input| release(s, Some(input), tx))
}

pub(super) fn key_input(key: &Key) -> Option<Input> {
    match key {
        Key::Enter => Some(Input::Return),
        Key::Text(text) if text == " " => Some(Input::Space),
        _ => None,
    }
}

fn owner_window(s: &App) -> Option<usize> {
    #[cfg(windows)]
    {
        use rune::raw_window_handle::RawWindowHandle;
        s.window_place
            .native_window()?
            .with_raw_handle(|raw| match raw.as_raw() {
                RawWindowHandle::Win32(owner) => Some(owner.hwnd.get() as usize),
                _ => None,
            })
            .ok()
            .flatten()
    }
    #[cfg(not(windows))]
    {
        let _ = s;
        None
    }
}

// Every call comes from a consumed gate press or a completed hold. Scenes
// feed the recording directly rather than pretending to make such a press.
fn start(s: &mut App, offer: Offer, tx: &mut Tx) {
    let recording = opened(s, tx.window_key()).and_then(|opened| opened.fix.recording);
    let parent_window = owner_window(s);
    if s.doctor_check.fix.start(
        &mut s.data,
        s.live.as_ref(),
        crate::instance::Run::current(),
        Start {
            selected: offer,
            parent_window,
            recording,
        },
    ) {
        if let Some(opened) = active_mut(s, tx.window_key()) {
            opened.fix.steps = None;
            opened.fix.focus_result.set(true);
        }
        crate::ui::focus(tx, SURFACE);
    }
}

fn poll_hold(s: &mut App, tx: &mut Tx) -> bool {
    let Some(hold) = opened(s, tx.window_key()).and_then(|opened| opened.fix.hold.as_ref()) else {
        return false;
    };
    let key = &hold.offer.finding().key;
    let now = tx.clock();
    if !*s.windows.get(tx.window_key()).window_active
        || !tx.window_visible()
        || s.windows.get(tx.window_key()).gate.looks_only()
        || *s.windows.get(tx.window_key()).placed != hold.placed
        || (hold.input != Input::Pointer && tx.focused() != Some(apply_key(key).as_str()))
        || applicable(s, tx.window_key(), key).as_ref() != Some(&hold.offer)
    {
        return release(s, None, tx);
    }
    if now < hold.next {
        return false;
    }
    let mut hold = active_mut(s, tx.window_key())
        .unwrap()
        .fix
        .hold
        .take()
        .unwrap();
    if crate::state::wait_past_deadline(tx, hold.until, &mut hold.deadline_seen_at) {
        active_mut(s, tx.window_key()).unwrap().fix.hold = Some(hold);
        return false;
    }
    let tick = TICK.as_secs_f64();
    while now >= hold.next {
        if now < hold.until && hold.next + tick / 2. >= hold.until {
            hold.next = hold.until;
            break;
        }
        match s.windows.get_mut(tx.window_key()).holds.tick(hold.number) {
            Tick::Running => hold.next = (hold.next + tick).min(hold.until),
            Tick::Finished(done) => {
                let now = crate::gate::now(s);
                if done.finish(&mut s.windows.get_mut(tx.window_key()).gate, now) {
                    start(s, hold.offer, tx);
                }
                return true;
            }
            Tick::Gone => return true,
        }
    }
    tx.wake_at(hold.next);
    active_mut(s, tx.window_key()).unwrap().fix.hold = Some(hold);
    true
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    if opened(s, tx.window_key())
        .and_then(|opened| opened.fix.assistive.as_ref())
        .is_some_and(|(_, _, wake)| {
            tx.clock() >= *wake
                || !*s.windows.get(tx.window_key()).window_active
                || !tx.window_visible()
        })
    {
        active_mut(s, tx.window_key()).unwrap().fix.assistive = None;
    }
    let changed = poll_hold(s, tx);
    let Some(opened) = opened(s, tx.window_key()) else {
        return changed;
    };
    if !opened.fix.focus_result.get() {
        return changed;
    }
    let Some(run) = Shown::peek(&s.data.doctor)
        .as_ref()
        .and_then(|read| read.fix.active.as_ref())
    else {
        return changed;
    };
    // A person who has moved to the talk or any field keeps their keyboard.
    let in_findings = tx
        .focused()
        .is_none_or(|id| id == SURFACE || findings::is_control(id));
    if run.exited {
        opened.fix.focus_result.set(false);
        if in_findings {
            let key = &run.selected.finding().key;
            tx.scroll_into_view_in(findings::VIEWPORT, findings::card_row_key(key));
            crate::ui::focus_when_shown(tx, findings::card_key(key));
        }
    }
    changed
}
