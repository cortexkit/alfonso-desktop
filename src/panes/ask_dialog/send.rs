//! What the ask dialog's controls and keys do: each send speaks for the
//! person, so each goes through the app's input gate (`crate::gate`) with
//! exactly the operation core names for what the person saw, and only then
//! leaves, through the connection ([`crate::source::Live::send_ask`]). What
//! readies, what is sent, what is kept and what a reply does to the dialog
//! are core's (`alfonso_core::panes::ask_dialog::answer`); this file runs
//! them on the app's state.
//!
//! A control takes its press's kind once (`App::press_kind`); an option and
//! Dismiss then ready on a first press that counts, and ask the gate only on
//! the second. Command approvals go straight to the gate because Cingulate
//! asks the computer to confirm an answer that lets the command run. A held
//! key's repeats never count.

use alfonso_core::drafts::{Draft, ask_key};
use alfonso_core::fleet_secret_card::paired::ready;
use alfonso_core::fleet_secret_card::{Refusal, paired};
use alfonso_core::gate::{Operation, Press};
use std::sync::Arc;

use alfonso_core::model::{AskKind, AskOption, QuestionKind, ThreadEntry};
use alfonso_core::panes::ask_dialog::answer::{self, ARMED_FOR, Armed, Drafts, Landed, Listed};
use alfonso_core::panes::ask_dialog::approval;
use alfonso_core::panes::ask_dialog::approval::{grants, sandbox};
use alfonso_core::panes::ask_dialog::photos;
use alfonso_core::panes::ask_dialog::unsent::{self, Unsent};
use alfonso_core::wire::Op;
use alfonso_core::wire::asks::{self, PhotoSend, Refused};
use alfonso_core::wire::card_picks::Selections;
use alfonso_core::wire::consent::{
    AnswerDelivery, AnswerRequest, Card, DeclineOnce, sandbox_escape as escape,
};
use alfonso_core::wire::outbox::Upload;
use alfonso_core::wire::sealed::SecretText;
use alfonso_core::wire::vault_answer::Stopped;
use rune::{LiveRegion, Tx, WakeKey};

use super::{
    ANSWER, ASKED, Dialog, Opened, OwnAnswerFeedback, QUESTION, SURFACE, closed_draft, field_name,
    sender, sight,
};
use crate::shared_clock::{self, Now};
use crate::source::screen_reader::feedback;
use crate::source::{ApprovalRecheck, ApprovalReply, AskReply, AskSend, VaultReply};
use crate::state::{App, Which, WindowId, now_ms};
use crate::ui::action::Waiting;

pub(super) mod after_closing;
pub(super) mod check;
mod fleet;
pub(super) mod fleet_decline;
pub(super) mod fleet_readback;
pub(super) mod vault_status;
pub(super) mod with_notes;

/// The wake that lets a readied option go, one for a window.
const UNREADY: WakeKey = WakeKey::new(0x4153_4b52_4541_4459);
const OWN_ANSWER_WAKE: WakeKey = WakeKey::new(0x4153_4b2d_4f57_4e41);
const APPROVAL_CHOICE_WAKE: WakeKey = WakeKey::new(0x4153_4b2d_4348_4f49);
const VAULT_RETRY_WAKE: WakeKey = WakeKey::new(0x4153_4b2d_5641_554c);

/// How a test sees what would be sent and answers it, in place of the
/// connection: given the send and the request as it would go, it returns
/// Prefrontal's answer, or why none came back; or nothing yet, for a test
/// that lands the answer later in [`crate::source::Data::ask_replies`].
#[cfg(test)]
pub(crate) type Wire =
    Box<dyn FnMut(&AskSend, &mut PhotoSend) -> Option<Result<Option<Vec<ThreadEntry>>, Refused>>>;

/// The approval wire for a test: an immediate result, or none to leave it
/// on its way until the test lands a reply.
#[cfg(test)]
pub(crate) type ApprovalWire = Box<
    dyn FnMut(&Arc<AnswerRequest>) -> Option<Result<alfonso_core::wire::consent::Answered, String>>,
>;

#[cfg(test)]
pub(super) type ApprovalRead = Box<dyn FnMut(&str, u64)>;

pub(super) struct Recheck {
    serial: u64,
    round: u64,
    observed: Option<u64>,
    /// The vault found the card's requests changed during the computer's
    /// check and approved nothing. The card is read again so the next
    /// press approves what it says now, and nothing can be approved until
    /// that read is back.
    pub(super) stale: bool,
}

/// Replaces the connection in tests, receiving the exact request bytes for
/// the vault and Cingulate. Each reply can remain pending independently.
#[cfg(test)]
pub(super) type VaultWire = std::rc::Rc<
    dyn Fn(
        Op,
        Vec<u8>,
    ) -> tokio::sync::oneshot::Receiver<Result<Vec<u8>, subc_client_rs::CallError>>,
>;

#[cfg(test)]
pub(super) type VaultCall = std::pin::Pin<Box<dyn std::future::Future<Output = VaultReply>>>;

/// The controls a send's press is recorded under, by the gate and by the
/// run of clicks that tells a double click.
pub(super) const DISMISS: &str = "dismiss";
pub(super) const SEND_ANSWERS: &str = "send-answers";

/// The key of option `index`'s card, which its press is recorded under.
pub(super) fn option_key(index: usize) -> String {
    format!("option-{}", index + 1)
}

/// What a press that is a key is: none at all for a held key's repeat, else
/// the kind `App::press_kind` gives it on `control`.
pub(super) fn key_press(s: &mut App, control: &str, tx: &mut Tx) -> Press {
    match Press::of_key(tx.key_repeat()) {
        Press::Refused => Press::Refused,
        _ => s.press_kind(control, tx),
    }
}

/// The ask open in the dialog, waiting on the person.
pub(super) fn waiting(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match &mut *s.windows.get_mut(which).dialog {
        Some(Dialog::Ask(opened)) if opened.closed.is_none() => Some(opened),
        _ => None,
    }
}

/// The ask `id` in the window `which`, still waiting on the person, for a
/// reply about it: in front there, or under another dialog.
fn sending<'a>(s: &'a mut App, which: impl Which, id: &str) -> Option<&'a mut Opened> {
    sender::in_window_mut(&mut s.windows, which, id).filter(|opened| opened.closed.is_none())
}

// Whether the card open in `opened` is answered by its own review alone. A
// press may still come from an older drawing, while the list already holds
// such a card, or after it has left the list.
pub(super) fn grant_held(s: &App, opened: &Opened) -> bool {
    s.data
        .approvals
        .cards
        .get(&opened.id)
        .is_some_and(Card::answers_by_review)
        || opened
            .approval_card
            .borrow()
            .as_ref()
            .is_some_and(Card::answers_by_review)
}

fn grant_card(s: &App, which: impl Which, id: &str) -> bool {
    match sender::in_window(&s.windows, which, id) {
        Some(opened) => grant_held(s, opened),
        None => s
            .data
            .approvals
            .cards
            .get(id)
            .is_some_and(Card::answers_by_review),
    }
}

fn grant_open(s: &App, which: impl Which) -> bool {
    matches!(&*s.windows.get(which).dialog, Some(Dialog::Ask(opened)) if grant_held(s, opened))
}

/// Whether the card open in `opened` is a fleet secret-use card, as the list
/// holds it now or as it was drawn. Such a card answers only as its foot
/// draws it, and by this path only with its one Decline.
fn fleet_held(s: &App, opened: &Opened) -> bool {
    s.data
        .approvals
        .cards
        .get(&opened.id)
        .is_some_and(|card| card.fleet.is_some())
        || opened
            .approval_card
            .borrow()
            .as_ref()
            .is_some_and(|card| card.fleet.is_some())
}

/// Whether one of the signed records of `card` is answering it, in any window,
/// or has: then none of its short durations may, nor its Decline. Only a card
/// that offers a choice of records has the two ways.
pub(super) fn answered_by_record(s: &App, card: &Card) -> bool {
    let computer = match s.data.approvals.computer_of(&card.id) {
        Some(computer) => Some(computer),
        None => crate::source::approval_key::card_demand::local_computer(&s.data),
    };
    card.offers_records()
        && computer.is_some_and(|computer| s.data.approval_keys.grant_answers(computer, &card.id))
}

/// The other way round: whether a short duration of `card`, or its Decline, is
/// answering it or has, in any window. A check the person turned down leaves
/// the card free, also while another one has to wait.
pub(crate) fn answers_otherwise(s: &App, card: &Card) -> bool {
    let attempts = &s.panes.ask_dialog;
    match s.data.approvals.computer_of(&card.id) {
        None => {
            let machine = super::vault_home::trusted_machine(s);
            alfonso_core::fleet_secret_card::local::AttemptKey::decline(card, machine)
                .is_none_or(|key| !attempts.fleet_attempts.shows_allow(&key))
        }
        Some(computer) => {
            let pairing = s.data.approval_keys.registration.pairing_identity(computer);
            let round = card.fleet.as_ref().and_then(|filing| filing.round());
            let key = paired::AttemptKey::new(
                computer,
                pairing.as_ref().map(|pairing| pairing.pairing_id()),
                &card.id,
                round.and_then(|round| round.as_u64()),
            );
            !attempts.fleet_paired.allows(&key)
        }
    }
}

/// Whether the picks of the card open in `which` stay as they are because an
/// answer made from them is on its way. Picking another record would change
/// the answer; retrying a vault grant keeps the earlier selection in view.
pub(super) fn picks_locked(s: &App, which: impl Which) -> bool {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return true;
    };
    opened.vault_retry_wait.busy()
        || s.data.approvals.cards.get(&opened.id).is_some_and(|card| {
            card.offers_records() && (opened.exchange.sending || answered_by_record(s, card))
        })
}

/// A press on a duration, or its key without one, for the next wider.
pub(super) fn pick_duration(
    s: &mut App,
    which: impl Which,
    duration: Option<alfonso_core::wire::vault_approval::Duration>,
) {
    if picks_locked(s, which) {
        return;
    }
    super::replaced::pressed(s, which);
    let now = card_now(s, which);
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog {
        match duration {
            Some(duration) => opened.vault.choose_duration(duration),
            None => opened.vault.cycle_at(opened.taken.vault.as_ref(), now),
        }
    }
    s.wake_for_poll();
}

/// The box that has lasting access cover the Fonso's workers, pressed or Space
/// while it holds the keyboard. Nothing is sent.
pub(super) fn workers_toggled(s: &mut App, which: impl Which) {
    if picks_locked(s, which) {
        return;
    }
    super::replaced::pressed(s, which);
    let now = card_now(s, which);
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog {
        opened
            .vault
            .toggle_workers(opened.taken.vault.as_ref(), now);
    }
    s.wake_for_poll();
}

/// Whether option `index` of the card open in `which` is an Allow that one of
/// the card's signed records answers now.
fn picks_record(s: &App, which: impl Which, index: usize) -> bool {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return false;
    };
    let card = s.data.approvals.cards.get(&opened.id);
    let allows = opened.taken.options.get(index).is_some_and(|one| one.grant);
    allows && card.is_some_and(Card::offers_records) && opened.picked_record(s).is_some()
}

/// Whether a press on a send that carries field `field`'s photos may go on
/// to the gate: not while one of them is still being prepared. Such a press
/// sends nothing and spends nothing at the gate. The dialog says why it
/// waits until the photos are ready, and a screen reader hears it at once.
fn photos_ready(s: &mut App, id: &str, field: &'static str, tx: &mut Tx) -> bool {
    if super::photos::missing(s, id, field, tx) {
        return false;
    }
    let preparing = super::photos::preparing(s, id, field);
    let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return false;
    };
    let held = opened.photo_wait(field);
    let mut wait = held;
    if wait.press(preparing) {
        return true;
    }
    // Changed only when it differs: a write builds the dialog again.
    if wait != held
        && let Some(opened) = waiting(s, tx.window_key())
        && let Some(held) = opened.photo_wait_mut(field)
    {
        *held = wait;
    }
    tx.announce(photos::WAIT_FOR_PHOTOS, LiveRegion::Polite);
    false
}

/// Whether the dialog can act: its ask still waits, and nothing is on its
/// way.
pub(super) fn can_act(s: &App, which: impl Which) -> bool {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return false;
    };
    current_features(s, opened)
        && !super::passed_on::settling(s, which)
        && !grant_held(s, opened)
        && !super::settings_card::busy(s, &opened.id)
        && !super::lasting::busy(s, &opened.id)
        && !with_notes::running(s, &opened.id)
        && opened.exchange.can_act(opened.closed.is_some())
        && opened.write_at.as_ref().is_none_or(|shown| {
            s.data.ask_ready(&opened.id, shown)
                && s.panes
                    .ask_dialog
                    .kept_send(&opened.id, ANSWER)
                    .is_none_or(|kept| kept.computer.as_deref() == shown.place.fingerprint())
        })
        && s.model
            .asks
            .iter()
            .any(|ask| ask.id == opened.id && ask.agent == opened.taken.agent)
        && !s.panes.ask_dialog.command_checks.contains_key(&opened.id)
        // A legacy vault grant still on its way under this id and round
        // holds back only its own card, never a fleet card listed there now.
        && !(opened
            .approval_round
            .is_some_and(|round| s.panes.ask_dialog.vault_answers.sending(&opened.id, round))
            && !fleet_held(s, opened))
        && !opened
            .approval_recheck
            .as_ref()
            .is_some_and(|check| check.stale)
}

/// A pending local card still on screen after a change of declaration takes
/// no press until the new full list supplies it and the window redraws it.
fn current_features(s: &App, opened: &Opened) -> bool {
    if s.data.approvals.computer_of(&opened.id).is_some()
        || !s.data.approvals.cards.contains_key(&opened.id)
    {
        return true;
    }
    let settings = &s.data.approval_keys.settings;
    settings.current_list() && settings.features().revision == opened.approval_features_drawn.get()
}

fn at(s: &App, which: impl Which) -> Option<&crate::source::reach::ChatAt> {
    match s.windows.get(which).dialog.as_ref()? {
        Dialog::Ask(opened) => opened.write_at.as_ref(),
        _ => None,
    }
}

/// The gate operation for `operation` on the ask open in the window, naming
/// the computer its answer goes to when that is a paired one.
pub(super) fn bound(s: &App, which: impl Which, operation: Operation) -> Operation {
    if let Some(at) = at(s, which) {
        at.operation(operation)
    } else {
        operation
    }
}

/// Bind to the opening that supplied the request, not to a later dialog in
/// the same window. Ordinary ask sends still use [`bound`].
pub(super) fn bound_at(opened: &Opened, operation: Operation) -> Operation {
    match &opened.write_at {
        Some(at) => at.operation(operation),
        None => operation,
    }
}

/// A press on option `index` or its number key. The kind of card determines
/// whether the option answers immediately or needs a second press.
pub(super) fn option_pressed(s: &mut App, index: usize, press: Press, tx: &mut Tx) {
    option_pressed_as_drawn(s, index, press, None, tx);
}

fn option_pressed_as_drawn(
    s: &mut App,
    index: usize,
    press: Press,
    decline: Option<&DeclineOnce>,
    tx: &mut Tx,
) {
    if matches!(&*s.windows.get(tx.window_key()).dialog, Some(Dialog::Ask(opened)) if !current_features(s, opened))
    {
        return;
    }
    // The buttons of a card that has just taken another one's place are new:
    // a press this soon was meant for the old ones.
    if super::replaced::settling(s, tx.window_key()) {
        return;
    }
    if press != Press::Refused {
        super::replaced::pressed(s, tx.window_key());
    }
    if grant_open(s, tx.window_key()) {
        // A permission review answers only with the rows the grant driver
        // drew for it, never as an ordinary approval.
        super::approval_view::permission::key(s, index, press, tx);
        return;
    }
    if picks_record(s, tx.window_key(), index) {
        // The record is signed and answered as any permission is, from the
        // row the grant driver drew for it.
        super::approval_view::permission::key(s, 0, press, tx);
        return;
    }
    // A reply can land between drawing the option and releasing the button,
    // before the next poll has had a chance to clear a readied choice.
    if matches!(&*s.windows.get(tx.window_key()).dialog, Some(Dialog::Ask(opened))
        if spending_changed(s, opened))
    {
        if let Some(opened) = waiting(s, tx.window_key()) {
            opened.armed = None;
        }
        return;
    }
    if matches!(&*s.windows.get(tx.window_key()).dialog, Some(Dialog::Ask(opened))
        if opened.approval_card.borrow().as_ref().is_some_and(|card| card.kind == alfonso_core::recovery_transfer_card::KIND))
    {
        return super::approval_view::recovery_transfer::pressed(s, index, press, tx);
    }
    if matches!(&*s.windows.get(tx.window_key()).dialog, Some(Dialog::Ask(opened))
        if opened.approval_card.borrow().as_ref().is_some_and(|card| card.kind == alfonso_core::vault_access_view::KIND))
    {
        return super::approval_view::access::pressed(s, index, press, decline, tx);
    }
    if matches!(&*s.windows.get(tx.window_key()).dialog, Some(Dialog::Ask(opened))
        if opened.approval_card.borrow().as_ref().is_some_and(|card| card.sandbox_escape.is_some()))
    {
        // The answers stand in the order the card draws and numbers them.
        let choice = match &*s.windows.get(tx.window_key()).dialog {
            Some(Dialog::Ask(opened)) => opened
                .approval_card
                .borrow()
                .as_ref()
                .and_then(|card| card.sandbox_escape.as_ref())
                .and_then(|details| details.choices().get(index).copied()),
            _ => None,
        };
        if let Some(choice) = choice {
            command_pressed(s, choice, press, decline, tx);
        }
        return;
    }
    // A settings card's Approve acts only on the card its foot drew it from.
    let drawn_settings = match &*s.windows.get(tx.window_key()).dialog {
        Some(Dialog::Ask(opened)) => opened
            .settings_drawn
            .borrow()
            .clone()
            .filter(|(at, _)| *at == index),
        _ => None,
    };
    if let Some((_, drawn)) = drawn_settings {
        return super::settings_card::pressed(s, index, drawn, press, tx);
    }
    let first_settings = match &*s.windows.get(tx.window_key()).dialog {
        Some(Dialog::Ask(opened)) => opened
            .settings_first
            .borrow()
            .clone()
            .filter(|(at, _)| *at == index),
        _ => None,
    };
    if let Some((_, drawn)) = first_settings {
        return super::settings_card::pressed_first(s, index, drawn, press, tx);
    }
    // An answer that gives lasting permissions signs only what stood on the
    // card when it was drawn.
    let which = s.windows.id_of(tx.window_key());
    if let Some(drawn) = super::lasting::drawn(s, which, index) {
        return super::lasting::pressed(s, index, drawn, &option_key(index), press, tx);
    }
    // A fleet card's Allow on this computer's list acts only on the review
    // its foot drew it from, never on whatever stands at that place now;
    // so does one on a paired computer's list.
    let drawn_paired = match &*s.windows.get(tx.window_key()).dialog {
        Some(Dialog::Ask(opened)) => opened
            .fleet_paired_drawn
            .borrow()
            .clone()
            .filter(|(at, _)| *at == index),
        _ => None,
    };
    if let Some((_, drawn)) = drawn_paired {
        return paired_fleet_allow_pressed(s, index, drawn, press, tx);
    }
    let drawn_allow = match &*s.windows.get(tx.window_key()).dialog {
        Some(Dialog::Ask(opened)) => opened
            .fleet_drawn
            .borrow()
            .clone()
            .filter(|(at, _)| *at == index),
        _ => None,
    };
    if let Some((_, drawn)) = drawn_allow {
        return fleet_allow_pressed(s, index, drawn, press, tx);
    }
    // So does its Decline, on either route.
    let drawn_decline = match &*s.windows.get(tx.window_key()).dialog {
        Some(Dialog::Ask(opened)) => opened
            .fleet_decline_drawn
            .borrow()
            .clone()
            .filter(|(at, _)| *at == index),
        _ => None,
    };
    if let Some((_, drawn)) = drawn_decline {
        return fleet_decline::pressed(s, index, drawn, press, decline, tx);
    }
    let can = can_act(s, tx.window_key());
    let clock = shared_clock::now(s, tx);
    let now = card_now(s, tx.window_key());
    let picks_wait = match &*s.windows.get(tx.window_key()).dialog {
        Some(Dialog::Ask(opened)) => picks_wait(s, opened).is_some(),
        _ => false,
    };
    // Allow of a card with a temporary preview stays off, by any means,
    // until its text is shown whole here.
    let (preview_wait, preview_once) = if let Some(Dialog::Ask(opened)) =
        &*s.windows.get(tx.window_key()).dialog
        && let Some(card) = s.data.approvals.cards.get(&opened.id)
        && card.transient_preview.is_some()
    {
        let text = super::preview::allows(s, tx.window_key(), opened, card);
        let choice = opened
            .taken
            .options
            .get(index)
            .and_then(|o| o.id.as_deref());
        let once = text
            .zip(choice)
            .is_some_and(|(text, id)| text.one_activation(card, id));
        (text.is_none(), once)
    } else {
        (false, false)
    };
    let (hide_decline, kept_vault, confirms, allows_vault, must_retry, withheld) =
        match &*s.windows.get(tx.window_key()).dialog {
            Some(Dialog::Ask(opened)) => (
                opened.hides_decline(&s.panes.ask_dialog),
                opened.approval_round.is_some_and(|round| {
                    s.panes
                        .ask_dialog
                        .vault_answers
                        .step(&opened.id, round)
                        .is_some()
                }),
                opened.vault_home.authority().confirms(),
                super::approval_view::allows_vault(s, opened),
                super::approval_view::must_retry(s, opened),
                super::approval_view::allow_withheld(s, &opened.id),
            ),
            _ => (false, false, false, false, false, false),
        };
    let paired = match &*s.windows.get(tx.window_key()).dialog {
        Some(Dialog::Ask(opened)) if opened.is_approval() => {
            let which = s.windows.id_of(tx.window_key());
            let target = super::approval_view::Target::current(s, which, opened);
            if !super::approval_view::same_step(
                opened.paired_target.borrow().as_ref(),
                target.as_ref(),
            ) || opened.approval_card.borrow().as_ref() != s.data.approvals.cards.get(&opened.id)
            {
                return;
            }
            target
        }
        _ => None,
    };
    // A paired card's choices answer only as its foot draws them, so a
    // hidden, disabled or out-of-date choice does nothing by any means. So
    // do a fleet card's, wherever it is listed.
    let fleet = matches!(&*s.windows.get(tx.window_key()).dialog,
        Some(Dialog::Ask(opened)) if fleet_held(s, opened));
    // So does an answer whose permission can't be signed now, and one that
    // waits for what the ticks sign.
    let lasting = matches!(&*s.windows.get(tx.window_key()).dialog,
        Some(Dialog::Ask(opened)) if opened.lasting.get().is_some());
    if (paired.is_some() || fleet || lasting)
        && !super::approval_view::rows::answerable(s, s.windows.id_of(tx.window_key()), index)
    {
        return;
    }
    // Whatever allows something waits until the end of the card was in sight
    // here. The window's gate holds every way to answer to that as well.
    let unread = sight::unread(s, which);
    let settings = matches!(&*s.windows.get(tx.window_key()).dialog,
        Some(Dialog::Ask(opened)) if super::settings_card::asks_for_settings(s, &opened.id));
    let Some(opened) = waiting(s, tx.window_key()) else {
        return;
    };
    let Some(option) = opened.taken.options.get(index).cloned() else {
        return;
    };
    if let Some(id) = option.id.as_deref()
        && opened.approval_card.borrow().as_ref().is_some_and(|card| {
            card.ambiguous_folder_option(id) || card.folder_option(id).is_some()
        })
    {
        return;
    }
    use alfonso_core::panes::approval_key::CardStage;
    // Before this computer is set up for the card's computer, the card's
    // one set-up row stands in its first ordinary grant's place. It answers
    // nothing, so it waits for no pick, but it is readied and pressed as
    // that grant would be.
    if opened.taken.kind == AskKind::Approval
        && option.grant
        && let Some(drawn) = paired
            .as_ref()
            .filter(|there| matches!(there.stage, CardStage::NotSetUp | CardStage::Typed))
    {
        let shown = approval::Choices {
            can_act: can,
            danger_open: opened.danger_open,
            hide_decline,
            armed: opened.readied(clock),
            grants: approval::Grants::All,
        };
        match approval::pick(&opened.taken, index, press, shown) {
            approval::Pick::Nothing => {}
            approval::Pick::Unsupported => {
                opened.exchange.failure = Some(approval::UNSUPPORTED.into())
            }
            approval::Pick::Ready => arm(opened, Armed::Option(index), clock, tx),
            approval::Pick::Answer => {
                opened.armed = None;
                activate_set_up(s, tx.window_key(), index, drawn, press);
            }
        }
        return;
    }
    // A settings card is approved only from what its foot drew, above.
    if option.grant && settings {
        return;
    }
    // Set up there, a paired card's grants answer as any card's do.
    let withheld = withheld && !paired.is_some_and(|there| matches!(there.stage, CardStage::Ready));
    if opened.taken.kind == AskKind::Approval {
        // Allow waits while a list needs a pick; its row says which.
        if option.grant && (picks_wait || preview_wait || unread) {
            return;
        }
        if option.grant
            && let Some(vault) = &opened.taken.vault
            && grants::VaultChoices::all_expired(vault, now)
            && !kept_vault
        {
            return;
        }
        let shown = approval::Choices {
            can_act: can,
            danger_open: opened.danger_open,
            hide_decline,
            armed: opened.readied(clock),
            grants: if withheld {
                approval::Grants::Withheld
            } else if (allows_vault || kept_vault) && !must_retry {
                approval::Grants::All
            } else {
                approval::Grants::OrdinaryOnly
            },
        };
        let decline = decline
            .filter(|decline| !option.grant && option.id.as_deref() == Some(decline.choice()));
        match approval::pick_confirmed(&opened.taken, index, press, shown, confirms, preview_once) {
            approval::Pick::Nothing => {}
            approval::Pick::Unsupported => {
                opened.exchange.failure = Some(approval::UNSUPPORTED.into())
            }
            approval::Pick::Ready if decline.is_none() => {
                arm(opened, Armed::Option(index), clock, tx);
                if press == Press::Assistive && !option.grant {
                    crate::source::screen_reader::announce(s, tx, "Press again to answer");
                }
            }
            approval::Pick::Ready | approval::Pick::Answer => {
                let keep_face = opened.taken.vault.is_none() && opened.taken.secret.is_none();
                let readied = shown.armed == Some(Armed::Option(index));
                opened.armed = None;
                give_approval_as_drawn(s, option, &option_key(index), press, decline, tx);
                let now = crate::gate::now(s);
                if keep_face
                    && let Some(opened) = waiting(s, tx.window_key())
                    && opened.exchange.sending
                    && opened
                        .approval_sending
                        .is_some_and(|(sent, _)| sent == index)
                {
                    let wait = Waiting::start(now);
                    wait.wake(now, APPROVAL_CHOICE_WAKE, tx);
                    opened.approval_choice_feedback = Some((wait, readied));
                }
            }
        }
        return;
    }
    if !answer::counts(press, can) {
        return;
    }
    let what = Armed::Option(index);
    if answer::readies(opened.readied(clock), what) {
        arm(opened, what, clock, tx);
        return;
    }
    opened.armed = None;
    give(s, option.label, Some(index), false, press, tx);
}

/// Keeps the decision, not a row number to interpret again after the check.
pub(super) fn checked_approval(
    s: &mut App,
    tx: &mut Tx,
    card: Card,
    operation: Operation,
    still_offered: impl Fn(&App, WindowId) -> bool + 'static,
    send: impl FnOnce(&mut App, &mut Tx) + 'static,
) {
    use crate::source::screen_reader::{self, Target};
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = waiting(s, window) else {
        return;
    };
    let opening = opened.serial;
    let revision = opened.approval_revision.get();
    let has_preview = card.transient_preview.is_some();
    let picks = opened.card_picks.picked().clone();
    let worktrees = opened.sandbox_worktrees;
    let secret_revision = opened.secret_revision;
    let computer = s.data.approvals.computer_of(&card.id).map(str::to_owned);
    let binding = computer.as_ref().and_then(|computer| {
        s.data
            .computer_bindings
            .get(computer)
            .map(|bound| bound.number)
    });
    let current = card.clone();
    screen_reader::card_answer(
        s,
        tx,
        opening,
        Target::new(
            move |s, owner| {
                let Some(Dialog::Ask(opened)) = &*s.windows.get(owner).dialog else {
                    return None;
                };
                (owner == window
                    && opened.serial == opening
                    && (has_preview || opened.approval_revision.get() == revision)
                    && opened.card_picks.picked() == &picks
                    && opened.sandbox_worktrees == worktrees
                    && opened.secret_revision == secret_revision
                    && opened.id == current.id
                    && opened.approval_round == Some(current.round)
                    && s.data.approvals.cards.get(&current.id) == Some(&current)
                    && current.expires_at.is_none_or(|ends| {
                        opened.card_clock(s).their_time(s.app_clock_ms()) < ends
                    })
                    && can_act(s, owner)
                    && still_offered(s, owner))
                .then(|| operation.clone())
            },
            move |data, _| {
                data.approvals.cards.get(&card.id) == Some(&card)
                    && data.approvals.computer_of(&card.id) == computer.as_deref()
                    && computer.as_ref().and_then(|computer| {
                        data.computer_bindings
                            .get(computer)
                            .map(|bound| bound.number)
                    }) == binding
            },
        ),
        send,
    );
}

pub(super) fn needs_assistive_check(s: &App, operation: &Operation, press: Press) -> bool {
    press == Press::Assistive
        && !s.sample()
        && alfonso_core::gate::unasked::why(operation, s.data.link.is_connected()).is_none()
}

fn command_pressed(
    s: &mut App,
    choice: escape::Choice,
    press: Press,
    decline: Option<&DeclineOnce>,
    tx: &mut Tx,
) {
    let which = s.windows.id_of(tx.window_key());
    if !answer::counts(press, can_act(s, which)) {
        return;
    }
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return;
    };
    let Some(card) = s.data.approvals.cards.get(&opened.id).cloned() else {
        return;
    };
    let may_allow = opened.sandbox_may_allow;
    // The box under the third answer goes with that answer only.
    let worktrees = opened.sandbox_worktrees;
    let now = now_ms();
    let now = opened.card_clock(s).their_time(now);
    if opened.approval_card.borrow().as_ref() != Some(&card)
        || !escape::offers(&card, choice, may_allow, now)
    {
        return;
    }
    let Some(row) = card
        .sandbox_escape
        .as_ref()
        .and_then(|details| details.position(choice))
    else {
        return;
    };
    let window = s.windows.id_of(which);
    let target = super::approval_view::Target::current(s, window, opened);
    if *opened.paired_target.borrow() != target
        || target.is_some() != s.data.approvals.computer_of(&card.id).is_some()
    {
        return;
    }
    let control = option_key(row);
    let paired_grant = target.as_ref().filter(|_| choice.grants());
    if let Some(there) = paired_grant {
        use alfonso_core::panes::approval_key::CardStage;
        match there.stage {
            CardStage::Ready => {}
            CardStage::NotSetUp | CardStage::Typed if choice == escape::Choice::RunOnce => {
                // This row is Set up approvals, not a command answer. Once
                // registered, only a new press can approve the command.
                use crate::source::approval_key::owner::{Seat, Surface};
                let focus = (tx.focused() == Some(control.as_str())
                    || (press == Press::Direct && !tx.by_keys()))
                .then(|| (row, tx.focused_path().map(str::to_owned)));
                let seat = Seat {
                    window,
                    surface: Surface::Card(card.id.clone()),
                    control,
                };
                crate::source::approval_key::presses::set_up(s, seat, &there.computer, press);
                let focus =
                    focus.filter(|_| s.data.approval_keys.view(&there.computer).busy.is_some());
                if let Some(opened) = waiting(s, window) {
                    opened.command_setup_focus = focus;
                }
                return;
            }
            _ => return,
        }
    }
    if choice.grants() && sight::unread(s, window) {
        return;
    }
    let Ok(request) = AnswerRequest::command(
        &card,
        choice,
        worktrees,
        may_allow,
        now,
        &s.panes.ask_dialog.approval_requests,
    ) else {
        return;
    };
    // The gate's record names the box as the request carries it.
    let operation = bound(
        s,
        which,
        approval::command_operation(&card.id, choice, request.include_worktrees()),
    );
    if let Some(decline) = decline
        && choice == escape::Choice::Decline
        && decline.names(&card, choice.id(), now)
    {
        if s.allows_decline_once(which, &control, decline, press) && !s.sample() {
            send_command(s, which, row, &card, request);
        }
        return;
    }
    let computer = paired_grant.map(|there| there.computer.clone());
    let check =
        needs_assistive_check(s, &operation, press).then(|| (card.clone(), operation.clone()));
    // One press runs the command only where a check of the person follows it.
    // With the check switched off, a stray key would run it, so the answer
    // asks for a second press, as on every other card.
    if choice.grants() {
        let verifies = sandbox::needs_check(
            target.is_some(),
            s.data.module_names.command_card_presence(),
            card.require_presence,
        );
        if !ready_card_answer(s, row, verifies || check.is_some(), press, tx) {
            return;
        }
        if let Some(opened) = waiting(s, which) {
            opened.armed = None;
        }
    }
    let commit = move |s: &mut App, _: &mut Tx| {
        let allowed = match computer {
            Some(computer) => crate::source::approval_key::presence_ui::allows_expecting(
                s, which, &control, &operation, press, &computer, &card.id,
            )
            .unwrap_or(false),
            None => s.allows_press(which, &control, &operation, press),
        };
        if allowed && !s.sample() {
            send_command(s, which, row, &card, request);
        }
    };
    if let Some((card, operation)) = check {
        checked_approval(s, tx, card, operation, |_, _| true, commit);
        return;
    }
    commit(s, tx);
}

fn send_command(
    s: &mut App,
    which: WindowId,
    row: usize,
    card: &Card,
    request: Arc<AnswerRequest>,
) {
    if let Some(opened) = waiting(s, which) {
        opened.approval_sending = Some((row, card.round));
        opened.answer_starts();
    }
    follow_answer(s, which);
    if request.checks_command() {
        s.panes.ask_dialog.command_checks.insert(
            card.id.clone(),
            super::CommandCheck {
                round: card.round,
                row,
                worktrees: request.include_worktrees() == Some(true),
            },
        );
    }
    if send_approval(s, &request) {
        let _ = s.panes.ask_dialog.approval_requests.keep(card, request);
    } else {
        land_approval(
            s,
            which,
            ApprovalReply {
                request,
                result: AnswerDelivery::NotTaken(crate::source::no_notice_link()),
            },
        );
    }
}

/// The box under the third answer of a command card, pressed or Space while
/// it holds the keyboard: ticks or unticks it. Nothing is sent; the box
/// goes with that answer when the answer is pressed, and stays as it is
/// while an answer is on its way.
pub(super) fn sandbox_worktrees_toggled(s: &mut App, which: impl Which) {
    if !can_act(s, which) {
        return;
    }
    super::replaced::pressed(s, which);
    if let Some(opened) = waiting(s, which) {
        opened.sandbox_worktrees = !opened.sandbox_worktrees;
        // A press readied the answer as the box stood then.
        opened.armed = None;
    }
}

/// The Danger zone row and its key both fold the choices without answering.
pub(super) fn toggle_danger(s: &mut App, tx: &Tx) {
    super::replaced::pressed(s, tx.window_key());
    let clock = shared_clock::now(s, tx);
    if let Some(opened) = waiting(s, tx.window_key()) {
        let (open, armed) =
            approval::toggle_danger(&opened.taken, opened.danger_open, opened.readied(clock));
        opened.danger_open = open;
        if armed.is_none() {
            opened.armed = None;
        }
    }
}

/// A click on option `index`'s card. A permission review never takes it,
/// whatever input made it: an ordinary card's row press that Rune kept from
/// a drawing made before the review took the dialog names only the row's
/// number, and the review answers only through the rows the grant driver
/// drew for it and their number keys.
pub(super) fn option_clicked(s: &mut App, index: usize, tx: &mut Tx) {
    option_clicked_as_drawn(s, index, None, tx);
}

/// A shortcut key still follows the ordinary answer path. Only an assistive
/// press on this button may use the refusal proved by the card it drew.
pub(super) fn option_clicked_as_drawn(
    s: &mut App,
    index: usize,
    drawn: Option<&DrawnDecline>,
    tx: &mut Tx,
) {
    if grant_open(s, tx.window_key()) {
        return;
    }
    let press = s.press_kind(&option_key(index), tx);
    let decline =
        if let Some(drawn) = drawn.filter(|_| press == Press::Assistive && tx.assistive_press()) {
            let which = s.windows.id_of(tx.window_key());
            if !drawn.still_shown(s, which) {
                return;
            }
            Some(&drawn.decline)
        } else {
            None
        };
    option_pressed_as_drawn(s, index, press, decline, tx);
}

#[derive(PartialEq, Eq)]
pub(super) struct DrawnDecline {
    opening: u64,
    decline: DeclineOnce,
}

impl DrawnDecline {
    pub(super) fn answer(&self, s: &App, which: WindowId) -> Option<&DeclineOnce> {
        self.still_shown(s, which).then_some(&self.decline)
    }

    fn still_shown(&self, s: &App, which: WindowId) -> bool {
        let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
            return false;
        };
        draw_decline(s, opened, self.decline.choice()).as_ref() == Some(self)
            && s.data.approvals.cards.get(&opened.id).is_some_and(|card| {
                opened.approval_card.borrow().as_ref() == Some(card)
                    && self.decline.names(
                        card,
                        self.decline.choice(),
                        opened.card_clock(s).their_time(s.app_clock_ms()),
                    )
            })
    }
}

pub(super) const DECLINE_CHECK_SPOKEN: &str = "A screen reader press asks you to verify it’s you.";

pub(super) fn draw_decline(s: &App, opened: &Opened, choice: &str) -> Option<DrawnDecline> {
    let card = s.data.approvals.cards.get(&opened.id)?;
    let route = bound_at(opened, approval::operation(&card.id, "")).target;
    Some(DrawnDecline {
        opening: opened.serial,
        decline: card.decline_once(choice, route, opened.approval_revision.get())?,
    })
}

/// Option `index`'s press exactly as an ordinary card's row draws it, for a
/// test to keep and make after a permission review has taken the dialog.
#[cfg(test)]
pub(crate) fn option_as_drawn(index: usize) -> super::approval_view::permission::KeptPress {
    Box::new(move |s: &mut App, tx: &mut Tx| option_clicked(s, index, tx))
}

/// Readies `what` for a second press within [`ARMED_FOR`]. The window wakes
/// once just after that, so its tag goes back; nothing draws meanwhile.
fn arm(opened: &mut Opened, what: Armed, clock: Now, tx: &mut Tx) {
    let until = clock.seconds() + ARMED_FOR.as_secs_f64();
    opened.armed_revision = opened.approval_revision.get();
    opened.armed_epoch = None;
    opened.armed = Some((what, until));
    wake_unready(until, clock, tx);
}

/// A grant with no check uses the ordinary answer's first press and time
/// limit. The caller has already matched the answer to what the row drew.
pub(super) fn ready_card_answer(
    s: &mut App,
    index: usize,
    checks: bool,
    press: Press,
    tx: &mut Tx,
) -> bool {
    if !answer::counts(press, can_act(s, tx.window_key())) {
        return false;
    }
    if checks {
        return true;
    }
    let clock = shared_clock::now(s, tx);
    let epoch = s.data.page_epoch();
    let Some(opened) = waiting(s, tx.window_key()) else {
        return false;
    };
    let what = Armed::Option(index);
    if !answer::readies(opened.readied(clock), what) && opened.armed_epoch == epoch {
        return true;
    }
    arm(opened, what, clock, tx);
    opened.armed_epoch = epoch;
    if press == Press::Assistive {
        crate::source::screen_reader::announce(s, tx, "Press again to answer");
    }
    false
}

/// Wakes the window just after `until`, when what was readied is let go.
fn wake_unready(until: f64, clock: Now, tx: &mut Tx) {
    tx.wake_at_key(UNREADY, clock.wake(until) + 0.05);
}

/// Answers with `text`, option `option`'s label or the person's own words
/// (`from_field`), on `press` ([`check::perform`]). A send kept from before
/// goes in its place, unchanged, unless an option that says something else was
/// pressed: that one goes, and lets go of the kept send as it does.
fn give(
    s: &mut App,
    text: String,
    option: Option<usize>,
    from_field: bool,
    press: Press,
    tx: &mut Tx,
) {
    let Some(id) = waiting(s, tx.window_key()).map(|opened| opened.id.clone()) else {
        return;
    };
    let kept = s.panes.ask_dialog.kept_send(&id, ANSWER);
    let replaces = option.is_some() && answer::replaces_kept(kept, &text);
    let again = answer::kept_answer(kept).filter(|_| !replaces);
    let text = again.unwrap_or(&text).to_string();
    let notes = with_notes::Plan::of(s, tx.window_key());
    let operation = notes.operation(answer::answering(&id, &text));
    let operation = bound(s, tx.window_key(), operation);
    if !photos_ready(s, &id, ANSWER, tx) {
        return;
    }
    let fields = if from_field {
        vec![ANSWER.to_owned()]
    } else {
        Vec::new()
    };
    let Some(pressed) =
        check::Pressed::of(s, tx.window_key(), check::Kind::Answer, &fields, option)
    else {
        return;
    };
    let revision = pressed.revision();
    #[cfg(test)]
    let recorded = operation.clone();
    check::perform(s, tx, pressed, press, operation, move |s, tx| {
        #[cfg(test)]
        {
            s.panes.ask_dialog.last_answer_operation = Some(recorded);
        }
        if s.sample() {
            let left = s.panes.ask_dialog.left_by(&id, &text);
            leave_sample(s, tx.window_key(), &id);
            if let Some(words) = left {
                let state = &mut s.panes.ask_dialog;
                state.leave_behind(&mut s.drafts, &id, words);
            }
            return;
        }
        let Some(revision) = revision else { return };
        if replaces {
            let kept = release_kept(s, &id, ANSWER);
            // The person's own words go back into their field. An option's
            // label is none of them.
            let words = answer::kept_answer(kept.as_ref());
            let is_label = |words: &str| {
                let ask = s.model.asks.iter().find(|ask| ask.id == id);
                ask.is_some_and(|ask| ask.options.iter().any(|option| option.label == words))
            };
            if let Some(words) = words.filter(|words| !is_label(words)) {
                super::replace_field(s, &id, ANSWER, words);
            }
        }
        let params = asks::checked_answer_params(&id, text.trim(), revision, now_ms());
        let window = s.windows.id_of(tx.window_key());
        let now = crate::gate::now(s);
        let feedback = if option.is_none() && !notes.goes() {
            waiting(s, window).map(|opened| OwnAnswerFeedback {
                wait: Waiting::start(now),
                kept: !from_field,
                failure: opened.exchange.failure.clone(),
                changed: opened.changed.get_mut().clone(),
            })
        } else {
            None
        };
        if notes.goes() {
            with_notes::start(s, tx, &id, notes, params);
        } else {
            deliver(s, window, &id, Some(ANSWER), Op::CoreAskAnswer, params);
        }
        if let Some(feedback) = feedback
            && let Some(opened) = waiting(s, window)
            && opened.exchange.sending
        {
            feedback.wait.wake(now, OWN_ANSWER_WAKE, tx);
            opened.own_answer_feedback = Some(feedback);
        }
    });
}

/// The readied decision goes through the same input gate as an ask's
/// option. A live answer goes to Cingulate by the shown choice's id.
pub(super) fn give_approval(
    s: &mut App,
    option: AskOption,
    control: &str,
    press: Press,
    tx: &mut Tx,
) {
    give_approval_as_drawn(s, option, control, press, None, tx);
}

pub(super) fn give_approval_as_drawn(
    s: &mut App,
    option: AskOption,
    control: &str,
    press: Press,
    decline: Option<&DeclineOnce>,
    tx: &mut Tx,
) {
    give_approval_with(s, option, control, press, None, decline, tx);
}

/// A folder chooser has one row but sends the id that stood on it at the press.
pub(super) fn give_folder_approval(
    s: &mut App,
    option: AskOption,
    control: &str,
    press: Press,
    operation: Operation,
    row: usize,
    tx: &mut Tx,
) {
    give_approval_with(s, option, control, press, Some((operation, row)), None, tx);
}

fn give_approval_with(
    s: &mut App,
    option: AskOption,
    control: &str,
    press: Press,
    folder: Option<(Operation, usize)>,
    decline: Option<&DeclineOnce>,
    tx: &mut Tx,
) {
    let which = s.windows.id_of(tx.window_key());
    if matches!(&*s.windows.get(which).dialog, Some(Dialog::Ask(opened)) if !current_features(s, opened))
    {
        return;
    }
    if grant_open(s, which) {
        return;
    }
    let Some(opened) = waiting(s, which) else {
        return;
    };
    let id = opened.id.clone();
    let round = opened.approval_round;
    let route = approval::route(&opened.taken, &option);
    let picked = opened.card_picks.picked().clone();
    // The drawn clock ticks once a minute; only the press time decides
    // whether the vault can be asked for another computer check.
    if route == approval::Route::Vault
        && round.is_some_and(|round| {
            !s.panes
                .ask_dialog
                .vault_answers
                .check_ready(&id, round, s.app_clock_ms())
        })
    {
        return;
    }
    if route == approval::Route::Vault
        && !round.is_some_and(|round| s.panes.ask_dialog.vault_answers.step(&id, round).is_some())
        && !matches!(&*s.windows.get(which).dialog, Some(Dialog::Ask(opened)) if super::approval_view::allows_vault(s, opened))
    {
        return;
    }
    let card = s.data.approvals.cards.get(&id).cloned();
    if card.as_ref().map(|card| card.round) != round {
        return;
    }
    if card.as_ref().is_some_and(|card| {
        option.id.as_deref().is_some_and(|id| {
            card.ambiguous_folder_option(id)
                || (folder.is_none() && card.folder_option(id).is_some())
        })
    }) {
        return;
    }
    // A fleet card takes no answer by this path, by any means of pressing:
    // its Allow and its Decline each have a checked route of their own
    // ([`fleet`], [`fleet_decline`]), which act only on the review their
    // row was drawn from.
    let fleet =
        matches!(&*s.windows.get(which).dialog, Some(Dialog::Ask(opened)) if fleet_held(s, opened));
    if fleet || card.as_ref().is_some_and(|card| card.fleet.is_some()) {
        return;
    }
    // A card whose kind or option effects this app doesn't know offers no
    // Allow; a press that reaches here anyway spends no gate authorization
    // and sends nothing.
    if option.grant
        && card
            .as_ref()
            .is_some_and(|card| !card.known_kind_and_effects())
    {
        if let Some(opened) = waiting(s, which) {
            opened.exchange.failure = Some(alfonso_core::wire::vault_cards::UNREADABLE.into());
        }
        return;
    }
    // A permission that counts on several computers goes only signed, by its
    // own route ([`super::lasting`]).
    if option.grant
        && matches!(&*s.windows.get(which).dialog, Some(Dialog::Ask(opened))
            if super::lasting::signs(s, opened, option.id.as_deref()))
    {
        return;
    }
    // An Allow of a card with a temporary preview goes only on the text
    // shown whole here, which is checked before the press is spent.
    if option.grant && preview_withheld(s, which) {
        return;
    }
    // An Allow on a card with lists names its picks to the input gate too.
    let folder_check = folder.is_some()
        && card.as_ref().is_some_and(|card| {
            option
                .id
                .as_deref()
                .and_then(|id| card.folder_option(id))
                .is_some_and(|option| card.runs_check(option))
        });
    let (folder_operation, folder_row) = match folder {
        Some((operation, row)) => (Some(operation), Some(row)),
        None => (None, None),
    };
    let operation = bound(
        s,
        which,
        folder_operation.unwrap_or_else(|| {
            match card
                .as_ref()
                .and_then(|card| card.picks.as_ref()?.as_ref().ok())
                .filter(|_| option.grant)
            {
                Some(picks) => approval::picked_operation(&id, &option.label, picks, &picked),
                None => approval::operation(&id, &option.label),
            }
        }),
    );
    let check = card
        .as_ref()
        .filter(|_| decline.is_none() && needs_assistive_check(s, &operation, press))
        .cloned();
    if let Some(row) = folder_row
        && !ready_card_answer(s, row, folder_check || check.is_some(), press, tx)
    {
        return;
    }
    let preview_read = check
        .as_ref()
        .and_then(|card| {
            (option.grant && card.transient_preview.is_some() && route == approval::Route::Ordinary)
                .then(|| {
                    option
                        .id
                        .as_deref()
                        .ok_or_else(|| approval::NO_CHOICE.to_owned())
                        .and_then(|choice| {
                            s.read_preview(which, &operation, choice, |card, text| {
                                s.panes
                                    .ask_dialog
                                    .approval_requests
                                    .previewed(card, choice, Some(text))
                                    .map_or_else(
                                        || {
                                            AnswerRequest::previewed(card, choice, Some(text))
                                                .map(Arc::new)
                                        },
                                        Ok,
                                    )
                            })
                        })
                })
        })
        .transpose();
    let preview_read = match preview_read {
        Ok(read) => read,
        Err(reason) => {
            if let Some(opened) = waiting(s, which) {
                opened.exchange.failure = Some(reason);
            }
            return;
        }
    };
    let control = control.to_owned();
    let send = PlainAnswer {
        which,
        option,
        control,
        route,
        picked,
        operation: operation.clone(),
        id,
        card,
        preview_read,
        folder_row,
        folder_check,
    };
    if let Some(card) = check {
        let offered = send.option.clone();
        let kept_preview = send.preview_read.is_some();
        return checked_approval(
            s,
            tx,
            card,
            operation,
            move |s, which| {
                matches!(&*s.windows.get(which).dialog, Some(Dialog::Ask(opened))
                    // A folder's answer stands on the chooser's one row, not in
                    // a row of its own. The unchanged card still offers it.
                    if (folder_row.is_some() || opened.taken.options.contains(&offered))
                        && current_features(s, opened)
                        && (!offered.danger || opened.danger_open)
                        && (offered.grant || !opened.hides_decline(&s.panes.ask_dialog))
                        && (!offered.grant || kept_preview || !preview_withheld(s, which)))
                    && !grant_open(s, which)
            },
            move |s, _| commit_plain(s, send, press, None),
        );
    }
    commit_plain(s, send, press, decline);
}

struct PlainAnswer {
    which: WindowId,
    option: AskOption,
    control: String,
    route: approval::Route,
    picked: Selections,
    operation: Operation,
    id: String,
    card: Option<Card>,
    preview_read: Option<crate::gate::ReadPreview<Arc<AnswerRequest>>>,
    /// The chooser's row and whether its computer checks the person, for the
    /// answer of a folder chooser.
    folder_row: Option<usize>,
    folder_check: bool,
}

fn commit_plain(s: &mut App, send: PlainAnswer, press: Press, decline: Option<&DeclineOnce>) {
    let PlainAnswer {
        which,
        option,
        control,
        route,
        picked,
        operation,
        id,
        card,
        preview_read,
        folder_row,
        folder_check,
    } = send;
    if let Some(decline) = decline {
        let valid = card
            .as_ref()
            .zip(option.id.as_deref())
            .is_some_and(|(card, choice)| {
                matches!(&*s.windows.get(which).dialog, Some(Dialog::Ask(opened))
                if decline.names(card, choice, opened.card_clock(s).their_time(s.app_clock_ms())))
            });
        if option.grant || route != approval::Route::Ordinary || !valid {
            return;
        }
    }
    #[cfg(test)]
    {
        s.panes.ask_dialog.last_answer_operation =
            Some(decline.map_or_else(|| operation.clone(), |decline| decline.operation().clone()));
    }
    // Approve on a paired computer's card that needs the person there also
    // waits for the presence request that computer then sends this one.
    let paired = s.data.approvals.computer_of(&id).map(str::to_owned);
    let paired = paired
        .filter(|_| option.grant && (folder_check || super::approval_view::allow_withheld(s, &id)));
    let prepared = if let Some(read) = preview_read {
        let request = match paired {
            Some(computer) => crate::source::approval_key::presence_ui::allows_preview_expecting(
                s, which, &control, &operation, &computer, &id, read,
            ),
            None => s.admit_read_preview(
                which,
                &control,
                &operation,
                crate::gate::PreviewPress::Answer,
                read,
            ),
        };
        let Some(request) = request else { return };
        Some(request)
    } else {
        let allowed = match paired {
            Some(computer) => crate::source::approval_key::presence_ui::allows_expecting(
                s, which, &control, &operation, press, &computer, &id,
            )
            .unwrap_or(false),
            None => match decline {
                Some(decline) => s.allows_decline_once(which, &control, decline, press),
                None => s.allows_press(which, &control, &operation, press),
            },
        };
        if !allowed {
            return;
        }
        None
    };
    if folder_row.is_some()
        && let Some(opened) = waiting(s, which)
    {
        opened.armed = None;
    }
    if s.sample() {
        return leave_sample(s, which, &id);
    }
    if route == approval::Route::Vault
        && let Some(card) = &card
    {
        return give_vault(s, which, card, &option);
    }
    let request = card
        .as_ref()
        .ok_or_else(|| approval::GONE.to_string())
        .and_then(|card| {
            let choice = option.id.as_deref().ok_or(approval::NO_CHOICE)?;
            prepared.map_or_else(
                || approval_request(s, which, card, choice, route, &picked),
                Ok,
            )
        });
    let (card, request) = match (card, request) {
        (Some(card), Ok(request)) => (card, request),
        (_, Err(reason)) => {
            if let Some(opened) = waiting(s, which) {
                opened.exchange.failure = Some(reason);
            }
            return;
        }
        (None, Ok(_)) => return,
    };
    let settings = super::settings_card::Pending::for_answer(s, &request);
    if let Some(opened) = waiting(s, which) {
        opened.approval_sending = opened
            .taken
            .options
            .iter()
            .position(|shown| shown.id == option.id)
            .or(folder_row)
            .map(|index| (index, card.round));
        opened.answer_starts();
        opened.settings_sent = settings;
        *opened.changed.get_mut() = None;
    }
    follow_answer(s, which);
    if send_approval(s, &request) {
        // The same card was used to build or recover this request and no
        // incoming updates can land during this press.
        let _ = s.panes.ask_dialog.approval_requests.keep(&card, request);
    } else {
        // Never handed to the transport: only a new press may follow.
        land_approval(
            s,
            which,
            ApprovalReply {
                request,
                result: AnswerDelivery::NotTaken(crate::source::no_notice_link()),
            },
        );
    }
}

/// One real press of a paired card's set-up step, or of its Confirm, drawn
/// from `drawn` at option `index`. It acts only while the card still stands
/// exactly there: the same pairing, link and step, and for a fleet card the
/// same delivery and the same answer about this desktop's key. Otherwise it
/// starts nothing, spends nothing at the gate and asks the person nothing.
/// Set-up never answers the card. The press owns what it starts, its typed
/// confirmation included.
fn activate_set_up(
    s: &mut App,
    which: impl Which,
    index: usize,
    drawn: &super::approval_view::Target,
    press: Press,
) {
    use crate::source::approval_key::{owner, presses};
    let window = s.windows.id_of(which);
    let Some(Dialog::Ask(opened)) = &*s.windows.get(window).dialog else {
        return;
    };
    let now = super::approval_view::Target::current(s, window, opened);
    if !super::approval_view::same_step(now.as_ref(), Some(drawn)) {
        return;
    }
    let seat = owner::Seat {
        window,
        surface: owner::Surface::Card(opened.id.clone()),
        control: option_key(index),
    };
    if let Some(super::approval_view::LocalStep(step, attempt)) = &drawn.local {
        return presses::local(s, seat, step.clone(), attempt.as_ref(), press);
    }
    presses::set_up(s, seat, &drawn.computer, press);
}

/// For a window test: the set-up step a card drew, at its option's index,
/// kept to be pressed later as it was drawn ([`test_press_set_up`]).
#[cfg(test)]
#[derive(Clone)]
pub(crate) struct DrawnSetUp(usize, super::approval_view::Target);

/// For a window test: the set-up step, or its Confirm, the card open in
/// window `which` last drew; none while it draws neither.
#[cfg(test)]
pub(crate) fn test_set_up_drawn(s: &App, which: WindowId) -> Option<DrawnSetUp> {
    use alfonso_core::panes::approval_key::CardStage;
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return None;
    };
    let drawn = opened.paired_target.borrow().clone()?;
    let index = super::approval_view::rows::set_up_choice(&opened.taken)?;
    matches!(drawn.stage, CardStage::NotSetUp | CardStage::Typed)
        .then_some(DrawnSetUp(index, drawn))
}

/// For a window test: a real press, in window `which`, of the set-up step
/// `drawn` as it was drawn then, whatever was drawn since.
#[cfg(test)]
pub(crate) fn test_press_set_up(s: &mut App, which: WindowId, drawn: DrawnSetUp, press: Press) {
    let DrawnSetUp(index, target) = drawn;
    activate_set_up(s, which, index, &target, press);
}

/// A press on the Allow a fleet card on this computer's list drew, acting
/// on `drawn`, the review that row was drawn from. This computer's vault
/// shows its own check for it, so a press that counts goes straight on,
/// as an Allow this computer confirms does ([`approval::pick_confirmed`]).
fn fleet_allow_pressed(
    s: &mut App,
    index: usize,
    drawn: alfonso_core::fleet_secret_card::local::Review,
    press: Press,
    tx: &mut Tx,
) {
    let can = can_act(s, tx.window_key());
    let clock = shared_clock::now(s, tx);
    let Some(opened) = waiting(s, tx.window_key()) else {
        return;
    };
    let shown = approval::Choices {
        can_act: can,
        danger_open: opened.danger_open,
        hide_decline: false,
        armed: opened.readied(clock),
        grants: approval::Grants::All,
    };
    match approval::pick_confirmed(&opened.taken, index, press, shown, true, false) {
        approval::Pick::Nothing | approval::Pick::Unsupported => {}
        approval::Pick::Ready => arm(opened, Armed::Option(index), clock, tx),
        approval::Pick::Answer => {
            opened.armed = None;
            let window = s.windows.id_of(tx.window_key());
            let operation = bound(
                s,
                window,
                approval::operation(drawn.card(), &drawn.choice_named()),
            );
            if needs_assistive_check(s, &operation, press) {
                let Some(card) = s.data.approvals.cards.get(drawn.card()).cloned() else {
                    return;
                };
                let checked = drawn.clone();
                return checked_approval(
                    s,
                    tx,
                    card,
                    operation,
                    move |s, which| {
                        matches!(&*s.windows.get(which).dialog, Some(Dialog::Ask(opened))
                        if super::vault_home::fleet_review(s, opened, s.app_clock_ms()).as_ref() == Ok(&checked))
                    },
                    move |s, _| {
                        activate_fleet_allow(s, window, index, drawn, &option_key(index), press)
                    },
                );
            }
            activate_fleet_allow(s, window, index, drawn, &option_key(index), press);
        }
    }
}

/// One real press of a fleet card's drawn Allow, on the app's clock read
/// now, never the minute the dialog shows. The review it was drawn from
/// must still be the current one, inside the filing's times, with nothing
/// under way, barred or spent for the same filing anywhere in the app.
/// Only then is its envelope issued, once, before the press goes through
/// the window's gate as the card's `ask.answer` Allow, which carries no
/// envelope. Either way the press spends its own gate operation, built
/// from what was drawn, and can never act again: a press that fails a
/// check issues nothing and sends nothing. An issued Allow holds its
/// filing for the whole app before its commit is handed to the vault.
fn activate_fleet_allow(
    s: &mut App,
    which: impl Which,
    index: usize,
    drawn: alfonso_core::fleet_secret_card::local::Review,
    control: &str,
    press: Press,
) {
    use alfonso_core::fleet_secret_card;
    let now = s.app_clock_ms();
    let operation = bound(
        s,
        which,
        approval::operation(drawn.card(), &drawn.choice_named()),
    );
    #[cfg(test)]
    {
        s.panes.ask_dialog.last_answer_operation = Some(operation.clone());
    }
    let current = match &*s.windows.get(which).dialog {
        Some(Dialog::Ask(opened)) => super::vault_home::fleet_review(s, opened, now).ok(),
        _ => None,
    };
    let key = drawn.key();
    let issued = (fleet_secret_card::allow_enabled()
        && current.as_ref() == Some(&drawn)
        && drawn.open_at(now)
        && s.panes.ask_dialog.fleet_attempts.free(&key, now))
    .then(|| drawn.issue(now).ok())
    .flatten();
    if !s.allows_press(which, control, &operation, press) {
        return;
    }
    let Some(handoff) = issued else {
        return;
    };
    if s.sample() {
        let id = handoff.review().card().to_owned();
        return leave_sample(s, which, &id);
    }
    let window = s.windows.id_of(which);
    if s.panes
        .ask_dialog
        .fleet_attempts
        .hand_on(window, handoff, now)
        .is_err()
    {
        return;
    }
    if let Some(opened) = waiting(s, which) {
        opened.approval_sending = opened.approval_round.map(|round| (index, round));
        opened.answer_starts();
    }
    follow_answer(s, window);
    fleet::send_commit(s, window, &key);
}

/// The signed Allow the fleet card open in `opened`, in window `which`,
/// may take on the paired computer's list that holds it, at `now_ms` on
/// this computer's clock, from
/// what the app holds now: the card as that list holds it, the round the
/// dialog opened on, what that list's watch delivery captured of it with
/// the link it came over, that link as the computer's binding holds it
/// now, every paired computer's box id, this computer's own machine id on
/// the current connection, this desktop's pairing and readiness there
/// ([`paired_fleet_readiness`]), the duration picked, and a count that
/// moves whenever any of those may have changed
/// ([`paired_review_revision`]). The name the card shows for that computer
/// is not among them: it is only words. A press acts only on a review drawn
/// from those same inputs. No vault is asked anything for it,
/// here or there.
pub(super) fn paired_fleet_review(
    s: &App,
    which: WindowId,
    opened: &Opened,
    now_ms: i64,
) -> Result<paired::Review, Refusal> {
    paired_fleet_facts(s, which, opened, now_ms, |card, facts, there| {
        let awaiting = paired::awaiting(card, &facts, there)?;
        let state =
            s.data
                .approval_keys
                .fleet_state(&card.id, facts.served, awaiting.created_at_ms());
        let ready::State::Ready(ready) = &state else {
            return Err(Refusal::Readiness);
        };
        let facts = paired::Facts {
            readiness: Some(&**ready),
            ..facts
        };
        paired::review(card, &facts, there)
    })
}

/// Where this desktop stands with the paired computer whose list holds the
/// fleet card open in `opened`, in window `which`, at `now_ms` on this
/// computer's clock: what that
/// computer answered a status read about it. Only for a card whose signed
/// Allow every other check passes ([`paired::awaiting`]); any other card
/// gives the first check it fails, and shows no readiness at all.
pub(super) fn paired_fleet_readiness(
    s: &App,
    which: WindowId,
    opened: &Opened,
    now_ms: i64,
) -> Result<ready::State, Refusal> {
    paired_fleet_facts(s, which, opened, now_ms, |card, facts, there| {
        let awaiting = paired::awaiting(card, &facts, there)?;
        Ok(s.data
            .approval_keys
            .fleet_state(&card.id, facts.served, awaiting.created_at_ms()))
    })
}

/// Gives `then` the fleet card open in `opened`, as the paired computer's
/// list holds it, with what the app holds now for its signed Allow's
/// review ([`paired_fleet_review`]), readiness aside, and the time there
/// while this computer's clock says `now_ms`.
fn paired_fleet_facts<T>(
    s: &App,
    which: WindowId,
    opened: &Opened,
    now_ms: i64,
    then: impl FnOnce(&Card, paired::Facts<'_>, i64) -> Result<T, Refusal>,
) -> Result<T, Refusal> {
    let clock = opened.card_clock(s);
    let there = clock.their_time(now_ms);
    let approvals = &s.data.approvals;
    let card = approvals.cards.get(&opened.id).ok_or(Refusal::Unreadable)?;
    let computer = approvals.computer_of(&card.id).ok_or(Refusal::Unreadable)?;
    if opened.closed.is_some() || opened.approval_round != Some(card.round) {
        return Err(Refusal::Unreadable);
    }
    if answered_by_record(s, card) {
        return Err(Refusal::Unserved);
    }
    let served = approvals
        .fleet_paired_served(&card.id)
        .ok_or(Refusal::Unserved)?;
    let live = crate::source::approval_key::fleet_allow::live_route(&s.data, computer)
        .ok_or(Refusal::Unserved)?;
    let entries = s.data.links.paired_entries();
    let inventory: Vec<(&str, Option<&str>)> = entries
        .iter()
        .map(|entry| (entry.fingerprint, entry.box_id))
        .collect();
    let duration = opened
        .vault
        .picked_at(opened.taken.vault.as_ref(), there)
        .ok_or(Refusal::Duration)?;
    let keys = &s.data.approval_keys;
    let epoch = s.data.sign_ins_transport_epoch.filter(|epoch| *epoch != 0);
    then(
        card,
        paired::Facts {
            served,
            live: &live,
            paired: &inventory,
            local_machine: keys.local_machine(epoch),
            registrations: &keys.registration,
            readiness: None,
            duration,
            window: s.windows.number(which),
            opening: opened.serial(),
            review_revision: paired_review_revision(s, opened),
        },
        there,
    )
}

/// A count that moves whenever any input of a paired fleet Allow's review
/// may have changed, and never moves back: the list of approvals, the
/// paired inventory and the links, what the approval owner holds for it,
/// and what this opening picked. Each part only ever grows, so their sum
/// grows whenever one does: a review drawn under one count never stands
/// under another, even when every value it read comes back.
fn paired_review_revision(s: &App, opened: &Opened) -> u64 {
    crate::shown::Shown::version(&s.data.approvals)
        .wrapping_add(s.data.links.revision())
        .wrapping_add(crate::shown::Shown::version(&s.data.computer_bindings))
        .wrapping_add(s.data.approval_keys.fleet_inputs())
        .wrapping_add(opened.vault.revision())
}

/// A press on the signed Allow a fleet card on a paired computer's list
/// drew, acting on `drawn`, the review that row was drawn from. This
/// computer's own check of the person follows, so a press that counts
/// goes straight on, as an Allow this computer confirms does
/// ([`approval::pick_confirmed`]).
fn paired_fleet_allow_pressed(
    s: &mut App,
    index: usize,
    drawn: paired::Review,
    press: Press,
    tx: &mut Tx,
) {
    let can = can_act(s, tx.window_key());
    let clock = shared_clock::now(s, tx);
    let Some(opened) = waiting(s, tx.window_key()) else {
        return;
    };
    let shown = approval::Choices {
        can_act: can,
        danger_open: opened.danger_open,
        hide_decline: false,
        armed: opened.readied(clock),
        grants: approval::Grants::All,
    };
    match approval::pick_confirmed(&opened.taken, index, press, shown, true, false) {
        approval::Pick::Nothing | approval::Pick::Unsupported => {}
        approval::Pick::Ready => arm(opened, Armed::Option(index), clock, tx),
        approval::Pick::Answer => {
            opened.armed = None;
            activate_paired_fleet_allow(
                s,
                tx.window_key(),
                index,
                drawn,
                &option_key(index),
                press,
            );
        }
    }
}

/// One real press of a paired fleet card's drawn Allow, on the app's clock
/// read now, never the minute the dialog shows. The press spends its own
/// gate operation in this window whatever the checks find, built from what
/// was drawn (core's `paired::Review::activate`). Only when the drawn
/// review is still the current one, open on that clock, and no press in any
/// window holds or spent the same filing, is its envelope issued, once, and
/// the operation names that envelope's digest. The filing is then held for
/// the whole app before this computer's check of the person starts. A
/// press that fails a check issues nothing, sends nothing and can never
/// act again.
fn activate_paired_fleet_allow(
    s: &mut App,
    which: impl Which,
    index: usize,
    drawn: paired::Review,
    control: &str,
    press: Press,
) {
    let now = s.app_clock_ms();
    let here = s.windows.id_of(which);
    let current = match &*s.windows.get(which).dialog {
        Some(Dialog::Ask(opened)) => paired_fleet_review(s, here, opened, now).ok(),
        _ => None,
    };
    let key = drawn.key();
    let free = s.panes.ask_dialog.fleet_paired.allows(&key);
    let clock = s.data.approvals.clock_of(drawn.card());
    let vault_now = clock.vault_issued_at(now);
    let issued = drawn.activate(current.as_ref(), free, vault_now, |operation| {
        #[cfg(test)]
        {
            s.panes.ask_dialog.last_answer_operation = Some(operation.clone());
        }
        s.allows_press(which, control, operation, press)
    });
    let Ok(mut issued) = issued else {
        return;
    };
    let id = issued.review().card().to_owned();
    if s.sample() {
        return leave_sample(s, which, &id);
    }
    let owner = issued.review().owner();
    if !s.panes.ask_dialog.fleet_paired.reserve(&key, owner) {
        return;
    }
    let signer = s
        .data
        .approvals
        .computer_of(&id)
        .zip(s.data.approvals.cards.get(&id))
        .and_then(|(computer, card)| {
            crate::source::approval_key::fleet_allow::signer(&s.data, computer, &card.title)
        });
    let (Some(signer), Some(job), true) = (signer, issued.signing_job(), s.live.is_some()) else {
        // No check of the person can be made: nothing was signed or sent.
        s.panes.ask_dialog.fleet_paired.release(&key, owner);
        return;
    };
    if let Some(opened) = waiting(s, which).filter(|opened| opened.serial() == owner.opening) {
        opened.approval_sending = opened.approval_round.map(|round| (index, round));
        opened.answer_starts();
    }
    follow_answer(s, here);
    s.panes.ask_dialog.fleet_paired_issued.push((here, issued));
    if let Some(live) = s.live.as_ref() {
        live.sign_paired_fleet(signer, job, key, here);
    }
}

/// Takes what came back for a paired fleet card's signed Allow, whichever
/// window polls.
fn paired_fleet_returned(s: &mut App, reply: crate::source::PairedFleetReply) {
    use crate::source::PairedFleetReply;
    match reply {
        PairedFleetReply::Signed {
            key,
            window,
            signature,
        } => paired_fleet_signed(s, &key, window, signature),
        PairedFleetReply::Answered {
            sent,
            window,
            opening,
            received,
            reply,
        } => paired_fleet_answered(s, *sent, window, opening, received, &reply),
    }
}

/// This computer's check of the person ended for the Allow `key` window
/// `window` issued. Its signature goes on only if that window still holds
/// the filing and still shows, in the very opening that pressed, the review
/// the envelope was issued from, open on the app's clock read now, and only
/// if it checks against the issued bytes and the registered key; the review
/// is built again and checked once more, on a fresh clock, as the one
/// signed answer is handed to the link the card was served over. Otherwise
/// nothing goes, the review says why, and the filing is free again, but only
/// for a new press.
fn paired_fleet_signed(
    s: &mut App,
    key: &paired::AttemptKey,
    window: WindowId,
    signature: Result<Vec<u8>, paired::SignError>,
) {
    let Some(at) = s
        .panes
        .ask_dialog
        .fleet_paired_issued
        .iter()
        .position(|(pressed, issued)| *pressed == window && issued.review().key() == *key)
    else {
        return;
    };
    let (_, issued) = s.panes.ask_dialog.fleet_paired_issued.remove(at);
    let owner = issued.review().owner();
    let id = issued.review().card().to_owned();
    let held = s.panes.ask_dialog.fleet_paired.holds(key, owner);
    // The pressing opening's current review, built afresh on a clock read
    // now; none once that window closed or shows another opening.
    // The time beside it is that computer's, on which the card ends.
    let current = |s: &App| {
        let now = s.app_clock_ms();
        let there = s.data.approvals.clock_of(&id).their_time(now);
        if !s.windows.has(window) {
            return (None, there);
        }
        let review = match &*s.windows.get(window).dialog {
            Some(Dialog::Ask(opened)) if opened.id == id && opened.serial() == owner.opening => {
                paired_fleet_review(s, window, opened, now).ok()
            }
            _ => None,
        };
        (review, there)
    };
    use alfonso_core::panes::approval_key as words;
    let why = match &signature {
        Err(paired::SignError::Cancelled) => words::DECLINED_APPROVAL,
        Err(paired::SignError::Unavailable) => words::CANT_CONFIRM_NOW,
        Err(paired::SignError::Failed) | Ok(_) => words::UNSENT,
    };
    let given_back = |s: &mut App| paired_fleet_given_back(s, window, key, owner, why);
    let signed = match signature {
        Ok(signature) if held => {
            let (review, there) = current(s);
            issued.verify(review.as_ref(), &signature, there).ok()
        }
        _ => None,
    };
    let Some(signed) = signed else {
        return given_back(s);
    };
    let (review, there) = current(s);
    let live = s.data.approvals.computer_of(&id).and_then(|computer| {
        crate::source::approval_key::fleet_allow::live_route(&s.data, computer)
    });
    let Some(live) = live else {
        return given_back(s);
    };
    let Ok((op, params, sent)) = signed.handoff(review.as_ref(), &live, there) else {
        return given_back(s);
    };
    let handed = crate::source::approval_key::fleet_allow::Handed {
        sent: Box::new(sent),
        window,
        opening: owner.opening,
    };
    let sent = s.panes.ask_dialog.fleet_paired.holds(key, owner)
        && match s.live.as_ref() {
            Some(connection) => {
                connection.send_paired_fleet_allow(&mut s.data, &live, op, params, handed)
            }
            None => false,
        };
    if !sent {
        return given_back(s);
    }
    s.panes.ask_dialog.fleet_paired.hand_on(key, owner);
}

/// Nothing of the Allow `key` that `owner` pressed, in window `window`,
/// reached the link: the filing is free again, but only for a new press,
/// and that opening, if it still shows the card, says `why`.
fn paired_fleet_given_back(
    s: &mut App,
    window: WindowId,
    key: &paired::AttemptKey,
    owner: paired::Owner,
    why: &str,
) {
    s.panes.ask_dialog.fleet_paired.release(key, owner);
    let id = key.card();
    let round = key.round().unwrap_or_default();
    let pressing = s.windows.has(window)
        && sender::in_window(&s.windows, window, id)
            .is_some_and(|opened| opened.serial() == owner.opening && opened.closed.is_none());
    if pressing {
        let outcome = paired_fleet_not_taken(why.to_owned());
        apply_approval_outcome(s, window, id, round, outcome, false, false);
    }
    paired_fleet_quiet(s, window, owner.opening, key);
}

/// What Approvals sent back for the signed Allow `sent` describes, pressed
/// in window `window`'s dialog opening `opening`, marked `received` as it
/// arrived (core's `paired::Sent::returned`). What it proves is said only
/// in that opening, and only while the card listed and shown under its id
/// is still the filing that was allowed, or none is; a card that replaced
/// it is never settled or closed by it. Approvals recording the answer is
/// not the vault granting anything, and no grant is read into it.
///
/// - A record of this very answer ends the review, as any answer taken.
/// - The filing's end, answered otherwise, expired or withdrawn, says so.
/// - A refusal of the answer as invalid says why; the Allow stays spent,
///   and the filing's one Decline may go only once its list's watch shows
///   it again over the same link ([`paired_fleet_observed`]).
/// - Another refusal says why, and nothing more goes for the filing.
/// - A transport that proved nothing left says so, and frees the filing,
///   but only for a new press.
/// - Anything else says nothing and sends nothing again, Decline
///   included: only a read of the filing's own list may yet tell.
fn paired_fleet_answered(
    s: &mut App,
    sent: paired::Sent,
    window: WindowId,
    opening: u64,
    received: u64,
    reply: &Result<Vec<u8>, subc_client_rs::CallError>,
) {
    use alfonso_core::fleet_secret_card::paired::Allowed;
    use alfonso_core::wire::consent::Answered;
    let key = sent.key().clone();
    let (id, round) = (key.card().to_owned(), key.round().unwrap_or_default());
    let original = paired_fleet_original(s, window, &sent);
    let returned = sent.returned(reply);
    if matches!(&returned, Allowed::Taken) {
        speak_accepted(s, &id, round);
    }
    let outcome = match returned {
        Allowed::Taken if original => Some(approval::outcome(Ok(Answered::Taken))),
        Allowed::Ended(words) if original => Some(approval::outcome(Ok(Answered::Closed(words)))),
        Allowed::Invalid(words) => {
            s.panes.ask_dialog.fleet_paired.refused(sent, received);
            original.then(|| paired_fleet_not_taken(words))
        }
        Allowed::Refused(words) if original => Some(paired_fleet_not_taken(words)),
        Allowed::NotSent => {
            s.panes.ask_dialog.fleet_paired.not_sent(&sent);
            match reply {
                Err(error) if original => Some(paired_fleet_not_taken(
                    alfonso_core::wire::out_of_reach("cingulate", error),
                )),
                _ => None,
            }
        }
        Allowed::Unproven => {
            // Only the filing's own list, read over the link the Allow went
            // over, may yet tell what became of it.
            let target =
                alfonso_core::fleet_secret_card::readback::Target::new(sent.card(), sent.filing());
            if let Some(binding) = sent.binding() {
                let route = fleet_readback::Route::Paired {
                    computer: sent.computer().to_owned(),
                    binding,
                };
                fleet_readback::start(s, target, route, false);
            }
            None
        }
        // What came back is about a filing the card no longer is.
        _ => None,
    };
    let pressing = s.windows.has(window)
        && sender::in_window(&s.windows, window, &id)
            .is_some_and(|opened| opened.serial() == opening && opened.closed.is_none());
    match outcome {
        Some(outcome) if pressing => {
            apply_approval_outcome(s, window, &id, round, outcome, false, false);
        }
        Some(outcome) => {
            // The opening that pressed is gone: the list still learns the
            // card was answered or ended, and no other opening is told.
            speak_outcome(s, &id, round, &outcome);
            if outcome.settled {
                approval::settle(
                    &mut s.data.approvals,
                    &mut s.panes.ask_dialog.approval_requests,
                    &id,
                    round,
                );
                if !s.data.approvals.cards.contains_key(&id) {
                    s.model.asks.retain(|ask| ask.id != id);
                }
            }
        }
        None => {
            uncertain(s, &id, round);
            paired_fleet_quiet(s, window, opening, &key);
        }
    }
}

/// The card stays, saying `words`; nothing is offered again on it.
fn paired_fleet_not_taken(words: String) -> approval::Outcome {
    approval::Outcome {
        settled: false,
        dialog: Err(Refused::new(words)),
    }
}

/// Whether the card `sent` allowed is still the one listed under its id on
/// the paired computer it went to, or none is listed, and window `window`
/// shows that same filing under the id, or none: a card that replaced it
/// under the same id, or one this computer's own list now holds, is
/// neither.
fn paired_fleet_original(s: &App, window: WindowId, sent: &paired::Sent) -> bool {
    let same = |card: &Card| card.fleet.as_deref() == Some(sent.filing());
    let listed = match s.data.approvals.cards.get(sent.card()) {
        None => true,
        Some(card) => same(card) && s.data.approvals.computer_of(&card.id) == Some(sent.computer()),
    };
    let shown = !s.windows.has(window)
        || sender::in_window(&s.windows, window, sent.card())
            .is_none_or(|opened| opened.approval_card.borrow().as_ref().is_none_or(same));
    listed && shown
}

/// Each paired fleet Allow Approvals refused as invalid frees its filing's
/// one Decline while, and only while, the watch of the paired computer's
/// list shows that very filing still waiting over the very link the Allow
/// went over, by a delivery received after the refusal (core's
/// `paired::Attempts::observe`). Only a change is written, and it builds
/// again whatever draws the dialog's rows. Returns whether any changed.
fn paired_fleet_observed(s: &mut App) -> bool {
    if s.panes.ask_dialog.fleet_paired.refusals().next().is_none() {
        return false;
    }
    let refusals: Vec<paired::AttemptKey> = s
        .panes
        .ask_dialog
        .fleet_paired
        .refusals()
        .cloned()
        .collect();
    let mut changed = false;
    for key in refusals {
        let live = crate::source::approval_key::fleet_allow::live_route(&s.data, key.computer());
        let approvals = &s.data.approvals;
        let shown = approvals
            .fleet_paired_shown(key.card())
            .filter(|_| approvals.computer_of(key.card()) == Some(key.computer()));
        let mut moved = false;
        crate::shown::Shown::apply(&mut s.panes.ask_dialog, |state| {
            moved = state.fleet_paired.observe(key.card(), shown, live.as_ref());
            moved
        });
        changed |= moved;
    }
    changed
}

/// The stale-press seam for a window test: the paired fleet Allow the card
/// open in window `which` last drew, at its row's index, with its review.
#[cfg(test)]
pub(crate) fn test_paired_allow_drawn(s: &App, which: WindowId) -> Option<(usize, paired::Review)> {
    match &*s.windows.get(which).dialog {
        Some(Dialog::Ask(opened)) => opened.fleet_paired_drawn.borrow().clone(),
        _ => None,
    }
}

/// For a window test whose second window is never drawn: the paired fleet
/// Allow a draw of window `which` would offer now, at its option's index,
/// with its review; none where it would offer none, as while another press
/// holds the filing.
#[cfg(test)]
pub(crate) fn test_paired_allow_review(
    s: &App,
    which: WindowId,
) -> Option<(usize, paired::Review)> {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return None;
    };
    let review = paired_fleet_review(s, which, opened, s.app_clock_ms()).ok()?;
    let index = s
        .data
        .approvals
        .cards
        .get(&opened.id)?
        .options
        .iter()
        .position(|option| {
            alfonso_core::fleet_secret_card::Action::of(&option.id, &option.effect)
                == Some(alfonso_core::fleet_secret_card::Action::Allow)
        })?;
    s.panes
        .ask_dialog
        .fleet_paired
        .allows(&review.key())
        .then_some((index, review))
}

/// The stale-press seam for a window test: a real press, in window
/// `which`, of the paired fleet Allow `drawn` as it was drawn then,
/// whatever was drawn since.
#[cfg(test)]
pub(crate) fn test_press_paired_allow(
    s: &mut App,
    which: WindowId,
    drawn: (usize, paired::Review),
    press: Press,
) {
    let (index, review) = drawn;
    activate_paired_fleet_allow(s, which, index, review, &option_key(index), press);
}

/// Ends the sending row of the card `key` names in window `window`, saying
/// nothing on it, but only in the opening `opening` that pressed: another
/// opening of the same card, in that window or another, keeps its own.
fn paired_fleet_quiet(s: &mut App, window: WindowId, opening: u64, key: &paired::AttemptKey) {
    if !s.windows.has(window) {
        return;
    }
    let round = key.round().unwrap_or_default();
    if let Some(opened) = sending(s, window, key.card())
        .filter(|opened| opened.serial() == opening && opened.approval_round == Some(round))
    {
        opened.approval_sending = None;
        opened.exchange.sending = false;
    }
}

fn approval_request(
    s: &mut App,
    which: impl Which,
    card: &Card,
    choice: &str,
    route: approval::Route,
    picked: &Selections,
) -> Result<Arc<AnswerRequest>, String> {
    let kept = &s.panes.ask_dialog.approval_requests;
    if route == approval::Route::TypedSecret
        && let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog
        && let Some(field) = &mut opened.secret
        && let Some(request) =
            grants::sealed_request(card, choice, kept, || SecretText::new(field.text.clone()))
    {
        let request = request?;
        field.clear();
        return Ok(Arc::new(request));
    }
    if card.picks.is_some() {
        return approval::picked_request(card, choice, picked, kept);
    }
    // An Allow carries the challenge of the text shown whole in this
    // window, never another's; a decline carries none.
    if card.transient_preview.is_some() {
        let text = match &*s.windows.get(which).dialog {
            Some(Dialog::Ask(opened)) => super::preview::allows(s, which, opened, card),
            _ => None,
        };
        return match kept.previewed(card, choice, text) {
            Some(request) => Ok(request),
            None => AnswerRequest::previewed(card, choice, text).map(Arc::new),
        };
    }
    approval::request(card, choice, kept)
}

/// Whether Allow of the card open in `which` waits for its temporary
/// preview: the card carries one, not shown whole there now.
fn preview_withheld(s: &App, which: WindowId) -> bool {
    match &*s.windows.get(which).dialog {
        Some(Dialog::Ask(opened)) => s
            .data
            .approvals
            .cards
            .get(&opened.id)
            .is_some_and(|card| super::preview::withholds_allow(s, which, opened, card)),
        _ => false,
    }
}

/// Why Allow on the open card waits for a pick: the card's lists as it has
/// them now, with what the person picked on them. `None` on a card without
/// lists, or once every list has enough.
fn picks_wait(s: &App, opened: &Opened) -> Option<String> {
    let picks = s.data.approvals.cards.get(&opened.id)?.picks.as_ref()?;
    let Ok(picks) = picks else {
        return Some(approval::UNSUPPORTED.into());
    };
    let mut chosen = opened.card_picks.clone();
    chosen.take(Some(picks));
    chosen.waits()
}

/// Picks or unpicks option `option` of the open card's list `key`, while
/// the card can be answered.
pub(super) fn toggle_card_pick(s: &mut App, key: &str, option: &str, tx: &mut Tx) {
    if !can_act(s, tx.window_key()) {
        return;
    }
    if let Some(opened) = waiting(s, tx.window_key())
        && super::lasting::toggle(opened, key, option)
    {
        // A readied Allow was readied for other picks.
        opened.armed = None;
        signs_follow(opened);
        let which = s.windows.id_of(tx.window_key());
        super::lasting::follow(s, which);
        tx.instant();
        super::replaced::pressed(s, tx.window_key());
    }
}

/// Has what a picture's ticks sign follow the ticks as they stand. Nothing
/// prepares its sentences, so with changed ticks the block goes on saying
/// that they are being prepared. A real card's ticks are followed by
/// [`super::lasting::follow`].
fn signs_follow(opened: &mut Opened) {
    if opened.lasting.is_sample()
        && let Some(held) = opened.lasting.get_mut()
    {
        let digest = opened.card_picks.digest().unwrap_or_default();
        held.signs.choose(digest, opened.card_picks.picked());
    }
}

/// Try again, under lists whose permissions couldn't be prepared.
pub(super) fn signs_again(s: &mut App, tx: &mut Tx) {
    if !can_act(s, tx.window_key()) {
        return;
    }
    let which = s.windows.id_of(tx.window_key());
    if super::lasting::again(s, which) {
        tx.instant();
        super::replaced::pressed(s, tx.window_key());
    }
}

/// A fresh Return directly in the masked field speaks for the person, as a
/// press on the readied choice does.
///
/// Until the end of the card was in sight, it scrolls the card on instead, as
/// the number of a choice that waits does.
pub(super) fn typed_return(s: &mut App, tx: &mut Tx) {
    if !can_act(s, tx.window_key()) || super::replaced::settling(s, tx.window_key()) {
        return;
    }
    if sight::unread(s, s.windows.id_of(tx.window_key())) {
        return sight::scroll_on(s, tx);
    }
    super::replaced::pressed(s, tx.window_key());
    let Some(option) =
        waiting(s, tx.window_key()).and_then(|opened| grants::typed_return(&opened.taken).cloned())
    else {
        return;
    };
    let control = super::approval_view::SECRET_FIELD;
    let press = key_press(s, control, tx);
    let which = s.windows.id_of(tx.window_key());
    let index = match &*s.windows.get(which).dialog {
        Some(Dialog::Ask(opened)) => opened
            .taken
            .options
            .iter()
            .position(|shown| shown.id == option.id),
        _ => None,
    };
    if let Some(index) = index
        && let Some(drawn) = super::lasting::drawn(s, which, index)
    {
        return super::lasting::pressed(s, index, drawn, control, press, tx);
    }
    give_approval(s, option, control, press, tx);
}

/// The button below the retained grant sends its next step on a fresh press.
pub(super) fn retry_vault(s: &mut App, tx: &mut Tx) {
    if !can_act(s, tx.window_key()) {
        return;
    }
    let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return;
    };
    let Some(stopped) = opened.vault_stop(&s.panes.ask_dialog) else {
        return;
    };
    let keeps_sheet = matches!(stopped, Stopped::Unconfirmed | Stopped::Unanswered(_));
    let Some((_, option)) = grants::retry_choice(stopped, &opened.taken) else {
        return;
    };
    let control = super::approval_view::VAULT_RETRY;
    let option = option.clone();
    if sight::unread(s, s.windows.id_of(tx.window_key())) {
        return;
    }
    let press = s.press_kind(control, tx);
    if matches!(&*s.windows.get(tx.window_key()).dialog, Some(Dialog::Ask(opened)) if fleet_held(s, opened))
    {
        return fleet::go_on(s, tx.window_key(), control, press);
    }
    give_approval(s, option, control, press, tx);
    let now = crate::gate::now(s);
    if keeps_sheet
        && let Some(opened) = waiting(s, tx.window_key())
        && opened.exchange.sending
    {
        opened.vault_retry_wait = Waiting::start(now);
        opened.vault_retry_wait.wake(now, VAULT_RETRY_WAKE, tx);
    }
}

/// The time on the computer whose list holds the card on top in `which`
/// ([`Opened::card_now`]); the model's own under any other dialog.
pub(super) fn card_now(s: &App, which: impl Which) -> i64 {
    match &*s.windows.get(which).dialog {
        Some(Dialog::Ask(opened)) => opened.card_now(s),
        _ => s.model.now,
    }
}

/// Updates just the choice of requests. A switch button also moves the
/// arrow keys' cursor; Space uses the request it already points to.
pub(super) fn vault_switch(s: &mut App, which: impl Which, at: Option<usize>) {
    if matches!(&*s.windows.get(which).dialog, Some(Dialog::Ask(opened))
        if opened.vault_retry_wait.busy())
    {
        return;
    }
    super::replaced::pressed(s, which);
    let now = card_now(s, which);
    let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog else {
        return;
    };
    if let Some(stopped) = opened.vault_stop(&s.panes.ask_dialog) {
        opened.vault.stopped = Some(stopped.clone());
    }
    let vault = opened.taken.vault.as_ref();
    if let Some(at) = at {
        opened.vault.click_at(vault, at, now);
    } else {
        opened.vault.toggle_at(vault, opened.vault.cursor, now);
    }
}

fn give_vault(s: &mut App, which: impl Which, card: &Card, option: &AskOption) {
    // No vault grant is ever made for a fleet card by this path.
    if card.fleet.is_some() {
        return;
    }
    let now = card_now(s, which);
    let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog else {
        return;
    };
    let held = &mut s.panes.ask_dialog.vault_answers;
    let fresh = held.step(&card.id, card.round).is_none();
    let Some(selection) = opened.vault.selection_at(&opened.taken, option, fresh, now) else {
        return;
    };
    let selection = match selection {
        Ok(selection) => selection,
        Err(reason) => {
            opened.exchange.failure = Some(reason);
            return;
        }
    };
    let linked = s.vault_link();
    #[cfg(test)]
    let linked = linked || s.panes.ask_dialog.vault_wire.is_some();
    let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog else {
        return;
    };
    if !linked {
        let stopped =
            if let Some(access) = alfonso_core::vault_access_view::access(card.vault.as_ref()) {
                Stopped::AccessRefused(alfonso_core::vault_access_view::refusal("", &access.kind))
            } else {
                Stopped::NothingAllowed(crate::source::no_notice_link())
            };
        opened.exchange.failure = Some(stopped.message());
        opened.vault.stopped = Some(stopped);
        return;
    }
    let answer = match s.panes.ask_dialog.vault_answers.begin(
        card,
        selection,
        now_ms(),
        opened.vault_home.authority(),
    ) {
        Ok(answer) => answer,
        Err(stopped) => {
            opened.exchange.failure = Some(stopped.message());
            opened.vault.stopped = Some(stopped);
            return;
        }
    };
    opened.approval_sending = opened
        .taken
        .options
        .iter()
        .position(|shown| shown.id == option.id)
        .map(|index| (index, card.round));
    opened.answer_starts();
    *opened.changed.get_mut() = None;
    follow_answer(s, which);
    #[cfg(test)]
    if let Some(wire) = s.panes.ask_dialog.vault_wire.clone() {
        s.panes.ask_dialog.vault_calls.push(Box::pin(async move {
            let mut answer = answer;
            let result = answer
                .send_wire(|op, body| {
                    let reply = wire(op, body);
                    async move {
                        reply.await.unwrap_or_else(|_| {
                            Err(subc_client_rs::CallError::OutcomeUnknown(
                                "lost reply".into(),
                            ))
                        })
                    }
                })
                .await;
            VaultReply::Returned(Box::new(answer), result)
        }));
        return;
    }
    s.send_vault(answer);
}

/// Sends the one answer of a press that gives lasting permissions. It is
/// never kept, so nothing sends it again.
pub(super) fn hand_over_lasting(s: &mut App, which: impl Which, request: Arc<AnswerRequest>) {
    if !send_approval(s, &request) {
        let result = AnswerDelivery::NotTaken(crate::source::no_notice_link());
        land_approval(s, which, ApprovalReply { request, result });
    }
}

/// Hands off to a test's wire or the live connection at the same boundary.
fn send_approval(s: &mut App, request: &Arc<AnswerRequest>) -> bool {
    test_wire(s, request).unwrap_or_else(|| s.send_approval(request.clone()))
}

pub(super) fn follow_answer(s: &mut App, which: impl Which) {
    let window = s.windows.id_of(which);
    if let Some(Dialog::Ask(opened)) = &*s.windows.get(window).dialog
        && let Some((round, label)) = opened.answer_label()
    {
        let id = opened.id.clone();
        feedback::follow_answer(s, window, id, round, label);
    }
}

/// Hands `request` to the wire a window test stands in, when there is one.
pub(super) fn test_wire(s: &mut App, request: &Arc<AnswerRequest>) -> Option<bool> {
    #[cfg(test)]
    if let Some(wire) = &mut s.panes.ask_dialog.approval_wire {
        if let Some(result) = wire(request) {
            s.data.approval_replies.push(ApprovalReply {
                request: request.clone(),
                result: result.map_or_else(AnswerDelivery::NotTaken, AnswerDelivery::Settled),
            });
        }
        return Some(true);
    }
    let _ = (s, request);
    None
}

/// Sends the person's own words: Return in their field, or its button.
pub(super) fn own_words(s: &mut App, control: &str, tx: &mut Tx) {
    let Some(id) = waiting(s, tx.window_key())
        .filter(|opened| opened.own_answer_feedback.is_none())
        .map(|opened| opened.id.clone())
    else {
        return;
    };
    let press = s.press_kind(control, tx);
    let state = &s.panes.ask_dialog;
    let written = state.written(&id, ANSWER);
    let kept = answer::kept_answer(state.kept_send(&id, ANSWER));
    let text = kept.unwrap_or(written.trim()).to_string();
    let from_field = kept.is_none();
    if text.is_empty() || !can_act(s, tx.window_key()) {
        return;
    }
    // Words from the field go only as this window showed them.
    if from_field && !super::showed_fields(s, tx.window_key(), &id, &[ANSWER]) {
        tx.instant();
        return;
    }
    give(s, text, None, from_field, press, tx);
}

/// Send takes only the draft shown for this press. The thread shows that
/// question from then on, and the field can hold the next one. While a
/// question stands above the box that isn't recorded yet, Send is off.
pub(super) fn question(s: &mut App, control: &str, tx: &mut Tx) {
    let press = s.press_kind(control, tx);
    let Some(id) = waiting(s, tx.window_key()).map(|opened| opened.id.clone()) else {
        return;
    };
    let state = &s.panes.ask_dialog;
    let written = state
        .composer(&id, ASKED)
        .map_or_else(String::new, alfonso_core::drafts::Draft::message);
    let text = written.trim().to_string();
    if !super::closed_draft::question_holds(s, &id)
        || state.sent_questions.contains_key(&id)
        || !can_act(s, tx.window_key())
    {
        return;
    }
    // Words from the field go only as this window showed them.
    if !super::showed_fields(s, tx.window_key(), &id, &[ASKED]) {
        tx.instant();
        return;
    }
    let operation = bound(s, tx.window_key(), answer::asking(&id, &text));
    if !photos_ready(s, &id, ASKED, tx) {
        return;
    }
    let fields = vec![ASKED.to_owned()];
    let Some(pressed) =
        check::Pressed::of(s, tx.window_key(), check::Kind::Question, &fields, None)
    else {
        return;
    };
    #[cfg(test)]
    let recorded = operation.clone();
    check::perform(s, tx, pressed, press, operation, move |s, tx| {
        #[cfg(test)]
        {
            s.panes.ask_dialog.last_answer_operation = Some(recorded);
        }
        ask(s, id, text, tx);
    });
}

/// Sends the question `text`, the field's words, about ask `id`, whose press
/// passed the gate. It shows at the end of the thread at once, and the field
/// empties.
fn ask(s: &mut App, id: String, text: String, tx: &mut Tx) {
    // The send button says the question is on its way in this frame, as
    // typing changes the box, rather than easing into it.
    tx.instant();
    crate::composer_mentions::blurred(
        s,
        tx.window_key(),
        &crate::composer_mentions::BoxAt::Ask {
            ask: id.clone(),
            field: super::MentionField::Question,
        },
    );
    if let Some(opened) = waiting(s, tx.window_key()) {
        opened.follow_send.set(true);
    }
    if s.sample() {
        // Nothing leaves: the question joins the sample's thread at once,
        // as if recorded, so it leaves its field.
        if let Some(sent) = super::field_revision(s, &id, ASKED) {
            super::consume_field(s, &id, ASKED, sent);
        }
        s.panes.ask_dialog.save_field(&mut s.drafts, &id, ASKED);
        let now = s.model.now;
        if let Some(ask) = s.model.asks.iter_mut().find(|ask| ask.id == id) {
            ask.thread.push(ThreadEntry {
                who: "user".into(),
                text,
                at_ms: now,
                attachments: Vec::new(),
                delivered_ms: None,
            });
        }
        return;
    }
    let length = s
        .model
        .asks
        .iter()
        .find(|ask| ask.id == id)
        .map_or(0, |ask| ask.thread.len());
    let at = s.app_clock_ms();
    start_question(s, &id, length, at);
    let edition = s.data.asks.edition_of(&id);
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(tx.window_key()).dialog
        && let Some(question) = s.panes.ask_dialog.sent_questions.get(&id)
    {
        opened.show_question(question, &s.chat_files);
        opened.exchange.start(false);
        opened.answering = edition;
        *opened.changed.get_mut() = None;
    }
    question_leaves(s, &id);
}

/// Takes the question about ask `id` out of its box, words, quotes and
/// photos, as the person's press at `at` sends it. The thread held `length`
/// entries then. Nothing leaves yet.
pub(super) fn start_question(s: &mut App, id: &str, length: usize, at: i64) {
    // A box that holds only a picture may never have been written in.
    let written = super::field_revision(s, id, ASKED);
    let route = super::unsent::Route::now(s, id);
    let computer = super::unsent::holder(s, id);
    let state = &mut s.panes.ask_dialog;
    let draft = state.composer(id, ASKED).cloned().unwrap_or_default();
    let kept = state
        .kept
        .remove(&(id.to_string(), ASKED.to_string()))
        .unwrap_or_default();
    let uploads = if kept.upload_computer == computer {
        &kept.uploads[..]
    } else {
        &[]
    };
    let params = asks::clarify_params(id, draft.message().trim(), at);
    let mut send = answer::ask_request(None, &kept.staged, uploads, Op::CoreAskClarify, params);
    send.computer = computer;
    state.edited(id, ASKED);
    state.sent_questions.insert(
        id.into(),
        super::OutgoingQuestion {
            draft,
            length,
            send,
            state: Unsent::sent(),
            route,
        },
    );
    if let Some(revision) = written {
        super::consume_field(s, id, ASKED, revision);
    }
    s.panes.ask_dialog.save_field(&mut s.drafts, id, ASKED);
}

/// The person's press, which passed the gate, sends the question about ask
/// `id` above the box once more: the same words, photos and time.
pub(super) fn question_pressed_again(s: &mut App, which: impl Which, id: &str) {
    let computer = super::unsent::holder(s, id);
    let edition = s.data.asks.edition_of(id);
    let state = &mut s.panes.ask_dialog;
    let Some(question) = state
        .sent_questions
        .get_mut(id)
        .filter(|question| !question.state.trying())
    else {
        return;
    };
    if question.send.computer != computer {
        // The ask moved to another computer, which this press named. What
        // was uploaded to the first one isn't there.
        question.send.computer = computer;
        question.send.uploads.fill(Upload::NotDone);
    }
    question.state.pressed();
    if let Some(opened) = waiting(s, which) {
        opened.exchange.question_again();
        opened.answering = edition;
    }
    question_leaves(s, id);
}

/// Hands the question about ask `id` to the connection, for the press or
/// the wait that let it go. A question with no connection to leave by comes
/// back at once.
pub(super) fn question_leaves(s: &mut App, id: &str) {
    super::unsent::keep_before_it_leaves(s, id);
    let edition = s.data.asks.edition_of(id);
    let route = super::unsent::Route::now(s, id);
    let state = crate::shown::Shown::quiet(&mut s.panes.ask_dialog);
    let Some(question) = state.sent_questions.get_mut(id) else {
        return;
    };
    question.route = route;
    let send = question.send.clone();
    let sent = AskSend {
        ask: id.to_string(),
        edition,
        field: Some(ASKED),
        question: true,
        closes: false,
    };
    #[cfg(test)]
    if let Some(wire) = &mut state.wire {
        let mut send = send;
        if let Some(result) = wire(&sent, &mut send) {
            s.data.ask_replies.push(AskReply { sent, send, result });
        }
        return;
    }
    if !s.send_ask(id, sent.clone(), send.clone()) {
        s.data.ask_replies.push(AskReply {
            sent,
            send,
            result: Err(unsent::no_connection()),
        });
    }
}

/// A press on Dismiss, or its key: two presses, as an option.
pub(super) fn dismiss(s: &mut App, press: Press, tx: &mut Tx) {
    // A computer that can't check the revision shown is sent nothing.
    if let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog
        && dismiss_withheld(s, opened).is_some()
    {
        return;
    }
    let can = can_act(s, tx.window_key());
    let clock = shared_clock::now(s, tx);
    let Some(opened) = waiting(s, tx.window_key()) else {
        return;
    };
    if !answer::counts(press, can) {
        return;
    }
    if answer::readies(opened.readied(clock), Armed::Dismiss) {
        arm(opened, Armed::Dismiss, clock, tx);
        return;
    }
    opened.armed = None;
    let id = opened.id.clone();
    let operation = bound(s, tx.window_key(), answer::dismissing(&id));
    let Some(pressed) = check::Pressed::of(s, tx.window_key(), check::Kind::Dismiss, &[], None)
    else {
        return;
    };
    // The computer dismisses only at the revision this press saw; the
    // unchecked dismissal is never sent, even to a computer too old to
    // check, as it could end a question the agent changed since.
    let revision = pressed.revision();
    check::perform(s, tx, pressed, press, operation, move |s, tx| {
        if s.sample() {
            return leave_sample(s, tx.window_key(), &id);
        }
        let Some(revision) = revision else { return };
        deliver(
            s,
            tx.window_key(),
            &id,
            None,
            Op::CoreAskDismissChecked,
            asks::checked_dismiss_params(&id, revision, now_ms()),
        );
    });
}

/// What each of the form's questions holds now: what is picked, and the
/// words in its field.
fn entered(s: &App, opened: &Opened) -> Vec<answer::Entered> {
    let questions = opened.taken.form.iter().flat_map(|form| &form.questions);
    questions
        .zip(&opened.picks)
        .map(|(question, picked)| {
            let mut entered = picked.clone();
            if let (Some(name), Some(text)) = (field_name(question), entered.typed_mut()) {
                *text = s.panes.ask_dialog.written(&opened.id, &name);
            }
            entered
        })
        .collect()
}

/// Sends the form's answers for the revision shown, if every question can
/// be sent as it stands; else marks those that can't, with why.
pub(super) fn send_form(s: &mut App, press: Press, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let can = can_act(s, which);
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return;
    };
    let Some(revision) = opened.taken.form.as_ref().map(|form| form.revision) else {
        return;
    };
    if opened.closed.is_some() || !answer::counts(press, can) {
        return;
    }
    // Each question starts with the answer that the agent asking it
    // recommends, which the person sends only once they had it in sight.
    if super::form_sight::reads_on(s, tx) {
        return;
    }
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return;
    };
    let id = opened.id.clone();
    let kept = answer::kept_answers(s.panes.ask_dialog.kept_send(&id, ANSWER));
    let from_fields = kept.is_none();
    // The words in the form's fields, as their shared drafts know them.
    let fields = form_fields(opened);
    let answers = match kept
        .map(Ok)
        .unwrap_or_else(|| answer::form_answers(opened.taken.form.as_ref(), &entered(s, opened)))
    {
        Ok(answers) => answers,
        Err(wrong) => {
            if let Some(opened) = waiting(s, which) {
                opened.exchange.form_refused(wrong);
            }
            return;
        }
    };
    // Words from the fields go only as this window showed them.
    if from_fields && !super::showed_fields(s, which, &id, &fields) {
        return;
    }
    if !photos_ready(s, &id, ANSWER, tx) {
        return;
    }
    let which = tx.window_key();
    let notes = with_notes::Plan::of(s, which);
    let operation = notes.operation(answer::answering_form(&id, &answers));
    let operation = bound(s, which, operation);
    let fields = if from_fields { fields } else { Vec::new() };
    let Some(pressed) = check::Pressed::of(s, which, check::Kind::Form, &fields, None) else {
        return;
    };
    check::perform(s, tx, pressed, press, operation, move |s, tx| {
        let which = tx.window_key();
        if s.sample() {
            return leave_sample(s, which, &id);
        }
        let params = asks::form_params(&id, &answers, revision, now_ms());
        if notes.goes() {
            return with_notes::start(s, tx, &id, notes, params);
        }
        deliver(s, which, &id, Some(ANSWER), Op::CoreAskAnswer, params);
    });
}

/// The names of the open form's fields, whose words its answers carry.
pub(super) fn form_fields(opened: &Opened) -> Vec<String> {
    opened
        .taken
        .form
        .iter()
        .flat_map(|form| &form.questions)
        .filter_map(super::field_name)
        .collect()
}

/// Picks or toggles option `option` of form question `index`. A pick
/// sends nothing.
pub(super) fn choose(s: &mut App, which: impl Which, index: usize, option: usize) {
    let Some(opened) = waiting(s, which) else {
        return;
    };
    let Some(question) = opened
        .taken
        .form
        .as_ref()
        .and_then(|form| form.questions.get(index))
        .cloned()
    else {
        return;
    };
    let id = match &question.kind {
        QuestionKind::Single(options) | QuestionKind::Multi(options) => {
            options.get(option).map(|choice| choice.id.clone())
        }
        _ => None,
    };
    let Some(id) = id else { return };
    if !opened
        .picks
        .get_mut(index)
        .is_some_and(|picked| picked.choose(id))
    {
        return;
    }
    answered(opened, &question.id);
    opened.reached.question = index;
    opened.reached.option = option;
    let ask = opened.id.clone();
    // A send of the form waiting for the computer check was pressed with
    // other picks, even if they are picked again later.
    s.panes.ask_dialog.edited(&ask, ANSWER);
    keep_form(s, which);
}

/// Picks the own words of form question `index`, a single choice, and
/// moves into their field; for a multiple choice, only moves there.
pub(super) fn choose_own(s: &mut App, index: usize, tx: &mut Tx) {
    let Some(opened) = waiting(s, tx.window_key()) else {
        return;
    };
    let Some(question) = opened
        .taken
        .form
        .as_ref()
        .and_then(|form| form.questions.get(index))
        .cloned()
    else {
        return;
    };
    if !opened
        .picks
        .get_mut(index)
        .is_some_and(|picked| picked.choose_own())
    {
        return;
    }
    answered(opened, &question.id);
    opened.reached.question = index;
    opened.reached.option = match &question.kind {
        QuestionKind::Single(options) | QuestionKind::Multi(options) => options.len(),
        _ => 0,
    };
    let ask = opened.id.clone();
    s.panes.ask_dialog.edited(&ask, ANSWER);
    crate::ui::focus(tx, super::parts::form_field(index));
    keep_form(s, tx.window_key());
}

/// The words in form question `index`'s field changed: own words pick
/// themselves for a single choice, and the question is no longer marked.
pub(super) fn typed(s: &mut App, which: impl Which, index: usize) {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return;
    };
    let Some(question) = opened
        .taken
        .form
        .as_ref()
        .and_then(|form| form.questions.get(index))
        .cloned()
    else {
        return;
    };
    let words = field_name(&question)
        .map(|name| s.panes.ask_dialog.written(&opened.id, &name))
        .unwrap_or_default();
    let Some(opened) = waiting(s, which) else {
        return;
    };
    if let Some(picked) = opened.picks.get_mut(index) {
        picked.typed_own(!words.trim().is_empty());
    }
    answered(opened, &question.id);
    keep_form(s, which);
}

/// Keeps what the open form's fields hold besides their words (the options
/// picked, a suggestion cleared), so the ask opens again as the person left
/// it: after the dialog was closed, and after the app was. Called after
/// every change to a pick or to a field's words. The record is one more
/// draft of the ask, not part of the text offered for copying.
pub(super) fn keep_form(s: &mut App, which: impl Which) {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return;
    };
    let id = opened.id.clone();
    keep_form_of(s, which, &id);
}

/// [`keep_form`] for the ask `id`, also under another dialog.
fn keep_form_of(s: &mut App, which: impl Which, id: &str) {
    let Some(opened) = sender::in_window(&s.windows, which, id) else {
        return;
    };
    if opened.closed.is_some() {
        return;
    }
    let Some(form) = &opened.taken.form else {
        return;
    };
    let state = &s.panes.ask_dialog;
    let record = answer::kept_form::record(form, &opened.picks, |question| {
        field_name(question)
            .map(|name| state.written(&opened.id, &name))
            .unwrap_or_default()
    })
    .unwrap_or_default();
    let key = alfonso_core::drafts::ask_key(&opened.id, answer::kept_form::FIELD);
    // Looked at first: setting a draft is a write, also of the same words.
    let held = s.drafts.get(&key).map_or("", |draft| draft.text.as_str());
    if held != record {
        s.drafts.set_text(&key, record);
    }
}

/// The person answered form question `id`: neither its mark nor the note
/// that the agent changed it stays.
fn answered(opened: &mut Opened, id: &str) {
    opened.exchange.answered(id);
    if let Some((_, ids)) = opened.changed.get_mut() {
        ids.remove(id);
    }
}

/// Lets go of the send kept for `field` of ask `id`, which then never goes
/// again, and gives it.
fn release_kept(s: &mut App, id: &str, field: &'static str) -> Option<PhotoSend> {
    let state = &mut s.panes.ask_dialog;
    let kept = state.kept.get_mut(&(id.to_owned(), field.to_owned()))?;
    let frozen = kept.send.take()?;
    kept.uploads.clear();
    state.edited(id, field);
    Some(frozen)
}

/// Edits the send kept for `field` instead of sending it again: its words
/// go back into their fields, and the dialog goes on saying it may still
/// have arrived.
pub(super) fn edit_instead(s: &mut App, field: &'static str, tx: &mut Tx) {
    if !can_act(s, tx.window_key()) {
        return;
    }
    let Some(id) = waiting(s, tx.window_key()).map(|opened| opened.id.clone()) else {
        return;
    };
    let Some(frozen) = release_kept(s, &id, field) else {
        return;
    };
    if let Some(text) = answer::kept_answer(Some(&frozen)).map(str::to_owned) {
        super::replace_field(s, &id, field, &text);
    }
    let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(tx.window_key()).dialog else {
        return;
    };
    if field == ANSWER
        && let Some(answers) = answer::kept_answers(Some(&frozen))
        && let Some(form) = &opened.taken.form
    {
        for (question, picked) in form.questions.iter().zip(&mut opened.picks) {
            let Some(value) = answers.get(&question.id) else {
                continue;
            };
            let Some(back) = picked.from_kept(value) else {
                continue;
            };
            if let (Some(name), Some(words)) = (field_name(question), back.typed()) {
                s.panes
                    .ask_dialog
                    .replace_field(&mut s.drafts, &id, &name, words);
            }
            *picked = back;
        }
    }
    opened.exchange.editing_kept();
    crate::ui::focus(tx, SURFACE);
    keep_form(s, tx.window_key());
}

/// Takes ask `id` off the sample's list, as an answered ask leaves every
/// list, and closes the dialog: the design sample sends nothing.
pub(super) fn leave_sample(s: &mut App, which: impl Which, id: &str) {
    s.model.asks.retain(|ask| ask.id != id);
    s.panes.ask_dialog.forget(&mut s.drafts, id);
    s.close_dialog(which);
}

/// Sends `params` as `op`, an answer to ask `id` or its dismissal, kept under
/// `field` when no answer comes back (a dismissal isn't), and shows it on
/// its way. One send for an ask at a time: the dialog can't act until its
/// reply lands.
fn deliver(
    s: &mut App,
    which: impl Which,
    id: &str,
    field: Option<&'static str>,
    op: Op,
    params: serde_json::Value,
) {
    let edition = s.data.asks.edition_of(id);
    let Some(send) = prepared(s, which, id, field, op, params) else {
        return;
    };
    let Some(opened) = waiting(s, which) else {
        return;
    };
    opened.exchange.start(true);
    opened.answering = edition;
    *opened.changed.get_mut() = None;
    after_closing::leaves(s, id, edition);
    hand_over(s, id, edition, field, send);
}

/// `params` as the request [`deliver`] sends: to the computer the window's
/// dialog answers on, with the photos in `field`, or the send kept there in
/// its place. None when the window doesn't show a waiting ask.
fn prepared(
    s: &mut App,
    which: impl Which,
    id: &str,
    field: Option<&'static str>,
    op: Op,
    params: serde_json::Value,
) -> Option<PhotoSend> {
    let computer = waiting(s, which)?
        .write_at
        .as_ref()
        .and_then(|at| at.place.fingerprint())
        .map(str::to_owned);
    let mut send = match field {
        Some(field) => {
            let kept = s
                .panes
                .ask_dialog
                .kept
                .get(&(id.to_string(), field.to_string()));
            if let Some(kept) = kept {
                let uploads = if kept.upload_computer == computer {
                    &kept.uploads[..]
                } else {
                    &[]
                };
                answer::ask_request(kept.send.as_ref(), &kept.staged, uploads, op, params)
            } else {
                PhotoSend::new(op, params, Vec::new())
            }
        }
        None => PhotoSend::new(op, params, Vec::new()),
    };
    send.computer = computer;
    Some(send)
}

/// Hands an answer or a dismissal of ask `id` to the connection. One that
/// finds none comes back at once.
fn hand_over(
    s: &mut App,
    id: &str,
    edition: Option<u64>,
    field: Option<&'static str>,
    send: PhotoSend,
) {
    let sent = AskSend {
        ask: id.to_string(),
        edition,
        field,
        question: false,
        closes: true,
    };
    #[cfg(test)]
    if let Some(wire) = &mut s.panes.ask_dialog.wire {
        let mut send = send;
        if let Some(result) = wire(&sent, &mut send) {
            s.data.ask_replies.push(AskReply { sent, send, result });
        }
        return;
    }
    if !s.send_ask(id, sent.clone(), send.clone()) {
        let reason = if field.is_some() {
            answer::NO_LINK_KEPT
        } else {
            answer::NO_LINK
        };
        s.data.ask_replies.push(AskReply {
            sent,
            send,
            result: Err(Refused::new(reason)),
        });
    }
}

/// The ask dialog's part of the app's poll, at the start of every frame:
/// lands what came back from sends, lets a readied option's time run out,
/// and takes an agent's edit of the open ask. Returns whether anything
/// changed to draw.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let mut changed = crate::approvals_under_way::poll(s);
    if crate::source::approval_key::recovery_transfer::follows(s) {
        let open: Vec<_> = s
            .windows
            .ids()
            .into_iter()
            .filter_map(|which| {
                let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
                    return None;
                };
                Some(opened.id.clone())
            })
            .collect();
        crate::source::approval_key::recovery_transfer::follow(s, &open);
    }
    // Whether each paired computer listing a question offers the checked
    // Dismiss, observed only while it lists one.
    if let Some(live) = s.live.as_ref() {
        changed |= live.observe_dismiss_offers(&mut s.data);
    }
    // Each queue is looked at through a shared borrow before it is taken: a
    // mutable borrow is a write, and builds again every pane that reads it.
    #[cfg(test)]
    if !s.panes.ask_dialog.vault_calls.is_empty() {
        use std::task::{Context, Poll, Waker};
        let mut context = Context::from_waker(Waker::noop());
        s.panes
            .ask_dialog
            .vault_calls
            .retain_mut(|call| match call.as_mut().poll(&mut context) {
                Poll::Ready(reply) => {
                    s.data.vault_replies.push(reply);
                    false
                }
                Poll::Pending => true,
            });
    }
    // Each reply goes back to the window holding its ask, whichever window
    // polls: none of them moves the keyboard.
    let here = s.windows.id_of(tx.window_key());
    // First, so an answer with no link to leave by lands in this frame.
    changed |= with_notes::poll(s, here, tx);
    changed |= land_replies(s, here);
    changed |= poll_own_answer_feedback(s, here, tx);
    changed |= super::unsent::poll(s, here, tx);
    changed |= super::keep::poll(s, here, tx);
    changed |= super::settings_card::poll(s);
    changed |= super::lasting::poll(s);
    if !s.data.approval_replies.is_empty() {
        for reply in std::mem::take(&mut *s.data.approval_replies) {
            let window = holder_or(s, reply.request.id(), here);
            land_approval(s, window, reply);
            changed = true;
        }
    }
    for window in s.windows.ids() {
        changed |= observed_approval(s, window);
    }
    if !s.data.approval_rechecks.is_empty() {
        for reply in std::mem::take(&mut *s.data.approval_rechecks) {
            land_recheck(s, reply);
        }
        changed = true;
    }
    changed |= poll_approval_choice_feedback(s, here, tx);
    if !s.data.vault_replies.is_empty() {
        for reply in std::mem::take(&mut *s.data.vault_replies) {
            match reply {
                VaultReply::Fleet(reply) => fleet::returned(s, here, reply),
                VaultReply::PairedFleet(reply) => paired_fleet_returned(s, reply),
                VaultReply::Status {
                    serial,
                    body,
                    connected,
                } => {
                    vault_status::landed(s, serial, body.as_deref(), connected);
                }
                reply => land_vault(s, here, reply),
            }
            changed = true;
        }
    }
    changed |= poll_vault_retry_feedback(s, here, tx);
    changed |= vault_status::poll(s);
    // After the replies: a refusal that landed now has its mark, and only
    // a delivery received after it can show its filing again.
    changed |= paired_fleet_observed(s);
    // The kept approval answers are bookkeeping no draw reads: only the
    // answer handlers look them up, each for its card's current round, and
    // this drops only answers for cards no longer pending or past rounds.
    // Core keeps the answers private, so there is no way to look first.
    crate::shown::Shown::quiet(&mut s.panes.ask_dialog)
        .approval_requests
        .retain_pending(&s.data.approvals.cards);
    // A card held back that changed since already offers Allow again (its
    // record no longer matches it), so forgetting the record changes
    // nothing drawn.
    crate::shown::Shown::quiet(&mut s.panes.ask_dialog)
        .held_back
        .retain_pending(&s.data.approvals.cards);
    if !matches!(
        &*s.windows.get(tx.window_key()).dialog,
        Some(Dialog::Ask(_))
    ) {
        return changed;
    }
    // Before the keyboard is taken from a box that goes with its question.
    changed |= closed_draft::settle(s, here);
    // Whether anything below would change the open ask, decided through a
    // shared borrow: borrowing the dialog mutably on every frame it is open
    // is a write, and builds again every pane that reads the dialog.
    let clock = shared_clock::now(s, tx);
    let settled = {
        let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog else {
            return changed;
        };
        // A dialog that came readied from another window has no wake here yet.
        if let Some((_, until)) = opened.armed.filter(|_| opened.readied(clock).is_some()) {
            wake_unready(until, clock, tx);
        }
        let expired = opened.armed.is_some() && opened.readied(clock).is_none()
            || stale_arm(s, opened)
            || opened.taken.vault.as_ref().is_some_and(|vault| {
                vault.kind == alfonso_core::vault_view::VaultKind::SecretUse
                    && vault.items.iter().any(|item| {
                        item.expires_at <= opened.card_now(s)
                            && opened.vault.included.contains(&item.request_id)
                    })
            });
        if opened.closed.is_some() {
            !expired
        } else if let Some(now) = s.model.asks.iter().find(|ask| ask.id == opened.id) {
            if opened.exchange.over.is_some()
                && tx.focus_within(QUESTION)
                && !closed_draft::keeps(opened, closed_draft::Slot::Question)
            {
                crate::ui::focus(tx, SURFACE);
            }
            let round = s
                .data
                .approvals
                .cards
                .get(&opened.id)
                .map(|card| card.round);
            let digest = s
                .data
                .approvals
                .cards
                .get(&opened.id)
                .and_then(|card| card.picks.as_ref()?.as_ref().ok())
                .map(|picks| picks.digest.as_str());
            !expired
                && !(now.kind == AskKind::Approval
                    && (opened.approval_round != round || opened.card_picks.digest() != digest))
                && received_question(opened, &now.thread, is_recorded(s, &opened.id)).is_none()
                && !super::asks_anew(s, &opened.taken, now)
                && opened.taken.secret == now.secret
        } else {
            false
        }
    };
    if settled {
        return changed;
    }
    let stale = matches!(&*s.windows.get(tx.window_key()).dialog, Some(Dialog::Ask(opened)) if stale_arm(s, opened));
    let anew = matches!(&*s.windows.get(tx.window_key()).dialog, Some(Dialog::Ask(opened))
        if s.model.asks.iter().find(|ask| ask.id == opened.id)
            .is_some_and(|now| super::asks_anew(s, &opened.taken, now)));
    // Whether its question stands above the box, not recorded, and whether
    // a try of it is on its way.
    let (above, trying) = match &*s.windows.get(tx.window_key()).dialog {
        Some(Dialog::Ask(opened)) => {
            let question = s.panes.ask_dialog.sent_questions.get(&opened.id);
            (
                question.is_some(),
                question.is_some_and(|question| question.state.trying()),
            )
        }
        _ => (false, false),
    };
    let card_time = card_now(s, tx.window_key());
    let (ended, recovering_vault) = match &*s.windows.get(tx.window_key()).dialog {
        Some(Dialog::Ask(opened)) => (
            super::left_words(s, opened),
            vault_status::held(s, opened).is_some(),
        ),
        _ => return changed,
    };
    let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(tx.window_key()).dialog else {
        return changed;
    };
    // The card may have left the list before the vault reply was lost. Its
    // status read now owns the explanation, and the watch may list it again.
    if recovering_vault && opened.exchange.over.as_deref() == Some(super::rules::NO_LONGER_WAITING)
    {
        opened.exchange.over = None;
        changed = true;
    }
    if stale || (opened.armed.is_some() && opened.readied(clock).is_none()) {
        opened.armed = None;
        changed = true;
    }
    if let Some(vault) = &opened.taken.vault {
        let count = opened.vault.included.len();
        opened.vault.expire(vault, card_time);
        changed |= count != opened.vault.included.len();
    }
    if opened.closed.is_some() {
        return changed;
    }
    let now = s.model.asks.iter().find(|ask| ask.id == opened.id);
    if (now.is_none() || opened.exchange.over.is_some())
        && tx.focus_within(QUESTION)
        && !closed_draft::keeps(opened, closed_draft::Slot::Question)
    {
        crate::ui::focus(tx, SURFACE);
    }
    let Some(now) = now else {
        if s.data.question_move_pending(&opened.id) || opened.keep.sending {
            return changed;
        }
        // Withdrawn a moment ago: a newer card may still take its place.
        if opened.change.waits() {
            return changed;
        }
        // Its own answer is on its way, and the reply says how the card ended.
        if s.data.approval_keys.answer_under_way(&opened.id) {
            return changed;
        }
        // It left every list: answered or ended elsewhere.
        changed |= opened.secret.take().is_some();
        // The answer to a question on its way settles whether its words
        // stay in the drafts.
        if !trying && !recovering_vault && opened.exchange.left_lists(ended) {
            if above {
                opened.take_bubble_away();
            }
            let id = opened.id.clone();
            if alfonso_core::panes::ask_dialog::closed_draft::keeps(&opened.taken) {
                closed_draft::close(s, &id);
            } else if opened.taken.kind == AskKind::Ask && !opened.is_proposal() {
                s.panes.ask_dialog.release(&id);
            } else {
                s.panes.ask_dialog.forget(&mut s.drafts, &id);
            }
            changed = true;
        }
        return changed;
    };
    if now.kind == AskKind::Approval {
        let round = s
            .data
            .approvals
            .cards
            .get(&opened.id)
            .map(|card| card.round);
        if opened.approval_round != round {
            opened.approval_round = round;
            opened.change.answer = Default::default();
            opened.armed = None;
            opened.secret = super::secret_editor(now);
            if opened.taken.secret.is_some()
                || now.secret.is_some()
                || opened.taken.vault.is_some()
                || now.vault.is_some()
            {
                opened.vault = grants::VaultChoices::at(now, card_time);
                opened.exchange = Default::default();
                opened.approval_sending = None;
                opened.approval_recheck = None;
            }
            changed = true;
        }
        // Lists that changed keep the picks they still offer, and a
        // readied Allow made on the old ones is readied no more.
        let picks = s
            .data
            .approvals
            .cards
            .get(&opened.id)
            .and_then(|card| card.picks.as_ref()?.as_ref().ok());
        if opened.card_picks.digest() != picks.map(|picks| picks.digest.as_str()) {
            opened.card_picks.take(picks);
            opened.armed = None;
            signs_follow(opened);
            changed = true;
        }
    }
    // The question on its way is in the thread now.
    changed |= settle_pending(opened, &now.thread, !above);
    if anew || opened.taken.secret != now.secret {
        let id = opened.id.clone();
        take_current(s, tx.window_key(), &id);
        changed = true;
    }
    changed
}

fn poll_own_answer_feedback(s: &mut App, window: WindowId, tx: &mut Tx) -> bool {
    let now = crate::gate::now(s);
    let Some(Dialog::Ask(opened)) = &*s.windows.get(window).dialog else {
        Waiting::Ready.wake(now, OWN_ANSWER_WAKE, tx);
        return false;
    };
    let Some(feedback) = &opened.own_answer_feedback else {
        Waiting::Ready.wake(now, OWN_ANSWER_WAKE, tx);
        return false;
    };
    let previous = feedback.wait;
    let next = if opened.exchange.sending || matches!(previous, Waiting::Finishing { .. }) {
        previous.advance(now)
    } else {
        let kept = answer::kept_answer(s.panes.ask_dialog.kept_send(&opened.id, ANSWER)).is_some();
        let same_button =
            opened.closed.is_none() && opened.exchange.over.is_none() && kept == feedback.kept;
        previous.answered(
            now,
            opened.exchange.failure == feedback.failure,
            same_button,
        )
    };
    next.wake(now, OWN_ANSWER_WAKE, tx);
    if next == previous {
        return false;
    }
    if let Some(opened) = waiting(s, window) {
        if next.busy() {
            opened.own_answer_feedback.as_mut().unwrap().wait = next;
        } else {
            opened.own_answer_feedback = None;
        }
    }
    true
}

fn poll_approval_choice_feedback(s: &mut App, window: WindowId, tx: &mut Tx) -> bool {
    let now = crate::gate::now(s);
    let held = match &*s.windows.get(window).dialog {
        Some(Dialog::Ask(opened)) => opened
            .approval_choice_feedback
            .map(|(wait, readied)| (wait, readied, opened.exchange.sending)),
        _ => None,
    };
    let Some((previous, readied, sending)) = held else {
        Waiting::Ready.wake(now, APPROVAL_CHOICE_WAKE, tx);
        return false;
    };
    let next = if sending {
        previous.advance(now)
    } else {
        Waiting::Ready
    };
    next.wake(now, APPROVAL_CHOICE_WAKE, tx);
    if next == previous {
        return false;
    }
    if let Some(opened) = waiting(s, window) {
        opened.approval_choice_feedback = next.busy().then_some((next, readied));
    }
    true
}

fn poll_vault_retry_feedback(s: &mut App, window: WindowId, tx: &mut Tx) -> bool {
    let now = crate::gate::now(s);
    let (old, sending) = match &*s.windows.get(window).dialog {
        Some(Dialog::Ask(opened)) => (opened.vault_retry_wait, opened.exchange.sending),
        _ => (Waiting::Ready, false),
    };
    let next = if sending {
        old.advance(now)
    } else {
        Waiting::Ready
    };
    next.wake(now, VAULT_RETRY_WAKE, tx);
    if next == old {
        return false;
    }
    if let Some(opened) = waiting(s, window) {
        opened.vault_retry_wait = next;
    }
    true
}

/// A spending card's exact terms, including the price before rounding,
/// aren't all in the question or its option labels. Compare the card the
/// dialog drew with the one that would receive the answer.
fn spending_changed(s: &App, opened: &Opened) -> bool {
    if opened.taken.kind != AskKind::Approval {
        return false;
    }
    let drawn = opened.approval_card.borrow();
    let current = s.data.approvals.cards.get(&opened.id);
    (drawn
        .as_ref()
        .is_some_and(|card| card.spend_scope.is_some())
        || current.is_some_and(|card| card.spend_scope.is_some()))
        && drawn.as_ref() != current
}

fn stale_arm(s: &App, opened: &Opened) -> bool {
    if opened.armed.is_none() {
        return false;
    }
    grant_held(s, opened)
        || spending_changed(s, opened)
        || opened.armed_epoch.is_some_and(|epoch| {
            Some(epoch) != s.data.page_epoch() || opened.reach(s) != super::relink::Reach::Ready
        })
        || super::lasting::stale_arm(s, opened)
}

/// Settles the sent round and lands a reply in the open card. A refusal
/// that ended the card keeps the dialog open to show why it is over.
fn land_approval(s: &mut App, which: impl Which, reply: ApprovalReply) {
    let ApprovalReply { request, result } = reply;
    let id = request.id();
    // A reply can confirm the old answer while the dialog shows a newer
    // request. The receipt is for the press; it does not close that request.
    let taken = matches!(
        &result,
        AnswerDelivery::Settled(alfonso_core::wire::consent::Answered::Taken)
    );
    if taken {
        speak_accepted(s, id, request.round());
    }
    super::settings_card::answered(s, &request, taken);
    if request.checks_command()
        && s.panes
            .ask_dialog
            .command_checks
            .get(id)
            .is_some_and(|check| check.round == request.round())
    {
        s.panes.ask_dialog.command_checks.remove(id);
    }
    // The old answer must not act on the replacement or on its computer's
    // presence request, even if the round number was reused.
    if !super::settings_card::accepts_reply(s, which, &request) || grant_card(s, which, id) {
        feedback::finish_answer(s, id, request.round(), |label| match &result {
            AnswerDelivery::Settled(alfonso_core::wire::consent::Answered::Taken) => {
                feedback::answered(label)
            }
            AnswerDelivery::Settled(alfonso_core::wire::consent::Answered::Closed(reason))
            | AnswerDelivery::NotTaken(reason) => feedback::answer_refused(reason),
            AnswerDelivery::Uncertain(_) => feedback::ANSWER_UNKNOWN.into(),
            _ => approval::sheet::NOT_ANSWERED.into(),
        });
        return;
    }
    let for_newer_round = s.data.approvals.cards.get(id).is_some_and(|card| {
        card.round != request.round() || (request.is_command() && !request.matches_command(card))
    });
    if let Some(computer) = s.data.approvals.computer_of(id).map(str::to_owned)
        && approval::needs_proof_there(&result)
        && !for_newer_round
        // The signature was the proof. Without it the card stays as it is,
        // and another press signs again.
        && !request.is_lasting()
    {
        return withhold_allow(s, which, &request, &computer);
    }
    // A final answer from the card's computer: the presence request its
    // press waited for won't come now. An answer whose result couldn't be
    // read isn't final: that computer may have taken it and may still ask,
    // so the press lets no request through but still counts until a read
    // of the card settles it. One that needs the person there means that
    // computer asks for them now, so the press on that round still waits.
    // Presses on other cards, rounds and changes keep their own waits.
    let paired = s.data.approvals.computer_of(id).map(str::to_owned);
    match (&result, &paired) {
        (delivery, _) if approval::needs_proof_there(delivery) => {}
        (AnswerDelivery::Uncertain(_), computer) => {
            crate::source::approval_key::presence_ui::card_uncertain(
                s,
                computer.as_deref(),
                id,
                request.round(),
            );
        }
        (_, Some(computer)) => {
            crate::source::approval_key::presence_ui::card_answered(
                s,
                computer,
                id,
                request.round(),
            );
        }
        // This computer's own card, or one no paired list holds now: a
        // press on it ends when its list says so, or with its pairing.
        (_, None) => {}
    }
    match result {
        AnswerDelivery::CommandNotHere if request.is_command() => {
            feedback::finish_answer(s, id, request.round(), |_| {
                approval::sheet::NOT_ANSWERED.into()
            });
            s.panes
                .ask_dialog
                .approval_requests
                .remove(id, request.round());
            if let Some(opened) = sending(s, which, id) {
                opened.sandbox_may_allow = false;
                opened.change.answer = Default::default();
                opened.approval_sending = None;
                opened.exchange.sending = false;
            }
        }
        AnswerDelivery::CommandCheckRefused if request.is_command() => apply_approval_outcome(
            s,
            which,
            id,
            request.round(),
            if for_newer_round {
                not_answered()
            } else {
                approval::outcome(Err(sandbox::DID_NOT_CONFIRM.into()))
            },
            for_newer_round,
            false,
        ),
        AnswerDelivery::CommandChanged(card) if request.is_command() => {
            if !for_newer_round && s.data.approvals.cards.contains_key(id) {
                if card.state == "pending" {
                    s.data.approvals.refresh(paired.as_deref(), card);
                } else {
                    if let Some(opened) = sending(s, which, id) {
                        *opened.approval_card.get_mut() = Some(*card);
                    }
                    apply_approval_outcome(
                        s,
                        which,
                        id,
                        request.round(),
                        ended_while_checking(),
                        false,
                        false,
                    );
                    return;
                }
            }
            apply_approval_outcome(
                s,
                which,
                id,
                request.round(),
                not_answered(),
                for_newer_round,
                false,
            );
        }
        AnswerDelivery::CommandNotHere
        | AnswerDelivery::CommandChanged(_)
        | AnswerDelivery::CommandCheckRefused => {}
        AnswerDelivery::Settled(_) if request.is_command() && for_newer_round => {
            apply_approval_outcome(s, which, id, request.round(), not_answered(), true, false);
        }
        AnswerDelivery::Settled(answered) => apply_approval_outcome(
            s,
            which,
            id,
            request.round(),
            approval::outcome(Ok(answered)),
            for_newer_round,
            false,
        ),
        AnswerDelivery::NotTaken(reason) => {
            alfonso_core::log_line!("approval answer not taken: {reason}");
            // Approvals refuses an Allow of a card with a temporary preview
            // as changed when the text it carried isn't the one the card
            // waits on now: the text is read afresh for another press.
            if reason == alfonso_core::wire::consent::PICKS_CHANGED
                && !for_newer_round
                && s.data
                    .approvals
                    .cards
                    .get(id)
                    .is_some_and(|card| card.transient_preview.is_some() && card.picks.is_none())
            {
                super::preview::refused_as_changed(s, which, id);
            }
            // Only the check is enough on it now: the card says so.
            let wants = (request.is_lasting()
                && !for_newer_round
                && reason == alfonso_core::wire::consent::PRESENCE_REQUIRED)
                .then(|| super::lasting::wants_check(s, id, request.round()))
                .flatten();
            let outcome = wants.map_or_else(not_answered, |words| approval::Outcome {
                settled: false,
                dialog: Err(Refused::new(words)),
            });
            apply_approval_outcome(
                s,
                which,
                id,
                request.round(),
                outcome,
                for_newer_round,
                false,
            );
        }
        AnswerDelivery::Uncertain(reason) => {
            alfonso_core::log_line!("approval answer unconfirmed: {reason}");
            uncertain(s, id, request.round());
            if !for_newer_round {
                recheck_approval(s, which, id, request.round());
            } else if sender::in_window(&s.windows, which, id)
                .and_then(|opened| opened.approval_sending)
                .is_some_and(|(_, round)| round == request.round())
            {
                // The current card already has a newer round. Don't read the
                // old one or clear a newer answer's sending row.
                apply_approval_outcome(s, which, id, request.round(), not_answered(), true, false);
            }
        }
    }
}

fn not_answered() -> approval::Outcome {
    approval::Outcome {
        settled: false,
        dialog: Err(Refused::new(approval::sheet::NOT_ANSWERED)),
    }
}

/// Paired computer `computer` refused to let this app allow its card, for
/// want of proof only the person's phone or that computer can give. The
/// card stays and can still be declined; Allow stays off on it until the
/// card changes, and the card says where it can be allowed. Nothing is sent
/// again by itself.
fn withhold_allow(s: &mut App, which: impl Which, request: &AnswerRequest, computer: &str) {
    alfonso_core::log_line!("approval answer needs the person's check on {computer}");
    let id = request.id();
    if request.is_command() {
        s.panes
            .ask_dialog
            .approval_requests
            .remove(id, request.round());
    }
    if let Some(card) = s.data.approvals.cards.get(id).cloned() {
        s.panes.ask_dialog.held_back.hold(card);
    }
    // Once this computer is set up there, that computer asks it for the
    // person's presence instead, and the card says so while it waits.
    let name = s.data.approval_computer_name(computer);
    let line = if s
        .data
        .approval_keys
        .registration
        .presence_binding(computer)
        .is_some()
    {
        let keys = &s.data.approval_keys;
        let here = crate::dialog::presence::local_name(s);
        let view = keys.view(computer);
        alfonso_core::panes::approval_key::card(
            &view.facts(&name, &here, keys.system),
            alfonso_core::panes::approval_key::CardStage::Waiting,
            true,
        )
        .notice
        .map_or_else(|| approval::approve_elsewhere(&name), |(words, _)| words)
    } else {
        approval::approve_elsewhere(&name)
    };
    apply_approval_outcome(
        s,
        which,
        id,
        request.round(),
        approval::Outcome {
            settled: false,
            dialog: Err(Refused::new(line)),
        },
        false,
        false,
    );
}

fn recheck_approval(s: &mut App, which: impl Which, id: &str, round: u64) {
    recheck(s, which, id, round, false);
}

/// Reads the card again after the vault found it changed during the
/// computer's check (`approval_stale`), before Approve can be pressed again.
fn recheck_after_stale(s: &mut App, which: impl Which, id: &str, round: u64) {
    recheck(s, which, id, round, true);
}

fn recheck(s: &mut App, which: impl Which, id: &str, round: u64, stale: bool) {
    if !sender::in_window(&s.windows, which, id).is_some_and(|opened| {
        opened.approval_round == Some(round) && opened.approval_recheck.is_none()
    }) {
        return;
    }
    if !s.data.approvals.cards.contains_key(id) {
        apply_approval_outcome(s, which, id, round, ended_while_checking(), false, false);
        return;
    }
    s.panes.ask_dialog.next_approval_recheck += 1;
    let serial = s.panes.ask_dialog.next_approval_recheck;
    let observed = s.data.approvals.observed.get(id).copied();
    if let Some(opened) = sending(s, which, id) {
        opened.approval_sending = None;
        opened.approval_recheck = Some(Recheck {
            serial,
            round,
            observed,
            stale,
        });
    }
    #[cfg(test)]
    if let Some(read) = &mut s.panes.ask_dialog.approval_read {
        read(id, serial);
        return;
    }
    let sent = match s.live.as_ref() {
        Some(live) => live.recheck_approval(&mut s.data, id.into(), serial),
        None => false,
    };
    if !sent {
        land_recheck(
            s,
            ApprovalRecheck {
                serial,
                result: Err(crate::source::no_notice_link()),
            },
        );
    }
}

/// The card was read again after the vault found it changed: what it says
/// now is shown, with the vault's words, and Approve takes a press again.
fn read_again_after_stale() -> approval::Outcome {
    approval::Outcome {
        settled: false,
        dialog: Err(Refused::new(alfonso_core::wire::vault_answer::STALE)),
    }
}

fn ended_while_checking() -> approval::Outcome {
    approval::outcome(Ok(alfonso_core::wire::consent::Answered::Closed(
        super::rules::NO_LONGER_WAITING.into(),
    )))
}

fn observed_approval(s: &mut App, which: impl Which) -> bool {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return false;
    };
    let Some(check) = &opened.approval_recheck else {
        return false;
    };
    if grant_held(s, opened) {
        return false;
    }
    let id = opened.id.clone();
    let round = check.round;
    let stale = check.stale;
    let observed = check.observed;
    if super::settings_card::discard_replaced(s, which, &id) {
        return true;
    }
    let card = s.data.approvals.cards.get(&id);
    let outcome = if card.is_none() {
        ended_while_checking()
    } else if s.data.approvals.observed.get(&id).copied() != observed {
        if stale {
            read_again_after_stale()
        } else {
            not_answered()
        }
    } else {
        return false;
    };
    apply_approval_outcome(s, which, &id, round, outcome, false, false);
    true
}

fn land_recheck(s: &mut App, reply: ApprovalRecheck) {
    let asked = |opened: &Opened| {
        let check = opened.approval_recheck.as_ref();
        check.is_some_and(|check| check.serial == reply.serial)
    };
    let Some((which, opened)) = sender::find(s, asked) else {
        return;
    };
    let Some(check) = &opened.approval_recheck else {
        return;
    };
    if grant_held(s, opened) {
        return;
    }
    let id = opened.id.clone();
    let round = check.round;
    let stale = check.stale;
    let computer = opened.write_at.as_ref();
    let computer = computer.and_then(|at| at.place.fingerprint().map(str::to_owned));
    let outcome = match reply.result {
        Ok(Some(card)) if card.state == "pending" => {
            if card.round >= round {
                s.data
                    .approvals
                    .refresh(computer.as_deref(), Box::new(card));
            }
            if stale {
                read_again_after_stale()
            } else {
                not_answered()
            }
        }
        Ok(_) => {
            // Read in full, the card is no longer waiting there: the press
            // on this round waits for no presence request now.
            if let Some(computer) = s.data.approvals.computer_of(&id).map(str::to_owned) {
                crate::source::approval_key::presence_ui::card_answered(s, &computer, &id, round);
            }
            ended_while_checking()
        }
        Err(reason) => {
            alfonso_core::log_line!("approval answer check failed: {reason}");
            if stale {
                read_again_after_stale()
            } else {
                not_answered()
            }
        }
    };
    apply_approval_outcome(s, which, &id, round, outcome, false, false);
}

/// The window in which the ask `id` is open, which a reply about it goes
/// back to. When none holds it, `here`, the window polling, takes the
/// reply: it doesn't hold the ask either, so only what every window shares
/// changes.
fn holder_or(s: &App, id: &str, here: WindowId) -> WindowId {
    sender::find(s, |opened| opened.id == id).map_or(here, |(window, _)| window)
}

fn land_vault(s: &mut App, here: WindowId, reply: VaultReply) {
    let (id, round) = match &reply {
        VaultReply::Returned(answer, _) => (answer.card(), answer.round()),
        VaultReply::Interrupted { id, round } => (id.as_str(), *round),
        // A fleet card's Allow never takes this path ([`fleet::returned`]).
        VaultReply::Fleet(_) | VaultReply::PairedFleet(_) | VaultReply::Status { .. } => return,
    };
    let which = holder_or(s, id, here);
    if grant_card(s, which, id) {
        s.panes.ask_dialog.vault_answers.discard(id, round);
        return;
    }
    let received_at_ms = s.app_clock_ms();
    let held = &mut s.panes.ask_dialog.vault_answers;
    let (id, round, result) = match reply {
        VaultReply::Returned(answer, result) => {
            let key = (answer.card().to_string(), answer.round());
            held.finish(*answer, &result, received_at_ms);
            (key.0, key.1, result)
        }
        VaultReply::Interrupted { id, round } => {
            let stopped = held.interrupted(&id, round);
            (id, round, Err(stopped))
        }
        VaultReply::Fleet(_) | VaultReply::PairedFleet(_) | VaultReply::Status { .. } => return,
    };
    // What came of a legacy grant stays kept for the legacy filing it was
    // made for. A fleet card listed under the same id and round now takes
    // none of it: it settles nothing there and says nothing on its card.
    if s.data
        .approvals
        .cards
        .get(&id)
        .is_some_and(|card| card.fleet.is_some())
    {
        return;
    }
    let for_newer_round = s
        .data
        .approvals
        .cards
        .get(&id)
        .is_some_and(|card| card.round != round);
    let stale = matches!(result, Err(Stopped::Stale)) && !for_newer_round;
    let unsure = matches!(result, Err(Stopped::Unconfirmed | Stopped::Unanswered(_)));
    let outcome = match result {
        Ok(answered) => approval::outcome(Ok(answered)),
        Err(stopped) => {
            let message = stopped.message();
            if !for_newer_round
                && let Some(opened) = sending(s, which, &id)
                && opened.approval_round == Some(round)
            {
                opened.vault.stopped = Some(stopped);
            }
            approval::Outcome {
                settled: false,
                dialog: Err(Refused::new(message)),
            }
        }
    };
    apply_approval_outcome(s, which, &id, round, outcome, for_newer_round, true);
    if unsure && let Some(opened) = sending(s, which, &id) {
        opened.change.answer = approval::replaced::Answer::Unsure;
    }
    if stale {
        recheck_after_stale(s, which, &id, round);
    }
}

fn apply_approval_outcome(
    s: &mut App,
    which: impl Which,
    id: &str,
    round: u64,
    outcome: approval::Outcome,
    for_newer_round: bool,
    vault: bool,
) {
    if grant_card(s, which, id) {
        return;
    }
    let which = s.windows.id_of(which);
    if outcome.settled {
        settle_approval(s, id, round);
    }
    let Some(opened) =
        sending(s, which, id).filter(|opened| opened.taken.kind == AskKind::Approval)
    else {
        speak_outcome(s, id, round, &outcome);
        return;
    };
    if (vault || opened.taken.secret.is_some() || opened.taken.vault.is_some())
        && (for_newer_round || opened.approval_round != Some(round))
    {
        speak_outcome(s, id, round, &outcome);
        return;
    }
    opened.approval_sending = None;
    opened.approval_recheck = None;
    opened.change.answer = approval::replaced::Answer::read(outcome.dialog.as_ref().err());
    let mut outcome = outcome;
    // This app makes no second approval of the same round, so a card that
    // still waits after one never says to try again here.
    if opened
        .settings_sent
        .take()
        .is_some_and(|sent| sent.signed())
        && let Err(refused) = &mut outcome.dialog
        && !refused.closed
    {
        refused.reason = alfonso_core::panes::approval_key::HERE_NOT_TAKEN.into();
    }
    let access_done = (vault && outcome.dialog.is_ok())
        .then(|| {
            opened
                .approval_card
                .borrow()
                .as_ref()
                .and_then(|card| alfonso_core::vault_access_view::access(card.vault.as_ref()))
                .map(|access| alfonso_core::vault_access_view::approval_done(&access.kind))
        })
        .flatten();
    if let Some(done) = access_done {
        opened.exchange.sending = false;
        opened.exchange.over = Some(done.into());
        speak_outcome(s, id, round, &outcome);
        return;
    }
    let dialog = outcome.dialog.clone();
    match opened.exchange.landed(outcome.dialog, true) {
        Landed::Closes => super::answered_close(s, which, id),
        Landed::TurnedAway(refused) => {
            if refused.closed {
                opened.secret = None;
            }
            opened.exchange.turned_away(refused);
        }
        Landed::QuestionTaken => {}
    }
    speak_outcome(
        s,
        id,
        round,
        &approval::Outcome {
            dialog,
            settled: outcome.settled,
        },
    );
}

fn speak_outcome(s: &mut App, id: &str, round: u64, outcome: &approval::Outcome) {
    feedback::finish_answer(s, id, round, |label| match &outcome.dialog {
        Ok(_) => feedback::answered(label),
        Err(refusal) => feedback::answer_refused(&refusal.reason),
    });
}

fn speak_accepted(s: &mut App, id: &str, round: u64) {
    feedback::finish_answer(s, id, round, feedback::answered);
}

fn settle_approval(s: &mut App, id: &str, round: u64) {
    approval::settle(
        &mut s.data.approvals,
        &mut s.panes.ask_dialog.approval_requests,
        id,
        round,
    );
    if !s.data.approvals.cards.contains_key(id) {
        s.model.asks.retain(|ask| ask.id != id);
    }
}

fn uncertain(s: &mut App, id: &str, round: u64) {
    feedback::finish_answer(s, id, round, |_| feedback::ANSWER_UNKNOWN.to_owned());
}

/// Takes the open ask as the agent now asks it: each form question keeps
/// its field when it didn't change, and a changed one starts afresh keeping
/// the person's own words, as core plans it. A readied option goes back, as
/// its place may now hold another.
fn take_current(s: &mut App, which: impl Which, id: &str) {
    let Some(opened) = sender::in_window(&s.windows, which, id) else {
        return;
    };
    let card_time = opened.card_now(s);
    let Some(opened) = sender::in_window_mut(&mut s.windows, which, id) else {
        return;
    };
    let Some(now) = s.model.asks.iter().find(|ask| ask.id == opened.id).cloned() else {
        return;
    };
    let state = &mut s.panes.ask_dialog;
    // What each field held, its words included, before the edit.
    let before: Vec<answer::Entered> = opened
        .taken
        .form
        .iter()
        .flat_map(|form| &form.questions)
        .zip(&opened.picks)
        .map(|(question, picked)| {
            let mut held = picked.clone();
            if let (Some(name), Some(text)) = (field_name(question), held.typed_mut()) {
                *text = state.written(&opened.id, &name);
            }
            held
        })
        .collect();
    let mut kept: Vec<Option<answer::Entered>> = before.into_iter().map(Some).collect();
    let mut picks = Vec::new();
    if let Some(form) = &now.form {
        let plan = answer::carry_over(opened.taken.form.as_ref(), kept.len(), form);
        for (question, carry) in form.questions.iter().zip(plan) {
            let mut field = answer::first_entered(question);
            match carry {
                answer::Carry::Kept(at) => {
                    // Each field is taken once; a second question naming
                    // it finds it gone, as core's plan says.
                    field = kept
                        .get_mut(at)
                        .and_then(Option::take)
                        .unwrap_or(answer::Entered::Unknown);
                }
                answer::Carry::Changed(from) => {
                    if let Some(was) = from.and_then(|at| kept.get(at)).and_then(Option::as_ref) {
                        answer::move_own_words(was, &mut field);
                    }
                }
            }
            if let (Some(name), Some(words)) = (field_name(question), field.typed()) {
                state.replace_field(&mut s.drafts, &opened.id, &name, words);
            }
            picks.push(field);
        }
    }
    opened.picks = picks;
    // The options, the form or its picks may differ now: a send pressed on
    // the ask as it was asked before ends.
    state.edited(&opened.id, ANSWER);
    if opened.taken.secret != now.secret {
        opened.secret = super::secret_editor(&now);
    }
    if opened.taken.vault != now.vault {
        opened.vault = grants::VaultChoices::at(&now, card_time);
    }
    opened.taken = now;
    opened.taken_as = super::fresh();
    opened.armed = None;
    keep_form_of(s, which, id);
}

/// Why Dismiss is turned off for the question `opened` shows: the paired
/// computer that lists it doesn't offer the checked Dismiss, so it can't
/// check the revision shown. None while that is unknown, on this computer,
/// or when it does.
pub(super) fn dismiss_withheld(s: &App, opened: &Opened) -> Option<String> {
    let computer = opened.write_at.as_ref()?.place.fingerprint()?;
    (s.data.offers_checked_dismiss(computer) == Some(false))
        .then(|| asks::dismiss_needs_update(Some(&shown_computer(s, computer))))
}

/// Paired computer `fingerprint` by the name the Computers list shows, fit
/// to start a sentence.
pub(super) fn shown_computer(s: &App, fingerprint: &str) -> String {
    let name = s.data.approval_computer_name(fingerprint);
    if name == approval::ANOTHER_COMPUTER {
        "Another computer".into()
    } else {
        name
    }
}

/// Lands every reply that came back from a send about an ask, each in the
/// window that holds its ask, or in `here` when none does. Returns whether
/// anything changed to draw.
pub(super) fn land_replies(s: &mut App, here: WindowId) -> bool {
    if s.data.ask_replies.is_empty() {
        return false;
    }
    let mut changed = false;
    for mut reply in std::mem::take(&mut *s.data.ask_replies) {
        if let Err(refused) = &mut reply.result {
            let id = &reply.sent.ask;
            move_refusal(
                s,
                id,
                reply.send.computer.as_deref(),
                reply.sent.edition,
                refused,
            );
        }
        if reply.sent.question {
            changed |= land_question(s, reply);
        } else {
            let window = holder_or(s, &reply.sent.ask, here);
            land(s, window, reply);
            changed = true;
        }
    }
    changed
}

/// A lookup may read the question on a new computer, but only a new press
/// can write there after the dialog has taken that read.
pub(super) fn move_refusal(
    s: &mut App,
    id: &str,
    computer: Option<&str>,
    edition: Option<u64>,
    refused: &mut Refused,
) {
    if !refused.missing && refused.move_refusal.is_none() {
        return;
    }
    let Some((_, opened)) = sender::find(s, |opened| opened.id == id) else {
        return;
    };
    if opened.is_approval() || opened.is_proposal() {
        return;
    }
    if s.data
        .asks
        .edition_on(computer, id)
        .is_some_and(|now| Some(now) != edition)
    {
        return;
    }
    let Some(at) = opened
        .write_at
        .as_ref()
        .filter(|at| at.place.computer() == computer)
    else {
        return;
    };
    let asked = at.place.clone();
    let shown = opened.taken.clone();
    if let Some(moved) = refused.move_refusal.as_deref() {
        refused.reason = s.data.change_move_words(&shown.agent, moved, computer);
        if matches!(
            moved,
            alfonso_core::wire::change_move::Refusal::Moved { .. }
        ) {
            s.data.follow_missing_question(shown, asked, true);
        }
    } else if refused.missing && s.data.follow_missing_question(shown, asked, false) {
        refused.closed = false;
        refused.reason = alfonso_core::panes::change_move::cannot_read("question");
    }
}

/// What a send's reply does to the asks listed.
fn relist(s: &mut App, id: &str, listed: Listed) {
    match listed {
        Listed::Thread(thread) => {
            s.data.asks.set_thread(id, thread.clone());
            if let Some(ask) = s.model.asks.iter_mut().find(|ask| ask.id == id) {
                ask.thread = asks::with_known_files(&ask.thread, thread);
            }
        }
        Listed::Gone => {
            s.data.asks.gone(id.to_owned());
            s.model.asks.retain(|ask| ask.id != id);
        }
        Listed::Unchanged => {}
    }
}

/// Lands what came back from a question to the agent. One that was taken
/// shows until the thread holds it; one that wasn't stays where it is, with
/// why under it. Returns whether anything changed to draw: a try the app
/// made by itself that ended as the one before leaves everything as it was.
fn land_question(s: &mut App, reply: AskReply) -> bool {
    let AskReply { sent, send, result } = reply;
    let id = sent.ask;
    let at = answer::question_at(&send);
    let question = s.panes.ask_dialog.sent_questions.get(&id);
    let question = question.filter(|question| question.at() == at);
    let ours = question.is_some();
    let pressed = question.is_some_and(|question| question.state.trying_on_a_press());
    // The watch can carry this entry, its delivery time and even a
    // subsequent reply before the send returns. Don't replace that newer
    // thread, or say that the question may not have arrived.
    let result = if question.is_some_and(|question| super::unsent::recorded(s, &id, question)) {
        Ok(None)
    } else {
        result
    };
    let (listed, drafts) = answer::settles(true, &result);
    relist(s, &id, listed);
    let Err(refused) = result else {
        let state = &mut s.panes.ask_dialog;
        if ours {
            state.sent_questions.remove(&id);
            state.save_field(&mut s.drafts, &id, ASKED);
        } else {
            // The ask ended while this try was out, so the drafts file kept
            // the words. Anything written after them stays there.
            let key = ask_key(&id, ASKED);
            let kept = s.drafts.get(&key).map(Draft::message);
            if kept.as_deref().map(str::trim) == answer::question_of(&send) {
                s.drafts.set(&key, Draft::default());
            }
        }
        let thread = s.model.asks.iter().find(|ask| ask.id == id);
        let thread = thread.map(|ask| ask.thread.clone());
        super::unsent::each_dialog(s, &id, |opened| {
            if pressed {
                opened.answering = None;
                opened.exchange.landed(Ok(()), false);
            }
            // The question shows until the thread holds it, so it never
            // leaves the screen between Prefrontal's answer and the
            // thread's.
            if let Some(thread) = &thread {
                settle_pending(opened, thread, true);
            }
        });
        return true;
    };
    if drafts == Drafts::KeepWriting {
        // The ask is over: its words and photos go back into the box.
        closed_draft::close(s, &id);
        super::unsent::each_dialog(s, &id, |opened| {
            opened.take_bubble_away();
            // Unless an answer of the person's own is on its way, whose
            // reply says how the ask ended.
            if pressed || !opened.exchange.sending {
                opened.answering = None;
                opened.exchange.sending = false;
                opened.exchange.turned_away(refused.clone());
            }
        });
        return true;
    }
    if !ours {
        return false;
    }
    let mut changed = pressed;
    crate::shown::Shown::apply(&mut s.panes.ask_dialog, |state| {
        if let Some(question) = state.sent_questions.get_mut(&id) {
            let before = question.state.line(None);
            // Its uploads go on from where this try left them.
            question.send = send;
            question.state.failed(&refused);
            changed |= question.state.line(None) != before;
        }
        changed
    });
    if pressed {
        super::unsent::each_dialog(s, &id, |opened| {
            opened.answering = None;
            opened.exchange.landed(Err(refused.clone()), false);
        });
    }
    changed
}

/// Lands what came back from an answer or a dismissal: what it does to the
/// lists and to what is kept (core's [`answer::settles`]), then to the
/// dialog, if it is still open on that ask.
fn land(s: &mut App, which: impl Which, reply: AskReply) {
    let AskReply {
        sent,
        send,
        mut result,
    } = reply;
    // Core names this computer when one is too old to check a Dismiss; a
    // paired computer is named as the person knows it.
    if let (Err(refused), Some(computer)) = (&mut result, &send.computer)
        && refused.needs_update
    {
        refused.reason = asks::dismiss_needs_update(Some(&shown_computer(s, computer)));
    }
    let id = sent.ask.clone();
    let from_dialog = after_closing::landed(s, &sent);
    if grant_card(s, which, &id) {
        return;
    }
    // The watch can already have opened the next round. The receipt ends
    // the wait for the previous one; it cannot close the new round, erase
    // its drafts or mark it answered. If the question left the list, the
    // receipt still settles the original dialog and its drafts as usual.
    let replaced = s
        .data
        .asks
        .edition_of(&id)
        .is_some_and(|now| Some(now) != sent.edition);
    let reopened_since_send = s
        .data
        .asks
        .listed_on(send.computer.as_deref(), &id)
        .is_some_and(|row| {
            row.ask.reopening.previous.is_some()
                && send.params["expectedRevision"]
                    .as_u64()
                    .is_some_and(|revision| row.revision > revision)
        });
    if !reopened_since_send {
        with_notes::answered(s, &id, &result);
    }
    if reopened_since_send
        || (replaced && (result.is_ok() || result.as_ref().is_err_and(|r| r.closed)))
    {
        let window = s.windows.get_mut(which);
        for dialog in window
            .dialog
            .iter_mut()
            .chain(window.covered_dialogs.iter_mut().map(|(d, _)| d))
        {
            if let Dialog::Ask(opened) = dialog
                && opened.id == id
                && opened.answering == sent.edition
                && !opened.exchange.sending_question
            {
                opened.exchange.sending = false;
                opened.answering = None;
                break;
            }
        }
        return;
    }
    let (listed, drafts) = answer::settles(false, &result);
    relist(s, &id, listed);
    // An ask that involves a secret keeps nothing that could reach a chat.
    let plain = sender::find(s, |opened| {
        opened.id == id && !alfonso_core::panes::ask_dialog::closed_draft::keeps(&opened.taken)
    })
    .is_none();
    if drafts == Drafts::KeepWriting && plain {
        closed_draft::close(s, &id);
    }
    let state = &mut s.panes.ask_dialog;
    match (drafts, &result) {
        (Drafts::ForgetAsk, _) => {
            // Only an answer to a plain question can leave words in its box: a
            // form's answers and a dismissal have no `answer`.
            let answer = send.params.get("answer").and_then(|answer| answer.as_str());
            let left = answer.and_then(|text| state.left_by(&id, text));
            state.answered(&mut s.drafts, &id);
            if let Some(words) = left {
                state.leave_behind(&mut s.drafts, &id, words);
            }
        }
        (Drafts::KeepWriting, _) if plain => {}
        (Drafts::KeepWriting, _) => state.release(&id),
        (Drafts::Failed, Err(refused)) => {
            if let Some(field) = sent.field {
                let key = (id.clone(), field.to_string());
                let kept = state.kept.entry(key).or_default();
                kept.upload_computer.clone_from(&send.computer);
                answer::ask_failed(&mut kept.send, &mut kept.uploads, send, refused);
                state.edited(&id, field);
            }
        }
        (Drafts::Failed | Drafts::ClearField, _) => {}
    }
    let Some(opened) = sender::in_window_mut(&mut s.windows, which, &id) else {
        if from_dialog && let Err(refused) = result {
            after_closing::unseen(s, &id, sent.field, refused);
        }
        return;
    };
    opened.answering = None;
    match opened.exchange.landed(result.map(|_| ()), sent.closes) {
        Landed::Closes => sender::close(s, which, &id),
        Landed::QuestionTaken => {}
        Landed::TurnedAway(refused) => {
            if refused.closed {
                // The ask is over, and so are the tries of a question that
                // waited; its words are in the drafts file.
                opened.take_bubble_away();
            }
            let turned = opened.exchange.turned_away(refused);
            if turned.revised {
                take_current(s, which, &id);
            }
        }
    }
}

/// Whether no question of the person's about ask `id` stands above the box
/// any more that isn't recorded.
fn is_recorded(s: &App, id: &str) -> bool {
    !s.panes.ask_dialog.sent_questions.contains_key(id)
}

/// The entry of `thread` that takes the place of the question's bubble in
/// `opened`, once there is one. `recorded` says that Prefrontal took it.
fn received_question<'a>(
    opened: &Opened,
    thread: &'a [ThreadEntry],
    recorded: bool,
) -> Option<&'a ThreadEntry> {
    let (words, length, at) = opened.pending.as_ref()?;
    let arrived = thread.get(*length..)?;
    // Another device can ask the same question in the same thread. Until
    // this one is recorded, only its own entry replaces its bubble.
    let matches = |entry: &&ThreadEntry| entry.who == "user" && entry.text == *words;
    arrived
        .iter()
        .filter(matches)
        .find(|entry| entry.at_ms == *at)
        .or_else(|| recorded.then(|| arrived.iter().find(matches)).flatten())
}

fn settle_pending(opened: &mut Opened, thread: &[ThreadEntry], recorded: bool) -> bool {
    let Some(entry) = received_question(opened, thread, recorded) else {
        return false;
    };
    opened.thread_photos.settled(&entry.attachments);
    opened.pending = None;
    true
}
