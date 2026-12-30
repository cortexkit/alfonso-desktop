//! Rows and instructions for computers that have only signed in to the account.

use alfonso_core::panes::computers::LOGIN_COMMAND;
use alfonso_core::panes::computers::account_only::{CONNECT, Row, SUMMARY};
use rune::{El, Tx, col, row, text};

use super::{list, pairing};
use crate::dialog::{self, Dialog, Foot, Frame, Ground, Head};
use crate::state::{App, InWindow};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{self, S4, S8, S10, S16};
use crate::views::Component;

pub(super) mod scenes;

pub(crate) const COPY: &str = "connect-computer-copy";
pub(crate) const CLOSE: &str = "connect-computer-close";

pub struct Opened {
    pane: u64,
    computer: Row,
}

impl Opened {
    pub(crate) fn return_focus(&self, s: &App) -> String {
        if s.panes
            .computers
            .account_computers
            .rows
            .iter()
            .any(|one| one.key_id == self.computer.key_id)
        {
            button_key(self.pane, &self.computer)
        } else {
            crate::holder::pane_key(self.pane)
        }
    }
}

pub(super) fn row_id(one: &Row) -> String {
    format!("account-only-{}", one.key_id)
}

pub(super) fn button_key(pane: u64, one: &Row) -> String {
    format!("computers-{pane}-connect-{}", one.key_id)
}

pub(super) fn draw_row(s: &InWindow, pane: u64, one: &Row) -> El {
    let p = &s.palette;
    let key_id = one.key_id.clone();
    row()
        .role("listitem")
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S10)
        // Its name stands under the names of the rows that open.
        .pl(list::DETAIL_INSET)
        .pr(list::INSET)
        .py(S8)
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .child(
                    text(one.name.clone())
                        .font(scale::COMPUTER_NAME)
                        .color(p.ink)
                        .min_w(0.)
                        .truncate(),
                )
                .child(
                    text(SUMMARY)
                        .font(scale::COMPUTER_NOTE)
                        .color(p.ink_3)
                        .min_w(0.)
                        .wrap(),
                ),
        )
        .child(
            action::button(p, CONNECT, Weight::Plain, Size::Compact, true)
                .key(button_key(pane, one))
                .label(one.title())
                .focus_on_press()
                .on_press(move |s: &mut App, tx: &mut Tx| open(s, pane, &key_id, tx)),
        )
}

pub(super) fn enter(s: &mut App, pane: u64, tx: &mut Tx) -> bool {
    let Some(one) = s
        .panes
        .computers
        .account_computers
        .rows
        .iter()
        .find(|one| tx.focused() == Some(button_key(pane, one).as_str()))
    else {
        return false;
    };
    if !tx.key_repeat() {
        open(s, pane, &one.key_id.clone(), tx);
    }
    true
}

fn open(s: &mut App, pane: u64, key_id: &str, tx: &mut Tx) {
    let window = tx.window_key();
    if !s
        .shown_panes(window)
        .contains(&(pane, Component::Computers))
    {
        return;
    }
    if let Some(computer) = s
        .panes
        .computers
        .account_computers
        .rows
        .iter()
        .find(|one| one.key_id == key_id)
        .cloned()
    {
        s.open_over_page(
            window,
            Dialog::ConnectComputer(Box::new(Opened { pane, computer })),
        );
        tx.instant();
    }
}

pub(crate) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let title = opened.computer.title();
    let mut foot = Foot::new([]);
    foot.escape_action("Close");
    foot.actions.push(
        dialog::foot_action(s, CLOSE, "Close", Weight::Plain)
            .bind(|el| el.focusable(true).on_press(dialog::close)),
    );
    let copy = action::button(p, "Copy", Weight::Plain, Size::Compact, true)
        .key(COPY)
        .label("Copy command")
        .on_press(|s: &mut App, tx: &mut Tx| {
            crate::panes::document::copy_text(s, LOGIN_COMMAND.into(), tx)
        });
    Frame {
        width: 400.,
        label: title.clone(),
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: true,
        head: Head::new(s, title),
        body: col()
            .w_full()
            .min_w(0.)
            .padding(S16)
            .gap(S8)
            .child(
                text(opened.computer.instructions())
                    .font(scale::BODY)
                    .color(p.ink_2)
                    .min_w(0.)
                    .wrap_anywhere(),
            )
            .child(
                row()
                    .min_w(0.)
                    .center_y()
                    .flex_wrap()
                    .gap(S4)
                    .child(pairing::command_line(s, LOGIN_COMMAND.into(), p).shrink())
                    .child(copy),
            ),
        foot,
    }
}
