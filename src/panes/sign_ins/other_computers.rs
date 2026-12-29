use alfonso_core::pane_keys::{self, Hints};
use alfonso_core::sign_ins::other_computers::{self as words, HiddenWords};
use alfonso_core::sign_ins::rows::RowAction;
use alfonso_core::sign_ins::search::finds_lost_login;
use alfonso_core::sign_ins::state::State as Vault;
use alfonso_core::sign_ins::uses::Listing;
use alfonso_core::sign_ins::{provider_tile, words::SIGN_IN_AGAIN};
use alfonso_core::spoken;
use alfonso_core::wire::connectors::{Connector, LostLogin};
use rune::{El, Tx, col, el, row};

use super::outside::{self, Below};
use super::{actions, add, list, row_key, search, session, viewport_key};
use crate::panes::flows::line;
use crate::state::{App, InWindow};
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{S2, S4, S6, S8, S10, S12, SIGN_IN_ROW_FACTS, SIGN_IN_ROW_TITLE};
use crate::ui::{REGULAR, SEMIBOLD};

const ADD_ANOTHER: &str = "Add another account…";
const DISMISS: &str = "Dismiss";
/// The letter that presses Dismiss on the picked row. On the rows above, `d`
/// already answers what a provider asked, so this is the word's next letter.
const DISMISS_LETTER: &str = "i";

pub(super) fn matching_lost(s: &App) -> Vec<&LostLogin> {
    let vault = &s.panes.sign_ins.vault;
    let search = search::typed(s);
    vault
        .lost_logins()
        .iter()
        .filter(|login| {
            search.is_none_or(|typed| {
                finds_lost_login(
                    typed,
                    &words::lost_name(login, vault.providers()),
                    login.home_computer_name.as_deref(),
                    login
                        .sign_in
                        .as_ref()
                        .and_then(|sign_in| sign_in.resource.as_deref()),
                )
            })
        })
        .collect()
}

pub(super) fn lost_key(pane: u64, login: &LostLogin) -> String {
    key_of(pane, &login.id, &login.home_computer)
}

/// The key of the lost login `id` of the removed computer `computer`.
pub(super) fn key_of(pane: u64, id: &str, computer: &str) -> String {
    format!("sign-ins-{pane}-lost-{id}-{computer}")
}

fn start_key(pane: u64, login: &LostLogin) -> String {
    format!("{}-start", lost_key(pane, login))
}

fn dismiss_key(pane: u64, login: &LostLogin) -> String {
    format!("{}-dismiss", lost_key(pane, login))
}

pub(super) fn lost_row(
    s: &InWindow,
    pane: u64,
    login: &LostLogin,
    first: bool,
    last: bool,
    narrow: bool,
    picked: bool,
) -> El {
    let p = &s.palette;
    let vault = &s.panes.sign_ins.vault;
    let name = words::lost_name(login, vault.providers());
    let sub = words::lost_line(login, s.fleet_model().now, s.zone());
    let title = line(&name, SIGN_IN_ROW_TITLE, SEMIBOLD, p.ink)
        .min_w(0.)
        .shrink()
        .truncate();
    let facts = line(&sub, SIGN_IN_ROW_FACTS, REGULAR, p.ink_3)
        .min_w(0.)
        .shrink()
        .truncate();
    let caption = if narrow {
        col().gap(1.)
    } else {
        row().center_y().gap(list::FACTS_GAP)
    };
    let called = format!("{name}, {sub}");
    let button = |words: &'static str,
                  key: String,
                  enabled: bool,
                  press: fn(&mut App, u64, &LostLogin, &mut Tx)| {
        let (drawn, at) = (login.clone(), Below::lost(login));
        list::command(
            s,
            words,
            Weight::Plain,
            Size::Compact,
            enabled,
            move |s: &mut App, tx: &mut Tx| press(s, pane, &drawn, tx),
        )
        .key(key)
        .label(spoken::about(words, &called, sentences::Language::English))
        // The letters press the picked row's buttons, and the foot of the
        // window names them. Tab and a click pick the row of the button they
        // reach, so that neither speaks of another row.
        .on_focus_change(move |s: &mut App, focused, _| {
            if focused {
                outside::pick(s, at.clone());
            }
        })
    };
    let controls = row()
        .min_w(0.)
        .gap(S6)
        .center_y()
        .justify_end()
        .children(login.sign_in.is_some().then(|| {
            button(
                SIGN_IN_AGAIN,
                start_key(pane, login),
                vault.can_restore(login),
                restore,
            )
        }))
        .child(button(
            DISMISS,
            dismiss_key(pane, login),
            vault.can_dismiss_lost(login),
            dismiss,
        ));
    // Leave room for the disclosure arrow other rows have.
    let words = row()
        .min_w(0.)
        .grow(1.)
        .shrink()
        .center_y()
        .gap(S8)
        .pl(list::DISCLOSURE_SIZE + S8)
        .child(list::tile(
            s,
            provider_tile(words::lost_provider(login), &name),
            None,
        ))
        .child(caption.min_w(0.).shrink().child(title).child(facts));
    // In a narrow pane the buttons go under the words, as another row's do.
    let head = if narrow {
        col().gap(S4)
    } else {
        row().gap(S10).center_y()
    };
    col()
        .role("listitem")
        .label(called.clone())
        .focus_selected(picked)
        .min_w(0.)
        .w_full()
        .corners([
            if first { 10. } else { 0. },
            if first { 10. } else { 0. },
            if last { 10. } else { 0. },
            if last { 10. } else { 0. },
        ])
        .fill(if picked && crate::panes::shows_ring(s, pane) {
            p.sheet_2
        } else {
            p.sheet
        })
        .children((!first).then(|| el().h(1.).w_full().fill(p.rule).a11y_hidden()))
        .child(
            head.min_h(list::ROW - 1.)
                .px(S12)
                .py(if narrow { S6 } else { 0. })
                .min_w(0.)
                .child(words)
                .child(controls),
        )
}

/// The picked lost login, while the list shows it.
fn picked(s: &App) -> Option<&LostLogin> {
    let at = outside::picked_below(s)?;
    matching_lost(s)
        .into_iter()
        .find(|login| Below::lost(login) == at)
}

/// The keys the foot of the window names for the page: a picked lost login's
/// own, or the ones every other row takes.
pub(crate) fn hints(s: &App) -> Hints {
    let state = &s.panes.sign_ins;
    // An open sign-in takes the keys it shows before any row does.
    if state.secrets.selected || state.vault.panel().is_some() {
        return pane_keys::SIGN_INS;
    }
    match picked(s) {
        None => pane_keys::SIGN_INS,
        Some(login) if login.sign_in.is_some() => pane_keys::SIGN_INS_LOST,
        Some(_) => pane_keys::SIGN_INS_LOST_FOR_GOOD,
    }
}

/// The letter `letter` on the picked lost login: a press on the button it
/// stands for, once. False when no button of the row has that letter.
pub(super) fn press_letter(s: &mut App, pane: u64, letter: &str, tx: &mut Tx) -> bool {
    let Some(login) = picked(s).cloned() else {
        return false;
    };
    let vault = &s.panes.sign_ins.vault;
    let (enabled, press): (_, fn(&mut App, u64, &LostLogin, &mut Tx)) = if letter == DISMISS_LETTER
    {
        (vault.can_dismiss_lost(&login), dismiss)
    } else if letter == actions::shortcut(&RowAction::SignInAgain).0 && login.sign_in.is_some() {
        (vault.can_restore(&login), restore)
    } else {
        return false;
    };
    if enabled && !tx.key_repeat() {
        // The person sees which row it was, though it was scrolled away.
        tx.scroll_into_view_in(viewport_key(pane), lost_key(pane, &login));
        press(s, pane, &login, tx);
    }
    true
}

fn dismiss(s: &mut App, pane: u64, login: &LostLogin, tx: &mut Tx) {
    if matching_lost(s).contains(&login) {
        actions::control(s, &dismiss_key(pane, login), tx, |state, input| {
            state.vault.dismiss_lost(login, input)
        });
    }
}

fn restore(s: &mut App, pane: u64, login: &LostLogin, tx: &mut Tx) {
    let key = start_key(pane, login);
    if !matching_lost(s).contains(&login) || super::away::lead(s, &key, tx) {
        return;
    }
    let before = s.panes.sign_ins.vault.panel().map(|panel| panel.id());
    actions::control(s, &key, tx, |state, input| {
        state.vault.start_lost_login(login, input)
    });
    let after = s.panes.sign_ins.vault.panel().map(|panel| panel.id());
    if after != before && after.is_some() {
        tx.scroll_into_view_in(viewport_key(pane), session::step_key(pane, after));
    }
}

pub(super) fn hidden_words(vault: &Vault, connector: &Connector) -> Option<HiddenWords> {
    words::hidden_words(
        &connector.id,
        vault.names().name(connector),
        vault.hidden_logins(),
    )
}

/// What stands between the head of an open row, which ends with the sentence
/// about the login of the same name, and the rest of the row: the button that
/// does what the sentence advises, at the sentence's left edge. While a
/// sign-in's own steps stand in the row, only the room under the sentence is
/// left.
pub(super) fn under_words(
    s: &App,
    pane: u64,
    at: &Listing,
    connector: &Connector,
    narrow: bool,
) -> El {
    let vault = &s.panes.sign_ins.vault;
    let button = add::named_account(s, connector)
        .filter(|_| session::row_face(s, &connector.id).is_none())
        .map(|entry| {
            let label = spoken::about(
                ADD_ANOTHER,
                &list::called(s, connector, at),
                sentences::Language::English,
            );
            let source = vault.row_key(&connector.id);
            let id = connector.id.clone();
            let entry = entry.id.clone();
            let at = at.clone();
            let key = format!("{}-another-account", row_key(pane, &at));
            list::command(
                s,
                ADD_ANOTHER,
                Weight::Plain,
                Size::Compact,
                true,
                move |s: &mut App, tx: &mut Tx| {
                    let state = &s.panes.sign_ins;
                    if actions::opened(state).as_ref() == Some(&at)
                        && state.vault.row_key(&id) == source
                        && let Some(connector) = state
                            .vault
                            .rows()
                            .and_then(|rows| rows.iter().find(|row| row.id == id))
                        && hidden_words(&state.vault, connector).is_some()
                        && add::named_account(s, connector).is_some_and(|now| now.id == entry)
                    {
                        add::at(s, Some(&entry), tx);
                    }
                },
            )
            .key(key)
            .label(label)
        });
    col()
        .min_w(0.)
        .pl(list::TITLE_INSET)
        .pr(S12)
        // A narrow row's head keeps the rest of this room under its words.
        .pt(if narrow { S2 } else { S8 })
        .children(button.map(|button| row().pb(S8).child(button)))
}
