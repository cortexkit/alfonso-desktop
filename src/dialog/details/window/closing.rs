//! Leaving the window while changes wait for Save. Whatever would take the
//! window away, Escape, its ×, or a press that leads somewhere else, first
//! asks in the place of the bar: throw them away, keep editing, or save them
//! and go once everything is taken. Until it is answered nothing is lost.

use std::rc::Rc;

use alfonso_core::panes::details_dialog::window as rules;
use rune::{El, Tx, row, text};

use super::super::draw::button;
use super::{Opened, about_changes, opened, opened_mut, over};
use crate::dialog::persona_config;
use crate::dialog::{Weight, close_now};
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{BODY, S8, S12};

pub(super) const QUESTION: &str = "details-closing";
pub(super) const KEEP: &str = "details-closing-keep";
pub(super) const DISCARD: &str = "details-closing-discard";

/// What happens once the window may go.
type Then = Rc<dyn Fn(&mut App, &mut Tx)>;

pub(super) struct Closing {
    then: Then,
    /// What had the keyboard when it was asked, which gets it back.
    focus: Option<String>,
    /// A Save is on its way, after which the window goes.
    saving: bool,
}

/// Whether the bar's place holds the question now.
fn asks(held: &super::Window) -> bool {
    held.closing.as_ref().is_some_and(|closing| !closing.saving)
}

fn counts(s: &App, opened: &Opened) -> (usize, usize) {
    (
        about_changes(s, opened).count(),
        persona_config::unsaved(s, opened.made_of()),
    )
}

/// The shared Save cannot save the About rows named in the close question.
pub(in crate::dialog) fn blocks_shared_save(s: &App, which: WindowId) -> bool {
    opened(s, which)
        .is_some_and(|held| asks(&held.window) && about_changes(s, held).next().is_some())
}

/// Does `then`, which takes the details away, at once or, where changes would
/// be lost with them, only when the person says so.
pub(in crate::dialog) fn leave(
    s: &mut App,
    tx: &mut Tx,
    then: impl Fn(&mut App, &mut Tx) + 'static,
) {
    let then: Then = Rc::new(then);
    if !hold(s, tx, &then) {
        then(s, tx);
    }
}

/// The same for whatever closes the dialog as such. Says whether it stays.
pub(in crate::dialog) fn holds(s: &mut App, tx: &mut Tx) -> bool {
    let then: Then = Rc::new(close_now);
    hold(s, tx, &then)
}

/// Keeps the window for the question, or until the Save under way is over.
/// False where nothing would be lost, or nobody could save or throw it away.
fn hold(s: &mut App, tx: &mut Tx, then: &Then) -> bool {
    let which = s.windows.id_of(tx.window_key());
    let Some(held) = opened(s, which) else {
        return false;
    };
    let window = &held.window;
    if held.left(s) || over(s, held) {
        return false;
    }
    let saving = persona_config::saving(s, &window.made);
    if saving
        && window
            .closing
            .as_ref()
            .is_some_and(|closing| closing.saving)
    {
        // Asked for a second time, the window doesn't wait for the answer.
        return false;
    }
    let lost = about_changes(s, held).next().is_some() || persona_config::loses(s, &window.made);
    if !saving && !lost {
        return false;
    }
    let focus = window
        .closing
        .as_ref()
        .and_then(|closing| closing.focus.clone())
        .or_else(|| tx.focused().map(str::to_owned));
    if let Some(opened) = opened_mut(s, which) {
        opened.window.closing = Some(Closing {
            then: then.clone(),
            focus,
            saving,
        });
    }
    if !saving {
        crate::ui::focus_when_shown(tx, KEEP);
    }
    tx.instant();
    true
}

/// Takes the question back and leaves everything as it is.
fn end(s: &mut App, which: WindowId) -> Option<Closing> {
    opened(s, which)?.window.closing.as_ref()?;
    opened_mut(s, which)?.window.closing.take()
}

/// A row can be saved or reset while the question is open. Once no change
/// remains, forget the request to close rather than leave an empty question.
pub(in crate::dialog) fn settle_close_question(s: &mut App, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    if opened(s, which).is_some_and(|held| asks(&held.window) && counts(s, held) == (0, 0)) {
        end(s, which);
        tx.instant();
        return true;
    }
    false
}

/// The window doesn't go: something was refused or is still missing.
pub(in crate::dialog) fn keep_open(s: &mut App, which: WindowId) {
    end(s, which);
}

/// Keep editing, from its button or with Escape. Says whether it was asked.
pub(super) fn keep(s: &mut App, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    let asked = opened(s, which).is_some_and(|opened| asks(&opened.window));
    if !asked {
        return false;
    }
    let focus = end(s, which).and_then(|closing| closing.focus);
    let focus = focus.or_else(|| opened(s, which).map(super::list_focus));
    if let Some(focus) = focus {
        crate::ui::focus_when_shown(tx, focus);
    }
    tx.instant();
    true
}

fn discard(s: &mut App, tx: &mut Tx) {
    if settle_close_question(s, tx) {
        return;
    }
    let which = s.windows.id_of(tx.window_key());
    persona_config::discard(s, tx);
    if let Some(closing) = end(s, which) {
        (closing.then)(s, tx);
    }
}

/// A Save went out: a window that was asked about goes when it is over.
pub(in crate::dialog) fn saving(s: &mut App, which: WindowId) {
    let asked = opened(s, which).is_some_and(|opened| asks(&opened.window));
    if asked
        && let Some(closing) =
            opened_mut(s, which).and_then(|opened| opened.window.closing.as_mut())
    {
        closing.saving = true;
    }
}

/// The last answer of a Save came. With everything `taken`, a window that
/// waited for it goes; otherwise it stays, with what wasn't taken in front.
pub(in crate::dialog) fn save_over(s: &mut App, which: WindowId, taken: bool, tx: &mut Tx) {
    let waited = opened(s, which)
        .and_then(|opened| opened.window.closing.as_ref())
        .is_some_and(|closing| closing.saving);
    if waited
        && let Some(closing) = end(s, which)
        && taken
    {
        (closing.then)(s, tx);
    }
}

pub(super) fn draw(s: &InWindow, opened: &Opened, tab: i32) -> Option<El> {
    if !asks(&opened.window) {
        return None;
    }
    let made = opened.made_of();
    let (about, shared) = counts(s, opened);
    if about + shared == 0 {
        return None;
    }
    let words = rules::not_saved(about + shared);
    let mut titles = persona_config::changed_titles(s, made);
    titles.extend(about_changes(s, opened).map(str::to_owned));
    let note = text(words.clone())
        .key(persona_config::NOTE)
        .font(BODY)
        .color(s.palette.ink)
        .min_w(0.)
        .shrink()
        .truncate()
        .help(titles.join("\n"));
    let press = |key, label, enabled, action: fn(&mut App, &mut Tx)| {
        button(s, key, label, Weight::Plain, enabled, action)
            .control
            .tab_index(tab)
    };
    Some(
        row()
            .key(QUESTION)
            .role("alertdialog")
            .label(words)
            .w_full()
            .min_w(0.)
            .grow(1.)
            .gap(S8)
            .center_y()
            .child(note)
            .child(row().grow(1.))
            .child(press(
                DISCARD,
                rules::DISCARD,
                about > 0 || persona_config::can_discard(s, made),
                discard,
            ))
            .child(
                press(KEEP, rules::KEEP_EDITING, true, |s, tx| {
                    keep(s, tx);
                })
                .autofocus(),
            )
            .children(
                (about == 0)
                    .then(|| persona_config::save_action(s, made, tab))
                    .flatten()
                    .map(|save| save.into_control().ml(S12 - S8)),
            ),
    )
}
