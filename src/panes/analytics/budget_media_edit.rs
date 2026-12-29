//! What the Generated media section's controls do: Add rule… and a rule's
//! Edit open the media rule dialog in this window, its choices and typing
//! change only what the dialog shows, Done stages the rule it shows and
//! opens Review, Remove… stages the rule's removal and opens Review, and a
//! removed rule's Undo brings it back as saved. Every window shares one
//! draft and one media rule dialog (`spending::media::editor`), and every
//! press is checked again when it lands: one drawn before the dialog, the
//! draft or the settings changed does nothing.

use alfonso_core::panes::spending::editors::{OPEN_ELSEWHERE, Refusal, Ticket};
use alfonso_core::panes::spending::media::editor::{AmountField, Choices, Done};
use alfonso_core::panes::spending::media::exact_cents;
use alfonso_core::panes::spending::media::list::Slot;
use alfonso_core::panes::spending::media::record::Record;
use alfonso_core::panes::spending::media::view::Who;
use alfonso_core::panes::spending::money;
use alfonso_core::wire::settings::displayed;
use rune::{TextEdit, Tx};

use super::budget_edit::{self, draft_changed, editors};
use super::budget_media;
use crate::dialog::Dialog;
use crate::dialog::budget::Opened;
use crate::dialog::budget::media::Form;
use crate::shown::Shown;
use crate::source::settings_reads::Driver;
use crate::state::{App, Which, WindowId};

/// Why window `which` can't open the media rule dialog now; none when it
/// can.
pub(crate) fn blocked(s: &App, which: impl Which) -> Option<String> {
    let window = s.windows.id_of(which);
    if let Some(why) = budget_edit::edit_blocked(s, window) {
        return Some(why);
    }
    let me = Driver::owner(s, window);
    editors(s)
        .media()
        .filter(|dialog| dialog.window != me)
        .map(|_| OPEN_ELSEWHERE.to_owned())
}

/// The media rule dialog window `which` shows on top, opened with
/// `ticket`, while the shared record still holds it for that window.
pub(crate) fn form(s: &App, which: impl Which, ticket: Ticket) -> Option<&Form> {
    let window = s.windows.id_of(which);
    let me = Driver::owner(s, window);
    let held = editors(s)
        .media()
        .is_some_and(|dialog| dialog.window == me && dialog.ticket == ticket);
    match &*s.windows.get(window).dialog {
        Some(Dialog::Budget(opened)) if held => match &**opened {
            Opened::Media(form) if form.ticket == ticket => Some(form),
            _ => None,
        },
        _ => None,
    }
}

fn form_mut(s: &mut App, window: WindowId, ticket: Ticket) -> Option<&mut Form> {
    match &mut *s.windows.get_mut(window).dialog {
        Some(Dialog::Budget(opened)) => match &mut **opened {
            Opened::Media(form) if form.ticket == ticket => Some(form),
            _ => None,
        },
        _ => None,
    }
}

/// The text the amount field starts with: the amount the rule holds, as a
/// field writes whole cents ("20.00"), or with all its decimal places
/// when it was saved with more than two ("1.234").
fn amount_text(field: &AmountField) -> String {
    match field {
        AmountField::Opened(Some(value)) => {
            exact_cents(value).map_or_else(|| displayed(value), money::typed)
        }
        AmountField::Opened(None) => String::new(),
        AmountField::Typed(text) => text.clone(),
    }
}

/// Add rule… (`rule` none) or a rule's Edit: the media rule dialog opens in
/// this window on a new rule, or on the rule as the draft would leave it.
/// A press drawn while the section offered it, but that can't act now,
/// opens nothing.
pub(crate) fn open(s: &mut App, pane: u64, rule: Option<&str>, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if blocked(s, window).is_some() || s.windows.get(window).dialog.is_some() {
        return;
    }
    let shown = budget_media::shown(s);
    let allowed = match rule {
        None => shown.section.add.is_ok(),
        Some(id) => shown
            .section
            .rows
            .iter()
            .any(|row| row.id == id && row.slot == Slot::Edit(Ok(()))),
    };
    if !allowed {
        return;
    }
    let me = Driver::owner(s, window);
    let Ok(ticket) = s
        .panes
        .settings
        .budgets
        .open_media(me, rule, &s.data.settings)
    else {
        return;
    };
    let Some(dialog) = editors(s).media() else {
        return;
    };
    let form = Form {
        ticket,
        pane,
        who: dialog.choices.target.as_ref().map(Who::of),
        amount: TextEdit::new(amount_text(&dialog.choices.amount)),
        refused: None,
    };
    s.open_dialog(
        window,
        Dialog::Budget(Box::new(Opened::Media(Box::new(form)))),
    );
}

/// A choice in the dialog opened with `ticket`: only what it shows
/// changes, and nothing is staged.
pub(crate) fn pick(s: &mut App, ticket: Ticket, tx: &Tx, change: impl FnOnce(&mut Choices)) {
    let window = s.windows.id_of(tx.window_key());
    if form(s, window, ticket).is_none() || budget_edit::edit_blocked(s, window).is_some() {
        return;
    }
    let me = Driver::owner(s, window);
    let _ = s.panes.settings.budgets.pick_media(me, ticket, change);
    if let Some(form) = form_mut(s, window, ticket) {
        form.refused = None;
    }
}

/// Who's first menu: the kind of target. Everyone is a whole target; an
/// Alfonso, a project or a workspace waits for its name, unless the
/// target shown is already one of that kind.
pub(crate) fn pick_who(s: &mut App, ticket: Ticket, who: Who, tx: &Tx) {
    let window = s.windows.id_of(tx.window_key());
    if form(s, window, ticket).is_none() {
        return;
    }
    pick(s, ticket, tx, |choices| {
        if who == Who::Everyone {
            choices.target = Some(Who::Everyone.target(""));
        } else if choices.target.as_ref().map(Who::of) != Some(who) {
            choices.target = None;
        }
    });
    if let Some(form) = form_mut(s, window, ticket)
        && form.who != Some(who)
    {
        form.who = Some(who);
    }
}

/// What the amount field holds changed, typed in the dialog opened with
/// `ticket`.
pub(crate) fn typed(s: &mut App, window: WindowId, ticket: Ticket, text: String) {
    if form(s, window, ticket).is_none() || budget_edit::edit_blocked(s, window).is_some() {
        return;
    }
    let me = Driver::owner(s, window);
    let _ = s.panes.settings.budgets.pick_media(me, ticket, |choices| {
        choices.amount = AmountField::Typed(text)
    });
}

fn refuse(s: &mut App, window: WindowId, ticket: Ticket, why: String) {
    if let Some(form) = form_mut(s, window, ticket)
        && form.refused.as_ref() != Some(&why)
    {
        form.refused = Some(why);
    }
}

/// The rule a record holds for this target and kind, by id: the rule Done
/// just staged.
fn staged_id(record: Option<&Record>, choices: &Choices) -> Option<String> {
    let (target, covers) = (choices.target.as_ref()?, choices.covers?);
    record?
        .changes()
        .iter()
        .find(|change| {
            change.after.is_some() && change.target == *target && change.covers == covers
        })
        .map(|change| change.id.clone())
}

/// Done in the dialog opened with `ticket`: the rule it shows is staged in
/// the draft, all or nothing, and Review opens in this window; a rule left
/// as it was stages nothing and the dialog closes. Refused, the dialog
/// stays open and says why. It never saves.
pub(crate) fn done(s: &mut App, ticket: Ticket, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(pane) = form(s, window, ticket).map(|form| form.pane) else {
        return;
    };
    if let Some(why) = budget_edit::edit_blocked(s, window) {
        refuse(s, window, ticket, why);
        return;
    }
    let me = Driver::owner(s, window);
    let people = budget_media::people(s);
    let now = s.app_clock_ms();
    let choices = editors(s).media().map(|dialog| dialog.choices.clone());
    // The control the keyboard goes back to when nothing is staged: the
    // rule's Edit, or Add rule… for a new rule.
    let back_to = editors(s)
        .media()
        .and_then(|dialog| dialog.rule.as_deref())
        .map_or_else(
            || budget_media::add_key(pane),
            |id| budget_media::slot_key(pane, id),
        );
    let editors = &mut s.panes.settings.budgets;
    let mut outcome = Err(Refusal::Stale);
    Shown::apply(&mut s.data.settings, |state| {
        outcome = editors.media_done(
            me,
            ticket,
            state,
            &people.roster(),
            now,
            &mut alfonso_core::wire::outbox::new_id,
        );
        outcome == Ok(Done::Staged)
    });
    match outcome {
        Ok(Done::Staged) => {
            draft_changed(s);
            let staged = choices
                .as_ref()
                .and_then(|choices| staged_id(budget_media::record(s).as_ref(), choices));
            crate::dialog::close_now(s, tx);
            open_review(s, window, pane, staged, tx);
        }
        Ok(Done::NoChange) | Err(Refusal::Stale) => {
            crate::dialog::close_now(s, tx);
            crate::ui::focus_when_shown(tx, back_to);
        }
        Err(Refusal::Blocked(why)) => refuse(s, window, ticket, why),
    }
}

/// Review of the draft in this window, after the media dialog staged a
/// change: Back from it opens the dialog again on `rule` as staged.
fn open_review(s: &mut App, window: WindowId, pane: u64, rule: Option<String>, tx: &mut Tx) {
    budget_edit::review(s, pane, tx);
    if let Some(Dialog::Budget(opened)) = &mut *s.windows.get_mut(window).dialog
        && let Opened::Review { media, .. } = &mut **opened
    {
        *media = rule;
    } else {
        crate::ui::focus_when_shown(tx, super::budgets::review_key(pane));
    }
}

/// Remove… in the dialog opened with `ticket`: the rule's removal is staged
/// (or a rule not saved yet is taken back) and Review opens.
pub(crate) fn remove(s: &mut App, ticket: Ticket, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(pane) = form(s, window, ticket).map(|form| form.pane) else {
        return;
    };
    if let Some(why) = budget_edit::edit_blocked(s, window) {
        refuse(s, window, ticket, why);
        return;
    }
    let me = Driver::owner(s, window);
    let editors = &mut s.panes.settings.budgets;
    let mut outcome = Err(Refusal::Stale);
    Shown::apply(&mut s.data.settings, |state| {
        outcome = editors.media_remove(me, ticket, state);
        outcome == Ok(true)
    });
    match outcome {
        Ok(changed) => {
            if changed {
                draft_changed(s);
            }
            crate::dialog::close_now(s, tx);
            open_review(s, window, pane, None, tx);
        }
        Err(Refusal::Stale) => crate::dialog::close_now(s, tx),
        Err(Refusal::Blocked(why)) => refuse(s, window, ticket, why),
    }
}

/// Cancel, Escape or closing the dialog opened with `ticket` in window
/// `which`: what it was given goes, and the draft stays as it was.
pub(crate) fn cancel(s: &mut App, which: impl Which, ticket: Ticket) {
    let me = Driver::owner(s, which);
    if editors(s)
        .media()
        .is_some_and(|dialog| dialog.window == me && dialog.ticket == ticket)
    {
        let _ = s.panes.settings.budgets.cancel_media(me, ticket);
    }
}

/// Undo on rule `id`, which the draft removes: the saved rule comes back
/// and every other change stays. `drawn` is the record the list was drawn
/// over; a press drawn over another draft does nothing.
pub(crate) fn undo(s: &mut App, pane: u64, id: &str, drawn: Option<&Record>, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if budget_edit::edit_blocked(s, window).is_some() || s.windows.get(window).dialog.is_some() {
        return;
    }
    let editors = &mut s.panes.settings.budgets;
    let mut outcome = Err(Refusal::Stale);
    Shown::apply(&mut s.data.settings, |state| {
        outcome = editors.undo_media_removal(state, id, drawn);
        outcome == Ok(true)
    });
    if outcome == Ok(true) {
        draft_changed(s);
    }
    crate::ui::focus_when_shown(tx, budget_media::slot_key(pane, id));
}

/// Back in a Review that the media dialog's Done opened: the dialog opens
/// again on the rule as the draft now holds it.
pub(crate) fn reopen(s: &mut App, pane: u64, rule: &str, tx: &mut Tx) {
    open(s, pane, Some(rule), tx);
    if s.windows.get(tx.window_key()).dialog.is_none() {
        crate::ui::focus_when_shown(tx, budget_media::slot_key(pane, rule));
    }
}

/// A rule's amount: its facts open in this window, while the section shows
/// a balance for it.
pub(crate) fn open_facts(s: &mut App, pane: u64, id: &str, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if s.windows.get(window).dialog.is_some() {
        return;
    }
    let shown = budget_media::shown(s);
    if !shown
        .section
        .rows
        .iter()
        .any(|row| row.id == id && row.balance.is_some())
    {
        return;
    }
    s.open_dialog(
        window,
        Dialog::Budget(Box::new(Opened::Facts {
            rule: id.to_owned(),
            pane,
        })),
    );
}

/// Gives back the media rule dialog once it is gone from its window,
/// however it went. Says whether anything changed.
pub(crate) fn reconcile(s: &mut App) -> bool {
    let Some((owner, ticket)) = editors(s)
        .media()
        .map(|dialog| (dialog.window, dialog.ticket))
    else {
        return false;
    };
    let held = s
        .windows
        .numbered_id(owner.0)
        .is_some_and(|window| holds(s, window, ticket));
    if held {
        return false;
    }
    let _ = s.panes.settings.budgets.cancel_media(owner, ticket);
    true
}

/// Whether window `window` holds the media dialog opened with `ticket`, on
/// top or under another dialog.
fn holds(s: &App, window: WindowId, ticket: Ticket) -> bool {
    let state = s.windows.get(window);
    state
        .dialog
        .iter()
        .chain(state.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .any(|dialog| {
            matches!(dialog, Dialog::Budget(opened)
                if matches!(&**opened, Opened::Media(form) if form.ticket == ticket))
        })
}
