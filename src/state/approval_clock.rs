//! One wake for the next listed approval deadline, shared by every window.

use super::{App, Duration, Instant, Shown, ShownBy, Source};

pub(super) struct Wake {
    approvals: (u64, u64),
    at: i64,
    started: Instant,
    wait: Duration,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Wake {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Wake {
    fn holds(&self, at: i64, wait: Duration) -> bool {
        let left = self.wait.saturating_sub(self.started.elapsed());
        self.at == at
            && left.abs_diff(wait) <= Duration::from_millis(50)
            && !self.task.is_finished()
    }
}

impl App {
    pub(super) fn approval_clock_tick(&mut self) -> Option<i64> {
        if ShownBy::peek(&self.model).source != Source::Live || !self.clock_goes_on() {
            self.approval_wake = None;
            return None;
        }
        let Some(live) = Shown::peek(&self.live).as_ref() else {
            self.approval_wake = None;
            return None;
        };
        // Changes to the cards or to a paired computer's clock offset advance
        // the same stamp. A streaming chat needn't scan the list on every poll.
        let stamp = Shown::stamp(&self.data.approvals);
        let now = self.app_clock_ms();
        let drawn = ShownBy::peek(&self.model).now;
        if self.approval_wake.as_ref().is_some_and(|wake| {
            wake.approvals == stamp
                && wake.at > drawn
                && wake.at > now
                && wake.holds(wake.at, delay(wake.at, now))
        }) {
            return None;
        }
        let approvals = Shown::peek(&self.data.approvals);
        let next = |after| {
            approvals
                .cards
                .values()
                .filter(|card| card.state == "pending")
                .filter_map(|card| {
                    card.expires_at
                        .map(|at| approvals.clock_of(&card.id).our_time(at))
                })
                .filter(|&at| at > after)
                .min()
        };
        // The wall clock may have crossed the deadline while the steady
        // clock's sleep was paused. The first poll uses the wall time anyway.
        let next_drawn = next(drawn);
        let tick = next_drawn.is_some_and(|at| at <= now).then_some(now);
        match if tick.is_some() {
            next(now)
        } else {
            next_drawn
        } {
            None => self.approval_wake = None,
            Some(at) => {
                let wait = delay(at, now);
                if let Some(wake) = self
                    .approval_wake
                    .as_mut()
                    .filter(|wake| wake.holds(at, wait))
                {
                    wake.approvals = stamp;
                } else {
                    self.approval_wake = Some(Wake {
                        approvals: stamp,
                        at,
                        started: Instant::now(),
                        wait,
                        task: live.wake_for_approval_deadline(wait),
                    });
                }
            }
        }
        tick
    }
}

// Wake just past the deadline to allow for rounding to milliseconds.
fn delay(at: i64, now: i64) -> Duration {
    Duration::from_millis(at.saturating_sub(now) as u64 + 1)
}

#[cfg(test)]
mod tests {
    use std::{
        cell::Cell,
        rc::Rc,
        sync::{Arc, mpsc},
    };

    use alfonso_core::fleet_secret_card::samples::{DAY, card, day_record, recording};
    use alfonso_core::wire::consent::{Update, served_time::Reading};

    use super::*;

    #[test]
    fn a_day_card_arms_one_wake_and_the_first_poll_after_sleep_catches_up() {
        let data = recording(DAY, "cases.json");
        let sample = &data["cases"][0];
        let card = card(&day_record(sample));
        let filed = sample["filing"]["at_ms"].as_i64().unwrap();
        let end = card.expires_at.unwrap();
        let clock = Rc::new(Cell::new(filed));
        let mut rt = crate::screen_tests::window();
        let s = &mut rt.state;
        *s.live = Some(crate::source::Live::for_avatar_benchmark(Arc::new(|| {})));
        s.test_clock = Some(clock.clone());
        s.model.source = Source::Live;
        s.model.now = filed;
        let paired = "0000000000000000000000000000000a";
        s.data
            .approvals
            .apply_served(Some(paired), Some(1), Update::All(vec![card]));
        s.data.approvals.learn_clock(
            Some(paired),
            Some(Reading::for_tests(
                filed + 30_000,
                Instant::now() + Duration::from_secs(60),
            )),
            filed,
        );
        let local_end = s.data.approvals.clock_on(Some(paired)).our_time(end);
        assert_eq!(local_end, end - 30_000);
        assert_eq!(s.approval_clock_tick(), None);
        let wake = s.approval_wake.as_ref().unwrap();
        assert_eq!(wake.at, local_end);
        assert_eq!(wake.wait.as_millis() as i64, local_end - filed + 1);
        let task = wake.task.id();
        assert_eq!(s.approval_clock_tick(), None);
        assert_eq!(s.approval_wake.as_ref().unwrap().task.id(), task);

        // A clock correction can move the same card's deadline earlier.
        s.data.approvals.learn_clock(
            Some(paired),
            Some(Reading::for_tests(
                filed + 90_000,
                Instant::now() + Duration::from_secs(60),
            )),
            filed,
        );
        assert_eq!(s.approval_clock_tick(), None);
        let wake = s.approval_wake.as_ref().unwrap();
        assert_eq!(wake.at, end - 90_000);
        assert_ne!(wake.task.id(), task);

        // The steady clock has not advanced by a day, but the wall clock has.
        clock.set(end + 1);
        rt.update(|_, _| {});
        crate::screen_tests::settle(&mut rt, 3);
        assert_eq!(rt.state.model.now, end + 1);
        assert!(rt.state.approval_wake.is_none());
    }

    #[test]
    fn a_day_cards_last_millisecond_arms_a_wake_without_a_data_arrival() {
        let data = recording(DAY, "cases.json");
        let sample = &data["cases"][2];
        let card = card(&day_record(sample));
        let last = sample["answer"]["at_ms"].as_i64().unwrap();
        let end = card.expires_at.unwrap();
        assert_eq!(last + 1, end);
        let clock = Rc::new(Cell::new(last));
        let mut rt = crate::screen_tests::window();
        let s = &mut rt.state;
        let (wake, woken) = mpsc::channel();
        *s.live = Some(crate::source::Live::for_avatar_benchmark(Arc::new(
            move || {
                let _ = wake.send(());
            },
        )));
        s.test_clock = Some(clock.clone());
        s.model.source = Source::Live;
        s.model.now = last;
        s.data.approvals.apply(Update::All(vec![card]));
        assert_eq!(s.approval_clock_tick(), None);
        assert_eq!(s.approval_wake.as_ref().unwrap().at, end);
        clock.set(end);
        woken
            .recv_timeout(Duration::from_secs(2))
            .expect("the deadline wakes a quiet app");
        assert_eq!(s.approval_clock_tick(), Some(end));
        assert!(s.approval_wake.is_none());
    }
}
