//! The publisher a release is published under: the one verified name as it
//! is, or a picker of the several verified names, in the preparation's
//! form; and, when there is none to choose, the note that says why: none
//! is set up, or the list couldn't be read. A failed read's Check again
//! only reads the list again.

use alfonso_core::panes::persona_editor::save::CLOSE;
use alfonso_core::panes::persona_publish::prepare::{self as rules, Choice};
use rune::{El, Key, Mods, TextStyle, Tx, col, row};

use super::prepare::{FIELD_HEIGHT, labelled};
use super::{
    INSET, LINE, Opened, STRONG, check_again_button, close_button, dialog_mut, dialog_of, key,
    source, words,
};
use crate::dialog::{BODY_TAB, Dialog, FootAction};
use crate::icons;
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{RADIUS_CONTROL, S10, TITLE};
use crate::ui::{REGULAR, icon};

/// The note's body: its least height (it grows for longer words), the room
/// above its first line, under it and before the last line.
const NOTE_HEIGHT: f32 = 139.;
const NOTE_ABOVE: f32 = 21.;
const UNDER_HEADLINE: f32 = 15.5;
const BEFORE_LAST: f32 = 22.;
/// The words beside the one verified name, and the room between them.
const VERIFIED_SIZE: f32 = 12.5;
const VERIFIED: TextStyle = TextStyle::new(VERIFIED_SIZE, REGULAR).lh(16.);
const VERIFIED_GAP: f32 = 16.5;
/// The chevron at the end of the picker.
const CHEVRON: f32 = 13.;

/// The note shown when there is no publisher to choose: `headline`, then
/// `advice`, then `quiet`, over the foot's `actions`.
pub(super) fn note(
    s: &InWindow,
    serial: u64,
    headline: String,
    advice: Option<String>,
    quiet: Option<String>,
    actions: Vec<FootAction>,
) -> (El, Vec<FootAction>) {
    let p = &s.palette;
    let body = col()
        .key(key(serial, "note"))
        .w_full()
        .min_w(0.)
        .min_h(NOTE_HEIGHT)
        .px(INSET)
        .pt(NOTE_ABOVE)
        .child(words(headline, STRONG, p.ink).shrink().wrap())
        .children(advice.map(|advice| {
            col()
                .w_full()
                .min_w(0.)
                .pt(UNDER_HEADLINE)
                .child(words(advice, LINE, p.ink).shrink().wrap())
        }))
        .children(quiet.map(|quiet| {
            col()
                .w_full()
                .min_w(0.)
                .pt(BEFORE_LAST)
                .child(words(quiet, LINE, p.ink_3).shrink().wrap())
        }));
    (body, actions)
}

/// The note for `choice` when it offers no publisher: still reading, none
/// set up, or a read that failed.
pub(super) fn draw(s: &InWindow, opened: &Opened, choice: Choice<'_>) -> (El, Vec<FootAction>) {
    let (window, serial) = (s.id(), opened.serial);
    let computer = opened.computer.as_deref();
    let quiet = Some(rules::still_private(&opened.title));
    let close = close_button(s, serial, CLOSE);
    match choice {
        Choice::Failed => {
            let (body, actions) = note(
                s,
                serial,
                rules::failed_headline(computer),
                Some(rules::FAILED_ADVICE.into()),
                quiet,
                vec![
                    close,
                    check_again_button(s, serial, move |s: &mut App, _: &mut Tx| {
                        check_again(s, window, serial)
                    }),
                ],
            );
            (body.role("alert"), actions)
        }
        Choice::None => note(
            s,
            serial,
            rules::none_headline(computer),
            Some(rules::none_advice(computer)),
            quiet,
            vec![close],
        ),
        _ => note(
            s,
            serial,
            rules::checking(computer),
            None,
            quiet,
            vec![close],
        ),
    }
}

/// The Publisher row of the form: the one verified name with the words
/// that say it is verified, or the picker of several.
pub(super) fn publisher_row(s: &InWindow, opened: &Opened) -> El {
    let p = &s.palette;
    let (window, serial) = (s.id(), opened.serial);
    let control = match opened.preparation.choice() {
        Choice::Several { picked, .. } => {
            return labelled(
                s,
                rules::PUBLISHER,
                picker(s, window, serial, &picked.scope),
            );
        }
        Choice::One(one) => {
            let verified = rules::verified_on(opened.computer.as_deref());
            row()
                .w_full()
                .min_w(0.)
                .h(FIELD_HEIGHT)
                .center_y()
                .gap(VERIFIED_GAP)
                .label(format!("{}, {}, {verified}", rules::PUBLISHER, one.scope))
                .child(
                    words(one.scope.clone(), TITLE, p.ink)
                        .shrink()
                        .truncate()
                        .a11y_hidden(),
                )
                .child(
                    words(verified, VERIFIED, p.ink_3)
                        .shrink()
                        .truncate()
                        .a11y_hidden(),
                )
        }
        _ => row(),
    };
    labelled(s, rules::PUBLISHER, control)
}

/// The picker of the verified names, showing the one picked. A press, or
/// Return or Space while it holds the keyboard, opens its menu.
fn picker(s: &InWindow, window: WindowId, serial: u64, shown: &str) -> El {
    let p = &s.palette;
    let anchor = key(serial, "publisher");
    let menu_open = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(&anchor));
    crate::menu::trigger(
        row()
            .w_full()
            .min_w(0.)
            .h(FIELD_HEIGHT)
            .center_y()
            .px(S10)
            .radius(RADIUS_CONTROL)
            .fill(p.raised)
            .border(1., p.control_rule)
            .border_layout()
            .key(anchor)
            .role("button")
            .label(format!("{}, {shown}", rules::PUBLISHER))
            .focusable(true)
            .tab_index(BODY_TAB)
            .cursor(rune::Cursor::Pointer)
            .focus_visible_within_ring(2., 0., p.control_ring)
            .justify_between()
            .gap(S10)
            .child(
                words(shown.to_owned(), super::prepare::VALUE, p.ink)
                    .shrink()
                    .truncate()
                    .a11y_hidden(),
            )
            .child(icon(&icons::CHEVRON_DOWN, CHEVRON, p.ink_3).a11y_hidden())
            .on_press(move |s: &mut App, tx: &mut Tx| open_publishers(s, window, serial, tx))
            .on_key(move |s: &mut App, ev, tx| {
                let opens = matches!(&ev.key, Key::Enter)
                    || matches!(&ev.key, Key::Text(typed) if typed == " ");
                if !opens || ev.mods != Mods::default() {
                    return false;
                }
                if !tx.key_repeat() {
                    open_publishers(s, window, serial, tx);
                }
                true
            }),
        menu_open,
    )
}

/// The menu of the verified names of dialog `serial`, with the one picked
/// checked. None once the form no longer stands: while its preparation
/// waits for an answer, and once the folder is written.
fn menu(opened: &Opened, window: WindowId) -> Option<crate::menu::Opened> {
    let serial = opened.serial;
    if !opened.preparation.editable() {
        return None;
    }
    let Choice::Several { publishers, picked } = opened.preparation.choice() else {
        return None;
    };
    let checked = publishers.iter().position(|one| one == picked);
    let items = publishers
        .iter()
        .map(|one| {
            let scope = one.scope.clone();
            crate::menu::Item::action(one.scope.clone(), move |s: &mut App, _: &mut Tx| {
                pick(s, window, serial, &scope)
            })
        })
        .collect();
    Some(
        crate::menu::Opened::new(key(serial, "publisher"), rules::PUBLISHER, items)
            .checked(checked)
            .highlight_checked()
            .align_start(),
    )
}

/// Opens the menu of the verified names, while the form stands over the
/// connection the dialog opened over. After that connection was replaced it
/// says so instead, as Prepare preview does.
fn open_publishers(s: &mut App, window: WindowId, serial: u64, tx: &mut Tx) {
    if !editable(s, window, serial) || reconnected(s, window, serial) {
        return;
    }
    if let Some(menu) = dialog_of(s, window, serial).and_then(|opened| menu(opened, window)) {
        menu.show(s, tx);
    }
}

/// Whether dialog `serial` is open and its form still stands.
fn editable(s: &App, window: WindowId, serial: u64) -> bool {
    dialog_of(s, window, serial).is_some_and(|opened| opened.preparation.editable())
}

/// Whether the connection dialog `serial` opened over was replaced since.
/// When it was, the dialog says so, and the press sends and changes nothing
/// else.
fn reconnected(s: &mut App, window: WindowId, serial: u64) -> bool {
    let current = s.data.persona_list.generation;
    let Some(opened) = dialog_mut(s, window, serial) else {
        return false;
    };
    if opened.generation == current {
        return false;
    }
    opened.problem = Some(rules::reconnected(opened.computer.as_deref()));
    true
}

/// Picks the verified publisher of `scope` in dialog `serial`. A pick from
/// the menu of a dialog that has closed or been replaced, over a connection
/// replaced since, of a name the list no longer verifies, or once the form
/// no longer stands (core's `Preparation::pick`), changes nothing.
fn pick(s: &mut App, window: WindowId, serial: u64, scope: &str) {
    if !editable(s, window, serial) || reconnected(s, window, serial) {
        return;
    }
    if let Some(opened) = dialog_mut(s, window, serial) {
        opened.preparation.pick(scope);
    }
}

#[cfg(test)]
pub(crate) fn pick_as_drawn(s: &mut App, window: WindowId, serial: u64, scope: &str) {
    pick(s, window, serial, scope);
}

/// Check again under a failed read: reads the verified publishers once
/// more. It sends nothing else.
fn check_again(s: &mut App, window: WindowId, serial: u64) {
    let failed =
        dialog_of(s, window, serial).is_some_and(|opened| opened.preparation.may_check_again());
    if failed {
        source::read_publishers(s, window, serial);
    }
}

#[cfg(test)]
pub(crate) fn check_again_as_drawn(s: &mut App, window: WindowId, serial: u64) {
    check_again(s, window, serial);
}

// --- Sample states ---

/// The note over the Catalog with Reviewer picked when Studio has no verified
/// publisher. Nothing is sent.
pub(crate) fn publisher_none_scene(s: &mut App) {
    super::prepare::scene(s, source::SCENE_NONE, |opened| opened);
}

/// The note when the publishers couldn't be read. Nothing is sent.
pub(crate) fn publisher_error_scene(s: &mut App) {
    super::prepare::scene(s, source::SCENE_FAILED, |opened| opened);
}

/// Opens the menu of the verified names over the preparation in the
/// window's first dialog, as a scene shows it open.
pub(super) fn open_menu_for_scene(s: &mut App) {
    let window = s.windows.first_id();
    let menu = match s.windows.get(window).dialog.as_ref() {
        Some(Dialog::PersonaPublish(opened)) => menu(opened, window),
        _ => None,
    };
    if let Some(menu) = menu {
        *s.windows.get_mut(window).menu = Some(menu);
    }
}
