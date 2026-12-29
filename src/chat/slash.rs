//! The list of commands above a chat's message box. Picking never sends a message.

use std::cell::RefCell;

use alfonso_core::panes::command_sheet::{self as rules, LocalSlash, Slash, SlashItem};
use alfonso_core::views::PageInfo as _;
use alfonso_core::wire::commands::AppPreviewRequest;
use rune::{Color, Cursor, Cx, El, Key, KeyEvent, ScrollSpec, TextStyle, Tx, col, el, row, text};

use super::chat_ref::ChatRef;
use crate::composer_mentions::{self, BoxAt};
use crate::source::command_reads;
use crate::state::{App, Which};
use crate::ui::scale::{BODY, S2, S4, S6, S8, S10};
use crate::ui::{REGULAR, SEMIBOLD, icon};

const LIST: &str = "chat-slash-list";
/// The mark before a command's words.
const MARK: f32 = 22.;
const ROWS: &str = "chat-slash-rows";
const EDGE: f32 = 8.;
const GAP: f32 = 8.;
const ROW_HEIGHT: f32 = 51.;

#[derive(Default)]
pub(crate) struct Window {
    owner: Option<BoxAt>,
    at: usize,
    closed: bool,
    finished: bool,
    previews: RefCell<Vec<AppPreviewRequest>>,
}

pub(crate) fn edited(s: &mut App, which: impl Which, owner: &BoxAt) {
    let BoxAt::Chat { agent, .. } = owner else {
        return;
    };
    if input(s, agent).is_none() {
        // Ordinary words do not own a command list. Retire a previous list,
        // but don't invalidate other boxes when the first letter is typed.
        blurred(s, which, owner);
        return;
    }
    let window = &*s.windows.get(which).composer_commands;
    let opening = window.owner.as_ref() != Some(owner) || window.closed;
    if opening || window.at != 0 || window.finished {
        let window = &mut *s.windows.get_mut(which).composer_commands;
        window.owner = Some(owner.clone());
        window.closed = false;
        window.at = 0;
        window.finished = false;
    }
    if opening
        && let Some(chat) = s.data.chat_of(agent)
        && let Some((subject, _)) = command_reads::known(s, &chat)
    {
        s.data.commands.all.invalidate(&subject);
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

fn input<'a>(s: &'a App, agent: &str) -> Option<Slash<'a>> {
    if s.chat_is_recorded(agent) || !s.holds_chat(agent) {
        return None;
    }
    // A module's commands run on this computer, which doesn't hold an
    // Alfonso read from another one.
    if s.data.out_of_hand(agent) {
        return None;
    }
    rules::slash(&s.composer(agent)?.draft.text)
}

/// A miss in the reserved namespace is not a chat message, even if the command
/// suggestions were dismissed or the person pressed a send control outside the field.
pub(crate) fn unknown_context_command(s: &App, agent: &str) -> bool {
    let Some(input) = input(s, agent).filter(Slash::namespaced) else {
        return false;
    };
    let known = s
        .data
        .chat_of(agent)
        .and_then(|chat| command_reads::known(s, &chat));
    matches!(
        input
            .rows(known.map_or(&[], |(_, listed)| listed), true)
            .as_slice(),
        [SlashItem::Local(LocalSlash::Unknown)]
    )
}

fn active(s: &App, which: impl Which, owner: &BoxAt) -> bool {
    s.windows.get(which).dialog.is_none()
        && s.windows.get(which).menu.is_none()
        && !s.windows.get(which).notices_panel.is_open()
        && !s.windows.get(which).composer_commands.closed
        && s.windows.get(which).composer_commands.owner.as_ref() == Some(owner)
        && !composer_mentions::is_open(s, which, owner)
}

fn offered<'a>(s: &'a App, which: impl Which, owner: &BoxAt) -> Option<Offered<'a>> {
    if !active(s, which, owner) {
        return None;
    }
    let BoxAt::Chat { agent, .. } = owner else {
        return None;
    };
    let input = input(s, agent)?;
    let known = s
        .data
        .chat_of(agent)
        .and_then(|chat| command_reads::known(s, &chat));
    let rows = input.chat_rows(
        known.as_ref().map_or(&[], |(_, listed)| *listed),
        s.windows.get(which).composer_commands.finished,
        &s.model,
        agent,
    );
    Some(Offered {
        input,
        rows,
        subject: known.map(|(subject, _)| subject),
    })
}

struct Offered<'a> {
    input: Slash<'a>,
    rows: Vec<SlashItem<'a>>,
    subject: Option<alfonso_core::wire::commands::Subject>,
}

pub(crate) fn is_open(s: &App, which: impl Which, owner: &BoxAt) -> bool {
    offered(s, which, owner)
        .is_some_and(|offered| !offered.rows.is_empty() || offered.input.namespaced())
}

pub(crate) fn visible(s: &App, which: impl Which) -> Vec<AppPreviewRequest> {
    let Some(owner) = s.windows.get(which).composer_commands.owner.as_ref() else {
        return Vec::new();
    };
    let Some(Offered {
        subject: Some(subject),
        rows,
        ..
    }) = offered(s, which, owner)
    else {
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
                && rows.iter().any(|row| {
                    matches!(row, SlashItem::Command(command) if {
                        command.module == params.module && command.command.id == params.id
                    })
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

fn pick(s: &mut App, pressed: Option<(usize, bool)>, tx: &mut Tx) -> bool {
    let owner = s
        .windows
        .get(tx.window_key())
        .composer_commands
        .owner
        .clone();
    let Some(owner @ BoxAt::Chat { agent, .. }) = owner.as_ref() else {
        return false;
    };
    let Some(Offered { input, rows, .. }) = offered(s, tx.window_key(), owner) else {
        return false;
    };
    let Some(item) = rows.get(pressed.map_or(
        s.windows.get(tx.window_key()).composer_commands.at,
        |(at, _)| at,
    )) else {
        return !rows.is_empty();
    };
    // A module list may arrive between pointer down and release, moving
    // the local row. A press on either side cannot pick the other.
    if let Some((_, stop)) = pressed
        && stop != matches!(item, SlashItem::StopEverything(_))
    {
        return true;
    }
    let link = match item {
        SlashItem::Local(LocalSlash::Unknown) => return true,
        SlashItem::Local(link) => Some(*link),
        SlashItem::StopEverything(_) => {
            crate::dialog::stop_everything::open(
                s,
                crate::dialog::one_holder::By::Press(tx),
                agent,
            );
            None
        }
        SlashItem::Command(command) => {
            use crate::dialog::one_holder::{By, Landed};
            let (module, id) = (command.module.clone(), command.command.id.clone());
            let rest = input.rest().map(str::to_owned);
            let Some(chat) = s.data.chat_of(agent) else {
                return true;
            };
            let opened = crate::dialog::command_sheet::open_with_rest(
                s,
                By::Press(tx),
                &chat,
                (&module, &id),
                agent,
                Some(owner.key()),
                rest.as_deref(),
            );
            if opened.is_none() || rest.is_some() && !matches!(opened, Some(Landed::Here(_))) {
                return true;
            }
            None
        }
    };
    s.chat_draft_field(tx.window_key(), agent, None).clear();
    s.keep_chat_draft(tx.window_key(), agent);
    close(s, tx.window_key());
    if let Some(link) = link {
        navigate(s, agent, link, tx);
    }
    tx.instant();
    true
}

fn navigate(s: &mut App, agent: &str, link: LocalSlash, tx: &mut Tx) {
    if link == LocalSlash::Dreamer
        && let Some(project) = s
            .agent(agent)
            .and_then(|row| row.project_id.clone())
            .filter(|id| !id.is_empty())
    {
        crate::magic_context::open_dreamer(s, project, tx);
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    if s.view_of(window).template_name() != "Focus" {
        let focus = s
            .views()
            .iter()
            .find(|view| view.is_page() && view.template_name() == "Focus")
            .map(|view| view.id.clone());
        if let Some(focus) = focus {
            s.open_view(&focus, tx);
        }
    }
    s.show_alfonso(agent, tx);
    let root = &s.view_of(window).root;
    if let Some((pane, _)) = s
        .focused_group_of(window)
        .into_iter()
        .flat_map(|group| root.group_panes(group))
        .find(|(_, part)| *part == crate::views::Component::Context)
    {
        crate::ui::focus_when_shown(tx, crate::holder::pane_key(pane));
    }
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
    let which = tx.window_key();
    if unknown_context_command(s, agent) {
        let window = &*s.windows.get(which).composer_commands;
        if window.owner.as_ref() != Some(&owner) || window.closed || !window.finished {
            let window = &mut *s.windows.get_mut(which).composer_commands;
            window.owner = Some(owner.clone());
            window.closed = false;
            window.finished = true;
            window.at = 0;
            crate::ui::focus_when_shown(tx, owner.key());
            tx.instant();
        }
        return true;
    }
    if !tx.focus_within(&owner.key()) || !is_open(s, which, &owner) {
        return false;
    }
    if input(s, agent).is_some_and(|input| input.namespaced()) {
        if !s.windows.get(which).composer_commands.finished {
            let state = &mut *s.windows.get_mut(which).composer_commands;
            state.finished = true;
            state.at = 0;
            tx.instant();
        }
        return pick(s, Some((0, false)), tx);
    }
    pick(s, None, tx)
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
            let Some(offered) =
                offered(s, tx.window_key(), owner).filter(|offered| !offered.rows.is_empty())
            else {
                return false;
            };
            let at = rules::step(
                s.windows.get(tx.window_key()).composer_commands.at,
                offered.rows.len(),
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
            let Offered { rows, subject, .. } = offered(s, which, owner)?;
            if rows.is_empty() {
                return None;
            }
            let BoxAt::Chat { pane, .. } = owner else {
                return None;
            };
            let window = cx.layout_size("kit-root")?;
            let card = cx.layout(&super::pane::prompt_key(*pane))?;
            let _ = cx.caret(&owner.key())?;
            Some((window, card, subject, rows))
        });
    let mut shown = Vec::new();
    if let Some(([wide, high], card @ [x, y, w, _], subject, listed)) = draw {
        let bottom = (high - y + GAP).clamp(EDGE, (high - 60.).max(EDGE));
        let width = w.min((wide - 2. * EDGE).max(0.));
        let left = x.min(wide - width - EDGE).max(EDGE);
        let rows_height = (high - bottom - EDGE - 58.).max(0.);
        // What a row has for its words: the list without its border and the
        // room at its sides, a row's own room, and the mark before the words.
        let words_width = (width - 2. - 2. * S6 - 2. * S10 - MARK - S10).max(0.);
        let viewport = cx.layout(ROWS);
        let p = &s.palette;
        let picked = s
            .windows
            .get(which)
            .composer_commands
            .at
            .min(listed.len() - 1);
        let can_pick = !matches!(listed[picked], SlashItem::Local(LocalSlash::Unknown));
        let rows = listed
            .into_iter()
            .enumerate()
            .map(|(index, item)| {
                let row_key = row_key(index);
                if matches!(item, SlashItem::Local(LocalSlash::Unknown)) {
                    return row()
                        .key(row_key)
                        .role("label")
                        .label(LocalSlash::Unknown.title())
                        .min_h(ROW_HEIGHT)
                        .w_full()
                        .center_y()
                        .px(S10)
                        .child(
                            line(LocalSlash::Unknown.title(), BODY.size, REGULAR, p.ink_2)
                                .min_w(0.)
                                .shrink()
                                .wrap(),
                        );
                }
                let stop = matches!(item, SlashItem::StopEverything(_));
                let args = match &item {
                    SlashItem::Command(command) => subject.as_ref().and_then(|subject| {
                        rules::params(subject, &command.module, &command.command)
                    }),
                    SlashItem::Local(_) | SlashItem::StopEverything(_) => None,
                };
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
                let words = match item {
                    SlashItem::StopEverything(title) => rules::SlashRow {
                        title,
                        line: "Review what will stop before you confirm.".into(),
                        module: String::new(),
                        available: true,
                    },
                    SlashItem::Command(command) => {
                        rules::slash_row(&s.data.commands.all, command, args.as_ref())
                    }
                    SlashItem::Local(link) => rules::SlashRow {
                        title: link.title().into(),
                        line: link.detail().into(),
                        module: String::new(),
                        available: true,
                    },
                };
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
                        pick(s, Some((index, stop)), tx);
                    })
                    .child(
                        row()
                            .size(MARK, MARK)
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
                                    // The command's name gives way to it, so
                                    // that it always reads whole. Only a name
                                    // wider than the row itself is cut.
                                    .child(
                                        line(words.module, 11.5, REGULAR, p.ink_3)
                                            .max_w(words_width)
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
        let list = col()
            .key(LIST)
            .role("listbox")
            .label("Commands for this chat")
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
                    .children(can_pick.then(|| hint("↑↓", "choose")))
                    .children(can_pick.then(|| hint(alfonso_core::input::RETURN, "open")))
                    .child(hint("Esc", "close")),
            );
        layer.push(if can_pick {
            list.active_descendant(row_key(picked))
        } else {
            list
        });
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
