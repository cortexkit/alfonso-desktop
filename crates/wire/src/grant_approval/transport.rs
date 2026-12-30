use std::{
    future::Future,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
};

use chrono::TimeZone;
use subc_client_rs::CallError;

use super::{
    AnswerRequest, Current, Filing, Opening, Rules, SlotPhase,
    checks::SlotKey,
    outcomes::{Fold, fold_reply},
    signing::{Reservation, VaultParams},
    slots::{State, no_success},
    under_way::Keep,
};
use serde_json::Value;

use crate::{
    approval_registration::{LiveRoutes, Rules as Registration},
    permission_words::NOTHING_APPROVED,
    wire::{
        BUSY_WRITE, Op, call_options,
        conn::{CancelWrite, Conn, Write},
        consent::{Approvals, observation::GrantClock},
        maybe_sent, operation_options, request, transient_refusal,
        vault_answer::{ALLOW_AGAIN, TOO_LATE},
        vault_cards::{SignedReply, signed_reply},
    },
};

/// Borrow the live owners for dispatch or handoff. Neither call retains these
/// borrows or relies on a copy of the owners from an earlier step.
pub struct SendContext<'a, Z> {
    pub approvals: &'a Approvals,
    pub registration: &'a Registration,
    pub routes: &'a dyn LiveRoutes,
    pub zone: &'a Z,
}

impl<Z> SendContext<'_, Z> {
    fn sample(&self, clock: impl FnOnce() -> i64) -> Current<'_, Z> {
        Current {
            approvals: self.approvals,
            registration: self.registration,
            routes: self.routes,
            zone: self.zone,
            now_ms: clock(),
        }
    }
}

/// One rechecked answer, not yet handed to transport. Dropping it abandons
/// the reservation; it cannot start a send by itself.
#[must_use]
pub struct PendingSend {
    reservation: Reservation,
    write: Write,
    whole: Arc<Whole>,
}

/// Everything a decision sends, as bytes that are built once: a retry sends
/// the very same.
pub(super) struct Whole {
    vault: Option<VaultCall>,
    answer: Vec<u8>,
}

/// The approval that goes to the vault of the card's computer before the
/// answer goes to its Approvals.
struct VaultCall {
    /// The signed call, or the one this computer's vault asks the person about.
    op: Op,
    body: Vec<u8>,
    requests: Vec<String>,
}

/// What became of a [`Whole`].
enum Delivered {
    /// The answer to Approvals ended so.
    Answered(TransportResult),
    VaultRefused(&'static str),
    /// The card's computer holds its vault back from this app, so the vault
    /// never ran the request and Approvals was never asked.
    VaultHeld,
    /// Whether the vault granted isn't known, or it granted and the answer
    /// never left.
    Unfinished,
}

enum VaultSaid {
    Granted,
    Refused(&'static str),
    VaultHeld,
    /// It didn't look at the request now, which says nothing of an earlier
    /// time it got the same bytes.
    Busy,
    NotSent(CallError),
    Unknown,
}

impl VaultCall {
    /// `again` says that the vault may have had these bytes before.
    async fn ask(&self, write: &Write, again: bool) -> VaultSaid {
        let options = operation_options(self.op, call_options(), None);
        let reply = write.send(self.op, self.body.clone(), options).await;
        let refused = |code: &str| {
            log_line!("vault: secret.approve refused: {code}");
            VaultSaid::Refused(if again && code == TOO_LATE {
                ALLOW_AGAIN
            } else {
                refusal_words(code)
            })
        };
        match reply {
            Ok(body) => match signed_reply(&self.requests, &body) {
                SignedReply::Granted => VaultSaid::Granted,
                SignedReply::Busy => VaultSaid::Busy,
                SignedReply::Refused(code) => refused(&code),
                SignedReply::Unreadable => VaultSaid::Unknown,
            },
            Err(error) if maybe_sent(&error) => VaultSaid::Unknown,
            Err(CallError::Module(error))
                if crate::wire::vault_hold_refusal(&error.code, error.detail.as_ref()) =>
            {
                log_line!("vault: secret.approve refused: {}", error.code);
                VaultSaid::VaultHeld
            }
            Err(CallError::Module(error)) => {
                if transient_refusal(error.detail.as_ref()) {
                    VaultSaid::Busy
                } else {
                    refused(&error.code)
                }
            }
            Err(error) => VaultSaid::NotSent(error),
        }
    }
}

/// Why the vault granted nothing, in the words its other refusals use.
fn refusal_words(code: &str) -> &'static str {
    match code {
        "superseded" => "Nothing was allowed. A newer request has replaced this one.",
        "expired" => "Nothing was allowed. This request has expired.",
        "approval_declined" | "approval_unavailable" => NOTHING_APPROVED,
        _ => "Nothing was allowed. The vault refused this approval.",
    }
}

impl Whole {
    pub(super) fn of(vault: Option<VaultParams>, params: &Value) -> Self {
        let (_, _, answer) = request(Op::ConsentAnswer, params);
        let vault = vault.map(|vault| VaultCall {
            body: request(vault.op, &vault.params).2,
            op: vault.op,
            requests: vault.requests,
        });
        Self { vault, answer }
    }

    /// The call the vault gets first, as it is sent.
    pub(super) fn vault_request(&self) -> Option<(Op, &[u8])> {
        let vault = self.vault.as_ref()?;
        Some((vault.op, &vault.body))
    }

    pub(super) fn answer(&self) -> &[u8] {
        &self.answer
    }

    /// Whether the vault is asked before Approvals.
    pub(super) fn asks_vault(&self) -> bool {
        self.vault.is_some()
    }

    fn unsettled(&self) -> Fold {
        if self.vault.is_some() {
            Fold::Unfinished
        } else {
            Fold::Unknown
        }
    }

    /// Asks the vault first, if there is anything to ask it, and answers
    /// Approvals only once every request is granted. After a lost reply of the
    /// vault nothing goes again until the person asks for it.
    ///
    /// `again` says that these bytes went before, so nothing short of the
    /// vault's own reply to them proves that it didn't grant.
    ///
    /// `keep` is where the delivery is kept on disk: before the vault is asked,
    /// and again after its yes and before the answer goes.
    async fn deliver(&self, write: Write, again: bool, keep: Option<Box<Keep>>) -> Delivered {
        // Keep the answer bytes unchanged on a retry. The list and watch,
        // not these answers, tell Approvals which recovery cards we can handle.
        let Some(vault) = &self.vault else {
            let answer = self.answer.clone();
            return Delivered::Answered(
                write.send(Op::ConsentAnswer, answer, call_options()).await,
            );
        };
        if let Some(Keep { under_way, entry }) = keep.as_deref() {
            under_way.asked(entry.clone());
            under_way.written().await;
        }
        match vault.ask(&write, again).await {
            VaultSaid::Granted => {}
            VaultSaid::Refused(why) => return Delivered::VaultRefused(why),
            VaultSaid::VaultHeld => return Delivered::VaultHeld,
            VaultSaid::Busy | VaultSaid::NotSent(_) if again => return Delivered::Unfinished,
            VaultSaid::Busy => return Delivered::VaultRefused(BUSY_WRITE),
            VaultSaid::NotSent(error) => return Delivered::Answered(Err(error)),
            VaultSaid::Unknown => return Delivered::Unfinished,
        }
        if let Some(Keep { under_way, entry }) = keep.as_deref() {
            under_way.granted(&entry.key());
            under_way.written().await;
        }
        // Closing the window stops what hasn't left yet. Once the vault has
        // granted, the person's yes stands for all of the card, so the answer
        // no longer waits on the window.
        let rest = Write::new(write.conn().clone(), Arc::default());
        let reply = rest
            .send(Op::ConsentAnswer, self.answer.clone(), call_options())
            .await;
        match &reply {
            Err(error) if !matches!(error, CallError::Module(_)) && !maybe_sent(error) => {
                Delivered::Unfinished
            }
            _ => Delivered::Answered(reply),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnswerOutcome {
    /// Transport proves the request was not sent, or handoff was refused.
    NotSent,
    /// No decision can be attributed to this opening, including when a
    /// confirmed reply arrives after the opening has retired.
    Unknown,
    /// The filing computer refused the answer. This is not our decision.
    Refused,
    /// The first answer was committed on the bound route by this device.
    Accepted,
    /// The vault refused what the card asks of it, for the reason in these
    /// words. Nothing was sent to Approvals.
    VaultRefused(&'static str),
    /// The card's computer holds its vault back from this app. The vault
    /// never ran the request and nothing was sent to Approvals.
    VaultHeld,
}

/// The first poll either finished the attempt or started the owned continuation.
#[must_use]
pub enum Handoff {
    Complete(AnswerOutcome),
    Pending(Continuation),
}

type TransportResult = Result<Vec<u8>, CallError>;
type SendFuture = Pin<Box<dyn Future<Output = Delivered> + Send>>;

/// An already started write. Continue polling on the same runtime as the
/// handoff. Dropping it before it completes leaves the slot uncertain.
#[must_use]
pub struct Continuation {
    outstanding: Option<Outstanding>,
}

struct Outstanding {
    reservation: Reservation,
    send: SendFuture,
    clock: GrantClock,
    whole: Arc<Whole>,
    keep: Option<Box<Keep>>,
}

/// Lets the kept delivery go once the slot shows that nothing of it is left:
/// the card is answered, or the vault proved that it granted nothing.
fn forget_finished(state: &State, key: &SlotKey, keep: Option<&Keep>) {
    if let Some(Keep { under_way, entry }) = keep
        && matches!(state.phase(key), Some(SlotPhase::Free | SlotPhase::Settled))
    {
        under_way.over(&entry.key());
    }
}

impl Future for Continuation {
    type Output = AnswerOutcome;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let outstanding = self
            .outstanding
            .as_mut()
            .expect("a completed grant write cannot be polled again");
        let Poll::Ready(delivered) = outstanding.send.as_mut().poll(cx) else {
            return Poll::Pending;
        };
        let Outstanding {
            reservation,
            clock,
            whole,
            keep,
            ..
        } = self.outstanding.take().unwrap();
        let fold = match delivered {
            Delivered::Answered(reply) => {
                fold_reply(reply, &reservation.facts, reservation.choice.decision())
            }
            Delivered::VaultRefused(why) => Fold::VaultRefused(why).into(),
            Delivered::VaultHeld => Fold::VaultHeld.into(),
            Delivered::Unfinished => Fold::Unfinished.into(),
        };
        let outcome = if let Some(state) = reservation.state.upgrade() {
            let mut state = state.lock().unwrap();
            let outcome = state.finish_outstanding(
                &reservation.facts.key,
                reservation.token,
                fold,
                &clock,
                &whole,
            );
            forget_finished(&state, &reservation.facts.key, keep.as_deref());
            outcome
        } else {
            no_success(fold.fold.outcome())
        };
        Poll::Ready(outcome)
    }
}

impl Drop for Continuation {
    fn drop(&mut self) {
        if let Some(outstanding) = &self.outstanding {
            let reservation = &outstanding.reservation;
            if let Some(state) = reservation.state.upgrade() {
                let mut state = state.lock().unwrap();
                state.invalidate_attempt(&reservation.facts.key, reservation.token);
                state.finish_outstanding(
                    &reservation.facts.key,
                    reservation.token,
                    outstanding.whole.unsettled().into(),
                    &outstanding.clock,
                    &outstanding.whole,
                );
            }
        }
    }
}

impl Rules {
    /// Bind one inert send to the actual connection. The clock supplies the
    /// current milliseconds since the Unix epoch; no transport runs here.
    pub fn dispatch(
        &mut self,
        live: &SendContext<'_, impl TimeZone>,
        clock: impl FnOnce() -> i64,
        conn: Conn,
        answer: AnswerRequest,
    ) -> Result<PendingSend, AnswerOutcome> {
        let current = live.sample(clock);
        self.recheck(&current);
        let AnswerRequest {
            reservation,
            vault,
            params,
        } = answer;
        if !self.matches_press(&current, &reservation)
            || !reservation.facts.route.matches_conn(&conn)
        {
            return Err(AnswerOutcome::NotSent);
        }

        let whole = Whole::of(vault, &params);
        let cancel = Arc::new(CancelWrite::default());
        self.state
            .lock()
            .unwrap()
            .attach_cancel(&reservation.facts.key, reservation.token, cancel.clone())
            .ok_or(AnswerOutcome::NotSent)?;
        Ok(PendingSend {
            reservation,
            write: Write::new(conn, cancel),
            whole: Arc::new(whole),
        })
    }

    /// Recheck the live owners with a fresh clock sample (Unix milliseconds)
    /// and poll the write once before releasing those borrows.
    ///
    /// Call with the Tokio runtime that will drive the continuation entered.
    /// If this returns `Pending`, poll it again or spawn it on that runtime
    /// at once so the waker registered in the first poll stays live. The
    /// transport reached by that poll runs while the live owners are borrowed:
    /// it must not block or take app-state locks.
    pub fn handoff(
        &mut self,
        live: &SendContext<'_, impl TimeZone>,
        clock: impl FnOnce() -> i64,
        pending: PendingSend,
        cx: &mut Context<'_>,
    ) -> Handoff {
        let current = live.sample(clock);
        self.recheck(&current);
        let PendingSend {
            reservation,
            write,
            whole,
        } = pending;
        if !self.matches_press(&current, &reservation)
            || self
                .state
                .lock()
                .unwrap()
                .begin_handoff(&reservation.facts.key, reservation.token)
                .is_none()
        {
            return Handoff::Complete(AnswerOutcome::NotSent);
        }

        let clock = current.approvals.grant_clock();
        let keep = self.keep(&reservation.facts, &whole);
        launch(reservation, (write, false), (whole, keep), clock, cx)
    }

    /// Send the very bytes of an unfinished delivery once more, on a press, over
    /// `conn` to the same computer: its vault answers them as it did before,
    /// and then the answer goes. This app asks and signs nothing again. None
    /// when card `id` of `computer` has no such delivery, or changed since.
    pub fn resend(
        &mut self,
        live: &SendContext<'_, impl TimeZone>,
        clock: impl FnOnce() -> i64,
        conn: Conn,
        (computer, id): (&str, &str),
        cx: &mut Context<'_>,
    ) -> Option<(Filing, Handoff)> {
        let current = live.sample(clock);
        self.recheck(&current);
        let key = SlotKey {
            computer: computer.into(),
            id: id.into(),
        };
        let cancel = Arc::new(CancelWrite::default());
        let (attempt, whole) = {
            let mut state = self.state.lock().unwrap();
            // The connection it went over can be gone. What counts is that the
            // same computer still asks for exactly the same.
            let previous = state.unfinished(&key)?;
            let (now, _) = current.open_facts(id, previous.pick())?;
            if !now.route.matches_conn(&conn)
                || !previous.same_filing(&now)
                || previous.allow_choice != now.allow_choice
            {
                return None;
            }
            state.resume(&key, Arc::new(now), cancel.clone())?
        };
        let reservation = Reservation {
            state: Arc::downgrade(&self.state),
            facts: attempt.facts.clone(),
            choice: attempt.choice.clone(),
            token: attempt.token,
        };
        let filing = Filing(attempt.facts);
        let write = Write::new(conn, cancel);
        let clock = current.approvals.grant_clock();
        let keep = self.keep(&reservation.facts, &whole);
        let sent = launch(reservation, (write, true), (whole, keep), clock, cx);
        Some((filing, sent))
    }

    /// End this opening and cancel its attempt. A write already handed to
    /// transport remains outstanding until it resolves or is abandoned.
    pub fn cancel(&mut self, current: &Current<'_, impl TimeZone>, opening: &Opening) {
        self.recheck(current);
        self.state
            .lock()
            .unwrap()
            .retire(opening.window, opening.token);
    }

    fn matches_press(&self, current: &Current<'_, impl TimeZone>, held: &Reservation) -> bool {
        held.state.ptr_eq(&Arc::downgrade(&self.state))
            && current
                .choice_facts(&held.facts, held.choice.decision())
                .as_ref()
                == Some(held.choice.as_ref())
    }
}

/// Polls the write, sent again or for the first time, once with the live
/// owners still borrowed. The slot's lock
/// is released before transport code runs.
fn launch(
    reservation: Reservation,
    (write, again): (Write, bool),
    (whole, keep): (Arc<Whole>, Option<Box<Keep>>),
    clock: GrantClock,
    cx: &mut Context<'_>,
) -> Handoff {
    let (sent, kept) = (whole.clone(), keep.clone());
    let mut continuation = Continuation {
        outstanding: Some(Outstanding {
            reservation,
            clock,
            whole,
            keep,
            send: Box::pin(async move { sent.deliver(write, again, kept).await }),
        }),
    };
    match Pin::new(&mut continuation).poll(cx) {
        Poll::Ready(outcome) => Handoff::Complete(outcome),
        Poll::Pending => Handoff::Pending(continuation),
    }
}
