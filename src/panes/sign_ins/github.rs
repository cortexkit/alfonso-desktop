//! The GitHub connection's row, alongside the vault's individual keys.

use alfonso_core::sign_ins::{
    connect_github::{Action, Dot, INSTALLATIONS, NAME, Row, STILL_SENT, UNINSTALL},
    search::finds_service,
};
use rune::{Cursor, El, Key, Mods, Tx, col, el, row, text};

use crate::{
    icons::{CHEVRON_DOWN, CHEVRON_RIGHT, GITHUB},
    source::connect_github,
    state::{App, InWindow},
    ui::{
        action::{Size, Weight},
        icon,
        scale::{BODY, QUESTION, S2, S6, S8, S10, S12, TITLE},
    },
};

use super::list::{self, ROW};

pub(super) fn shown<'a>(s: &'a InWindow, pane: u64) -> Option<Row<'a>> {
    if s.panes.sign_ins.vault.unrecognised()
        || super::search::typed(s).is_some_and(|typed| !finds_service(typed, NAME, None))
    {
        return None;
    }
    let open = open(s, pane);
    s.data
        .github_connection
        .state
        .sign_ins(open.is_some(), open == Some(true))
}

fn open(s: &InWindow, pane: u64) -> Option<bool> {
    s.windows
        .get(s.id())
        .panes
        .github_connection
        .filter(|(held, _)| *held == pane)
        .map(|(_, confirming)| confirming)
}

fn header(pane: u64) -> String {
    format!("sign-ins-{pane}-github-disclose")
}

fn set_open(s: &mut App, pane: u64, open: Option<bool>, tx: &mut Tx) {
    let view = &mut s.windows.get_mut(tx.window_key()).panes.github_connection;
    let next = open.map(|confirming| (pane, confirming));
    if **view != next {
        **view = next;
    }
    crate::ui::focus_when_shown(tx, header(pane));
}

fn button(s: &App, pane: u64, action: Action, opened: bool) -> El {
    let key = format!("sign-ins-{pane}-{}", action.id());
    list::command(
        s,
        action.label(),
        if opened && action == Action::Connect {
            Weight::Primary
        } else {
            Weight::Plain
        },
        Size::Compact,
        true,
        {
            let key = key.clone();
            move |s: &mut App, tx: &mut Tx| {
                if !connect_github::press(s, &key, action, tx) {
                    return;
                }
                match action {
                    Action::UseKey => super::add::open_github(s, tx),
                    Action::AskDisconnect => set_open(s, pane, Some(true), tx),
                    Action::Keep => set_open(s, pane, Some(false), tx),
                    _ => {}
                }
            }
        },
    )
    .key(key)
}

/// What GitHub goes on doing after a disconnect, with the link to the page
/// where the person ends that.
fn still_sent(s: &App, pane: u64) -> El {
    row()
        .min_w(0.)
        .flex_wrap()
        .center_y()
        .gap(S8)
        .child(
            text(STILL_SENT)
                .font(BODY)
                .color(s.palette.ink)
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
        )
        .child(
            super::key_form::page_link(
                s,
                format!("sign-ins-{pane}-github-uninstall"),
                UNINSTALL,
                format!("{UNINSTALL}, opens in the browser"),
                INSTALLATIONS.into(),
                |_| true,
            )
            // Where it goes to a line of its own it starts under the words.
            .px(0.),
        )
}

pub(super) fn draw(s: &InWindow, pane: u64, last: bool, narrow: bool) -> El {
    let Some(face) = shown(s, pane) else {
        return el();
    };
    let p = &s.palette;
    let opened = face.opened.is_some();
    let dot = match face.dot {
        Dot::None => None,
        Dot::Connected => Some(p.ok),
        Dot::NeedsSomething => Some(p.warn),
    };
    let words = if narrow {
        col().gap(S2)
    } else {
        row().center_y().gap(S8)
    };
    let spoken = format!("{NAME}, {}", face.status);
    let disclose = row()
        .key(header(pane))
        .role("button")
        .label(spoken.clone())
        .expanded(opened)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .min_w(0.)
        .shrink()
        .grow(1.)
        .center_y()
        .gap(S8)
        .child(
            icon(
                if opened {
                    &CHEVRON_DOWN
                } else {
                    &CHEVRON_RIGHT
                },
                list::DISCLOSURE_SIZE,
                p.ink_3,
            )
            .a11y_hidden(),
        )
        .child(list::tile_of(s, Some(icon(&GITHUB, 18., p.ink)), dot))
        .child(
            words
                .min_w(0.)
                .shrink()
                .child(
                    text(NAME)
                        .key(format!("sign-ins-{pane}-github-name"))
                        .font(TITLE)
                        .color(p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .child(
                    text(face.status)
                        .font(QUESTION)
                        .color(p.ink_3)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                ),
        )
        .on_press(move |s: &mut App, tx: &mut Tx| {
            set_open(s, pane, (!opened).then_some(false), tx)
        });
    col()
        .role("listitem")
        .label(spoken)
        .min_w(0.)
        .w_full()
        .corners([
            10.,
            10.,
            if last { 10. } else { 0. },
            if last { 10. } else { 0. },
        ])
        .fill(p.sheet)
        .child(
            row()
                .center_y()
                .gap(S10)
                .min_h(ROW)
                .px(S12)
                .child(disclose)
                .children(face.button.map(|action| button(s, pane, action, false))),
        )
        .children(face.opened.map(|body| {
            col()
                .min_w(0.)
                .gap(S8)
                .pl(list::TITLE_INSET)
                .pr(S12)
                .pb(S12)
                .children(
                    body.line
                        .map(|words| text(words).font(BODY).color(p.ink).wrap_anywhere()),
                )
                .children(
                    body.quiet
                        .map(|words| text(words).font(QUESTION).color(p.ink_3).wrap_anywhere()),
                )
                .children(body.uninstall.then(|| still_sent(s, pane)))
                .child(
                    row().min_w(0.).gap(S6).flex_wrap().children(
                        body.buttons
                            .iter()
                            .map(|&action| button(s, pane, action, true)),
                    ),
                )
        }))
        .on_key(move |s: &mut App, event, tx| {
            if !opened || event.key != Key::Escape || event.mods != Mods::default() {
                return false;
            }
            if !tx.key_repeat() {
                set_open(s, pane, None, tx);
            }
            true
        })
}
