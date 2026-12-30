//! The boxes the place opens inside its cards: deleting the restore point
//! opened, deleting a computer's restore points older than a span or all of a
//! removed computer's (under its heading in the list), exporting the restore point opened, and the
//! storage limit's field on the Storage card.
//!
//! Which box a window has open, and what it holds (the span picked, the
//! export's folder, the limit typed), is the window's own; the preview and
//! the writes are `source::backup`'s, shared by every window, and a box
//! shows only while the write it asked for is held and hasn't gone through.
//! Each write passes the input gate for exactly what the box shows, once:
//! the deletion of what the preview showed, the export into its folder, the
//! limit typed. A preview is a read and passes no gate.

use alfonso_core::gate::Operation;
use alfonso_core::panes::backup::delete::Span;
use alfonso_core::panes::backup::{self as rules, export as exports, limit as limits};
use alfonso_core::wire::backup::{self as wire, Deletion, Place, RestorePoint, Selector};
use rune::{FileDialogOptions, TextEdit, Tx};

use super::{own, own_mut, point_of};
use alfonso_desktop::source::backup::{self as source, Deleting, Writing};
use alfonso_desktop::state::{App, Which, WindowId};

mod draw;

pub(super) use draw::{
    all_action, delete_box, export_box, head_actions, kept_note, limit_part, older_action,
    older_box,
};

/// The box a window has open in the left card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Boxed {
    /// Deleting the restore point opened.
    Delete,
    /// Deleting `computer`'s restore points older than `span`, which is
    /// those taken before `before`. Without a span it is all of them, for a
    /// computer that was removed.
    Older {
        computer: String,
        span: Option<Span>,
        before: i64,
    },
    /// Exporting the restore point opened into the new folder `dir`.
    Export {
        dir: String,
        picker_problem: Option<&'static str>,
    },
}

/// The input gate's names for the boxes' writes.
pub(crate) const DELETE: &str = "backup-delete";
pub(crate) const EXPORT: &str = "backup-export";
pub(crate) const LIMIT: &str = "backup-limit-save";

/// Keys of the buttons that open a box, which have the keyboard back when
/// it closes, and of the limit's field.
pub(crate) fn delete_key(pane: u64) -> String {
    format!("backup-{pane}-delete")
}

pub(crate) fn export_key(pane: u64) -> String {
    format!("backup-{pane}-export")
}

pub(crate) fn older_key(pane: u64, computer: &str) -> String {
    format!("backup-{pane}-older-{computer}")
}

pub(crate) fn all_key(pane: u64, computer: &str) -> String {
    format!("backup-{pane}-all-{computer}")
}

pub(crate) fn change_key(pane: u64) -> String {
    format!("backup-{pane}-limit-change")
}

pub(crate) fn field_key(pane: u64) -> String {
    format!("backup-{pane}-limit-field")
}

/// The choice of a span in the box that deletes older restore points.
pub(crate) fn spans_key(pane: u64) -> String {
    format!("backup-{pane}-older-spans")
}

/// The deletion of one restore point.
fn one(point: &RestorePoint) -> Deletion {
    Deletion {
        computer: point.computer.clone(),
        selector: Selector::Generations(vec![point.generation]),
    }
}

/// Whether the preview of deleting `point` is being read, which Delete… waits
/// for before its box opens.
pub(super) fn previewing(s: &App, point: &RestorePoint) -> bool {
    s.data
        .backup
        .delete
        .as_ref()
        .is_some_and(|held| held.deletion == one(point) && held.reading && held.plan.is_none())
}

/// The deletion window `which`'s delete box shows: the restore point it
/// has open, while that point's deletion is held and hasn't gone through.
pub(crate) fn shown_delete(s: &App, which: impl Which) -> Option<(&RestorePoint, &Deleting)> {
    let own = own(s, which);
    if own.boxed != Some(Boxed::Delete) {
        return None;
    }
    let point = point_of(s, which, own.open.as_ref()?)?;
    let held = s
        .data
        .backup
        .delete
        .as_ref()
        .filter(|held| held.deletion == one(point) && !held.done())?;
    Some((point, held))
}

/// The older-than box window `which` shows under `computer`'s heading: the
/// span picked, none for all of them, and the deletion held for exactly that span. The app holds one
/// deletion for all its windows, so another window's can stand there instead;
/// this box then has none until it reads its own again ([`follow`]).
pub(crate) fn shown_older<'a>(
    s: &'a App,
    which: impl Which,
    computer: &str,
) -> Option<(Option<Span>, Option<&'a Deleting>)> {
    let Some(Boxed::Older {
        computer: boxed,
        span,
        ..
    }) = &own(s, which).boxed
    else {
        return None;
    };
    if boxed != computer {
        return None;
    }
    let deletion = asked(s, which)?;
    let held = s.data.backup.delete.as_ref();
    let held = held.filter(|held| held.deletion == deletion);
    (!held.is_some_and(Deleting::done)).then_some((*span, held))
}

/// The deletion the box of window `which` asks about.
fn asked(s: &App, which: impl Which) -> Option<Deletion> {
    let own = own(s, which);
    match own.boxed.as_ref()? {
        Boxed::Delete => Some(one(point_of(s, which, own.open.as_ref()?)?)),
        Boxed::Older {
            computer, before, ..
        } => Some(Deletion {
            computer: computer.clone(),
            selector: Selector::OlderThan(*before),
        }),
        Boxed::Export { .. } => None,
    }
}

/// Whether a deletion is on its way, from any window: until it is answered no
/// other can be previewed.
pub(crate) fn deleting(s: &App) -> bool {
    s.data.backup.delete.as_ref().is_some_and(Deleting::sending)
}

/// Keeps the older-than boxes with what the app holds, after its poll. A box
/// whose deletion went through goes, and so do they all once no window shows
/// the place (`visible`). The box in the window used last reads its preview
/// again when another window's deletion stands in its place, or none does.
/// Only that window's: two boxes would take the place from each other forever.
/// True when a window draws something new.
pub(super) fn follow(s: &mut App, visible: bool) -> bool {
    let mut changed = false;
    let older = |s: &App, window| matches!(own(s, window).boxed, Some(Boxed::Older { .. }));
    for window in s.windows.ids() {
        if !older(s, window) {
            continue;
        }
        let gone =
            s.data.backup.delete.as_ref().is_some_and(|held| {
                held.done() && asked(s, window).as_ref() == Some(&held.deletion)
            });
        if gone || !visible && !deleting(s) {
            set_boxed(s, window, None);
            changed = true;
        }
    }
    let window = s.last_used_window();
    if !visible || !older(s, window) || deleting(s) || !source::can_call(s) {
        return changed;
    }
    let held = s.data.backup.delete.as_ref();
    match asked(s, window) {
        Some(deletion) if held.is_none_or(|held| held.deletion != deletion) => {
            source::preview(s, deletion);
            true
        }
        _ => changed,
    }
}

/// The export box window `which` shows: the restore point it has open, the
/// folder, and the export's start held for them, while it hasn't started.
pub(crate) fn shown_export(
    s: &App,
    which: impl Which,
) -> Option<(&RestorePoint, &str, Option<&Writing>)> {
    let own = own(s, which);
    let Some(Boxed::Export { dir, .. }) = &own.boxed else {
        return None;
    };
    let point = point_of(s, which, own.open.as_ref()?).filter(|point| exports::offered(point))?;
    let about = source::export_about(&Place::of(point), dir);
    let writing = s
        .data
        .backup
        .export
        .as_ref()
        .filter(|writing| writing.about == about);
    if writing.is_some_and(Writing::done) {
        return None;
    }
    Some((point, dir.as_str(), writing))
}

/// What the export box window `which` shows says was refused. The folder
/// picker's own trouble, which came later, stands in its place.
pub(crate) fn export_refused(s: &App, which: impl Which) -> Option<&Writing> {
    let which = s.windows.id_of(which);
    let (_, _, writing) = shown_export(s, which)?;
    match &own(s, which).boxed {
        Some(Boxed::Export { picker_problem, .. }) if picker_problem.is_some() => None,
        _ => writing.filter(|writing| writing.failure.is_some()),
    }
}

/// The limit's field window `which` shows, and the change held, while the
/// change hasn't gone through.
pub(crate) fn shown_limit(s: &App, which: impl Which) -> Option<(&TextEdit, Option<&Writing>)> {
    let field = own(s, which).limit.as_ref()?;
    let writing = s.data.backup.limit.as_ref();
    if writing.is_some_and(Writing::done) {
        return None;
    }
    Some((field, writing))
}

/// Whether window `which` shows a box in its left card, which Esc closes.
pub(crate) fn any_shown(s: &App, which: impl Which) -> bool {
    match &own(s, which).boxed {
        Some(Boxed::Delete) => shown_delete(s, which).is_some(),
        Some(Boxed::Older { computer, .. }) => shown_older(s, which, computer).is_some(),
        Some(Boxed::Export { .. }) => shown_export(s, which).is_some(),
        None => false,
    }
}

fn set_boxed(s: &mut App, which: impl Which, boxed: Option<Boxed>) {
    let state = own_mut(s, which);
    if state.boxed != boxed {
        state.boxed = boxed;
    }
}

/// Delete… on the restore point opened: reads the preview, and the box
/// opens with it.
pub(crate) fn delete_opened(s: &mut App, tx: &mut Tx) {
    let window = tx.window_key();
    let Some(point) = own(s, window)
        .open
        .as_ref()
        .and_then(|place| point_of(s, window, place))
    else {
        return;
    };
    if !source::can_call(s) {
        return;
    }
    let deletion = one(point);
    set_boxed(s, window, Some(Boxed::Delete));
    source::preview(s, deletion);
}

/// "Delete older…" under `computer`'s heading: the box opens with its
/// first span picked, and that span's preview is read at once.
pub(crate) fn older_opened(s: &mut App, computer: &str, tx: &mut Tx) {
    older(s, computer, Some(Span::FIRST), tx);
}

/// "Delete all…" under the heading of a computer that was removed: the box of
/// "Delete older…" opens without spans, and its preview is read at once.
pub(crate) fn all_opened(s: &mut App, computer: &str, tx: &mut Tx) {
    if rules::removed_computer(computer, s.data.backup.computers.as_deref()).is_some() {
        older(s, computer, None, tx);
    }
}

/// A span picked in the older-than box, which takes none while a deletion is
/// on its way: its preview couldn't be read, and the box would show one span
/// over the deletion of another.
pub(crate) fn span_picked(s: &mut App, computer: &str, span: Span, tx: &mut Tx) {
    if !deleting(s) {
        older(s, computer, Some(span), tx);
    }
}

/// Shows the older-than box with `span`, and reads the preview of the restore
/// points taken before it, counted back from the model's clock. Without a span
/// that is every point taken until now.
fn older(s: &mut App, computer: &str, span: Option<Span>, tx: &mut Tx) {
    let window = tx.window_key();
    if !source::can_call(s) {
        return;
    }
    let now = s.shown_now();
    let before = span.map_or(now, |span| span.before(now));
    set_boxed(
        s,
        window,
        Some(Boxed::Older {
            computer: computer.to_owned(),
            span,
            before,
        }),
    );
    if let Some(deletion) = asked(s, window) {
        source::preview(s, deletion);
    }
}

/// The box's delete button: deletes exactly what the preview showed, once,
/// if the input gate lets the press through, and never a deletion that another
/// box asked about. engram asks this computer's check before it answers.
pub(crate) fn delete_pressed(s: &mut App, tx: &mut Tx) {
    let asked = asked(s, tx.window_key());
    let Some(held) = s
        .data
        .backup
        .delete
        .as_ref()
        .filter(|held| !held.sending() && Some(&held.deletion) == asked.as_ref())
    else {
        return;
    };
    let Some(digest) = held
        .plan
        .as_ref()
        .filter(|plan| !plan.delete.is_empty())
        .and_then(|plan| plan.view_digest.as_deref())
    else {
        return;
    };
    let operation = held.deletion.operation(digest);
    if !source::can_call(s) || !s.allows(DELETE, &operation, tx) {
        return;
    }
    source::delete(s);
}

/// Cancel or Close in a box of the left card: the box goes, with the
/// preview or the refusal it held, and the button that opened it has the
/// keyboard back. A write already sent waits for its answer, and what another
/// window's box asked about stays.
pub(crate) fn close(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = tx.window_key();
    let Some(boxed) = own(s, window).boxed.clone() else {
        return;
    };
    let asked = asked(s, window);
    set_boxed(s, window, None);
    let held = &s.data.backup;
    match &boxed {
        Boxed::Delete | Boxed::Older { .. } => {
            let ours = |held: &Deleting| asked.as_ref().is_none_or(|own| *own == held.deletion);
            if held
                .delete
                .as_ref()
                .is_some_and(|held| !held.sending() && ours(held))
            {
                s.data.backup.delete = None;
            }
        }
        Boxed::Export { .. } => {
            if held.export.as_ref().is_some_and(|writing| !writing.out) {
                s.data.backup.export = None;
            }
        }
    }
    let back = match &boxed {
        Boxed::Delete => delete_key(pane),
        Boxed::Export { .. } => export_key(pane),
        Boxed::Older {
            computer,
            span: Some(_),
            ..
        } => older_key(pane, computer),
        Boxed::Older { computer, .. } => all_key(pane, computer),
    };
    alfonso_desktop::ui::focus(tx, back);
}

/// Exporting the restore point opened: the box opens with the new folder
/// it offers, under the person's home.
pub(crate) fn export_opened(s: &mut App, tx: &mut Tx) {
    let window = tx.window_key();
    let Some(dir) = own(s, window)
        .open
        .as_ref()
        .and_then(|place| point_of(s, window, place))
        .filter(|point| {
            exports::offered(point) && !s.data.backup.changed_points.contains(&Place::of(point))
        })
        .map(|point| export_dir(s, point))
    else {
        return;
    };
    // A refusal of an earlier export isn't this box's to show.
    if s.data
        .backup
        .export
        .as_ref()
        .is_some_and(|writing| !writing.out)
    {
        s.data.backup.export = None;
    }
    own_mut(s, window).export_problem = None;
    set_boxed(
        s,
        window,
        Some(Boxed::Export {
            dir,
            picker_problem: None,
        }),
    );
}

/// The new folder the export box offers for `point`: under the person's
/// home, named for the computer and when the point was taken.
pub(crate) fn export_dir(s: &App, point: &RestorePoint) -> String {
    let (now, zone) = (s.shown_now(), s.zone());
    let computer = rules::name_of(
        &point.computer,
        point.this_computer,
        super::computers(s).as_deref(),
        now,
        zone,
    );
    let folder = exports::default_folder(&computer, point.captured_at, zone);
    dirs::home_dir()
        .map_or_else(|| folder.clone(), |home| home.join(&folder))
        .to_string_lossy()
        .into_owned()
}

/// Change… in the export box: the system's folder picker, for the place the
/// export's new folder goes into. Its answer, a frame or more later, moves
/// the box's folder there if the box is still open. A window a script
/// drives opens no picker.
pub(crate) fn export_change(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if s.windows.get(window).looks_only() {
        return;
    }
    let Some((point, dir, _)) = shown_export(s, window) else {
        return;
    };
    // The new folder keeps its own name wherever it goes.
    let Some(name) = std::path::Path::new(dir)
        .file_name()
        .map(|name| name.to_os_string())
    else {
        return;
    };
    let point = Place::of(point);
    if s.data.backup.changed_points.contains(&point) {
        return;
    }
    let dir = dir.to_owned();
    set_boxed(
        s,
        window,
        Some(Boxed::Export {
            dir: dir.clone(),
            picker_problem: None,
        }),
    );
    tx.open_folder(
        FileDialogOptions {
            title: "Choose where the export goes".into(),
            ..Default::default()
        },
        move |s: &mut App, result: rune::FileDialogResult, _tx| {
            use alfonso_desktop::ui::file_dialog::{Kind, answer};
            let result = answer(result, Kind::Folder, "backup: export folder picker");
            if !s.windows.has(window)
                || !shown_export(s, window)
                    .is_some_and(|(current, shown, _)| Place::of(current) == point && shown == dir)
            {
                return;
            }
            let boxed = match result {
                Ok(Some(parent)) => {
                    parent
                        .join(&name)
                        .into_os_string()
                        .into_string()
                        .ok()
                        .map(|dir| Boxed::Export {
                            dir,
                            picker_problem: None,
                        })
                }
                Ok(None) => None,
                Err(words) => Some(Boxed::Export {
                    dir,
                    picker_problem: Some(words),
                }),
            };
            if let Some(boxed) = boxed {
                set_boxed(s, window, Some(boxed));
            }
        },
    );
}

/// Export in the box: starts exactly the export the box shows, once, if
/// the input gate lets the press through.
pub(crate) fn export_pressed(s: &mut App, tx: &mut Tx, drawn: &Operation) {
    let Some((point, dir, writing)) = shown_export(s, tx.window_key()) else {
        return;
    };
    if writing.is_some_and(|writing| writing.out) {
        return;
    }
    let (point, dir) = (Place::of(point), dir.to_owned());
    let operation = wire::export_operation(
        &point.computer,
        point.generation,
        point.manifest_id.as_deref(),
        &dir,
    );
    if &operation != drawn
        || s.data.backup.changed_points.contains(&point)
        || !source::can_call(s)
        || !s.allows(EXPORT, &operation, tx)
    {
        return;
    }
    source::export(s, point, dir);
}

/// The limit the account stores and the one set now, as last read.
fn used_and_limit(s: &App) -> (Option<u64>, Option<u64>) {
    let held = &s.data.backup;
    let usage = held.usage.as_ref();
    let overview = held.overview.as_ref();
    (
        usage
            .and_then(|usage| usage.used_bytes)
            .or(overview.and_then(|overview| overview.used_bytes)),
        usage
            .and_then(|usage| usage.limit_bytes)
            .or(overview.and_then(|overview| overview.limit_bytes)),
    )
}

/// "Change the limit…": the field opens with the limit set now, and has the
/// keyboard.
pub(crate) fn limit_opened(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = tx.window_key();
    let (_, limit) = used_and_limit(s);
    if s.data
        .backup
        .limit
        .as_ref()
        .is_some_and(|writing| !writing.out)
    {
        s.data.backup.limit = None;
    }
    own_mut(s, window).limit = Some(alfonso_desktop::ui::number_edit::from_app(
        &limits::field_words(limit),
    ));
    alfonso_desktop::ui::focus_when_shown(tx, field_key(pane));
}

fn settle_limit(s: &mut App, window: WindowId) {
    let Some((field, _)) = shown_limit(s, window) else {
        return;
    };
    let (used, limit) = used_and_limit(s);
    if matches!(
        limits::typed(&field.text, limit, used, super::account_maximum(s)),
        limits::Typed::Refused(_)
    ) {
        return;
    }
    if let Some(plain) = alfonso_core::typed_number::normalize(&field.text)
        && plain != field.text
    {
        let plain = plain.into_owned();
        if let Some(field) = own_mut(s, window).limit.as_mut() {
            alfonso_desktop::ui::number_edit::settle(field, &plain);
        }
    }
}

/// Save, or Return in the field: the limit typed is sent once, if the
/// input gate lets the press through. A limit that isn't a number, or is
/// below what the account already stores, is said in words and not sent;
/// the limit set now closes the field with nothing sent.
pub(crate) fn limit_saved(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = tx.window_key();
    let Some((field, writing)) = shown_limit(s, window) else {
        return;
    };
    if writing.is_some_and(|writing| writing.out) {
        return;
    }
    let text = field.text.clone();
    let (used, limit) = used_and_limit(s);
    match limits::typed(&text, limit, used, super::account_maximum(s)) {
        limits::Typed::Unchanged => limit_closed(s, pane, tx),
        limits::Typed::Refused(words) => {
            s.data.backup.limit = Some(Writing {
                action: rules::jobs::Action::Limit,
                key: String::new(),
                about: text,
                out: false,
                failure: Some(words),
                cannot_ask: false,
            });
        }
        limits::Typed::Set(bytes) => {
            if !source::can_call(s) || !s.allows(LIMIT, &wire::quota_operation(bytes), tx) {
                return;
            }
            source::set_limit(s, bytes);
        }
    }
}

/// Cancel, or Esc in the field: the field goes, with what it said, and
/// "Change the limit…" has the keyboard back.
pub(crate) fn limit_closed(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = tx.window_key();
    own_mut(s, window).limit = None;
    if s.data
        .backup
        .limit
        .as_ref()
        .is_some_and(|writing| !writing.out)
    {
        s.data.backup.limit = None;
    }
    alfonso_desktop::ui::focus_when_shown(tx, change_key(pane));
}

/// Whether `place` is a restore point's top, where its head offers to
/// delete or export it.
pub(crate) fn at_top(place: &Place) -> bool {
    place.entry.is_none()
}
