//! The dialog that restores one part of a restore point, or one file or
//! folder inside a part, into a folder: what is restored and the restore
//! point named in its head, the folder the files go into with Choose… to
//! pick another, and Restore…. Restore… is the write: it passes the input
//! gate for exactly this path and folder, and goes out once; engram then
//! asks for the computer's own check before it answers.
//! While it waits the dialog says so, and a refusal is said in it, plainly.
//! Once the restore has started, the dialog closes and the page's job line
//! follows it.

use alfonso_core::panes::backup::{self as rules};
use alfonso_core::wire::backup::Restore;
use rune::{FileDialogOptions, TextStyle, Tx, col, row, text};

use super::{Rows, own, point_of, rows};
use crate::dialog::{
    BODY_TAB, Dialog, Foot, Frame, Ground, Head, Hint, Weight, foot_action, head_tile,
};
use crate::icons;
use crate::panes::LINE_HEIGHT;
use crate::source::backup as source;
use crate::state::{App, InWindow};
use crate::ui::action::{self, Size};
use crate::ui::scale::{S8, S10, S12, S16};
use crate::ui::{REGULAR, SEMIBOLD, icon};

/// The dialog's Restore… button, as the input gate names it.
pub(crate) const RESTORE: &str = "backup-dialog-restore";
/// The dialog's Choose… button.
pub(crate) const CHOOSE: &str = "backup-dialog-choose";
const WIDTH: f32 = 520.;
/// The widest Choose… may grow, the same limit a footer's buttons have.
const CHOOSE_WIDEST: f32 = 240.;

/// One restore dialog open over a window.
pub struct Opened {
    /// The part, the restore point and the folder the restore would use.
    pub(crate) restore: Restore,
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

/// The key of the Restore… button on row `at` of pane `pane`.
pub(crate) fn row_button(pane: u64, at: usize) -> String {
    format!("backup-{pane}-restore-{at}")
}

/// What `restore` stands for in the place's writes: the part, the point
/// and the folder, so a press for another folder isn't taken as this one.
pub(crate) fn about(restore: &Restore) -> String {
    format!("{}/{}", restore.operation().target, restore.target)
}

/// Opens the dialog for row `at` of the restore point open in this window,
/// when engram offers to restore that row into a folder: a whole part, or
/// one file or folder inside a part.
pub(crate) fn open(s: &mut App, pane: u64, at: usize, tx: &mut Tx) {
    let window = tx.window_key();
    let Some(place) = own(s, window).open.clone() else {
        return;
    };
    let (path, name, size) = match rows(s, &place) {
        Rows::Entries(entries) => {
            let Some(entry) = entries.get(at).filter(|entry| entry.to_folder().is_some()) else {
                return;
            };
            let (name, _) = rules::entry_name(entry, |id| super::module_name(s, id));
            (entry.entry.clone(), name, entry.size)
        }
        Rows::Children(children) => {
            let Some((child, path)) = children
                .get(at)
                .and_then(|child| Some((child, child.to_folder()?)))
            else {
                return;
            };
            (path.to_owned(), child.name.clone(), child.size)
        }
    };
    let Some(point) = point_of(s, window, &place) else {
        return;
    };
    let (now, zone) = (s.fleet_model().now, s.zone());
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
    let opened = Opened {
        restore: Restore {
            computer: point.computer.clone(),
            generation: point.generation,
            entry: path,
            target,
        },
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
        .is_some_and(|writing| !writing.out && writing.about != about(&opened.restore))
    {
        s.data.backup.start = None;
    }
    s.windows.get_mut(window).panes.backup.row = at;
    s.open_dialog(window, Dialog::BackupRestore(Box::new(opened)));
    crate::ui::focus(tx, RESTORE);
    tx.instant();
}

/// Closes this window's dialog once the restore it sent has started: the job
/// line follows it from there. An ended job of the same folder still on the
/// page is another restore's, and closes nothing. Returns whether it closed.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let started = match &*s.windows.get(tx.window_key()).dialog {
        Some(Dialog::BackupRestore(opened)) => {
            opened.sent.is_some() && s.data.backup.went_through == opened.sent
        }
        _ => false,
    };
    if started {
        crate::dialog::close(s, tx);
    }
    started
}

/// The person's press on Restore…: starts exactly the restore drawn, once,
/// if the input gate lets the press through.
fn restore_pressed(s: &mut App, tx: &mut Tx) {
    let Some(Dialog::BackupRestore(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return;
    };
    let (restore, name) = (opened.restore.clone(), opened.name.clone());
    if s.data
        .backup
        .start
        .as_ref()
        .is_some_and(|writing| writing.out)
    {
        return;
    }
    if !source::can_call(s) || !s.allows(RESTORE, &restore.operation(), tx) {
        return;
    }
    let sent = source::start_restore(s, restore, name);
    if let Some(Dialog::BackupRestore(opened)) = &mut *s.windows.get_mut(tx.window_key()).dialog {
        opened.sent = sent;
    }
}

/// Choose…: the system's folder picker, whose answer, a frame or more
/// later, becomes the dialog's folder if the dialog is still open. A
/// window a script drives opens no picker.
fn choose(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if s.windows.get(window).gate.looks_only() {
        return;
    }
    let departures = s.windows.get(window).departures;
    let Some(Dialog::BackupRestore(opened)) = &mut *s.windows.get_mut(window).dialog else {
        return;
    };
    let entry = opened.restore.entry.clone();
    opened.picker_problem = None;
    tx.open_folder(
        FileDialogOptions {
            title: "Choose the folder to restore into".into(),
            ..Default::default()
        },
        move |s: &mut App, result: rune::FileDialogResult, _tx| {
            use crate::ui::file_dialog::{Kind, answer};
            let result = answer(result, Kind::Folder, "backup: folder picker");
            if s.windows.has(window)
                && s.windows.get(window).departures == departures
                && let Some(Dialog::BackupRestore(opened)) = &mut *s.windows.get_mut(window).dialog
                && opened.restore.entry == entry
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

pub(crate) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let home = dirs::home_dir().map(|home| home.to_string_lossy().into_owned());
    let held = &s.data.backup;
    let writing = held
        .start
        .as_ref()
        .filter(|writing| writing.about == about(&opened.restore));
    let waiting = writing.is_some_and(|writing| writing.out);
    let refused = opened
        .picker_problem
        .map(str::to_owned)
        .or_else(|| writing.and_then(|writing| writing.failure.clone()));
    let mut head = Head::new(s, rules::dialog_title(&opened.name));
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
        .label(format!("Restore to {shown}"))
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
    .cursor(rune::Cursor::Pointer)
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
            text("Restore to")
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
        .children(refused.map(|words| {
            crate::ui::refusal_text(&words, !s.windows.get(s.id()).gate.looks_only(), |value| {
                text(value)
                    .font(TextStyle::new(13., REGULAR).lh(13. * LINE_HEIGHT))
                    .color(p.danger)
            })
            .key("backup-dialog-refused")
            .role("status")
            .w_full()
            .min_w(0.)
            .wrap()
        }));
    let hints: [Hint; 0] = [];
    let mut foot = Foot::new(hints);
    if waiting {
        foot.note = Some(rules::WAITING_FOR_CHECK.into());
    }
    foot.actions.push(
        foot_action(
            s,
            RESTORE,
            "Restore\u{2026}",
            if waiting {
                Weight::Preparing
            } else {
                Weight::Primary
            },
        )
        .bind(|button| {
            button
                .test_id("button:restore")
                .cursor(crate::ui::hand_if(!waiting))
                .focusable(true)
                .disabled(waiting)
                .tab_index(BODY_TAB)
                .press_on_return()
                .on_press(restore_pressed)
        }),
    );
    Frame {
        width: WIDTH,
        label: rules::dialog_title(&opened.name),
        ground: Ground::Flat(p.sheet),
        focus_surface: false,
        scroll: false,
        head,
        body: body.test_id("dialog-body"),
        foot,
    }
}
