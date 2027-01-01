//! The dialogs one window at most may hold ([`alfonso_core::one_holder`]):
//! an ask, a device approval, a command on one chat, and Stop everything for
//! one Alfonso. Each acts for the person on one thing, so its fields, picks,
//! hold and the reply it waits for live in one window. Opening one that
//! another window holds brings that window forward instead, or, where the
//! system won't, moves the dialog as it stands into the window the person is
//! in. The recovery key's dialogs, Add on Sign-ins & keys and the Doctor are
//! only ever brought forward ([`App::forward_to_holder`]): one may be waiting
//! on the vault, or on a program it runs, whose answer goes back to its own
//! window.

use alfonso_core::one_holder::{self, Activation, Plan};
use alfonso_core::panes::catalog::review::ReviewKey;
use alfonso_core::wire::transcript::Key as ChatKey;
use rune::Tx;

use super::Dialog;
use crate::source::reach::WritePlace;
use crate::state::{App, WindowId};

/// A pending ask's issuer is independent of the computer running its author.
/// Only an explicit Here route denotes this computer, never a missing link.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AskKey {
    pub(crate) issuer: Option<String>,
    pub(crate) id: String,
}

impl AskKey {
    pub(crate) fn at(place: &WritePlace, id: &str) -> Self {
        Self {
            issuer: match place {
                WritePlace::Here => None,
                WritePlace::Waiting(fingerprint) | WritePlace::Paired { fingerprint, .. } => {
                    Some(fingerprint.clone())
                }
            },
            id: id.to_owned(),
        }
    }
}

/// What a dialog that one window at most may hold acts on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Held {
    /// An ask, waiting or closed, by issuer and id.
    Ask(AskKey),
    /// Settings tracks one file review, including the time before its card arrives.
    SettingsChange,
    /// A device joining or leaving the account, by its card's id.
    Device(String),
    /// A module's command on one chat.
    Command {
        chat: ChatKey,
        module: String,
        id: String,
    },
    /// Stopping everything one Alfonso started, by the Alfonso's id.
    StopEverything(String),
    /// The one wider mail access review for a Fonso.
    MailLimit(String),
    /// A paired computer's presence request, by computer and request id.
    Presence(String, String),
    /// What Alfonsos may do with one of Service Connections' connections, by
    /// the connection's id.
    Connection(String),
    /// Approving a connection's held tools together, by the connection's id:
    /// one window at most shows them, so the same approval can't be pressed
    /// in two.
    ApproveTools(String),
    /// The vault's recovery key: Manage, and every dialog that creates,
    /// replaces, repairs or takes it, or saves a copy of it. One window at
    /// most runs one of them, so a second can't start a change while the
    /// first is under way.
    RecoveryKey,
    /// Sign-ins & keys shares the provider list, forms and current sign-in
    /// across all windows. Only one window can show the Add dialog.
    AddSignIn,
    /// Catalog's Add MCP Server…: one window at most shows it. Its writes
    /// belong to the app, never to the dialog, so a dialog moved to another
    /// window starts there as a new opening, with nothing approved.
    AddMcpServer,
    /// A permission reviewed before removal, by the module and its row id on
    /// one computer: a paired one by its machine id, or this one. Only the
    /// window reviewing it can confirm the removal.
    Permission {
        machine: Option<String>,
        module: String,
        id: String,
    },
    /// The review of installing or updating one Catalog package from one
    /// computer: one window at most shows it, so a press in another window
    /// can never approve a change that window didn't draw.
    CatalogReview {
        review: ReviewKey,
        attempt: Option<String>,
    },
    /// Settings' "Update all…" reviews every listed package in one review:
    /// one window at most shows it, so the same packages are never approved
    /// from two.
    CatalogUpdates,
    /// A shared registration has just one open removal review, not one per window.
    Registration(alfonso_core::panes::projects::Pick),
    /// What one removed project left on this computer.
    ProjectLeftovers(String),
    /// Turning on backup for a paired computer, by its fingerprint.
    BackupSetup(String),
    /// The cost dialog of one saved API key, by the key's id: one window at
    /// most edits it, so two windows never review two edits of one key.
    KeyCost(String),
    /// Letting another computer keep a sign-in, by the sign-in's id: its
    /// answer goes to the one window that asked.
    MoveSignIn(String),
    /// Whether to restart Alfonso. It closes every window, so one window at
    /// most asks, and an answer goes to the window that pressed.
    RestartAlfonso,
    /// Adding a phone. A new code ends the one before it, so one window at
    /// most shows one.
    AddPhone,
    AddComputer,
    /// Removing a device from the account, by its fingerprint: one window at
    /// most asks for it and follows it.
    AccountRemoval(String),
    /// The Doctor: its check, its fix and its conversation run once for the
    /// app, so one window at most shows them.
    Doctor,
}

impl Held {
    fn matches(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::CatalogReview { review, attempt },
                Self::CatalogReview {
                    review: other_review,
                    attempt: other_attempt,
                },
            ) => match (attempt, other_attempt) {
                // View status can identify the exact holder even when the
                // current link can't prove which computer it is on.
                (Some(key), Some(other_key)) => key == other_key,
                _ => review.matches(other_review),
            },
            _ => self == other,
        }
    }
}

impl Dialog {
    /// What this dialog acts on, if one window at most may hold it.
    pub(crate) fn held(&self) -> Option<Held> {
        match self {
            Self::Ask(opened) => opened.held_key().map(Held::Ask),
            Self::SettingsChange => Some(Held::SettingsChange),
            Self::Hire(opened) => opened.held_key().map(Held::Ask),
            Self::DeviceApproval(opened) => Some(Held::Device(opened.card_id().to_owned())),
            Self::CommandSheet(opened) => Some(opened.held()),
            Self::StopEverything(opened) => Some(Held::StopEverything(opened.agent().to_owned())),
            Self::Presence(opened) => {
                Some(Held::Presence(opened.key.0.clone(), opened.key.1.clone()))
            }
            Self::ConnectionRules(opened) => Some(opened.held()),
            Self::ApproveTools(opened) => Some(opened.held()),
            Self::RecoveryManage(_)
            | Self::RecoveryKey(_)
            | Self::RecoveryChoice(_)
            | Self::RecoveryOneKey(_)
            | Self::PasskeyFile(_)
            | Self::RecoveryImport(_) => Some(Held::RecoveryKey),
            Self::AddSignIn(_) => Some(Held::AddSignIn),
            Self::AddServer(_) => Some(Held::AddMcpServer),
            // A review whose permission changed holds nothing.
            Self::PermissionReview(opened) => opened.held(),
            Self::PermissionNote(opened) => opened.held(),
            Self::Details(opened) => super::details::permission_held(opened),
            Self::CatalogReview(opened) => opened.held(),
            Self::UpdateAll(_) => Some(Held::CatalogUpdates),
            Self::RemoveRegistration(opened) => Some(opened.held()),
            Self::KeyCost(opened) => Some(Held::KeyCost(opened.key().to_owned())),
            Self::MoveSignIn(opened) => Some(Held::MoveSignIn(opened.id().to_owned())),
            Self::RemovalReview(opened) => Some(opened.held()),
            Self::RestartAlfonso(_) => Some(Held::RestartAlfonso),
            Self::AddPhone(_) => Some(Held::AddPhone),
            Self::AddComputer(_) => Some(Held::AddComputer),
            Self::Doctor(_) => Some(Held::Doctor),
            Self::Of(dialog) => dialog.held(),
            Self::AccountRemoval(opened) => Some(Held::AccountRemoval(opened.device().to_owned())),
            _ => None,
        }
    }
}

/// How an opening came about, and the window it is for.
pub enum By<'t> {
    /// A press or key in the window whose input handler is running, with
    /// that handler's `Tx`, which can bring another window forward. A click
    /// on one of the app's notifications counts as one: the person clicked
    /// it, and the app comes forward for it anyway.
    Press(&'t mut Tx),
    /// The person's action, finished after its input handler returned, for
    /// the window it names.
    Later(WindowId),
    /// Nothing the person did, for the window it names; and every scene and
    /// test that opens a dialog in its one window.
    Itself(WindowId),
}

impl By<'_> {
    /// The window the opening is for.
    pub(crate) fn window(&self, s: &App) -> WindowId {
        match self {
            Self::Press(tx) => s.windows.id_of(tx.window_key()),
            Self::Later(window) | Self::Itself(window) => *window,
        }
    }

    fn how(&self) -> one_holder::By {
        match self {
            Self::Press(_) => one_holder::By::Press,
            Self::Later(_) => one_holder::By::Later,
            Self::Itself(_) => one_holder::By::Itself,
        }
    }
}

/// What [`App::hand_over`] found for an opening.
pub(crate) enum Handed {
    /// No other window holds the dialog: the opener makes it and opens it
    /// in this window.
    Here(WindowId),
    /// The dialog, as it stood in the window that held it, taken from there
    /// for the opener to put in this window.
    Moved(WindowId, Dialog),
    /// It stays in the window that holds it, brought forward or left as it
    /// was.
    There(WindowId),
}

/// Where a dialog that one window at most may hold is, after an opening.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landed {
    /// No window held it, and it opened in this one.
    Here(WindowId),
    /// Another window's dialog, as it stood, moved into this window.
    Moved(WindowId),
    /// It stays in the window that holds it, brought forward or left as it
    /// was.
    There(WindowId),
}

impl Landed {
    /// The window that shows the dialog now.
    pub(crate) fn window(self) -> WindowId {
        match self {
            Self::Here(window) | Self::Moved(window) | Self::There(window) => window,
        }
    }
}

impl App {
    /// The window other than `here` whose dialog, or a dialog under a
    /// reader opened over it, acts on `held`.
    pub(crate) fn holder_of(&self, held: &Held, here: WindowId) -> Option<WindowId> {
        self.windows
            .ids()
            .into_iter()
            .find(|&window| window != here && self.window_holds(held, window))
    }

    pub(crate) fn window_holds(&self, held: &Held, window: WindowId) -> bool {
        let state = self.windows.get(window);
        state
            .dialog
            .iter()
            .chain(state.covered_dialogs.iter().map(|(dialog, _)| dialog))
            .any(|dialog| dialog.held().is_some_and(|shown| shown.matches(held)))
    }

    /// Before a dialog acting on `held` opens in the window `by` names:
    /// when another window holds it, a press brings that window forward;
    /// where the system won't, or the person's action has already finished,
    /// the dialog is taken from there as it stands, for this window; with no
    /// action of the person's, it stays where it is.
    pub(crate) fn hand_over(&mut self, held: &Held, by: By<'_>) -> Handed {
        self.hand_over_plan(held, by).0
    }

    /// A busy proposal stays in its own window. If that window couldn't be
    /// raised, the opener can show a read-only card without taking ownership.
    pub(crate) fn hand_over_ask(&mut self, key: &AskKey, by: By<'_>) -> (Handed, bool) {
        self.hand_over_plan(&Held::Ask(key.clone()), by)
    }

    fn hand_over_plan(&mut self, held: &Held, by: By<'_>) -> (Handed, bool) {
        let here = by.window(self);
        let holder = self.holder_of(held, here);
        let take = |s: &mut App, holder| match s.take_held(holder, held) {
            Some(dialog) => (Handed::Moved(here, dialog), false),
            None => (Handed::Here(here), false),
        };
        let busy = holder.is_some_and(|holder| self.held_ask_busy(holder, held));
        match (one_holder::plan(holder.is_some(), by.how()), holder) {
            (Plan::Raise, Some(holder)) => {
                let By::Press(tx) = by else {
                    unreachable!("only a press raises");
                };
                if one_holder::raised(raise(tx, self.windows.key(holder))) {
                    // A press on its way when the window came forward must
                    // not act there: it waits out its dwell again.
                    self.windows.get_mut(holder).gate.unsettle();
                    return (Handed::There(holder), false);
                }
                if busy {
                    return (Handed::There(holder), true);
                }
                take(self, holder)
            }
            (Plan::Move, Some(holder)) if busy => (Handed::There(holder), true),
            (Plan::Move, Some(holder)) => take(self, holder),
            (Plan::Leave, Some(holder)) => (Handed::There(holder), false),
            _ => (Handed::Here(here), false),
        }
    }

    fn held_ask_busy(&self, window: WindowId, held: &Held) -> bool {
        let state = self.windows.get(window);
        state
            .dialog
            .iter()
            .chain(state.covered_dialogs.iter().map(|(dialog, _)| dialog))
            .any(|dialog| {
                dialog.held().as_ref() == Some(held)
                    && match dialog {
                        Dialog::Ask(opened) => opened.proposal_busy(),
                        Dialog::Hire(opened) => opened.proposal_busy(),
                        _ => false,
                    }
            })
    }

    /// Opens the dialog acting on `held` that `make` builds over the window
    /// `by` names, unless another window holds it ([`App::hand_over`]):
    /// `make` runs only when none does. Returns where the dialog is now;
    /// none when `make` built nothing.
    pub(crate) fn open_held(
        &mut self,
        held: &Held,
        by: By<'_>,
        make: impl FnOnce(&mut App) -> Option<Dialog>,
    ) -> Option<Landed> {
        match self.hand_over(held, by) {
            Handed::Here(here) => {
                let dialog = make(self)?;
                self.place_dialog(here, dialog);
                Some(Landed::Here(here))
            }
            Handed::Moved(here, dialog) => {
                self.place_dialog(here, dialog);
                Some(Landed::Moved(here))
            }
            Handed::There(holder) => Some(Landed::There(holder)),
        }
    }

    /// Opens `dialog` over the window `by` names, unless another window
    /// holds the same one ([`App::hand_over`]). Returns where it is now.
    pub fn open_dialog_by(&mut self, dialog: Dialog, by: By<'_>) -> Landed {
        let Some(held) = dialog.held() else {
            let here = by.window(self);
            self.place_dialog(here, dialog);
            return Landed::Here(here);
        };
        self.open_held(&held, by, |_| Some(dialog))
            .expect("the dialog is made")
    }

    /// For a press in the window `tx` runs in that would open a dialog
    /// acting on `held`: when another window holds one, brings that window
    /// forward and returns true, and nothing opens here. Unlike
    /// [`App::hand_over`] it never takes the dialog from there, even where
    /// the system won't bring the window forward: a dialog that may be
    /// waiting on a call it made stays with the window its answer goes back
    /// to.
    pub(crate) fn forward_to_holder(&mut self, held: &Held, tx: &mut Tx) -> bool {
        let here = self.windows.id_of(tx.window_key());
        let Some(holder) = self.holder_of(held, here) else {
            return false;
        };
        if one_holder::raised(raise(tx, self.windows.key(holder))) {
            // A press on its way when the window came forward must not act
            // there: it waits out its dwell again.
            self.windows.get_mut(holder).gate.unsettle();
        }
        true
    }

    /// Takes the dialog acting on `held` out of the window `window`. Its hold
    /// there ends with it, and so do readers opened over it; the window then
    /// shows what was under it.
    fn take_held(&mut self, window: WindowId, held: &Held) -> Option<Dialog> {
        let state = self.windows.get(window);
        let on_top = state
            .dialog
            .as_ref()
            .and_then(Dialog::held)
            .is_some_and(|shown| shown.matches(held));
        let under = state
            .covered_dialogs
            .iter()
            .position(|(under, _)| under.held().is_some_and(|shown| shown.matches(held)));
        if !on_top && under.is_none() {
            return None;
        }
        self.cancel_stop_everything(window);
        self.cancel_command_hold(window);
        let state = self.windows.get_mut(window);
        state.work_search.leave();
        state.palette_previews.get_mut().clear();
        *state.menu = None;
        let taken = match under {
            Some(at) if !on_top => {
                state.covered_dialogs.truncate(at + 1);
                state.covered_dialogs.pop().map(|(under, _)| under)
            }
            _ => state.dialog.take(),
        };
        *state.dialog = state.covered_dialogs.pop().map(|(under, _)| under);
        self.settle_run_charts();
        taken
    }
}

#[cfg(test)]
thread_local! {
    /// What a test has the window system answer when asked to bring a
    /// window forward, and the keys it was asked for. A window with no
    /// screen has nothing to bring forward, so without an answer here Rune
    /// says the window is unavailable.
    static RAISES: std::cell::RefCell<(Option<Activation>, Vec<String>)> =
        const { std::cell::RefCell::new((None, Vec::new())) };
}

/// Has every later request on this test's thread to bring a window forward
/// answered with `answer`.
#[cfg(test)]
pub(crate) fn answer_raises(answer: Activation) {
    RAISES.with_borrow_mut(|raises| raises.0 = Some(answer));
}

/// The keys of the windows this test's thread asked to bring forward since
/// the last call.
#[cfg(test)]
pub(crate) fn take_raised() -> Vec<String> {
    RAISES.with_borrow_mut(|raises| std::mem::take(&mut raises.1))
}

/// Asks the window system to bring the window `key` forward, restored and
/// with the keyboard, from the input handler `tx` belongs to.
pub(crate) fn raise(tx: &mut Tx, key: &str) -> Activation {
    #[cfg(test)]
    {
        let answer = RAISES.with_borrow_mut(|raises| {
            raises.1.push(key.to_owned());
            raises.0
        });
        if let Some(answer) = answer {
            return answer;
        }
    }
    match tx.raise_and_focus(key) {
        rune::WindowActivation::Activated => Activation::Activated,
        rune::WindowActivation::Requested => Activation::Requested,
        rune::WindowActivation::Unsupported => Activation::Unsupported,
        rune::WindowActivation::Unavailable => Activation::Unavailable,
        // Refused, or an answer a later Rune adds: the dialog moves, so the
        // person reaches it either way.
        _ => Activation::Denied,
    }
}
