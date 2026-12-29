//! Editing Budgets: a row's editor, the two rules, the bar pinned under the
//! list, and its Review. Every window shares one draft of the limits
//! (`spending::settings::key()`) and one record of who is editing it
//! (`spending::editors::Editors`, kept with the Settings state). What a
//! window has typed into its own fields, which row it has open and its
//! dialogs are that window's alone.
//!
//! A valid row is held in the draft as it is typed. Done, Return, Escape or
//! another row settles it, and the daemon's plan is asked for then, as a
//! check only: that plan never offers Apply. Review…, or the platform's
//! save shortcut, opens the review in this window, which takes the one
//! review there is for every window: no window edits the draft while it is
//! open. Only Apply in that review, pressed for the plan it shows, saves.

use alfonso_core::panes::settings::review::{Owner, PlanId, Waiting};
use alfonso_core::panes::settings::words as settings_words;
use alfonso_core::panes::spending::editors::{Editors, Refusal, Ticket, Unresolved};
use alfonso_core::panes::spending::{Scope, Span, review as words, settings as limits};
use alfonso_core::wire::settings::DraftKey;
use rune::{Key, KeyEvent, Tx};

use super::budget_shared::{self, restore};
use crate::dialog::Dialog;
use crate::dialog::budget::Opened;
use crate::shown::Shown;
use crate::source::settings_reads::Driver;
use crate::state::{App, Which, WindowId};

/// A row's two fields as the window that opened its editor holds them:
/// the editor they belong to, and each field's text once the person has
/// typed in it. A field not typed in shows what the saved settings hold.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Buffer {
    pub(crate) ticket: Ticket,
    pub(crate) typed: [Option<String>; 2],
}

/// The day's field and the month's.
pub(crate) const DAY: usize = 0;
pub(crate) const MONTH: usize = 1;

/// The draft Budgets edits, while this computer's Spending Tracker takes
/// its settings from here.
pub(crate) fn key(s: &App) -> Option<DraftKey> {
    alfonso_core::panes::settings::module_row(&s.data.settings, limits::MODULE)
        .filter(|row| row.gated)
        .map(|_| limits::key())
}

/// Every editor and the rules dialog open on the draft, in any window.
pub(crate) fn editors(s: &App) -> &Editors<Owner> {
    &s.panes.settings.budgets
}

/// Whether the rules dialog holds a choice that isn't in the draft yet.
pub(crate) fn rules_changed(s: &App) -> bool {
    let rules = editors(s).rules();
    rules.is_some_and(alfonso_core::panes::spending::editors::RulesDialog::changed)
}

fn owner(s: &App, which: impl Which) -> Owner {
    Driver::owner(s, which)
}

/// The window an editor or dialog of the draft was opened in, while it is
/// open.
fn window_of(s: &App, owner: Owner) -> Option<WindowId> {
    s.windows.numbered_id(owner.0)
}

/// The review a window's Review dialog shows, open or under another
/// dialog in that window.
fn bound(s: &App, window: WindowId) -> Option<PlanId> {
    let state = s.windows.get(window);
    state
        .dialog
        .iter()
        .chain(state.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .find_map(|dialog| match dialog {
            Dialog::Budget(opened) => opened.review_plan().cloned(),
            _ => None,
        })
}

/// Window `window`'s Budgets dialog while it is the one on top: only that
/// dialog's presses act. One covered by another dialog keeps what it holds
/// and waits until it is on top again.
fn on_top(s: &App, window: WindowId) -> Option<&Opened> {
    match &*s.windows.get(window).dialog {
        Some(Dialog::Budget(opened)) => Some(opened),
        _ => None,
    }
}

/// The Budgets pane whose Review dialog of `plan` is the one on top in
/// window `window`, if it is.
pub(crate) fn review_pane(s: &App, window: WindowId, plan: &PlanId) -> Option<u64> {
    match on_top(s, window)? {
        Opened::Review {
            plan: shown, pane, ..
        }
        | Opened::Restore { plan: shown, pane }
            if shown == plan =>
        {
            Some(*pane)
        }
        Opened::Named(form) if form.plan == *plan => Some(form.pane),
        _ => None,
    }
}

/// Whether window `window` holds the rules dialog opened with `ticket`, on
/// top or under another dialog.
fn holds_rules(s: &App, window: WindowId, ticket: Ticket) -> bool {
    let state = s.windows.get(window);
    state
        .dialog
        .iter()
        .chain(state.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .any(|dialog| {
            matches!(dialog, Dialog::Budget(opened)
                if matches!(**opened, Opened::Rules { ticket: open, .. } if open == ticket))
        })
}

/// The window whose Review dialog is open, and the review it shows. While
/// it is open no window changes the draft.
pub(crate) fn reviewing(s: &App) -> Option<(WindowId, PlanId)> {
    s.windows
        .ids()
        .into_iter()
        .find_map(|window| Some((window, bound(s, window)?)))
}

/// Whether window `window` holds one of Budgets' dialogs, open or under
/// another dialog: it keeps reading the limits until that dialog closes.
pub(crate) fn holds_dialog(s: &App, window: WindowId) -> bool {
    let state = s.windows.get(window);
    state
        .dialog
        .iter()
        .chain(state.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .any(|dialog| matches!(dialog, Dialog::Budget(_)))
}

/// The Analytics pane window `window` shows, if any.
pub(crate) fn pane_of(s: &App, window: WindowId) -> Option<u64> {
    s.view_of(window)
        .root
        .panes()
        .into_iter()
        .find(|(_, part)| *part == crate::views::Component::Analytics)
        .map(|(pane, _)| pane)
}

/// What window `which` holds of row `scope`'s editor, while that editor is
/// the window's own and still open.
pub(crate) fn buffer(s: &App, which: impl Which, scope: &Scope) -> Option<Buffer> {
    let buffer = s
        .windows
        .get(which)
        .panes
        .budgets
        .buffers
        .get(scope)
        .cloned()?;
    let editor = editors(s).editor(scope)?;
    (editor.window == owner(s, which) && editor.ticket == buffer.ticket).then_some(buffer)
}

fn set_buffer(s: &mut App, which: impl Which, scope: &Scope, buffer: Option<Buffer>) {
    let views = &s.windows.get(which).panes.budgets;
    let retired = |key: &(Scope, usize, Ticket)| {
        key.0 == *scope && buffer.as_ref().is_none_or(|buffer| buffer.ticket != key.2)
    };
    if views.buffers.get(scope) == buffer.as_ref() && !views.inputs.keys().any(retired) {
        return;
    }
    let views = &mut s.windows.get_mut(which).panes.budgets;
    // The fields' text and undo history go with the editor they were
    // typed into: an editor opened later starts from its own seed.
    views.inputs.retain(|key, _| !retired(key));
    match buffer {
        Some(buffer) => views.buffers.insert(scope.clone(), buffer),
        None => views.buffers.remove(scope),
    };
}

/// Tells the shared review that the draft changed: a plan asked for to
/// check the earlier draft is given back.
pub(crate) fn draft_changed(s: &mut App) {
    Driver::update_level_review(s, |review| review.draft_changed(&limits::key()));
}

/// Why window `which` can't change the draft now, in words for the
/// person; none when it can.
pub(crate) fn edit_blocked(s: &App, which: impl Which) -> Option<String> {
    edit_blocked_by(s, which, None)
}

/// As [`edit_blocked`], for a press in the review of `replacing` that
/// opens a new review in its place: that review alone doesn't stop it.
pub(crate) fn edit_blocked_by(
    s: &App,
    which: impl Which,
    replacing: Option<&PlanId>,
) -> Option<String> {
    let window = s.windows.id_of(which);
    if Driver::read_only(s, window) {
        return Some(words::LOOK_ONLY.into());
    }
    if let Err(why) = super::budgets::base(s).editing() {
        return Some(why.into());
    }
    let Some(key) = key(s) else {
        return Some(alfonso_core::panes::spending::base::BASE_UNREAD.into());
    };
    if Driver::level_review(&s.data).locked(&key) {
        return Waiting::Applying(key).notice(&s.data.settings, &s.data.module_names);
    }
    if restore::reserved(s, &key)
        || reviewing(s).is_some_and(|(reviewer, shown)| {
            reviewer != window || replacing.is_none_or(|replaced| *replaced != shown)
        })
    {
        return Some(words::REVIEW_ELSEWHERE.into());
    }
    None
}

/// The key of a field of row `scope`'s editor in `pane`.
pub(crate) fn field_key(pane: u64, scope: &Scope, at: usize) -> String {
    format!(
        "{}-{}",
        super::budgets::row_key(pane, scope),
        if at == DAY {
            "day-field"
        } else {
            "month-field"
        }
    )
}

/// The key of row `scope`'s Edit budget control in `pane`.
pub(crate) fn edit_key(pane: u64, scope: &Scope) -> String {
    format!("{}-edit", super::budgets::row_key(pane, scope))
}

/// The key of an open row's Done in `pane`.
pub(crate) fn done_key(pane: u64, scope: &Scope) -> String {
    format!("{}-done", super::budgets::row_key(pane, scope))
}

/// The key of an Alfonso's Use the default in `pane`.
pub(crate) fn use_default_key(pane: u64, scope: &Scope) -> String {
    format!("{}-use-default", super::budgets::row_key(pane, scope))
}

/// The key of an open row's line that says why its input isn't held.
pub(crate) fn error_key(pane: u64, scope: &Scope) -> String {
    format!("{}-error", super::budgets::row_key(pane, scope))
}

/// Puts the keyboard on the field of `scope`'s editor whose input isn't
/// held, and says whether there was one.
fn stay_on_unresolved(s: &App, pane: u64, scope: &Scope, tx: &mut Tx) -> bool {
    let Some(unresolved) = editors(s)
        .editor(scope)
        .and_then(|editor| editor.unresolved.as_ref())
    else {
        return false;
    };
    let at = match unresolved {
        Unresolved::Malformed {
            span: Span::Month, ..
        } => MONTH,
        _ => DAY,
    };
    crate::ui::focus_when_shown(tx, field_key(pane, scope, at));
    true
}

/// The rows window `which` has open.
fn open_rows(s: &App, which: impl Which) -> Vec<Scope> {
    let me = owner(s, which);
    editors(s)
        .editors()
        .filter(|(_, editor)| editor.window == me)
        .map(|(scope, _)| scope.clone())
        .collect()
}

/// Edit budget on `scope`'s row: its editor opens in this window, with
/// the keyboard in its day field. Another row this window has open closes
/// first, as Done closes it; one whose input isn't held keeps the keyboard.
pub(crate) fn open_row(s: &mut App, pane: u64, scope: &Scope, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if budget_shared::selected(s, window, pane) || edit_blocked(s, window).is_some() {
        return;
    }
    for other in open_rows(s, window) {
        if other != *scope && !finish(s, pane, &other, None, tx) {
            return;
        }
    }
    let me = owner(s, window);
    let opened = s.panes.settings.budgets.open(me, scope, &s.data.settings);
    let Ok(ticket) = opened else { return };
    if buffer(s, window, scope).is_none() {
        set_buffer(
            s,
            window,
            scope,
            Some(Buffer {
                ticket,
                typed: [None, None],
            }),
        );
    }
    settle(s, window);
    crate::ui::focus_when_shown(tx, field_key(pane, scope, DAY));
}

/// What one of an open row's fields holds changed, typed in window
/// `window` into the editor opened with `ticket`. A row whose fields both
/// read as amounts is held at once. Input for an editor that has since
/// closed, even one opened again on the same row, does nothing.
pub(crate) fn typed(
    s: &mut App,
    window: WindowId,
    scope: &Scope,
    ticket: Ticket,
    at: usize,
    text: String,
) {
    let Some(mut held) = buffer(s, window, scope).filter(|held| held.ticket == ticket) else {
        return;
    };
    if held.typed[at].as_deref() == Some(text.as_str()) || edit_blocked(s, window).is_some() {
        return;
    }
    held.typed[at] = Some(text);
    set_buffer(s, window, scope, Some(held.clone()));
    let me = owner(s, window);
    let editors = &mut s.panes.settings.budgets;
    let mut outcome = Err(Refusal::Stale);
    Shown::apply(&mut s.data.settings, |state| {
        outcome = editors.type_row(
            me,
            held.ticket,
            state,
            [held.typed[DAY].as_deref(), held.typed[MONTH].as_deref()],
        );
        outcome == Ok(true)
    });
    match outcome {
        Ok(true) => draft_changed(s),
        Ok(false) => {}
        Err(_) => set_buffer(s, window, scope, None),
    }
}

/// Closes `scope`'s editor keeping what it holds, as Done does, without
/// asking for a plan; false, with the keyboard on the field, when its
/// input isn't held. With a `ticket`, only the editor opened with it.
fn finish(s: &mut App, pane: u64, scope: &Scope, ticket: Option<Ticket>, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let Some(held) = buffer(s, window, scope) else {
        return true;
    };
    if ticket.is_some_and(|ticket| ticket != held.ticket) {
        return true;
    }
    let me = owner(s, window);
    match s.panes.settings.budgets.done(me, held.ticket) {
        Ok(()) | Err(Refusal::Stale) => {
            set_buffer(s, window, scope, None);
            true
        }
        Err(Refusal::Blocked(_)) => {
            stay_on_unresolved(s, pane, scope, tx);
            false
        }
    }
}

/// Done or Return in the row's editor opened with `ticket`: it closes
/// keeping what it holds, and the plan is asked for to check the draft. A
/// row whose input isn't held stays open on that field. A press for an
/// editor that has since closed does nothing.
pub(crate) fn done(s: &mut App, pane: u64, scope: &Scope, ticket: Ticket, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if budget_shared::selected(s, window, pane)
        || buffer(s, window, scope).is_none_or(|held| held.ticket != ticket)
    {
        return;
    }
    if finish(s, pane, scope, Some(ticket), tx) {
        settle(s, window);
        crate::ui::focus_when_shown(tx, edit_key(pane, scope));
    }
}

/// Escape in the row's editor opened with `ticket`: it closes as Done
/// does, except that input that isn't held puts the row back as the editor
/// found it, unless something else has changed the row since.
pub(crate) fn escape(s: &mut App, pane: u64, scope: &Scope, ticket: Ticket, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if budget_shared::selected(s, window, pane) {
        return;
    }
    let Some(held) = buffer(s, window, scope).filter(|held| held.ticket == ticket) else {
        return;
    };
    let me = owner(s, window);
    let editors = &mut s.panes.settings.budgets;
    let mut changed = false;
    Shown::apply(&mut s.data.settings, |state| {
        changed = editors.close(me, held.ticket, state) == Ok(true);
        changed
    });
    set_buffer(s, window, scope, None);
    if changed {
        draft_changed(s);
    }
    settle(s, window);
    crate::ui::focus_when_shown(tx, edit_key(pane, scope));
}

/// Use the default on an Alfonso's row, in its editor opened with
/// `ticket`: both its periods go back to the limit for every Alfonso, and
/// the row closes.
pub(crate) fn use_default(s: &mut App, pane: u64, scope: &Scope, ticket: Ticket, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if budget_shared::selected(s, window, pane)
        || buffer(s, window, scope).is_none_or(|held| held.ticket != ticket)
    {
        return;
    }
    typed(s, window, scope, ticket, DAY, String::new());
    typed(s, window, scope, ticket, MONTH, String::new());
    done(s, pane, scope, ticket, tx);
}

/// The check on settling: asks for the daemon's plan of the draft as it
/// stands, for window `window`, when no review holds the slot and nothing
/// typed is unfinished. Such a plan only checks; it never offers Apply. A
/// window that only looks asks for nothing.
fn settle(s: &mut App, window: WindowId) {
    let Some(key) = key(s) else { return };
    if Driver::read_only(s, window)
        || editors(s).review_blocked().is_some()
        || reviewing(s).is_some()
    {
        return;
    }
    let available = Driver::level_review(&s.data)
        .available(
            &s.data.settings,
            Driver::level_reads(&s.data),
            &key,
            owner(s, window),
        )
        .is_ok();
    if available {
        Driver::review_level(s, window, &key);
    }
}

/// How many values the draft changes, a switch back to the shared list
/// counted by the amounts it changes once the current read shows both
/// lists.
pub(crate) fn change_count(s: &App) -> usize {
    editors(s).change_count_with_reads(&s.data.settings, Driver::level_reads(&s.data))
}

/// Why window `which` can't open the review now, in words for the person;
/// none when Review… opens it. Input typed in this window that reads as
/// amounts doesn't stop it: the press settles that first.
pub(crate) fn review_blocked(s: &App, which: impl Which) -> Option<String> {
    review_blocked_by(s, which, None)
}

/// As [`review_blocked`], for a new review in place of `replacing`.
pub(crate) fn review_blocked_by(
    s: &App,
    which: impl Which,
    replacing: Option<&PlanId>,
) -> Option<String> {
    let which = s.windows.id_of(which);
    if let Some(why) = edit_blocked_by(s, which, replacing) {
        return Some(why);
    }
    let key = key(s)?;
    if let Some(why) = editors(s).review_blocked() {
        return Some(why);
    }
    let state = &s.data.settings;
    if !editors(s).revisions(state).is_empty() {
        return Some(settings_words::PLAN_BASE_CHANGED.into());
    }
    let review = Driver::level_review(&s.data);
    let me = owner(s, which);
    match review.available(state, Driver::level_reads(&s.data), &key, me) {
        Ok(()) => None,
        // This window's own check of the same draft is reused, and another
        // window's check gives way: neither is a review anyone has opened.
        Err(Waiting::Planning | Waiting::Open | Waiting::Elsewhere) => None,
        Err(Waiting::Busy) => Some(words::REVIEW_ELSEWHERE.into()),
        Err(Waiting::NoEdits) if change_count(s) > 0 => {
            Some(alfonso_core::panes::spending::draft::NOT_ADDED.into())
        }
        Err(why) => why.notice(state, &s.data.module_names),
    }
}

/// Why the last press on Review… opened nothing, or the review it opened was
/// put aside. The press may be tried again; the reason goes with the next
/// change or review.
pub(crate) fn set_aside(s: &App) -> Option<String> {
    let why = Driver::level_review(&s.data).set_aside(&key(s)?)?;
    Some(why.to_owned())
}

/// Why window `which` can't discard the draft now; none when it can.
pub(crate) fn discard_blocked(s: &App, which: impl Which) -> Option<String> {
    if let Some(why) = edit_blocked(s, which) {
        return Some(why);
    }
    editors(s)
        .discard_blocked(owner(s, which))
        .map(str::to_owned)
}

/// A plan asked for only to check the draft, which no Review dialog shows:
/// given back through the shared review, so this window can take the slot.
fn give_back_check(s: &mut App, key: &DraftKey) {
    let unsent = Driver::level_review(&s.data)
        .unsent()
        .filter(|plan| plan.key == *key)
        .cloned();
    if let Some(plan) = unsent
        && reviewing(s).is_none()
    {
        Driver::update_level_review(s, |review| {
            review.cancel(&plan);
        });
    }
}

/// Review… or the save shortcut in window `which`: settles this window's
/// open rows, then opens the review of the draft in this window, which
/// keeps the slot from now on while the plan is made. It never saves.
pub(crate) fn review(s: &mut App, pane: u64, tx: &mut Tx) {
    if budget_shared::selected(s, s.windows.id_of(tx.window_key()), pane) {
        return;
    }
    open_review(s, pane, tx, None, |plan| Opened::review(plan, pane));
}

/// Opens the review of the draft in window `tx`'s, as `make` words it for
/// the review's plan, once that plan is asked for; in place of the review
/// of `replacing` when that is the one this window shows. Says whether the
/// review opened. It never saves.
pub(crate) fn open_review(
    s: &mut App,
    pane: u64,
    tx: &mut Tx,
    replacing: Option<&PlanId>,
    make: impl FnOnce(PlanId) -> Opened,
) -> bool {
    let window = s.windows.id_of(tx.window_key());
    // An Apply press under way keeps its Review dialog exactly as it was.
    if edit_blocked_by(s, window, replacing).is_some()
        || Driver::level_review(&s.data).chained().is_some()
    {
        return false;
    }
    let Some(key) = key(s) else { return false };
    for scope in open_rows(s, window) {
        if !finish(s, pane, &scope, None, tx) {
            return false;
        }
    }
    if review_blocked_by(s, window, replacing).is_some() {
        return false;
    }
    let me = owner(s, window);
    let own_check = Driver::level_review(&s.data)
        .unsent()
        .filter(|plan| plan.key == key && plan.owner == me)
        .cloned();
    if own_check.is_none() {
        give_back_check(s, &key);
    }
    // Every other editor closes, keeping what it holds, and their windows'
    // queued presses do nothing.
    if !s.panes.settings.budgets.reserved() {
        return false;
    }
    let plan = match own_check {
        Some(plan) => plan,
        None => {
            Driver::review_level(s, window, &key);
            match Driver::level_review(&s.data)
                .unsent()
                .filter(|plan| plan.key == key && plan.owner == me)
            {
                Some(plan) => plan.clone(),
                None => return false,
            }
        }
    };
    s.open_dialog(window, Dialog::Budget(Box::new(make(plan.clone()))));
    if bound(s, window).as_ref() == Some(&plan) {
        s.panes.settings.budget_review = Some(plan);
        return true;
    }
    false
}

/// Whether `ev` is the platform's save shortcut: ⌘S on a Mac, Ctrl+S
/// elsewhere.
pub(crate) fn save_shortcut(ev: &KeyEvent) -> bool {
    let mods = ev.mods;
    let other = if cfg!(target_os = "macos") {
        mods.ctrl
    } else {
        mods.logo
    };
    matches!(ev.key, Key::Command(key) if key.eq_ignore_ascii_case(&'s'))
        && !mods.shift
        && !mods.alt
        && !other
}

/// The save shortcut on Budgets: it opens the review as Review… does, or
/// where Review… waits, puts the keyboard on a field of this window whose
/// input isn't held. It never saves.
pub(crate) fn shortcut(s: &mut App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !save_shortcut(ev) || !super::budgets::shown_in(s, tx.window_key()) {
        return false;
    }
    if tx.key_repeat() {
        return true;
    }
    let window = s.windows.id_of(tx.window_key());
    if super::budget_shared::selected(s, window, pane) {
        super::budget_shared::shortcut(s, window, pane, tx);
        return true;
    }
    if review_blocked(s, window).is_some() {
        for scope in open_rows(s, window) {
            if stay_on_unresolved(s, pane, &scope, tx) {
                break;
            }
        }
        return true;
    }
    review(s, pane, tx);
    true
}

/// Discard: drops every change in the draft. Every window's editors and
/// the rules dialog close, and their queued presses do nothing.
pub(crate) fn discard(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if budget_shared::selected(s, window, pane) || discard_blocked(s, window).is_some() {
        return;
    }
    let Some(key) = key(s) else { return };
    give_back_check(s, &key);
    if !Driver::discard_draft(s, window, &key) && s.data.settings.drafts.contains_key(&key) {
        return;
    }
    s.panes.settings.budgets.discarded();
    for other in s.windows.ids() {
        let views = &s.windows.get(other).panes.budgets;
        if !views.buffers.is_empty() || !views.inputs.is_empty() {
            let views = &mut s.windows.get_mut(other).panes.budgets;
            views.buffers.clear();
            views.inputs.clear();
        }
    }
    crate::ui::focus(tx, crate::holder::pane_key(pane));
}

/// Apply in the Review dialog drawn for `plan`: the plan's approval, sent
/// through the input gate, once. A press from a dialog of an earlier
/// review, of another window, or of a review another dialog now covers,
/// sends nothing.
pub(crate) fn apply(s: &mut App, plan: &PlanId, control: &str, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if !review_on_top(s, window, plan)
        || matches!(on_top(s, window), Some(Opened::Restore { .. })) && !restore::can_apply(s, plan)
    {
        return;
    }
    let approve = Driver::level_review(&s.data)
        .card(
            &s.data.settings,
            Driver::level_reads(&s.data),
            &plan.key,
            plan.owner,
        )
        .filter(|card| card.id == *plan)
        .and_then(|card| card.approve);
    if let Some(approve) = approve.filter(|approve| approve.plan == *plan) {
        Driver::approve_level(s, plan, control, approve.operation, tx);
    }
}

/// The Review dialog of `plan` in window `window` is closing (Back, its
/// close button, Escape): a review not yet sent is given back, and the
/// draft can be edited and reviewed again.
pub(crate) fn release(s: &mut App, plan: &PlanId, tx: &Tx) {
    if Driver::level_review(&s.data).unsent() == Some(plan) {
        Driver::cancel_level(s, plan, tx);
    }
    if s.panes.settings.budget_review.as_ref() == Some(plan) {
        s.panes.settings.budget_review = None;
    }
}

/// Gives back what a Budgets dialog held once the dialog is gone from its
/// window, however it went: closed, replaced by another dialog, or cleared
/// from under one, or its window closed. A rules dialog's unconfirmed
/// choices go, and a review it never sent is given back; an Apply already
/// sent is left to finish. A dialog still open, on top or covered, keeps
/// what it holds. Says whether anything changed.
pub(crate) fn reconcile(s: &mut App) -> bool {
    let mut changed = super::budget_media_edit::reconcile(s);
    if let Some(rules) = editors(s).rules() {
        let (owner, ticket) = (rules.window, rules.ticket);
        if window_of(s, owner).is_none_or(|window| !holds_rules(s, window, ticket)) {
            let _ = s.panes.settings.budgets.cancel_rules(owner, ticket);
            changed = true;
        }
    }
    if let Some(plan) = s.panes.settings.budget_review.clone()
        && window_of(s, plan.owner).is_none_or(|window| bound(s, window).as_ref() != Some(&plan))
    {
        if Driver::level_review(&s.data).unsent() == Some(&plan) {
            Driver::update_level_review(s, |review| {
                review.cancel(&plan);
            });
        }
        s.panes.settings.budget_review = None;
        changed = true;
    }
    changed |= super::budget_named::reconcile(s);
    let plan = s.panes.settings.budget_review.clone();
    changed |= restore::reconcile(s, plan.as_ref());
    changed
}

/// Budget rules…: the dialog of the two rules opens in this window with
/// the draft's choices, or where unchanged, the saved ones.
pub(crate) fn open_rules(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if budget_shared::selected(s, window, pane) || edit_blocked(s, window).is_some() {
        return;
    }
    let second = super::budgets::second_computer(s);
    let me = owner(s, window);
    let opened = s
        .panes
        .settings
        .budgets
        .open_rules(me, &s.data.settings, second);
    if let Ok(ticket) = opened {
        s.open_dialog(
            window,
            Dialog::Budget(Box::new(Opened::rules(ticket, pane))),
        );
    }
}

/// Whether window `which`'s top dialog is the rules dialog opened with
/// `ticket`: its presses act only then.
pub(crate) fn rules_on_top(s: &App, which: impl Which, ticket: Ticket) -> bool {
    let window = s.windows.id_of(which);
    matches!(on_top(s, window), Some(Opened::Rules { ticket: open, .. }) if *open == ticket)
}

/// Whether window `which`'s top dialog is the Review of `plan`: its
/// presses act only then.
pub(crate) fn review_on_top(s: &App, which: impl Which, plan: &PlanId) -> bool {
    let window = s.windows.id_of(which);
    on_top(s, window).and_then(Opened::review_plan) == Some(plan)
}

/// A choice picked in the rules dialog opened with `ticket`.
pub(crate) fn pick(s: &mut App, ticket: Ticket, path: &'static str, choice: &str, tx: &Tx) {
    if !rules_on_top(s, tx.window_key(), ticket) {
        return;
    }
    let me = owner(s, tx.window_key());
    let _ = s.panes.settings.budgets.pick(me, ticket, path, choice);
}

/// Done in the rules dialog: the changed choices are held in the draft,
/// both or neither, and the dialog closes. It never saves. Refused, the
/// dialog stays open and says why. A press from a rules dialog that isn't
/// on top holds nothing.
pub(crate) fn rules_done(s: &mut App, ticket: Ticket, tx: &mut Tx) -> Result<(), String> {
    let window = s.windows.id_of(tx.window_key());
    if !rules_on_top(s, window, ticket) {
        return Ok(());
    }
    if edit_blocked(s, window).is_some() {
        return Err(words::LOOK_ONLY.into());
    }
    let me = owner(s, window);
    let editors = &mut s.panes.settings.budgets;
    let mut outcome = Err(Refusal::Stale);
    Shown::apply(&mut s.data.settings, |state| {
        outcome = editors.rules_done(me, ticket, state);
        outcome == Ok(true)
    });
    match outcome {
        Ok(changed) => {
            if changed {
                draft_changed(s);
            }
            settle(s, window);
            Ok(())
        }
        Err(Refusal::Stale) => Ok(()),
        Err(Refusal::Blocked(why)) => Err(why),
    }
}

/// Cancel, Escape or closing the rules dialog: its choices go.
pub(crate) fn cancel_rules(s: &mut App, ticket: Ticket, tx: &Tx) {
    let me = owner(s, tx.window_key());
    if editors(s)
        .rules()
        .is_some_and(|dialog| dialog.window == me && dialog.ticket == ticket)
    {
        let _ = s.panes.settings.budgets.cancel_rules(me, ticket);
    }
}

/// Keeps the draft's editors to the windows that may hold them, at each
/// poll of window `tx`'s: a window that closed, or that may now only look,
/// resolves its editors as Escape does and its rules dialog closes without
/// holding anything. This window's dialog closes once what it showed is
/// over, and its fields forget editors that closed elsewhere. Says whether
/// anything changed.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let mut changed = reconcile(s);
    // An Apply press that started new one-off amounts goes on, or stops,
    // in the window it was made in.
    changed |= Driver::poll_chain(s, tx);
    // Check an Alfonso takes its answers, and lets go of a check that is
    // no longer current.
    changed |= crate::dialog::budget::check::poll(s, tx);
    let gone: std::collections::BTreeSet<Owner> = editors(s)
        .editors()
        .map(|(_, editor)| editor.window)
        .chain(editors(s).rules().map(|dialog| dialog.window))
        .chain(editors(s).media().map(|dialog| dialog.window))
        .filter(|owner| window_of(s, *owner).is_none_or(|window| Driver::read_only(s, window)))
        .collect();
    for owner in gone {
        let editors = &mut s.panes.settings.budgets;
        let mut draft = false;
        Shown::apply(&mut s.data.settings, |state| {
            draft = editors.close_window(owner, state);
            draft
        });
        if draft {
            draft_changed(s);
        }
        changed = true;
    }
    // Rows a save took, or that changed under their record, are no longer
    // the person's changes.
    if editors(s).outdated(Shown::peek(&s.data.settings)) {
        let editors = &mut s.panes.settings.budgets;
        editors.prune(Shown::peek(&s.data.settings));
        changed = true;
    }
    let stale: Vec<Scope> = s
        .windows
        .get(window)
        .panes
        .budgets
        .buffers
        .keys()
        .filter(|scope| buffer(s, window, scope).is_none())
        .cloned()
        .collect();
    for scope in stale {
        set_buffer(s, window, &scope, None);
        changed = true;
    }
    // Field text kept for an editor that is no longer this window's open
    // one goes, so a later editor never starts from it.
    let views = &s.windows.get(window).panes.budgets;
    let live = |key: &(Scope, usize, Ticket)| {
        views
            .buffers
            .get(&key.0)
            .is_some_and(|held| held.ticket == key.2)
    };
    if !views.inputs.keys().all(live) {
        let held = views.buffers.clone();
        s.windows
            .get_mut(window)
            .panes
            .budgets
            .inputs
            .retain(|key, _| held.get(&key.0).is_some_and(|held| held.ticket == key.2));
        changed = true;
    }
    if dialog_over(s, window) {
        crate::dialog::close_now(s, tx);
        changed = true;
    }
    // A picture's place on the page, once its window has a frame.
    if !s.windows.get(window).panes.budgets.landing.is_empty()
        && let Some(pane) = pane_of(s, window)
    {
        let landing = std::mem::take(&mut s.windows.get_mut(window).panes.budgets.landing);
        if let Some(part) = landing.section {
            tx.scroll_key_to(super::budgets::heading_key(pane, part), 0.);
        }
        if let Some(field) = landing.field {
            crate::ui::focus_when_shown(tx, field);
        }
    }
    changed
}

/// Whether window `window`'s Budgets dialog shows something that is over:
/// a rules dialog closed elsewhere (a discard, or this window may now only
/// look), or a review that was saved, or whose window may now only look.
fn dialog_over(s: &App, window: WindowId) -> bool {
    let Some(Dialog::Budget(opened)) = &*s.windows.get(window).dialog else {
        return false;
    };
    let me = owner(s, window);
    match &**opened {
        Opened::Rules { ticket, .. } => !editors(s)
            .rules()
            .is_some_and(|dialog| dialog.window == me && dialog.ticket == *ticket),
        // The media dialog closed elsewhere: a discard, a review that took
        // the draft, a change under it, or this window may now only look.
        Opened::Media(form) => !editors(s)
            .media()
            .is_some_and(|dialog| dialog.window == me && dialog.ticket == form.ticket),
        // A rule's facts last while the section shows its balance.
        Opened::Facts { rule, .. } => !super::budget_media::shown(s)
            .section
            .rows
            .iter()
            .any(|row| row.id == *rule && row.balance.is_some()),
        Opened::Check(_) => false,
        Opened::Shared(_) => false,
        Opened::Review { plan, .. } | Opened::Restore { plan, .. } => review_over(s, window, plan),
        Opened::Named(form) => review_over(s, window, &form.plan),
    }
}

/// Whether the review of `plan` in window `window` is over: saved, or its
/// window may now only look and its plan isn't being made.
fn review_over(s: &App, window: WindowId, plan: &PlanId) -> bool {
    let review = Driver::level_review(&s.data);
    let saved = !s.data.settings.drafts.contains_key(&plan.key)
        && !review.locked(&plan.key)
        && review.unsent() != Some(plan);
    Driver::read_only(s, window) && review.unsent() != Some(plan) || saved
}

/// The values the draft changes, with the name of each one's row.
pub(crate) fn changes(s: &App) -> Vec<words::Change> {
    words::changes(&s.data.settings, editors(s))
}

#[cfg(test)]
tests_in! { analytics:
    #[path = "budget_edit_tests.rs"]
    mod tests;
}

#[cfg(test)]
tests_in! { analytics:
    #[path = "budget_chain_tests.rs"]
    mod chain_tests;
}
