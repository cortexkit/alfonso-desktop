//! The details of an Alfonso that lives on another of the person's
//! computers: the note at the top that says so, and the words a row shows
//! in its button's place when only that computer can make the change. What
//! each row shows is core's rule (`alfonso_core::panes::details_dialog::
//! elsewhere`); this file only draws it.

use alfonso_core::panes::details_dialog::elsewhere::{self as rules, Away, Change, Control};
use alfonso_core::panes::details_dialog::remote_actions::{Action, Approval, Review};
use alfonso_core::panes::details_dialog::shown_source::ShownSource;
use rune::{El, Tx, row};

use super::draw::{button, line, wrap};
use super::{Opened, remote};
use crate::dialog::Weight;
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{RADIUS_CARD, S10, S12};

/// The type size, in points, of the note at the top of the details and of
/// the words a row shows in place of its button: the size of the dialog's
/// other row notices.
pub(super) const NOTICE_SIZE: f32 = 12.;

/// The side, in points, of the computer icon beside that note.
const ICON_SIZE: f32 = 14.;

/// The widest, in points, the words in place of a row's button may be. A
/// long computer name is cut short there, so the row's value keeps its room.
const THERE_WIDTH: f32 = 260.;

/// The computer that holds `agent`, when that isn't this one.
pub(super) fn away<'a>(s: &'a App, agent: &str) -> Option<Away<'a>> {
    s.data
        .elsewhere(agent)
        .then(|| Away::new(s.data.holder_name(agent), s.data.waiting_to_write(agent)))
}

/// The paired action whose offers decide the row of `change` for an
/// Alfonso a paired computer holds, for the rows that have one.
pub(super) fn edit_action(change: Change) -> Option<Action> {
    match change {
        Change::Purpose => Some(Action::ChangePurpose),
        Change::Persona => Some(Action::ChangePersona),
        _ => None,
    }
}

pub(super) fn control(s: &App, opened: &Opened, change: Change) -> Control {
    // The Purpose and Persona rows follow where the details show the
    // Alfonso from, not only whether it is read from elsewhere: this
    // computer's own rule for one it holds, the holder's offers for one a
    // paired computer holds, and a disabled button while the computer that
    // holds it can't be named, so nothing on this computer stands in.
    if let Some(action) = edit_action(change) {
        return remote::control(s, opened, action, &remote::Subject::default())
            .unwrap_or_else(|| rules::control(change, None));
    }
    rules::control(change, away(s, opened.agent()).as_ref())
}

/// Whether the row draws its button and the button can act.
pub(super) fn can_press(s: &App, opened: &Opened, change: Change) -> bool {
    control(s, opened, change).button() == Some(true)
}

pub(super) fn has_button(s: &App, opened: &Opened, change: Change) -> bool {
    control(s, opened, change).button().is_some()
}

/// The words in a button's place. They give way before the row's value does.
pub(super) fn there(s: &App, key: &'static str, words: String) -> El {
    line(words, NOTICE_SIZE, s.palette.ink_3)
        .key(key)
        .max_w(THERE_WIDTH)
}

pub(super) fn in_place(s: &App, key: &'static str, control: Control) -> Option<El> {
    match control {
        Control::There(words) => Some(there(s, key, words)),
        Control::Button { .. } | Control::Nothing => None,
    }
}

/// A row's action: its button, made from whether it can act, or the words
/// in its place; none when the row draws neither.
pub(super) fn action(
    s: &App,
    opened: &Opened,
    change: Change,
    key: &'static str,
    button: impl FnOnce(bool) -> El,
) -> Option<El> {
    match control(s, opened, change) {
        Control::Button { enabled } => Some(button(enabled)),
        Control::There(words) => Some(there(s, key, words)),
        Control::Nothing => None,
    }
}

pub(super) const SETUP: &str = "details-approval-setup";

/// Leaving for Computers must not discard an edit in this dialog or one underneath.
fn can_leave(s: &App, which: WindowId) -> bool {
    let window = s.windows.get(which);
    window.dialog.as_ref().is_some_and(|d| d.at_rest())
        && window.covered_dialogs.iter().all(|(d, _)| d.at_rest())
        && !window.holds.is_holding()
}

pub(super) fn setup_target(s: &App, which: WindowId) -> Option<Review<WindowId>> {
    let review = remote::review(s, which)?;
    (remote::holder_approval(s, &review.source) == Approval::Missing && can_leave(s, which))
        .then_some(review)
}

fn open_setup(s: &mut App, tx: &mut Tx, drawn: &Review<WindowId>) {
    let which = s.windows.id_of(tx.window_key());
    if setup_target(s, which).as_ref() != Some(drawn) {
        return;
    }
    let ShownSource::Paired(holder) = &drawn.source else {
        return;
    };
    while s.windows.get(which).dialog.is_some() {
        s.close_dialog(which);
    }
    crate::panes::computers::open_on(s, &holder.fingerprint, tx);
}

/// Show the paired computer's connection notice or approval setup, if needed.
pub(super) fn note(s: &InWindow, opened: &Opened, name: &str) -> Option<El> {
    let away = away(s, opened.agent())?;
    let source = s.data.shown_source(opened.agent());
    let approval = remote::holder_approval(s, &source);
    let words = rules::approval_note(name, &away, approval)?;
    let setup = (approval == Approval::Missing).then(|| {
        let target = setup_target(s, s.id());
        button(
            s,
            SETUP,
            rules::SET_UP,
            Weight::Plain,
            target.is_some(),
            move |s, tx| {
                if let Some(review) = &target {
                    open_setup(s, tx, review);
                }
            },
        )
        .control
    });
    let p = &s.palette;
    Some(
        row()
            .key("details-elsewhere-note")
            .mx(20.)
            .mt(S12)
            .px(S12)
            .py(S10)
            .gap(S10)
            .center_y()
            .min_w(0.)
            .radius(RADIUS_CARD)
            .fill(p.sheet_2)
            .child(crate::ui::icon(&crate::icons::MONITOR, ICON_SIZE, p.ink_2).a11y_hidden())
            .child(wrap(words, NOTICE_SIZE, p.ink_2).grow(1.).shrink())
            .children(setup),
    )
}

/// The Folders row's words for an Alfonso on another computer, while only
/// that computer changes them: none while the row shows that computer's
/// own folders.
pub(super) fn folders(s: &App, opened: &Opened) -> Option<(String, Control)> {
    if matches!(
        s.data.shown_source(opened.agent()),
        ShownSource::Unavailable(_)
    ) {
        return None;
    }
    let away = away(s, opened.agent())?;
    if super::folders::shown_there(s, opened) {
        return None;
    }
    let control = rules::control(Change::Folders, Some(&away));
    control
        .button()
        .is_none()
        .then(|| (rules::folders(&away), control))
}

/// The Place row's words under its tree for an Alfonso on another
/// computer: where a change of whom it reports to is confirmed, and that
/// computer's name while a change waits for it.
pub(super) fn place_words(s: &App, opened: &Opened) -> Option<(String, String)> {
    let away = away(s, opened.agent())?;
    Some((rules::confirm_there(&away), rules::confirming(&away)))
}
