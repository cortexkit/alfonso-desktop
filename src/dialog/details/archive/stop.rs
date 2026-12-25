use alfonso_core::gate::Press;
use alfonso_core::wire::archive::Turn;
use alfonso_core::wire::stop;
use rune::{Cursor, El, Key, Mods, Phase, PhysicalInput, Tx};

use super::{App, accepted, rules, visible};
use crate::dialog::stop_everything::Input;
use crate::dialog::{BODY_TAB, Weight, foot_action};
use crate::state::{InWindow, Which};

pub(crate) const STOP: &str = "details-archive-stop";

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Target {
    opening: String,
    cut: String,
    pub(crate) turn: Turn,
}

pub(crate) fn target(s: &App, which: impl Which) -> Option<Target> {
    let (opened, _) = visible(s, which)?;
    // A turn on a paired computer is never stopped from here.
    if s.data
        .archives
        .get(opened.agent())
        .is_some_and(|entry| entry.origin.is_some())
    {
        return None;
    }
    let held = accepted(s, opened.agent())?;
    let turn = held.progress.stop_turn()?;
    if s.data.stops.get(&turn.chat_key()).is_some_and(|stop| {
        stop.control(Some(&turn.run_id), false) != Some(stop::StopControl::Ready)
    }) {
        return None;
    }
    Some(Target {
        opening: opened.opening.clone(),
        cut: held.progress.cut_id.clone(),
        turn: turn.clone(),
    })
}

pub(super) fn button(s: &InWindow) -> El {
    let window = s.id();
    let label = if s.windows.get(window).holds.progress(STOP).is_some() {
        alfonso_core::panes::command_sheet::KEEP_HOLDING
    } else {
        rules::STOP_TURN
    };
    foot_action(s, STOP, label, Weight::PlainDanger)
        .bind(|el| {
            el.focusable(true)
                .tab_index(BODY_TAB)
                .keyboard_focus_only()
                .cursor(Cursor::Pointer)
                .help(stop::STOP_TOOLTIP)
                .on_drag(move |s: &mut App, drag, tx| match drag.phase {
                    Phase::Down => down(
                        s,
                        Input::Pointer,
                        Press::of_pointer(false, drag.clicks as usize),
                        tx,
                    ),
                    Phase::Up => release(s, Input::Pointer, tx),
                    Phase::Move => {}
                })
                .on_key(move |s: &mut App, ev, tx| {
                    let Some(input) = input(&ev.key) else {
                        return false;
                    };
                    if ev.mods == Mods::default() && !tx.key_repeat() {
                        let press = s.press_kind(STOP, tx);
                        down(s, input, press, tx);
                    }
                    true
                })
                .on_key_up(move |s: &mut App, ev, tx| {
                    let Some(input) = input(&ev.key) else {
                        return false;
                    };
                    release(s, input, tx);
                    true
                })
                .on_focus_change(move |s: &mut App, focused, tx| {
                    if !focused {
                        s.release_stop_everything(tx.window_key(), Input::Enter);
                        s.release_stop_everything(tx.window_key(), Input::Space);
                    }
                })
                .on_physical_input(move |s: &mut App, event, tx| {
                    if matches!(event, PhysicalInput::FocusLost) {
                        s.cancel_stop_everything(tx.window_key());
                    }
                    false
                })
        })
        .control
}

fn input(key: &Key) -> Option<Input> {
    match key {
        Key::Enter => Some(Input::Enter),
        Key::Text(text) if text == " " => Some(Input::Space),
        _ => None,
    }
}

fn down(s: &mut App, input: Input, press: Press, tx: &mut Tx) {
    if let Some(target) = target(s, tx.window_key()) {
        s.begin_archive_stop(target, input, press, tx);
    }
}

fn release(s: &mut App, input: Input, tx: &mut Tx) {
    if s.release_stop_everything(tx.window_key(), input) {
        tx.instant();
    }
}
