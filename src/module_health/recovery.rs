//! The page that stands in place of the whole window when Subconscious
//! answers but doesn't recognise this copy of Alfonso. Which copies get it,
//! its words, its button and the command it shows are core's
//! ([`alfonso_core::wire::recognition`]); this file draws them and passes the
//! presses on. What the window showed before stays as it was behind the page,
//! undrawn, and comes back once a later try opens the workspace.

use std::path::Path;
use std::sync::OnceLock;

use alfonso_core::panes::doctor::CalledFrom;
use alfonso_core::wire::Link;
use alfonso_core::wire::recognition::{
    Button, CHECK_COMPUTER, COPY_COMMAND, FileIdentity, Page, Recovery, RunningProgram,
};
use rune::{Cx, El, Icon, TextStyle, Tx, col, el, row, text};

use super::welcome::{REASON_SIZE, centered, drag_bar, tile};
use crate::dialog::Dialog;
use crate::icons;
use crate::shown::Shown;
use crate::state::{App, InWindow};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{RADIUS_CONTROL, S8, S12, S16, S24};
use crate::ui::{REGULAR, SEMIBOLD, icon, pressable};

pub(crate) mod reopen;
pub(crate) mod restarted;
#[cfg(test)]
pub(crate) mod tests;
mod trust;

pub(crate) const RECOVERY: &str = "recovery";
/// Check again, Open Alfonso again or Trust this build.
pub(crate) const PRIMARY: &str = "recovery-primary";
pub(crate) const DOCTOR: &str = "recovery-check-computer";
pub(crate) const COPY: &str = "recovery-copy";
/// The box the command stands in.
pub(crate) const COMMAND: &str = "recovery-command";
const COLUMN: &str = "recovery-column";

const TITLE_SIZE: f32 = 24.;
const NOTE_SIZE: f32 = 13.;
/// The most the page's parts take across, their inset included.
const WIDTH: f32 = 540.;
const COPY_SIDE: f32 = 34.;

static PROGRAM: OnceLock<Option<RunningProgram>> = OnceLock::new();

/// Notes which file this process runs, for the command that trusts it. `main`
/// calls it at its start, after only the Linux guard against another process
/// attaching: a build put in this one's place later must not pass for the one
/// that is running.
pub(crate) fn remember_program() {
    PROGRAM.get_or_init(RunningProgram::remember);
}

/// The command that trusts the running build, for every window's page.
pub(crate) struct TrustCommand {
    program: Option<RunningProgram>,
    /// How the program's file is looked at, so a test can replace it.
    look: fn(&Path) -> Option<FileIdentity>,
    /// The command as the last look allowed it, which the page draws.
    shown: Option<String>,
    /// What a screen reader was last told of the attempt to have this build
    /// trusted ([`trust::spoken_mark`]).
    said: u64,
}

impl Default for TrustCommand {
    fn default() -> Self {
        Self::of(PROGRAM.get().cloned().flatten(), FileIdentity::of)
    }
}

impl TrustCommand {
    pub(super) fn of(
        program: Option<RunningProgram>,
        look: fn(&Path) -> Option<FileIdentity>,
    ) -> Self {
        Self {
            program,
            look,
            shown: None,
            said: 0,
        }
    }
}

/// Looks at the program's file again and keeps the command only while it is
/// still the file this process started from. It reads the disk, so no draw
/// calls it: it runs as the page comes up, after each try, and on Copy.
fn look_again(s: &mut App) -> bool {
    let held = Shown::peek(&s.trust_command);
    let now = held
        .program
        .as_ref()
        .and_then(|program| program.trust_command_by(held.look));
    let changed = held.shown != now;
    if changed {
        s.trust_command.shown = now;
    }
    changed
}

/// Why the page stands in place of the workspace, when it does. It doesn't
/// while this copy is about to open itself again ([`restarted`]).
pub(crate) fn shows(s: &App) -> Option<&Recovery> {
    match &*s.data.link {
        Link::Recovery(state) if !restarted::stands(s) => Some(state),
        _ => None,
    }
}

/// Whether the page hides the dialog open in the window `tx` runs in, so that
/// dialog holds no keyboard. The doctor draws over the page. Setup can stand
/// in front of it as the whole window or be hidden as a sheet, and has the
/// keyboard only in front.
pub(crate) fn hides_dialog(s: &App, tx: &Tx) -> bool {
    shows(s).is_some()
        && match &*s.windows.get(tx.window_key()).dialog {
            None | Some(Dialog::Doctor(_)) => false,
            Some(Dialog::Setup(_)) => tx.focus_within(RECOVERY),
            Some(_) => true,
        }
}

/// The page. Its rows are keyed, so the keyboard stays on a control when a
/// part above it comes or goes. The doctor is the only dialog drawn over it,
/// into `layer`: any other belongs to the workspace, and waits with it, also
/// under the doctor.
pub(super) fn draw(s: &InWindow, cx: &mut Cx<App>, state: &Recovery, layer: &mut Vec<El>) -> El {
    let doctor = matches!(&*s.window().dialog, Some(Dialog::Doctor(_)));
    if doctor {
        crate::dialog::draw_alone(s, cx, layer);
    }
    let p = &s.palette;
    let page = trust::page(s, state);
    let glyph = match page {
        Page::Untrusted { .. } | Page::Approval { .. } => &icons::SHIELD_CHECK,
        Page::Installed | Page::Restarted => &icons::EXTERNAL_LINK,
        Page::Unchecked { .. } => &icons::TRIANGLE_ALERT,
    };
    let column = col()
        .key(COLUMN)
        .w_full()
        .max_w(WIDTH)
        .px(S24)
        .items_center()
        .gap(S16)
        .child(tile(p, glyph))
        .child(
            centered(page.heading(), TITLE_SIZE, SEMIBOLD, p.ink)
                .role("heading")
                .label(page.heading()),
        )
        .child(centered(page.line(), REASON_SIZE, REGULAR, p.ink_2))
        .children(page.command().map(|words| command(s, words, copy)))
        .children(
            page.build()
                .map(|words| centered(words, NOTE_SIZE, REGULAR, p.ink_3)),
        )
        .children(page.button().map(|button| {
            row()
                .key("recovery-buttons")
                .gap(S8)
                .center_y()
                .child(primary(s, state, button))
                .child(pressable(
                    action::pointer_focus(p, CHECK_COMPUTER, Weight::Plain, Size::Form, None, true)
                        .key(DOCTOR),
                    check_computer,
                ))
        }));
    let said = s.data.trust.changes();
    col()
        .key(RECOVERY)
        .w_full()
        .h_full()
        .center()
        .fill(p.paper)
        .child(drag_bar("recovery-bar"))
        // The page is up in this window. The poll that took the answer has
        // dropped what was pressed before; a press that came in with that
        // answer reached the workspace after the poll, and one in setup kept
        // what it allowed for as long as setup stood in front.
        .child(
            mark("recovery-workspace".into()).on_mount(|s: &mut App, tx: &mut Tx| {
                let window = s.windows.id_of(tx.window_key());
                crate::gate::workspace_hidden(s, window);
            }),
        )
        .children(match state {
            Recovery::Untrusted { .. } => vec![
                look_mark(*s.data.link_try),
                reopen::drawn_mark(*s.data.link_try, said),
                trust::spoken_mark(s, page.news()),
            ],
            Recovery::Installed => vec![reopen::drawn_mark(*s.data.link_try, said)],
            Recovery::Unchecked { .. } => Vec::new(),
        })
        // It leaves while the doctor is open, or while the page has no button,
        // so it comes back, and the keyboard with it, when that is over.
        .children((!doctor && page.button().is_some()).then(|| {
            mark("recovery-keyboard".into()).on_mount(|_: &mut App, tx: &mut Tx| {
                crate::ui::focus_when_shown(tx, PRIMARY);
            })
        }))
        .child(column)
}

/// An element that takes no room and is there for what it does as it mounts.
fn mark(key: String) -> El {
    el().key(key).absolute(0., 0.).size(0., 0.).a11y_hidden()
}

/// Looks for the command as the page comes up and after each try. A mount
/// runs outside the draw but before the frame shows, so the page never shows
/// first without the command and then with it. The key names the try whose
/// answer the page draws, so each answer looks once.
fn look_mark(shown_try: Option<u64>) -> El {
    mark(format!("recovery-look-{shown_try:?}")).on_mount(|s: &mut App, tx: &mut Tx| {
        if !look_again(s) {
            tx.live_only();
        }
    })
}

/// The command in its box, whole on as many lines as it needs, and Copy, which
/// runs `copy`.
pub(super) fn command(s: &App, words: &str, copy: fn(&mut App, &mut Tx)) -> El {
    let p = &s.palette;
    row()
        .key("recovery-command-row")
        .w_full()
        .justify_center()
        .center_y()
        .gap(S8)
        .child(
            el().key(COMMAND)
                .min_w(0.)
                .shrink()
                .px(S12)
                .py(S8)
                .radius(RADIUS_CONTROL)
                .fill(p.sheet)
                .border(1., p.rule)
                .border_layout()
                .child(
                    text(words.to_owned())
                        .font(TextStyle::new(NOTE_SIZE, REGULAR).mono().lh(19.))
                        .color(p.ink)
                        .min_w(0.)
                        .shrink()
                        .wrap_anywhere(),
                ),
        )
        .child(pressable(copy_button(s, &icons::COPY), copy))
}

fn copy_button(s: &App, glyph: &'static Icon) -> El {
    let p = &s.palette;
    row()
        .key(COPY)
        .role("button")
        .label(COPY_COMMAND)
        .focusable(true)
        .size(COPY_SIDE, COPY_SIDE)
        .radius(RADIUS_CONTROL)
        .center()
        .fill(p.sheet)
        .hover(p.sheet_2)
        .border(1., p.rule)
        .border_layout()
        .child(icon(glyph, 15., p.ink_2).a11y_hidden())
}

/// The page's first button. While a try is out it takes no press, but it
/// keeps the keyboard, so Return works on it again once the try has ended.
/// Rune takes the keyboard off a disabled control, so this one is only said
/// to be unavailable.
fn primary(s: &App, state: &Recovery, button: Button) -> El {
    let ready = !*s.data.trying_link && button != Button::Waiting;
    let control = action::pointer_focus(
        &s.palette,
        button.label(),
        Weight::Primary,
        Size::Form,
        None,
        ready,
    )
    .key(PRIMARY);
    if !ready {
        return control.disabled(false).focusable(true).aria_disabled(true);
    }
    match (button, state) {
        (Button::CheckAgain, _) => pressable(control, check_again),
        (Button::OpenAgain, _) => reopen::button(control, *s.data.link_try),
        (Button::Trust, Recovery::Untrusted { cdhash, .. }) => {
            trust::button(control, *s.data.link_try, cdhash.clone())
        }
        (Button::Trust | Button::Waiting, _) => control,
    }
}

fn check_again(s: &mut App, tx: &mut Tx) {
    if shows(s).is_some() {
        #[cfg(test)]
        tests::pressed(Button::CheckAgain);
        let trying = *s.data.trying_link;
        super::connect_now(s, tx.window_key());
        // Only a check this press started is the person's own.
        if !trying && *s.data.trying_link {
            Shown::quiet(&mut s.data.trust).check_again();
        }
    }
}

/// Copies the command as core gave it, without the line breaks of its
/// layout, and only while it still trusts the build that is running.
fn copy(s: &mut App, tx: &mut Tx) {
    look_again(s);
    if matches!(shows(s), Some(Recovery::Untrusted { .. }))
        && let Some(command) = Shown::peek(&s.trust_command).shown.clone()
    {
        crate::panes::document::copy_text(s, command, tx);
    }
}

/// Opens the doctor as the command list does: its line about where it was
/// called from has no words for this page.
fn check_computer(s: &mut App, tx: &mut Tx) {
    if shows(s).is_some() && !reopen::leaving(s) {
        s.open_doctor(tx.window_key(), CalledFrom::CommandList, None, None);
    }
}
