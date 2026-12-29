//! The reading dialog for one room, using the same history and composer as Rooms.

use alfonso_core::panes::{
    room::dialog::{self as rules, Open},
    rooms,
};
use alfonso_core::wire::rooms::Room;
use rune::{El, Key, KeyEvent, Mods, ScrollSpec, Tx, col, row};
use rune_kit::markdown::Markdown;

use super::{Dialog, FOOT_HEIGHT, Foot, Frame, Ground, Head, SURFACE, close, words};
use crate::state::{InWindow, Which};
use crate::ui::scale::{S10, S12, S16};
use crate::ui::tables::{id_of, with_tables};
use crate::{
    App,
    chat::after_click,
    icons,
    panes::room_posts as posts,
    ui::{BOLD, REGULAR, icon},
    views::Component,
};

pub(crate) use alfonso_core::panes::room::dialog::Woke;

pub(crate) mod scenes;
#[cfg(test)]
mod tests;

/// Pane IDs in saved views are allocated from the bottom of the range.
pub(crate) const PANE: u64 = u64::MAX;
const IN_ROOMS: &str = "Open in Rooms";

pub struct Opened {
    pub(crate) request: Open,
    pub(super) return_focus: Option<String>,
}

pub(crate) fn opened(s: &App, which: impl Which) -> Option<&Opened> {
    match &*s.windows.get(which).dialog {
        Some(Dialog::Room(opened)) => Some(opened),
        _ => None,
    }
}

pub(crate) fn held(s: &App, which: impl Which) -> Option<&Opened> {
    opened(s, which).or_else(|| {
        s.windows
            .get(which)
            .covered_dialogs
            .iter()
            .rev()
            .find_map(|(dialog, _)| match dialog {
                Dialog::Room(opened) => Some(opened.as_ref()),
                _ => None,
            })
    })
}

/// Opens a reading at the requested post, or at the newest when no number was given.
pub(crate) fn open(
    s: &mut App,
    room: &str,
    at: Option<u64>,
    woke: Option<Woke>,
    fallback: Option<String>,
    tx: &mut Tx,
) {
    install(
        s,
        tx.window_key(),
        Open {
            room: room.into(),
            at,
            woke,
            fallback,
        },
        tx.focused().map(str::to_owned),
    );
    tx.instant();
    crate::ui::focus(tx, SURFACE);
}

pub(crate) fn reopen(s: &mut App, request: &Open, tx: &mut Tx) {
    open(
        s,
        &request.room,
        request.at,
        request.woke.clone(),
        request.fallback.clone(),
        tx,
    );
}

pub(super) fn install(s: &mut App, which: impl Which, request: Open, focus: Option<String>) {
    posts::start_dialog(s, which, &request);
    s.cover_with_reader(
        which,
        Dialog::Room(Box::new(Opened {
            request,
            return_focus: focus.clone(),
        })),
        focus,
    );
    s.wake_for_poll();
}

fn handoff(s: &mut App, tx: &mut Tx) {
    let Some((id, at)) =
        opened(s, tx.window_key()).and_then(|open| open.request.in_rooms(&s.data.rooms))
    else {
        return;
    };
    let id = id.to_owned();
    close(s, tx);
    s.open_view_keyed("Rooms", tx);
    crate::panes::room_list::pick(s, tx.window_key(), id.clone());
    if let Some((pane, _)) = s
        .view_of(tx.window_key())
        .root
        .panes()
        .into_iter()
        .find(|(_, kind)| *kind == Component::Room)
    {
        posts::seek_at(s, tx.window_key(), pane, &id, at);
        crate::ui::focus(tx, crate::holder::pane_key(pane));
    }
}

pub(super) fn draw(s: &InWindow, opened: &Opened, [wide, high]: [f32; 2]) -> Frame {
    let room = s.data.rooms.rows.get(&opened.request.room);
    let p = &s.palette;
    let width = (wide * 0.74).clamp(620., 980.).min((wide - 32.).max(0.));
    let height = (high - 48.).max(0.);
    let title = room.map_or("Room", |room| room.title.as_str());
    let mut head = Head::new(s, title);
    head.fill = Some(p.sheet);
    head.close_on_return = true;
    if let Some(room) = room {
        head.tile = Some(badge(s, room));
        head.subtitle = Some(rules::detail(room));
        head.commands.push(
            crate::ui::action::compact(s, IN_ROOMS, Some(&icons::EXTERNAL_LINK), true, handoff)
                .key("room-dialog-open-in-rooms"),
        );
    }
    let body_height = (height - head.height(width) - FOOT_HEIGHT).max(0.);
    let history = match room {
        Some(room) => posts::room_body(s, PANE, room, body_height, Some(&opened.request)),
        None => {
            let feed = s.data.room_feed(&opened.request.room);
            match rules::unreadable(&s.data.rooms, false, feed) {
                Some(note) => unreadable(s, note, opened.request.fallback.as_deref()),
                None => unreadable(s, alfonso_core::panes::room::READING, None),
            }
        }
    };
    let mut foot = Foot::new([alfonso_core::history::HISTORY_HINT]);
    foot.fill = Some(p.sheet);
    if room.is_some() {
        if after_click::types(s, PANE) {
            foot.hints.extend(rules::CLICKED_HINTS);
            if after_click::selected(s, s.id(), PANE) {
                foot.hints.push(rules::QUOTE_HINT);
            }
        } else {
            foot.hints.extend(rules::READ_HINTS);
            if posts::can_write(s, s.id(), PANE) {
                foot.hints.extend(rules::WRITE_HINTS);
            }
        }
    }
    Frame {
        width,
        label: title.into(),
        ground: Ground::Flat(p.sheet_2),
        scroll: false,
        focus_surface: true,
        head,
        body: col()
            .key("room-dialog")
            .h(body_height)
            .min_h(0.)
            .w_full()
            .shrink()
            .child(history),
        foot,
    }
}

fn badge(s: &App, room: &Room) -> El {
    let (wash, tint) = s.palette.room_tint(rooms::hue(&room.id));
    let tint = tint.color();
    row()
        .size(32., 32.)
        .radius(8.)
        .center()
        .fill(wash.color())
        .border(1., s.palette.room_badge_rule(tint))
        .border_layout()
        .child(if room.mode == "meeting" {
            icon(&icons::USER, 16., tint)
        } else {
            words("#", 16., BOLD, tint).nowrap()
        })
        .a11y_hidden()
}

pub(crate) fn unreadable(s: &App, note: &str, fallback: Option<&str>) -> El {
    let p = &s.palette;
    col()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .shrink()
        .px(18.)
        .py(S16)
        .gap(S10)
        .scroll(ScrollSpec::default())
        .child(words(note, 12.5, REGULAR, p.ink_3).wrap_anywhere())
        .children(fallback.filter(|text| !text.is_empty()).map(|text| {
            let style = crate::ui::markdown_style(s);
            col()
                .key("room-dialog-fallback")
                .w_full()
                .min_w(0.)
                .padding(S12)
                .radius(8.)
                .fill(p.sheet)
                .border(1., p.rule)
                .border_layout()
                .child(with_tables(
                    s,
                    text,
                    || id_of(text),
                    style,
                    |style| {
                        let markdown = Markdown::new(text.to_owned())
                            .html_as_text(true)
                            .style(style)
                            .selectable(true)
                            .tasks_read_only()
                            .wrap_anywhere(true);
                        let open = |s: &mut App, href: &str, tx: &mut Tx| {
                            let origin = Default::default();
                            crate::panes::document::open_link(s, href, origin, None, tx);
                        };
                        crate::ui::links::linked_alone(s, markdown, text, None, open)
                    },
                ))
        }))
}

/// A press in the window while the dialog is open, `at` as seen from the
/// dialog. Behind a dialog the window itself hears no press, so the dialog
/// notes that the pointer led there.
pub(super) fn pressed(s: &mut App, _: rune::PointerButton, at: rune::PointerEvent, tx: &mut Tx) {
    let inside = at.x >= 0. && at.x < at.w && at.y >= 0. && at.y < at.h;
    if inside && s.windows.has(tx.window_key()) {
        s.pointer_leads(tx.window_key(), true);
        posts::dialog_pressed(s, tx.window_key());
    }
}

pub(super) fn key(s: &mut App, event: &KeyEvent, tx: &mut Tx) -> bool {
    if tx.focus_within(&posts::box_key(PANE)) {
        return false;
    }
    if after_click::key(s, event, tx) {
        return true;
    }
    // Return and Space open and scroll the posts while the dialog itself has
    // the keyboard. On a button they press it.
    if tx.focused() != Some(SURFACE) && crate::ui::presses_a_control(event, tx) {
        return false;
    }
    if tx.focused() == Some(SURFACE)
        && event.mods == Mods::default()
        && matches!(&event.key, Key::Text(key) if key == "r")
    {
        return posts::begin_writing(s, PANE, tx);
    }
    posts::key(s, PANE, event, tx)
}
