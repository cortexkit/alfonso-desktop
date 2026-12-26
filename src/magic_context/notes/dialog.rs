//! One of an Alfonso's own notes read whole, in a dialog opened from its row
//! in the Notes pane. The note's Dismiss and held Delete stand in the foot,
//! bound to the note the dialog shows.

use alfonso_core::{
    magic_context::dispatch::{EARLIER_CHANGE_WAITS, SHOW_IT, TRY_AGAIN},
    panes::{
        notes::{self, Home, List},
        words::COPY_HINT,
    },
    wire::memories::Note,
};
use rune::{Cursor, Key, KeyEvent, Mods, ScrollSpec, Tx, col, row};

use crate::ui::scale::{S2, S16};
use crate::{
    dialog::{
        Dialog, Foot, Frame, Ground, Head, Hint, SURFACE, Weight, foot_action, head_icon_button,
        line_width,
    },
    icons,
    panes::{LINE_HEIGHT, step_log::draw::words},
    state::{App, InWindow, Which, WindowId, magic_context::Slot},
    ui::{REGULAR, SEMIBOLD, pressable},
};

const WIDTH: f32 = 640.;
/// The dialog head's measures that bound its title (see `dialog::Head`):
/// its padding at both ends, the gap between its parts, the close button,
/// and the two arrow buttons with the gaps and margins around their count.
const HEAD_EDGES: f32 = 26.;
const HEAD_GAP: f32 = 12.;
const CLOSE: f32 = 28.;
const ARROWS: f32 = 2. * 28. + 2. * 2. + 2. * 4.;
pub(crate) const BODY: &str = "note-dialog-body";
pub(crate) const DISMISS: &str = "note-dialog-dismiss";
pub(crate) const DELETE: &str = "note-dialog-delete";
/// Leads to the note an open change was made to.
pub(crate) const SHOW: &str = "note-dialog-show-open";
const HINTS: [Hint; 2] = [(&["↑", "↓"], "Pick note"), (&["c"], COPY_HINT)];

pub struct Opened {
    pub(crate) pane: u64,
    pub(crate) home: Home,
    pub(crate) id: u64,
    /// The note as the dialog last found it in the list. A refresh that holds
    /// only the list's first page drops the notes further down for a while,
    /// and the dialog goes on showing its note through that.
    note: Note,
}

/// The note dialog, when it is the dialog on top of the window `which`.
pub(crate) fn shown(s: &App, which: impl Which) -> Option<&Opened> {
    match &*s.windows.get(which).dialog {
        Some(Dialog::MagicNote(opened)) => Some(opened),
        _ => None,
    }
}

fn shown_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match &mut *s.windows.get_mut(which).dialog {
        Some(Dialog::MagicNote(opened)) => Some(opened),
        _ => None,
    }
}

/// Goes on with the same notes read over another link: the commands the
/// dialog offers are then asked for over it.
pub(crate) fn follow(s: &mut App, which: WindowId, home: &Home) {
    let moved =
        shown(s, which).is_some_and(|opened| opened.home != *home && opened.home.same_notes(home));
    if moved && let Some(opened) = shown_mut(s, which) {
        opened.home = home.clone();
    }
}

fn listed<'a>(s: &'a App, home: &Home, id: u64) -> Option<&'a Note> {
    super::list(s, home)?
        .rows()
        .iter()
        .find(|note| note.id == id)
}

/// The note as the list has it now, or as the dialog last found it.
fn current<'a>(s: &'a App, opened: &'a Opened) -> &'a Note {
    listed(s, &opened.home, opened.id).unwrap_or(&opened.note)
}

/// Shows the dialog in the window `which` without a keyboard or a poll,
/// for the pictures.
pub(crate) fn stage(s: &mut App, which: impl Which, pane: u64, home: &Home, id: u64) {
    if let Some(note) = listed(s, home, id).cloned() {
        s.open_dialog(
            which,
            Dialog::MagicNote(Box::new(Opened {
                pane,
                home: home.clone(),
                id,
                note,
            })),
        );
    }
}

pub(super) fn open(s: &mut App, pane: u64, home: &Home, id: u64, tx: &mut Tx) {
    let window = tx.window_key();
    let state = s.windows.get(window);
    let shown = state
        .panes
        .notes
        .for_pane(&state.view.id, pane)
        .is_some_and(|view| &view.home == home);
    if !shown || listed(s, home, id).is_none() {
        return;
    }
    super::pick(s, window, pane, home, id);
    super::preview::clear(s, window);
    stage(s, window, pane, home, id);
    crate::ui::focus(tx, SURFACE);
    tx.instant();
    // The poll offers the note's commands, and they read their previews.
    s.wake_for_poll();
}

/// Opens the note again as going back or forward reaches it, as its row
/// would. Returns whether it opened: a note dismissed or deleted since, or
/// a Notes pane no longer in the view, opens nothing.
pub(crate) fn reopen(s: &mut App, pane: u64, home: &Home, id: u64, tx: &mut Tx) -> bool {
    open(s, pane, home, id, tx);
    shown(s, tx.window_key())
        .is_some_and(|opened| opened.pane == pane && opened.home == *home && opened.id == id)
}

/// Moves the open dialog to another note of its list, and the pane's pick
/// with it, so the row is in sight and has the keyboard when it closes.
fn go(s: &mut App, id: u64, tx: &mut Tx) {
    let window = tx.window_key();
    let Some(opened) = shown(s, window) else {
        return;
    };
    let (pane, home) = (opened.pane, opened.home.clone());
    let Some(note) = listed(s, &home, id).cloned() else {
        return;
    };
    if let Some(opened) = shown_mut(s, window) {
        opened.id = id;
        opened.note = note;
    }
    super::pick(s, window, pane, &home, id);
    tx.scroll_into_view_in(super::viewport(pane), super::row_key(pane, id));
    tx.scroll_to_instant(BODY, 0., 0.);
    // A command button that had the keyboard is not ready for the next note
    // until its preview is read; the surface keeps the keys working.
    crate::ui::focus(tx, SURFACE);
    tx.instant();
    s.wake_for_poll();
}

fn step(s: &mut App, by: isize, tx: &mut Tx) {
    let Some(opened) = shown(s, tx.window_key()) else {
        return;
    };
    let Some((_, next)) =
        super::list(s, &opened.home).and_then(|list| list.step(Some(opened.id), by))
    else {
        return;
    };
    if next != opened.id {
        go(s, next, tx);
    }
}

/// After a read showed the open note is gone, as after its Dismiss or Delete:
/// shows `next`, or closes and gives the pane the keyboard when no note is left.
pub(crate) fn gone(s: &mut App, next: Option<u64>, tx: &mut Tx) {
    let Some(pane) = shown(s, tx.window_key()).map(|opened| opened.pane) else {
        return;
    };
    if let Some(id) = next {
        go(s, id, tx);
    } else {
        s.close_dialog(tx.window_key());
        crate::ui::focus(tx, crate::holder::pane_key(pane));
        tx.instant();
    }
}

/// As [`gone`], for a dialog in the window `which`, which did not take the
/// read: shows `next` there, or closes the dialog when no note is left. No
/// key of that window's own moved, so its keyboard stays where the dialog
/// leaves it.
pub(crate) fn gone_elsewhere(s: &mut App, which: WindowId, next: Option<u64>) {
    let Some(opened) = shown(s, which) else {
        return;
    };
    let (pane, home) = (opened.pane, opened.home.clone());
    let Some(id) = next else {
        s.close_dialog(which);
        return;
    };
    let Some(note) = listed(s, &home, id).cloned() else {
        return;
    };
    if let Some(opened) = shown_mut(s, which) {
        opened.id = id;
        opened.note = note;
    }
    super::pick(s, which, pane, &home, id);
}

fn copy(s: &mut App, tx: &mut Tx) {
    let Some(text) = shown(s, tx.window_key()).map(|opened| current(s, opened).content.clone())
    else {
        return;
    };
    crate::panes::document::copy_text(s, text, tx);
}

pub(crate) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    match &ev.key {
        Key::Up => step(s, -1, tx),
        Key::Down => step(s, 1, tx),
        Key::Text(letter) if letter == "c" => {
            if !tx.key_repeat() {
                copy(s, tx);
            }
        }
        _ => return false,
    }
    true
}

pub(crate) fn draw(s: &InWindow, opened: &Opened, [wide, _]: [f32; 2]) -> Frame {
    let p = &s.palette;
    let note = current(s, opened);
    let title = notes::title(note);
    let shown = if title.is_empty() { "Note" } else { &title }.to_owned();
    let mut head = Head::new(s, shown.clone()).wrap_title();
    head.subtitle = Some(notes::about(note, s.fleet_model().now, s.zone()));
    let list = super::list(s, &opened.home);
    let rows = list.map_or(&[][..], List::rows);
    // As the pane's head counts them: more may follow those read.
    let count = list.and_then(List::count).unwrap_or_default();
    let position = rows
        .iter()
        .position(|row| row.id == opened.id)
        .map(|at| (at, format!("{} of {count}", at + 1)));
    // The room the head leaves its title: the frame less the head's padding,
    // its gaps, the close button and, with them, the arrows and the count.
    let width = WIDTH.min((wide - 32.).max(0.));
    let room = width
        - HEAD_EDGES
        - position.as_ref().map_or(HEAD_GAP + CLOSE, |(_, count)| {
            3. * HEAD_GAP + ARROWS + line_width(count, 12., 12. * LINE_HEIGHT, REGULAR) + 1. + CLOSE
        });
    let whole = super::fits(&title, 13., SEMIBOLD, 18., room, 2);
    // A title too long for two lines is cut at the second, so it takes both.
    head = head.title_on_two_lines(!super::fits(&shown, 13., SEMIBOLD, 18., room, 1));
    if let Some((at, count)) = position {
        head.commands.push(
            row()
                .gap(S2)
                .center_y()
                .child(head_icon_button(
                    s,
                    "note-before",
                    "The note before",
                    &icons::CHEVRON_LEFT,
                    at == 0,
                    |s, tx| step(s, -1, tx),
                ))
                .child(words(count, 12., REGULAR, p.ink_3).mx(4.).nowrap())
                .child(head_icon_button(
                    s,
                    "note-after",
                    "The note after",
                    &icons::CHEVRON_RIGHT,
                    at + 1 == rows.len(),
                    |s, tx| step(s, 1, tx),
                )),
        );
    }
    // The head shows the title whole, so the body goes on after it and the
    // first line shows once; a title the head must cut stays in the body.
    let rest = notes::reading(note, whole);
    // The notes are the Fonso's own, kept beside the chat it writes them in.
    let origin = alfonso_core::panes::words::LinkOrigin {
        chat: Some(opened.home.session.chat_key()),
        ..Default::default()
    };
    let body = col()
        .key(BODY)
        .w_full()
        .min_w(0.)
        .min_h(0.)
        .shrink()
        .role("group")
        .label("Note")
        .selection_enabled(!s.window().gate.looks_only())
        .scroll(ScrollSpec::default())
        .children((!rest.trim().is_empty()).then(|| {
            col()
                .w_full()
                .min_w(0.)
                .padding(S16)
                .child(crate::panes::document::markdown(
                    s,
                    rest.into_owned(),
                    move |s, href, tx| {
                        crate::panes::document::open_link(s, href, origin.clone(), None, tx)
                    },
                ))
        }));
    Frame {
        width: WIDTH,
        label: shown,
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: false,
        head,
        body,
        foot: foot(s, opened),
    }
}

/// The keys, then Dismiss and the held Delete, each bound through Magic
/// Context's commands to the note the dialog shows.
fn foot(s: &InWindow, opened: &Opened) -> Foot {
    let mut foot = Foot::new(HINTS);
    let hover = s.palette.sheet_3;
    foot.bind_hint(COPY_HINT, None, move |hint| {
        pressable(
            hint.role("button")
                .label(COPY_HINT)
                .radius(4.)
                .cursor(Cursor::Pointer)
                .hover(hover),
            copy,
        )
    });
    let slot = Slot::Note(opened.pane);
    let [dismiss, delete] = opened
        .home
        .actions(opened.id)
        .map_or([None, None], |(_, args)| args.map(Some));
    let commands = [
        (DISMISS, notes::DISMISS, Weight::Plain, dismiss),
        (DELETE, notes::DELETE, Weight::PlainDanger, delete),
    ];
    for (key, label, weight, params) in commands {
        let mut notice = None;
        let action = foot_action(s, key, label, weight).bind(|control| {
            let (control, said) =
                super::super::bound_command(s, slot, key, label, params, None, |ready, label| {
                    if ready && label != TRY_AGAIN {
                        control
                    } else {
                        crate::ui::action::pointer_focus(
                            &s.palette,
                            label,
                            weight,
                            crate::ui::action::Size::Form,
                            None,
                            ready,
                        )
                        .key(key)
                    }
                });
            notice = said;
            control
        });
        foot.actions.push(action);
        if foot.note.is_none() {
            foot.note = notice.map(str::to_owned);
        }
    }
    // A Dismiss or Delete of another note whose answer was lost holds this
    // one's back. The foot says so, and leads to that note while the list
    // still names it.
    let waits = opened
        .home
        .actions(opened.id)
        .and_then(|(_, buttons)| super::super::waits_for(s, slot, &buttons));
    if let Some(ids) = waits {
        foot.note = Some(EARLIER_CHANGE_WAITS.into());
        let other = ids.first().copied();
        if let Some(id) = other.filter(|&id| listed(s, &opened.home, id).is_some()) {
            let show = foot_action(s, SHOW, SHOW_IT, Weight::Plain);
            foot.actions.insert(
                0,
                show.bind(|control| {
                    let control = control.focusable(true).cursor(Cursor::Pointer);
                    pressable(control, move |s, tx| go(s, id, tx))
                }),
            );
        }
    }
    foot.note_wraps = true;
    foot
}
