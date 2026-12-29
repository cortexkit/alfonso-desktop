//! Budgets' block over its lists that names the API keys no spending limit
//! counts, each with a button for the dialog that sets the key's cost
//! ([`crate::panes::sign_ins::cost_edit`]). The dialog opens over Budgets.
//! A copy of a key kept on another computer says instead that its cost is
//! set there; any other key whose cost can't be set here says neither.

use alfonso_core::panes::spending::uncounted::{self as rules, Key, Uncounted};
use alfonso_core::views::SIGN_INS_PLACE;
use alfonso_core::wire::connectors::Connector;
use rune::{El, Tx, col, row};

use super::budgets::{Layout, list_key, pressable, styled};
use crate::panes::sign_ins::cost_edit;
use crate::shown::Shown as Kept;
use crate::state::App;
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{LABEL, RADIUS_CARD, RADIUS_PANEL, S4, S8, S12, TEXT, TITLE};

#[cfg(test)]
tests_in! { analytics:
    #[path = "budget_uncounted_tests.rs"]
    mod tests;
}

/// What one draw of the block shows.
pub(super) struct Shown {
    said: Uncounted,
    /// For each key the block names, where its cost is set.
    set: Vec<Set>,
}

/// Where a key's cost can be set.
enum Set {
    Here,
    /// On the computer that keeps the key: the sentence that says so.
    There(String),
    /// Not from any page that is known here, such as for a key the vault's
    /// list doesn't hold.
    Nowhere,
}

/// The vault's row for the key `id`.
fn listed<'a>(s: &'a App, id: &str) -> Option<&'a Connector> {
    let rows = s.panes.sign_ins.vault.rows()?;
    rows.iter().find(|row| row.id == id)
}

fn set(s: &App, id: &str) -> Set {
    let state = &s.panes.sign_ins;
    if !state.vault.unrecognised() && cost_edit::can_open(state, id) {
        return Set::Here;
    }
    match listed(s, id).filter(|row| row.home_computer.is_some()) {
        Some(copy) => {
            let home = crate::panes::sign_ins::home_name(s, copy);
            Set::There(rules::say_there(home.as_deref()))
        }
        None => Set::Nowhere,
    }
}

/// The keys no limit counts, as the Spending Tracker last said.
fn said(s: &App) -> Option<Uncounted> {
    let read = s.data.spending.read.as_ref()?.as_ref().ok()?;
    let vault = &s.panes.sign_ins.vault;
    rules::uncounted(&read.status, |id| {
        let row = listed(s, id)?;
        // The label tells two keys of one provider apart.
        let name = vault.names().name(row);
        Some(match vault.names().label(row) {
            Some(label) => format!("{name} {label}"),
            None => name.to_owned(),
        })
    })
}

pub(super) fn shown(s: &App) -> Option<Shown> {
    let said = said(s)?;
    let set = said.keys.iter().map(|key| set(s, &key.id)).collect();
    Some(Shown { said, set })
}

/// Whether Budgets in sight needs the vault's list and connection: the
/// block's names and buttons come from the list, and a cost dialog opened
/// from it saves over that connection, even once no key is left to name.
pub(crate) fn wants_vault(s: &App) -> bool {
    super::budgets::in_sight(s)
        && (cost_edit::under_way(Kept::peek(&s.panes.sign_ins)) || said(s).is_some())
}

/// Between the list's key and the API key's id in the key of its button.
const SAY_KEY: &str = "-uncounted-say-";

/// The key of the button of the API key `id` in `pane`.
fn say_key(pane: u64, id: &str) -> String {
    format!("{}{SAY_KEY}{id}", list_key(pane))
}

/// Where the keyboard goes from `focused`, the button of an API key that the
/// block no longer names because its cost was set: to the first button left,
/// or to the pane. None for any other place.
pub(crate) fn instead_of(s: &App, focused: &str) -> Option<String> {
    let (list, id) = focused.split_once(SAY_KEY)?;
    let pane = s
        .windows
        .ids()
        .into_iter()
        .flat_map(|window| s.shown_panes(window))
        .map(|(pane, _)| pane)
        .find(|pane| list_key(*pane) == list)?;
    let shown = shown(s);
    let mut left = None;
    for (key, set) in shown
        .iter()
        .flat_map(|one| one.said.keys.iter().zip(&one.set))
    {
        if key.id == id {
            return None;
        }
        if left.is_none() && matches!(set, Set::Here) {
            left = Some(say_key(pane, &key.id));
        }
    }
    Some(left.unwrap_or_else(|| crate::holder::pane_key(pane)))
}

/// Moves the keyboard on when the button it stands on goes.
pub(crate) fn keep_keyboard(s: &App, tx: &mut Tx) {
    if let Some(next) = tx.focused().and_then(|focused| instead_of(s, focused)) {
        crate::ui::focus_when_shown(tx, next);
    }
}

/// The key of the link to the keys the block doesn't name in `pane`.
fn more_key(pane: u64) -> String {
    format!("{}-uncounted-more", list_key(pane))
}

/// The block: its title, a line for each key, how many more there are, and
/// why they aren't counted.
pub(super) fn build(s: &App, pane: u64, shown: &Shown, lay: Layout) -> El {
    let p = &s.palette;
    col()
        .w_full()
        .min_w(0.)
        .mt(S12)
        .gap(S8)
        .px(lay.pad)
        .py(S12)
        .radius(RADIUS_PANEL)
        .fill(p.raised)
        .border(1., p.rule)
        .border_layout()
        .child(
            styled(rules::TITLE, TITLE, p.ink)
                .role("heading")
                .min_w(0.)
                .wrap(),
        )
        .children(
            shown
                .said
                .keys
                .iter()
                .zip(&shown.set)
                .map(|(key, set)| line(s, pane, key, set, lay)),
        )
        .children(shown.said.more.as_deref().map(|words| {
            row().w_full().min_w(0.).child(
                pressable(
                    styled(words, LABEL, p.link_ink).role("link").label(words),
                    more_key(pane),
                    |s, tx| s.press_view(SIGN_INS_PLACE, tx),
                )
                .radius(RADIUS_CARD),
            )
        }))
        .child(styled(rules::WHY, TEXT, p.ink_2).min_w(0.).wrap())
}

/// One key: its name, which gives way, and its calls, then its button or the
/// sentence that says where its cost is set. That stands at the line's end,
/// or under the name where the page puts a row's action there.
fn line(s: &App, pane: u64, key: &Key, set: &Set, lay: Layout) -> El {
    let p = &s.palette;
    let words = row()
        .min_w(0.)
        .role("text")
        .label(format!("{}, {}", key.name, key.calls))
        .child(
            styled(&key.name, TEXT, p.ink)
                .min_w(0.)
                .shrink()
                .truncate()
                .a11y_hidden(),
        )
        .child(
            styled(format!(" \u{b7} {}", key.calls), TEXT, p.ink_2)
                .nowrap()
                .a11y_hidden(),
        );
    let end = match set {
        Set::Here => {
            let name = say_key(pane, &key.id);
            let (id, from) = (key.id.clone(), name.clone());
            let button = action::button(p, rules::SAY, Weight::Plain, Size::Compact, true)
                .press_on_return()
                .on_press(move |s: &mut App, tx: &mut Tx| cost_edit::open(s, &id, from.clone(), tx))
                .key(name)
                .label(format!("{} {}", rules::SAY, key.name));
            Some(button)
        }
        Set::There(words) => Some(styled(words, TEXT, p.ink_3).min_w(0.).shrink().wrap()),
        Set::Nowhere => None,
    };
    if lay.wrapped {
        return col()
            .w_full()
            .min_w(0.)
            .gap(S4)
            .child(words)
            .children(end.map(|end| row().w_full().min_w(0.).child(end)));
    }
    row()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .center_y()
        .child(words.grow(1.).shrink())
        .children(end)
}
