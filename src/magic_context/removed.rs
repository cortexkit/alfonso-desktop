//! What only a removed project's page has: its Notes tab, with the notes it
//! left in a list and the opened one beside it, and "Delete all…".

use alfonso_core::{
    magic_context::{
        place::Tab,
        removed::{
            DELETE_ALL_ASKS, HOLD_TO_DELETE_ALL,
            leftovers::{DELETING, SHARED_STAYS},
        },
    },
    panes::notes::{self, DELETE, DISMISS},
    wire::{commands::AppPreviewRequest, memories::Note},
};
use rune::{Cursor, El, GrowthSpec, Key, KeyEvent, Mods, ScrollSpec, Tx, col, el, row};

use super::{bind_command, bound_command, memories, notes as note_view, waits_for, waits_line};
use crate::{
    area::{AreaDialog, DialogKey, Kind},
    dialog::{self, Dialog, Drawing, FootAction, forms::OnClosing, one_holder::Held},
    icons,
    shown::Shown,
    state::{
        App, InWindow,
        magic_context::{Seen, Slot},
    },
    ui::{
        action::{self, Size, Weight},
        icon, pressable,
        scale::{
            BODY, CONTROL_REGULAR, HEADING, META, RADIUS_CARD, RADIUS_CONTROL, S8, S10, S12, S16,
            S24, TEXT,
        },
    },
};

pub(super) const LIST: &str = "mc-notes";
const DETAIL: &str = "mc-note";
const CLOSE: &str = "mc-close-note";
const DISMISS_NOTE: &str = "mc-note-dismiss";
const DELETE_NOTE: &str = "mc-note-delete";
/// Leads to the note whose change is still open.
const SHOW: &str = "mc-note-show-open";
pub(super) const DELETE_EVERYTHING: &str = "mc-delete-all";
const CONFIRM_DELETE: &str = "mc-hold-delete-all";
/// The room a note's row takes before it is measured.
const PITCH: f32 = 50.;
/// As the page says it of memories.
const NONE: &str = "No notes";

pub(super) fn row_key(id: u64) -> String {
    format!("mc-note-{id}")
}

pub(super) fn slot_key(key: &str) -> String {
    format!("slot-{key}")
}

fn quiet(s: &App, words: &str) -> El {
    memories::styled(words, TEXT, s.palette.ink_3)
        .min_w(0.)
        .px(S16)
        .pt(S16)
}

/// The notes of the project, the one changed last first.
pub(super) fn list(s: &InWindow) -> El {
    let window = s.id();
    let held = s.magic();
    let list = held.notes().cloned().unwrap_or_default();
    let empty = match held.notes() {
        Some(list) if !list.rows().is_empty() => None,
        // The line under the page says when they couldn't be read.
        Some(list) if list.refused() => None,
        Some(_) => Some(NONE),
        None => (!held.held.read_failed).then_some("Reading…"),
    };
    let keys = list.clone();
    let now = s.fleet_model().now;
    col()
        .w_full()
        .grow(1.)
        .min_w(0.)
        .min_h(0.)
        .children(empty.map(|words| quiet(s, words)))
        .child(
            col()
                .key(LIST)
                .w_full()
                .grow(1.)
                .min_w(0.)
                .min_h(0.)
                .role("list")
                .label(Tab::Notes.words())
                .scroll(ScrollSpec::default())
                .child(
                    col()
                        .w_full()
                        .py(S8)
                        .growth(GrowthSpec::default())
                        .virtual_rows(
                            list.rows().len(),
                            PITCH,
                            move |_: &App, at| slot_key(&row_key(keys.rows()[at].id)).into(),
                            move |s: &App, at| {
                                // Rune builds the rows in sight later,
                                // handing each the app.
                                let s = &InWindow::new(s, window);
                                note_row(s, &list.rows()[at], now)
                            },
                        )
                        .virtual_rows_version((
                            Shown::version(&s.data.magic_context),
                            Shown::version(&s.window().magic),
                            now,
                        ))
                        .virtual_overscan(0., 0.)
                        .on_visible_rows(move |s: &mut App, range| {
                            if let Some(state) = s.windows.live_mut(window)
                                && state.magic.notes.sight != range
                            {
                                Shown::quiet(&mut state.magic).notes.sight = range;
                                s.wake_for_poll();
                            }
                            false
                        }),
                ),
        )
}

fn note_row(s: &InWindow, note: &Note, now: i64) -> El {
    let p = &s.palette;
    let id = note.id;
    let view = s.magic().view;
    let opened = view.notes.open == Some(id);
    let mut face = note_view::row_face(s, row_key(id), note, Some(notes::kind(note)), now)
        .radius(RADIUS_CARD)
        .checked(opened)
        .hover_fill(p.sheet_3);
    if opened {
        face = face.fill(p.picked_wash).hover_fill(p.picked_wash);
    }
    if view.scene_focus && view.notes.reached == Some(id) {
        face = face.autofocus();
    }
    let face = face
        .on_press(move |s: &mut App, tx: &mut Tx| open(s, id, tx))
        .on_key(move |s: &mut App, ev, tx| row_press(s, id, ev, tx));
    col().w_full().min_w(0.).px(S8).child(face)
}

fn open(s: &mut App, id: u64, tx: &mut Tx) {
    let view = &mut s.windows.get_mut(tx.window_key()).magic;
    view.notes.open = Some(id);
    view.notes.reached = Some(id);
    tx.scroll_to_instant(DETAIL, 0., 0.);
    // The poll asks for the note's commands and their previews.
    s.wake_for_poll();
}

/// Moves the keyboard to the row of note `id`.
fn reach(s: &mut App, id: u64, tx: &mut Tx) {
    s.windows.get_mut(tx.window_key()).magic.notes.reached = Some(id);
    show_row(id, tx);
}

fn show_row(id: u64, tx: &mut Tx) {
    let key = row_key(id);
    tx.scroll_into_view_in(LIST, slot_key(&key));
    crate::ui::focus_when_shown(tx, key);
}

fn row_press(s: &mut App, id: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    match ev.key {
        Key::Enter => {
            if !tx.key_repeat() {
                open(s, id, tx);
            }
        }
        Key::Up | Key::Down => {
            let by = if ev.key == Key::Up { -1 } else { 1 };
            let seen = s.magic_context(tx.window_key());
            if let Some((_, next)) = seen.notes().and_then(|list| list.step(Some(id), by)) {
                reach(s, next, tx);
            }
        }
        Key::Escape if s.windows.get(tx.window_key()).magic.notes.open.is_some() => {
            close(s, tx);
        }
        _ => return false,
    }
    true
}

fn close(s: &mut App, tx: &mut Tx) {
    let open = s.windows.get_mut(tx.window_key()).magic.notes.open.take();
    if let Some(id) = open {
        reach(s, id, tx);
    }
    s.wake_for_poll();
}

/// The open note was deleted and `next` took its place, or none is left. A
/// button that had the keyboard isn't ready for the next note until its
/// preview is read, so the keyboard goes to the note's row.
pub(crate) fn note_gone(next: Option<u64>, tx: &mut Tx) {
    if !tx.focus_within(DETAIL) {
        return;
    }
    match next {
        Some(id) => show_row(id, tx),
        None => crate::ui::focus_when_shown(tx, super::place::CHOOSE),
    }
}

/// The open note's buttons: what each sends, keyed and named.
fn buttons(s: &InWindow) -> Vec<(&'static str, &'static str, Weight, AppPreviewRequest)> {
    let seen = s.magic();
    let plan = seen
        .project()
        .zip(seen.note())
        .and_then(|(project, note)| notes::project_actions(project, note));
    plan.into_iter()
        .flat_map(|(_, previews)| previews)
        .map(|params| match params.id.as_str() {
            "note_dismiss" => (DISMISS_NOTE, DISMISS, Weight::Plain, params),
            _ => (DELETE_NOTE, DELETE, Weight::PlainDanger, params),
        })
        .collect()
}

/// The other note whose change the buttons wait for.
fn waits(s: &InWindow) -> Option<u64> {
    let buttons = buttons(s);
    let ids = waits_for(
        s,
        Slot::ProjectNote,
        buttons.iter().map(|(_, _, _, params)| params),
    )?;
    ids.first().copied()
}

/// The opened note, laid out as the page lays out a memory.
pub(super) fn detail(s: &InWindow) -> El {
    let p = &s.palette;
    let Some(note) = s.magic().note() else {
        return col().min_w(0.).grow(1.).h_full().center().child(
            rune::text("Choose a note to read it.")
                .font(BODY)
                .color(p.ink_3),
        );
    };
    let title = row()
        .w_full()
        .min_w(0.)
        .h(CONTROL_REGULAR)
        .gap(S24)
        .items_center()
        .child(memories::styled("Note", HEADING, p.ink))
        .child(el().grow(1.))
        .child(pressable(
            row()
                .key(CLOSE)
                .role("button")
                .label("Close")
                .focusable(true)
                .cursor(Cursor::Pointer)
                .size(CONTROL_REGULAR, CONTROL_REGULAR)
                .mr((memories::CLOSE_ICON - CONTROL_REGULAR) / 2.)
                .center()
                .radius(RADIUS_CONTROL)
                .hover_fill(p.sheet_2)
                .child(icon(&icons::X, memories::CLOSE_ICON, p.ink_2).a11y_hidden()),
            close,
        ));
    let about = notes::about(note, s.fleet_model().now, s.zone());
    let chat = note
        .session
        .as_ref()
        .map(|chat| (chat.harness.clone(), chat.session.clone()));
    let actions = buttons(s).into_iter().map(|(key, words, weight, params)| {
        bind_command(
            s,
            Slot::ProjectNote,
            key,
            words,
            Some(params),
            None,
            |ready, words| {
                action::pointer_focus(p, words, weight, Size::Form, None, ready)
                    .key(key)
                    .min_w(0.)
                    .shrink()
            },
        )
        // Dismiss goes once the note is dismissed; the hold on Delete stays
        // with its own button.
        .key(slot_key(key))
    });
    let body = col()
        .w_full()
        .min_w(0.)
        .max_w(memories::EDITOR_MOST)
        .pt(memories::COLUMN_TOP)
        .pb(S24)
        .child(title)
        .child(rune::text(about).font(META).color(p.ink_3).wrap().min_w(0.))
        .child(
            col()
                .w_full()
                .min_w(0.)
                .mt(S16)
                .selection_enabled(!s.window().gate.looks_only())
                .child(note_view::text(s, note.content.clone(), chat)),
        )
        .child(el().w_full().h(1.).fill(p.rule).mt(S16))
        .child(row().min_w(0.).gap(S10).mt(S12).children(actions))
        .children(waits(s).map(|id| {
            waits_line(s, SHOW, false, move |s, tx| {
                let window = tx.window_key();
                let listed = s
                    .magic_context(window)
                    .notes()
                    .is_some_and(|list| list.rows().iter().any(|note| note.id == id));
                if listed {
                    open(s, id, tx);
                    show_row(id, tx);
                }
            })
            .mt(S8)
        }));
    col()
        .key(DETAIL)
        .grow(1.)
        .shrink()
        .h_full()
        .min_w(0.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .child(
            row()
                .w_full()
                .min_w(0.)
                .justify_center()
                .px(memories::EDITOR_MARGIN)
                .child(body),
        )
}

/// The tab's stops, in the order Tab takes them: the row the keyboard was on
/// last, then the open note.
pub(super) fn controls(s: &InWindow, controls: &mut Vec<(String, Option<&'static str>)>) {
    let seen = s.magic();
    let rows = seen.notes().map_or(&[][..], |list| list.rows());
    let reached = seen.view.notes.reached;
    let row = rows
        .iter()
        .find(|note| Some(note.id) == reached)
        .or(rows.first());
    controls.extend(row.map(|note| (row_key(note.id), Some(LIST))));
    if seen.note().is_none() {
        return;
    }
    controls.push((CLOSE.into(), Some(DETAIL)));
    for (key, _, _, params) in buttons(s) {
        if memories::ready(s, Slot::ProjectNote, &params) {
            controls.push((key.into(), Some(DETAIL)));
        }
    }
    controls.extend(waits(s).map(|_| (SHOW.into(), Some(DETAIL))));
}

/// Whether the page shows "Delete all…".
pub(super) fn deletes_all(s: &InWindow) -> bool {
    let seen = s.magic();
    seen.project().is_some_and(|id| {
        seen.held.removed.confirmed(id)
            && crate::source::magic_context::leftovers_declared(seen)
            && !seen.held.leftovers.get(id).is_some_and(|page| page.busy)
    })
}

/// The head's last control, which asks before everything the project left is
/// deleted.
pub(super) fn delete_all(s: &InWindow) -> El {
    let face = action::pointer_focus(
        &s.palette,
        DELETE_ALL_ASKS,
        Weight::PlainDanger,
        Size::Compact,
        None,
        true,
    )
    .key(DELETE_EVERYTHING);
    pressable(face, ask_delete_all)
}

fn ask_delete_all(s: &mut App, tx: &mut Tx) {
    let window = tx.window_key();
    if !deletes_all(&InWindow::new(s, window)) {
        return;
    }
    if let Some(question) = question(s.magic_context(window)) {
        s.open_dialog(window, question);
        tx.instant();
    }
}

pub(super) fn delete_notice(s: &InWindow) -> Option<El> {
    let seen = s.magic();
    let project = seen.project()?;
    if is_question(s.window().dialog.as_ref(), project) {
        return None;
    }
    let page = seen.held.leftovers.get(project)?;
    let lines = if page.deleting {
        [Some(DELETING), None]
    } else {
        [
            page.notice.as_deref(),
            page.kept_shared.then_some(SHARED_STAYS),
        ]
    };
    lines.iter().any(Option::is_some).then(|| {
        col()
            .min_w(0.)
            .px(S16)
            .py(S8)
            .children(lines.into_iter().flatten().map(|line| {
                memories::styled(line, TEXT, s.palette.ink_3)
                    .min_w(0.)
                    .wrap()
            }))
    })
}

pub(crate) fn question(seen: Seen<'_>) -> Option<Dialog> {
    let removed = seen.removed()?;
    Some(Dialog::Of(Box::new(DeleteQuestion {
        project: removed.id.clone(),
        title: removed.delete_question(),
    })))
}

pub(crate) fn is_question(dialog: Option<&Dialog>, project: &str) -> bool {
    dialog
        .and_then(Dialog::as_area::<DeleteQuestion>)
        .is_some_and(|question| question.project == project)
}

struct DeleteQuestion {
    project: String,
    title: String,
}

impl AreaDialog for DeleteQuestion {
    fn draw(&self, s: &InWindow, _: [f32; 2]) -> Drawing {
        let seen = s.magic();
        let page = seen.held.leftovers.get(&self.project);
        let review = page.and_then(|page| page.review.as_ref());
        let params = review.and_then(|review| review.request(&self.project));
        let dispatch = seen.view.commands.get(&Slot::Leftovers);
        if let Some(review) = review.filter(|_| params.is_none()) {
            let mut lines = vec!["There’s nothing on this computer to delete from this page."];
            lines.extend(review.shares().then_some(SHARED_STAYS));
            return dialog::told(s, "Nothing to delete", &lines.join("\n")).into();
        }
        let effect = params
            .as_ref()
            .and_then(|params| dispatch?.preview(params))
            .filter(|preview| preview.available)
            .and_then(|preview| preview.effect.as_deref())
            .filter(|effect| !effect.trim().is_empty());
        let notice = params.as_ref().and_then(|params| dispatch?.words(params));
        let detail = effect
            .or(notice)
            .or_else(|| page?.notice.as_deref())
            .unwrap_or("Reading what would be deleted…");
        let detail = if review.is_some_and(|review| review.shares()) {
            format!("{detail}\n{SHARED_STAYS}")
        } else {
            detail.into()
        };
        let mut width = 0.;
        let (button, _) = bound_command(
            s,
            Slot::Leftovers,
            CONFIRM_DELETE,
            HOLD_TO_DELETE_ALL,
            params.filter(|_| effect.is_some() && deletes_all(s)),
            None,
            |ready, words| {
                let (button, measured) =
                    action::draw(&s.palette, words, Weight::Danger, Size::Form, None, 240.);
                width = measured;
                button
                    .key(CONFIRM_DELETE)
                    .tab_index(dialog::BODY_TAB)
                    .disabled(!ready)
            },
        );
        dialog::held_question(s, &self.title, &detail, FootAction::fixed(button, width)).into()
    }

    fn on_key(&self) -> Option<DialogKey> {
        None
    }
    fn kind(&self) -> Kind {
        Kind::Question
    }
    fn on_closing(&self, _: &App) -> OnClosing {
        OnClosing::Nothing
    }
    fn in_front(&self, _: &App) -> bool {
        false
    }
    fn held(&self) -> Option<Held> {
        Some(Held::ProjectLeftovers(self.project.clone()))
    }
    fn return_focus(&self, s: &App) -> Option<String> {
        Some(
            if s.data.magic_context.removed.confirmed(&self.project) {
                DELETE_EVERYTHING
            } else {
                super::place::CHOOSE
            }
            .into(),
        )
    }
    fn gone(&self, s: &App) -> bool {
        s.data.magic_context.removed.get(&self.project).is_none()
    }
    fn document(&self) -> Option<&crate::panes::document::Opened> {
        None
    }
}
