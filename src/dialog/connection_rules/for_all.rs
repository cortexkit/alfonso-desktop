//! An "Allow" of Add a rule that is signed once for all of the person's
//! computers. The form is asked about while it's filled in and says where the
//! rule counts. With something to sign
//! there, one press on Add is one check of the person, one signature, one
//! `rules.add` that carries what was signed and one call that publishes it to
//! the other computers. Core has the rules
//! (`alfonso_core::panes::connection_rules::all_computers`).

use std::sync::Arc;

use alfonso_core::gate::Press;
use alfonso_core::panes::connection_rules::all_computers::{
    self as rules, AllComputers, Block, CHANGED, NOT_YET, Signs, UNANSWERED,
};
use alfonso_core::panes::connection_rules::{self as form_rules, AddLine};
use alfonso_core::panes::permissions::everywhere::asked::CanSign;
use alfonso_core::permission_sign::publish::{Outcome, Publication};
use alfonso_core::permission_sign::rules::{Answer, Wanted};
use alfonso_core::permission_sign::{self, Fonso, Refusal as NotSigned, Review, SignError};
use alfonso_core::wire::connection_rules::{Added, NotTaken, Refusal, RuleEffect};
use rune::{TextEdit, Tx};

use super::{ADD, ADD_RULE, Opened, SET_UP, alfonsos, opened, opened_mut};
use crate::dialog::{Dialog, permission_confirm};
use crate::shown::Shown;
use crate::source::approval_key::permission_page::{Asker, Opening, Returned};
use crate::source::approval_key::presence_ui::authorize;
use crate::source::approval_key::{local_setup, owner::Surface};
use crate::source::connection_rules as source;
use crate::state::{App, Which, WindowId};

/// What stood above the Add button as it was drawn, and what a press on it
/// signs.
#[derive(Clone, PartialEq)]
pub(super) struct Drawn {
    wanted: Wanted,
    review: Review,
}

/// The rule of the form in `opened`, once it's one to ask about: an "Allow"
/// that could be added now, where Service Connections knows the question.
fn wanted(s: &App, opened: &Opened) -> Option<Wanted> {
    if !s.data.signs_shared_permissions() || !s.data.module_names.rules_prepare() {
        return None;
    }
    let form = opened.state.form()?;
    if form.effect != RuleEffect::Allow {
        return None;
    }
    let rule = form.rule(opened.state.listed.as_ref(), &opened.to.text)?;
    let connection = opened.state.connection.clone();
    let overview = s.data.connections.overview.as_ref();
    let mut rows = overview.into_iter().flat_map(|it| &it.connections);
    let plugin = rows.find(|row| row.connection_id == connection);
    let fonso = rule.agent.as_ref().map(|id| Fonso {
        id: id.clone(),
        name: (alfonsos(s).into_iter())
            .find(|(one, _)| one == id)
            .map(|(_, name)| name)
            .filter(|name| !name.trim().is_empty()),
    });
    Some(Wanted {
        plugin: plugin.and_then(|row| row.plugin.clone()),
        connection,
        fonso,
        rule,
    })
}

// ---- What the form shows

/// The block's words for the form in `opened`, and what a press on Add signs
/// while they stand there. None where the form has no such block.
pub(super) fn block(s: &App, opened: &Opened) -> Option<(Block, Option<Drawn>, bool)> {
    let form = opened.state.form()?;
    if form.effect != RuleEffect::Allow {
        return None;
    }
    if let Some((block, _)) = opened.all.picture() {
        return Some((block.clone(), None, local_setup::scene_blocked(s)));
    }
    if !s.data.signs_shared_permissions() || !s.data.module_names.rules_prepare() {
        return None;
    }
    let wanted = wanted(s, opened);
    let held = wanted.as_ref().and_then(|it| opened.all.permission(it));
    let (sign, review, no_key) = held.map_or((CanSign::Checking, None, false), |held| {
        permission_confirm::signs_now(s, held)
    });
    let signs = match sign {
        CanSign::Yes => Signs::Yes,
        CanSign::Checking | CanSign::Refused(NotSigned::Changed) => Signs::Reading,
        _ => Signs::No,
    };
    let block = opened.all.block(wanted.as_ref(), signs);
    if matches!(block, Block::Empty) && !s.data.module_names.rules_prepare_reserves_room() {
        return None;
    }
    let needs_setup = no_key && !form.sending() && opened.all.kept(wanted.as_ref()).is_none();
    let drawn = match (&block, wanted, review) {
        (Block::Everywhere(_), Some(wanted), Some(review)) => Some(Drawn { wanted, review }),
        _ => None,
    };
    Some((block, drawn, needs_setup))
}

pub(super) fn setup(s: &App, window: WindowId, serial: u64) -> Option<local_setup::Offer> {
    let seat = local_setup::seat(window, Surface::ConnectionRule(serial), SET_UP);
    local_setup::offer(s, &seat)
}

/// Keeps what the Add button now drawn signs.
pub(super) fn note_drawn(opened: &Opened, drawn: Option<Drawn>) {
    if *opened.drawn.borrow() != drawn {
        *opened.drawn.borrow_mut() = drawn;
    }
}

/// Whether the button sends what was signed once more.
pub(super) fn goes_again(s: &App, opened: &Opened) -> bool {
    match opened.all.picture() {
        Some((_, again)) => *again,
        None => opened.all.kept(wanted(s, opened).as_ref()).is_some(),
    }
}

// ---- Asking

/// The form opened: whether this computer can sign is read again.
pub(super) fn form_opened(s: &mut App, which: impl Which) {
    let Some(opened) = opened_mut(s, which) else {
        return;
    };
    opened.all.reset();
    if s.data.signs_shared_permissions() && s.data.module_names.rules_prepare() {
        s.data.approval_keys.settings_card_opened();
        s.wake_for_poll();
    }
}

/// Compares what is held with the form as it stands, and drops what was for
/// another one. True when the form shows something else now.
pub(super) fn settle(s: &mut App, here: WindowId) -> bool {
    let Some(opened) = opened(s, here) else {
        return false;
    };
    let (wanted, epoch) = (wanted(s, opened), s.data.page_epoch());
    if opened.all.settled(wanted.as_ref(), epoch) {
        return false;
    }
    let now = crate::gate::now(s);
    let Some(opened) = opened_mut(s, here) else {
        return false;
    };
    if opened.all.settle(wanted, epoch, now)
        && let Some(id) = opened.state.adding()
    {
        opened.state.add_ended(id, None);
    }
    true
}

/// Asks about the form once it has stood unchanged for a moment, or has the
/// window polled again then.
pub(super) fn ask(s: &mut App, here: WindowId, tx: &mut Tx) {
    let now = crate::gate::now(s);
    // While the modules are listed again nothing says that the question is
    // still known.
    let known = !s.data.module_names.relisting();
    let Some(wait) = opened(s, here).and_then(|opened| opened.all.wait(now)) else {
        return;
    };
    if !known {
        return;
    }
    if !wait.is_zero() {
        tx.wake_after(wait);
        return;
    }
    let number = source::next_write(s);
    let asked = opened_mut(s, here).and_then(|opened| opened.all.ask(number, now));
    if let Some(wanted) = asked
        && !source::prepare_rule(s, wanted, number)
        && let Some(opened) = opened_mut(s, here)
    {
        // Without a link there is nothing to say. The next one asks again.
        opened.all.answered(number, Answer::Nothing);
    }
}

/// The answer to the question numbered `number`. What adding would be refused
/// for is said where adding says it.
pub(super) fn prepared(opened: &mut Opened, number: u64, answer: Answer) -> bool {
    let landed = opened.all.answered(number, answer);
    if let Some(refusal) = landed.refusal {
        let listed = opened.state.listed.clone();
        let typed = opened.to.text.trim().to_owned();
        if let Some(form) = opened.state.form_mut() {
            let kind = form.kind(listed.as_ref());
            form.line = form_rules::add_line(&Err(refusal), kind, &typed);
        }
    }
    landed.changed
}

// ---- The press

/// A press on Add, or Return in its field, where something was signed or is to
/// be. False when the rule goes as it does without any of this.
pub(super) fn pressed(s: &mut App, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = opened(s, window) else {
        return false;
    };
    let setup_drawn = opened.setup_drawn.offer();
    let serial = opened.serial;
    let setup_now = block(s, opened)
        .filter(|(_, _, no_key)| *no_key)
        .and_then(|_| setup(s, window, serial));
    if setup_drawn.is_some() || setup_now.is_some() {
        if setup_drawn == setup_now
            && let Some(step) = setup_drawn.and_then(|offer| offer.step)
        {
            let seat = local_setup::seat(window, Surface::ConnectionRule(serial), SET_UP);
            local_setup::pressed(s, seat, &step, tx);
        }
        return true;
    }
    let wanted = wanted(s, opened);
    if let Some(wanted) = &wanted
        && let Some(signed) = opened.all.kept(Some(wanted))
    {
        let (wanted, signed) = (wanted.clone(), Arc::clone(signed));
        again(s, window, wanted, signed, tx);
        return true;
    }
    let Some(drawn) = opened.drawn.borrow().clone() else {
        return false;
    };
    // What stood there was for the form as it was drawn. Changed since, it
    // isn't signed, and the rule that nobody has read the block for yet
    // doesn't go either.
    if wanted.as_ref() == Some(&drawn.wanted) {
        sign(s, window, drawn, tx);
    }
    true
}

/// Has the person checked and `drawn` signed, once.
fn sign(s: &mut App, window: WindowId, drawn: Drawn, tx: &mut Tx) {
    if tx.key_repeat() || s.sample() {
        return;
    }
    let held = opened(s, window).and_then(|opened| {
        let held = opened.all.prepared(&drawn.wanted)?;
        Some((Arc::clone(held), opened.serial, opened.to.text.clone()))
    });
    let Some((held, serial, typed)) = held else {
        return;
    };
    let press = s.press_kind(ADD, tx);
    if press == Press::Refused {
        return;
    }
    let now = s.app_clock_ms();
    let same = Review::of(&held, &s.data.page_current(now)).is_ok_and(|it| it == drawn.review);
    if !same {
        if let Some(opened) = opened_mut(s, window) {
            opened.all.ask_again();
        }
        s.wake_for_poll();
        return;
    }
    if !authorize(s, window, ADD, &drawn.review.operation(), press) {
        return;
    }
    let at = crate::gate::now(s);
    let check = Arc::new(());
    let job = permission_sign::start(
        &s.data.page_current(now),
        &held,
        &drawn.review,
        &check,
        &mut s.windows.get_mut(window).gate,
        at,
    );
    let id = source::next_write(s);
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    if !opened.state.add_sending(id, typed.trim()) {
        return;
    }
    let ready = job.and_then(|job| {
        let signer = s.page_signer(&job);
        let signer = signer.ok_or(NotSigned::Unsigned(SignError::Failed))?;
        Ok((job, signer))
    });
    match ready {
        Ok((job, signer)) => {
            if let Some(opened) = opened_mut(s, window) {
                opened.all.check_started(check);
            }
            let opening = opening(window, serial);
            s.sign_page(job, signer, opening);
        }
        Err(why) => not_signed(s, window, id, why),
    }
    tx.instant();
}

fn opening(window: WindowId, serial: u64) -> Opening {
    Opening {
        window,
        serial,
        asker: Asker::Rule,
    }
}

/// Sends what the person signed for `wanted` once more, exactly as it is,
/// without another check.
fn again(s: &mut App, window: WindowId, wanted: Wanted, signed: Arc<Publication>, tx: &mut Tx) {
    let [container] = signed.containers() else {
        return;
    };
    let operation = form_rules::add_signed_operation(&wanted.connection, &wanted.rule, container);
    if tx.key_repeat() || !s.allows(ADD, &operation, tx) {
        return;
    }
    let id = source::next_write(s);
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    let typed = opened.to.text.trim().to_owned();
    if !opened.state.add_sending(id, &typed) {
        return;
    }
    opened.all.adding();
    source::send_signed_rule(s, wanted, signed, id);
    tx.instant();
}

/// Says on the form why the press numbered `id` signed nothing.
fn not_signed(s: &mut App, window: WindowId, id: u64, why: NotSigned) {
    alfonso_core::log_line!("a rule for all computers: nothing was signed or sent: {why:?}");
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    let refused = |refusal| form_rules::add_line(&Err(refusal), None, "");
    let line = match why {
        NotSigned::Changed | NotSigned::Expired => Some(rules::line(CHANGED)),
        NotSigned::Unsigned(SignError::Cancelled) => refused(Refusal::Declined),
        NotSigned::NoKey | NotSigned::VaultTooOld | NotSigned::Unsigned(_) => {
            refused(Refusal::CheckUnavailable)
        }
        _ => refused(Refusal::Other),
    };
    match why {
        NotSigned::Changed | NotSigned::Expired => opened.all.ask_again(),
        _ => opened.all.check_ended(),
    }
    opened.state.add_ended(id, line);
}

/// Takes the checks that ended, and what became of the calls that publish.
pub(super) fn returned(s: &mut App, here: WindowId) -> bool {
    let mut changed = false;
    let mut later = Vec::new();
    for step in s.data.page_returned(Asker::Rule) {
        let Opening { window, serial, .. } = step.opening();
        if window != here && s.windows.has(window) {
            later.push(step);
            continue;
        }
        match step {
            Returned::Signed { result, .. } => {
                changed |= signed(s, window, serial, result.map(|it| *it));
            }
            // The rule is there all the same, and nothing goes again by
            // itself. What counts where is what the lists say, which are read
            // after every such call.
            Returned::Sent { outcome, .. } if outcome != Outcome::Taken => {
                alfonso_core::log_line!(
                    "a rule for all computers: it counts here, and publishing it ended {outcome:?}"
                );
            }
            Returned::Sent { .. } | Returned::Prepared { .. } => {}
        }
    }
    s.data.page_return_later(later);
    changed
}

/// The check for the dialog numbered `serial` ended.
fn signed(
    s: &mut App,
    window: WindowId,
    serial: u64,
    result: Option<permission_sign::SigningResult>,
) -> bool {
    if !s.windows.has(window) {
        return false;
    }
    let Some(opened) = opened(s, window).filter(|opened| opened.serial == serial) else {
        // Under another dialog, or carried to another window, the form can't
        // vouch for what stands on the screen, so nothing is signed.
        return away_ends(s, serial);
    };
    let (Some(id), Some(held), Some(wanted)) = (
        opened.state.adding(),
        opened.all.checking(),
        opened.all.wanted().cloned(),
    ) else {
        return false;
    };
    let now = s.app_clock_ms();
    let publication = match result {
        Some(result) => permission_sign::signed(&s.data.page_current(now), Some(held), result),
        None => Err(NotSigned::Unsigned(SignError::Failed)),
    };
    match publication {
        Ok(publication) => {
            if let Some(opened) = opened_mut(s, window) {
                opened.all.adding();
            }
            source::send_signed_rule(s, wanted, Arc::new(publication), id);
        }
        Err(why) => not_signed(s, window, id, why),
    }
    true
}

/// Ends the check of the dialog numbered `serial`, wherever it is now.
fn away_ends(s: &mut App, serial: u64) -> bool {
    let end = |dialog: &mut Dialog| {
        let Dialog::ConnectionRules(opened) = dialog else {
            return false;
        };
        let id = (opened.state.adding())
            .filter(|_| opened.serial == serial && opened.all.checking().is_some());
        id.is_some_and(|id| {
            opened.all.ask_again();
            opened.state.add_ended(id, Some(rules::line(CHANGED)))
        })
    };
    let mut ended = false;
    for window in s.windows.ids() {
        let state = s.windows.get_mut(window);
        Shown::apply(&mut state.dialog, |dialog| {
            let here = dialog.as_mut().is_some_and(end);
            ended |= here;
            here
        });
        Shown::apply(&mut state.covered_dialogs, |covered| {
            let here = covered.iter_mut().any(|(dialog, _)| end(dialog));
            ended |= here;
            here
        });
    }
    ended
}

/// Publishes what was signed once Service Connections has taken it, whether
/// or not its dialog is still there: until then it counts on this computer
/// alone. It goes once.
pub(super) fn publish_taken(s: &mut App, here: WindowId, event: &source::Event) {
    if let source::Event::SignedAdded {
        signed,
        answer: Ok(_),
        ..
    } = event
    {
        let serial = opened(s, here).map_or(0, |opened| opened.serial);
        s.publish_permissions(opening(here, serial), Arc::clone(signed), None);
    }
}

/// What the rule numbered `id` for `wanted` came to, sent with what was
/// `signed`. `tx` moves the keyboard; there is none while another dialog
/// covers this one.
pub(super) fn added(
    opened: &mut Opened,
    wanted: &Wanted,
    id: u64,
    signed: Arc<Publication>,
    answer: Result<Added, NotTaken>,
    tx: Option<&mut Tx>,
) -> bool {
    let (state, all): (_, &mut AllComputers) = (&mut opened.state, &mut opened.all);
    if state.adding() != Some(id) {
        return false;
    }
    let waits = |all: &mut AllComputers, words: &str| -> Option<AddLine> {
        all.keep(wanted, signed);
        Some(rules::line(words))
    };
    match answer {
        // "Unchanged" is the answer to one that arrived before: the rule is
        // there, and this press put it there.
        Ok(_) => {
            all.reset();
            state.add_answered(id, &Ok(Added::Added(String::new())));
            opened.to = TextEdit::default();
            if let Some(tx) = tx {
                crate::ui::focus_when_shown(tx, ADD_RULE);
            }
        }
        Err(NotTaken::Changed) => {
            all.ask_again();
            state.add_ended(id, Some(rules::line(CHANGED)));
        }
        Err(NotTaken::NotYet) => {
            let line = waits(all, NOT_YET);
            state.add_ended(id, line);
        }
        Err(NotTaken::Unanswered) => {
            let line = waits(all, UNANSWERED);
            state.add_ended(id, line);
            // It may be there, and then the list says so.
            state.read_again();
        }
        Err(NotTaken::Refused(refusal)) => {
            all.ask_again();
            state.add_answered(id, &Err(refusal));
        }
    }
    true
}
