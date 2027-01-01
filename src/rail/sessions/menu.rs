//! Commands on a quick session's row, without changing the open page.

use alfonso_core::menus::{QuickSessionAction, quick_session};
use alfonso_core::panes::quick_sessions::RowKey;
use rune::Tx;

use crate::menu::{Item, Opened};
use crate::rail::{quick_delete, session_name};
use crate::shown::Shown;
use crate::source::quick_sessions::deletes::{self, Asked};
use crate::source::quick_sessions::rename;
use crate::state::{App, WindowId};

const LABEL: &str = "Session commands";

#[derive(PartialEq)]
pub(crate) struct Commands {
    pub(crate) row: RowKey,
    delete_blocked: Option<&'static str>,
    rename: bool,
    personally_named: bool,
    reset_route: Option<Asked>,
    rename_blocked: Option<&'static str>,
}

impl Commands {
    fn for_row(s: &App, row: &RowKey) -> Self {
        let delete_blocked = deletes::blocked(s, row);
        let rename = rename::offers(s, row);
        let personally_named = rename::personally_named(s, row);
        Self {
            row: row.clone(),
            delete_blocked,
            rename,
            personally_named,
            reset_route: (rename && personally_named)
                .then(|| Asked::listed(s, row))
                .flatten(),
            rename_blocked: delete_blocked.or_else(|| {
                rename::saving(s, row).then_some("This session’s name is being saved.")
            }),
        }
    }
}

pub(crate) fn show(s: &mut App, row: &RowKey, point: [f32; 2], tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if super::is_listed(s, window, row)
        && let Some(menu) = make(s, window, Commands::for_row(s, row), point)
    {
        menu.show(s, tx);
    }
}

fn make(s: &App, window: WindowId, commands: Commands, point: [f32; 2]) -> Option<Opened> {
    let rows = quick_session(commands.rename, commands.personally_named);
    let reset = commands
        .reset_route
        .as_ref()
        .and_then(|asked| rename::review_reset(s, window, asked));
    let mut menu = Opened::from_rows_at(point, LABEL, rows, |action| {
        let row = commands.row.clone();
        match action {
            QuickSessionAction::Open => {
                Item::action("Open", move |s, tx| super::activate(s, &row, tx))
            }
            QuickSessionAction::Rename => {
                let item = Item::action(session_name::WORDS, move |s, tx| {
                    if super::is_listed(s, s.windows.id_of(tx.window_key()), &row)
                        && let Some(asked) = Asked::listed(s, &row)
                    {
                        session_name::start(s, &asked, tx);
                    }
                });
                unavailable(item, commands.rename_blocked)
            }
            QuickSessionAction::AutomaticName => {
                let review = reset.clone();
                let item = Item::action(session_name::AUTOMATIC, move |s, tx| {
                    if super::is_listed(s, s.windows.id_of(tx.window_key()), &row)
                        && let Some(review) = &review
                    {
                        rename::reset(s, review, tx);
                    }
                });
                unavailable(item, commands.rename_blocked)
            }
            QuickSessionAction::Delete => {
                let mut item = Item::action(quick_delete::DELETE_WORDS, move |s, tx| {
                    if super::is_listed(s, s.windows.id_of(tx.window_key()), &row)
                        && let Some(asked) = Asked::listed(s, &row)
                    {
                        quick_delete::open(s, &asked, tx);
                    }
                });
                item.destructive = true;
                unavailable(item, commands.delete_blocked)
            }
        }
    })?
    .return_to(super::row_key(&commands.row));
    menu.session_row = Some(commands);
    Some(menu)
}

fn unavailable(mut item: Item, reason: Option<&str>) -> Item {
    if let Some(reason) = reason {
        item.disabled = true;
        let help = format!("{}, {reason}", item.label);
        item.named(help)
    } else {
        item
    }
}

/// A row that disappears has no commands. A row still listed can lose
/// (or regain) its connection or the list's confirmation of its chat.
pub(crate) fn refresh(s: &mut App, window: WindowId) -> bool {
    let Some(opened) = Shown::peek(&s.windows.get(window).menu).as_ref() else {
        return false;
    };
    let Some(was) = &opened.session_row else {
        return false;
    };
    let next = if !super::is_listed(s, window, &was.row) {
        None
    } else {
        let commands = Commands::for_row(s, &was.row);
        if *was == commands {
            return false;
        }
        opened
            .point()
            .and_then(|point| make(s, window, commands, point))
    };
    *s.windows.get_mut(window).menu = next;
    true
}
