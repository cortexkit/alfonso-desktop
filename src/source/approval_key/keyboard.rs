//! Before stealing keyboard focus with a system prompt, give stray keys
//! time to land in Alfonso instead of in the system's password field.
//! Keys seen only by an input method do not reach the window's key hooks.

use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use rune::{Key, KeyEvent, PhysicalKeyCode, Tx};

use crate::state::App;

const QUIET: Duration = Duration::from_millis(400);
const LIMIT: Duration = Duration::from_millis(1500);

pub(crate) static SYSTEM: Keyboard = Keyboard::new();

pub(crate) struct Keyboard {
    state: Mutex<State>,
    changed: Condvar,
}

struct State {
    down: Vec<(u64, PhysicalKeyCode)>,
    last_down: Option<Instant>,
    #[cfg(test)]
    played: Option<Instant>,
    #[cfg(test)]
    waiting_until: Option<Instant>,
}

impl State {
    fn now(&self) -> Instant {
        #[cfg(test)]
        if let Some(now) = self.played {
            return now;
        }
        Instant::now()
    }

    fn next(&self, now: Instant, limit: Instant) -> Instant {
        if self.down.is_empty() {
            self.last_down.map_or(now, |at| at + QUIET).min(limit)
        } else {
            limit
        }
    }
}

impl Keyboard {
    const fn new() -> Self {
        Self {
            state: Mutex::new(State {
                down: Vec::new(),
                last_down: None,
                #[cfg(test)]
                played: None,
                #[cfg(test)]
                waiting_until: None,
            }),
            changed: Condvar::new(),
        }
    }

    fn key(&self, window: u64, key: PhysicalKeyCode, down: bool) {
        let mut state = self.state.lock().unwrap();
        if down {
            state.last_down = Some(state.now());
            if !state.down.contains(&(window, key)) {
                state.down.push((window, key));
            }
        } else {
            state.down.retain(|pair| *pair != (window, key));
        }
        self.changed.notify_all();
    }

    fn clear(&self, window: u64) {
        let mut state = self.state.lock().unwrap();
        state.down.retain(|(owner, _)| *owner != window);
        self.changed.notify_all();
    }

    /// Only prompt workers wait. They wake for a release or another press,
    /// but a stuck key cannot keep the prompt back past the original limit.
    pub(crate) fn wait(&self) {
        let mut state = self.state.lock().unwrap();
        let limit = state.now() + LIMIT;
        loop {
            let now = state.now();
            let until = state.next(now, limit);
            if until <= now {
                #[cfg(test)]
                {
                    state.waiting_until = None;
                }
                return;
            }
            #[cfg(test)]
            if state.played.is_some() {
                state.waiting_until = Some(until);
                state = self.changed.wait(state).unwrap();
                continue;
            }
            state = self.changed.wait_timeout(state, until - now).unwrap().0;
        }
    }
}

fn record(s: &App, ev: &KeyEvent, tx: &Tx, down: bool) {
    use PhysicalKeyCode as Code;
    if matches!(ev.key, Key::Modifier { .. }) || tx.assistive_press() {
        return;
    }
    if let Some(key) = tx.physical_key()
        && !matches!(
            key,
            Code::ShiftLeft
                | Code::ShiftRight
                | Code::ControlLeft
                | Code::ControlRight
                | Code::AltLeft
                | Code::AltRight
                | Code::SuperLeft
                | Code::SuperRight
                | Code::CapsLock
                | Code::NumLock
                | Code::Fn
                | Code::FnLock
        )
        && s.windows.has(tx.window_key())
        && let Some(keyboard) = s.data.approval_keys.store.keyboard()
    {
        keyboard.key(s.windows.number(tx.window_key()), key, down);
    }
}

pub(crate) fn pressed(s: &App, ev: &KeyEvent, tx: &Tx) {
    if !tx.key_repeat() {
        record(s, ev, tx, true);
    }
}

pub(crate) fn released(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    record(s, ev, tx, false);
    false
}

pub(crate) fn focus_lost(s: &App, window: u64) {
    if let Some(keyboard) = s.data.approval_keys.store.keyboard() {
        // The releases may be delivered to whichever window took focus.
        keyboard.clear(window);
    }
}

#[cfg(test)]
pub(crate) struct Played {
    pub(crate) keyboard: std::sync::Arc<Keyboard>,
    start: Instant,
}

#[cfg(test)]
impl Played {
    pub(crate) fn new() -> Self {
        let keyboard = std::sync::Arc::new(Keyboard::new());
        let start = Instant::now();
        keyboard.state.lock().unwrap().played = Some(start);
        Self { keyboard, start }
    }

    pub(crate) fn at(&self, ms: u64) {
        self.keyboard.state.lock().unwrap().played = Some(self.start + Duration::from_millis(ms));
        self.keyboard.changed.notify_all();
    }

    pub(crate) fn waiting_until(&self, ms: u64) -> bool {
        self.keyboard.state.lock().unwrap().waiting_until
            == Some(self.start + Duration::from_millis(ms))
    }
}

#[cfg(test)]
impl Drop for Played {
    fn drop(&mut self) {
        // A failed assertion must not leave the signing worker waiting for
        // a test clock no one can advance, even as the window is dropped.
        let mut state = self.keyboard.state.lock().unwrap();
        state.down.clear();
        state.last_down = None;
        state.played = None;
        self.keyboard.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_wait_tracks_quiet_time_releases_and_the_original_cap() {
        let played = Played::new();
        let keyboard = &played.keyboard;
        let next = |cap_ms| {
            let state = keyboard.state.lock().unwrap();
            let limit = played.start + Duration::from_millis(cap_ms);
            state.next(state.now(), limit) - played.start
        };
        let ms = Duration::from_millis;
        assert_eq!(next(1500), ms(0), "a quiet keyboard never delays a prompt");

        keyboard.key(1, PhysicalKeyCode::Digit1, true);
        keyboard.key(1, PhysicalKeyCode::Digit1, false);
        played.at(100);
        assert_eq!(next(1600), ms(400), "300 ms of quiet time still needed");
        keyboard.key(1, PhysicalKeyCode::Digit2, true);
        keyboard.key(1, PhysicalKeyCode::Digit2, false);
        assert_eq!(next(1600), ms(500), "a fresh key resets the quiet time");

        keyboard.key(1, PhysicalKeyCode::Digit1, true);
        keyboard.key(1, PhysicalKeyCode::Digit2, true);
        played.at(600);
        keyboard.key(1, PhysicalKeyCode::Digit1, false);
        assert_eq!(next(1600), ms(1600), "one key is still held");
        played.at(5000);
        assert!(next(1600) <= ms(5000), "a five-second hold cannot block");
        keyboard.clear(1);
        assert!(next(6500) <= ms(5000), "focus loss lets go of held keys");
    }
}
