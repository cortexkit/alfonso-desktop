//! Pointer and keyboard holds that must stay on the same visible control.
//! The actions share the window's deadline and release handling, but each
//! checks that its own target is still the one the person pressed.

use std::time::Duration;

use alfonso_core::gate::{Operation, Press};
use alfonso_core::panes::computers::actions::AccessChange;
use alfonso_core::wire::remote_pairing::Write;
use alfonso_core::wire::saved_reset::{HOLD, Target};
use rune::Tx;

use super::{App, HeldFor, Holding, TICK};
use crate::dialog::usage_account;
use crate::panes::computers::Access;
use crate::views::Component;

pub(super) enum Action {
    Reset(Target),
    DeleteArchive(String),
    Computer {
        access: Access,
        write: Write,
    },
    LeaveAccount(crate::panes::computers::desktop::Leaving),
    /// The hold that sends the request to delete the account.
    DeleteAccount,
    ShellStop(crate::panes::shells::stop::Target),
    FolderCancel(crate::panes::projects::FolderCancel),
}

impl Action {
    /// Whether the hold's control stands in a dialog, so an open dialog
    /// doesn't end the hold, and the keyboard stays where it is after it.
    fn in_dialog(&self) -> bool {
        match self {
            Action::Reset(_) => true,
            Action::ShellStop(target) => target.in_dialog,
            _ => false,
        }
    }
}

struct Start {
    action: Action,
    key: String,
    button: String,
    operation: Operation,
    length: Duration,
}

pub(super) struct PhysicalHold {
    pub(super) action: Action,
    pub(super) deadline: f64,
    /// The clock of the frame that first saw the deadline: the hold acts
    /// only in a later frame.
    pub(super) deadline_seen_at: Option<f64>,
    pane: u64,
    view: String,
    button: String,
    by_key: Option<String>,
    /// The clock of the frame in which a key hold asked for the keyboard.
    /// Rune gives it at the end of that frame, so only until then is a
    /// button without the keyboard not a reason to let go.
    focus_requested_at: f64,
    placed: Option<[f32; 4]>,
}

pub(super) struct FocusReturn {
    pane: u64,
    button: String,
}

impl FocusReturn {
    pub(super) fn apply(self, tx: &mut Tx) {
        if tx.focused() == Some(&self.button) {
            crate::ui::focus(tx, crate::holder::pane_key(self.pane));
        }
    }
}

impl PhysicalHold {
    pub(super) fn still_held(&self, s: &App, tx: &Tx) -> bool {
        *s.windows.get(tx.window_key()).window_active
            && tx.window_visible()
            && !s.windows.get(tx.window_key()).gate.looks_only()
            && *s.windows.get(tx.window_key()).placed == self.placed
            && (self.action.in_dialog() || s.windows.get(tx.window_key()).dialog.is_none())
            && s.windows.get(tx.window_key()).menu.is_none()
            && s.view_of(tx.window_key()).id == self.view
            && match &self.action {
                Action::Reset(target) => {
                    s.shown_panes(tx.window_key()).contains(&(self.pane, Component::Quotas))
                        && usage_account::visible(s, tx.window_key(),  self.pane, target)
                }
                Action::DeleteArchive(file) => {
                    s.shown_panes(tx.window_key()).contains(&(self.pane, Component::Fleet))
                        && crate::panes::fleet::archived::delete_hold(s, tx.window_key(), self.pane, file)
                            .is_some()
                }
                Action::Computer { access, write } => {
                    s.shown_panes(tx.window_key()).contains(&(self.pane, Component::Computers))
                        && access.still_holding(s, tx.window_key(), self.pane, write)
                }
                Action::LeaveAccount(stage) => {
                    s.shown_panes(tx.window_key()).contains(&(self.pane, Component::Computers))
                        && crate::panes::computers::desktop::leaving(s) == Some(*stage)
                }
                Action::DeleteAccount => {
                    s.shown_panes(tx.window_key()).contains(&(self.pane, Component::Computers))
                        && crate::panes::computers::desktop::deletion::holding(s)
                }
                Action::ShellStop(target) => target.offered(s, tx.window_key(), self.pane),
                Action::FolderCancel(target) => target.offered(s, tx.window_key(), self.pane),
            }
            // A key hold needs its button to hold the keyboard. The one
            // exception is the frame that asked for it (see
            // `focus_requested_at`).
            && (self.by_key.is_none()
                || tx.focused() == Some(&self.button)
                || (!matches!(self.action, Action::Reset(_)) && tx.clock() == self.focus_requested_at))
    }

    pub(super) fn return_focus(&self, tx: &mut Tx) {
        // Reset holds start inside the dialog on the focused button, not
        // from a shortcut in a pane. Closing the dialog restores its row.
        if !self.action.in_dialog() && self.by_key.is_some() && tx.focused() == Some(&self.button) {
            crate::ui::focus(tx, crate::holder::pane_key(self.pane));
        }
    }

    fn focus_return(&self) -> Option<FocusReturn> {
        if self.action.in_dialog() {
            return None;
        }
        self.by_key.as_ref().map(|_| FocusReturn {
            pane: self.pane,
            button: self.button.clone(),
        })
    }
}

impl App {
    /// A hold begun in any window before a refresh does not count as a new
    /// press after the refresh, even if its deadline hasn't arrived yet.
    pub(crate) fn drop_reset_holds(&mut self, target: &Target) {
        let operation = target.operation();
        let now = crate::gate::now(self);
        for window in self.windows.iter_mut() {
            if window.holding.as_ref().is_some_and(|holding| {
                matches!(&holding.action, HeldFor::Physical(hold)
                    if matches!(&hold.action, Action::Reset(held) if held == target))
            }) {
                if window.gate.authorized(&operation, now) {
                    let _ = window.gate.consume(&operation, now);
                }
                window.holds.let_go();
                *window.holding = None;
            }
        }
        if self.panes.quotas.confirmation.ready(target, now) {
            self.panes.quotas.clear_confirmation();
        }
    }

    pub(crate) fn begin_archive_delete(
        &mut self,
        pane: u64,
        file: &str,
        by_key: Option<String>,
        press: Press,
        tx: &mut Tx,
    ) {
        use crate::panes::fleet::archived;
        let Some(length) = archived::delete_hold(self, tx.window_key(), pane, file) else {
            return;
        };
        let button = archived::delete_key(pane, file);
        self.begin_physical_hold(
            pane,
            Start {
                action: Action::DeleteArchive(file.into()),
                key: button.clone(),
                button,
                operation: alfonso_core::wire::archive::delete_operation(file),
                length,
            },
            by_key,
            press,
            tx,
        );
    }

    pub(crate) fn release_archive_delete(&mut self, key: Option<&str>, tx: &mut Tx) -> bool {
        if self.windows.get(tx.window_key()).holding.as_ref().is_some_and(|holding| {
            matches!(&holding.action, HeldFor::Physical(hold) if matches!(hold.action, Action::DeleteArchive(_)) && hold.by_key.as_deref() == key)
        }) {
            return self.cancel_physical_hold(tx);
        }
        false
    }

    pub(crate) fn begin_reset_hold(
        &mut self,
        pane: u64,
        target: &Target,
        by_key: bool,
        press: Press,
        tx: &mut Tx,
    ) {
        let attempts = &self.data.saved_resets;
        if attempts.account_busy(target)
            || !usage_account::visible(self, tx.window_key(), pane, target)
        {
            return;
        }
        let button = usage_account::reset_key(pane, target);
        if by_key && tx.focused() != Some(&button) {
            return;
        }
        self.begin_physical_hold(
            pane,
            Start {
                action: Action::Reset(target.clone()),
                key: target.hold_key(),
                button,
                operation: target.operation(),
                length: HOLD,
            },
            by_key.then(String::new),
            press,
            tx,
        );
    }

    pub(crate) fn begin_computer_hold(
        &mut self,
        pane: u64,
        access: Access,
        change: AccessChange,
        by_key: Option<String>,
        press: Press,
        tx: &mut Tx,
    ) {
        let AccessChange {
            operation,
            write,
            hold,
        } = change;
        let Some(hold) = hold else { return };
        let button = access.button(pane);
        self.begin_physical_hold(
            pane,
            Start {
                action: Action::Computer { access, write },
                key: hold.key,
                button,
                operation,
                length: hold.length,
            },
            by_key,
            press,
            tx,
        );
    }

    fn begin_physical_hold(
        &mut self,
        pane: u64,
        start: Start,
        by_key: Option<String>,
        press: Press,
        tx: &mut Tx,
    ) {
        if press == Press::Refused
            || !*self.windows.get(tx.window_key()).window_active
            || !tx.window_visible()
        {
            return;
        }
        #[cfg(test)]
        let passed = start.operation.clone();
        let now = crate::gate::now(self);
        let window = self.windows.get_mut(tx.window_key());
        let Some(number) = window.holds.start(
            &start.key,
            start.operation,
            press,
            start.length,
            &mut window.gate,
            now,
        ) else {
            return;
        };
        #[cfg(test)]
        crate::gate::passed(passed);
        *self.windows.get_mut(tx.window_key()).reset_focus_return = None;
        if by_key.is_some() && !matches!(start.action, Action::Reset(_)) {
            // Rune sends physical focus loss only to the element holding the keys.
            crate::ui::focus(tx, &start.button);
        }
        let next = tx.clock() + TICK.as_secs_f64();
        *self.windows.get_mut(tx.window_key()).holding = Some(Holding {
            number,
            next,
            action: HeldFor::Physical(PhysicalHold {
                action: start.action,
                deadline: tx.clock() + start.length.as_secs_f64(),
                deadline_seen_at: None,
                pane,
                view: self.view_of(tx.window_key()).id.clone(),
                button: start.button,
                by_key,
                focus_requested_at: tx.clock(),
                placed: *self.windows.get(tx.window_key()).placed,
            }),
        });
        tx.wake_at(next);
        tx.instant();
    }

    /// Starts the hold on Stop for `target`'s command, from pane `pane`'s
    /// row or the call dialog's head, while the command can be stopped.
    /// `button` is what holds the keyboard during a key's hold: the pane for
    /// its key, the dialog's Stop for Return or Space on it.
    pub(crate) fn begin_shell_stop(
        &mut self,
        pane: u64,
        target: crate::panes::shells::stop::Target,
        by_key: Option<String>,
        button: String,
        press: Press,
        tx: &mut Tx,
    ) {
        use alfonso_core::panes::shells as rules;
        if !target.offered(self, tx.window_key(), pane) {
            return;
        }
        let start = Start {
            key: rules::stop_hold_key(&target.task),
            operation: rules::stop_operation(&target.task),
            action: Action::ShellStop(target),
            button,
            length: alfonso_core::wire::stop::STOP_HOLD,
        };
        self.begin_physical_hold(pane, start, by_key, press, tx);
    }

    /// Lets go of the hold on a command's Stop when the input holding it,
    /// the key `key` or the pointer for none, was released.
    pub(crate) fn release_shell_stop(&mut self, key: Option<&str>, tx: &mut Tx) -> bool {
        if self.windows.get(tx.window_key()).holding.as_ref().is_some_and(|holding| {
            matches!(&holding.action, HeldFor::Physical(hold) if matches!(hold.action, Action::ShellStop(_)) && hold.by_key.as_deref() == key)
        }) {
            return self.cancel_physical_hold(tx);
        }
        false
    }

    /// Cancel belongs to the job and computer shown at the start of the hold.
    /// Once the cloned repository is being registered as a project, the
    /// person can no longer cancel the job, even if the hold began earlier.
    pub(crate) fn begin_folder_cancel(
        &mut self,
        pane: u64,
        target: crate::panes::projects::FolderCancel,
        by_key: Option<String>,
        press: Press,
        tx: &mut Tx,
    ) {
        if !target.offered(self, tx.window_key(), pane) {
            return;
        }
        let start = Start {
            key: target.hold_key(),
            operation: target.operation(),
            button: target.button(pane),
            action: Action::FolderCancel(target),
            length: alfonso_core::wire::stop::STOP_HOLD,
        };
        self.begin_physical_hold(pane, start, by_key, press, tx);
    }

    pub(crate) fn release_folder_cancel(&mut self, key: Option<&str>, tx: &mut Tx) -> bool {
        if self.windows.get(tx.window_key()).holding.as_ref().is_some_and(|holding| {
            matches!(&holding.action, HeldFor::Physical(hold) if matches!(hold.action, Action::FolderCancel(_)) && hold.by_key.as_deref() == key)
        }) {
            return self.cancel_physical_hold(tx);
        }
        false
    }

    pub(crate) fn begin_account_leave(
        &mut self,
        pane: u64,
        by_key: bool,
        press: Press,
        tx: &mut Tx,
    ) {
        use crate::panes::computers::desktop;
        use alfonso_core::panes::computers::desktop::{self as rules, Action::Leave};

        let Some(stage) = desktop::leaving(self) else {
            return;
        };
        let operation = match stage {
            desktop::Leaving::Ended(reason) => alfonso_core::gate::Operation {
                kind: "account.remove_saved",
                target: String::new(),
                choice: match reason {
                    alfonso_fed::AccountEnded::Removed => "removed",
                    alfonso_fed::AccountEnded::SignInEnded => "sign_in_ended",
                }
                .into(),
            },
            _ => Leave.operation("").unwrap(),
        };
        self.begin_physical_hold(
            pane,
            Start {
                action: Action::LeaveAccount(stage),
                key: rules::LEAVE_ID.into(),
                button: desktop::leave_key(pane),
                operation,
                length: rules::HOLD,
            },
            by_key.then(|| Leave.key().unwrap().into()),
            press,
            tx,
        );
    }

    pub(crate) fn release_account_leave(&mut self, key: Option<&str>, tx: &mut Tx) -> bool {
        if self.windows.get(tx.window_key()).holding.as_ref().is_some_and(|holding| {
            matches!(&holding.action, HeldFor::Physical(hold) if matches!(hold.action, Action::LeaveAccount(_)) && hold.by_key.as_deref() == key)
        }) {
            return self.cancel_physical_hold(tx);
        }
        false
    }

    /// Starts the hold that sends the request to delete the account. `by_key`
    /// names the key holding it, when one is.
    pub(crate) fn begin_account_delete(
        &mut self,
        pane: u64,
        by_key: Option<String>,
        press: Press,
        tx: &mut Tx,
    ) {
        use crate::panes::computers::desktop::deletion;
        use alfonso_core::panes::computers::deletion::{self as rules, Choice};

        if !deletion::holding(self) {
            return;
        }
        self.begin_physical_hold(
            pane,
            Start {
                action: Action::DeleteAccount,
                key: rules::HOLD_ID.into(),
                button: deletion::hold_key(pane),
                operation: rules::operation(Choice::Hold).expect("the hold sends"),
                length: rules::HOLD,
            },
            by_key,
            press,
            tx,
        );
    }

    pub(crate) fn release_account_delete(&mut self, key: Option<&str>, tx: &mut Tx) -> bool {
        if self.windows.get(tx.window_key()).holding.as_ref().is_some_and(|holding| {
            matches!(&holding.action, HeldFor::Physical(hold) if matches!(hold.action, Action::DeleteAccount) && hold.by_key.as_deref() == key)
        }) {
            return self.cancel_physical_hold(tx);
        }
        false
    }

    /// Lets go only on the release of the kind of input holding this control.
    pub(crate) fn release_reset(
        &mut self,
        by_key: bool,
        button: Option<&str>,
        tx: &mut Tx,
    ) -> bool {
        if self.windows.get(tx.window_key()).holding.as_ref().is_some_and(|holding| {
            matches!(&holding.action, HeldFor::Physical(hold) if matches!(hold.action, Action::Reset(_)) && hold.by_key.is_some() == by_key && button.is_none_or(|button| button == hold.button))
        }) {
            return self.cancel_reset(tx);
        }
        false
    }

    pub(crate) fn cancel_reset(&mut self, tx: &mut Tx) -> bool {
        if self.windows.get(tx.window_key()).holding.as_ref().is_some_and(|holding| {
            matches!(&holding.action, HeldFor::Physical(hold) if matches!(hold.action, Action::Reset(_)))
        }) {
            return self.cancel_physical_hold(tx);
        }
        false
    }

    pub(crate) fn release_computer_hold(&mut self, key: Option<&str>, tx: &mut Tx) -> bool {
        if self.windows.get(tx.window_key()).holding.as_ref().is_some_and(|holding| {
            matches!(&holding.action, HeldFor::Physical(hold) if matches!(hold.action, Action::Computer { .. }) && hold.by_key.as_deref() == key)
        }) {
            return self.cancel_physical_hold(tx);
        }
        false
    }

    pub(crate) fn cancel_computer_hold(&mut self, key: &str, tx: &mut Tx) -> bool {
        if self
            .windows
            .get(tx.window_key())
            .holding
            .as_ref()
            .is_some_and(|holding| {
                matches!(&holding.action, HeldFor::Physical(hold)
                if matches!(&hold.action, Action::Computer { access, .. } if access.key() == key))
            })
        {
            return self.cancel_physical_hold(tx);
        }
        false
    }

    fn cancel_physical_hold(&mut self, tx: &mut Tx) -> bool {
        let Some(Holding {
            action: HeldFor::Physical(hold),
            ..
        }) = self.windows.get(tx.window_key()).holding.as_ref()
        else {
            return false;
        };
        hold.return_focus(tx);
        self.windows.get_mut(tx.window_key()).holds.let_go();
        *self.windows.get_mut(tx.window_key()).holding = None;
        tx.instant();
        true
    }

    pub(crate) fn reset_focus_lost(&mut self, tx: &mut Tx) {
        let Some(Holding {
            action: HeldFor::Physical(hold),
            ..
        }) = self.windows.get(tx.window_key()).holding.as_ref()
        else {
            return;
        };
        // Rune can report physical focus loss just before it moves the focus.
        // Check in the next poll so restoring the pane does not steal focus
        // from the control the person went to.
        *self.windows.get_mut(tx.window_key()).reset_focus_return = hold.focus_return();
        self.windows.get_mut(tx.window_key()).holds.let_go();
        *self.windows.get_mut(tx.window_key()).holding = None;
        if self
            .windows
            .get(tx.window_key())
            .reset_focus_return
            .is_some()
        {
            tx.wake_after(std::time::Duration::ZERO);
        }
        tx.instant();
    }
}
