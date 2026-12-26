//! The part that adds the permissions a plugin needs to a saved sign-in: its
//! button or the accounts to pick from, the sign-in's steps while it runs,
//! and the line that says how it stands. Core decides what each of them is
//! (`alfonso_core::sign_ins::add_permission`).
//!
//! A place draws the parts where they fit it and says what it asks for. It
//! hands over the way to ask that again, which the press uses: only what the
//! frame showed is ever sent, and only while the place still asks for it.

use alfonso_core::panes::catalog::review::rescope::Account;
use alfonso_core::sign_ins::add_permission::{self as rules, Ask, Phase};
use rune::{El, Tx};

use super::connect::{asks_about_account, rescope, session_for};
use super::{actions, away, list};
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{Size, Weight};

/// How the place's button looks and where its Tab order has it.
pub(crate) struct Button {
    pub(crate) key: String,
    pub(crate) weight: Weight,
    pub(crate) size: Size,
    /// None in a pane, which has no order of its own.
    pub(crate) tab: Option<i32>,
}

/// What a place draws for one ask.
pub(crate) struct Part {
    /// How the sign-in stands; none before a press. Where it names what is
    /// missing itself, or nothing is, `named` says so.
    pub(crate) line: Option<String>,
    pub(crate) named: bool,
    pub(crate) button: Option<El>,
    /// The saved accounts with the button under them, where the person picks.
    pub(crate) accounts: Option<El>,
    /// What the sign-in under way asks of the person.
    pub(crate) step: Option<El>,
}

/// The part for `ask`. `now` is what the place asks for at the moment of a
/// press.
pub(crate) fn part(
    s: &InWindow,
    ask: &Ask,
    button: Button,
    now: impl Fn(&App, WindowId) -> Option<Ask> + Clone + 'static,
) -> Part {
    let phase = rules::phase(ask, &s.panes.sign_ins.vault);
    let offers = phase.offers(ask);
    let step = matches!(
        phase,
        Phase::Running(_) | Phase::Failed(_) | Phase::Question
    )
    .then(|| session_for(s, &ask.need))
    .flatten();
    let accounts = (offers && ask.picks).then(|| {
        let (drawn, now) = (ask.clone(), now.clone());
        rescope::picker(
            s,
            &ask.need,
            &ask.accounts,
            button.tab.unwrap_or_default(),
            rules::ADD_PERMISSION,
            move |s: &mut App, tx: &mut Tx| {
                let picked = rescope::pick(s, &drawn.need)
                    .filter(|pick| drawn.accounts.contains(pick))
                    .cloned();
                if let Some(account) = picked {
                    let control = rescope::continue_key(&drawn.need);
                    pressed(s, &drawn, &account, &control, &now, tx);
                }
            },
        )
    });
    let only = ask.accounts.first().filter(|_| offers && !ask.picks);
    let press = only.map(|account| {
        let (drawn, account, control) = (ask.clone(), account.clone(), button.key.clone());
        let vault = &s.panes.sign_ins.vault;
        // The vault takes one sign-in or new key at a time. In a pane a press
        // shows the one that is open, unless a form in Flows holds it; a
        // dialog says so on the row, and its button waits.
        let enabled = match button.tab {
            Some(_) => !vault.another_open(&ask.need),
            None => !vault.flow_key_busy(),
        };
        let press = list::command(
            s,
            rules::ADD_PERMISSION,
            button.weight,
            button.size,
            enabled,
            move |s: &mut App, tx: &mut Tx| pressed(s, &drawn, &account, &control, &now, tx),
        )
        .press_on_return()
        .key(button.key);
        match button.tab {
            Some(tab) => press.tab_index(tab),
            None => press,
        }
    });
    Part {
        line: phase.line().map(str::to_owned),
        named: !phase.leaves_them_unnamed(),
        button: press,
        accounts,
        step,
    }
}

/// A press on Add permission, on `control`, drawn for `account` in `drawn`:
/// signs in again to that very account for exactly those permissions. It
/// starts nothing where the place no longer asks for the very same, or while
/// the part has a sign-in under way. While another one is open, the press
/// shows that one instead.
fn pressed(
    s: &mut App,
    drawn: &Ask,
    account: &Account,
    control: &str,
    now: &impl Fn(&App, WindowId) -> Option<Ask>,
    tx: &mut Tx,
) {
    let window = s.windows.id_of(tx.window_key());
    if now(s, window).as_ref() != Some(drawn)
        || asks_about_account(s, &drawn.need)
        || !rules::phase(drawn, &s.panes.sign_ins.vault).offers(drawn)
    {
        return;
    }
    // A dialog's button can't be pressed while another sign-in is open, and
    // the dialog stays where a press gets here all the same.
    if s.windows.get(window).dialog.is_none() && away::lead(s, control, tx) {
        return;
    }
    actions::control(s, control, tx, |state, input| {
        state.vault.start_add_permission(
            &drawn.need,
            drawn.at.name(),
            &account.id,
            drawn.scopes.clone(),
            input,
        )
    });
}

/// Delivers a press drawn for `drawn`'s one account, as such a press reaches
/// the app after something changed.
#[cfg(test)]
pub(crate) fn press_drawn(
    s: &mut App,
    drawn: &Ask,
    control: &str,
    now: impl Fn(&App, WindowId) -> Option<Ask>,
    tx: &mut Tx,
) {
    let account = drawn.accounts[0].clone();
    pressed(s, drawn, &account, control, &now, tx);
}
