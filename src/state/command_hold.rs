//! The window's one hold, while the command sheet owns it.

use alfonso_core::gate::{Operation, Press};
use alfonso_core::panes::command_sheet::HOLD;
use rune::Tx;

use super::{App, HeldFor, Holding, TICK, Which};
use crate::dialog::{SURFACE, command_sheet};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Input {
    Pointer,
    Enter,
    Space,
}

pub(super) struct CommandHold {
    input: Input,
    pub(super) operation: Operation,
    pub(super) deadline: f64,
    /// The clock of the frame that first saw the deadline: the hold acts
    /// only in a later frame.
    pub(super) deadline_seen_at: Option<f64>,
}

impl CommandHold {
    pub(super) fn still_held(&self, s: &App, tx: &Tx) -> bool {
        *s.windows.get(tx.window_key()).window_active
            && tx.window_visible()
            && (self.input == Input::Pointer || tx.focused() == Some(SURFACE))
            && command_sheet::hold_operation(s, tx.window_key()).as_ref() == Some(&self.operation)
    }
}

impl App {
    pub(crate) fn begin_command_hold(
        &mut self,
        operation: Operation,
        input: Input,
        press: Press,
        tx: &mut Tx,
    ) {
        if press == Press::Refused
            || !*self.windows.get(tx.window_key()).window_active
            || !tx.window_visible()
        {
            return;
        }
        let now = crate::gate::now(self);
        let window = self.windows.get_mut(tx.window_key());
        let Some(number) = window.holds.start(
            command_sheet::RUN,
            operation.clone(),
            press,
            HOLD,
            &mut window.gate,
            now,
        ) else {
            return;
        };
        #[cfg(test)]
        crate::gate::passed(operation.clone());
        let next = tx.clock() + TICK.as_secs_f64();
        if input == Input::Pointer {
            // Keep Escape on the sheet even if the pointer came from a setting.
            crate::ui::focus(tx, SURFACE);
        }
        *self.windows.get_mut(tx.window_key()).holding = Some(Holding {
            number,
            next,
            action: HeldFor::Command(CommandHold {
                input,
                operation,
                deadline: tx.clock() + HOLD.as_secs_f64(),
                deadline_seen_at: None,
            }),
        });
        tx.wake_at(next);
        tx.instant();
    }

    pub(crate) fn cancel_command_hold(&mut self, which: impl Which) {
        if matches!(
            self.windows
                .get(which)
                .holding
                .as_ref()
                .map(|held| &held.action),
            Some(HeldFor::Command(_))
        ) {
            self.windows.get_mut(which).holds.let_go();
            *self.windows.get_mut(which).holding = None;
        }
    }

    pub(crate) fn release_command_hold(&mut self, which: impl Which, input: Input) -> bool {
        if matches!(self.windows.get(which).holding.as_ref().map(|held| &held.action), Some(HeldFor::Command(hold)) if hold.input == input)
        {
            self.cancel_command_hold(which);
            return true;
        }
        false
    }
}
