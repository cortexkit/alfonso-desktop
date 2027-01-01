//! The dialog that restores one part of a restore point, or one file or
//! folder inside a part, into a folder: what is restored and the restore
//! point named in its head, the folder the files go into with Choose… to
//! pick another, and Restore…. Restore… is the write: it passes the input
//! gate for exactly the selected part, recipe and folder, and goes out once; engram then
//! asks for the computer's own check before it answers.
//! While it waits the dialog says so, and a refusal is said in it, plainly.
//! Once the restore has started, the dialog closes and the page's job line
//! follows it.

use alfonso_core::gate::Operation;
use alfonso_core::panes::backup::{self as rules};
use alfonso_core::panes::discard::Lost;
use alfonso_core::wire::backup::{Entry, Place, Restore};
use rune::{FileDialogOptions, TextStyle, Tx, col, row, text};

use super::{Rows, cannot_ask, own, own_mut, point_of, rows};
use alfonso_desktop::area::{AreaDialog, DialogKey, Kind};
use alfonso_desktop::dialog::forms::OnClosing;
use alfonso_desktop::dialog::one_holder::Held;
use alfonso_desktop::dialog::{
    BODY_TAB, Dialog, Drawing, Foot, Frame, Ground, Head, Hint, foot_action, head_tile,
};
use alfonso_desktop::icons;
use alfonso_desktop::panes::document;
use alfonso_desktop::source::backup as source;
use alfonso_desktop::state::{App, InWindow, Which};
use alfonso_desktop::ui::action::{self, Size, Weight};
use alfonso_desktop::ui::scale::{LINE_HEIGHT, S8, S10, S12, S16};
use alfonso_desktop::ui::{REGULAR, SEMIBOLD, icon};

/// The dialog's Restore… button, as the input gate names it.
pub(crate) const RESTORE: &str = "backup-dialog-restore";
/// The dialog's Choose… button.
pub(crate) const CHOOSE: &str = "backup-dialog-choose";
pub(super) const COPY: &str = "Copy to a folder…";
const WIDTH: f32 = 520.;
/// The widest Choose… may grow, the same limit a footer's buttons have.
const CHOOSE_WIDEST: f32 = 240.;

/// One restore dialog open over a window.
pub struct Opened {
    /// The part, the restore point and the folder the restore would use.
    pub(crate) restore: Restore,
    pub(super) selection: (Place, usize),
    pub(super) module_parts: bool,
    /// The folder it proposed when it opened.
    pub(super) began: String,
    /// The part's name as the person reads it.
    pub(crate) name: String,
    /// "From today 03:12 · mac-garden · 6.1 GB".
    pub(crate) sub: String,
    /// The row's Restore… button, which has the keyboard back once the
    /// dialog closes.
    pub(crate) return_focus: String,
    pub(super) picker_problem: Option<&'static str>,
    /// The request key of the start this dialog sent for its folder, so that
    /// it closes when that start has gone through, and for no other job.
    pub(super) sent: Option<String>,
}

impl Opened {
    /// Whether another folder was chosen, and no restore into it was asked for.
    fn holds_changes(&self) -> bool {
        self.sent.is_none() && self.restore.target != self.began
    }
}

impl AreaDialog for Opened {
    fn draw(&self, s: &InWindow, _: [f32; 2]) -> Drawing {
        draw(s, self).into()
    }

    fn on_key(&self) -> Option<DialogKey> {
        None
    }

    fn kind(&self) -> Kind {
        Kind::Form
    }

    fn on_closing(&self, _: &App) -> OnClosing {
        if self.holds_changes() {
            OnClosing::Asks(Lost::Entry.words())
        } else {
            OnClosing::Nothing
        }
    }

    fn in_front(&self, _: &App) -> bool {
        false
    }

    fn held(&self) -> Option<Held> {
        None
    }

    fn return_focus(&self, _: &App) -> Option<String> {
        Some(self.return_focus.clone())
    }

    // It closes by the place's own step, once its restore has started.
    fn gone(&self, _: &App) -> bool {
        false
    }

    fn document(&self) -> Option<&document::Opened> {
        None
    }
}

/// The restore dialog open in window `which`.
fn open_in(s: &App, which: impl Which) -> Option<&Opened> {
    s.windows.get(which).dialog.as_ref()?.as_area()
}

fn open_in_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    s.windows.get_mut(which).dialog.as_mut()?.as_area_mut()
}

/// The key of the Restore… button on row `at` of pane `pane`.
pub(crate) fn row_button(pane: u64, at: usize) -> String {
    format!("backup-{pane}-restore-{at}")
}

pub(super) fn entry_at<'a>(
    entries: &rules::contents::Contents<'a>,
    at: usize,
) -> Option<&'a Entry> {
    entries
        .other
        .get(at.checked_sub(usize::from(!entries.parts.is_empty()))?)
        .copied()
}

fn selection(
    s: &App,
    place: &Place,
    at: usize,
    module_parts: bool,
    target: String,
) -> Option<(Restore, String, Option<u64>)> {
    match rows(s, place, module_parts) {
        Rows::Entries(entries) => {
            let entry = entry_at(&entries, at)?;
            let name = rules::entry_name(entry, |id| super::module_name(s, id)).0;
            Some((
                entry.to_folder(place)?.into_restore(target),
                name,
                entry.size,
            ))
        }
        Rows::Parts(parts) => {
            let part = parts.get(at)?;
            Some((part.restore(place, target)?, part.name.clone(), part.size()))
        }
        Rows::Children(children) => {
            let child = children.get(at)?;
            Some((
                child.to_folder(place)?.into_restore(target),
                child.name.clone(),
                child.size,
            ))
        }
    }
}

/// Opens the dialog for row `at` of the restore point open in this window,
/// when engram offers to restore that row into a folder: a whole part, or
/// one file or folder inside a part.
pub(crate) fn open(s: &mut App, pane: u64, at: usize, tx: &mut Tx) {
    let window = tx.window_key();
    let Some(place) = own(s, window).open.clone() else {
        return;
    };
    let module_parts = own(s, window).module_parts;
    let Some((mut restore, name, size)) = selection(s, &place, at, module_parts, String::new())
    else {
        return;
    };
    let Some(point) = point_of(s, window, &place) else {
        return;
    };
    if s.data.backup.changed_points.contains(&Place::of(point)) {
        return;
    }
    let (now, zone) = (s.shown_now(), s.zone());
    let computer = rules::name_of(
        &point.computer,
        point.this_computer,
        super::computers(s).as_deref(),
        now,
        zone,
    );
    let folder = rules::default_folder(&name, point.captured_at, zone);
    let target = dirs::home_dir()
        .map_or_else(|| folder.clone(), |home| home.join(&folder))
        .to_string_lossy()
        .into_owned();
    restore.target = target.clone();
    let opened = Opened {
        began: target,
        restore,
        selection: (place, at),
        module_parts,
        sub: rules::dialog_sub(point, &computer, size, now, zone),
        name,
        return_focus: row_button(pane, at),
        picker_problem: None,
        sent: None,
    };
    // A refusal of an earlier start, for another part or folder, isn't this
    // dialog's to show.
    if s.data
        .backup
        .start
        .as_ref()
        .is_some_and(|writing| !writing.out && writing.about != opened.restore.retry_identity())
    {
        s.data.backup.start = None;
    }
    own_mut(s, window).row = at;
    s.open_dialog(window, Dialog::Of(Box::new(opened)));
    alfonso_desktop::ui::focus(tx, RESTORE);
    tx.instant();
}

/// Closes this window's dialog once the restore it sent has started: the job
/// line follows it from there. An ended job of the same folder still on the
/// page is another restore's, and closes nothing. Returns whether it closed.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let started = open_in(s, tx.window_key())
        .is_some_and(|opened| opened.sent.is_some() && s.data.backup.went_through == opened.sent);
    if started {
        alfonso_desktop::dialog::close_now(s, tx);
    }
    started
}

/// The person's press on Restore…: starts exactly the restore drawn, once,
/// if the input gate lets the press through.
fn restore_pressed(s: &mut App, tx: &mut Tx, drawn: &Operation) {
    let Some(opened) = open_in(s, tx.window_key()) else {
        return;
    };
    let Some((point, restore)) = current_restore(s, tx.window_key(), opened) else {
        return;
    };
    let name = opened.name.clone();
    if s.data
        .backup
        .start
        .as_ref()
        .is_some_and(|writing| writing.out)
    {
        return;
    }
    let operation = restore.operation();
    if &operation != drawn || !source::can_call(s) || !s.allows(RESTORE, &operation, tx) {
        return;
    }
    let sent = source::start_restore(s, point, restore, name);
    if let Some(opened) = open_in_mut(s, tx.window_key()) {
        opened.sent = sent;
    }
}

/// A refreshed list or browse page can take the row the dialog was opened
/// for away. The press must never use a different recipe from that row.
fn current_restore(
    s: &App,
    window: impl alfonso_desktop::state::Which,
    opened: &Opened,
) -> Option<(Place, Restore)> {
    let window = s.windows.id_of(window);
    let (place, at) = &opened.selection;
    if own(s, window).open.as_ref() != Some(place)
        || own(s, window).module_parts != opened.module_parts
    {
        return None;
    }
    let point = Place::of(point_of(s, window, place)?);
    if s.data.backup.changed_points.contains(&point) {
        return None;
    }
    let (restore, _, _) = selection(
        s,
        place,
        *at,
        opened.module_parts,
        opened.restore.target.clone(),
    )?;
    (restore == opened.restore).then_some((point, restore))
}

/// Choose…: the system's folder picker, whose answer, a frame or more
/// later, becomes the dialog's folder if the dialog is still open. A
/// window a script drives opens no picker.
fn choose(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if s.windows.get(window).looks_only() {
        return;
    }
    let Some(opened) = open_in(s, window) else {
        return;
    };
    if current_restore(s, window, opened).is_none() {
        return;
    }
    let departures = s.windows.get(window).departures();
    let Some(opened) = open_in_mut(s, window) else {
        return;
    };
    let operation = opened.restore.operation();
    opened.picker_problem = None;
    tx.open_folder(
        FileDialogOptions {
            title: if opened.module_parts {
                "Choose the folder to copy into"
            } else {
                "Choose the folder to restore into"
            }
            .into(),
            ..Default::default()
        },
        move |s: &mut App, result: rune::FileDialogResult, _tx| {
            use alfonso_desktop::ui::file_dialog::{Kind, answer};
            let result = answer(result, Kind::Folder, "backup: folder picker");
            if s.windows.has(window)
                && s.windows.get(window).departures() == departures
                && let Some(opened) = open_in(s, window)
                && opened.restore.operation() == operation
                && current_restore(s, window, opened).is_some()
                && let Some(opened) = open_in_mut(s, window)
            {
                match result {
                    Ok(Some(path)) => {
                        if let Ok(path) = path.into_os_string().into_string() {
                            // Another folder is another restore, which nobody
                            // has pressed yet.
                            if opened.restore.target != path {
                                opened.sent = None;
                            }
                            opened.restore.target = path;
                        }
                    }
                    Ok(None) => {}
                    Err(words) => opened.picker_problem = Some(words),
                }
            }
        },
    );
}

fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let home = dirs::home_dir().map(|home| home.to_string_lossy().into_owned());
    let held = &s.data.backup;
    let writing = held
        .start
        .as_ref()
        .filter(|writing| writing.about == opened.restore.retry_identity());
    let waiting = writing.is_some_and(|writing| writing.out);
    let current = current_restore(s, s.id(), opened).is_some();
    let enabled = !waiting && current;
    let says = |words: &str| {
        alfonso_desktop::ui::refusal_text(words, !s.windows.get(s.id()).looks_only(), |value| {
            text(value)
                .font(TextStyle::new(13., REGULAR).lh(13. * LINE_HEIGHT))
                .color(p.danger)
        })
        .key("backup-dialog-refused")
        .role("status")
        .w_full()
        .min_w(0.)
        .wrap()
    };
    let refused = match opened.picker_problem {
        Some(problem) => Some(says(problem)),
        None => writing.and_then(|writing| cannot_ask::written(s, RESTORE, writing, says)),
    };
    let title = if opened.module_parts {
        format!("Copy {} to a folder", opened.name)
    } else {
        rules::dialog_title(&opened.name)
    };
    let destination = if opened.module_parts {
        "Copy to"
    } else {
        "Restore to"
    };
    let mut head = Head::new(s, title.clone());
    head.tile = Some(head_tile(
        icons::module_icon(Some("rotate-ccw")),
        p.sheet_3,
        p.ink_2,
    ));
    head.subtitle = Some(opened.sub.clone());
    let shown = rules::shown_path(&opened.restore.target, home.as_deref());
    let folder = row()
        .test_id("folder")
        .h(32.)
        .min_w(0.)
        .grow(1.)
        .shrink()
        .gap(S8)
        .px(S10)
        .center_y()
        .radius(6.)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .role("label")
        .label(format!("{destination} {shown}"))
        .help(opened.restore.target.clone())
        .child(icon(&icons::FOLDER, 16., p.ink_3).a11y_hidden())
        .child(
            text(shown)
                .font(TextStyle::new(12., REGULAR).lh(16.).mono())
                .color(p.ink)
                .min_w(0.)
                .shrink()
                .truncate()
                .a11y_hidden(),
        );
    // Beside the folder, Choose… takes the compact height a command beside
    // a field has; the dialog's own answers keep the footer's height.
    let choose_button = action::draw(
        p,
        "Choose\u{2026}",
        Weight::Plain,
        Size::Compact,
        None,
        CHOOSE_WIDEST,
    )
    .0
    .key(CHOOSE)
    .test_id("button:choose")
    .cursor(alfonso_desktop::ui::hand_if(current))
    .disabled(!current)
    .focusable(true)
    .tab_index(BODY_TAB)
    .press_on_return()
    .on_press(choose);
    let body = col()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .px(20.)
        .py(S16)
        .fill(p.sheet_2)
        .child(
            text(destination)
                .font(TextStyle::new(12., SEMIBOLD).lh(16.))
                .color(p.ink_2),
        )
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .center_y()
                .child(folder)
                .child(choose_button),
        )
        .child(
            text(rules::DIALOG_SAYS)
                .font(TextStyle::new(13., REGULAR).lh(13. * LINE_HEIGHT))
                .color(p.ink_2)
                .w_full()
                .min_w(0.)
                .wrap(),
        )
        .children(refused)
        .children(waiting.then(|| super::draw::waiting_status("backup-restore-check-status")));
    let hints: [Hint; 0] = [];
    let mut foot = Foot::new(hints);
    let operation = opened.restore.operation();
    foot.actions.push(
        foot_action(
            s,
            RESTORE,
            if opened.module_parts {
                COPY
            } else {
                "Restore\u{2026}"
            },
            Weight::Primary,
        )
        .bind(|button| {
            let button = button
                .test_id("button:restore")
                .cursor(alfonso_desktop::ui::hand_if(enabled))
                .focusable(true)
                .focus_on_press()
                .tab_index(BODY_TAB);
            if waiting {
                action::dim_waiting(button)
            } else {
                button
                    .disabled(!enabled)
                    .press_on_return()
                    .on_press(move |s: &mut App, tx: &mut Tx| restore_pressed(s, tx, &operation))
            }
        }),
    );
    Frame {
        width: WIDTH,
        label: title,
        ground: Ground::Flat(p.sheet),
        focus_surface: false,
        scroll: false,
        head,
        body: body.test_id("dialog-body"),
        foot,
    }
}
