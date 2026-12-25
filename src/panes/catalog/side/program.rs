//! The side of a program on this computer that CortexKit installed as an MCP
//! server: how it stands or why it didn't start, the sandbox it runs in with
//! the button that changes it, and its tools.
//!
//! What is said, and which buttons stand here, is core's
//! (`alfonso_core::panes::catalog::add_server::stdio::side`), from the list
//! of the adapter that runs such programs, never from what a form or the
//! settings say. The reads are `source::connections::add_server::stdio::
//! side`'s. The Catalog lists only this computer's servers, so a paired
//! computer's never gets here.

use alfonso_core::panes::catalog::add_server::local as adopt;
use alfonso_core::panes::catalog::add_server::stdio::choices;
use alfonso_core::panes::catalog::add_server::stdio::form::DIDNT_START_OUTSIDE;
use alfonso_core::panes::catalog::add_server::stdio::side::{
    self as rules, Button, Current, Note, Shown as Sandbox, Side,
};
use alfonso_core::panes::catalog::mcp;
use alfonso_core::panes::connections::tools::shared::TRY_AGAIN;
use alfonso_core::panes::connections::tools::target::Target;
use rune::{Color, El, TextStyle, Tx, col, row, text};

use super::super::tools;
use super::{caption, command, fact, sections, server_head, warning};
use crate::dialog::add_server::stdio::server as dialog;
use crate::source::connection_tools;
use crate::source::connections::add_server::stdio::side as source;
use crate::state::{App, InWindow};
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{S4, S8, TEXT, TITLE};

/// The labels of the sandbox's facts, as the dialog that changes it has them.
const CAN_READ: &str = "Can read";
const CAN_WRITE: &str = "Can write to";
const WORKING_FOLDER: &str = "Working folder";

/// The button that opens the page of the sandbox, under either of its names.
pub(crate) fn change_key(pane: u64) -> String {
    format!("catalog-{pane}-program-sandbox")
}

/// Retry, beside a program that didn't start.
pub(crate) fn retry_key(pane: u64) -> String {
    format!("catalog-{pane}-program-retry")
}

/// Review tools…, beside a program whose settings changed.
pub(crate) fn tools_key(pane: u64) -> String {
    format!("catalog-{pane}-program-review-tools")
}

/// Try again, where the program's sandbox or its settings couldn't be read.
pub(crate) fn sandbox_again_key(pane: u64) -> String {
    format!("catalog-{pane}-program-sandbox-again")
}

pub(crate) fn settings_again_key(pane: u64) -> String {
    format!("catalog-{pane}-program-settings-again")
}

pub(super) fn draw(s: &InWindow, pane: u64, server: mcp::LocalServer<'_>) -> El {
    let p = &s.palette;
    let target = tools::local_target(s, server);
    let list = s
        .data
        .connection_tools
        .shared
        .view(&target)
        .and_then(|view| view.list());
    let side = source::shown(s).side(server.row(), true, list);
    let head = sections()
        // Another server's side is another element, so a press held while
        // the pick changes under it reaches neither.
        .key(format!("catalog-{pane}-program-{}", server.id()))
        .child(server_head(
            s,
            server.name,
            adopt::META,
            None,
            &mcp::installed_line(server.enabled_for()),
        ))
        .children(
            server
                .program()
                .map(|program| fact(adopt::PROGRAM, program, p)),
        );
    head.children(side.map(|side| state(s, pane, server, &target, side)))
        .children(tools::local_section(s, pane, server))
}

/// How the program stands, and its sandbox. After a failed start the reasons
/// and the buttons come first; otherwise the button that changes the sandbox
/// follows it.
fn state(
    s: &InWindow,
    pane: u64,
    server: mcp::LocalServer<'_>,
    target: &Target,
    side: Side<'_>,
) -> El {
    let p = &s.palette;
    let failed = !side.problems.is_empty();
    let change = side
        .change
        .map(|button| change_button(s, pane, server.id(), button));
    let status = side
        .status
        .map(|words| styled(words, TITLE, p.ink).key("catalog-program-status"));
    let mut parts = sections().children(status);
    let (above, below) = if failed {
        (change, None)
    } else {
        (None, change)
    };
    if failed {
        // The folder is named where it is what stops the program.
        let outside = side
            .problems
            .iter()
            .any(|problem| problem.words == DIDNT_START_OUTSIDE);
        let folder = match &side.sandbox {
            Sandbox::Current(current) if outside => current.working_folder,
            _ => None,
        };
        let review = side.problems.iter().any(|problem| problem.review_tools);
        let review = review.then(|| review_tools(s, pane, server.name, target));
        let retry = side.retry.then(|| retry(s, pane, target));
        parts = parts
            .children(side.problems.iter().map(|one| warning(&one.words, p)))
            .children(folder.map(|folder| fact(WORKING_FOLDER, folder.to_owned(), p)))
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .flex_wrap()
                    .gap(S8)
                    .children(review)
                    .children(above)
                    .children(retry),
            );
    }
    let sandbox = match &side.sandbox {
        Sandbox::Reading => vec![quiet(s, rules::READING)],
        Sandbox::Unread => vec![unread(
            s,
            rules::UNREAD,
            sandbox_again_key(pane),
            (true, false),
        )],
        Sandbox::Current(current) => current_sandbox(s, current),
    };
    parts
        .child(caption(rules::HEADING, p))
        .child(col().w_full().min_w(0.).gap(S8).children(sandbox))
        .children(side.notes.iter().map(|note| match note {
            Note::SettingsUnread => {
                unread(s, note.words(), settings_again_key(pane), (false, true))
            }
            _ => quiet(s, note.words()),
        }))
        .children(below.map(|button| row().w_full().min_w(0.).child(button)))
}

/// The sandbox the adapter has for the program, and what the program can
/// reach in it.
fn current_sandbox(s: &App, current: &Current<'_>) -> Vec<El> {
    let p = &s.palette;
    let title = choices::title(current.access);
    let mut lines = vec![
        styled(title, TITLE, p.ink)
            .key("catalog-program-sandbox-title")
            .label(format!("{}: {title}", rules::HEADING)),
    ];
    lines.extend(current.notice.map(|words| styled(words, TEXT, p.ink_2)));
    let facts = [
        (
            CAN_READ,
            choices::can_read(current.access).map(str::to_owned),
        ),
        (
            CAN_WRITE,
            choices::can_write(current.access, current.folders),
        ),
    ];
    lines.extend(
        facts
            .into_iter()
            .filter_map(|(label, value)| Some(fact(label, value?, p))),
    );
    lines
}

fn styled(words: &str, style: TextStyle, ink: Color) -> El {
    text(words.to_owned())
        .font(style)
        .color(ink)
        .min_w(0.)
        .wrap()
}

/// A line that says how things stand, spoken when it changes.
fn quiet(s: &App, words: &str) -> El {
    styled(words, TEXT, s.palette.ink_2)
        .key(format!("catalog-program-said-{words}"))
        .role("status")
}

/// Why something couldn't be read, with Try again: `list` and `settings` say
/// which of the two reads go once more.
fn unread(s: &App, words: &str, key: String, (list, settings): (bool, bool)) -> El {
    let button = command(&s.palette, TRY_AGAIN, Weight::Plain, Size::Compact, true)
        .press_on_return()
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if reads(s, tx) {
                source::read_again(s, list, settings);
            }
        })
        .key(key);
    col()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .child(quiet(s, words))
        .child(row().child(button))
}

/// Whether the press `tx` handles may read: once for each press, and never
/// in a window a script drives.
fn reads(s: &App, tx: &Tx) -> bool {
    !tx.key_repeat() && !s.windows.get(tx.window_key()).gate.looks_only()
}

/// Change sandbox…, or Review sandbox… beside a program that didn't start.
fn change_button(s: &App, pane: u64, id: &str, button: Button) -> El {
    let id = id.to_owned();
    let mut drawn = command(
        &s.palette,
        button.label,
        Weight::Plain,
        Size::Form,
        button.enabled,
    );
    if button.enabled {
        drawn = drawn
            .press_on_return()
            .on_press(move |s: &mut App, tx: &mut Tx| dialog::open(s, &id, tx));
    }
    drawn.key(change_key(pane)).min_w(0.).shrink()
}

/// Retry: asks for the program's tools once more, which has it started again.
/// It changes nothing.
fn retry(s: &App, pane: u64, target: &Target) -> El {
    let target = target.clone();
    command(&s.palette, rules::RETRY, Weight::Plain, Size::Form, true)
        .press_on_return()
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if reads(s, tx) {
                connection_tools::ask_again(s, &target);
            }
        })
        .key(retry_key(pane))
}

/// Review tools…: leads to the review of the tools that wait for the person.
/// Like that review's own buttons, it waits while the list isn't known to be
/// current.
fn review_tools(s: &App, pane: u64, owner: &str, target: &Target) -> El {
    let enabled = s
        .data
        .connection_tools
        .shared
        .view(target)
        .is_some_and(|view| view.all_live());
    let mut drawn = command(
        &s.palette,
        rules::REVIEW_TOOLS,
        Weight::Primary,
        Size::Form,
        enabled,
    );
    if enabled {
        let (target, owner) = (target.clone(), owner.to_owned());
        drawn = drawn
            .press_on_return()
            .on_press(move |s: &mut App, tx: &mut Tx| {
                tools::review_held(s, pane, &target, &owner, tools_key(pane), tx);
            });
    }
    drawn.key(tools_key(pane)).min_w(0.).shrink()
}
