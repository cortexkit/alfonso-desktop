//! The list of commands above a chat's message box. Picking never sends a message.

use std::cell::RefCell;

use alfonso_core::panes::command_sheet as rules;
use alfonso_core::wire::commands::{AppPreviewRequest, ListedCommand, Subject};
use rune::{Color, Cursor, Cx, El, Key, KeyEvent, ScrollSpec, TextStyle, Tx, col, el, row, text};

use super::chat_ref::ChatRef;
use crate::composer_mentions::{self, BoxAt};
use crate::source::command_reads;
use crate::state::{App, Which};
use crate::ui::scale::{S2, S4, S6, S8, S10};
use crate::ui::{REGULAR, SEMIBOLD, icon};

const LIST: &str = "chat-slash-list";
const ROWS: &str = "chat-slash-rows";
const EDGE: f32 = 8.;
const GAP: f32 = 8.;
const ROW_HEIGHT: f32 = 51.;

#[derive(Default)]
pub(crate) struct Window {
    owner: Option<BoxAt>,
    at: usize,
    closed: bool,
    previews: RefCell<Vec<AppPreviewRequest>>,
}

pub(crate) fn edited(s: &mut App, which: impl Which, owner: &BoxAt) {
    let BoxAt::Chat { agent, .. } = owner else {
        return;
    };
    if s.composer(agent)
        .and_then(|chat| rules::filter(&chat.draft.text))
        .is_none()
    {
        // Ordinary words do not own a command list. Retire a previous list,
        // but don't invalidate other boxes when the first letter is typed.
        blurred(s, which, owner);
        return;
    }
    let window = &*s.windows.get(which).composer_commands;
    if window.owner.as_ref() != Some(owner) || window.closed || window.at != 0 {
        let window = &mut *s.windows.get_mut(which).composer_commands;
        window.owner = Some(owner.clone());
        window.closed = false;
        window.at = 0;
    }
    // The overlay and composer draw from the owner, pick and draft. These
    // preview requests only tell the poll which command details to read.
    s.windows
        .get(which)
        .composer_commands
        .previews
        .borrow_mut()
        .clear();
}

pub(crate) fn blurred(s: &mut App, which: impl Which, owner: &BoxAt) {
    if s.windows.get(which).composer_commands.owner.as_ref() == Some(owner) {
        let window = &mut *s.windows.get_mut(which).composer_commands;
        window.owner = None;
        window.previews.get_mut().clear();
    }
}

fn offered<'a>(s: &'a App, owner: &BoxAt) -> Option<(Subject, Vec<&'a ListedCommand>)> {
    let BoxAt::Chat { agent, .. } = owner else {
        return None;
    };
    s.held_chat(agent).filter(|chat| !chat.recorded)?;
    // A module's commands run on this computer, which doesn't hold an
    // Alfonso read from another one.
    if s.data.waiting_to_write(agent) {
        return None;
    }
    let filter = rules::filter(&s.composer(agent)?.draft.text)?;
    let (subject, listed) = command_reads::known(s, &s.data.chat_of(agent)?)?;
    let listed = rules::offered(listed, filter);
    (!listed.is_empty()).then_some((subject, listed))
}

pub(crate) fn is_open(s: &App, which: impl Which, owner: &BoxAt) -> bool {
    s.windows.get(which).dialog.is_none()
        && s.windows.get(which).menu.is_none()
        && !s.windows.get(which).notices_panel.is_open()
        && !s.windows.get(which).composer_commands.closed
        && s.windows.get(which).composer_commands.owner.as_ref() == Some(owner)
        && !composer_mentions::is_open(s, which, owner)
        && offered(s, owner).is_some()
}

pub(crate) fn visible(s: &App, which: impl Which) -> Vec<AppPreviewRequest> {
    let Some(owner) = s
        .windows
        .get(which)
        .composer_commands
        .owner
        .as_ref()
        .filter(|owner| is_open(s, which, owner))
    else {
        return Vec::new();
    };
    let Some((subject, listed)) = offered(s, owner) else {
        return Vec::new();
    };
    s.windows
        .get(which)
        .composer_commands
        .previews
        .borrow()
        .iter()
        .filter(|params| {
            params.subject == subject
                && listed.iter().any(|command| {
                    command.module == params.module && command.command.id == params.id
                })
        })
        .cloned()
        .collect()
}

fn close(s: &mut App, which: impl Which) {
    if !s.windows.get(which).composer_commands.closed {
        s.windows.get_mut(which).composer_commands.closed = true;
    }
    s.windows
        .get(which)
        .composer_commands
        .previews
        .borrow_mut()
        .clear();
}

fn pick(s: &mut App, index: Option<usize>, tx: &mut Tx) -> bool {
    let owner = s
        .windows
        .get(tx.window_key())
        .composer_commands
        .owner
        .clone();
    let Some(owner @ BoxAt::Chat { agent, .. }) = owner.as_ref() else {
        return false;
    };
    if !is_open(s, tx.window_key(), owner) {
        return false;
    }
    let Some((_, listed)) = offered(s, owner) else {
        return false;
    };
    let Some(command) =
        listed.get(index.unwrap_or(s.windows.get(tx.window_key()).composer_commands.at))
    else {
        return true;
    };
    let (module, id) = (command.module.clone(), command.command.id.clone());
    let Some(chat) = s.data.chat_of(agent) else {
        return true;
    };
    if !crate::dialog::command_sheet::open(
        s,
        crate::dialog::one_holder::By::Press(tx),
        &chat,
        &module,
        &id,
        agent,
        Some(owner.key()),
    ) {
        return true;
    }
    s.chat_draft_field(tx.window_key(), agent, None).clear();
    s.keep_chat_draft(tx.window_key(), agent);
    close(s, tx.window_key());
    tx.instant();
    true
}

/// A submit with the list open picks a command instead of sending a message.
/// A quick session's chat lists no commands: its details name no subject to
/// list them for.
pub(crate) fn submit(s: &mut App, pane: u64, chat: ChatRef, tx: &mut Tx) -> bool {
    let ChatRef::Agent(agent) = chat else {
        return false;
    };
    let owner = BoxAt::Chat {
        pane,
        agent: agent.into(),
    };
    is_open(s, tx.window_key(), &owner) && tx.focus_within(&owner.key()) && pick(s, None, tx)
}

pub(crate) fn key(s: &mut App, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(owner) = s
        .windows
        .get(tx.window_key())
        .composer_commands
        .owner
        .as_ref()
    else {
        return false;
    };
    if !tx.focus_within(&owner.key()) || !is_open(s, tx.window_key(), owner) {
        return false;
    }
    let mods = event.mods;
    let plain = !mods.cmd && !mods.alt && !mods.ctrl && !mods.logo;
    match event.key {
        Key::Up | Key::Down if plain && !mods.shift => {
            let (_, listed) = offered(s, owner).expect("the open list has rows");
            let at = rules::step(
                s.windows.get(tx.window_key()).composer_commands.at,
                listed.len(),
                if event.key == Key::Up { -1 } else { 1 },
            );
            if at != s.windows.get(tx.window_key()).composer_commands.at {
                s.windows.get_mut(tx.window_key()).composer_commands.at = at;
            }
            tx.scroll_into_view_in(ROWS, row_key(at));
        }
        Key::Escape if plain => close(s, tx.window_key()),
        _ => return false,
    }
    tx.instant();
    true
}

fn row_key(index: usize) -> String {
    format!("chat-slash-row-{index}")
}

fn line(value: impl Into<String>, size: f32, weight: f32, ink: Color) -> El {
    text(value.into())
        .font(TextStyle::new(size, weight).lh(size * crate::panes::LINE_HEIGHT))
        .color(ink)
}

pub(crate) fn draw(s: &App, which: impl Which, cx: &Cx<App>, layer: &mut Vec<El>) {
    let draw = s
        .windows
        .get(which)
        .composer_commands
        .owner
        .as_ref()
        .and_then(|owner| {
            if !is_open(s, which, owner) {
                return None;
            }
            let BoxAt::Chat { pane, .. } = owner else {
                return None;
            };
            let window = cx.layout_size("kit-root")?;
            let card = cx.layout(&super::pane::prompt_key(*pane))?;
            let _ = cx.caret(&owner.key())?;
            let (subject, rows) = offered(s, owner)?;
            Some((window, card, subject, rows))
        });
    let mut shown = Vec::new();
    if let Some(([wide, high], card @ [x, y, w, _], subject, listed)) = draw {
        let bottom = (high - y + GAP).clamp(EDGE, (high - 60.).max(EDGE));
        let width = w.min((wide - 2. * EDGE).max(0.));
        let left = x.min(wide - width - EDGE).max(EDGE);
        let rows_height = (high - bottom - EDGE - 58.).max(0.);
        let viewport = cx.layout(ROWS);
        let p = &s.palette;
        let picked = s
            .windows
            .get(which)
            .composer_commands
            .at
            .min(listed.len() - 1);
        let rows = listed
            .into_iter()
            .enumerate()
            .map(|(index, command)| {
                let args = rules::params(&subject, &command.module, &command.command);
                let row_key = row_key(index);
                if let Some(args) = &args {
                    let in_sight = match (viewport, cx.layout(&row_key)) {
                        (Some([_, top, _, high]), Some([_, at, _, h])) => {
                            at + h > top && at < top + high
                        }
                        _ => index as f32 * ROW_HEIGHT < rows_height,
                    };
                    if in_sight {
                        shown.push(args.clone());
                    }
                }
                let words = rules::slash_row(&s.data.commands.all, command, args.as_ref());
                let (title, detail) = if words.available {
                    (p.ink, p.ink_2)
                } else {
                    (p.ink_3, p.ink_3)
                };
                row()
                    .key(row_key)
                    .role("option")
                    .label(format!("{}, {}", words.title, words.line))
                    .focus_selected(index == picked)
                    .preserve_focus_on_press(true)
                    .cursor(Cursor::Pointer)
                    .h(ROW_HEIGHT)
                    .w_full()
                    .gap(S10)
                    .px(S10)
                    .py(7.)
                    .radius(8.)
                    .fill(if index == picked {
                        p.sheet_2
                    } else {
                        Color::TRANSPARENT
                    })
                    .on_press(move |s: &mut App, tx: &mut Tx| {
                        pick(s, Some(index), tx);
                    })
                    .child(
                        row()
                            .size(22., 22.)
                            .radius(6.)
                            .fill(p.sheet_2)
                            .center()
                            .child(icon(&crate::icons::SQUARE_TERMINAL, 13., p.ink_2)),
                    )
                    .child(
                        col()
                            .grow(1.)
                            .min_w(0.)
                            .shrink()
                            .gap(S2)
                            .child(
                                row()
                                    .gap(S8)
                                    .min_w(0.)
                                    .shrink()
                                    .center_y()
                                    .child(
                                        line(words.title, 13., SEMIBOLD, title)
                                            .grow(1.)
                                            .min_w(0.)
                                            .shrink()
                                            .truncate(),
                                    )
                                    .child(
                                        line(words.module, 11.5, REGULAR, p.ink_3)
                                            .max_w(160.)
                                            .min_w(0.)
                                            .shrink()
                                            .truncate(),
                                    ),
                            )
                            .child(
                                line(words.line, 12.5, REGULAR, detail)
                                    .min_w(0.)
                                    .shrink()
                                    .truncate(),
                            ),
                    )
            })
            .collect::<Vec<_>>();
        outside(layer, [wide, high], card);
        let hint = |key, what| {
            row()
                .gap(S4)
                .center_y()
                .child(line(key, 11., SEMIBOLD, p.ink_2))
                .child(line(what, 11., REGULAR, p.ink_3))
        };
        layer.push(
            col()
                .key(LIST)
                .role("listbox")
                .label("Commands for this chat")
                .active_descendant(row_key(picked))
                .pin(Some(left), None, None, Some(bottom))
                .w(width)
                .padding(S6)
                .radius(12.)
                .fill(p.sheet)
                .border(1., p.rule)
                .border_layout()
                .instant_changes()
                .child(
                    line("COMMANDS FOR THIS CHAT", 10.5, SEMIBOLD, p.ink_3)
                        .px(S10)
                        .py(S4),
                )
                .child(
                    col()
                        .key(ROWS)
                        .w_full()
                        .max_h(rows_height)
                        .min_h(0.)
                        .shrink()
                        .scroll(ScrollSpec::default())
                        .children(rows),
                )
                .child(
                    row()
                        .gap(14.)
                        .px(S10)
                        .pt(S6)
                        .pb(S2)
                        .mt(4.)
                        .border_sides([1., 0., 0., 0.], p.rule)
                        .border_layout()
                        .child(hint("↑↓", "choose"))
                        .child(hint("Enter", "open"))
                        .child(hint("Esc", "close")),
                ),
        );
    }
    if *s.windows.get(which).composer_commands.previews.borrow() != shown {
        s.windows
            .get(which)
            .composer_commands
            .previews
            .replace(shown);
        s.wake_for_poll();
    }
}

/// Leave the box itself uncovered so its file, model and Send controls still work.
fn outside(layer: &mut Vec<El>, [wide, high]: [f32; 2], [x, y, w, h]: [f32; 4]) {
    let x0 = x.clamp(0., wide);
    let x1 = (x + w).clamp(x0, wide);
    let y0 = y.clamp(0., high);
    let y1 = (y + h).clamp(y0, high);
    for (at, [left, top, w, h]) in [
        [0., 0., wide, y0],
        [0., y0, x0, y1 - y0],
        [x1, y0, wide - x1, y1 - y0],
        [0., y1, wide, high - y1],
    ]
    .into_iter()
    .enumerate()
    {
        layer.push(
            el().key(format!("slash-outside-{at}"))
                .absolute(left, top)
                .size(w, h)
                .role("none")
                // It only puts the list away, so it keeps the arrow, not
                // the hand the window gives whatever takes a press.
                .cursor(Cursor::Default)
                .preserve_focus_on_press(true)
                .press_on_down()
                .on_background_press(|s: &mut App, tx: &mut Tx| close(s, tx.window_key()))
                .on_secondary_press(|s: &mut App, _, tx| close(s, tx.window_key())),
        );
    }
}
