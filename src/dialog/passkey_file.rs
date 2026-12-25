//! The dialog that makes a passkey file, opened from the Passkey file strip
//! on Sign-ins & keys. Its steps, and what each answer does, are core's
//! ([`alfonso_core::sign_ins::passkey_file`]); this file draws them and turns
//! each press into what it does:
//!
//! - Continue passes the input gate once, for the vault's prepare and then
//!   the one seal of that request with what the system's passkey window
//!   answers ([`crate::panes::sign_ins::recovery`] runs both calls and the
//!   window). Closing the dialog, or the window showing another page, ends
//!   that chain: nothing more is sent.
//! - Save… opens the system's save window and writes the file where the
//!   person picks. That is a write on this computer, not to a module, so it
//!   passes no gate; a window a script drives saves nothing.
//! - Show in folder shows the saved file in the system's file browser.

use std::path::PathBuf;

use alfonso_core::sign_ins::passkey_file::{self as rules, File, Step, words};
use alfonso_core::wire::recovery::passkey as wire;
use rune::{Cursor, El, FileDialogOptions, Tx, col, text};

use super::recovery_key::{WIDTH, allowed, button, notice, para};
use super::{BODY_TAB, Dialog, Foot, Frame, Ground, Head, Weight, foot_action};
use crate::panes::sign_ins::recovery::{self as page, Call, Purpose};
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::scale::{RADIUS_CARD, S2, S10, S12, S16, TEXT};

pub(crate) const CONTINUE: &str = "passkey-continue";
pub(crate) const SAVE: &str = "passkey-save";
pub(crate) const SHOW: &str = "passkey-show";
pub(crate) const DONE: &str = "passkey-done";
/// The box naming the file.
pub(crate) const FILE: &str = "passkey-file";
/// A step's line saying why no file was made, or why it wasn't saved.
pub(crate) const NOTICE: &str = "passkey-notice";

pub struct Opened {
    pub(crate) step: Step,
    pub(crate) check_line: Option<String>,
    /// The sealed file, from the vault's answer until the dialog closes.
    pub(crate) file: Option<Vec<u8>>,
    /// The page the window showed when Continue went. The chain Continue
    /// started ends if the window shows another before the passkey window
    /// answers.
    pub(crate) view: Option<String>,
    /// The number [`page::next_attempt`] gave the last press that sent or
    /// asked something (Continue, Save…). Only answers carrying it change
    /// the dialog: an answer for an earlier press, or for this window's
    /// dialog before it was closed and opened again, is not this one's.
    pub(crate) attempt: u64,
    /// The path and line left by a Show in folder press that failed.
    pub(crate) open_failure: crate::ui::open_failure::Slot,
}

/// Opens the dialog over the window `which` on its first step.
pub(crate) fn open(s: &mut App, which: impl Which) {
    open_on(s, which, Step::intro(), None);
}

/// Opens the dialog over the window `which` on `step`, holding `file`, as a
/// scene draws it.
pub(crate) fn open_on(s: &mut App, which: impl Which, step: Step, file: Option<Vec<u8>>) {
    s.open_dialog(
        which,
        Dialog::PasskeyFile(Box::new(Opened {
            step,
            check_line: None,
            file,
            view: None,
            attempt: 0,
            open_failure: Default::default(),
        })),
    );
}

/// The dialog in the window `window`, for an answer to change.
pub(crate) fn opened_mut(s: &mut App, window: WindowId) -> Option<&mut Opened> {
    match s.windows.get_mut(window).dialog.as_mut()? {
        Dialog::PasskeyFile(opened) => Some(opened),
        _ => None,
    }
}

/// Whether the dialog in `window` still waits on the press numbered
/// `attempt`.
fn current(s: &App, window: WindowId, attempt: u64) -> bool {
    s.windows.has(window)
        && matches!(
            s.windows.get(window).dialog.as_ref(),
            Some(Dialog::PasskeyFile(opened)) if opened.attempt == attempt
        )
}

fn step_in(s: &App, window: WindowId) -> Option<&Step> {
    match s.windows.get(window).dialog.as_ref()? {
        Dialog::PasskeyFile(opened) => Some(&opened.step),
        _ => None,
    }
}

/// The file's name, and how big it is and which passkey opens it.
fn file_box(s: &App, file: &File) -> El {
    named_file(
        s,
        FILE,
        &file.name,
        &words::file_line(file.size, &file.passkey),
    )
}

/// A file in a quiet box under `key`: its name, and a line under it saying
/// what it is.
pub(super) fn named_file(s: &App, key: &'static str, name: &str, line: &str) -> El {
    let p = &s.palette;
    col()
        .key(key)
        .w_full()
        .min_w(0.)
        .px(S12)
        .py(S10)
        .gap(S2)
        .radius(RADIUS_CARD)
        .fill(p.sheet_2)
        .child(text(name).font(TEXT).color(p.ink).w_full().min_w(0.).wrap())
        .child(
            text(line)
                .font(TEXT)
                .color(p.ink_3)
                .w_full()
                .min_w(0.)
                .wrap(),
        )
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let mut foot = Foot::new([]);
    let mut body = Vec::new();
    let notice_of = |line: &str| notice(s, line, false).key(NOTICE);
    let step = &opened.step;
    let title = match step {
        Step::Intro { .. } | Step::Passkey { .. } | Step::Checking { .. } => {
            body.extend(words::INTRO.map(|line| para(s, line)));
            if let Step::Intro { notice, .. } = step {
                body.extend(opened.check_line.as_deref().or(*notice).map(notice_of));
            }
            foot.cancel = true;
            foot.note = match step {
                Step::Passkey { .. } => Some(words::IN_PASSKEY_WINDOW.into()),
                Step::Checking { .. } => Some(words::CHECKING.into()),
                _ => None,
            };
            foot.actions.push(button(
                s,
                CONTINUE,
                words::CONTINUE,
                !step.busy() && page::check_ready(s, page::shown_now(s)),
                continue_pressed,
            ));
            words::DIALOG_TITLE
        }
        Step::Save {
            file,
            choosing,
            notice: line,
        } => {
            body.push(para(s, words::SAVE_BODY));
            body.push(file_box(s, file));
            body.extend(line.as_deref().map(notice_of));
            foot.cancel = true;
            foot.actions
                .push(button(s, SAVE, words::SAVE, !choosing, save_pressed));
            words::SAVE_TITLE
        }
        Step::Saved { file, folder, .. } => {
            body.push(para(s, &words::saved_in(folder)));
            body.push(file_box(s, file));
            body.push(para(s, words::RECOVER));
            if let Some(failure) = opened.open_failure.failure() {
                body.push(crate::ui::open_failure::draw(
                    s,
                    failure,
                    "passkey-open-failure",
                    BODY_TAB,
                ));
            }
            foot.actions.push(
                foot_action(s, SHOW, words::SHOW_IN_FOLDER, Weight::Plain).bind(|el| {
                    el.focusable(true)
                        .tab_index(BODY_TAB)
                        .press_on_return()
                        .cursor(Cursor::Pointer)
                        .on_press(show_pressed)
                }),
            );
            foot.actions
                .push(button(s, DONE, words::DONE, true, super::close));
            words::SAVED_TITLE
        }
    };
    Frame {
        width: WIDTH,
        label: title.into(),
        ground: Ground::Flat(s.palette.sheet),
        focus_surface: false,
        scroll: true,
        head: Head::new(s, title),
        body: col()
            .w_full()
            .min_w(0.)
            .padding(S16)
            .gap(S12)
            .children(body),
        foot,
    }
}

/// Continue: the vault prepares a request, the system's passkey window
/// makes the passkey, and the vault seals the file after this computer's
/// check. The gate lets the press through once for that whole chain.
fn continue_pressed(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if !page::check_ready(s, page::now(s)) {
        return;
    }
    let ready = matches!(
        step_in(s, window),
        Some(Step::Intro {
            preparing: false,
            ..
        })
    );
    if !allowed(s, CONTINUE, ready.then(rules::operation), tx) {
        return;
    }
    let view = s.view_of(window).id.clone();
    let attempt = page::next_attempt(s);
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    if !opened.step.continue_pressed() {
        return;
    }
    opened.check_line = None;
    opened.view = Some(view);
    opened.attempt = attempt;
    page::send(
        s,
        Call::Vault(wire::prepare_request()),
        Purpose::PasskeyPrepare(window, attempt),
        tx,
    );
    tx.instant();
}

/// Save…: the system's save window, offering the file's name. What the
/// person picks is written at once, if the dialog still waits on this press.
fn save_pressed(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if tx.key_repeat() || s.windows.get(window).gate.looks_only() {
        return;
    }
    let Some(name) = opened_mut(s, window).and_then(|opened| opened.step.save_pressed()) else {
        return;
    };
    let attempt = page::next_attempt(s);
    if let Some(opened) = opened_mut(s, window) {
        opened.attempt = attempt;
        if let Step::Save { notice, .. } = &mut opened.step {
            *notice = None;
        }
    }
    tx.save_file(
        FileDialogOptions {
            title: words::SAVE_TITLE.into(),
            file_name: Some(name),
            ..Default::default()
        },
        move |s: &mut App, answer, tx| {
            use crate::ui::file_dialog::{Kind, answer as picked};
            let answer = picked(answer, Kind::Save, "passkey file: save window");
            if !current(s, window, attempt) || s.windows.get(window).gate.looks_only() {
                return;
            }
            match answer {
                Ok(Some(path)) => write(s, window, path),
                not_chosen => {
                    if let Some(opened) = opened_mut(s, window) {
                        opened.step.save_cancelled();
                        if let Err(words) = not_chosen
                            && let Step::Save { notice, .. } = &mut opened.step
                        {
                            *notice = Some(words.into());
                        }
                    }
                }
            }
            tx.instant();
        },
    );
    tx.instant();
}

/// Writes the held file at `path`, the place the person picked.
fn write(s: &mut App, window: WindowId, path: PathBuf) {
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    let (Step::Save { choosing: true, .. }, Some(bytes)) = (&opened.step, &opened.file) else {
        return;
    };
    let home = dirs::home_dir().map(|home| home.to_string_lossy().into_owned());
    let folder = path
        .parent()
        .map(|folder| {
            rules::folder_words(
                &folder.to_string_lossy(),
                home.as_deref(),
                std::path::MAIN_SEPARATOR,
            )
        })
        .unwrap_or_default();
    // "Saved" is said once the disk has it: the person may pull the drive out
    // or move the only copy right after.
    let saved = std::fs::File::create(&path).and_then(|mut file| {
        std::io::Write::write_all(&mut file, bytes)?;
        file.sync_all()
    });
    let written = match saved {
        Ok(()) => true,
        Err(error) => {
            alfonso_core::log_line!("passkey file: the file couldn't be saved: {error}");
            false
        }
    };
    opened.step.written(path, folder, written);
}

/// Show in folder: the saved file in the system's file browser.
fn show_pressed(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if tx.key_repeat() {
        return;
    }
    let Some(Step::Saved { path, .. }) = step_in(s, window) else {
        return;
    };
    let path = path.clone();
    page::reveal(s, window, path);
}
