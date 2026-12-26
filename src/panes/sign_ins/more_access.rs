//! The button of an approval card that asks for more access at a service: it
//! opens the saved sign-in again, with every permission the card lists, and
//! is the first of the card's answers. The person signs in on the service's
//! page, the vault saves the sign-in, and the module that filed the card
//! checks it and closes the card. Core words each step
//! (`alfonso_core::panes::ask_dialog::approval::more_access`); the sign-in is
//! the Sign-ins & keys state's own.
//!
//! The sign-in belongs to the card, not to the dialog: it goes on when the
//! dialog closes, and the card opened again shows where it stands. So the
//! Sign-ins & keys route stays open while one is under way, and how one ended
//! is kept here until its card changes, leaves or is pressed again. Meanwhile
//! the Sign-ins & keys place shows it as it shows an install card's.

use alfonso_core::panes::ask_dialog as ask_rules;
use alfonso_core::panes::ask_dialog::approval::more_access::{
    self as rules, ACCESS_ADDED, Endings, Standing,
};
use alfonso_core::sign_ins::state::{CardEnding, Effect, Panel, PanelPhase, WriteId};
use alfonso_core::sign_ins::words;
use alfonso_core::wire::consent::Card;
use alfonso_core::wire::consent::sign_in::SignIn;
use alfonso_core::wire::login::Mode;
use alfonso_core::wire::login::create::GOOGLE_WORKSPACE;
use rune::{El, Tx, col, row};

pub(crate) mod samples;

use super::{actions, connect, list};
use crate::dialog::Dialog;
use crate::panes::ask_dialog::approval_view::{self as sheet_view, SMALL};
use crate::panes::ask_dialog::{Opened, sight};
use crate::shown::Shown;
use crate::state::{App, InWindow, WindowId};
use crate::ui::icon;

/// The button that opens the sign-in.
pub(crate) const BUTTON: &str = "more-access";
pub(crate) const OPEN_AGAIN: &str = "more-access-open-again";
pub(crate) const STOP: &str = "more-access-stop";
/// The button's tab stop, right before the card's own answers.
const TAB: i32 = 98;

/// What the cards' sign-ins leave behind, whichever window shows them.
#[derive(Default)]
pub(crate) struct Cards {
    endings: Endings,
    /// The start whose page was opened by itself last: each start opens its
    /// page once.
    page_opened: Option<WriteId>,
}

/// The waiting card the dialog over `window` shows and its button, on this
/// computer's own list: a paired computer's sign-in is on that computer.
fn button_in(s: &App, window: WindowId) -> Option<(&Card, &SignIn)> {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(window).dialog else {
        return None;
    };
    if !opened.connects_here(s) {
        return None;
    }
    let card = s.data.approvals.cards.get(&opened.id)?;
    rules::button(card).map(|sign_in| (card, sign_in))
}

/// The card whose sign-in is under way, by its id.
pub(super) fn under_way(state: &super::State) -> Option<&str> {
    state.vault.panel().and_then(Panel::card)
}

/// Whether the route to the vault stays open for a card: one with a button is
/// open in some window, or a card's sign-in is under way.
pub(super) fn wants_vault(s: &App) -> bool {
    under_way(Shown::peek(&s.panes.sign_ins)).is_some()
        || s.windows
            .ids()
            .into_iter()
            .any(|window| button_in(s, window).is_some())
}

/// Whether the dialog over `window` shows the card whose sign-in is `panel`.
pub(super) fn shows(s: &App, window: WindowId, panel: &Panel) -> bool {
    button_in(s, window).is_some_and(|(card, _)| panel.card() == Some(card.id.as_str()))
}

/// The service `card` is about, by its title or the name the vault's list has
/// for the saved sign-in.
fn service(s: &App, card: &Card, sign_in: &SignIn) -> Option<String> {
    let vault = &Shown::peek(&s.panes.sign_ins).vault;
    let listed = vault
        .rows()
        .and_then(|rows| rows.iter().find(|row| row.id == sign_in.id))
        .map(|row| vault.names().name(row));
    rules::service(card, listed)
}

/// Follows a card's sign-in: opens its page once the vault gave it, keeps how
/// it ended, and lets go of what belongs to a card that no longer waits or
/// asks for something else now. Returns whether anything drawn changed.
pub(super) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    open_page_once(s, tx);
    let now = crate::gate::now(s);
    let state = Shown::peek(&s.panes.sign_ins);
    let cards = &s.data.approvals.cards;
    let left = under_way(state)
        .filter(|card| {
            !cards
                .get(*card)
                .is_some_and(|card| rules::button(card).is_some())
        })
        .map(str::to_owned);
    if left.is_none()
        && !state.vault.card_ending_due()
        && !state.more_access.endings.due(cards, now)
    {
        return false;
    }
    let before = super::panel_focus(state);
    let state = &mut *s.panes.sign_ins;
    if let Some(card) = &left {
        state.vault.leave_card(card);
    }
    let mut ended = None;
    if let Some((id, how)) = state.vault.take_card_ending()
        && let Some(card) = cards.get(&id)
    {
        ended = Some((id, how == CardEnding::Saved));
        state.more_access.endings.keep(card, how, now);
    }
    state.more_access.endings.settle(cards, now);
    super::sync_panel(s, before, tx);
    if let Some((id, saved)) = ended {
        if saved {
            wake_for_the_check(s, tx);
        }
        follow_keyboard(s, &id, saved, tx);
    }
    true
}

/// Opens the page of a card's sign-in when the vault's answer to its press
/// brings one, in the person's browser, once for each start. The code a
/// person types on another page shows first, so its page waits for a press.
fn open_page_once(s: &mut App, tx: &mut Tx) {
    if !tx.window_visible() || s.windows.get(tx.window_key()).gate.looks_only() {
        return;
    }
    let state = Shown::peek(&s.panes.sign_ins);
    let Some(panel) = state.vault.panel().filter(|panel| panel.card().is_some()) else {
        return;
    };
    if !matches!(
        panel.phase(),
        PanelPhase::Live(Mode::Loopback | Mode::Paste)
    ) || state.more_access.page_opened == Some(panel.id())
    {
        return;
    }
    let (id, page) = (panel.id(), panel.page());
    Shown::quiet(&mut s.panes.sign_ins).more_access.page_opened = Some(id);
    actions::emit(s, page.map(Effect::OpenPage), tx);
}

/// Wakes the app once, when the check of a saved sign-in has had its time.
fn wake_for_the_check(s: &App, tx: &mut Tx) {
    match s.live.as_ref() {
        Some(live) => live.wake_in(rules::CHECK_FOR),
        None => tx.wake_after(rules::CHECK_FOR),
    }
}

/// The controls the person used while the sign-in was under way are gone. If
/// the keyboard was on one, it moves to the button that is back, or to the
/// dialog while the sign-in is checked.
fn follow_keyboard(s: &App, id: &str, saved: bool, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if !button_in(s, window).is_some_and(|(card, _)| card.id == id)
        || !matches!(tx.focused(), Some(OPEN_AGAIN | STOP))
    {
        return;
    }
    if saved {
        crate::ui::focus(tx, crate::dialog::SURFACE);
    } else {
        crate::ui::focus_when_shown(tx, BUTTON);
    }
}

/// The card's button: starts the sign-in `drawn`, which the button of card
/// `id` was drawn for, through the input gate, and once. Nothing starts while
/// another sign-in is open, nor when the card asks for something else by now.
fn press(s: &mut App, id: &str, drawn: &SignIn, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let Some((card, sign_in)) = button_in(s, window)
        .filter(|(card, _)| card.id == id)
        .and_then(|(card, _)| Some((card, rules::pressed(card, drawn)?)))
    else {
        return;
    };
    if sight::unread(s, window) {
        return;
    }
    let name = service(s, card, sign_in).unwrap_or_else(|| rules::UNNAMED.into());
    let (card, sign_in) = (card.id.clone(), sign_in.clone());
    actions::control(s, BUTTON, tx, move |state, input| {
        let effect = state.vault.start_for_card(&card, &name, &sign_in, input)?;
        state.more_access.endings.forget(&card);
        Some(effect)
    });
    if under_way(Shown::peek(&s.panes.sign_ins)) == Some(id) {
        crate::ui::focus_when_shown(tx, OPEN_AGAIN);
    }
}

/// Stop waiting: the vault's sign-in is cancelled as Cancel cancels any
/// other, and the button is back with the keyboard on it.
fn stop(s: &mut App, id: &str, tx: &mut Tx) {
    if tx.key_repeat() || under_way(Shown::peek(&s.panes.sign_ins)) != Some(id) {
        return;
    }
    actions::cancel_panel(s, connect::CARD_PANE, tx);
    if Shown::peek(&s.panes.sign_ins).vault.panel().is_none() {
        crate::ui::focus_when_shown(tx, BUTTON);
    }
}

fn open_again(s: &mut App, id: WriteId, tx: &mut Tx) {
    actions::control(s, OPEN_AGAIN, tx, |state, input| {
        state.vault.press_page(id, input)
    });
}

/// Whether the first answer of the card `opened` shows is its sign-in, with
/// number 1, so that the card's own answers follow it. It keeps that place
/// once the card has left the list, and no other card and no paired
/// computer's has one.
pub(crate) fn first(s: &App, opened: &Opened) -> bool {
    opened.opened_here()
        && s.data.approvals.computer_of(&opened.id).is_none()
        && opened
            .approval_card
            .borrow()
            .as_ref()
            .is_some_and(|card| card.sign_in.is_some())
}

/// [`first`] for the card the dialog over the window `which` shows.
pub(crate) fn first_in(s: &App, which: impl crate::state::Which) -> bool {
    matches!(&*s.windows.get(which).dialog, Some(Dialog::Ask(opened)) if first(s, opened))
}

/// The number key of the first answer: a press on it, while it takes one.
pub(crate) fn number_key(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let drawn = match &*s.windows.get(window).dialog {
        Some(Dialog::Ask(opened)) => opened
            .approval_card
            .borrow()
            .as_ref()
            .and_then(|card| Some((card.id.clone(), card.sign_in.as_deref()?.clone()))),
        _ => None,
    };
    let state = Shown::peek(&s.panes.sign_ins);
    if let Some((id, drawn)) = drawn
        && state.vault.may_start_for_card()
        && state.more_access.endings.standing(&id) != Some(Standing::Checking)
    {
        if sight::unread(s, window) {
            sight::scroll_on(s, tx);
        } else {
            press(s, &id, &drawn, tx);
        }
    }
}

/// The logo of the service the card `opened` shows is about: the one its row
/// in Sign-ins & keys has, or Google's own. None where the app has none.
pub(crate) fn logo(s: &InWindow, opened: &Opened) -> Option<El> {
    const SIDE: f32 = 16.;
    let held = opened.approval_card.borrow();
    let sign_in = held.as_ref()?.sign_in.as_deref()?;
    let vault = &s.panes.sign_ins.vault;
    let row = vault
        .rows()
        .and_then(|rows| rows.iter().find(|row| row.id == sign_in.id));
    row.and_then(|row| list::picture(s, row, SIDE))
        .or_else(|| {
            (sign_in.provider == GOOGLE_WORKSPACE).then(|| {
                crate::ui::icon(
                    &crate::panes::computers::desktop::GOOGLE,
                    SIDE,
                    s.palette.ink,
                )
            })
        })
        .map(|logo| logo.a11y_hidden())
}

/// The first answer of the card `opened` shows, in the box every answer has:
/// the button, and in its place the sign-in under way, how it ended, and that
/// the access is there. What is under its words changes; its height doesn't,
/// so the answers below stay where they are. On a paired computer's card it
/// says where to do it. None for any other card.
pub(crate) fn answer(s: &InWindow, opened: &Opened) -> Option<El> {
    let held = opened.approval_card.borrow();
    let card = held.as_ref()?;
    let sign_in = card.sign_in.as_deref()?;
    if s.data.approvals.computer_of(&card.id).is_some() {
        let computer = sheet_view::computer_name(s, &card.id)?;
        return Some(sheet_view::sections::elsewhere(
            s,
            &rules::elsewhere(&computer),
        ));
    }
    if !first(s, opened) {
        return None;
    }
    let p = &s.palette;
    let fonso = card
        .agent
        .as_deref()
        .and_then(|id| s.model.agent(id))
        .map(|agent| agent.name.as_str());
    let service = service(s, card, sign_in);
    let state = &s.panes.sign_ins;
    if s.data.approvals.access_added(&card.id) {
        return Some(status_row(
            s,
            icon(&crate::icons::CIRCLE_CHECK, 16., p.ok),
            ACCESS_ADDED,
            quiet_line(s, &rules::goes_on(fonso)),
        ));
    }
    if let Some(panel) = state.vault.panel().filter(|panel| shows(s, s.id(), panel)) {
        return Some(match panel.phase() {
            PanelPhase::Starting | PanelPhase::Live(Mode::Loopback) => status_row(
                s,
                icon(&sheet_view::sections::SENDING_RING, 16., p.ink_2),
                &rules::waiting(service.as_deref()),
                while_waiting(s, card, panel),
            ),
            // The page has a code to bring back or to type, or another
            // account was used: the sign-in's own step says and takes it.
            _ => col().key("more-access-step").w_full().min_w(0.).children(
                panel
                    .connect()
                    .and_then(|need| connect::session_for(s, need)),
            ),
        });
    }
    let standing = state.more_access.endings.standing(&card.id);
    if standing == Some(Standing::Checking) {
        return Some(status_row(
            s,
            icon(&sheet_view::sections::SENDING_RING, 16., p.ink_2),
            rules::CHECKING,
            quiet_line(s, rules::SAVED),
        ));
    }
    let waits = rules::button(card).is_some() && s.data.approvals.cards.contains_key(&card.id);
    // Signing in gives the access the card lists, so it waits until the end of
    // the card was in sight, as any answer that allows something does.
    let unread = waits && state.vault.may_start_for_card() && opened.sight.waits();
    let ready = waits && state.vault.may_start_for_card() && !unread;
    let (line, ink) = match standing {
        Some(Standing::Again { line, failed }) => {
            (line.to_owned(), if failed { p.danger } else { p.ink_2 })
        }
        _ if waits && state.vault.unrecognised() => (words::UNRECOGNISED_TITLE.into(), p.ink_2),
        _ if waits && (state.vault.sign_in_open() || state.vault.flow_key_busy()) => {
            (rules::ANOTHER_OPEN.into(), p.ink_2)
        }
        _ => (rules::what_it_does(service.as_deref(), fonso), p.ink_2),
    };
    let number = ask_rules::option_number(0);
    let (id, drawn) = (card.id.clone(), sign_in.clone());
    let button = sheet_view::sections::answer_box(p, p.rule)
        .key(BUTTON)
        .role("button")
        .label(format!("{}, {number}, {line}", sign_in.label))
        .focusable(ready)
        .press_on_return()
        .disabled(!ready)
        .tab_index(TAB)
        .hover_border(p.rule_2)
        .cursor(crate::ui::hand_if(ready))
        .child(icon(&crate::icons::SHIELD_CHECK, 16., p.ink_2))
        .child(
            words_of(s, &sign_in.label).child(
                sheet_view::words(s, &line, SMALL, ink)
                    .key("more-access-line")
                    .role("status"),
            ),
        )
        .children(ready.then(|| crate::ui::key_cap_in(number, p.ink_3, p)))
        .on_press(move |s: &mut App, tx: &mut Tx| press(s, &id, &drawn, tx));
    Some(if ready {
        button
    } else if unread {
        sight::quiet(button, &sign_in.label).opacity(0.4)
    } else {
        button.opacity(0.4)
    })
}

/// A row that takes no press, in the button's place: a sign, what is
/// happening, and a line under it.
fn status_row(s: &App, sign: El, title: &str, below: El) -> El {
    sheet_view::sections::answer_box(&s.palette, s.palette.rule)
        .key("more-access-row")
        .child(sign.a11y_hidden())
        .child(words_of(s, title).child(below))
}

/// The words of the row, `title` in the weight every answer's label has.
fn words_of(s: &App, title: &str) -> El {
    col().min_w(0.).grow(1.).shrink().child(
        sheet_view::words(s, title, crate::ui::scale::ANSWER, s.palette.ink)
            .key("more-access-status")
            .role("status"),
    )
}

fn quiet_line(s: &App, line: &str) -> El {
    sheet_view::words(s, line, SMALL, s.palette.ink_2)
}

/// The two controls under the wait, on the line the button's words had. The
/// page can be opened again once the vault gave its address.
fn while_waiting(s: &App, card: &Card, panel: &Panel) -> El {
    let (id, start) = (card.id.clone(), panel.id());
    let link = |key: &'static str, words: &'static str, ready: bool, at: i32| {
        let p = &s.palette;
        row()
            .key(key)
            .role("button")
            .label_static(words)
            .focusable(ready)
            .press_on_return()
            .disabled(!ready)
            .tab_index(at)
            .cursor(crate::ui::hand_if(ready))
            .radius(crate::ui::scale::RADIUS_CONTROL)
            .child(sheet_view::words(
                s,
                words,
                SMALL,
                if ready { p.link_ink } else { p.ink_3 },
            ))
    };
    row()
        .min_w(0.)
        .gap(crate::ui::scale::S16)
        .child(
            link(OPEN_AGAIN, rules::OPEN_AGAIN, panel.page().is_some(), TAB)
                .on_press(move |s: &mut App, tx: &mut Tx| open_again(s, start, tx)),
        )
        .child(
            link(STOP, rules::STOP, true, TAB + 1)
                .on_press(move |s: &mut App, tx: &mut Tx| stop(s, &id, tx)),
        )
}

/// Delivers a press on the button drawn for `drawn` straight to its handler,
/// so a test can show what a press for an older card does.
#[cfg(test)]
pub(super) fn press_as_drawn(s: &mut App, id: &str, drawn: &SignIn, tx: &mut Tx) {
    press(s, id, drawn, tx);
}
