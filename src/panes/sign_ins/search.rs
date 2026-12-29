//! The search field at the top of the sign-ins and keys tab, and the rows it
//! leaves in sight. Core's `sign_ins::search` decides which rows a query
//! finds; this module draws the field, keeps the keyboard's way into it
//! (`/` from the list) and out of it (Esc), and gives the list, its keys and
//! the keys of what stands below the vault's rows (the bots, and the services
//! that need no sign-in) the same rows in the same order.

use alfonso_core::panes::connections as bot_rules;
use alfonso_core::sign_ins::search::{self as rules, SEARCH};
use alfonso_core::sign_ins::uses::Listing;
use alfonso_core::sign_ins::{Group, state::State as Vault};
use alfonso_core::wire::connections::Bot;
use rune::{El, Key, KeyEvent, Mods, TextEdit, Tx, row};

use super::list::command;
use super::services::{self, Service};
use super::session::{input, input_row};
use super::{State, outside};
use crate::holder::pane_key;
use crate::state::App;
use crate::ui::action::{Size, Weight};
use crate::ui::scale::S8;

/// The search field's key, for `/` and the clear button to move the
/// keyboard to.
pub(super) const FIELD: &str = "sign-ins-search";
/// The narrowest the field gets beside its clear button. In a pane too
/// narrow for both, the button goes under the field instead of squeezing
/// what was typed out of sight.
const SMALLEST: f32 = 140.;

/// The vault's groups with only the rows the typed search finds, in the
/// order the list draws them. Empty before the vault's list is read.
pub(super) fn groups(state: &State) -> Vec<Group<'_>> {
    groups_of(&state.vault, &state.search.text)
}

fn groups_of<'a>(vault: &'a Vault, typed: &str) -> Vec<Group<'a>> {
    vault.rows().map_or_else(Vec::new, |rows| {
        rules::groups(rows, typed, vault.names(), |id| vault.catalog_name(id))
    })
}

/// The listings the search leaves in sight, in the list's order: a key
/// listed under two sections comes once under each.
pub(super) fn listings(state: &State) -> Vec<Listing> {
    groups(state)
        .into_iter()
        .flat_map(|group| {
            group
                .rows
                .into_iter()
                .map(move |row| Listing::new(group.section, row.id.as_str()))
        })
        .collect()
}

/// The GitHub bots the search leaves in sight, each with its place in
/// Service Connections' list of them.
pub(super) fn bots(s: &App) -> Vec<(usize, &Bot)> {
    let typed = &s.panes.sign_ins.search.text;
    outside::bots(s)
        .iter()
        .enumerate()
        .filter(|(_, bot)| {
            typed.trim().is_empty()
                || rules::finds_bot(
                    typed,
                    &bot_rules::bot_face(bot, outside::alfonso(s, &bot.agent_id)),
                )
        })
        .collect()
}

/// The services that need no sign-in which the search leaves in sight. The
/// list draws none before the vault's own list has been read. Services alone
/// don't bring the field in, so what is still in it then hides none of them.
pub(super) fn services(s: &App) -> Vec<Service> {
    if s.panes.sign_ins.vault.rows().is_none() {
        return Vec::new();
    }
    let mut services = services::without_sign_in(s);
    if let Some(typed) = typed(s).filter(|_| offered(s)) {
        services.retain(|service| {
            rules::finds_service(typed, &service.name, service.account.as_deref())
        });
    }
    services
}

/// Whether the field is drawn: once the vault's list has been read and there
/// is a row or a bot to look for.
pub(super) fn offered(s: &App) -> bool {
    s.panes.sign_ins.vault.rows().is_some_and(|rows| {
        !rows.is_empty()
            || !outside::bots(s).is_empty()
            || !s.panes.sign_ins.vault.lost_logins().is_empty()
    })
}

/// What the person typed, while it hides any row.
pub(super) fn typed(s: &App) -> Option<&str> {
    let text = &s.panes.sign_ins.search.text;
    (!text.trim().is_empty()).then_some(text.as_str())
}

pub(super) fn field(s: &App, pane: u64) -> El {
    let search = &s.panes.sign_ins.search;
    let field = input(s, search, FIELD, SEARCH, SEARCH)
        .on_edit(|s: &mut App| &mut s.panes.sign_ins.search)
        .on_input_key(move |s: &mut App, event, tx| escape(s, pane, event, tx));
    search_row(s, field, "sign-ins-search-box").children((!search.text.is_empty()).then(|| {
        command(
            s,
            "Clear search",
            Weight::Plain,
            Size::Compact,
            true,
            |s: &mut App, tx: &mut Tx| {
                s.panes.sign_ins.search = TextEdit::default();
                crate::ui::focus(tx, FIELD);
            },
        )
        .key("sign-ins-clear-search")
    }))
}

/// Both tabs align the search box with the list. Only a visible Clear
/// search button needs space beside it.
pub(super) fn search_row(s: &App, field: El, key: &'static str) -> El {
    row()
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .gap(S8)
        .center_y()
        .child(input_row(s, field).key(key).min_w(SMALLEST))
}

/// Esc in the field clears what was typed, and once nothing is typed, gives
/// the keyboard back to the list.
fn escape(s: &mut App, pane: u64, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.key != Key::Escape || event.mods != Mods::default() {
        return false;
    }
    // A held Esc would otherwise clear the field and leave it at once.
    if tx.key_repeat() {
        return true;
    }
    if s.panes.sign_ins.search.text.is_empty() {
        crate::ui::focus(tx, pane_key(pane));
    } else {
        s.panes.sign_ins.search = TextEdit::default();
        // The field gives up the keyboard on Esc; it keeps it to take the
        // next search.
        crate::ui::focus(tx, FIELD);
    }
    true
}

/// `/` on the list moves the keyboard into the field, as it does on the
/// other pages with a search field.
pub(super) fn slash(s: &App, event: &KeyEvent, tx: &mut Tx) -> bool {
    if crate::ui::typed::sign(event) != Some("/") || !offered(s) {
        return false;
    }
    crate::ui::focus(tx, FIELD);
    true
}
