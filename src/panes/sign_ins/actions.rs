use alfonso_core::gate::Press;
use alfonso_core::hold::TICK;
use alfonso_core::sign_ins::rows::RowAction;
use alfonso_core::sign_ins::state::{
    Close, CopyFace, Effect, HomeCall, Input, RowKey, RowWrite, WriteKind, home_buttons,
};
use alfonso_core::sign_ins::uses::{self, Listing, Section};
use rune::{Key, KeyEvent, Mods, TextEdit, Tx};

use super::{State, TITLE, add, away, row_key, session, viewport_key};
use crate::{holder::pane_key, shown::Shown, state::App};

pub(super) struct Hold {
    timer: u64,
    next: f64,
    focus: String,
    key: Option<Key>,
    last_tick_ready: bool,
}

/// The listing the keyboard acts on: the one picked, else another of its
/// row's, else the open one, else the first, among the listings the search
/// leaves in sight, so a key never acts on a listing the search hides.
pub(super) fn picked(state: &State) -> Option<Listing> {
    let shown = super::search::listings(state);
    state
        .picked
        .clone()
        .filter(|at| state.vault.row_key(&at.id).is_some() && shown.contains(at))
        // A picked listing the search hides, or one the vault no longer
        // lists because the row lost that use, leaves the keyboard on
        // another listing of the same row.
        .or_else(|| {
            let id = &state.picked.as_ref()?.id;
            shown.iter().find(|at| at.id == *id).cloned()
        })
        .or_else(|| {
            let id = state.picked_row.as_deref()?;
            first_listing(state, id).filter(|at| shown.contains(at))
        })
        .or_else(|| opened(state).filter(|at| shown.contains(at)))
        .or_else(|| shown.first().cloned())
}

/// The sections that list the vault's row `id`, in the list's order.
fn sections_of(state: &State, id: &str) -> Vec<Section> {
    state
        .vault
        .rows()
        .and_then(|rows| rows.iter().find(|row| row.id == id))
        .map(uses::sections)
        .unwrap_or_default()
}

/// Whether `at` is one of its row's listings as the vault lists it now.
fn listed(state: &State, at: &Listing) -> bool {
    sections_of(state, &at.id).contains(&at.section)
}

/// The open listing: the vault's open row under the section the window
/// opened it in, or under its first section.
pub(super) fn opened(state: &State) -> Option<Listing> {
    let id = state.vault.opened_row()?;
    state
        .opened_in
        .clone()
        .filter(|at| at.id == id && listed(state, at))
        .or_else(|| first_listing(state, id))
}

/// The first listing of the vault's row `id`, for a press about the row
/// itself rather than one of its listings.
pub(super) fn first_listing(state: &State, id: &str) -> Option<Listing> {
    sections_of(state, id)
        .first()
        .map(|section| Listing::new(*section, id))
}

pub(super) fn pressed(s: &mut App, control: &str, tx: &Tx) -> Press {
    s.press_kind(control, tx)
}

pub(super) fn with_input(
    s: &mut App,
    press: Press,
    tx: &mut Tx,
    act: impl FnOnce(&mut State, Input<'_>) -> Option<Effect>,
) {
    let press = if tx.window_visible() && s.panes.sign_ins.run_effect.is_some() {
        press
    } else {
        Press::Refused
    };
    let now = crate::gate::now(s);
    let before = super::panel_focus(Shown::peek(&s.panes.sign_ins));
    let effect = act(
        &mut s.panes.sign_ins,
        Input {
            gate: &mut s.windows.get_mut(tx.window_key()).gate,
            press,
            now,
        },
    );
    super::sync_panel(s, before, tx);
    emit(s, effect, tx);
}

pub(super) fn control(
    s: &mut App,
    control: &str,
    tx: &mut Tx,
    act: impl FnOnce(&mut State, Input<'_>) -> Option<Effect>,
) {
    let press = pressed(s, control, tx);
    with_input(s, press, tx, act);
}

pub(super) fn emit(s: &mut App, effect: Option<Effect>, tx: &mut Tx) {
    let Some(effect) = effect else {
        return;
    };
    let can_act = tx.window_visible() && !s.windows.get(tx.window_key()).gate.looks_only();
    match effect {
        Effect::OpenPage(page) if can_act => {
            crate::panes::document::outside::web(s, page.as_str().into(), tx);
        }
        Effect::CopyText(text) if can_act => {
            crate::panes::document::outside::copy_text(s, text, tx);
        }
        Effect::OpenPage(_) | Effect::CopyText(_) => {}
        Effect::Write { .. } if !can_act => {}
        Effect::AtHome {
            call: HomeCall::Change { .. },
            ..
        } if !can_act => {}
        effect => {
            if can_act
                && let Effect::Write {
                    id,
                    kind: alfonso_core::sign_ins::state::WriteKind::Start,
                    ..
                } = &effect
            {
                super::mail::started(s, s.windows.id_of(tx.window_key()), *id);
            }
            let change = matches!(
                &effect,
                Effect::AtHome {
                    call: HomeCall::Change { .. },
                    ..
                }
            );
            if let Some(run) = s.panes.sign_ins.run_effect {
                run(s, effect, tx);
            }
            // The button that was pressed gives its place to the words about
            // the check, so the keyboard goes back to the list.
            if change && let Some(pane) = pane_in(s, tx) {
                crate::ui::focus(tx, pane_key(pane));
            }
        }
    }
}

/// The page's pane in the window `tx` runs in.
fn pane_in(s: &App, tx: &Tx) -> Option<u64> {
    s.shown_panes(tx.window_key())
        .into_iter()
        .find(|(_, component)| *component == alfonso_core::views::Component::SignIns)
        .map(|(pane, _)| pane)
}

fn select(s: &mut App, at: &Listing) {
    super::outside::unpick_below(s);
    if s.panes.sign_ins.picked_row.is_some() {
        s.panes.sign_ins.picked_row = None;
    }
    if s.panes.sign_ins.picked.as_ref() != Some(at) {
        // Leaving a listing lets go of what waits on the row there, even
        // for another listing of the same row.
        if let Some(old) = s.panes.sign_ins.picked.clone() {
            s.panes.sign_ins.vault.focus_left_row(&old.id);
        }
        s.panes.sign_ins.picked = Some(at.clone());
    }
}

/// Picks the listing `at` in pane `pane` and brings it into sight: for a
/// key that moves back to the vault's rows from what stands below them.
pub(super) fn pick_row(s: &mut App, pane: u64, at: &Listing, tx: &mut Tx) {
    select(s, at);
    tx.scroll_into_view_in(viewport_key(pane), row_key(pane, at));
}

/// A press on the listing `at` of the vault's row `row`: opens it, or
/// closes it when it is the open one.
pub(super) fn disclose(s: &mut App, pane: u64, at: &Listing, row: &RowKey, tx: &mut Tx) {
    if !current(&s.panes.sign_ins, at, row) {
        return;
    }
    select(s, at);
    if opened(&s.panes.sign_ins).as_ref() == Some(at) {
        close(s, Close::Row, tx);
    } else {
        open_listing(s, pane, at, tx);
    }
}

/// Whether `at` and `row` still name a listing of the vault's row as it is
/// now: an older row, or a section that no longer lists it, can't act. For a
/// login that another computer keeps, `row` may be its row there.
fn current(state: &State, at: &Listing, row: &RowKey) -> bool {
    let vault = &state.vault;
    let id = row.id();
    at.id == id
        && (vault.row_key(id).as_ref() == Some(row) || vault.home_key(id).as_ref() == Some(row))
        && listed(state, at)
}

/// Opens the listing `at`. When another listing of the same row is open,
/// what was readied there (a review, the plan picker, a hold, the monthly
/// limit's form) closes first, as it does for another row.
fn open_listing(s: &mut App, pane: u64, at: &Listing, tx: &mut Tx) -> bool {
    let state = &mut s.panes.sign_ins;
    let again = state.vault.opened_row() == Some(at.id.as_str());
    let opened = if again {
        state.vault.reopen_row(&at.id)
    } else {
        state.vault.open_row(&at.id)
    };
    if !opened {
        return false;
    }
    state.remove = None;
    state.tier = None;
    if state.opened_in.as_ref() != Some(at) {
        state.opened_in = Some(at.clone());
    }
    cancel_hold(s);
    if again {
        super::outside::close_limit_of(s, &at.id);
    }
    tx.scroll_into_view_in(
        viewport_key(pane),
        format!("{}-disclose", row_key(pane, at)),
    );
    true
}

pub(super) fn show_mail_row(s: &mut App, id: &str, tx: &mut Tx) -> bool {
    let Some((pane, listing)) = pane_in(s, tx).zip(first_listing(&s.panes.sign_ins, id)) else {
        return false;
    };
    if !super::search::listings(&s.panes.sign_ins).contains(&listing) {
        s.panes.sign_ins.search = TextEdit::default();
    }
    select(s, &listing);
    open_listing(s, pane, &listing, tx)
}

/// A press on a section's name in the sentence on an open listing of a
/// shared row: the row's listing under that section opens instead, picked
/// and brought into sight. A search hiding it is cleared first; one that
/// leaves it in sight stays.
pub(super) fn jump(s: &mut App, pane: u64, to: &Listing, row: &RowKey, tx: &mut Tx) {
    if !current(&s.panes.sign_ins, to, row) {
        return;
    }
    if !super::search::listings(&s.panes.sign_ins).contains(to) {
        s.panes.sign_ins.search = TextEdit::default();
    }
    select(s, to);
    if opened(&s.panes.sign_ins).as_ref() != Some(to) {
        open_listing(s, pane, to, tx);
    }
    tx.scroll_into_view_in(viewport_key(pane), row_key(pane, to));
    crate::ui::focus(tx, pane_key(pane));
}

fn close(s: &mut App, what: Close, tx: &mut Tx) {
    let press = pressed(s, "sign-ins-close", tx);
    with_input(s, press, tx, |state, input| {
        state.secret.clear();
        state.remove = None;
        state.tier = None;
        state.hold = None;
        state.vault.close(what, input)
    });
    let state = &s.panes.sign_ins;
    if state.vault.opened_row().is_none() && state.opened_in.is_some() {
        s.panes.sign_ins.opened_in = None;
    }
}

pub(super) fn cancel_panel(s: &mut App, pane: u64, tx: &mut Tx) {
    close(s, Close::Panel, tx);
    if s.panes.sign_ins.vault.panel().is_none() {
        crate::ui::focus(tx, panel_owner(pane));
    }
}

pub(super) fn escape_panel(s: &mut App, pane: u64, tx: &mut Tx) {
    if !tx.key_repeat() {
        close(s, Close::Escape, tx);
        if s.panes.sign_ins.vault.panel().is_none() {
            crate::ui::focus(tx, panel_owner(pane));
        }
    }
}

/// What has the keyboard once the sign-in step closes: the place's pane, or,
/// for the step drawn under an install card's row, the dialog.
fn panel_owner(pane: u64) -> String {
    if pane == super::connect::CARD_PANE {
        crate::dialog::SURFACE.to_owned()
    } else {
        pane_key(pane)
    }
}

/// A press on the button for `action` on the listing `at` of the vault's
/// row `row`, keyed `key`. A listing that is gone, or a row that changed
/// since it was drawn, can't act.
pub(super) fn action(
    s: &mut App,
    pane: u64,
    at: &Listing,
    row: &RowKey,
    action: &RowAction,
    key: &str,
    tx: &mut Tx,
) {
    if s.panes.sign_ins.vault.unrecognised() || !current(&s.panes.sign_ins, at, row) {
        return;
    }
    select(s, at);
    let prior_opening = opened(&s.panes.sign_ins);
    let open_here = prior_opening.as_ref() == Some(at);
    match action {
        RowAction::Remove if open_here && s.panes.sign_ins.vault.takes_change(row) => {
            if s.panes.sign_ins.remove.as_ref() != Some(row) {
                s.panes.sign_ins.remove = Some(row.clone());
            }
            crate::ui::focus(tx, super::detail::hold_key(pane, at, None));
            crate::ui::sight::show(tx, viewport_key(pane), super::detail::QUESTION_KEY);
        }
        RowAction::SetPlan => {
            let shows_plan = s
                .panes
                .sign_ins
                .vault
                .rows()
                .and_then(|rows| rows.iter().find(|one| one.id == at.id))
                .is_some_and(|one| uses::shows_plan(one, at.section));
            if open_here && shows_plan && s.panes.sign_ins.vault.open_plan_picker(row) {
                s.panes.sign_ins.tier = None;
                crate::ui::focus(tx, pane_key(pane));
                crate::ui::sight::show(tx, viewport_key(pane), super::detail::QUESTION_KEY);
            }
        }
        // Another one stands above the list, or in a row the search hides.
        RowAction::SignInAgain | RowAction::ReplaceKey if away::lead(s, key, tx) => {}
        _ => {
            let before = s.panes.sign_ins.vault.panel().map(|panel| panel.id());
            let press = pressed(s, key, tx);
            with_input(s, press, tx, |state, input| match action {
                RowAction::OpenPage(page) => state.vault.press_condition_page(row, page, input),
                RowAction::ClearCondition => {
                    state.vault.press_row(row, RowWrite::ClearCondition, input)
                }
                RowAction::TurnBackOn => state.vault.press_row(row, RowWrite::Reactivate, input),
                RowAction::SignInAgain | RowAction::ReplaceKey => {
                    let now = input.now;
                    let effect = state.vault.start_row(row, action.clone(), input);
                    if let Some(Effect::Write {
                        id,
                        kind: WriteKind::Start,
                        ..
                    }) = &effect
                        && pane != super::connect::CARD_PANE
                    {
                        super::row_feedback::started(
                            state,
                            at.clone(),
                            *id,
                            prior_opening,
                            super::row_feedback::From::Row(action.clone()),
                            now,
                        );
                    }
                    effect
                }
                RowAction::SignOut => state.vault.press_row(row, RowWrite::SignOut, input),
                RowAction::SetPlan | RowAction::Remove => None,
            });
            // A sign-in or a new key started from a listing shows its steps
            // under that listing, not under another of the same row.
            let state = &mut s.panes.sign_ins;
            if let Some(panel) = state.vault.panel()
                && Some(panel.id()) != before
                && panel.row_id() == Some(at.id.as_str())
                && state.opened_in.as_ref() != Some(at)
            {
                state.opened_in = Some(at.clone());
                state.remove = None;
            }
        }
    }
}

/// A press that keeps the vault's row `row`, listed at `at`, on this
/// computer alone (`keep`) or lets it sync again, on the control keyed
/// `control`: the row's own button, or the question's Keep only here. Core
/// sends the change once, through this window's gate, if the row is still
/// as it was drawn.
pub(super) fn mark(
    s: &mut App,
    at: &Listing,
    row: &RowKey,
    keep: bool,
    control: &str,
    tx: &mut Tx,
) {
    if s.panes.sign_ins.vault.unrecognised() || !current(&s.panes.sign_ins, at, row) {
        return;
    }
    let sync = super::sync_setting::on(s);
    let press = pressed(s, control, tx);
    with_input(s, press, tx, |state, input| {
        state.vault.press_this_computer_only(row, keep, sync, input)
    });
}

/// A press on Sign in again for the vault's login `id` on another page (the
/// status page's card), on the control keyed `control`: that login's
/// sign-in starts as its own row's Sign in again starts it, through the
/// same core step and this window's gate. Once it has started, the window
/// shows Sign-ins & keys on that row, where the sign-in's steps are drawn
/// (the browser page's progress, a code to copy or paste, a failure). A
/// press the gate refuses starts nothing and leaves the window where it is.
/// While another sign-in is open, the press shows that one instead.
pub(crate) fn sign_in_again(s: &mut App, id: &str, control: &str, tx: &mut Tx) {
    if away::lead(s, control, tx) {
        return;
    }
    let Some(row) = s.panes.sign_ins.vault.row_key(id) else {
        return;
    };
    start_and_show(s, &row, control, tx, |state, row, input| {
        state.vault.start_row(row, RowAction::SignInAgain, input)
    });
}

/// [`sign_in_again`] for the vault's row exactly as another page drew its
/// control for it, `row`: nothing starts unless the row is still the same,
/// a generic MCP server's address included. A sign-in that works can be made
/// again too, as in its own row once that is open.
pub(crate) fn sign_in_again_row(s: &mut App, row: &RowKey, control: &str, tx: &mut Tx) {
    if away::lead(s, control, tx) {
        return;
    }
    start_and_show(s, row, control, tx, |state, row, input| {
        state.vault.start_row_from_afar(row, input)
    });
}

/// Starts the sign-in of `row` with `start`, and shows the row once it has.
fn start_and_show(
    s: &mut App,
    row: &RowKey,
    control: &str,
    tx: &mut Tx,
    start: impl FnOnce(&mut State, &RowKey, Input<'_>) -> Option<Effect>,
) {
    let before = s.panes.sign_ins.vault.panel().map(|panel| panel.id());
    let press = pressed(s, control, tx);
    with_input(s, press, tx, |state, input| start(state, row, input));
    let started = s
        .panes
        .sign_ins
        .vault
        .panel()
        .is_some_and(|panel| Some(panel.id()) != before && panel.row_id() == Some(row.id()));
    if started {
        open_on(s, row.id(), tx);
    }
}

/// Shows Sign-ins & keys in the window `tx` runs in, with the vault's login
/// `id` picked and brought into sight: for a press on another page about
/// that login. The page names the row, not one of its listings, so the open
/// listing is picked when the row is open, and its first otherwise.
pub(crate) fn open_on(s: &mut App, id: &str, tx: &mut Tx) {
    let state = &s.panes.sign_ins;
    if state.vault.row_key(id).is_none() {
        return;
    }
    let Some(at) = opened(state)
        .filter(|at| at.id == id)
        .or_else(|| first_listing(state, id))
    else {
        return;
    };
    select(s, &at);
    s.press_view(TITLE, tx);
    if let Some((pane, _)) = s
        .shown_panes(tx.window_key())
        .into_iter()
        .find(|(_, component)| *component == alfonso_core::views::Component::SignIns)
    {
        tx.scroll_into_view_in(viewport_key(pane), row_key(pane, &at));
    }
}

/// [`open_on`], or the page alone where the vault lists no such login: for a
/// press on another page about a key that may be gone by now.
pub(crate) fn open_key(s: &mut App, id: Option<&str>, tx: &mut Tx) {
    match id.filter(|id| s.panes.sign_ins.vault.row_key(id).is_some()) {
        Some(id) => open_on(s, id, tx),
        None => s.press_view(TITLE, tx),
    }
}

pub(super) fn select_plan(s: &mut App, tier: &str) {
    if s.panes.sign_ins.tier.as_deref() != Some(tier) {
        s.panes.sign_ins.tier = Some(tier.into());
    }
}

pub(super) fn pick_plan(s: &mut App, row: &RowKey, tier: Option<&str>, tx: &mut Tx) {
    let press = pressed(s, "sign-ins-pick-plan", tx);
    if s.windows.get(tx.window_key()).gate.looks_only() || s.panes.sign_ins.run_effect.is_none() {
        return;
    }
    with_input(s, press, tx, |state, input| {
        state.tier = None;
        state.vault.pick_plan(row, tier, input)
    });
}

pub(super) fn begin_hold(
    s: &mut App,
    target: &super::detail::HoldTarget,
    button: &str,
    key: Option<Key>,
    press: Press,
    tx: &mut Tx,
) {
    if target.grant.is_none() && s.panes.sign_ins.remove.as_ref() != Some(&target.row) {
        return;
    }
    let old = s.panes.sign_ins.vault.hold_timer();
    with_input(s, press, tx, |state, input| match &target.grant {
        Some(grant) => state.vault.press_take_away(&target.row, grant, input),
        None => {
            let now = input.now;
            let note = state.vault.row_notice(target.row.id()).map(str::to_owned);
            let effect = state.vault.press_row(&target.row, RowWrite::Remove, input);
            super::row_feedback::removed(state, &effect, note, now);
            effect
        }
    });
    if let Some(timer) = s
        .panes
        .sign_ins
        .vault
        .hold_timer()
        .filter(|timer| Some(*timer) != old)
    {
        s.panes.sign_ins.hold = Some(Hold {
            timer,
            next: tx.clock() + TICK.as_secs_f64(),
            focus: button.into(),
            key,
            last_tick_ready: false,
        });
        crate::ui::focus(tx, button);
        tx.wake_after(TICK);
    } else if press == Press::Assistive && s.panes.sign_ins.vault.armed().is_some() {
        crate::ui::focus(tx, button);
    }
}

pub(super) fn release_hold(s: &mut App, key: Option<&Key>) -> bool {
    if s.panes
        .sign_ins
        .hold
        .as_ref()
        .is_some_and(|hold| hold.key.as_ref() == key)
    {
        s.panes.sign_ins.hold = None;
        s.panes.sign_ins.vault.release_hold();
        true
    } else {
        false
    }
}

pub(crate) fn release_key(s: &mut App, ev: &KeyEvent, _: &mut Tx) -> bool {
    release_hold(s, Some(&ev.key))
}

pub(super) fn cancel_hold(s: &mut App) {
    if s.panes.sign_ins.hold.is_some() {
        s.panes.sign_ins.hold = None;
        s.panes.sign_ins.vault.release_hold();
    }
}

pub(super) fn focus_lost(s: &mut App, button: &str) {
    if s.panes
        .sign_ins
        .hold
        .as_ref()
        .is_some_and(|hold| hold.focus == button)
    {
        cancel_hold(s);
    }
}

pub(super) fn progress(state: &State, button: &str) -> Option<f32> {
    (state.hold.as_ref()?.focus == button)
        .then(|| state.vault.hold_progress())
        .flatten()
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let view = Shown::peek(&s.panes.sign_ins);
    // A readied removal lasts while any window shows the place.
    let showing_anywhere = !super::windows_showing(s).is_empty();
    if let Some(target) = &view.remove
        && (!showing_anywhere || !view.vault.takes_change(target))
    {
        s.panes.sign_ins.remove = None;
        cancel_hold(s);
        return true;
    }
    // A readied row and a hold are where the person is, in the window used
    // last: only that window's own frame can tell whether its keyboard is
    // still on them, so another window's frame leaves them alone.
    if s.windows.id(tx.window_key()) != Some(s.last_used_window()) {
        return false;
    }
    let showing = s.view_of(tx.window_key()).template_name() == TITLE;
    if let Some((id, _)) = view.vault.armed() {
        // The listing it was readied on is the one picked.
        let at = picked(view).filter(|at| at.id == id);
        let in_row = showing
            && at.is_some_and(|at| {
                s.shown_panes(tx.window_key())
                    .iter()
                    .any(|(pane, component)| {
                        *component == alfonso_core::views::Component::SignIns
                            && (tx.focus_within(&row_key(*pane, &at))
                                || tx.focused() == Some(pane_key(*pane).as_str()))
                    })
            });
        if !in_row
            || !*s.windows.get(tx.window_key()).window_active
            || s.windows.get(tx.window_key()).dialog.is_some()
        {
            let id = id.to_owned();
            s.panes.sign_ins.vault.focus_left_row(&id);
            return true;
        }
    }
    let Some(hold) = &view.hold else {
        return false;
    };
    if !showing
        || !*s.windows.get(tx.window_key()).window_active
        || !tx.window_visible()
        || s.windows.get(tx.window_key()).dialog.is_some()
        || tx.focused() != Some(hold.focus.as_str())
        || view.vault.hold_timer() != Some(hold.timer)
    {
        s.panes.sign_ins.hold = None;
        s.panes.sign_ins.vault.release_hold();
        return true;
    }
    let now = tx.clock();
    if now + 0.000_1 < hold.next {
        tx.wake_after(std::time::Duration::from_secs_f64(hold.next - now));
        return false;
    }
    // Poll runs before Rune delivers releases. Give the deadline frame's
    // input a chance to let go before the last tick spends its authorization.
    if !hold.last_tick_ready && view.vault.hold_progress().is_some_and(|p| p > 0.98) {
        if let Some(hold) = &mut Shown::quiet(&mut s.panes.sign_ins).hold {
            hold.last_tick_ready = true;
        }
        tx.wake_after(std::time::Duration::ZERO);
        return false;
    }
    let timer = hold.timer;
    let gate_now = crate::gate::now(s);
    let note = view
        .remove
        .as_ref()
        .and_then(|row| view.vault.row_notice(row.id()))
        .map(str::to_owned);
    let effect = s.panes.sign_ins.vault.hold_tick(
        timer,
        &mut s.windows.get_mut(tx.window_key()).gate,
        gate_now,
    );
    super::row_feedback::removed(&mut s.panes.sign_ins, &effect, note, gate_now);
    if s.panes.sign_ins.vault.hold_timer() == Some(timer) {
        if let Some(hold) = Shown::quiet(&mut s.panes.sign_ins).hold.as_mut() {
            hold.next = now + TICK.as_secs_f64();
        }
        tx.wake_after(TICK);
    } else {
        s.panes.sign_ins.hold = None;
        if effect.is_some() {
            s.panes.sign_ins.remove = None;
        }
    }
    emit(s, effect, tx);
    true
}

pub(super) fn shortcut(action: &RowAction) -> (&'static str, &'static str) {
    match action {
        RowAction::OpenPage(_) => ("g", "open-page"),
        RowAction::ClearCondition => ("d", "clear-condition"),
        RowAction::TurnBackOn => ("t", "turn-back-on"),
        RowAction::SetPlan => ("p", "set-plan"),
        RowAction::SignInAgain => ("s", "sign-in-again"),
        RowAction::ReplaceKey => ("k", "replace-key"),
        RowAction::SignOut => ("o", "sign-out"),
        RowAction::Remove => ("r", "remove"),
    }
}

/// A condition's documented shortcut shares the window's key for pane letters.
pub(crate) fn condition_shortcut(s: &mut App, event: &KeyEvent, tx: &mut Tx) -> bool {
    if s.windows.get(tx.window_key()).dialog.is_some()
        || s.view_of(tx.window_key()).template_name() != TITLE
        || *s.windows.get(tx.window_key()).pane_letters
        || !matches!(&event.key, Key::Text(letter) if letter == "g")
    {
        return false;
    }
    s.windows
        .get(tx.window_key())
        .focused_pane
        .is_some_and(|pane| key(s, pane, event, tx))
}

pub(crate) fn key(s: &mut App, pane: u64, event: &KeyEvent, tx: &mut Tx) -> bool {
    if s.panes.sign_ins.secrets.selected {
        return super::secrets::key(s, event, tx);
    }
    // While the search field has the keyboard, every letter is typed into
    // it: none is a row's shortcut, not even the condition's `g`, which the
    // window hands here before the field sees it.
    if tx.focused() == Some(super::search::FIELD) {
        return false;
    }
    if event.mods != Mods::default() && crate::ui::typed::sign(event) != Some("/") {
        return false;
    }
    let view = &s.panes.sign_ins;
    let vault = &view.vault;
    // The sign-in Add started, and Add's list and forms, are the Add
    // dialog's, which takes its own keys; the page under it takes none of
    // them, here or in another window showing the place. While that dialog is
    // closed its sign-in stands above the list, and takes the keys it shows.
    let row_panel = vault.panel().is_some_and(|panel| !add::is_add(panel));
    if row_panel {
        return session::key(s, pane, event, tx);
    }
    if away::boxed(s).is_some() && session::key(s, pane, event, tx) {
        return true;
    }
    if super::search::slash(s, event, tx) {
        return true;
    }
    // What Service Connections adds: the limit's form, and after the
    // vault's rows the bots and the services that need no sign-in.
    if let Some(handled) = super::outside::key(s, pane, event, tx) {
        return handled;
    }
    let view = &s.panes.sign_ins;
    let vault = &view.vault;
    if event.key == Key::Escape {
        if tx.key_repeat() {
            return true;
        }
        if row_panel
            || vault.plan_picker_row().is_some()
            || vault.armed().is_some()
            || view.remove.is_some()
        {
            cancel_panel(s, pane, tx);
        } else if vault.opened_row().is_some() {
            close(s, Close::Row, tx);
        } else {
            return false;
        }
        return true;
    }
    if vault.plan_picker_row().is_some() {
        let Some((row, entry)) = vault.picked_plan_of() else {
            return false;
        };
        let row = row.clone();
        if tx.focused() == Some(pane_key(pane).as_str()) {
            let Some(prices) = entry
                .fusiform_provider_id
                .as_deref()
                .map(|id| vault.price_read(id))
            else {
                return false;
            };
            let Some(picker) = alfonso_core::sign_ins::plans::plan_picker(entry, prices) else {
                return false;
            };
            let current = entry.plan.as_ref().map(|plan| plan.tier.as_str());
            let at = view
                .tier
                .as_deref()
                .or(current)
                .and_then(|tier| picker.plans.iter().position(|plan| plan.tier == tier));
            match event.key {
                Key::Down | Key::Up => {
                    let n = picker.plans.len();
                    if n > 0 {
                        let next = match event.key {
                            Key::Down => at.map_or(0, |at| (at + 1).min(n - 1)),
                            _ => at.map_or(n - 1, |at| at.saturating_sub(1)),
                        };
                        let tier = picker.plans[next].tier.clone();
                        select_plan(s, &tier);
                    }
                    return true;
                }
                Key::Enter => {
                    if !tx.key_repeat()
                        && picker.can_set
                        && let Some(tier) = view
                            .tier
                            .as_deref()
                            .filter(|tier| Some(*tier) != current)
                            .map(str::to_owned)
                    {
                        pick_plan(s, &row, Some(&tier), tx);
                    }
                    return true;
                }
                _ => {}
            }
        }
        return false;
    }
    if let Some(row) = view.remove.clone().filter(|row| vault.takes_change(row)) {
        if matches!(&event.key, Key::Text(letter) if letter == "r") {
            // The review is drawn on the open listing; its hold is there.
            if !tx.key_repeat()
                && let Some(at) = opened(view).filter(|at| at.id == row.id())
            {
                let button = super::detail::hold_key(pane, &at, None);
                let press = pressed(s, &button, tx);
                begin_hold(
                    s,
                    &super::detail::HoldTarget { row, grant: None },
                    &button,
                    Some(event.key.clone()),
                    press,
                    tx,
                );
            }
            return true;
        }
        return false;
    }
    if matches!(event.key, Key::Down | Key::Up | Key::Home | Key::End) {
        // Every listing is a stop of its own, a key listed under two
        // sections included.
        let ordered = super::search::listings(view);
        if ordered.is_empty() {
            return false;
        }
        let Some(picked) = picked(view) else {
            return false;
        };
        let Some(at) = ordered.iter().position(|one| *one == picked) else {
            return false;
        };
        let next = match event.key {
            Key::Down => (at + 1).min(ordered.len() - 1),
            Key::Up => at.saturating_sub(1),
            Key::Home => 0,
            _ => ordered.len() - 1,
        };
        pick_row(s, pane, &ordered[next], tx);
        return true;
    }
    let Some(at) = picked(view) else {
        return false;
    };
    let Some(key) = vault.row_key(&at.id) else {
        return false;
    };
    let opened = opened(view).as_ref() == Some(&at);
    match &event.key {
        Key::Enter if tx.focused() == Some(pane_key(pane).as_str()) => {
            if !tx.key_repeat() {
                disclose(s, pane, &at, &key, tx);
            }
        }
        Key::Right if !opened => {
            if !tx.key_repeat() {
                disclose(s, pane, &at, &key, tx);
            }
        }
        Key::Left if opened => {
            if !tx.key_repeat() {
                close(s, Close::Row, tx);
            }
        }
        Key::Text(letter) if !vault.unrecognised() => {
            let Some(row) = vault
                .rows()
                .and_then(|rows| rows.iter().find(|row| row.id == at.id))
            else {
                return false;
            };
            let name = row
                .fusiform_provider_id
                .as_deref()
                .and_then(|id| vault.catalog_name(id));
            // Only the buttons the picked listing shows: a closed listing of
            // an open row offers what a closed row offers. The buttons of a
            // copy act on its login's own computer, and only while they
            // aren't grey.
            let (buttons, key) = match (row.home_computer.is_some(), vault.copy_face(row)) {
                (false, _) => (uses::buttons(row, at.section, opened, name), key),
                (true, CopyFace::Changes(changes)) if opened => {
                    let Some(key) = changes.key else {
                        return false;
                    };
                    (home_buttons(&changes.login, row, at.section, name), key)
                }
                (true, _) => return false,
            };
            let Some(selected) = buttons
                .into_iter()
                .find(|button| shortcut(&button.action).0 == letter)
            else {
                return false;
            };
            let control = super::detail::action_key(pane, &at, &selected.action);
            if !tx.key_repeat() {
                action(s, pane, &at, &key, &selected.action, &control, tx);
            }
        }
        _ => return false,
    }
    true
}
