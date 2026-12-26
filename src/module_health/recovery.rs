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
use rune::{El, Icon, TextStyle, Tx, el, row, text};

use super::welcome::tile;
use super::whole::{self, NOTE_SIZE, Sheet, mark};
use crate::icons;
use crate::shown::Shown;
use crate::state::{App, InWindow};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{RADIUS_CONTROL, S8, S12};
use crate::ui::{REGULAR, icon, pressable};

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
#[cfg(test)]
const COLUMN: &str = "recovery-column";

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

pub(super) fn draw(s: &InWindow, state: &Recovery) -> El {
    let p = &s.palette;
    let page = trust::page(s, state);
    let glyph = match page {
        Page::Untrusted { .. } | Page::Approval { .. } => &icons::SHIELD_CHECK,
        Page::Installed | Page::Restarted => &icons::EXTERNAL_LINK,
        Page::Unchecked { .. } => &icons::TRIANGLE_ALERT,
    };
    let sheet = Sheet {
        command: (page.command()).map(|words| (words.to_owned(), command(s, words, copy))),
        note: page.build().map(|words| words.to_string()),
        buttons: page.button().map_or_else(Vec::new, |button| {
            vec![
                primary(s, state, button),
                whole::plain(p, CHECK_COMPUTER, DOCTOR, check_computer),
            ]
        }),
        first: page.button().map(|_| PRIMARY),
        ..Sheet::new(tile(p, glyph), page.heading(), page.line())
    };
    let said = s.data.trust.changes();
    let marks = match state {
        Recovery::Untrusted { .. } => vec![
            look_mark(*s.data.link_try),
            reopen::drawn_mark(*s.data.link_try, said),
            trust::spoken_mark(s, page.news()),
        ],
        Recovery::Installed => vec![reopen::drawn_mark(*s.data.link_try, said)],
        Recovery::Unchecked { .. } => Vec::new(),
    };
    whole::draw(s, RECOVERY, Some(sheet), marks, false)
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

/// The page's first button, which takes no press while a try is out.
fn primary(s: &App, state: &Recovery, button: Button) -> El {
    if *s.data.trying_link || button == Button::Waiting {
        return whole::busy(&s.palette, button.label(), PRIMARY);
    }
    let control = action::pointer_focus(
        &s.palette,
        button.label(),
        Weight::Primary,
        Size::Form,
        None,
        true,
    )
    .key(PRIMARY);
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
        s.press_doctor(CalledFrom::CommandList, None, None, tx);
    }
}
