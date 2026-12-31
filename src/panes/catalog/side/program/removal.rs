//! Remove… on the page of an installed server: the button under
//! everything else, the question it opens in its place, and what is left of
//! the page once the server is removed. What each says is core's
//! (`alfonso_core::panes::catalog::add_server::stdio::side::removal`).
//!
//! The question is open in the window where Remove… was pressed. Once it is
//! answered with Remove, every window that shows the server shows how far
//! that is. The keyboard starts on Cancel, so a Return meant for something
//! else removes nothing.

use alfonso_core::panes::catalog::Pick;
use alfonso_core::panes::catalog::add_server::local as adopt;
use alfonso_core::panes::catalog::add_server::stdio::side::removal::{
    Approval, LEVEL_CHANGING, OPEN_SETTINGS, Question, Removing, Users,
};
use alfonso_core::panes::catalog::add_server::stdio::side::{Button, CHECK_AGAIN};
use alfonso_core::panes::catalog::mcp;
use alfonso_core::panes::catalog::remove::{REMOVE, REMOVING};
use alfonso_core::panes::computer_check;
use alfonso_core::panes::settings::Page;
use alfonso_core::wire::Op;
use alfonso_core::wire::cloud_catalog::browse::Kind;
use alfonso_core::wire::connections::Connection;
use alfonso_core::wire::mcp_adapter::MODULE_ID;
use rune::{El, Tx, col, row, text};

use super::super::super::super::{GUTTER, room};
use super::super::super::Open;
use super::super::{command, mark, sections};
use super::{reads, styled};
use crate::dialog::line_width;
use crate::dialog::presence::fingerprint;
use crate::shown::Shown;
use crate::source::connections::add_server::stdio::side as source;
use crate::source::settings_safety;
use crate::state::{App, InWindow, Which};
use crate::ui::action::{Size, Weight};
use crate::ui::icon;
use crate::ui::scale::{HEADING, S2, S4, S8, S10, S12, TEXT, TITLE, TOOL_CARD_RADIUS};

/// The verify note's glyph, as beside the other removals.
const MARK: f32 = 14.;

pub(crate) fn remove_key(pane: u64) -> String {
    format!("catalog-{pane}-program-remove")
}

pub(crate) fn box_key(pane: u64) -> String {
    format!("catalog-{pane}-program-remove-box")
}

pub(crate) fn confirm_key(pane: u64) -> String {
    format!("catalog-{pane}-program-remove-confirm")
}

pub(crate) fn cancel_key(pane: u64) -> String {
    format!("catalog-{pane}-program-remove-cancel")
}

pub(crate) fn check_key(pane: u64) -> String {
    format!("catalog-{pane}-program-remove-check")
}

pub(crate) fn settings_key(pane: u64) -> String {
    format!("catalog-{pane}-program-open-settings")
}

/// Whether the window `which` asked for the removal of the server whose
/// connection is `id`.
fn asked_here(s: &App, which: impl Which, id: &str) -> bool {
    matches!(
        &s.windows.get(which).panes.catalog.open,
        Some(Open::RemoveServer(open)) if open == id
    )
}

fn picked(s: &App, which: impl Which, id: &str) -> bool {
    matches!(
        &Shown::peek(&s.windows.get(which).panes.catalog).pick,
        Some(Pick::LocalServer(picked) | Pick::Server(picked)) if picked == id
    )
}

/// A Fonso as the person knows it, never by its id.
fn fonso(s: &App, id: &str) -> String {
    s.agent(id)
        .map_or_else(|| "a Fonso".into(), |agent| agent.name.clone())
}

/// What stands in place of the whole page once the server is removed, also
/// while the overview still lists it.
pub(crate) fn gone(s: &InWindow, pane: u64, id: &str) -> Option<El> {
    let shown = source::shown(s).removal(id, None, |id| fonso(s, id))?;
    let p = &s.palette;
    let meta = if matches!(&s.window().panes.catalog.pick, Some(Pick::Server(_))) {
        mcp::AT_ADDRESS
    } else {
        adopt::META
    };
    let (name, words, settings) = match shown {
        Removing::Gone {
            name,
            words,
            settings,
        } => (name, words, settings),
        // The overview lost its row before the settings answered.
        Removing::Running(question) => {
            return Some(
                sections()
                    .key(key(pane, id))
                    .child(draw_box(s, pane, id, question, None, false)),
            );
        }
        Removing::Asking(_) | Removing::Kept { .. } => return None,
    };
    let button = command(p, OPEN_SETTINGS, Weight::Plain, Size::Form, true)
        .press_on_return()
        .on_press(|s: &mut App, tx: &mut Tx| {
            crate::panes::settings::open(s, Page::Module(MODULE_ID.into()), tx);
        })
        .key(settings_key(pane))
        .min_w(0.)
        .shrink();
    Some(
        sections()
            .key(key(pane, id))
            .child(
                col()
                    .w_full()
                    .min_w(0.)
                    .gap(S2)
                    .child(
                        row()
                            .w_full()
                            .min_w(0.)
                            .gap(S8)
                            .items_start()
                            .child(mark::draw(s, Kind::Plugin, None, mark::Mark::Side))
                            .child(
                                text(name)
                                    .font(HEADING)
                                    .color(p.ink)
                                    .key("catalog-side-name")
                                    .min_w(0.)
                                    .shrink()
                                    .wrap_anywhere(),
                            ),
                    )
                    .child(styled(meta, TEXT, p.ink_3)),
            )
            .child(
                styled(words, TEXT, p.ink)
                    .key("catalog-program-removed")
                    .role("status"),
            )
            .children(settings.then(|| row().w_full().min_w(0.).child(button))),
    )
}

fn key(pane: u64, id: &str) -> String {
    format!("catalog-{pane}-program-{id}-removed")
}

/// The page's last part: Remove…, or the question in its place.
pub(in crate::panes::catalog) fn draw(s: &InWindow, pane: u64, row_in_overview: &Connection) -> El {
    let p = &s.palette;
    let id = row_in_overview.connection_id.as_str();
    let fresh = row_in_overview.local() || !s.data.connections.failed;
    let sides = source::shown(s);
    let shown = sides.removal(id, Some(row_in_overview), |id| fonso(s, id));
    let kept = match shown {
        Some(Removing::Asking(question)) if asked_here(s, s.id(), id) => {
            let level = row_in_overview.local() && settings_safety::level_changing(s);
            let approval = fresh
                .then(|| sides.removal_approval(row_in_overview))
                .flatten();
            return draw_box(s, pane, id, question, approval, level);
        }
        Some(Removing::Running(question)) => {
            return draw_box(s, pane, id, question, None, false);
        }
        Some(Removing::Kept { words, check }) => Some((words, check)),
        _ => None,
    };
    let owned = id.to_owned();
    let enabled = fresh && sides.can_remove_row(row_in_overview);
    let mut remove = command(p, REMOVE, Weight::Plain, Size::Form, enabled);
    if enabled {
        remove = remove
            .press_on_return()
            .on_press(move |s: &mut App, tx: &mut Tx| open(s, pane, &owned, tx));
    }
    let check = kept.as_ref().is_some_and(|(_, check)| *check).then(|| {
        let id = id.to_owned();
        command(p, CHECK_AGAIN, Weight::Plain, Size::Form, true)
            .press_on_return()
            .on_press(move |s: &mut App, tx: &mut Tx| {
                if reads(s, tx) {
                    source::check_removal(s, &id);
                }
            })
            .key(check_key(pane))
    });
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .children(kept.map(|(words, _)| {
            styled(&words, TEXT, p.ink_2)
                .key("catalog-program-remove-said")
                .role("status")
        }))
        .child(
            row()
                .w_full()
                .min_w(0.)
                .flex_wrap()
                .gap(S8)
                .child(remove.key(remove_key(pane)).min_w(0.).shrink())
                .children(check),
        )
}

/// The names of the Fonsos that lose the server, as many as fit on one line of
/// the question in pane `pane`, or how many they are.
fn users_line(users: Users, pane: u64) -> String {
    let inside = room(pane).map(|[width, _]| width - 2. * (GUTTER + S12 + 1.));
    let fits = |words: &String| {
        inside.is_none_or(|inside| {
            line_width(words, TEXT.size, TEXT.line_height, TEXT.weight) <= inside
        })
    };
    users.named.into_iter().find(fits).unwrap_or(users.counted)
}

fn draw_box(
    s: &InWindow,
    pane: u64,
    id: &str,
    question: Question,
    approval: Option<Approval>,
    level: bool,
) -> El {
    let p = &s.palette;
    let Button { label, enabled } = question.confirm;
    let can_confirm = enabled && !level && approval.is_some();
    let mut confirm = command(p, label, Weight::PlainDanger, Size::Form, can_confirm);
    if let Some(approval) = approval.filter(|_| enabled && !level) {
        let id = id.to_owned();
        confirm = confirm.on_press(move |s: &mut App, tx: &mut Tx| {
            press(s, pane, &id, &approval, tx);
        });
    }
    let cancel = question.cancel.map(|words| {
        command(p, words, Weight::Plain, Size::Form, true)
            .press_on_return()
            .on_press(move |s: &mut App, tx: &mut Tx| {
                close(s, pane, tx);
            })
            .key(cancel_key(pane))
    });
    let checking = question.progress == Some(computer_check::WAITING);
    let announces = (question.verify.is_some() || checking)
        && crate::source::verification_words::announce(s, Op::ConnectionsRemoveMcp);
    let verify = question.verify.map(|words| {
        let slot = row()
            .min_w(0.)
            .shrink()
            .gap(S4)
            .w(MARK + S4 + line_width(words, TEXT.size, TEXT.line_height, TEXT.weight))
            .h(TEXT.line_height.max(MARK))
            .center_y();
        if announces {
            slot.child(icon(fingerprint(), MARK, p.ink_3).a11y_hidden())
                .child(styled(words, TEXT, p.ink_3).min_w(0.).shrink().truncate())
        } else {
            // Cancel and Remove stay in the same row when the note disappears.
            slot.a11y_hidden()
        }
    });
    let said = question
        .progress
        .or_else(|| level.then_some(LEVEL_CHANGING));
    col()
        .key(box_key(pane))
        .role("group")
        .label(question.title.clone())
        .w_full()
        .min_w(0.)
        .gap(S10)
        .px(S12)
        .py(S12)
        .radius(TOOL_CARD_RADIUS)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .child(
            text(question.title)
                .font(TITLE)
                .color(p.ink)
                .min_w(0.)
                .wrap_anywhere(),
        )
        .children(question.users.map(|users| {
            styled(&users_line(users, pane), TEXT, p.ink_2).key("catalog-program-remove-users")
        }))
        .children(
            question
                .lines
                .into_iter()
                .map(|words| styled(words, TEXT, p.ink_2)),
        )
        .children(said.map(|words| {
            let note = if checking {
                // Either announcement takes one line, including on narrow panes.
                styled(if announces { words } else { REMOVING }, TEXT, p.ink_2).truncate()
            } else {
                styled(words, TEXT, p.ink_2)
            };
            note.key("catalog-program-remove-progress").role("status")
        }))
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .flex_wrap()
                .center_y()
                .child(confirm.key(confirm_key(pane)).min_w(0.).shrink())
                .children(cancel)
                .children(verify),
        )
}

/// Remove…: opens the question here and reads which Fonsos lose the server.
/// Nothing is removed until the question's own press.
fn open(s: &mut App, pane: u64, id: &str, tx: &mut Tx) {
    if !picked(s, tx.window_key(), id) || !reads(s, tx) || !source::ask_removal(s, id) {
        return;
    }
    let window = tx.window_key();
    s.windows.get_mut(window).panes.catalog.open = Some(Open::RemoveServer(id.to_owned()));
    // It is taller than the button it stands in place of, at the page's end.
    tx.scroll_into_view(box_key(pane));
    crate::ui::focus_when_shown(tx, cancel_key(pane));
}

/// Remove: the gate lets the press through once, for exactly the server and
/// the settings entry the question was drawn for.
fn press(s: &mut App, pane: u64, id: &str, drawn: &Approval, tx: &mut Tx) {
    if tx.key_repeat() || !asked_here(s, tx.window_key(), id) || !picked(s, tx.window_key(), id) {
        return;
    }
    // A read can precede the frame that draws the question again.
    let approval = source::row(s, id)
        .filter(|row| !row.local() || !settings_safety::level_changing(s))
        .and_then(|row| source::sides(s).removal_approval(&row));
    if approval.as_ref() != Some(drawn) || !s.allows(&confirm_key(pane), &drawn.operation, tx) {
        return;
    }
    source::remove(s, drawn);
    // Its buttons can't be pressed any more, and the page may soon be another.
    crate::ui::focus(tx, crate::holder::pane_key(pane));
}

/// Closes the question the page of pane `pane` shows, and gives the keyboard
/// back to Remove…. False when it shows none. One that was pressed goes on.
pub(in crate::panes::catalog) fn close(s: &mut App, pane: u64, tx: &mut Tx) -> bool {
    let window = tx.window_key();
    let Some(Open::RemoveServer(id)) = &s.windows.get(window).panes.catalog.open else {
        return false;
    };
    let id = id.clone();
    s.windows.get_mut(window).panes.catalog.open = None;
    source::close_removal(s, &id);
    crate::ui::focus_when_shown(tx, remove_key(pane));
    true
}

/// Whether the window `which`, on whose page the question about the server
/// `id` was opened, no longer has it open: it was pressed, another server is
/// picked, or the server is gone.
pub(in crate::panes::catalog) fn ended(s: &App, which: impl Which, id: &str) -> bool {
    !picked(s, which, id)
        || (super::super::super::server(s, id).is_none()
            && super::super::super::local_server(s, id).is_none())
        || !matches!(
            source::sides(s).removal(id, None, |_| String::new()),
            Some(Removing::Asking(_))
        )
}
