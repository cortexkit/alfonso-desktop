//! The stored messages: the newest page, then a watch for what follows it.
//!
//! The app reads the newest page again when it cannot apply an answer or the
//! watch ends. A refusal for capacity retries the held claim instead, and a
//! refusal to let the app read the chat at all stops the follow.
//!
//! A session whose newest page is empty, as a new session's is, Occipital
//! watches with [`empty_claim`], sending the newest page once the first
//! message lands. If the reader refuses the claim `invalid_claim`, or the
//! page has no version to watch from, the app reads the page again each time
//! a reply ends, until it has messages.
//!
//! With `resume`, the claim a kept transcript held, the first read sends it
//! with the newest-page read. The answer adds the messages since, or, when
//! history was rewritten, replaces what it covers. If the read fails, or its
//! answer can't be read or applied, the newest page is read instead.

use super::{
    Asked, Limits, Millis, Refusal, RequestId, Turn, WatchId, Watched, claim_error, describe,
    log_route_dead, moved_away, not_readable,
    pause::{CLAIM_PAUSES, CapacityPause, Pause, after},
    read_failure, watch_capacity,
};
use crate::transcript::{
    ACCEPT_HELD_COPY, ClaimError, ClaimReply, EmptyAnswer, Held, Key, NotReadable, Outcome, Update,
    Watch, WatchedFloor, after_empty, answers_claim, apply_claimed, claim_answer, claim_notice,
    claim_page_params, claim_watch_params, empty_claim, empty_claim_page, empty_watch_params, page,
    send_claimed, send_facts, take_notice,
};
use serde_json::Value;
use std::{sync::Arc, time::Duration};

/// How long a chat whose agent moved to another computer waits before it is
/// read here again: long enough not to ask a question whose answer is known,
/// and short enough to notice the agent moving back.
const MOVED_RECHECK: Duration = Duration::from_secs(300);

/// How long an empty page waits to be read again while the runner still takes
/// in the chat's history.
const INTAKE_RECHECK: Duration = Duration::from_secs(5);

/// How old the last page read must be before a chat on screen, whose watch
/// finds no room, reads what it missed.
const READ_WITHOUT_WATCH: Duration = Duration::from_secs(30);

#[derive(Debug)]
pub(super) struct Rows {
    key: Key,
    limits: Limits,
    at: At,
    /// Before another newest page, after one that failed.
    page_pause: Pause,
    /// Before another watch or page, after a watch that ended without sending
    /// anything. A watch that sends something starts it over.
    watch_pause: Pause,
    capacity_pause: CapacityPause,
    /// When a page was last asked for, with a claim or without.
    last_read: Millis,
    /// Whether the runner is still taking in the history, as the newest page
    /// or the reader's last answer said. Once an answer says it is over, the
    /// newest page is read whole: the rest of the history went in under the
    /// same version, so a claim against what is held would match and bring
    /// none of it.
    intake: bool,
    /// Whether an empty page is watched with its version alone; it stops for
    /// good once a reader refuses that claim.
    empty_claims: bool,
    /// Whether a reply ended since [`At::AwaitEnd`] last used it up.
    reply_ended: bool,
    reopen: WatchReopen,
}

/// What the lane waits for. Only [`At::Page`] and [`At::Asking`] have a
/// request open, and never more than one.
#[derive(Debug)]
enum At {
    /// The answer to a newest page asked for without a claim.
    Page { id: RequestId, asked: Millis },
    /// The answer to a request that carries a claim. `params` are kept to
    /// ask the very same again, and `tries` counts how often that happened.
    Asking {
        claim: Claim,
        params: Value,
        tries: usize,
        open: Open,
    },
    /// The reader could not check the claim yet: it is asked again at
    /// `until`, or, with none, once the chat is shown again. `params` is the
    /// request to repeat, unless the claim is to be made new.
    Again {
        claim: Claim,
        params: Option<Value>,
        tries: usize,
        error: ClaimError,
        until: Option<Millis>,
    },
    /// Only a pause.
    Pause { until: Millis, then: Then },
    /// The end of the next reply, for a page there is nothing to watch from.
    AwaitEnd,
    /// The app's connection. Once it is back, the watch of `claim` goes on,
    /// or without one the newest page is read.
    Away { claim: Option<Claim> },
}

/// The four requests that carry a claim.
#[derive(Debug)]
enum Claim {
    /// The newest page, read from what is held. `since` is when it was first
    /// asked, for the log.
    Resume { held: Held, since: Millis },
    /// The watch that follows what is held.
    Watch { held: Held },
    /// The watch of a chat whose newest page was empty.
    EmptyWatch(EmptyPage),
    /// The newest page of such a chat, read while its watch finds no room.
    /// `watch_tries` go on counting once it is watched again.
    EmptyRead {
        empty: EmptyPage,
        watch_tries: usize,
    },
}

/// A newest page without messages, as the claim against it names it.
#[derive(Clone, Debug)]
struct EmptyPage {
    version: String,
    copy: Option<String>,
}

#[derive(Debug)]
enum Open {
    Call(RequestId),
    Watch {
        id: WatchId,
        /// Whether the subscription stands. A refusal before that and one
        /// after it are different answers.
        opened: bool,
        /// Whether it sent anything.
        delivered: bool,
        /// Whether it confirmed or replaced the held messages.
        answered: bool,
    },
}

#[derive(Debug)]
enum Then {
    Page,
    /// The same watch, its claim made from what is held by then.
    Watch {
        claim: Claim,
        tries: usize,
    },
    /// The same watch, unless what is held is so old by then that a chat on
    /// screen should be read first.
    WatchOrRead {
        claim: Claim,
        tries: usize,
    },
}

/// What came back for a page asked with a claim.
enum Answer<T> {
    Verdict(T),
    Refused(ClaimError),
    /// No app may read this chat.
    Over(NotReadable),
    Failed(String),
}

impl Claim {
    fn floor(&self) -> Option<&Arc<WatchedFloor>> {
        match self {
            Self::Resume { held, .. } | Self::Watch { held } => Some(&held.watched_floor),
            Self::EmptyWatch(_) | Self::EmptyRead { .. } => None,
        }
    }

    fn rereading(&self) -> bool {
        self.floor().is_some_and(|floor| floor.rereading())
    }

    fn params(&self, key: &Key, limits: Limits) -> Value {
        let (harness, session) = key;
        match self {
            Self::Resume { held, .. } => page_params(key, limits, Some(held)),
            Self::Watch { held } => claim_watch_params(harness, session, held, ACCEPT_HELD_COPY),
            Self::EmptyWatch(empty) => empty_watch_params(
                harness,
                session,
                &empty.version,
                empty.copy.as_deref(),
                ACCEPT_HELD_COPY,
            ),
            Self::EmptyRead { empty, .. } => {
                let mut params = page_params(key, limits, None);
                params["claim"] = empty_claim(&empty.version);
                params
            }
        }
    }
}

/// The newest page, as many messages of it as this app reads at once.
fn page_params((harness, session): &Key, limits: Limits, held: Option<&Held>) -> Value {
    let mut params = claim_page_params(harness, session, held, ACCEPT_HELD_COPY);
    params["limit"] = limits.page.into();
    params
}

impl Rows {
    pub(super) fn start(
        key: Key,
        limits: Limits,
        resume: Option<Held>,
        turn: &mut Turn<'_>,
    ) -> Self {
        let mut rows = Self {
            key,
            limits,
            at: At::AwaitEnd,
            page_pause: Pause::default(),
            watch_pause: Pause::default(),
            capacity_pause: CapacityPause::default(),
            last_read: turn.now,
            intake: false,
            empty_claims: true,
            reply_ended: false,
            reopen: WatchReopen::default(),
        };
        rows.at = match resume {
            Some(held) => rows.resume(held, turn),
            None => rows.read_page(turn),
        };
        rows
    }

    /// Closes the watch the lane holds, if any.
    pub(super) fn stop(self, turn: &mut Turn<'_>) {
        if let At::Asking { open, .. } = self.at {
            close(&open, turn);
        }
    }

    /// When the lane goes on by itself.
    pub(super) fn due(&self) -> Option<Millis> {
        match &self.at {
            At::Again { until, .. } => *until,
            At::Pause { until, .. } => Some(*until),
            At::Page { .. } | At::Asking { .. } | At::AwaitEnd | At::Away { .. } => None,
        }
    }

    /// Where a cut of the chat asks for a new page while the messages are
    /// watched.
    pub(super) fn watched_floor(&self) -> Option<&Arc<WatchedFloor>> {
        match &self.at {
            At::Asking {
                claim: claim @ Claim::Watch { .. },
                open: Open::Watch { opened: true, .. },
                ..
            } => claim.floor(),
            _ => None,
        }
    }

    /// Runs `step` on what the lane waits for, which it replaces.
    fn go(&mut self, turn: &mut Turn<'_>, step: impl FnOnce(&mut Self, At, &mut Turn<'_>) -> At) {
        let at = std::mem::replace(&mut self.at, At::AwaitEnd);
        self.at = step(self, at, turn);
    }

    /* ----------------------------------------------------------- events */

    pub(super) fn reply_ended(&mut self, turn: &mut Turn<'_>) {
        self.reply_ended = true;
        if matches!(self.at, At::AwaitEnd) {
            self.at = self.await_end(turn);
        }
    }

    pub(super) fn hidden(&mut self) {
        if let At::Again { until, .. } = &mut self.at {
            *until = None;
        }
    }

    /// The app keeps the transcript after its pane closes. Once someone
    /// reopens the chat, what the app still holds is checked anew.
    pub(super) fn shown(&mut self, turn: &mut Turn<'_>) {
        self.go(turn, |rows, at, turn| match at {
            At::Again {
                claim, until: None, ..
            } => rows.ask(claim, 0, None, turn),
            at => at,
        });
    }

    /// The app's connection went away, and with it whatever was open.
    pub(super) fn away(&mut self) {
        let claim = match std::mem::replace(&mut self.at, At::AwaitEnd) {
            At::Asking { claim, .. }
            | At::Again { claim, .. }
            | At::Pause {
                then: Then::Watch { claim, .. } | Then::WatchOrRead { claim, .. },
                ..
            } => Some(claim),
            At::Page { .. }
            | At::Pause {
                then: Then::Page, ..
            }
            | At::AwaitEnd => None,
            At::Away { claim } => claim,
        };
        self.reopen.ended("the connection was lost");
        self.at = At::Away {
            claim: claim.map(|claim| match claim {
                Claim::Resume { held, .. } | Claim::Watch { held } => Claim::Watch { held },
                Claim::EmptyWatch(empty) | Claim::EmptyRead { empty, .. } => {
                    Claim::EmptyWatch(empty)
                }
            }),
        };
    }

    /// The connection is back: nothing that failed before says anything about
    /// it, so every pause and every count of tries starts over.
    pub(super) fn back(&mut self, turn: &mut Turn<'_>) {
        self.go(turn, |rows, at, turn| {
            let At::Away { claim } = at else {
                return at;
            };
            rows.page_pause.reset();
            rows.watch_pause.reset();
            rows.capacity_pause.reset();
            match claim {
                Some(claim) => rows.ask(claim, 0, None, turn),
                None => {
                    // The page read now is newer than any end missed.
                    rows.reply_ended = false;
                    rows.read_page(turn)
                }
            }
        });
    }

    pub(super) fn tick(&mut self, turn: &mut Turn<'_>) {
        if self.due().is_none_or(|due| turn.now < due) {
            return;
        }
        self.go(turn, |rows, at, turn| match at {
            At::Again {
                claim,
                params,
                tries,
                error,
                ..
            } => {
                if claim.rereading() {
                    return rows.read_page(turn);
                }
                let tries = tries + 1;
                turn.log(format!(
                    "transcript: {}: the reader could not check what this app held: {error}. Asking again ({tries} of {}).",
                    rows.key.1,
                    CLAIM_PAUSES.len()
                ));
                rows.ask(claim, tries, params, turn)
            }
            At::Pause { then, .. } => match then {
                Then::Page => rows.read_page(turn),
                Then::Watch { claim, tries } => rows.ask(claim, tries, None, turn),
                Then::WatchOrRead { claim, tries } => rows.watch_or_read(claim, tries, turn),
            },
            at => at,
        });
    }

    pub(super) fn replied(
        &mut self,
        id: RequestId,
        result: Result<Vec<u8>, Refusal>,
        turn: &mut Turn<'_>,
    ) {
        self.go(turn, |rows, at, turn| match at {
            At::Page { id: open, asked } if open == id => rows.page_read(asked, result, turn),
            At::Asking {
                claim,
                params,
                tries,
                open: Open::Call(open),
            } if open == id => match claim {
                Claim::Resume { held, since } => {
                    rows.resumed(held, since, params, tries, result, turn)
                }
                Claim::EmptyRead { empty, watch_tries } => {
                    rows.empty_read(empty, watch_tries, params, tries, result, turn)
                }
                // Watches are answered by notices.
                claim @ (Claim::Watch { .. } | Claim::EmptyWatch(_)) => At::Asking {
                    claim,
                    params,
                    tries,
                    open: Open::Call(open),
                },
            },
            at => at,
        });
    }

    pub(super) fn opened(&mut self, id: WatchId, turn: &mut Turn<'_>) {
        let At::Asking {
            claim,
            open: Open::Watch {
                id: open, opened, ..
            },
            ..
        } = &mut self.at
        else {
            return;
        };
        if *open != id {
            return;
        }
        *opened = true;
        self.reopen.opened(&self.key.1, turn);
        // A cut can ask for a new page before the watch stands.
        if claim.rereading() {
            self.reread(turn);
        }
    }

    /// A cut let go of rows the claim stood on.
    pub(super) fn reread(&mut self, turn: &mut Turn<'_>) {
        if self.watched_floor().is_none() {
            return;
        }
        self.go(turn, |rows, at, turn| {
            if let At::Asking { open, .. } = at {
                close(&open, turn);
            }
            rows.reopen.ended("retained history needed a new page");
            rows.read_page(turn)
        });
    }

    pub(super) fn notice(&mut self, id: WatchId, bytes: &[u8], turn: &mut Turn<'_>) {
        self.go(turn, |rows, at, turn| match at {
            At::Asking {
                claim,
                params,
                tries,
                open: open @ Open::Watch { id: held, .. },
            } if held == id => match claim {
                Claim::EmptyWatch(empty) => {
                    rows.empty_notice(empty, params, tries, open, bytes, turn)
                }
                Claim::Watch { held } => rows.watch_notice(held, params, tries, open, bytes, turn),
                claim @ (Claim::Resume { .. } | Claim::EmptyRead { .. }) => At::Asking {
                    claim,
                    params,
                    tries,
                    open,
                },
            },
            at => at,
        });
    }

    pub(super) fn ended(&mut self, id: WatchId, result: Result<(), Refusal>, turn: &mut Turn<'_>) {
        self.go(turn, |rows, at, turn| match at {
            At::Asking {
                claim,
                params,
                tries,
                open:
                    Open::Watch {
                        id: held,
                        opened,
                        delivered,
                        answered,
                    },
            } if held == id => match claim {
                Claim::EmptyWatch(empty) => {
                    rows.empty_ended(empty, params, tries, opened, result, turn)
                }
                claim => {
                    if let Err(refusal) = &result
                        && let Some(error) = claim_error(refusal)
                    {
                        rows.reopen.ended("the claim was refused");
                        let params = (!answered).then_some(params);
                        return rows.refused(claim, params, tries, error, turn);
                    }
                    rows.watch_ended(claim, tries, opened, delivered, result, turn)
                }
            },
            at => at,
        });
    }

    /* --------------------------------------------------------- requests */

    /// Asks for the newest page without a claim.
    fn read_page(&mut self, turn: &mut Turn<'_>) -> At {
        self.last_read = turn.now;
        let params = page_params(&self.key, self.limits, None);
        At::Page {
            id: turn.call(Asked::Page, params),
            asked: turn.now,
        }
    }

    fn resume(&mut self, held: Held, turn: &mut Turn<'_>) -> At {
        self.last_read = turn.now;
        let since = turn.now;
        self.ask(Claim::Resume { held, since }, 0, None, turn)
    }

    /// Asks with `claim`: `again` is the request to repeat word for word, and
    /// without one the claim is made from what is held now.
    fn ask(&mut self, claim: Claim, tries: usize, again: Option<Value>, turn: &mut Turn<'_>) -> At {
        if claim.rereading() {
            if matches!(claim, Claim::Watch { .. }) {
                self.reopen.ended("retained history needed a new page");
            }
            return self.read_page(turn);
        }
        let params = again.unwrap_or_else(|| claim.params(&self.key, self.limits));
        let open = match &claim {
            Claim::Resume { .. } | Claim::EmptyRead { .. } => {
                Open::Call(turn.call(Asked::Page, params.clone()))
            }
            Claim::Watch { .. } | Claim::EmptyWatch(_) => Open::Watch {
                id: turn.watch(Watched::Transcript, params.clone()),
                opened: false,
                delivered: false,
                answered: false,
            },
        };
        At::Asking {
            claim,
            params,
            tries,
            open,
        }
    }

    fn pause(&self, pause: Duration, then: Then, turn: &Turn<'_>) -> At {
        At::Pause {
            until: after(turn.now, pause),
            then,
        }
    }

    fn pause_then_page(&mut self, turn: &Turn<'_>) -> At {
        let pause = self.page_pause.next();
        self.pause(pause, Then::Page, turn)
    }

    fn await_end(&mut self, turn: &mut Turn<'_>) -> At {
        if std::mem::take(&mut self.reply_ended) {
            self.read_page(turn)
        } else {
            At::AwaitEnd
        }
    }

    /// The reader could not check `claim`. A refusal that may pass leaves it
    /// alone; the same request is repeated until a verdict, a refusal for
    /// good, or a fresh opening of the chat. `params` is that request, or
    /// `None` where the claim must be made new.
    fn refused(
        &mut self,
        claim: Claim,
        params: Option<Value>,
        tries: usize,
        error: ClaimError,
        turn: &mut Turn<'_>,
    ) -> At {
        if let Some(&pause) = CLAIM_PAUSES.get(tries).filter(|_| !error.terminal) {
            return At::Again {
                claim,
                params,
                tries,
                error,
                until: turn.shown.then(|| after(turn.now, pause)),
            };
        }
        turn.log(format!(
            "transcript: {}: the reader could not check what this app held: {error}. Reading its newest page instead.",
            self.key.1
        ));
        if matches!(claim, Claim::EmptyWatch(_)) {
            self.empty_claims = !(error.terminal && error.code == "invalid_claim");
        }
        self.read_page(turn)
    }

    /// Waits for the reader to have room for a watch again.
    fn no_capacity(
        &mut self,
        claim: Claim,
        tries: usize,
        refusal: &Refusal,
        turn: &mut Turn<'_>,
    ) -> At {
        let (pause, first) = self.capacity_pause.next();
        if first {
            self.log_ended(refusal, turn);
        }
        self.pause(pause, Then::WatchOrRead { claim, tries }, turn)
    }

    fn log_ended(&self, refusal: &Refusal, turn: &mut Turn<'_>) {
        let words = describe(refusal, true, &mut turn.out.log);
        turn.log(format!(
            "transcript: {}: the watch ended, {words}",
            self.key.1
        ));
    }

    fn watch_or_read(&mut self, claim: Claim, tries: usize, turn: &mut Turn<'_>) -> At {
        if claim.rereading() {
            return self.read_page(turn);
        }
        let due = turn.now >= after(self.last_read, READ_WITHOUT_WATCH);
        if !turn.shown || !due {
            return self.ask(claim, tries, None, turn);
        }
        match claim {
            // A matching claim cannot fill the rest of a partial history
            // indexed under the same version.
            Claim::Watch { .. } if self.intake => self.read_page(turn),
            Claim::Watch { held } => self.resume(held, turn),
            Claim::EmptyWatch(empty) => {
                self.last_read = turn.now;
                let claim = Claim::EmptyRead {
                    empty,
                    watch_tries: tries,
                };
                self.ask(claim, 0, None, turn)
            }
            claim => self.ask(claim, tries, None, turn),
        }
    }

    /* ---------------------------------------------------------- answers */

    fn page_read(
        &mut self,
        asked: Millis,
        result: Result<Vec<u8>, Refusal>,
        turn: &mut Turn<'_>,
    ) -> At {
        let session = &self.key.1;
        // How long the newest page took, so a slow chat can be told apart
        // from a slow reader in the log.
        let took = turn.now - asked;
        let (update, moved) = match result {
            Ok(bytes) => match page(&bytes) {
                Ok(page) => {
                    turn.log(format!(
                        "transcript: {session}: newest page read in {took} ms, {} messages",
                        page.messages.len()
                    ));
                    return self.page_held(page, turn);
                }
                Err(reason) => (Update::Failed(reason), false),
            },
            Err(refusal) => {
                if let Some(refusal) = not_readable(Asked::Page.name(), &refusal) {
                    return turn.over(Update::NotReadable(refusal), At::AwaitEnd);
                }
                let update =
                    read_failure(&refusal, session, "newest page failed", &mut turn.out.log);
                (update, moved_away(&refusal))
            }
        };
        if let Update::Failed(reason) = &update {
            turn.log(format!(
                "transcript: {session}: newest page failed after {took} ms: {reason}"
            ));
        }
        turn.say(update);
        // Asking again soon can't succeed for an agent that moved away; any
        // other failure is tried again sooner.
        if moved {
            self.pause(MOVED_RECHECK, Then::Page, turn)
        } else {
            self.pause_then_page(turn)
        }
    }

    fn page_held(&mut self, page: crate::transcript::Page, turn: &mut Turn<'_>) -> At {
        self.page_pause.reset();
        self.intake = page.history_intake;
        let held = Held::from_page(&page);
        let empty = page
            .version
            .clone()
            .filter(|_| page.messages.is_empty())
            .map(|version| EmptyPage {
                version,
                copy: page.held_copy.clone(),
            });
        turn.say(Update::Page(page));
        turn.say(Update::Held(held.clone()));
        match (held, empty) {
            (Some(held), _) => self.ask(Claim::Watch { held }, 0, None, turn),
            // Intake can finish between this read and opening an empty watch,
            // with no first send to wake it. A page without a version cannot
            // be watched at all.
            (None, _) if self.intake => self.pause(INTAKE_RECHECK, Then::Page, turn),
            // An empty page is watched from its version, where the reader
            // takes that claim.
            (None, Some(empty)) if self.empty_claims => {
                self.ask(Claim::EmptyWatch(empty), 0, None, turn)
            }
            // A session the reader does not serve, or a page without a
            // version, has nothing to watch from: its next reply's end says
            // when to read the page again.
            (None, _) => self.await_end(turn),
        }
    }

    fn resumed(
        &mut self,
        held: Held,
        since: Millis,
        params: Value,
        tries: usize,
        result: Result<Vec<u8>, Refusal>,
        turn: &mut Turn<'_>,
    ) -> At {
        let took = turn.now - since;
        let session = &self.key.1;
        let claimed = match answer(result, claim_answer, turn) {
            Answer::Verdict(claimed) => claimed,
            Answer::Refused(error) => {
                let claim = Claim::Resume { held, since };
                return self.refused(claim, Some(params), tries, error, turn);
            }
            Answer::Over(refusal) => {
                return turn.over(Update::NotReadable(refusal), At::AwaitEnd);
            }
            Answer::Failed(reason) => {
                turn.log(format!(
                    "transcript: {session}: {reason} after {took} ms, so its newest page is read"
                ));
                return self.read_page(turn);
            }
        };
        let Some(next) = apply_claimed(&held, &claimed, &mut turn.out.updates) else {
            turn.log(format!(
                "transcript: {session}: the reader's answer to what this app held can't be applied, so its newest page is read"
            ));
            return self.read_page(turn);
        };
        // A matched claim brings the messages after it; any other answer
        // brings history that replaces what was held.
        let how = match &claimed.outcome {
            Outcome::Matched => format!("{} new", claimed.new_turns.len()),
            Outcome::Diverged => "history rewritten, replaced from there".into(),
            Outcome::CursorExpired => "claim unknown, newest page taken".into(),
            Outcome::OutsideWindow => "claim outside window, newest page taken".into(),
            Outcome::Unchanged => "nothing new".into(),
            Outcome::Other(other) => format!("answered {other}"),
        };
        // The run the answer names goes in the line too: Stop names the run
        // the app holds, so a stop that ended nothing can be traced to the
        // run this answer left in place.
        let run = match &claimed.last_run {
            Some(run) => format!("run {} {}", run.run_id, run.state),
            None => "no run named".into(),
        };
        turn.log(format!(
            "transcript: {session}: read on from the claim it held in {took} ms, {how}, {run}"
        ));
        self.intake = claimed.history_intake;
        self.ask(Claim::Watch { held: next }, 0, None, turn)
    }

    fn empty_read(
        &mut self,
        empty: EmptyPage,
        watch_tries: usize,
        params: Value,
        tries: usize,
        result: Result<Vec<u8>, Refusal>,
        turn: &mut Turn<'_>,
    ) -> At {
        let failed = match answer(result, empty_claim_page, turn) {
            Answer::Verdict(EmptyAnswer::Page(page)) => match Held::from_page(&page) {
                Some(held) => {
                    self.intake = page.history_intake;
                    turn.say(Update::Page(page));
                    turn.say(Update::Held(Some(held.clone())));
                    return self.ask(Claim::Watch { held }, 0, None, turn);
                }
                None => "the answer to the empty page claim had no message claim".into(),
            },
            // Still empty: the answer is the session's facts, for the claim
            // made.
            Answer::Verdict(EmptyAnswer::Unchanged(claimed)) => {
                if answers_claim(&claimed, &params["claim"], &empty.version) {
                    send_facts(&claimed, &mut turn.out.updates);
                    if claimed.history_intake {
                        return self.read_page(turn);
                    }
                    return self.ask(Claim::EmptyWatch(empty), watch_tries, None, turn);
                }
                "the answer to the empty page claim named another claim".into()
            }
            Answer::Refused(error) => {
                let claim = Claim::EmptyRead { empty, watch_tries };
                return self.refused(claim, Some(params), tries, error, turn);
            }
            Answer::Over(refusal) => {
                return turn.over(Update::NotReadable(refusal), At::AwaitEnd);
            }
            Answer::Failed(reason) => reason,
        };
        turn.log(format!(
            "transcript: {}: {failed}, so its newest page is read",
            self.key.1
        ));
        self.read_page(turn)
    }

    /* ---------------------------------------------------------- watches */

    fn watch_notice(
        &mut self,
        mut held: Held,
        params: Value,
        mut tries: usize,
        mut open: Open,
        bytes: &[u8],
        turn: &mut Turn<'_>,
    ) -> At {
        self.capacity_pause.reset();
        self.watch_pause.reset();
        let said = take_notice(
            &mut held,
            &mut self.intake,
            &self.key.1,
            bytes,
            &mut turn.out.updates,
        );
        let claim = Claim::Watch { held };
        let mut confirmed = false;
        if let Open::Watch {
            delivered,
            answered,
            ..
        } = &mut open
        {
            *delivered = true;
            *answered |= matches!(said, Watch::Kept);
            confirmed = *answered;
        }
        match said {
            Watch::Queued => {}
            Watch::Kept => tries = 0,
            Watch::Refused(error) => {
                close(&open, turn);
                self.reopen.ended("the claim was refused");
                // Without a reply that confirmed or replaced the held
                // messages, the reader still needs the same claim.
                let params = (!confirmed).then_some(params);
                return self.refused(claim, params, tries, error, turn);
            }
            Watch::Read => {
                close(&open, turn);
                self.reopen.ended("a notice needed a new page");
                return self.read_page(turn);
            }
        }
        At::Asking {
            claim,
            params,
            tries,
            open,
        }
    }

    /// The end of a watch, but for one whose claim could not be checked.
    fn watch_ended(
        &mut self,
        claim: Claim,
        tries: usize,
        opened: bool,
        delivered: bool,
        result: Result<(), Refusal>,
        turn: &mut Turn<'_>,
    ) -> At {
        match result {
            Err(Refusal::RouteDead(words)) => {
                log_route_dead(&words, &mut turn.out.log);
                self.reopen.ended("the route was lost");
                self.capacity_pause.reset();
                let pause = self.watch_pause.next();
                return self.pause(pause, Then::Watch { claim, tries }, turn);
            }
            // A capacity refusal reopens from what is held, without a new
            // page.
            Err(refusal) if watch_capacity(&refusal) => {
                self.reopen.ended("the reader was at capacity");
                return self.no_capacity(claim, tries, &refusal, turn);
            }
            Err(refusal) => {
                if let Some(refusal) = not_readable(Watched::Transcript.name(), &refusal) {
                    return turn.over(Update::NotReadable(refusal), At::AwaitEnd);
                }
                if opened {
                    self.reopen.ended("the watch failed");
                    self.log_ended(&refusal, turn);
                } else {
                    self.reopen.ended("the watch was refused");
                    let session = &self.key.1;
                    let update =
                        read_failure(&refusal, session, "watch refused", &mut turn.out.log);
                    turn.say(update);
                }
            }
            Ok(()) => self.reopen.ended("the watch closed normally"),
        }
        self.capacity_pause.reset();
        if delivered {
            return self.read_page(turn);
        }
        let pause = self.watch_pause.next();
        self.pause(pause, Then::Page, turn)
    }

    /// While the page stays empty the reader sends only `unchanged` answers
    /// with the session's facts, and `cursor_expired` with the newest page
    /// once a message lands, which is sent to the transcript as a replaced
    /// page.
    fn empty_notice(
        &mut self,
        empty: EmptyPage,
        params: Value,
        tries: usize,
        open: Open,
        bytes: &[u8],
        turn: &mut Turn<'_>,
    ) -> At {
        let claimed = match claim_notice(bytes) {
            Ok(ClaimReply::Verdict(claimed)) => claimed,
            Ok(ClaimReply::Refused(error)) => {
                close(&open, turn);
                return self.empty_refused(empty, params, tries, error, turn);
            }
            Err(reason) => {
                turn.log(format!("transcript: {reason}"));
                close(&open, turn);
                return self.empty_needs_page(turn);
            }
        };
        if claimed.history_intake {
            turn.say(Update::Intake);
            close(&open, turn);
            return self.empty_needs_page(turn);
        }
        // While the page stays empty, the reader answers `unchanged` on this
        // same watch each time the session's facts change. Each such answer
        // is applied and the watch goes on.
        if claimed.outcome == Outcome::Unchanged {
            if answers_claim(&claimed, &params["claim"], &empty.version) {
                send_facts(&claimed, &mut turn.out.updates);
                return At::Asking {
                    claim: Claim::EmptyWatch(empty),
                    params,
                    tries,
                    open,
                };
            }
            turn.log(format!(
                "transcript: {}: a notice that the empty page is unchanged named another claim, so its newest page is read",
                self.key.1
            ));
            close(&open, turn);
            return self.empty_needs_page(turn);
        }
        close(&open, turn);
        let next = after_empty(&empty.version, &claimed);
        let Some(held) = send_claimed(&claimed, None, next, &mut turn.out.updates) else {
            return self.empty_needs_page(turn);
        };
        self.reopen.ended("the first message arrived");
        self.capacity_pause.reset();
        self.ask(Claim::Watch { held }, 0, None, turn)
    }

    fn empty_ended(
        &mut self,
        empty: EmptyPage,
        params: Value,
        tries: usize,
        opened: bool,
        result: Result<(), Refusal>,
        turn: &mut Turn<'_>,
    ) -> At {
        let refusal = match result {
            Ok(()) => return self.empty_needs_page(turn),
            Err(Refusal::RouteDead(words)) => {
                log_route_dead(&words, &mut turn.out.log);
                self.reopen.ended("the route was lost");
                self.capacity_pause.reset();
                let pause = self.watch_pause.next();
                let claim = Claim::EmptyWatch(empty);
                return self.pause(pause, Then::Watch { claim, tries }, turn);
            }
            Err(refusal) => refusal,
        };
        if watch_capacity(&refusal) {
            self.reopen.ended("the reader was at capacity");
            return self.no_capacity(Claim::EmptyWatch(empty), tries, &refusal, turn);
        }
        if let Some(error) = claim_error(&refusal) {
            return self.empty_refused(empty, params, tries, error, turn);
        }
        if let Some(refusal) = not_readable(Watched::Transcript.name(), &refusal) {
            return turn.over(Update::NotReadable(refusal), At::AwaitEnd);
        }
        if opened && matches!(&refusal, Refusal::Module(body) if body.code == "invalid_claim") {
            turn.log(format!(
                "transcript: {}: the reader takes no claim for an empty page",
                self.key.1
            ));
            self.reopen.ended("the empty claim was refused");
            self.capacity_pause.reset();
            self.empty_claims = false;
            return self.read_page(turn);
        }
        let what = if opened {
            "watch ended"
        } else {
            "watch refused"
        };
        let update = read_failure(&refusal, &self.key.1, what, &mut turn.out.log);
        turn.say(update);
        self.empty_needs_page(turn)
    }

    fn empty_refused(
        &mut self,
        empty: EmptyPage,
        params: Value,
        tries: usize,
        error: ClaimError,
        turn: &mut Turn<'_>,
    ) -> At {
        self.reopen.ended("the empty claim was refused");
        self.capacity_pause.reset();
        self.refused(Claim::EmptyWatch(empty), Some(params), tries, error, turn)
    }

    /// The watch of an empty page ended, failed, or sent what can't be
    /// applied.
    fn empty_needs_page(&mut self, turn: &mut Turn<'_>) -> At {
        self.reopen.ended("an empty watch needed a new page");
        self.capacity_pause.reset();
        self.pause_then_page(turn)
    }
}

fn close(open: &Open, turn: &mut Turn<'_>) {
    if let Open::Watch { id, .. } = open {
        turn.close(*id);
    }
}

/// What came back for a page asked with a claim, read by `decode`.
fn answer<T>(
    result: Result<Vec<u8>, Refusal>,
    decode: impl FnOnce(&[u8]) -> Result<ClaimReply<T>, String>,
    turn: &mut Turn<'_>,
) -> Answer<T> {
    match result {
        Ok(bytes) => match decode(&bytes) {
            Ok(ClaimReply::Verdict(verdict)) => Answer::Verdict(verdict),
            Ok(ClaimReply::Refused(error)) => Answer::Refused(error),
            Err(reason) => Answer::Failed(reason),
        },
        Err(refusal) => {
            if let Some(error) = claim_error(&refusal) {
                Answer::Refused(error)
            } else if let Some(refusal) = not_readable(Asked::Page.name(), &refusal) {
                Answer::Over(refusal)
            } else {
                Answer::Failed(describe(&refusal, true, &mut turn.out.log))
            }
        }
    }
}

/// What ended the last open watch, for one log line once another stands.
#[derive(Debug, Default)]
struct WatchReopen {
    was_open: bool,
    after: Option<&'static str>,
}

impl WatchReopen {
    fn ended(&mut self, reason: &'static str) {
        // Failed attempts don't replace what ended the last open watch.
        if self.was_open {
            self.after.get_or_insert(reason);
        }
    }

    fn opened(&mut self, session: &str, turn: &mut Turn<'_>) {
        self.was_open = true;
        if let Some(reason) = self.after.take() {
            turn.log(format!(
                "transcript: {session}: the watch reopened after {reason}"
            ));
        }
    }
}
