//! A connected Google Workspace or Slack row of a Catalog review, when a
//! plugin update under it asks for new permissions: the service's saved
//! accounts as a radio list with none picked, the line that adding the
//! permissions doesn't change which account the plugin uses, and Continue,
//! which waits for a pick. Core decides what is offered
//! (`alfonso_core::panes::catalog::review::rescope`); Continue starts the
//! sign-in through the Sign-ins & keys state, as a row's Sign in… does, and
//! a pick alone sends nothing.
//!
//! The accounts are a single choice, drawn with the review's own pick
//! lists' row: a round mark, the account over its label.

use alfonso_core::connect::{End, Need, Row};
use alfonso_core::panes::catalog::review::rescope::{self, Account, Offer};
use rune::{El, Tx, col};

use super::super::{actions, list};
use super::{need_key, rows, window_needs};
use crate::dialog::Dialog;
use crate::panes::ask_dialog::approval_view::{self as sheet_view, SMALL, picks};
use crate::shown::Shown;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{S4, S12};

/// The key of the account `id`'s radio under `need`'s row.
pub(crate) fn account_key(need: &Need, id: &str) -> String {
    format!("connect-{}-account-{id}", need_key(need))
}

/// The key of the Continue under `need`'s accounts.
pub(crate) fn continue_key(need: &Need) -> String {
    format!("connect-{}-rescope", need_key(need))
}

/// What `row` offers in window `window`: only a connected row of the
/// Catalog review the window's dialog shows, while no account took the new
/// permissions from it yet.
pub(super) fn offer(s: &App, window: WindowId, row: &Row) -> Option<Offer> {
    if row.end != End::Connected {
        return None;
    }
    let vault = &s.panes.sign_ins.vault;
    if vault.rescoped(&row.need).is_some() {
        return None;
    }
    match &*s.windows.get(window).dialog {
        Some(Dialog::CatalogReview(opened)) => opened
            .dialog
            .reviewed()
            .and_then(|shown| rescope::offer(shown.assessment(), &row.need, vault)),
        _ => None,
    }
}

/// The line a connected row shows once an account took the new
/// permissions from it: that account, named as the list names it.
pub(super) fn added(s: &App, row: &Row) -> Option<String> {
    if row.end != End::Connected {
        return None;
    }
    let vault = &s.panes.sign_ins.vault;
    let id = vault.rescoped(&row.need)?;
    let accounts = rescope::accounts(vault, &row.need.provider)?;
    let account = accounts.iter().find(|account| account.id == id)?;
    Some(rescope::added(&account.title))
}

/// The account picked under `need`'s row, as the list showed it then.
pub(in crate::panes::sign_ins) fn pick<'a>(s: &'a App, need: &Need) -> Option<&'a Account> {
    s.panes
        .sign_ins
        .connect
        .picks
        .iter()
        .find(|(open, _)| open == need)
        .map(|(_, account)| account)
}

/// Drops each pick that no open card shows, and each whose account the
/// Sign-ins & keys list no longer shows as it was when picked (gone, or
/// named otherwise), so Continue waits for a new pick. A list being read
/// again keeps the picks. Returns whether any went.
pub(super) fn forget_stale(s: &mut App, needs: &[Need]) -> bool {
    let state = Shown::peek(&s.panes.sign_ins);
    let stale = |(need, account): &(Need, Account)| {
        !needs.contains(need)
            || rescope::accounts(&state.vault, &need.provider)
                .is_some_and(|accounts| !accounts.contains(account))
    };
    if !state.connect.picks.iter().any(stale) {
        return false;
    }
    let kept: Vec<(Need, Account)> = state
        .connect
        .picks
        .iter()
        .filter(|pick| !stale(pick))
        .cloned()
        .collect();
    Shown::apply(&mut s.panes.sign_ins, |state| {
        state.connect.picks = kept;
        true
    });
    true
}

/// The line over the accounts, the accounts, the line under them and the
/// button `words`, which `press` answers once an account is picked, under
/// `need`'s row, each the room of a card's rows apart and all from
/// the row's text column, under the service's name. The accounts stand
/// closer together, as one list.
pub(in crate::panes::sign_ins) fn picker(
    s: &InWindow,
    need: &Need,
    offered: &[Account],
    tab: i32,
    words: &str,
    press: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    let p = &s.palette;
    let picked = pick(s, need).filter(|pick| offered.contains(pick));
    let waits = s.panes.sign_ins.vault.another_open(need);
    let mut accounts = col()
        .key(format!("connect-{}-accounts", need_key(need)))
        .w_full()
        .min_w(0.)
        .gap(S4)
        .role("radiogroup")
        .label(rescope::ACCOUNTS);
    for account in offered {
        let (owner, chosen) = (need.clone(), account.clone());
        accounts = accounts.child(picks::choice(
            s,
            account_key(need, &account.id),
            None,
            &account.title,
            account.subtitle.as_deref(),
            picked == Some(account),
            true,
            tab,
            move |s: &mut App, _: &mut Tx| choose(s, &owner, &chosen),
        ));
    }
    col()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .pl(super::draw::STEP_INSET)
        .pb(S12)
        .child(sheet_view::words(s, rescope::LEAD, SMALL, p.ink_3))
        .child(accounts)
        .child(sheet_view::words(s, rescope::NOTE, SMALL, p.ink_3))
        .children(waits.then(|| super::draw::another_open(s, super::draw::waits_key(need))))
        .child(
            rune::row().min_w(0.).center_y().child(
                list::command(
                    s,
                    words,
                    Weight::Primary,
                    Size::Form,
                    picked.is_some() && !waits,
                    press,
                )
                .press_on_return()
                .key(continue_key(need))
                .tab_index(tab),
            ),
        )
}

/// A press on an account: it becomes the pick under `need`'s row, as the
/// list shows it now. Nothing is sent.
fn choose(s: &mut App, need: &Need, account: &Account) {
    if pick(s, need) == Some(account) {
        return;
    }
    let need = need.clone();
    let account = account.clone();
    Shown::apply(&mut s.panes.sign_ins, |state| {
        let picks = &mut state.connect.picks;
        picks.retain(|(open, _)| *open != need);
        picks.push((need, account));
        true
    });
}

/// A press on Continue: signs in to the picked account again for the new
/// permissions, after checking at press time that the window's card still
/// shows this row connected, still offers these accounts and that the pick
/// still holds. Exactly the picked account and the offered permissions go
/// to the input gate and in the request.
pub(super) fn continue_rescope(s: &mut App, need: &Need, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let needs = window_needs(s, window);
    if !needs.contains(need) {
        return;
    }
    let Some(row) = rows(s, window, &needs)
        .rows
        .into_iter()
        .find(|row| row.need == *need)
    else {
        return;
    };
    let Some(offer) = offer(s, window, &row) else {
        return;
    };
    let Some(account) = offer.picked(pick(s, need)).cloned() else {
        return;
    };
    let name = row.name;
    let need = need.clone();
    let control = continue_key(&need);
    actions::control(s, &control, tx, move |state, input| {
        state
            .vault
            .start_rescope(&need, &name, &account.id, offer.scopes, input)
    });
}
