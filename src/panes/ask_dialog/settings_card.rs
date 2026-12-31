//! A settings card on this computer's or a paired computer's list: its one
//! Approve press, and what its dialog says when an approval ends. Core's
//! rules (`alfonso_core::settings_card_approval`) decide all of it from what
//! the app holds; this file gives them that and draws nothing itself.

use std::sync::Arc;

use alfonso_core::approval_registration::LocalState;
use alfonso_core::approval_registration::first_allow::{Carried, FirstAllow};
use alfonso_core::gate::Press;
use alfonso_core::panes::approval_key::first_allow::Step;
use alfonso_core::panes::approval_key::{self as words, CardFace, CardStage};
use alfonso_core::panes::ask_dialog::{answer, approval::sheet};
use alfonso_core::settings_card_approval::{
    APPROVE, Accepted, KIND, Paired, Refusal, Review, Reviewed, RoundState, SignError, Standing,
    reviewed, standing,
};
use alfonso_core::wire::consent::{AnswerRequest, Card};
use rune::Tx;

use super::send::{can_act, option_key, waiting};
use super::{Dialog, Opened, approval_view::rows, sender};
use crate::source::approval_key::presence_ui::authorize;
use crate::source::approval_key::settings::Returned;
use crate::source::approval_key::{first_allow, owner};
use crate::source::reach::ChatAt;
use crate::state::{App, Which, WindowId};

/// A replacement can reuse both the id and round. Keep the creation time,
/// plan and connection from the press, not the last draw while waiting.
pub(super) struct Pending {
    request: Arc<AnswerRequest>,
    origin: ChatAt,
    created: i64,
    plan: Arc<alfonso_core::settings_card_approval::Plan>,
}

impl Pending {
    pub(super) fn for_answer(s: &App, request: &Arc<AnswerRequest>) -> Option<Box<Self>> {
        if !request.is_settings_answer() {
            return None;
        }
        let card = s.data.approvals.cards.get(request.id())?;
        Some(Box::new(Self {
            request: request.clone(),
            origin: s.data.ask_at(request.id()),
            created: card.created_at,
            plan: card.plan.clone()?,
        }))
    }

    pub(super) fn signed(&self) -> bool {
        self.request.is_signed_settings()
    }

    fn current(&self, s: &App) -> bool {
        let id = self.request.id();
        // The watch can remove a successfully answered card before its reply.
        s.data.approvals.cards.get(id).is_none_or(|card| {
            card.round == self.request.round()
                && card.created_at == self.created
                && card.plan.as_ref() == Some(&self.plan)
                && s.data.ask_at(id) == self.origin
        })
    }
}

/// A replacement card ends only the old wait. The new card stays listed and
/// its controls need a new press, even if the old answer succeeded.
pub(super) fn discard_replaced(s: &mut App, which: impl Which, id: &str) -> bool {
    let replaced = sender::in_window(&s.windows, which, id)
        .and_then(|opened| opened.settings_sent.as_ref())
        .is_some_and(|sent| !sent.current(s));
    if replaced && let Some(opened) = sender::in_window_mut(&mut s.windows, which, id) {
        opened.settings_sent = None;
        opened.approval_sending = None;
        opened.approval_recheck = None;
        opened.exchange.sending = false;
        opened.change.answer = Default::default();
    }
    replaced
}

/// After the dialog closes, the watch tells us when the request ends. A
/// late answer must not close a new dialog or another computer's card.
pub(super) fn accepts_reply(s: &mut App, which: impl Which, request: &Arc<AnswerRequest>) -> bool {
    let id = request.id();
    let sent =
        sender::in_window(&s.windows, which, id).and_then(|opened| opened.settings_sent.as_ref());
    if !request.is_settings_answer() {
        return sent.is_none() && !asks_for_settings(s, id);
    }
    sent.is_some_and(|held| Arc::ptr_eq(&held.request, request)) && !discard_replaced(s, which, id)
}

/// Where settings card `id` stands for this computer's own approval; none
/// for any other card, and where only the phone can approve it.
pub(super) fn stage(s: &App, which: Option<WindowId>, id: &str) -> Option<CardStage> {
    if !asks_for_settings(s, id) || crate::source::settings_waiting::has_program_review(s, id) {
        return None;
    }
    if let Some(stage) = s.data.approval_keys.settings.scene {
        return Some(stage);
    }
    let looks = which.is_some_and(|which| s.windows.get(which).gate.looks_only());
    if looks || s.data.approval_keys.look_only {
        return None;
    }
    // While a first Approve pressed here runs, its step says more than what
    // the registration says at that moment.
    if let Some(step) = which.and_then(|which| first_step(s, which, id)) {
        return Some(CardStage::First(Some(step)));
    }
    let (stands, round) = s.data.settings_card(id, s.model.now, |current, rules| {
        let round = rules.under_way(id).or_else(|| {
            current
                .card
                .and_then(|card| rules.round_on(card, s.data.approvals.computer_of(id)))
        });
        (standing(current), round)
    });
    match (stands, round) {
        // Whatever the registration or the card says since, the person is
        // being asked.
        (Standing::Ready | Standing::Registration(_), Some(RoundState::Checking)) => {
            Some(CardStage::Waiting)
        }
        (_, Some(RoundState::Spent)) => None,
        // Another computer's card needs this computer's approvals set up
        // there first, which the card itself offers.
        (Standing::Phone(Refusal::NotHere), _) => set_up_there(s, which, id),
        (Standing::Phone(_), _) => None,
        (Standing::Ready, _) => Some(CardStage::Ready),
        (Standing::Registration(state), _) => Some(match state {
            LocalState::Off if s.data.approval_keys.first_allow_offered() => CardStage::First(None),
            LocalState::Off => CardStage::NotSetUp,
            LocalState::SettingUp => CardStage::SettingUp,
            LocalState::Confirming => which
                .and_then(|which| owner::card_observer_here(s, which, id))
                .map_or(CardStage::Typed, CardStage::Observer),
            _ => CardStage::Checking,
        }),
    }
}

/// How far this computer's approvals are set up on the paired computer that
/// lists card `id`, while the card can't be signed for it yet; none for a card
/// of this computer's own and where only the phone can answer.
fn set_up_there(s: &App, which: Option<WindowId>, id: &str) -> Option<CardStage> {
    let computer = s.data.approvals.computer_of(id)?;
    if !s.data.approval_keys.routed(computer) {
        return None;
    }
    let which = which.unwrap_or_else(|| s.windows.first_id());
    let (_, stage) = super::approval_view::paired_stage(s, which, id)?;
    match stage {
        CardStage::Phone => None,
        // Set up, but this card can't be signed over the connection it came
        // by yet. The status read that the open card asks for settles it.
        CardStage::Ready | CardStage::Waiting => Some(CardStage::Checking),
        stage => Some(stage),
    }
}

/// The step the first Approve pressed on card `id` in the dialog open in
/// `which` has come to; none while none runs there.
fn first_step(s: &App, which: WindowId, id: &str) -> Option<Step> {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return None;
    };
    let surface = owner::Surface::Card(id.to_owned());
    s.data
        .approval_keys
        .first_allow_step(which, &surface, opened.serial())
}

/// Whether `id` is a settings card, on whichever list.
pub(super) fn asks_for_settings(s: &App, id: &str) -> bool {
    let card = s.data.approvals.cards.get(id);
    card.is_some_and(|card| card.kind == KIND)
}

/// Whether `id` is a settings card on this computer's own list.
pub(super) fn listed_here(s: &App, id: &str) -> bool {
    asks_for_settings(s, id) && s.data.approvals.computer_of(id).is_none()
}

/// Whether settings card `id` can be approved on this computer, now or
/// after a step the card itself offers, so nothing sends the person to the
/// phone for it.
pub(crate) fn approvable_here(s: &App, which: Option<WindowId>, id: &str) -> bool {
    stage(s, which, id).is_some()
}

pub(super) fn returned_line(s: &App, id: &str, can_approve: bool) -> Option<String> {
    let card = s.data.approvals.cards.get(id)?;
    card.plan.as_ref()?;
    let keys = &s.data.approval_keys;
    let _ = keys.seen();
    Accepted::line(
        keys.settings.accepted(),
        card,
        s.data.approvals.computer_of(id),
        s.data.approvals.clock_of(id),
        s.model.now,
        s.zone(),
        can_approve,
    )
}

pub(super) fn face(s: &App, stage: CardStage) -> CardFace {
    let keys = &s.data.approval_keys;
    words::card_here(&keys.here_view().here(keys.system), stage)
}

/// Whether an approval of card `id` is being confirmed or is on its way:
/// nothing else may answer the card meanwhile, from any window.
pub(super) fn busy(s: &App, id: &str) -> bool {
    if matches!(
        s.data.approval_keys.settings.scene,
        Some(CardStage::Waiting | CardStage::First(Some(_)))
    ) {
        return true;
    }
    if !asks_for_settings(s, id) {
        return false;
    }
    if listed_here(s, id)
        && s.data.approvals.cards[id]
            .plan
            .as_deref()
            .is_some_and(|plan| s.data.settings_waiting.waiting.awaiting_file_result(plan))
    {
        return true;
    }
    s.data.approval_keys.first_allow_runs(id)
        || s.data
            .settings_card(id, s.model.now, |_, rules| rules.under_way(id).is_some())
}

/// Whether a settings card on this computer's list names a project or a
/// workspace, whose name the card has to show.
pub(crate) fn wants_registry(s: &App) -> bool {
    let approvals = &s.data.approvals;
    approvals.cards.values().any(|card| {
        card.plan.as_ref().is_some_and(|plan| plan.needs_names())
            && approvals.computer_of(&card.id).is_none()
    })
}

/// Keeps, for a press, the approval this draw offers with the row it is on;
/// none while it offers none.
pub(super) fn keep_drawn(s: &App, opened: &Opened, foot: &sheet::Foot<'_>) {
    let ready = foot.ordinary.iter().find(|row| {
        row.option.id.as_deref() == Some(APPROVE)
            && matches!(
                row.state,
                sheet::ChoiceState::Ready | sheet::ChoiceState::Readied
            )
    });
    let drawn = ready.and_then(|row| {
        let review = s
            .data
            .settings_card(&opened.id, s.model.now, |current, rules| {
                rules.review(current).ok()
            })?;
        Some((row.index, review))
    });
    let first = ready
        .filter(|_| {
            opened
                .paired_target
                .borrow()
                .as_ref()
                .is_some_and(|there| there.stage == CardStage::First(None))
        })
        .and_then(|row| Some((row.index, first_approve(s, &opened.id)?)));
    if *opened.settings_drawn.borrow() != drawn {
        *opened.settings_drawn.borrow_mut() = drawn;
    }
    if *opened.settings_first.borrow() != first {
        *opened.settings_first.borrow_mut() = first;
    }
}

/// The Approve of card `id` that sets this computer's approvals up first, as
/// a press on it would be now.
fn first_approve(s: &App, id: &str) -> Option<FirstAllow<Reviewed>> {
    let keys = &s.data.approval_keys;
    if !keys.first_allow_offered() {
        return None;
    }
    let setup = keys.registration.prepare_local_setup()?;
    let shown = s.data.settings_card(id, s.model.now, |current, rules| {
        reviewed(current, rules).ok()
    })?;
    FirstAllow::new(setup, shown)
}

/// A press on the Approve this card drew, at row `index`, for `drawn`, while
/// this computer's approvals aren't set up yet: it sets them up and then
/// approves this very card. The system asks the person twice, so one press
/// goes straight on.
pub(super) fn pressed_first(
    s: &mut App,
    index: usize,
    drawn: FirstAllow<Reviewed>,
    press: Press,
    tx: &mut Tx,
) {
    let which = s.windows.id_of(tx.window_key());
    if !answer::counts(press, can_act(s, which)) || !rows::answerable(s, which, index) {
        return;
    }
    let Some(opened) = waiting(s, which) else {
        return;
    };
    let (id, serial) = (opened.id.clone(), opened.serial());
    if crate::source::settings_waiting::has_program_review(s, &id)
        || first_approve(s, &id).as_ref() != Some(&drawn)
    {
        alfonso_core::log_line!("settings approval: the card changed before the press");
        return;
    }
    let seat = owner::Seat {
        window: which,
        surface: owner::Surface::Card(id),
        control: option_key(index),
    };
    if first_allow::begin(s, seat, serial, drawn, press, first_allow::Answer::Settings)
        && let Some(opened) = waiting(s, which)
    {
        opened.exchange.failure = None;
    }
}

/// Goes on with an Approve pressed before this computer's approvals were set
/// up, now that they are and `fresh` was read again. Its press was used then:
/// `carried` stands for it, and the rules check it. Whether the ordinary
/// signature started.
pub(crate) fn start_carried(
    s: &mut App,
    which: WindowId,
    carried: Carried<Reviewed>,
    fresh: &Card,
    at: std::time::Instant,
) -> bool {
    let now = s.app_clock_ms();
    let Some(opened) = waiting(s, which) else {
        return false;
    };
    let (id, opening) = (opened.id.clone(), opened.serial());
    if crate::source::settings_waiting::has_program_review(s, &id) {
        return false;
    }
    let Some(signer) = s.data.approval_keys.settings_signer(&fresh.title, None) else {
        return false;
    };
    let started = s.data.settings_step(&id, true, now, |current, rules| {
        rules.start_carried(current, carried, fresh, at)
    });
    match started {
        Ok(job) => {
            s.data
                .approval_keys
                .sign_settings(job, signer, id, which, opening);
            true
        }
        Err(refusal) => {
            alfonso_core::log_line!("settings approval: the first press ended: {refusal:?}");
            false
        }
    }
}

/// A first Approve pressed on card `id` in `which`, in its dialog's opening
/// `serial`, ended without an answer: the card says why, if it is still open.
pub(crate) fn first_allow_ended(
    s: &mut App,
    which: WindowId,
    id: &str,
    serial: u64,
    words: String,
) {
    if s.windows.has(which)
        && let Some(opened) = waiting(s, which)
        && opened.id == id
        && opened.serial() == serial
    {
        opened.exchange.failure = Some(words);
    }
}

/// A press on the Approve this card drew, at row `index`, for `drawn`. This
/// computer asks the person before it signs, so one press goes straight on.
pub(super) fn pressed(s: &mut App, index: usize, drawn: Review, press: Press, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    if !answer::counts(press, can_act(s, which)) || !rows::answerable(s, which, index) {
        return;
    }
    let now = s.app_clock_ms();
    let id = drawn.card().id.clone();
    if crate::source::settings_waiting::has_program_review(s, &id) {
        return;
    }
    let title = drawn.card().title.clone();
    let computer = drawn.computer_name().map(str::to_owned);
    // Only what was drawn is approved, and only while it is still so.
    let same = s.data.settings_card(&id, now, |current, rules| {
        rules.review(current).as_ref() == Ok(&drawn)
    });
    let issued = s.data.approvals.clock_of(&id).their_time(now);
    let (true, Ok(prepared)) = (same, drawn.prepare(issued)) else {
        alfonso_core::log_line!("settings approval: the card changed before the press");
        return;
    };
    if !authorize(s, which, &option_key(index), &prepared.operation(), press) {
        return;
    }
    if s.sample() {
        return super::send::leave_sample(s, which, &id);
    }
    let Some(signer) = s
        .data
        .approval_keys
        .settings_signer(&title, computer.as_deref())
    else {
        return;
    };
    let at = crate::gate::now(s);
    let gate = &mut s.windows.get_mut(which).gate;
    let started = s.data.settings_step(&id, true, now, |current, rules| {
        rules.start(current, prepared, gate, at)
    });
    match started {
        Ok(job) => {
            let Some(opened) = waiting(s, which) else {
                return;
            };
            opened.exchange.failure = None;
            let opening = opened.serial();
            s.data
                .approval_keys
                .sign_settings(job, signer, id, which, opening);
        }
        Err(refusal) => {
            alfonso_core::log_line!("settings approval: the press came to nothing: {refusal:?}");
        }
    }
}

/// Takes what came back since the last poll. Whether anything did.
pub(super) fn poll(s: &mut App) -> bool {
    let returned = s.data.approval_keys.settings_returned();
    let any = !returned.is_empty();
    for step in returned {
        match step {
            Returned::Signed {
                result,
                card,
                window,
                opening,
            } => {
                // The signature counts only for the opening that asked for
                // it: a dialog closed meanwhile ends the approval.
                let held = s.windows.has(window)
                    && matches!(&*s.windows.get(window).dialog, Some(Dialog::Ask(opened))
                        if opened.id == card && opened.serial() == opening);
                let now = s.app_clock_ms();
                let paired = result.paired().cloned();
                let signed = s.data.settings_step(&card, held, now, |current, rules| {
                    rules.signed(current, *result)
                });
                match signed {
                    Ok(request) => send(s, window, Arc::new(request), paired.as_ref()),
                    Err(refusal) if held => refused(s, window, &card, refusal, now),
                    Err(refusal) => {
                        alfonso_core::log_line!("settings approval: not sent: {refusal:?}");
                    }
                }
            }
            Returned::NeverLeft(request) => never_left(s, &request),
        }
    }
    any
}

/// Hands over the one answer, showing the card as sending it.
fn send(s: &mut App, which: WindowId, request: Arc<AnswerRequest>, paired: Option<&Paired>) {
    let pending = Pending::for_answer(s, &request);
    if let Some(opened) = waiting(s, which) {
        opened.approval_sending = opened
            .taken
            .options
            .iter()
            .position(|option| option.id.as_deref() == Some(APPROVE))
            .map(|index| (index, request.round()));
        opened.answer_starts();
        opened.settings_sent = pending;
    }
    super::send::follow_answer(s, which);
    let left = super::send::test_wire(s, &request).unwrap_or_else(|| {
        s.live.as_ref().is_some_and(|live| match paired {
            Some(there) => live.send_paired_settings(&mut s.data, request.clone(), there),
            None => live.send_settings_approval(&s.data, request.clone()),
        })
    });
    if !left {
        never_left(s, &request);
    }
}

/// Nothing left this computer: the round is free for another press.
fn never_left(s: &mut App, request: &Arc<AnswerRequest>) {
    let now = s.app_clock_ms();
    s.data.settings_step(request.id(), true, now, |_, rules| {
        rules.never_left(request);
    });
    crate::source::screen_reader::feedback::finish_answer(s, request.id(), request.round(), |_| {
        words::UNSENT.into()
    });
    let window = s.window_with_dialog(
        |dialog| matches!(dialog, Dialog::Ask(opened) if opened.id == request.id()),
    );
    if let Some(which) = window
        && accepts_reply(s, which, request)
        && let Some(opened) = waiting(s, which)
    {
        opened.approval_sending = None;
        opened.exchange.sending = false;
        opened.settings_sent = None;
        opened.change.answer = Default::default();
        opened.exchange.failure = Some(words::UNSENT.into());
    }
}

/// An answer went and something, or nothing, came back for it.
pub(super) fn answered(s: &mut App, request: &AnswerRequest, taken: bool) {
    if !request.is_signed_settings() {
        return;
    }
    let now = s.app_clock_ms();
    s.data.settings_answered(request, now, taken);
}

/// Says why nothing was sent. A card that left the list says so itself.
fn refused(s: &mut App, which: WindowId, id: &str, refusal: Refusal, now: i64) {
    alfonso_core::log_line!("settings approval: not sent: {refusal:?}");
    let Some(card) = s.data.approvals.cards.get(id) else {
        return;
    };
    let expired = card.expires_at.is_some_and(|end| now >= end);
    let first = s.data.approval_keys.first_allow_answering(which, id);
    let line = match refusal {
        Refusal::Unsigned(SignError::Cancelled) if first => words::first_allow::NOT_CONFIRMED,
        Refusal::Unsigned(SignError::Cancelled) => words::DECLINED_APPROVAL,
        Refusal::Unsigned(SignError::Unavailable) => words::CANT_CONFIRM_NOW,
        Refusal::Unsigned(SignError::Failed) | Refusal::SignatureDoesNotVerify => words::UNSENT,
        _ if expired => words::EXPIRED,
        _ if approvable_here(s, Some(which), id) => alfonso_core::wire::vault_answer::STALE,
        _ => words::HERE_CHANGED,
    };
    if let Some(opened) = waiting(s, which) {
        opened.exchange.failure = Some(line.into());
    }
}
