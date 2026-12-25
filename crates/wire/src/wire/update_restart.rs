//! The minute in which an update restarts CortexKit. The link to it is gone
//! then, and that is expected: every place that would say something on this
//! computer can't be reached says that CortexKit is restarting instead. This
//! file decides when that minute is and holds its one sentence, so no pane
//! has words of its own for it.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::doctor::Completion;
use crate::setup::Phase;
use crate::setup::state::SetupState;
use crate::setup::upgrade::Outcome;

pub const RESTARTING: &str = "CortexKit is restarting for the update.";
/// Under the sentence where it stands in place of the panes.
pub const RESTARTING_REASON: &str = "Your Fonsos go on when it\u{2019}s back.";
/// How long the words may stand, in seconds. Past it the restart has
/// failed, and the app says that it has no link, as it always does.
pub const LONGEST: f64 = 300.;

/// Set by the window's own thread ([`tell`]) and read wherever a failed
/// call's words are made, which can be any thread.
static NOW: AtomicBool = AtomicBool::new(false);

/// Says whether this computer's link is gone because of an update.
pub fn tell(restarting: bool) {
    NOW.store(restarting, Ordering::Relaxed);
}

/// `words`, which say that something on this computer can't be reached or
/// isn't running, or the restart's sentence while an update restarts it.
/// Only for a call that never reached a module: what a module answered keeps
/// its own words.
pub(super) fn instead_of(words: String) -> String {
    said(words, NOW.load(Ordering::Relaxed))
}

fn said(words: String, restarting: bool) -> String {
    if restarting { RESTARTING.into() } else { words }
}

/// Follows one update's run and the link, by the window's frame clock.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Restart {
    /// The restarts of the run already looked at.
    seen: u32,
    since: Option<f64>,
    /// The link has gone since the restart began.
    dropped: bool,
}

impl Restart {
    /// Looks at the run as it stands after everything that came, never line
    /// by line: a run read back from its first line passes its restart long
    /// after it happened. Returns whether the words stand now, which is only
    /// while the link is down.
    pub fn look(&mut self, run: Option<&SetupState>, link_up: bool, now: f64) -> bool {
        let Some(run) = run else {
            *self = Self::default();
            return false;
        };
        let restarts = run.restarts;
        let at_restart = matches!(run.phase, Some((Phase::Restart, _)));
        // Lines that stopped without an end say nothing of the run, which
        // goes on by itself.
        let over = matches!(run.run.completion, Completion::Ended { .. });
        // Fewer restarts than before is another run, or this one read again.
        if restarts < self.seen {
            *self = Self::default();
        }
        if restarts > self.seen {
            self.seen = restarts;
            if !over && (at_restart || !link_up) {
                self.since = Some(now);
                self.dropped = false;
            }
        }
        let Some(since) = self.since else {
            return false;
        };
        let gone_wrong = over
            && !matches!(
                run.upgrade.as_ref().map(|ended| &ended.result),
                Some(Outcome::Updated | Outcome::Partly)
            );
        let back = link_up && (self.dropped || over || !at_restart);
        if back || gone_wrong || now - since >= LONGEST {
            self.since = None;
            return false;
        }
        self.dropped |= !link_up;
        !link_up
    }

    /// Whether the restart is under way, the link gone already or not. A call
    /// can fail for it before the app hears that the link went.
    pub fn expected(&self) -> bool {
        self.since.is_some()
    }

    /// When the words end by themselves, for the window to wake then.
    pub fn deadline(&self) -> Option<f64> {
        self.since.map(|since| since + LONGEST)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::decode_line;

    const RUN: &str = fixture!("ck-upgrade-draft/draft-run.jsonl");
    /// The sample's line that says CortexKit restarts now.
    const RESTARTS: usize = 21;

    fn run(lines: usize) -> SetupState {
        let mut state = SetupState::default();
        for line in RUN.lines().take(lines) {
            state.apply(decode_line(line.as_bytes()));
        }
        state
    }

    #[test]
    fn the_words_stand_from_the_restart_until_the_link_is_back() {
        let mut restart = Restart::default();
        assert!(!restart.look(Some(&run(RESTARTS - 1)), false, 0.));
        assert!(
            !restart.look(Some(&run(RESTARTS)), true, 1.),
            "the link holds"
        );
        assert!(restart.look(Some(&run(RESTARTS)), false, 2.));
        // CortexKit is up again before this app's link is.
        assert!(restart.look(Some(&run(RESTARTS + 6)), false, 30.));
        assert!(!restart.look(Some(&run(RESTARTS + 6)), true, 31.));
        // A link lost later has nothing to do with the update.
        assert!(!restart.look(Some(&run(RESTARTS + 6)), false, 40.));
    }

    #[test]
    fn the_words_stand_five_minutes_at_most() {
        let mut restart = Restart::default();
        assert!(restart.look(Some(&run(RESTARTS)), false, 10.));
        assert_eq!(restart.deadline(), Some(310.));
        assert!(restart.look(Some(&run(RESTARTS)), false, 309.9));
        assert!(!restart.look(Some(&run(RESTARTS)), false, 310.));
        assert!(!restart.look(Some(&run(RESTARTS)), false, 311.));
        assert_eq!(restart.deadline(), None);
    }

    #[test]
    fn a_run_read_back_after_its_restart_never_says_it() {
        let mut restart = Restart::default();
        for lines in [RESTARTS + 6, usize::MAX] {
            assert!(!restart.look(Some(&run(lines)), true, 0.));
        }
        assert!(!restart.look(Some(&run(usize::MAX)), false, 1.));
        // The same with the link down for a reason of its own.
        assert!(!Restart::default().look(Some(&run(usize::MAX)), false, 0.));
    }

    #[test]
    fn a_failed_run_stops_saying_it_and_a_lost_pipe_does_not() {
        let mut restart = Restart::default();
        assert!(restart.look(Some(&run(RESTARTS)), false, 0.));
        let mut state = run(RESTARTS);
        state.process_ended(Some(1));
        assert!(restart.look(Some(&state), false, 1.));
        let mut state = run(RESTARTS);
        state.apply(decode_line(
            br#"{"schema":"ck.setup.event/v1","seq":22,"type":"end","exit_code":1,"upgrade":{"result":"failed","app":null,"undo":null}}"#,
        ));
        assert!(!restart.look(Some(&state), false, 2.));
    }

    #[test]
    fn one_sentence_stands_for_whatever_cant_be_reached() {
        let words = "Voice & Media can’t be reached right now.";
        assert_eq!(said(words.into(), false), words);
        assert_eq!(said(words.into(), true), RESTARTING);
    }
}
