//! Holding a control to act. A few actions take effect only after a button
//! or key has been held down for a while, so a slip of the mouse or a key
//! never sets them off. The gesture takes the same time everywhere, whether
//! a person is stopping a reply or spending a saved reset.
//! One hold runs at a time. The press authorizes the operation at the input
//! gate, and the hold that ran its course uses that authorization only if
//! it still stands.

use std::time::{Duration, Instant};

use crate::gate::{Gate, Operation, Press};

/// Shared by the progress indicator and the deadline for acting on a press.
pub const DURATION: Duration = Duration::from_millis(1500);

/// The interval at which a hold's timer advances it.
pub const TICK: Duration = Duration::from_millis(50);

/// The hold on a control, from its press until it is let go or runs its
/// course. One for the whole app.
#[derive(Clone, Default)]
pub struct Holds {
    held: Option<Held>,
    /// Counts starts so the timer of a released hold cannot advance another.
    started: u64,
}

#[derive(Clone)]
struct Held {
    key: String,
    operation: Operation,
    number: u64,
    ticks: u32,
    length: u32,
}

/// What a tick of a hold's timer found.
pub enum Tick {
    /// Still held, and not long enough yet.
    Running,
    /// Held for its whole length. The hold is over.
    Finished(FinishedHold),
    /// Let go, or another hold started since: this timer has nothing to do.
    Gone,
}

/// A hold that ran its course. Only then can it use the authorization for
/// the operation the person pressed.
pub struct FinishedHold(Operation);

impl FinishedHold {
    /// Uses up the press's authorization. Returns whether it still stood,
    /// which is when the caller acts. It no longer stands if the window
    /// moved or left the front during the hold.
    pub fn finish(self, gate: &mut Gate, now: Instant) -> bool {
        gate.consume(&self.0, now).is_ok()
    }
}

impl Holds {
    pub fn is_holding(&self) -> bool {
        self.held.is_some()
    }

    /// Authorize the press only if the hold can start, so a second press
    /// cannot displace the authorization of the hold already running.
    pub fn start(
        &mut self,
        key: &str,
        operation: Operation,
        press: Press,
        length: Duration,
        gate: &mut Gate,
        now: Instant,
    ) -> Option<u64> {
        if self.is_holding() || gate.authorize(operation.clone(), press, now).is_err() {
            return None;
        }
        let length = (length.as_millis() / TICK.as_millis()).max(1) as u32;
        self.started += 1;
        self.held = Some(Held {
            key: key.to_string(),
            operation,
            number: self.started,
            ticks: 0,
            length,
        });
        Some(self.started)
    }

    /// Moves hold `number` on by one [`TICK`], as its timer calls it.
    pub fn tick(&mut self, number: u64) -> Tick {
        let Some(held) = self.held.as_mut().filter(|h| h.number == number) else {
            return Tick::Gone;
        };
        held.ticks += 1;
        if held.ticks < held.length {
            return Tick::Running;
        }
        let held = self.held.take().expect("the completed hold is still held");
        Tick::Finished(FinishedHold(held.operation))
    }

    /// Only the timer of a completed hold can use the authorization; a
    /// release never completes the hold.
    pub fn let_go(&mut self) {
        self.held = None;
    }

    /// How far this control's hold has come, from 0 to 1, while it is held.
    pub fn progress(&self, key: &str) -> Option<f32> {
        let held = self.held.as_ref().filter(|h| h.key == key)?;
        Some((held.ticks as f32 / held.length.max(1) as f32).min(1.))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gate::{DWELL, Refusal};

    fn operation(target: &str) -> Operation {
        Operation {
            kind: "session.stop",
            target: target.into(),
            choice: "run".into(),
        }
    }

    #[test]
    fn the_full_hold_takes_one_and_a_half_seconds() {
        let now = Instant::now();
        let mut gate = Gate::settled(now);
        let mut holds = Holds::default();
        let number = holds
            .start(
                "stop",
                operation("one"),
                Press::Direct,
                DURATION,
                &mut gate,
                now,
            )
            .unwrap();
        assert_eq!(DURATION, Duration::from_millis(1500));
        assert_eq!(TICK * 30, DURATION);
        for tick in 1..30 {
            assert!(matches!(holds.tick(number), Tick::Running));
            if tick == 15 {
                assert_eq!(holds.progress("stop"), Some(0.5));
            }
        }
        assert!(matches!(holds.tick(number), Tick::Finished(_)));
        assert!(matches!(holds.tick(number), Tick::Gone));
    }

    #[test]
    fn a_refused_press_starts_no_hold() {
        let now = Instant::now();
        let mut gate = Gate::settled(now);
        let mut holds = Holds::default();
        assert_eq!(
            holds.start(
                "stop",
                operation("one"),
                Press::Refused,
                TICK,
                &mut gate,
                now
            ),
            None
        );
        assert!(!holds.is_holding());
        assert_eq!(holds.progress("stop"), None);
        assert!(matches!(holds.tick(1), Tick::Gone));
        assert_eq!(
            gate.consume(&operation("one"), now),
            Err(Refusal::NotAuthorized)
        );

        let mut gate = Gate::just_activated(now);
        assert_eq!(
            holds.start(
                "stop",
                operation("one"),
                Press::Direct,
                TICK,
                &mut gate,
                now
            ),
            None
        );
        assert!(!holds.is_holding());
    }

    #[test]
    fn a_second_hold_does_not_replace_the_first_holds_authorization() {
        let now = Instant::now();
        let mut gate = Gate::settled(now);
        let mut holds = Holds::default();
        let first = holds
            .start(
                "first",
                operation("one"),
                Press::Direct,
                TICK,
                &mut gate,
                now,
            )
            .unwrap();
        assert_eq!(
            holds.start(
                "second",
                operation("two"),
                Press::Direct,
                TICK,
                &mut gate,
                now
            ),
            None
        );
        assert_eq!(holds.progress("first"), Some(0.));
        assert_eq!(holds.progress("second"), None);
        let Tick::Finished(finished) = holds.tick(first) else {
            panic!("the first hold should still finish");
        };
        assert!(finished.finish(&mut gate, now + TICK));
    }

    #[test]
    fn releasing_a_hold_early_ignores_its_timer_even_after_a_new_hold_starts() {
        let now = Instant::now();
        let mut gate = Gate::settled(now);
        let mut holds = Holds::default();
        let old = holds
            .start(
                "stop",
                operation("one"),
                Press::Direct,
                TICK * 2,
                &mut gate,
                now,
            )
            .unwrap();
        assert!(matches!(holds.tick(old), Tick::Running));
        assert_eq!(holds.progress("stop"), Some(0.5));
        holds.let_go();
        assert!(!holds.is_holding());
        assert_eq!(holds.progress("stop"), None);
        assert!(matches!(holds.tick(old), Tick::Gone));

        let new = holds
            .start(
                "stop",
                operation("two"),
                Press::Direct,
                TICK,
                &mut gate,
                now + TICK,
            )
            .unwrap();
        assert_ne!(new, old);
        assert!(matches!(holds.tick(old), Tick::Gone));
        assert_eq!(holds.progress("stop"), Some(0.));
        assert!(matches!(holds.tick(new), Tick::Finished(_)));
    }

    #[test]
    fn a_completed_hold_consumes_the_authorization_once() {
        let now = Instant::now();
        let mut gate = Gate::settled(now);
        let mut holds = Holds::default();
        let op = operation("one");
        gate.confirm_assistive(vec![op.clone()], now);
        assert_eq!(TICK, Duration::from_millis(50));
        let number = holds
            .start(
                "stop",
                op.clone(),
                Press::Assistive,
                Duration::from_millis(125),
                &mut gate,
                now,
            )
            .unwrap();
        assert!(matches!(holds.tick(number), Tick::Running));
        assert_eq!(holds.progress("stop"), Some(0.5));
        let Tick::Finished(finished) = holds.tick(number) else {
            panic!("the hold should finish on its second tick");
        };
        assert!(!holds.is_holding());
        assert_eq!(holds.progress("stop"), None);
        assert!(finished.finish(&mut gate, now + TICK * 2));
        assert_eq!(
            gate.consume(&op, now + TICK * 2),
            Err(Refusal::NotAuthorized)
        );
        assert!(matches!(holds.tick(number), Tick::Gone));
    }

    #[test]
    fn a_window_that_moved_during_the_hold_does_not_act() {
        let now = Instant::now();
        let mut gate = Gate::default();
        gate.set_active(7, true, now - DWELL);
        let mut holds = Holds::default();
        let number = holds
            .start(
                "stop",
                operation("one"),
                Press::Direct,
                Duration::ZERO,
                &mut gate,
                now,
            )
            .unwrap();
        assert_eq!(holds.progress("stop"), Some(0.));
        gate.moved(7, now + Duration::from_millis(10));
        let Tick::Finished(finished) = holds.tick(number) else {
            panic!("even the shortest hold takes one tick");
        };
        assert!(!finished.finish(&mut gate, now + TICK));
        assert!(!holds.is_holding());
    }
}
