//! The card that puts this computer into the account the app is in, first in
//! the account area. What it says and offers is core's
//! `panes::computers::add_here`; the program it runs is
//! `source::account_login`'s. This file draws it and passes its presses
//! through the input gate.

use alfonso_core::account_login::{Method, Standing};
use alfonso_core::gate::Press;
use alfonso_core::panes::computers::Control;
use alfonso_core::panes::computers::add_here::{
    self as rules, Act, App as AppSide, Button, Facts, Part, Place, Run, Shown,
};
use alfonso_core::panes::computers::desktop::{self as desktop_rules, Joining, Mark, Way};
use alfonso_core::panes::spending::review::LOOK_ONLY;
use rune::{El, Tx, col, row};

use super::super::{control, control_with_mark, pane_key, sheet};
use super::{group, sign_in, words};
use crate::panes::document::outside::{copy_text, copy_text_then};
use crate::source::account_login as wire;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::Size;
use crate::ui::key_cap;
use crate::ui::scale::{self, S2, S4, S8};
use crate::views::Component;

/// Words in the given type style and colour.
fn styled(words: impl Into<String>, style: rune::TextStyle, colour: rune::Color) -> El {
    rune::text(words.into()).font(style).color(colour)
}

/// The app's own side: a named scene's stand-in, or else the account
/// library's word.
fn app_side(s: &App) -> AppSide<'_> {
    if let Some(preview) = &s.panes.computers.desktop.preview {
        return AppSide::of(
            Some(&preview.joining),
            Some(super::add_here_scenes::ACCOUNT),
        );
    }
    let account = &s.panes.computers.account;
    AppSide::of(super::joining(s).as_ref(), account.account_id())
}

fn place(s: &App) -> Place<'_> {
    rules::place(app_side(s), s.panes.computers.add_here.here())
}

/// Whether adding this computer to the app's account is still to do. While
/// it is, no phone and no other computer reaches the Fonsos here, so a page
/// that adds a phone, or lists what is left to set up, asks this first.
///
/// It is known only once the Computers page has read it.
pub(crate) fn still_to_do(s: &App) -> bool {
    place(s).to_do()
}

/// Whether a sign-in picked now adds this computer as well, which the ways
/// to sign in then say.
pub(super) fn joins_too(s: &App, joining: &Joining) -> bool {
    let held = &s.panes.computers.add_here;
    rules::with_sign_in::joins_too(joining, held.here(), held.run())
}

/// Whether this computer is in an account itself.
pub(super) fn in_an_account(s: &App) -> bool {
    matches!(s.panes.computers.add_here.here(), Some(Standing::In(_)))
}

/// What the line with Leave your account says.
pub(super) fn member_words(s: &App) -> &'static str {
    if place(s) == Place::OtherAccount {
        rules::OTHER_ACCOUNT
    } else {
        desktop_rules::MEMBER
    }
}

fn shown(s: &App) -> Option<Shown> {
    let held = &s.panes.computers.add_here;
    let app_waits = match &s.panes.computers.desktop.preview {
        Some(preview) => preview.joining == Joining::AddingComputer,
        None => super::joining(s) == Some(Joining::AddingComputer),
    };
    rules::shown(&Facts {
        place: place(s),
        run: held.run(),
        app_waits,
        name: s
            .data
            .computers
            .inventory
            .as_ref()
            .and_then(|inventory| inventory.name.as_deref())
            .map(|name| s.data.display_computer_name(name)),
        signed_in_by: s.panes.computers.account.signed_in_by(),
        choosing: held.choosing,
        folded: held.folded,
    })
}

pub(super) fn card(s: &InWindow, pane: u64) -> Option<El> {
    let p = &s.palette;
    let looked_only = s.panes.computers.add_here.looked_only == Some(s.id());
    Some(match shown(s)? {
        Shown::Folded(folded, button) => group()
            .key(format!("computers-{pane}-here"))
            .child(
                styled(folded, scale::TEXT, p.ink_3)
                    .min_w(0.)
                    .shrink()
                    .wrap_anywhere(),
            )
            .child(button_el(s, pane, button)),
        Shown::Card { title, parts } => {
            sheet(false, p)
                .key(format!("computers-{pane}-here"))
                .child(styled(title, scale::TITLE, p.ink).min_w(0.).wrap_anywhere())
                .children((!parts.is_empty()).then(|| {
                    col()
                        .min_w(0.)
                        .gap(S8)
                        .pt(S2)
                        .children(parts.into_iter().map(|part| match part {
                            Part::Line(message) => words(message, p),
                            Part::Large(words) => large(&words, p),
                            Part::Buttons(buttons) => group().children(
                                buttons.into_iter().map(|button| button_el(s, pane, button)),
                            ),
                        }))
                        .children(looked_only.then(|| styled(LOOK_ONLY, scale::TEXT, p.ink_3)))
                }))
        }
    })
}

/// Words to compare with a browser's page, or a code to type, drawn large.
pub(in crate::panes::computers) fn large(words: &str, p: &crate::palette::Palette) -> El {
    styled(words, scale::PAGE, p.ink)
        .min_w(0.)
        .wrap_anywhere()
        .role("label")
        .label(words)
}

/// The key of a button of the card in `pane`.
fn button_key(pane: u64, id: &str, act: Act) -> String {
    match act {
        Act::Way(way) => format!("computers-{pane}-{id}-{}", way.name()),
        _ => format!("computers-{pane}-{id}"),
    }
}

fn button_el(s: &InWindow, pane: u64, shown: Button) -> El {
    let p = &s.palette;
    let act = shown.act;
    let button = if let Act::Way(way) = act {
        control_with_mark(
            shown.label,
            &Control::Plain,
            p,
            Some(sign_in::mark(Mark::Way(way), p)),
        )
        .press_fill(p.sheet_2)
    } else {
        let look = if shown.strong {
            Control::Primary
        } else {
            Control::Plain
        };
        control(shown.label, &look, Size::Form, p)
    };
    row()
        .min_w(0.)
        .center_y()
        .gap(S4)
        .child(
            button
                .key(button_key(pane, shown.id, act))
                .on_press(move |s: &mut App, tx: &mut Tx| press(s, pane, act, false, tx)),
        )
        .children(act.key().map(|key| key_cap(key, p)))
}

/// A key of the pane that stands beside one of the card's buttons.
pub(super) fn key(s: &mut App, pane: u64, name: &str, tx: &mut Tx) -> bool {
    let Some(act) = shown(s).and_then(|shown| shown.key(name)) else {
        return false;
    };
    press(s, pane, act, true, tx);
    true
}

fn press(s: &mut App, pane: u64, act: Act, key: bool, tx: &mut Tx) {
    if s.panes.computers.desktop.preview.is_some()
        || !shown(s).is_some_and(|shown| shown.offers(act))
    {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    if s.windows.get(window).gate.looks_only() {
        // This window starts nothing. It says so where the person would
        // otherwise wait for a browser.
        if matches!(act, Act::Add | Act::StartOver | Act::Way(_)) {
            s.panes.computers.add_here.looked_only = Some(window);
        }
        return;
    }
    let control = format!("here-{act:?}");
    let kind = if key {
        s.key_press(tx)
    } else {
        s.press_kind(&control, tx)
    };
    if kind == Press::Refused {
        return;
    }
    match act {
        Act::Add => {
            let held = &s.panes.computers.add_here;
            match rules::known_way(held.run(), s.panes.computers.account.signed_in_by()) {
                Some((way, method)) => start(s, window, &control, kind, way, method),
                None => s.panes.computers.add_here.choosing = true,
            }
        }
        Act::Way(way) => {
            if let Some(method) = way.method() {
                start(s, window, &control, kind, way, method);
            }
        }
        Act::NotNow => s.panes.computers.add_here.folded = true,
        Act::Unfold => s.panes.computers.add_here.folded = false,
        Act::Cancel => wire::cancel(s),
        Act::StartOver => {
            let over = s.panes.computers.add_here.run().and_then(Run::over_again);
            if let Some((way, method, account)) = over.map(|(w, m, a)| (w, m, a.to_owned()))
                && s.allows_press(window, &control, &rules::add(&account, method), kind)
            {
                wire::cancel(s);
                wire::begin(s, window, &account, way, method);
            }
        }
        Act::OpenPage | Act::CopyLink => {
            let Some(run) = s.panes.computers.add_here.run() else {
                return;
            };
            let (Some(page), Some(operation)) = (
                run.page().cloned(),
                rules::page_operation(act, run.account()),
            ) else {
                return;
            };
            if !s.allows_press(window, &control, &operation, kind) {
                return;
            }
            if act == Act::OpenPage {
                wire::open_page(s, &page, tx);
            } else {
                copy_text_then(s, page.expose().to_owned(), tx, |s, _, copied, _| {
                    if copied.is_ok() {
                        wire::link_copied(s);
                    }
                });
            }
            return;
        }
        Act::CopyDetails => {
            if let Some(details) = s.panes.computers.add_here.run().and_then(Run::details) {
                copy_text(s, details, tx);
            }
            return;
        }
        Act::CopyForget => {
            copy_text(s, rules::FORGET.into(), tx);
            return;
        }
        Act::Updates => {
            crate::shell::open_updates(s, tx);
            return;
        }
    }
    // The pressed button may be gone from the card now.
    crate::ui::focus(tx, pane_key(pane));
}

/// Starts the one run that this press authorises.
fn start(s: &mut App, window: WindowId, control: &str, kind: Press, way: Way, method: Method) {
    if !wire::may_begin(s) {
        return;
    }
    let account = match place(s) {
        Place::Missing(account) => Some(account.to_owned()),
        // Trying again while the status can't be read goes to the same
        // account.
        _ => s
            .panes
            .computers
            .add_here
            .run()
            .map(|run| run.account().to_owned()),
    };
    if let Some(account) = account
        && s.allows_press(window, control, &rules::add(&account, method), kind)
    {
        wire::begin(s, window, &account, way, method);
    }
}

pub(super) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    if s.panes.computers.desktop.preview.is_some() {
        return false;
    }
    let changed = wire::poll(s, tx);
    take_keyboard(s, tx);
    changed
}

/// Right after the app's own sign-in the card takes the keyboard, once, so
/// that Return goes on. It takes it only from its own page: never from
/// another pane, and never in a window that isn't the active one.
fn take_keyboard(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let held = &s.panes.computers.add_here;
    if held.took_keyboard
        || held.run().is_some()
        || !still_to_do(s)
        || s.panes
            .computers
            .account
            .signed_in_by()
            .is_none_or(|way| way.method().is_none())
        || !*s.windows.get(window).window_active
    {
        return;
    }
    let Some((pane, _)) = s
        .shown_panes(window)
        .into_iter()
        .find(|(_, component)| *component == Component::Computers)
    else {
        return;
    };
    let own = tx.focused().is_none_or(|focused| {
        focused == pane_key(pane)
            || focused.starts_with(&format!("computers-{pane}-"))
            || focused.starts_with(&format!("desktop-{pane}-"))
    });
    crate::shown::Shown::quiet(&mut s.panes.computers)
        .add_here
        .took_keyboard = true;
    if own {
        crate::ui::focus_when_shown(tx, button_key(pane, rules::ADD_ID, Act::Add));
    }
}

#[cfg(all(test, tests_in = "computers"))]
mod tests;
