//! Deleting one kept version of a private persona from the Catalog's card:
//! the confirmation, which names the computer the copy is kept on and what
//! the deletion leaves alone, and, when the service refuses because the
//! copy is still in use, what still uses it.
//!
//! The confirmation writes through a core opening of its own, bound to the
//! computer and connection the card was drawn from. It reads that
//! computer's list of private personas when it opens; only that list,
//! showing exactly this version, can back the deletion
//! (`Opening::reserve_delete`). Delete version sends it once, through
//! the input gate.

use alfonso_core::panes::persona_authoring::{ComputerId, DeleteEligibility, NotReserved, Opening};
use alfonso_core::panes::persona_editor::save::{self as rules, Asked, Stage};
use alfonso_core::wire::cloud_catalog::browse::Kind;
use alfonso_core::wire::persona_authoring::SlotReference;
use rune::{El, TextStyle, Tx, col};

use super::{
    INSET, LINE, LINE_SIZE, Opened, STRONG, View, blocked, button, close_button, dialog_mut,
    dialog_of, fresh_key, key, source, words,
};
use crate::dialog::persona_editor::next_token;
use crate::dialog::{Dialog, FootAction};
use crate::panes::catalog::personas::HERE;
use crate::source::persona_list::with_owner;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::REGULAR;
use crate::ui::action::Weight;

/// The confirmation's and the in-use note's bodies: their least heights (they
/// grow for longer words), the room above their first line and before their
/// paragraph, the paragraph's line and the widest it runs.
const CONFIRM_HEIGHT: f32 = 144.;
const IN_USE_HEIGHT: f32 = 153.;
const BODY_ABOVE: f32 = 20.;
const CONFIRM_GAP: f32 = 16.5;
const CONFIRM_WIDTH: f32 = 388.;
const IN_USE_GAP: f32 = 18.;
const ADVICE: TextStyle = TextStyle::new(LINE_SIZE, REGULAR).lh(21.);
const ADVICE_WIDTH: f32 = 405.;

/// The title of the Catalog persona the private copy `slot` was copied
/// from, as the Catalog lists it, or its package name when it doesn't.
fn original(s: &App, which: impl Which, slot: &SlotReference) -> Option<String> {
    let row = crate::panes::catalog::personas::private_row(s, which, slot)?;
    let release = row.forked_from()??;
    let title = s
        .data
        .cloud_catalog
        .packages
        .iter()
        .flatten()
        .find(|package| package.kind == Kind::Persona && package.name == release.name.as_str())
        .and_then(|package| package.title.clone());
    Some(title.unwrap_or_else(|| release.name.as_str().to_owned()))
}

/// The confirmation that deletes the kept version `slot` of the private
/// persona `title`, kept on the computer named `computer`, over window
/// `which`; the keyboard goes back to `return_focus` when it closes. It
/// asks for the computer's list at once.
pub(crate) fn open_delete(
    s: &mut App,
    which: impl Which,
    slot: SlotReference,
    title: String,
    computer: Option<String>,
    return_focus: String,
) {
    let window = s.windows.id_of(which);
    let original = original(s, window, &slot);
    let generation = s.data.persona_list.generation;
    let mut opened = deleting(slot, &title, computer.as_deref(), generation, original);
    opened.return_focus = Some(return_focus);
    let serial = opened.serial;
    s.open_dialog(window, Dialog::PersonaSave(Box::new(opened)));
    source::read_for_confirm(s, window, serial);
}

/// The confirmation for `slot` of `title` on `computer`, over connection
/// `generation` to this computer, before its list is read.
pub(crate) fn deleting(
    slot: SlotReference,
    title: &str,
    computer: Option<&str>,
    generation: u64,
    original: Option<String>,
) -> Opened {
    let token = next_token();
    let opening = Opening::new(token, ComputerId::new(HERE), generation);
    let slot_held = slot.clone();
    let view = View::Confirm {
        slot,
        original,
        problem: None,
    };
    let mut opened = Opened::new(token, title, computer.map(str::to_owned), view);
    opened.slot = Some(slot_held);
    opened.own = Some(Box::new(opening));
    opened
}

/// The request and its consequence must come from the same complete reply.
pub(super) fn review(s: &App, opened: &Opened) -> Option<(DeleteEligibility, rules::Deletion)> {
    let View::Confirm { slot, .. } = &opened.view else {
        return None;
    };
    let opening = opened.own.as_deref()?;
    let eligible = opening.may_delete(&s.data.persona_list.owner, slot).ok()?;
    if eligible.binding().generation != s.data.persona_list.generation {
        return None;
    }
    Some((eligible, rules::Deletion::reviewed(opening.list()?, slot)?))
}

/// A new list may change only the version that would become current.
/// A pointer held across that update must not land on the new button.
fn control(review: &DeleteEligibility) -> String {
    format!("delete-{}", review.list())
}

/// Delete version: reserves the deletion of exactly the version the
/// confirmation names on the list it read, passes the gate with exactly
/// that write, and sends it once. A press on a confirmation that was
/// replaced or no longer confirms sends nothing.
fn delete(s: &mut App, window: WindowId, serial: u64, drawn: &DeleteEligibility, tx: &mut Tx) {
    // A connection change the window has heard of but not yet followed
    // drops the confirmation's list before the press can use it.
    source::follow_connection(s);
    let Some(opened) = dialog_of(s, window, serial) else {
        return;
    };
    if !review(s, opened).is_some_and(|(current, _)| current == *drawn) {
        return;
    }
    let slot = drawn.slot().clone();
    let (title, computer_name) = (opened.title.clone(), opened.computer.clone());
    let say = |s: &mut App, said: String| {
        if let Some(opened) = dialog_mut(s, window, serial)
            && let View::Confirm { problem, .. } = &mut opened.view
        {
            *problem = Some(said);
        }
    };
    if !source::can_send(s, &drawn.binding().computer) {
        say(s, rules::NOT_CONNECTED.into());
        return;
    }
    let reserved = with_owner(s, |s, owner| {
        let opening = dialog_mut(s, window, serial)?.own.as_deref_mut()?;
        let computer = opening.binding().computer;
        Some(
            opening
                .reserve_delete(owner, slot, fresh_key())
                .map(|reservation| {
                    let write = opening.reserved(&reservation).cloned();
                    (reservation, write, computer)
                }),
        )
    });
    let (reservation, write, computer) = match reserved {
        None => return,
        Some(Ok((reservation, Some(write), computer))) => (reservation, write, computer),
        Some(Ok((_, None, _))) => return,
        Some(Err(reason)) => {
            let view = blocked(s, Asked::Delete, &reason, &title, computer_name.as_deref());
            match view {
                View::Blocked { check: Some(_), .. } => {
                    if let Some(opened) = dialog_mut(s, window, serial) {
                        opened.view = view;
                    }
                }
                View::Blocked { said, .. } => say(s, said),
                _ => {}
            }
            return;
        }
    };
    let operation = rules::operation(&computer, &write);
    if !s.allows(&key(serial, &control(drawn)), &operation, tx) {
        if let Some(opening) = dialog_mut(s, window, serial).and_then(|o| o.own.as_deref_mut()) {
            opening.cancel(&reservation);
        }
        return;
    }
    let released = with_owner(s, |s, owner| {
        let opening = dialog_mut(s, window, serial)?.own.as_deref_mut()?;
        Some(opening.release(owner, &reservation))
    });
    match released {
        Some(Ok(dispatch)) => {
            if let Some(opened) = dialog_mut(s, window, serial) {
                opened.view = View::Write {
                    asked: Asked::Delete,
                    persona: title,
                    stage: Stage::Sent(dispatch.ticket().clone()),
                    earlier: false,
                };
            }
            source::send_write(s, window, serial, dispatch);
        }
        Some(Err(reason)) => {
            let said = rules::not_sent(&reason, &title, computer_name.as_deref());
            say(s, said);
        }
        None => {}
    }
}

#[cfg(test)]
pub(crate) fn delete_as_drawn(s: &mut App, window: WindowId, serial: u64, tx: &mut Tx) {
    if let Some(Dialog::PersonaSave(opened)) = s.windows.get(window).dialog.as_ref()
        && let Some((drawn, _)) = review(s, opened)
    {
        delete(s, window, serial, &drawn, tx);
    }
}

/// Check again under a list that couldn't be read: reads it once more.
fn read_list_again(s: &mut App, window: WindowId, serial: u64) {
    source::follow_connection(s);
    let failed = dialog_of(s, window, serial).is_some_and(|opened| {
        matches!(opened.view, View::Confirm { problem: None, .. })
            && opened
                .own
                .as_deref()
                .is_some_and(|o| o.list_failed() || o.list().is_some())
            && review(s, opened).is_none()
    });
    if failed {
        source::read_for_confirm(s, window, serial);
    }
}

/// The connection to this computer was lost, replaced or made again as
/// `generation` since the deletion's own opening was bound to it: the list
/// read over it backs nothing now. A confirmation still asking the person
/// says so, with the words of a review that changed, and its list is never
/// read again: the person confirmed what an earlier connection showed, so
/// the confirmation is opened again from the card. A step whose deletion
/// went out keeps following that deletion. Returns whether the opening moved.
pub(super) fn reconnected(opened: &mut Opened, generation: u64) -> bool {
    let Some(opening) = opened.own.as_deref_mut() else {
        return false;
    };
    if opening.binding().generation == generation {
        return false;
    }
    opening.reconnect(generation);
    let said = rules::not_sent(
        &NotReserved::Changed,
        &opened.title,
        opened.computer.as_deref(),
    );
    if let View::Confirm { problem, .. } = &mut opened.view {
        *problem = Some(said);
    }
    true
}

pub(super) fn draw(
    s: &InWindow,
    opened: &Opened,
    confirmation: Option<(DeleteEligibility, rules::Deletion)>,
) -> (El, Vec<FootAction>) {
    let p = &s.palette;
    let (window, serial) = (s.id(), opened.serial);
    match &opened.view {
        View::Confirm {
            original, problem, ..
        } => {
            let opening = opened.own.as_deref();
            let failed = problem.is_none()
                && confirmation.is_none()
                && opening.is_some_and(|o| o.list_failed() || o.list().is_some());
            let (drawn, note) = match confirmation {
                Some((eligible, review)) => (
                    Some(eligible),
                    Some(review.note(opened.computer.as_deref(), original.as_deref())),
                ),
                None => (
                    None,
                    (problem.is_none() && !failed).then(|| "Reading…".to_owned()),
                ),
            };
            let problem = problem
                .clone()
                .or_else(|| failed.then(|| rules::LIST_FAILED.to_owned()));
            let body =
                col()
                    .key(key(serial, "confirm"))
                    .w_full()
                    .min_w(0.)
                    .min_h(CONFIRM_HEIGHT)
                    .px(INSET)
                    .pt(BODY_ABOVE)
                    .gap(CONFIRM_GAP)
                    .child(
                        words(
                            rules::subject(&opened.title, opened.computer.as_deref()),
                            STRONG,
                            p.ink,
                        )
                        .wrap_anywhere(),
                    )
                    .children(note.map(|note| {
                        words(note, LINE, p.ink)
                            .max_w(CONFIRM_WIDTH)
                            .shrink()
                            .wrap_anywhere()
                    }))
                    .children(problem.map(|problem| {
                        words(problem, LINE, p.danger).role("alert").shrink().wrap()
                    }));
            let mut actions = vec![button(
                s,
                serial,
                "cancel",
                rules::CANCEL,
                Weight::Plain,
                true,
                crate::dialog::close_pressed,
            )];
            if failed {
                actions.push(button(
                    s,
                    serial,
                    "check-again",
                    rules::CHECK_AGAIN,
                    Weight::Plain,
                    true,
                    move |s: &mut App, _: &mut Tx| read_list_again(s, window, serial),
                ));
            }
            actions.push(button(
                s,
                serial,
                &drawn.as_ref().map_or_else(|| "delete".to_owned(), control),
                rules::DELETE_VERSION,
                Weight::Danger,
                drawn.is_some(),
                move |s: &mut App, tx: &mut Tx| {
                    if let Some(drawn) = &drawn {
                        delete(s, window, serial, drawn, tx);
                    }
                },
            ));
            (body, actions)
        }
        View::InUse(in_use) => {
            let body = col()
                .key(key(serial, "in-use"))
                .w_full()
                .min_w(0.)
                .min_h(IN_USE_HEIGHT)
                .px(INSET)
                .pt(BODY_ABOVE)
                .gap(IN_USE_GAP)
                .role("alert")
                .child(
                    words(in_use.headline.clone(), STRONG, p.ink)
                        .shrink()
                        .wrap(),
                )
                .child(
                    words(in_use.advice.clone(), ADVICE, p.ink)
                        .max_w(ADVICE_WIDTH)
                        .shrink()
                        .wrap(),
                );
            (body, vec![close_button(s, serial, rules::CLOSE)])
        }
        _ => (col(), Vec::new()),
    }
}

/// What still uses the copy, from the service's refusal of the deletion:
/// its Fonsos by id and its quick-session slots, named as the list the
/// confirmation read names who uses that version.
pub(super) fn in_use_view(opened: &Opened, agents: &[String], slots: usize) -> View {
    let used_by = opened
        .own
        .as_deref()
        .and_then(Opening::list)
        .zip(opened.slot.as_ref())
        .and_then(|(list, slot)| list.rows().iter().find(|row| row.slot() == slot))
        .and_then(|row| row.used_by());
    let fonsos = rules::fonso_names(agents, used_by);
    View::InUse(rules::in_use(&fonsos, slots, &opened.title))
}

// --- Sample states ---

/// The confirmation over the Catalog with Reviewer picked, its list read from
/// the scene's own. Nothing is sent.
pub(crate) fn delete_scene(s: &mut App) {
    crate::panes::catalog::persona_scenes::private(s);
    let window = s.windows.first_id();
    let slot = crate::panes::catalog::persona_scenes::reviewer();
    let computer = crate::panes::catalog::persona_scenes::COMPUTER;
    let original = original(s, window, &slot);
    let opened = deleting(
        slot,
        "Reviewer",
        Some(computer),
        s.data.persona_list.generation,
        original,
    );
    let serial = opened.serial;
    s.open_dialog(window, Dialog::PersonaSave(Box::new(opened)));
    source::land_scene_list(s, window, serial);
}

/// What still uses Reviewer: the service's refusal names Mira and quick-session
/// slot 0, and the list the confirmation read names Mira. Nothing is sent.
pub(crate) fn used_scene(s: &mut App) {
    delete_scene(s);
    let window = s.windows.first_id();
    if let Some(Dialog::PersonaSave(opened)) = s.windows.get_mut(window).dialog.as_mut() {
        opened.view = in_use_view(opened, &["mira".to_owned()], 1);
    }
}
