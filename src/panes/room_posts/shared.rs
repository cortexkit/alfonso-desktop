//! Shared-room status lines and the controls that act on them.

use alfonso_core::panes::room::shared as rules;
use alfonso_core::spoken;
use alfonso_core::wire::rooms::{RepairStatus, Room, shared::HubState};
use rune::{El, Tx, col, row};

use crate::panes::{GUTTER, room_list::words};
use crate::source::Data;
use crate::state::App;
use crate::ui::REGULAR;
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{S4, S6, S8};

mod checks;
pub(crate) mod stops;

pub(super) fn blocked(s: &App, room: &Room) -> bool {
    blocked_in(&s.data, room)
}

/// A pending Join checks each incoming room change, even if a later
/// change restores the room before the next frame.
pub(super) fn blocked_in(data: &Data, room: &Room) -> bool {
    damaged(data, room) || data.room_feed(&room.id).is_creating()
}

fn damaged(data: &Data, room: &Room) -> bool {
    room.hub_fault.is_some()
        || data.room_feed(&room.id).room.as_deref() == Some(&room.id)
            && (data.room_feed(&room.id).hub_fault().is_some()
                || data
                    .room_writes
                    .repair_status(&room.id)
                    .is_some_and(RepairStatus::rebuilding))
}

fn button(s: &App, key: &str, label: &'static str) -> El {
    action::button(&s.palette, label, Weight::Plain, Size::Compact, true)
        .key(key)
        .press_on_return()
}

fn status_words(s: &App, line: impl Into<String>, size: f32, failed: bool) -> El {
    let p = &s.palette;
    words(line, size, REGULAR, if failed { p.danger } else { p.ink_3 })
}

pub(in crate::panes) fn hub_notice(s: &App, state: &HubState) -> El {
    quiet_status(s, rules::hub_line(state))
}

pub(in crate::panes) fn quiet_status(s: &App, line: &str) -> El {
    status_words(s, line, 11.5, false).w_full().min_w(0.).wrap()
}

pub(in crate::panes) fn delivery(
    s: &App,
    pane: u64,
    scope: &str,
    status: rules::Delivery,
    edit: Option<String>,
    remove: &'static str,
) -> El {
    let p = &s.palette;
    let failed = status.reason.is_some();
    let place = checks::Place::of(scope);
    debug_assert!(place.is_some(), "{scope} draws no refused write");
    // The notice as shown: a press acts only while the window still offers this
    // one.
    let drawn = place
        .filter(|_| status.dismiss.is_some())
        .map(|place| checks::Drawn {
            pane,
            place,
            status: status.clone(),
            words: edit.clone(),
        });
    // The quiet pending line occupies the same slot as a stored post's time.
    let size = if scope == "room-post" && !failed {
        11.
    } else {
        10.5
    };
    let line = status.line.to_string();
    let mut stack = col()
        .min_w(0.)
        .shrink()
        .gap(3.)
        .child(status_words(s, status.line, size, failed).wrap_anywhere());
    if let Some(reason) = status.reason {
        stack = stack.child(words(reason, 10.5, REGULAR, p.ink_3).wrap_anywhere());
    }
    if let Some(reason) = status.remove_failure {
        stack = stack
            .child(words(rules::COULD_NOT_REMOVE, 10.5, REGULAR, p.ink_3).wrap_anywhere())
            .child(words(reason, 10.5, REGULAR, p.ink_3).wrap_anywhere());
    }
    if let (Some(key), Some(drawn)) = (status.dismiss, drawn) {
        // Several refused posts and notices can stand at once: each button goes
        // on with the post's words, or with what the notice says.
        let about = edit.clone().unwrap_or(line);
        let named = |words: &str| spoken::about_text(words, &about, sentences::Language::English);
        let remove_id = stops::remove_key(scope, pane, &key.send_id);
        let act = if remove == rules::DELETE {
            checks::Act::Delete
        } else {
            checks::Act::Dismiss
        };
        let remove_button = button(s, &remove_id, remove)
            .label(named(remove))
            .on_press({
                let drawn = drawn.clone();
                move |s: &mut App, tx: &mut Tx| {
                    checks::refused(s, tx, &remove_id, drawn.clone(), act);
                }
            });
        let mut controls = row().min_w(0.).flex_wrap().gap(S4);
        if edit.is_some() {
            let edit_id = stops::edit_key(scope, pane, &key.send_id);
            controls = controls.child(
                button(s, &edit_id, rules::EDIT)
                    .label(named(rules::EDIT))
                    .on_press(move |s: &mut App, tx: &mut Tx| {
                        checks::refused(s, tx, &edit_id, drawn.clone(), checks::Act::Edit);
                    }),
            );
        }
        stack = stack.child(controls.child(remove_button));
    }
    stack
}

pub(super) fn repair(s: &App, pane: u64, room: &Room) -> Option<El> {
    let p = &s.palette;
    let status = s.data.room_writes.repair_status(&room.id);
    let fault = damaged(&s.data, room);
    let line = status.and_then(rules::repair_line);
    if !fault && line.is_none() {
        return None;
    }
    let pending =
        status.is_some_and(|status| *status == RepairStatus::Sending || status.rebuilding());
    let asked = s.panes.room_posts.repair.asking(&room.id);
    let mut body = col()
        .key(format!("room-repair-{pane}"))
        .w_full()
        .min_w(0.)
        .gap(S6)
        .px(GUTTER)
        .py(S8)
        .fill(p.sheet_2);
    if fault && !status.is_some_and(RepairStatus::rebuilding) {
        body = body.child(words(rules::STOPPED_SYNCING, 12., REGULAR, p.ink_2).wrap_anywhere());
    }
    if let Some(line) = line {
        body = body.child(words(line, 12., REGULAR, p.ink_2).wrap_anywhere());
    }
    if let Some(asked) = asked.filter(|_| fault && !pending) {
        let confirm = stops::confirm_repair_key(pane);
        let cancel = stops::cancel_repair_key(pane);
        let room = room.id.clone();
        body = body
            .child(words(rules::REPAIR_QUESTION, 12., REGULAR, p.ink).wrap_anywhere())
            .child(
                row()
                    .min_w(0.)
                    .flex_wrap()
                    .gap(S6)
                    .child(button(s, &confirm, rules::REPAIR).on_press(
                        move |s: &mut App, tx: &mut Tx| {
                            checks::repair(s, tx, &confirm, pane, &room, asked);
                        },
                    ))
                    .child(button(s, &cancel, rules::CANCEL).on_press(
                        move |s: &mut App, tx: &mut Tx| {
                            s.panes.room_posts.repair.cancel();
                            crate::ui::focus(tx, super::focus_key(pane));
                        },
                    )),
            );
    } else if fault && !pending {
        let room = room.id.clone();
        body = body.child(
            button(s, &stops::ask_repair_key(pane), rules::REPAIR).on_press(
                move |s: &mut App, tx: &mut Tx| {
                    s.panes.room_posts.repair.ask(&room);
                    tx.announce(rules::REPAIR_QUESTION, rune::LiveRegion::Polite);
                    crate::ui::focus(tx, stops::cancel_repair_key(pane));
                },
            ),
        );
    }
    Some(body)
}
