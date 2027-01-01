//! An approval card whose answers or ticks give permissions that count on
//! several of the person's computers: what stands under each answer, the read
//! that follows the ticks, the one press that signs and what comes back.
//! Core's rules (`alfonso_core::permission_sign::answer`) decide each step
//! from the bytes that get signed; this file gives them what the app holds.
//!
//! Nothing outlives the dialog's opening: closing it, or covering it with
//! another one, ends a check that is still open, and nothing is sent.

use std::sync::Arc;

use alfonso_core::gate::Press;
use alfonso_core::panes::approval_key::CardStage;
use alfonso_core::panes::ask_dialog::answer::{self, Armed};
use alfonso_core::panes::ask_dialog::approval::{grants, sheet};
use alfonso_core::panes::computer_check;
use alfonso_core::panes::lasting::{
    self as words, Answer as Said, At, Blocked, OnCard, Presented, Signs,
};
use alfonso_core::permission_sign::answer::{
    self as rules, After, Answer, Current, LocalCheck, NotPicked, Second, Started, Ticks,
};
use alfonso_core::permission_sign::permission::{Known, Permission};
use alfonso_core::permission_sign::{Refusal, SignError};
use alfonso_core::wire::consent::{AnswerRequest, Card};
use alfonso_core::wire::sealed::SecretText;
use rune::Tx;

use super::send::{can_act, waiting};
use super::{Dialog, Opened, approval_view, preview, send};
use crate::source::approval_key::lasting::{Asked, Asker, Checking};
use crate::source::approval_key::presence_ui::authorize;
use crate::source::approval_key::second_key::Standing;
use crate::state::{App, WindowId};

/// What the open card shows of its lasting permissions, and what a press on
/// each answer that would sign them signs now.
pub(super) struct Held {
    pub(super) shown: OnCard,
    /// By the answer's id.
    answers: Vec<(String, Answer)>,
}

/// The lasting permissions of the card open in `opened`; none for a card
/// without any. A picture's are its own.
pub(super) fn held(s: &App, opened: &Opened) -> Option<Held> {
    held_at(s, opened, opened.card_now(s), false)
}

/// [`held`] at the time `now_ms` on the card's computer. `checks`: as it
/// stands for a press that asked for the check, which is always enough.
fn held_at(s: &App, opened: &Opened, now_ms: i64, checks: bool) -> Option<Held> {
    let own = opened.lasting.get()?;
    if opened.lasting.is_sample() {
        return Some(Held {
            shown: own.clone(),
            answers: Vec::new(),
        });
    }
    let card = s.data.approvals.cards.get(&opened.id)?;
    let Some(Ok(lasting)) = &card.lasting else {
        return None;
    };
    let computer = s.data.approvals.computer_of(&opened.id);
    let here = crate::dialog::presence::local_name(s);
    let name = computer.map_or(here, |computer| s.data.approval_computer_name(computer));
    let at = At {
        name: &name,
        key: s.lasting_key_at(computer),
    };
    let key = s.lasting_key(computer);
    let asked = &s.data.approval_keys.lasting.asks_check;
    let second = if checks || asked.contains(&(card.id.clone(), card.round)) {
        Standing::default()
    } else {
        s.second_key_at(computer, key.as_ref())
    };
    let zone = s.zone();
    let fonso = |id: &str| s.lasting_fonso(id);
    let own_computer = |id: &str| s.lasting_computer(id);
    let known = Known {
        fonso: &fonso,
        computer: &own_computer,
    };
    let current = Current {
        card: Some(card),
        computer,
        key: key.as_ref(),
        second: Second {
            ready: second.ready.as_ref(),
            offer: second.offer.as_ref(),
        },
        local_check: LocalCheck {
            machine: super::vault_home::trusted_machine(s),
            permits_tap: crate::source::settings_reads::shared::current_pair(
                &s.data,
                &super::card_check_key(),
            )
            .and_then(|(_, pair)| pair.shown.value_at("/card_check"))
            .and_then(serde_json::Value::as_str)
                == Some("tap"),
        },
        known,
        zone: &zone,
        now_ms,
    };
    let picked = opened.card_picks.picked();
    let mut signs = own.signs.clone();
    let permissions = opened
        .lasting_picked
        .as_deref()
        .filter(|_| own.signs.ready());
    if let Some(permissions) = permissions {
        signs.says(words::said(permissions, &known, &zone, &name).unwrap_or_default());
    }
    let mut shown = OnCard {
        signs,
        ..OnCard::default()
    };
    let mut answers = Vec::new();
    for option in card.options.iter().filter(|one| one.effect == "grant") {
        if !lasting.signs(&option.id, picked) {
            continue;
        }
        let own = lasting.answer(&option.id);
        let said = own.and_then(|one| words::said([one], &known, &zone, &name)?.pop());
        // What can't be said to the person is never signed.
        let unsaid = own.is_some() && said.is_none();
        let signed = match Answer::of(&current, &option.id, picked, permissions) {
            _ if unsaid => Err(Refusal::Unaskable),
            signed => signed,
        };
        shown.answers.insert(
            option.id.clone(),
            Said {
                said: said.unwrap_or_default(),
                checks: match &signed {
                    Ok(signed) => checks_answer(signed),
                    Err(_) => own.is_some(),
                },
                press_enough_after: signed.as_ref().is_ok_and(Answer::sets_up),
                blocked: match &signed {
                    Ok(_) => None,
                    Err(why) => Blocked::before(*why, &at),
                },
            },
        );
        if let Ok(signed) = signed {
            answers.push((option.id.clone(), signed));
        }
    }
    Some(Held { shown, answers })
}

/// What the block under the lists of the open card `id` says of
/// `permissions`.
fn block_words(s: &App, id: &str, permissions: &[Permission]) -> Vec<words::Said> {
    let here = crate::dialog::presence::local_name(s);
    let computer = s.data.approvals.computer_of(id);
    let name = computer.map_or(here, |computer| s.data.approval_computer_name(computer));
    let known = Known {
        fonso: &|id: &str| s.lasting_fonso(id),
        computer: &|id: &str| s.lasting_computer(id),
    };
    words::said(permissions, &known, &s.zone(), &name).unwrap_or_default()
}

/// Whether a press on the answer `id` of the open card would have to be
/// signed, whatever stands in the way of that now.
pub(super) fn signs(s: &App, opened: &Opened, id: Option<&str>) -> bool {
    let Some(own) = opened.lasting.get() else {
        return false;
    };
    if opened.lasting.is_sample() {
        return own.signed(id);
    }
    let card = s.data.approvals.cards.get(&opened.id);
    let Some(Ok(lasting)) = card.and_then(|card| card.lasting.as_ref()) else {
        return false;
    };
    id.is_some_and(|id| lasting.signs(id, opened.card_picks.picked()))
}

/// Whether a press on card `id` is still being signed, or the person asked
/// about it: nothing else may answer it meanwhile, from any window.
pub(super) fn busy(s: &App, id: &str) -> bool {
    let _ = s.data.approval_keys.seen();
    s.data.approval_keys.lasting.checking.contains_key(id)
}

/// Whether the card shows a step that sets up its computer in place of its
/// answers, so that no row of it signs anything.
fn sets_up(opened: &Opened) -> bool {
    opened
        .paired_target
        .borrow()
        .as_ref()
        .is_some_and(|there| !matches!(there.stage, CardStage::Ready | CardStage::Waiting))
}

/// Puts what gets signed under each answer that gives a lasting permission,
/// or why it can't be signed now, which keeps that answer off and leaves the
/// others. While what the card's ticks sign is still being prepared, no
/// answer that would sign it can be pressed.
pub(super) fn settle(s: &App, opened: &Opened, foot: &mut sheet::Foot<'_>) {
    if sets_up(opened) {
        return;
    }
    let Some(Held { shown, answers }) = held(s, opened) else {
        return;
    };
    let signable = |id: Option<&str>| {
        opened.lasting.is_sample() || answers.iter().any(|(own, _)| Some(own.as_str()) == id)
    };
    let pressed = s
        .data
        .approval_keys
        .lasting
        .checking
        .get(&opened.id)
        .map(|checking| (checking.row, checking.attempt.answer().by_press()));
    for row in approval_view::rows::rows_mut(foot).filter(|row| row.option.grant) {
        let sending = matches!(row.state, sheet::ChoiceState::Sending);
        if shown.signs.waits() && !sending {
            row.state = sheet::ChoiceState::Quiet;
        }
        let sending = match pressed {
            Some((index, by_press)) if index == row.index && !sending => {
                if by_press {
                    row.state = sheet::ChoiceState::Sending;
                } else {
                    row.label = computer_check::SHORT_WAITING.into();
                }
                by_press
            }
            _ => sending,
        };
        let answer = row
            .option
            .id
            .as_deref()
            .and_then(|id| shown.answers.get(id));
        let Some(answer) = answer else {
            continue;
        };
        row.check = answer.shows_check().then(computer_check::badge);
        if matches!(row.state, sheet::ChoiceState::Readied)
            && (answer.shows_check() || stale_arm(s, opened))
        {
            row.state = sheet::ChoiceState::Ready;
        }
        // What the ticks alone sign stands under their lists.
        let under = answer.under();
        if !under.lines.is_empty() {
            row.lasting = Some(under);
        }
        let ready = answer.blocked.is_none() && signable(row.option.id.as_deref());
        if !ready && !sending {
            row.state = sheet::ChoiceState::Quiet;
        }
    }
}

/// Keeps, for a press, what each answer this draw offers would sign, at its
/// row's index. When that changes, a press that began before ends nowhere.
pub(super) fn keep_drawn(s: &App, opened: &Opened, foot: &sheet::Foot<'_>) {
    let answers = match held(s, opened) {
        Some(held) if !sets_up(opened) => held.answers,
        _ => Vec::new(),
    };
    let danger = foot.danger.iter().flat_map(|danger| &danger.choices);
    let drawn: Vec<(usize, Answer)> = foot
        .ordinary
        .iter()
        .chain(danger)
        .filter(|row| {
            matches!(
                row.state,
                sheet::ChoiceState::Ready | sheet::ChoiceState::Readied
            )
        })
        .filter_map(|row| {
            let id = row.option.id.as_deref()?;
            let (_, answer) = answers.iter().find(|(own, _)| own == id)?;
            Some((row.index, answer.clone()))
        })
        .collect();
    if *opened.lasting_drawn.borrow() != drawn {
        opened
            .approval_revision
            .set(opened.approval_revision.get() + 1);
        *opened.lasting_drawn.borrow_mut() = drawn;
    }
}

/// The lists whose ticks sign, with the ticks as they stand, as they tell one
/// preparation from another: a card filed again under its id is another one.
fn lists_of(card: &Card) -> Option<String> {
    let picks = card.picks.as_ref()?.as_ref().ok()?;
    Some(format!(
        "{}:{}:{}",
        card.round, card.created_at, picks.digest
    ))
}

/// Ticks or unticks `option` of the list `key`, unless that would tick more
/// than one press can sign. Says whether anything changed.
pub(super) fn toggle(opened: &mut Opened, key: &str, option: &str) -> bool {
    let signs = opened.lasting.get().map(|own| &own.signs);
    let before = signs.map(|signs| signs.count(opened.card_picks.picked()));
    if !opened.card_picks.toggle(key, option) {
        return false;
    }
    let signs = opened.lasting.get().map(|own| &own.signs).zip(before);
    if signs.is_some_and(|(signs, before)| signs.one_too_many(before, opened.card_picks.picked())) {
        opened.card_picks.toggle(key, option);
        return false;
    }
    true
}

/// Has what the card open in `which` shows of its lasting permissions follow
/// the card and the ticks as they stand, and asks what new ticks give.
/// Returns whether anything changed.
pub(super) fn follow(s: &mut App, which: WindowId) -> bool {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return false;
    };
    if opened.lasting.is_sample() {
        return false;
    }
    let card = s.data.approvals.cards.get(&opened.id);
    let on_card = match card.and_then(|card| card.lasting.as_ref()) {
        Some(Ok(on_card)) => Some(Arc::clone(on_card)),
        _ => None,
    };
    let Some((card, on_card)) = card.zip(on_card) else {
        // The card left its list, or lost what could be signed.
        if opened.lasting.get().is_none() {
            return false;
        }
        if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog {
            opened.lasting = Presented::default();
            opened.lasting_picked = None;
        }
        return true;
    };
    let digest = lists_of(card).unwrap_or_default();
    let ticks = Ticks::of(card, opened.card_picks.picked());
    let settled = opened.lasting.get().is_some_and(|own| {
        own.signs.is_for(on_card.lists())
            && own.signs.is_ticked(&digest, opened.card_picks.picked())
    });
    if settled {
        return false;
    }
    let id = card.id.clone();
    let place = opened.write_at.as_ref().map(|at| at.place.clone());
    let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog else {
        return false;
    };
    let same = |own: &OnCard| own.signs.is_for(on_card.lists());
    if !opened.lasting.get().is_some_and(same) {
        opened.lasting = Presented::real(OnCard {
            signs: Signs::new(on_card.lists().map(str::to_owned)),
            ..OnCard::default()
        });
    }
    let Some(own) = opened.lasting.get_mut() else {
        return false;
    };
    let number = own.signs.choose(&digest, opened.card_picks.picked());
    if number.is_none() {
        opened.lasting_picked = None;
    }
    let serial = opened.serial();
    if let (Some(number), Some(ticks), Some(place)) = (number, ticks, place) {
        let asker = Asker::Card {
            id: id.clone(),
            window: which,
            serial,
        };
        let asked = Asked {
            asker,
            number,
            card: on_card,
            id,
            ticks,
        };
        ask(s, asked, &place);
    }
    true
}

fn ask(s: &mut App, asked: Asked, place: &crate::source::reach::WritePlace) {
    #[cfg(test)]
    if let Some(wire) = &mut s.panes.ask_dialog.picked_wire {
        return wire(asked);
    }
    s.ask_picked(asked, place);
}

/// Try again, under lists whose permissions couldn't be prepared.
pub(super) fn again(s: &mut App, which: WindowId) -> bool {
    let Some(opened) = waiting(s, which) else {
        return false;
    };
    let sample = opened.lasting.is_sample();
    let Some(own) = opened.lasting.get_mut() else {
        return false;
    };
    let Some(number) = own.signs.again() else {
        return false;
    };
    if sample {
        return true;
    }
    let (id, serial) = (opened.id.clone(), opened.serial());
    let place = opened.write_at.as_ref().map(|at| at.place.clone());
    let picked = opened.card_picks.picked().clone();
    let Some(card) = s.data.approvals.cards.get(&id) else {
        return true;
    };
    let ticks = Ticks::of(card, &picked);
    if let (Some(Ok(on_card)), Some(ticks), Some(place)) = (&card.lasting, ticks, place) {
        let asked = Asked {
            asker: Asker::Card {
                id: id.clone(),
                window: which,
                serial,
            },
            number,
            card: Arc::clone(on_card),
            id,
            ticks,
        };
        ask(s, asked, &place);
    }
    true
}

/// What the answer drawn at row `index` would sign, kept from its draw.
pub(super) fn drawn(s: &App, which: WindowId, index: usize) -> Option<Answer> {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return None;
    };
    let drawn = opened.lasting_drawn.borrow();
    let own = drawn.iter().find(|(row, _)| *row == index);
    own.map(|(_, answer)| answer.clone())
}

/// What the same press would sign now, on the clock of the card's computer;
/// with `checks`, as one that asks for the check.
fn now(s: &App, opened: &Opened, choice: &str, checks: bool) -> Result<Answer, Refusal> {
    let now_ms = opened.card_clock(s).their_time(s.app_clock_ms());
    let held = held_at(s, opened, now_ms, checks).ok_or(Refusal::Changed)?;
    let mut answers = held.answers.into_iter();
    let own = answers.find(|(id, _)| id == choice);
    own.map(|(_, answer)| answer).ok_or(Refusal::Changed)
}

fn checks_answer(answer: &Answer) -> bool {
    answer.signs() && !answer.by_press()
}

/// A readied answer cannot carry over to another signing plan, even if a
/// reply changed the plan before the next draw could change the row.
pub(super) fn stale_arm(s: &App, opened: &Opened) -> bool {
    let Some((Armed::Option(index), _)) = opened.current_arm() else {
        return false;
    };
    opened.lasting_drawn.borrow().iter().any(|(row, drawn)| {
        *row == index && now(s, opened, drawn.choice(), false).as_ref() != Ok(drawn)
    })
}

/// The answer of this press, before its signature: what the person typed is
/// sealed now, and a later text never goes with it.
fn draft(
    s: &App,
    which: WindowId,
    opened: &Opened,
    card: &Card,
    choice: &str,
) -> Result<alfonso_core::wire::consent::Draft, String> {
    let typed = opened.secret.as_ref();
    let typed = typed.map(|field| SecretText::new(field.text.clone()));
    let inputs = match typed.and_then(|typed| grants::sealed_input(card, typed)) {
        Some(sealed) => vec![sealed?],
        None => Vec::new(),
    };
    let text = preview::allows(s, which, opened, card);
    let picked = card.picks.is_some().then(|| opened.card_picks.picked());
    AnswerRequest::draft(card, choice, inputs, picked, text)
}

/// A press on the answer at row `index`, drawn for `drawn`. Only an answer
/// that will ask the person to verify may skip readying the row first.
pub(super) fn pressed(
    s: &mut App,
    index: usize,
    drawn: Answer,
    control: &str,
    press: Press,
    tx: &mut Tx,
) {
    let which = s.windows.id_of(tx.window_key());
    if !answer::counts(press, can_act(s, which))
        || !approval_view::rows::answerable(s, which, index)
    {
        return;
    }
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return;
    };
    let id = opened.id.clone();
    let Some(choice) = opened
        .taken
        .options
        .get(index)
        .and_then(|option| option.id.clone())
    else {
        return;
    };
    // Only what was drawn is signed, and only while it is still so.
    let current = now(s, opened, &choice, false);
    if current.as_ref() != Ok(&drawn) {
        if let Some(opened) = waiting(s, which) {
            opened.armed = None;
        }
        alfonso_core::log_line!("approval card {id}: what it signs changed before the press");
        return;
    }
    let operation = drawn.operation();
    let check = send::needs_assistive_check(s, &operation, press);
    if !send::ready_card_answer(s, index, checks_answer(&drawn) || check, press, tx) {
        return;
    }
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return;
    };
    let draft = draft(s, which, opened, drawn.card(), &choice);
    if let Err(words) = &draft {
        let words = words.clone();
        if let Some(opened) = waiting(s, which) {
            opened.exchange.failure = Some(words);
        }
        return;
    }
    let keeps_preview = check && drawn.card().transient_preview.is_some();
    let draft = if keeps_preview {
        match s.read_preview(which, &operation, &choice, |_, _| draft) {
            Ok(read) => PreparedDraft::Preview(read),
            Err(_) => return,
        }
    } else {
        PreparedDraft::Fresh(draft)
    };
    let press_data = PressData {
        current,
        drawn,
        draft,
    };
    if check {
        let checked = press_data.drawn.clone();
        let card = checked.card().clone();
        let control = control.to_owned();
        return send::checked_approval(
            s,
            tx,
            card,
            operation,
            move |s, which| {
                matches!(&*s.windows.get(which).dialog, Some(Dialog::Ask(opened))
                if now(s, opened, &choice, false).as_ref() == Ok(&checked))
                    && (keeps_preview || approval_view::rows::answerable(s, which, index))
            },
            move |s, tx| press_answer(s, index, &control, press, tx, press_data),
        );
    }
    press_answer(s, index, control, press, tx, press_data);
}

struct PressData {
    current: Result<Answer, Refusal>,
    drawn: Answer,
    draft: PreparedDraft,
}

enum PreparedDraft {
    Fresh(Result<alfonso_core::wire::consent::Draft, String>),
    Preview(crate::gate::ReadPreview<alfonso_core::wire::consent::Draft>),
}

fn press_answer(
    s: &mut App,
    index: usize,
    control: &str,
    press: Press,
    tx: &Tx,
    press_data: PressData,
) {
    let PressData {
        current,
        drawn,
        draft,
    } = press_data;
    let which = s.windows.id_of(tx.window_key());
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return;
    };
    let id = opened.id.clone();
    let serial = opened.serial();
    let operation = drawn.operation();
    let draft = match draft {
        PreparedDraft::Fresh(draft) => {
            if !authorize(s, which, control, &operation, press) {
                return;
            }
            draft
        }
        PreparedDraft::Preview(read) => {
            let Some(draft) = s.admit_read_preview(
                which,
                control,
                &operation,
                crate::gate::PreviewPress::Authorize,
                read,
            ) else {
                return;
            };
            Ok(draft)
        }
    };
    if let Some(opened) = waiting(s, which) {
        opened.armed = None;
    }
    if s.sample() {
        return send::leave_sample(s, which, &id);
    }
    let at = crate::gate::now(s);
    let sets_up = drawn.sets_up();
    let gate = &mut s.windows.get_mut(which).gate;
    let (started, attempt) = match rules::start(current, drawn, draft, gate, at) {
        Ok(started) => started,
        Err(why) => return refused(s, which, &id, why),
    };
    match started {
        Started::Send(request) => {
            typed_goes(s, which);
            go(s, which, index, Arc::new(*request), false);
        }
        Started::Sign(job) => {
            let (Some(attempt), Some(signer)) = (attempt, s.page_signer(&job)) else {
                return refused(s, which, &id, Refusal::Unsigned(SignError::Failed));
            };
            typed_goes(s, which);
            if let Some(opened) = waiting(s, which) {
                opened.exchange.failure = None;
            }
            let checking = Checking {
                attempt,
                window: which,
                serial,
                row: index,
            };
            let tried = s.model.now;
            let keys = &mut s.data.approval_keys;
            if sets_up {
                keys.second.rules.tried(tried);
            }
            keys.lasting.checking.insert(id.clone(), checking);
            let asker = Asker::Card {
                id,
                window: which,
                serial,
            };
            s.sign_lasting(*job, signer, asker);
        }
    }
}

/// The typed text is sealed in the answer now, so the field holds none of it
/// any more, as after any answer with a typed text.
fn typed_goes(s: &mut App, which: WindowId) {
    if let Some(field) = waiting(s, which).and_then(|opened| opened.secret.as_mut()) {
        field.clear();
    }
}

/// Says on the card why a press came to nothing. Nothing was sent.
fn refused(s: &mut App, which: WindowId, id: &str, why: Refusal) {
    alfonso_core::log_line!("approval card {id}: nothing was signed or sent: {why:?}");
    let computer = s.data.approvals.computer_of(id).map(str::to_owned);
    let here = crate::dialog::presence::local_name(s);
    let name = computer.as_deref();
    let name = name.map_or(here, |computer| s.data.approval_computer_name(computer));
    let at = At {
        name: &name,
        key: s.lasting_key_at(computer.as_deref()),
    };
    say(s, which, id, words::unsigned(why, &at));
}

fn say(s: &mut App, which: WindowId, id: &str, words: String) {
    if let Some(opened) = waiting(s, which).filter(|opened| opened.id == id) {
        opened.exchange.failure = Some(words);
    }
}

/// The press alone wasn't enough on the card `id`, whoever said so: the vault,
/// which gave no signature, or the card's own computer. The row says "Verify
/// it's you" from now on, and nothing goes on without another press.
fn asks_check(s: &mut App, id: &str, round: u64) {
    let keys = &mut s.data.approval_keys;
    keys.lasting.asks_check.insert((id.to_owned(), round));
    keys.changed();
}

/// Approvals wanted the check for the answer to card `id` made in its round
/// `round`. Returns what the card says when that answer was a press alone.
pub(super) fn wants_check(s: &mut App, id: &str, round: u64) -> Option<String> {
    let sent = (id.to_owned(), round);
    let by_press = s.data.approval_keys.lasting.by_press.remove(&sent);
    asks_check(s, id, round);
    by_press.then(|| words::CHECK_NOW.to_owned())
}

/// Hands over the one answer. It is never kept to go again: a lost one has
/// the card read again, and only another press answers it.
fn go(s: &mut App, which: WindowId, row: usize, request: Arc<AnswerRequest>, by_press: bool) {
    let sent = (request.id().to_owned(), request.round());
    let answers = &mut s.data.approval_keys.lasting.by_press;
    if by_press {
        answers.insert(sent);
    } else {
        answers.remove(&sent);
    }
    if let Some(opened) = waiting(s, which) {
        opened.approval_sending = Some((row, request.round()));
        opened.answer_starts();
        *opened.changed.get_mut() = None;
    }
    send::follow_answer(s, which);
    send::hand_over_lasting(s, which, request);
}

/// Whether the dialog on top of `window` is still the opening `serial` of
/// card `id`.
fn open_there(s: &App, window: WindowId, serial: u64, id: &str) -> bool {
    s.windows.has(window)
        && matches!(&*s.windows.get(window).dialog, Some(Dialog::Ask(opened))
            if opened.id == id && opened.serial() == serial)
}

/// Follows every open card's ticks, ends the checks whose dialog is gone, and
/// takes what came back since the last poll. Whether anything changed.
pub(super) fn poll(s: &mut App) -> bool {
    let mut changed = false;
    for window in s.windows.ids() {
        changed |= follow(s, window);
    }
    let cards = &s.data.approvals.cards;
    let held = &mut s.data.approval_keys.lasting;
    let open = |(id, _): &(String, u64)| cards.contains_key(id);
    held.by_press.retain(open);
    held.asks_check.retain(open);
    let held = &s.data.approval_keys.lasting;
    if held.checking.is_empty() && held.picked.is_empty() && held.signed.is_empty() {
        return changed;
    }
    let gone: Vec<String> = held
        .checking
        .iter()
        .filter(|(id, one)| !open_there(s, one.window, one.serial, id))
        .map(|(id, _)| id.clone())
        .collect();
    let lasting = &mut s.data.approval_keys.lasting;
    for id in &gone {
        // Its signature is no longer wanted, and the signer finds that out.
        lasting.checking.remove(id);
        alfonso_core::log_line!("approval card {id}: it closed before anything was signed");
        changed = true;
    }
    let picked = std::mem::take(&mut lasting.picked);
    let (signed, others) = std::mem::take(&mut lasting.signed)
        .into_iter()
        .partition::<Vec<_>, _>(|(asker, _)| matches!(asker, Asker::Card { .. }));
    lasting.signed = others;
    if !(gone.is_empty() && signed.is_empty()) {
        s.data.approval_keys.changed();
    }
    for answer in picked {
        let Asker::Card { id, window, serial } = &answer.asker else {
            continue;
        };
        if !open_there(s, *window, *serial, id) {
            continue;
        }
        let said = answer.permissions.as_ref();
        let said = said.map_or_else(|_| Vec::new(), |own| block_words(s, id, own));
        let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(*window).dialog else {
            continue;
        };
        let Some(own) = opened.lasting.get_mut() else {
            continue;
        };
        let landed = match answer.permissions {
            Ok(permissions) => {
                let landed = own.signs.answered(answer.number, Some(said));
                if landed {
                    opened.lasting_picked = Some(permissions);
                }
                landed
            }
            Err(NotPicked::TooMany) => own.signs.refused(answer.number, words::TOO_MANY),
            Err(NotPicked::Failed) => own.signs.answered(answer.number, None),
        };
        changed |= landed;
    }
    for (asker, result) in signed {
        let Asker::Card { id, window, serial } = asker else {
            continue;
        };
        let lasting = &mut s.data.approval_keys.lasting;
        let own = lasting
            .checking
            .get(&id)
            .is_some_and(|one| one.window == window && one.serial == serial);
        // One whose dialog closed meanwhile signs and sends nothing.
        let Some(checking) = own.then(|| lasting.checking.remove(&id)).flatten() else {
            continue;
        };
        changed = true;
        let answer = checking.attempt.answer();
        let (choice, by_press) = (answer.choice().to_owned(), answer.by_press());
        let round = answer.card().round;
        let Some(result) = result else {
            refused(s, window, &id, Refusal::Unsigned(SignError::Failed));
            continue;
        };
        let current = match &*s.windows.get(window).dialog {
            Some(Dialog::Ask(opened)) => now(s, opened, &choice, !by_press),
            _ => Err(Refusal::Changed),
        };
        match checking.attempt.signed(current, *result) {
            Ok((request, after)) => {
                go(s, window, checking.row, Arc::new(request), by_press);
                match after {
                    Some(After::Register(registration)) => s.register_second_key(*registration),
                    Some(After::Ask(job)) => s.sign_second_key(*job),
                    None => {}
                }
            }
            Err(why @ (Refusal::Unsigned(_) | Refusal::SignatureDoesNotVerify)) if by_press => {
                alfonso_core::log_line!("approval card {id}: the press wasn't enough: {why:?}");
                asks_check(s, &id, round);
                // The vault may keep that key no more.
                s.data.approval_keys.second.rules.check_again();
                s.wake_for_poll();
                say(s, window, &id, words::CHECK_NOW.to_owned());
            }
            Err(why) => refused(s, window, &id, why),
        }
    }
    changed
}
