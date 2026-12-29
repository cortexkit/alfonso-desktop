//! The question before the history of answers on one computer is deleted. It
//! names that computer, and lets the person pick another where several keep
//! one. Opening it and picking send nothing: only the red button's own press
//! can delete, once, through the input gate, and the computer then asks for
//! "Verify it's you" itself. The question stays open until the answer is
//! there. It closes once the history is deleted, and otherwise says what
//! became of it.

use alfonso_core::panes::permissions as page;
use alfonso_core::panes::permissions::history as rules;
use alfonso_core::wire::answer_history::held::At;
use rune::{Cursor, El, Tx, row, text};

use super::{App, Component, InWindow, S8, Shown, TEXT, WindowId, icon, icons, menu};
use crate::dialog::one_holder::By;
use crate::dialog::permission_review::{draw_frame, next_opening};
use crate::dialog::{BODY_TAB, Dialog, Frame, Weight, foot_action};
use crate::source::Data;
use crate::source::screen_reader::{self, Target};
use crate::ui::scale::{BODY, CONTROL_REGULAR, RADIUS_CONTROL, S6, S10};

/// The menu that picks the computer.
pub(super) const COMPUTER: &str = "history-delete-computer";
/// The red button, by the name a press on it is counted under.
const CONFIRM: &str = "history-delete-confirm";

pub struct Opened {
    /// This opening's number: a press drawn for one never acts on another.
    serial: u64,
    pane: u64,
    /// The page the window showed when the question opened.
    view: String,
    at: At,
}

impl Opened {
    /// Whether the person is asked to verify it's them for the deletion they
    /// pressed.
    pub(crate) fn verifies(&self, s: &App) -> bool {
        s.data.answer_history.deleting(&self.at)
    }

    pub(crate) fn pane(&self) -> u64 {
        self.pane
    }
}

/// The red button as drawn for the computer `at`.
pub(super) fn confirm_key(serial: u64, at: &At) -> String {
    format!("{CONFIRM}-{serial}-{}", at.as_deref().unwrap_or_default())
}

fn top(s: &App, window: WindowId) -> Option<&Opened> {
    match s.windows.get(window).dialog.as_ref()? {
        Dialog::DeleteHistory(opened) => Some(opened),
        _ => None,
    }
}

/// Opens the question for this computer's history, or for the first computer
/// that keeps one.
pub(super) fn open(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if tx.key_repeat() || s.windows.get(window).dialog.is_some() {
        return;
    }
    let Some(at) = s.data.answer_history.offered.keys().next().cloned() else {
        return;
    };
    let opened = Opened {
        serial: next_opening(),
        pane,
        view: s.view_of(window).id.clone(),
        at,
    };
    s.open_dialog_by(Dialog::DeleteHistory(Box::new(opened)), By::Press(tx));
    tx.instant();
}

/// For a picture: the question as it opens, for the computer `at`.
pub(super) fn scene(s: &mut App, pane: u64, at: At) {
    let window = s.windows.first_id();
    let opened = Opened {
        serial: next_opening(),
        pane,
        view: s.view_of(window).id.clone(),
        at,
    };
    s.open_dialog_by(Dialog::DeleteHistory(Box::new(opened)), By::Itself(window));
}

/// A computer's name as it stands in a sentence.
fn name<'a>(s: &'a App, at: &At) -> &'a str {
    match s.data.answer_history.computers.get(at).map(String::as_str) {
        None | Some("This computer") if at.is_none() => "this computer",
        name => name.unwrap_or("the other computer"),
    }
}

fn pick(s: &mut App, serial: u64, at: At, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if !top(s, window).is_some_and(|opened| opened.serial == serial && opened.at != at)
        || s.data
            .answer_history
            .deleting(&top(s, window).expect("checked").at)
    {
        return;
    }
    // What became of a deletion belongs to the computer it was pressed for.
    if let Some(Dialog::DeleteHistory(opened)) = s.windows.get_mut(window).dialog.as_mut() {
        opened.serial = next_opening();
        opened.at = at;
        tx.instant();
    }
}

fn open_menu(s: &mut App, serial: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = top(s, window).filter(|opened| opened.serial == serial) else {
        return;
    };
    let held = &s.data.answer_history;
    let computers: Vec<At> = held.offered.keys().cloned().collect();
    let checked = computers.iter().position(|at| *at == opened.at);
    let items = computers
        .into_iter()
        .map(|at| {
            let name = held.computers.get(&at).cloned().unwrap_or_default();
            menu::Item::action(name, move |s, tx| pick(s, serial, at.clone(), tx))
        })
        .collect();
    menu::Opened::new(COMPUTER.to_owned(), "Computer", items)
        .align_start()
        .checked(checked)
        .highlight_checked()
        .show(s, tx);
}

/// Whether the question numbered `serial` still stands over the page it was
/// opened on, for the computer `at` over the link `link`, and nothing covers
/// it.
fn current(s: &App, window: WindowId, serial: u64, at: &At, link: u64) -> bool {
    s.windows.get(window).menu.is_none()
        && top(s, window).is_some_and(|opened| {
            opened.serial == serial
                && opened.at == *at
                && opened.view == s.view_of(window).id
                && s.shown_panes(window)
                    .contains(&(opened.pane, Component::Permissions))
        })
        && s.can_delete_history(at, link)
}

/// The red button's press, drawn for the computer `at` over its link `link`.
fn press(s: &mut App, serial: u64, at: At, link: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if tx.key_repeat() || !current(s, window, serial, &at, link) {
        return;
    }
    let press = s.press_kind(&confirm_key(serial, &at), tx);
    let summary = format!("Delete the history of answers on {}", name(s, &at));
    let (pressed, arrived) = (at.clone(), at.clone());
    screen_reader::perform(
        s,
        tx,
        CONFIRM,
        summary,
        press,
        Target::new(
            move |s: &App, owner| {
                current(s, owner, serial, &pressed, link).then(|| rules::delete_operation(&pressed))
            },
            move |data: &Data, _| data.history_link_is(&arrived, link),
        ),
        move |s, tx| {
            tx.instant();
            s.delete_answer_history(&at, link, serial);
        },
    );
}

/// Closes the question once its history is deleted. Returns whether one
/// closed.
pub(crate) fn poll(s: &mut App) -> bool {
    let mut closed = false;
    for window in s.windows.ids() {
        let done = top(s, window).is_some_and(|opened| {
            let ended = Shown::peek(&s.data.answer_history).deletion(&opened.at, opened.serial);
            ended.is_some_and(|ended| rules::delete_failed(ended).is_none())
        });
        if done {
            s.close_dialog(window);
            closed = true;
        }
    }
    closed
}

pub(crate) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let held = &s.data.answer_history;
    let (serial, at) = (opened.serial, opened.at.clone());
    let deleting = held.deleting(&at);
    let link = held.offered.get(&at).copied();
    let words = if deleting {
        rules::DELETING
    } else {
        rules::DELETE_CONFIRM
    };
    let confirm = match link {
        Some(link) if !deleting => {
            let (key, at) = (confirm_key(serial, &at), at.clone());
            foot_action(s, CONFIRM, words, Weight::Danger).bind(|button| {
                button
                    .key(key)
                    .cursor(Cursor::Pointer)
                    .focusable(true)
                    .tab_index(BODY_TAB)
                    .press_on_return()
                    .on_press(move |s: &mut App, tx: &mut Tx| {
                        press(s, serial, at.clone(), link, tx);
                    })
            })
        }
        _ => foot_action(s, CONFIRM, words, Weight::Plain).bind(|button| button.disabled(true)),
    };
    let status = if deleting {
        Some(rules::CHECKING.to_owned())
    } else if let Some(ended) = held.deletion(&at, serial) {
        rules::delete_failed(ended)
    } else {
        link.is_none()
            .then(|| format!("{} can't be reached right now.", name(s, &at)))
    };
    let line = |words: String, ink| text(words).font(TEXT).color(ink).min_w(0.).wrap_anywhere();
    draw_frame(
        s,
        rules::DELETE_TITLE,
        false,
        Some(page::FOOTER),
        Some(confirm),
        |body| {
            body.children((held.offered.len() > 1).then(|| computer(s, opened, !deleting)))
                .child(line(rules::delete_words(name(s, &at)), p.ink_2))
                .children(status.map(|words| {
                    // A screen reader hears what became of it when it appears.
                    line(words, p.ink)
                        .role("status")
                        .live_region(rune::LiveRegion::Polite)
                }))
        },
    )
}

/// The menu button that says which computer's history the question is about.
fn computer(s: &InWindow, opened: &Opened, enabled: bool) -> El {
    let p = &s.palette;
    let serial = opened.serial;
    let held = &s.data.answer_history;
    let name = held.computers.get(&opened.at).cloned().unwrap_or_default();
    let showing = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(COMPUTER));
    let face = row()
        .key(COMPUTER)
        .role("button")
        .label(format!("Computer: {name}"))
        .h(CONTROL_REGULAR)
        .max_w(260.)
        .min_w(0.)
        .px(S10)
        .gap(S6)
        .center_y()
        .radius(RADIUS_CONTROL)
        .fill(p.raised)
        .border(1., p.control_rule)
        .border_layout()
        .focusable(enabled)
        .disabled(!enabled)
        .tab_index(BODY_TAB)
        .cursor(crate::ui::hand_if(enabled))
        .press_on_return()
        .child(
            text(name)
                .font(BODY)
                .color(p.ink)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(icon(&icons::CHEVRON_DOWN, 13., p.ink_3).a11y_hidden())
        .on_press(move |s: &mut App, tx: &mut Tx| open_menu(s, serial, tx));
    row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(menu::trigger(face, showing))
}
