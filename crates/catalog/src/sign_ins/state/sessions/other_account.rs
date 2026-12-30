//! Asking before a saved sign-in gets another account. When a person signs
//! in again to a saved sign-in and uses another account by accident, the
//! vault ends the session with `account_changed` and saves nothing. The
//! panel then asks whether the new account may take the saved one's place.
//! Only the person's yes starts the sign-in once more with permission to
//! replace the account. That permission belongs to the one session the yes
//! starts: it is never part of what the panel keeps to start again, and if
//! the vault refuses the account all the same, the panel shows an ordinary
//! failure rather than the question again.
//!
//! The question stands only for the saved sign-in it was asked about. It
//! goes as soon as the vault's list no longer holds that sign-in with that
//! account.

use super::{Form, Panel, PanelPhase};
use crate::sign_ins::rows::RowAction;
use crate::sign_ins::state::actions::has_row_action;
use crate::sign_ins::state::{Effect, Input, RowKey, State, WriteId};
use crate::sign_ins::words;
use crate::wire::connectors::Connector;

/// The saved sign-in a panel signs in to again, as the vault's list showed
/// it when the sign-in started.
pub(super) struct Saved {
    key: RowKey,
    identity: Option<String>,
    /// The provider's own id for the account, where the vault gives it.
    account_id: Option<String>,
}

impl State {
    /// The saved sign-in `form` signs in to again; none for a key and for a
    /// new sign-in, which replace no account.
    pub(super) fn saved_for(&self, form: &Form) -> Option<Saved> {
        let id = match form {
            Form::Row {
                key,
                action: RowAction::SignInAgain,
                ..
            } => key.id(),
            Form::Rescope { account, .. } => account,
            Form::Row { .. }
            | Form::Add { .. }
            | Form::Restore(_)
            | Form::Connect { .. }
            | Form::Personal { .. } => {
                return None;
            }
        };
        let row = self.row(id)?;
        Some(Saved {
            key: self.row_key(id)?,
            identity: row.identity.clone(),
            account_id: row.account_id.clone(),
        })
    }

    /// The listed row of the saved sign-in `panel` was started for, while it
    /// is still that sign-in, saved by the same sign-in for the same account,
    /// and can still be signed in to again. Its status may have changed.
    fn still_saved(&self, panel: &Panel) -> Option<&Connector> {
        let saved = panel.saved.as_ref()?;
        let id = saved.key.id();
        let row = self.row(id)?;
        (self.row_key(id)?.names_same_sign_in(&saved.key)
            && row.identity == saved.identity
            && row.account_id == saved.account_id
            // The panel is open on its own row, as an open row it is.
            && (panel.row_id().is_none() || has_row_action(row, true, RowAction::SignInAgain)))
        .then_some(row)
    }

    /// Turns the panel, whose session the vault just ended because the
    /// person used another account, to the question whether that account may
    /// replace the saved one. False, and nothing changes, when the person
    /// already said yes for that session, or when the saved sign-in isn't
    /// the listed one any more.
    pub(super) fn ask_about_account(&mut self, message: Option<&str>) -> bool {
        let Some(question) = self
            .panel()
            .filter(|panel| !panel.replaces_account && !panel.mail)
            .and_then(|panel| self.still_saved(panel))
            .map(|row| words::account_question(self.account_of(row)).with_message(message))
        else {
            return false;
        };
        let Some(panel) = self.sessions.panel.as_mut() else {
            return false;
        };
        panel.phase = PanelPhase::AccountChanged;
        panel.question = Some(question);
        panel.session = None;
        panel.completion = None;
        panel.problem = None;
        panel.secret = None;
        true
    }

    /// Whose account `row` is, in the words the list shows it in; none for
    /// a row that names nobody. A server's address code names no one.
    fn account_of<'a>(&'a self, row: &'a Connector) -> Option<&'a str> {
        self.names
            .account(row)
            .map(str::trim)
            .filter(|account| !account.is_empty())
    }

    /// Lets the question go once the list just read no longer holds the
    /// saved sign-in it was asked about.
    pub(in crate::sign_ins::state) fn recheck_account_question(&mut self) {
        if self.panel().is_some_and(|panel| {
            panel.phase == PanelPhase::AccountChanged && self.still_saved(panel).is_none()
        }) {
            self.sessions.panel = None;
        }
    }

    /// The person's yes to the question of the panel `id`: the same sign-in
    /// starts once more, allowed to save the other account. A second press
    /// finds the panel gone, so it starts nothing.
    pub fn replace_account(&mut self, id: WriteId, input: Input<'_>) -> Option<Effect> {
        let panel = self
            .panel()
            .filter(|panel| panel.start == id && panel.phase == PanelPhase::AccountChanged)?;
        if !self.rows_writable() {
            return None;
        }
        let row = self.still_saved(panel)?;
        let form = match &panel.form {
            // The row's status may have changed since, so the sign-in goes
            // on from the row as it is listed now.
            Form::Row { action, needed, .. } => Form::Row {
                key: Box::new(self.row_key(&row.id)?),
                action: action.clone(),
                needed: needed.clone(),
            },
            form => form.clone(),
        };
        let (name, provider) = (panel.name.clone(), panel.provider.clone());
        self.start(
            form,
            name,
            provider,
            Some(words::REPLACE_ACCOUNT),
            true,
            input,
        )
    }
}
