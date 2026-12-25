//! Stop on a running command, on its Shells row and in the call dialog's
//! head: the control, drawn as the chat's Stop, its hold by pointer or key,
//! and a screen reader's two activations. Only a hold that runs its whole
//! course sends the stop, once, through the input gate; the rules and words
//! are in [`alfonso_core::panes::shells`].

use alfonso_core::gate::Press;
use alfonso_core::panes::shells::{self as rules, Activation};
use alfonso_core::wire::shells::Row;
use alfonso_core::wire::stop::StopControl;
use rune::{Cursor, El, Key, Mods, Phase, PhysicalInput, Tx};

use crate::dialog::Dialog;
use crate::palette::Palette;
use crate::shown::Shown;
use crate::state::{App, Which};
use crate::views::Component;

/// The command a Stop stops, and where that Stop stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    /// The Alfonso whose command list holds the command's row.
    pub(crate) agent: String,
    pub(crate) task: String,
    /// In the call dialog's head, rather than on a Shells row.
    pub(crate) in_dialog: bool,
}

impl Target {
    /// Whether the command can still be stopped from where its Stop stands
    /// in window `which`: pane `pane` shows Shells, or the call dialog open
    /// there follows this command, and the command list shows it running
    /// with no stop of it on its way.
    pub(crate) fn offered(&self, s: &App, which: impl Which, pane: u64) -> bool {
        let shown = if self.in_dialog {
            dialog_target(s, which).is_some_and(|open| open.task == self.task)
        } else {
            s.shown_panes(which).contains(&(pane, Component::Shells))
        };
        shown
            && row(s, &self.agent, &self.task)
                .is_some_and(|row| Shown::peek(&s.data.shells).stops().offered(row))
    }
}

/// The command's row, as its Alfonso's command list holds it.
fn row<'a>(s: &'a App, agent: &str, task: &str) -> Option<&'a Row> {
    Shown::peek(&s.data.shells)
        .of(agent)?
        .listed()
        .rows()
        .iter()
        .find(|row| row.task_id == task)
}

/// The command the call dialog open in window `which` follows, while it
/// holds the command's row.
pub(crate) fn dialog_target(s: &App, which: impl Which) -> Option<Target> {
    let Some(Dialog::Call(opened)) = Shown::peek(&s.windows.get(which).dialog) else {
        return None;
    };
    let following = opened.reads.shell.as_ref()?;
    Some(Target {
        agent: following.follows()?.to_owned(),
        task: opened.reads.live_shell()?.row.task_id.clone(),
        in_dialog: true,
    })
}

/// How a command's Stop is drawn.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Look {
    pub(crate) control: StopControl,
    /// How far a hold on it has come, while one runs.
    pub(crate) progress: Option<f32>,
    /// A screen reader activated it once, and the next activation stops.
    pub(crate) ready: bool,
}

impl Look {
    /// The look of `task`'s Stop in the window `s` draws, with `control`
    /// what the command's row says of it.
    pub(crate) fn of(s: &crate::state::InWindow, task: &str, control: StopControl) -> Self {
        Self {
            control,
            progress: s
                .window()
                .holds
                .progress(&rules::stop_hold_key(task))
                .or_else(|| s.window().panes.shells.preview_hold(task)),
            ready: s.window().panes.shells.ready().is(task),
        }
    }
}

/// How the control answers the keyboard of its own: only the call dialog's
/// Stop takes the keyboard, and is held with Return or Space. A row's Stop
/// is held with the pane's key instead.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Keys {
    None,
    ReturnOrSpace,
}

/// Stop, a square on a grey disc `size` points across, keyed `key`, as the
/// chat's message box draws it. `pane` is the Shells pane it stands in.
pub(crate) fn control(
    p: &Palette,
    key: &str,
    size: f32,
    target: &Target,
    look: &Look,
    pane: u64,
    keys: Keys,
) -> El {
    let ready = look.control.accepts_press();
    let disc = crate::ui::hold_disc(
        p,
        key,
        size,
        look.progress,
        if ready { p.ink_2 } else { p.ink_4 },
    )
    .role("button")
    .label(if look.ready && ready {
        rules::STOP_READY
    } else {
        look.control.label()
    })
    .help(rules::STOP_TOOLTIP);
    if !ready {
        return disc.disabled(true);
    }
    let pressed = target.clone();
    let held = target.clone();
    let button = key.to_owned();
    let disc = disc
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            // Rune runs this for a pointer's press too, which the hold
            // below handles; only a screen reader's activation counts here.
            if tx.assistive_press() {
                activate(s, pane, &pressed, tx);
            } else {
                tx.live_only();
            }
        })
        .on_drag(move |s: &mut App, drag, tx| match drag.phase {
            Phase::Down => s.begin_shell_stop(
                pane,
                held.clone(),
                None,
                button.clone(),
                Press::of_pointer(false, drag.clicks as usize),
                tx,
            ),
            Phase::Up => {
                s.release_shell_stop(None, tx);
            }
            Phase::Move => {}
        });
    match keys {
        Keys::None => disc,
        Keys::ReturnOrSpace => {
            let held = target.clone();
            let button = key.to_owned();
            disc.focusable(true)
                .on_key(move |s: &mut App, ev, tx| {
                    let Some(input) = held_input(&ev.key) else {
                        return false;
                    };
                    if ev.mods == Mods::default() && !tx.key_repeat() {
                        let press = s.key_press(tx);
                        s.begin_shell_stop(
                            pane,
                            held.clone(),
                            Some(input.to_owned()),
                            button.clone(),
                            press,
                            tx,
                        );
                    }
                    true
                })
                .on_key_up(|s: &mut App, ev, tx| {
                    held_input(&ev.key).is_some_and(|input| s.release_shell_stop(Some(input), tx))
                })
                .on_physical_input(|s: &mut App, input, tx| {
                    if matches!(input, PhysicalInput::FocusLost) {
                        s.reset_focus_lost(tx);
                    }
                    false
                })
        }
    }
}

/// The keys that hold the dialog's Stop while it has the keyboard.
fn held_input(key: &Key) -> Option<&'static str> {
    match key {
        Key::Enter => Some("Enter"),
        Key::Text(text) if text == " " => Some("Space"),
        _ => None,
    }
}

/// A screen reader activated `target`'s Stop, standing in pane `pane`: the
/// first activation readies it, and at the second the computer asks the
/// person. The one after their answer sends the stop. A screen reader's custom action on the row comes
/// here too, as only assistive technology sends one.
pub(crate) fn activate(s: &mut App, pane: u64, target: &Target, tx: &mut Tx) {
    if s.windows.get(tx.window_key()).holds.is_holding() {
        tx.live_only();
        return;
    }
    let offered = target.offered(s, tx.window_key(), pane);
    crate::source::screen_reader::settle(s, tx.window_key());
    let now = crate::gate::now(s);
    let window = s.windows.get_mut(tx.window_key());
    let activation =
        window
            .panes
            .shells
            .ready_mut()
            .activate(&target.task, offered, &mut window.gate, now);
    match activation {
        Activation::Ignored => tx.live_only(),
        Activation::Ready => tx.instant(),
        Activation::Submit => {
            #[cfg(test)]
            crate::gate::passed(rules::stop_operation(&target.task));
            crate::source::shells::stop(s, &target.agent, &target.task);
        }
    }
}

/// The pane's key for Stop came up: the hold it started ends, and stops
/// nothing unless it had run its course.
pub(crate) fn release_key(s: &mut App, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
    matches!(&ev.key, Key::Text(letter) if letter == rules::STOP_KEY)
        && s.release_shell_stop(Some(rules::STOP_KEY), tx)
}

/// Stop in the call dialog's head for `agent`'s command `row`: whom it
/// stops, and the row's words, which say how Stop shows there and what
/// line goes under the head.
pub(crate) fn in_dialog(
    s: &crate::state::InWindow,
    agent: &str,
    row: &Row,
) -> (Target, rules::Line) {
    let target = Target {
        agent: agent.to_owned(),
        task: row.task_id.clone(),
        in_dialog: true,
    };
    let asked = s.data.shells.stops().of(&row.task_id);
    let line = rules::line(row, s.fleet_model().now, None, asked);
    (target, line)
}
