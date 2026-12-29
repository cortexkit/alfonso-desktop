//! Manage, the dialog behind the Recovery key row on Sign-ins & keys once
//! the vault keeps a key plainly: which recovery files the vault says were
//! made for the key, Make a copy…, and Replace…. What it lists and when it
//! may act are core's ([`alfonso_core::sign_ins::recovery::manage`]).
//!
//! Manage sends nothing and saves nothing. Make a copy… opens the choice of
//! file ([`super::recovery_choice`]), or the password file's step where that
//! is the only kind this computer makes; Replace… opens the review that
//! replaces the key ([`super::recovery_key`]). Each takes Manage's place in
//! its window, and only while the page still reads the key Manage opened
//! for as plainly kept: once a read says otherwise, or fails, both stay
//! off until the person opens Manage again.

use alfonso_core::sign_ins::recovery::manage::{self, Stale};
use alfonso_core::sign_ins::recovery::{self as rules, words};
use alfonso_core::sign_ins::recovery_choice::{Flow, Step};
use rune::{El, Tx, col, el, row, text};

use super::one_holder::Held;
use super::recovery_import::passkey_offered;
use super::recovery_key::{WIDTH, notice};
use super::{Dialog, Foot, Frame, Ground, Head};
use crate::icons::FILE;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::action::{Size, Weight};
use crate::ui::icon;
use crate::ui::scale::{RADIUS_CARD, S4, S8, S12, S16, S24, TEXT, TITLE};

pub(crate) const COPY: &str = "recovery-manage-copy";
pub(crate) const REPLACE: &str = "recovery-manage-replace";
pub(crate) const DONE: &str = "recovery-manage-done";
/// The list of files the vault says were made for the key.
pub(crate) const FILES: &str = "recovery-manage-files";
/// The line saying why Manage can't act any more, in place of the files.
pub(crate) const NOTICE: &str = "recovery-manage-notice";

/// How big a file's mark stands beside its name.
const FILE_MARK: f32 = 15.;
/// How thick the line between copying and replacing the key is.
const RULE: f32 = 1.;

pub struct Opened {
    /// The key Manage opened for. Its buttons act only while the page
    /// still reads this key as plainly kept.
    pub(crate) key: String,
    /// The page the window showed when Manage opened; showing another
    /// closes it.
    view: String,
    /// Why Manage can't act any more, once a read since it opened said so.
    /// It stays set when a later read shows the key again
    /// ([`Stale::after`]).
    pub(crate) stale: Option<Stale>,
}

/// Opens Manage over the window the press `tx` runs in, for the key the
/// page reads as plainly kept now. When another window shows a dialog for
/// the recovery key, that window is brought forward instead. Opening it
/// changes nothing.
pub(crate) fn open(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() || s.forward_to_holder(&Held::RecoveryKey, tx) {
        return;
    }
    let known = &s.panes.sign_ins.recovery.known;
    let Some(key) = known
        .status
        .as_ref()
        .filter(|status| manage::plainly_kept(status))
        .and_then(|status| status.recovery_key_id.clone())
    else {
        return;
    };
    let stale = manage::stale(&key, known);
    open_on(s, tx.window_key(), key, stale);
    tx.instant();
}

/// Opens Manage over the window `which` for the key `key`, holding `stale`,
/// as a press or a scene opens it.
pub(crate) fn open_on(s: &mut App, which: impl Which, key: String, stale: Option<Stale>) {
    let view = s.view_of(which).id.clone();
    s.open_dialog(
        which,
        Dialog::RecoveryManage(Box::new(Opened { key, view, stale })),
    );
}

pub(crate) fn opened(s: &App, window: WindowId) -> Option<&Opened> {
    if !s.windows.has(window) {
        return None;
    }
    match s.windows.get(window).dialog.as_ref()? {
        Dialog::RecoveryManage(opened) => Some(opened),
        _ => None,
    }
}

fn opened_mut(s: &mut App, window: WindowId) -> Option<&mut Opened> {
    if !s.windows.has(window) {
        return None;
    }
    match s.windows.get_mut(window).dialog.as_mut()? {
        Dialog::RecoveryManage(opened) => Some(opened),
        _ => None,
    }
}

/// Why `opened` can't act, by what it holds and the page's latest read.
fn stale_now(s: &App, opened: &Opened) -> Option<Stale> {
    Stale::after(
        opened.stale,
        manage::stale(&opened.key, &s.panes.sign_ins.recovery.known),
    )
}

/// A read of the key's state reached the page: each Manage keeps why it
/// can't act any more, should the read say so.
pub(crate) fn status_read(s: &mut App) {
    for window in s.windows.ids() {
        let Some(opened) = opened(s, window) else {
            continue;
        };
        let stale = stale_now(s, opened);
        if stale != opened.stale
            && let Some(opened) = opened_mut(s, window)
        {
            opened.stale = stale;
        }
    }
}

/// Closes each Manage whose window shows another page now. Returns
/// whether one closed.
pub(crate) fn update(s: &mut App) -> bool {
    let mut changed = false;
    for window in s.windows.ids() {
        if opened(s, window).is_some_and(|opened| opened.view != s.view_of(window).id) {
            s.close_dialog(window);
            changed = true;
        }
    }
    changed
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let stale = stale_now(s, opened);
    let ready = stale.is_none();
    let mut body = Vec::new();
    if let Some(stale) = stale {
        // A failed read can't confirm the headline any more than the files.
        body.push(notice(s, stale.notice(), false).key(NOTICE));
    } else if let Some(status) = &s.panes.sign_ins.recovery.known.status {
        body.push(
            col()
                .w_full()
                .min_w(0.)
                .gap(S4)
                .child(
                    text(words::MANAGE_HEADLINE)
                        .font(TITLE)
                        .color(p.ink)
                        .w_full()
                        .min_w(0.)
                        .wrap(),
                )
                .child(sub(s, words::MANAGE_BODY)),
        );
        body.extend(files(s, &manage::files(status, s.zone())));
    }
    body.push(choice(
        s,
        words::COPY_TITLE,
        manage::copy_line(passkey_offered(s)),
        action(s, COPY, words::COPY_ACTION, false, ready, copy_pressed),
    ));
    body.push(el().w_full().h(RULE).fill(p.rule).a11y_hidden());
    body.push(choice(
        s,
        words::REPLACE_TITLE,
        words::REPLACE_LINE,
        action(
            s,
            REPLACE,
            words::REPLACE_ACTION,
            true,
            ready,
            replace_pressed,
        ),
    ));
    let mut foot = Foot::new([]);
    foot.actions.push(super::recovery_key::button(
        s,
        DONE,
        words::DONE,
        true,
        super::close,
    ));
    Frame {
        width: WIDTH,
        label: words::TITLE.into(),
        ground: Ground::Flat(p.sheet),
        focus_surface: false,
        scroll: true,
        head: Head::new(s, words::TITLE),
        body: col()
            .w_full()
            .min_w(0.)
            .padding(S16)
            .gap(S12)
            .children(body),
        foot,
    }
}

/// A line under a title, in the quieter ink.
fn sub(s: &App, line: &str) -> El {
    text(line)
        .font(TEXT)
        .color(s.palette.ink_2)
        .w_full()
        .min_w(0.)
        .wrap()
}

/// The files the vault says were made for the key, each with the day it
/// was made; nothing when it says none.
fn files(s: &App, files: &[manage::File]) -> Option<El> {
    if files.is_empty() {
        return None;
    }
    let p = &s.palette;
    Some(
        col()
            .key(FILES)
            .w_full()
            .min_w(0.)
            .gap(S8)
            .children(files.iter().map(|file| {
                row()
                    .role("group")
                    .label(format!("{}, {}", file.kind, file.made))
                    .w_full()
                    .min_w(0.)
                    .gap(S8)
                    .center_y()
                    .px(S12)
                    .py(S12)
                    .radius(RADIUS_CARD)
                    .fill(p.sheet_2)
                    .child(icon(&FILE, FILE_MARK, p.ink_2).a11y_hidden())
                    .child(
                        text(file.kind)
                            .font(TEXT)
                            .color(p.ink)
                            .grow(1.)
                            .min_w(0.)
                            .shrink()
                            .truncate()
                            .a11y_hidden(),
                    )
                    .child(
                        text(file.made.to_string())
                            .font(TEXT)
                            .color(p.ink_3)
                            .nowrap()
                            .a11y_hidden(),
                    )
            })),
    )
}

/// A title and the line under it, with the button that acts on them at
/// the side.
fn choice(s: &App, title: &'static str, line: &'static str, button: El) -> El {
    row()
        .role("group")
        .label(title)
        .w_full()
        .min_w(0.)
        .gap(S24)
        .center_y()
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(S4)
                .child(
                    text(title)
                        .font(TITLE)
                        .color(s.palette.ink)
                        .w_full()
                        .min_w(0.)
                        .wrap(),
                )
                .child(sub(s, line)),
        )
        .child(button)
}

/// A body button, off once Manage can't act. `danger` draws its words in
/// the colour of a change that can't be taken back. It stands beside its
/// choice's words, so it is compact. A pointer press also gives it the
/// keyboard, so Tab goes on from it as from the dialog's other controls.
fn action(
    s: &App,
    key: &'static str,
    words: &'static str,
    danger: bool,
    ready: bool,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let weight = if danger && ready {
        Weight::PlainDanger
    } else {
        Weight::Plain
    };
    let button = crate::ui::action::button(&s.palette, words, weight, Size::Compact, ready)
        .focus_on_press()
        .key(key)
        .press_on_return();
    if ready {
        button.on_press(press)
    } else {
        button
    }
}

/// The window `tx` runs in, and the key its Manage opened for, when that
/// Manage may act now: still open there over the page it opened on, and the
/// page still reading that key as plainly kept with no failed read since.
fn acting(s: &App, tx: &Tx) -> Option<(WindowId, String)> {
    if tx.key_repeat() {
        return None;
    }
    let window = s.windows.id_of(tx.window_key());
    let opened = opened(s, window)?;
    (opened.view == s.view_of(window).id && stale_now(s, opened).is_none())
        .then(|| (window, opened.key.clone()))
}

/// Make a copy…: the choice of file takes Manage's place, or the password
/// file's step where this computer makes no passkey files. Nothing is sent.
fn copy_pressed(s: &mut App, tx: &mut Tx) {
    let Some((window, key)) = acting(s, tx) else {
        return;
    };
    let flow = Flow::copy(key, passkey_offered(s));
    let password = matches!(flow.step, Step::Password { .. });
    super::recovery_choice::open(s, window, flow);
    if password {
        crate::ui::focus_when_shown(tx, super::recovery_choice::FIRST);
    }
    tx.instant();
}

/// Replace…: the review that replaces the key takes Manage's place. Nothing
/// is sent.
fn replace_pressed(s: &mut App, tx: &mut Tx) {
    let Some((window, _)) = acting(s, tx) else {
        return;
    };
    crate::panes::sign_ins::recovery::asks_anew(s);
    let step = rules::opening(s.panes.sign_ins.recovery.known.status.as_ref());
    super::recovery_key::open(s, window, step);
    tx.instant();
}
