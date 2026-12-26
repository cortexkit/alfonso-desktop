//! The sign-in behind an approval card's button. Such a card is filed when a
//! service, such as Cloudflare, refuses a Fonso's call because the sign-in
//! saved for it lacks a permission. The card names that sign-in and every
//! permission it needs. It is the sign-in that adds
//! permissions to a saved account ([`Form::Rescope`]), started for a card in
//! place of a review's row.
//!
//! The card is a place of its own: it can close and open again while the
//! sign-in goes on. So the window takes how the sign-in ended and keeps it for
//! the card, and nothing is left here that would hold up the next sign-in.

use std::borrow::Cow;

use super::{Form, Panel, PanelPhase};
use crate::connect::Need;
use crate::sign_ins::state::{Effect, Input, State};
use crate::sign_ins::words;
use crate::wire::connectors::RefusalCode;
use crate::wire::consent::sign_in::SignIn;
use crate::wire::projects::review::Scope;

/// How a card's sign-in ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ending {
    /// The vault saved it.
    Saved,
    /// It wasn't finished, and nothing was changed, for the reason these words
    /// give.
    Failed(Cow<'static, str>),
}

impl Form {
    /// The approval card whose button started this sign-in, by its id.
    pub(super) fn card(&self) -> Option<&str> {
        match self {
            Self::Rescope { card, .. } => card.as_deref(),
            _ => None,
        }
    }
}

impl Panel {
    /// The approval card whose button started this sign-in, by its id.
    pub fn card(&self) -> Option<&str> {
        self.form.card()
    }
}

impl State {
    /// A press on the button of approval card `card`: signs in again to the
    /// saved sign-in the card names, for exactly the permissions it lists,
    /// with its address where it gives one. `name` is the service's. Any open
    /// sign-in keeps its place and the press starts nothing; one that failed
    /// gives way.
    pub fn start_for_card(
        &mut self,
        card: &str,
        name: &str,
        sign_in: &SignIn,
        input: Input<'_>,
    ) -> Option<Effect> {
        if self.sign_in_open() {
            return None;
        }
        self.start(
            Form::Rescope {
                need: Need {
                    provider: sign_in.provider.clone(),
                    connect_ref: card.into(),
                    resource: sign_in.resource.clone(),
                },
                account: sign_in.id.clone(),
                scopes: sign_in
                    .scopes
                    .iter()
                    .map(|scope| Scope {
                        scope: scope.clone(),
                        label: None,
                    })
                    .collect(),
                card: Some(card.into()),
            },
            name.into(),
            name.into(),
            Some(&sign_in.label),
            false,
            input,
        )
    }

    /// Whether a press on a card's button could start its sign-in: the vault
    /// can be asked, and no other sign-in or new key is under way.
    pub fn may_start_for_card(&self) -> bool {
        self.current(self.generation)
            && !self.unrecognised()
            && !self.flow_key_busy()
            && !self.sign_in_open()
    }

    /// How a card's sign-in ended since the last call, with the card's id.
    pub fn take_card_ending(&mut self) -> Option<(String, Ending)> {
        if let Some(panel) = self.panel()
            && let Some(card) = panel.card()
            && matches!(
                panel.phase,
                PanelPhase::Failed { .. } | PanelPhase::UnknownMode
            )
        {
            let words = panel
                .problem
                .clone()
                .unwrap_or(words::UNKNOWN_ENDING.into());
            let ended = (card.to_owned(), Ending::Failed(words));
            self.sessions.panel = None;
            return Some(ended);
        }
        self.sessions.card_ended.take()
    }

    /// Whether [`State::take_card_ending`] would give anything, for a caller
    /// that must not write where nothing changed.
    pub fn card_ending_due(&self) -> bool {
        self.sessions.card_ended.is_some()
            || self.panel().is_some_and(|panel| {
                panel.card().is_some()
                    && matches!(
                        panel.phase,
                        PanelPhase::Failed { .. } | PanelPhase::UnknownMode
                    )
            })
    }

    /// Lets the sign-in of card `card` go, once the card no longer waits. The
    /// vault's session is left to expire: no press asked for it to be
    /// cancelled.
    pub fn leave_card(&mut self, card: &str) {
        if self.panel().and_then(Panel::card) == Some(card) {
            self.sessions.panel = None;
        }
    }

    /// The connection a card's sign-in ran on is gone, and with it what the
    /// vault would have said.
    pub(super) fn card_lost(&mut self, panel: &Panel) {
        if let Some(card) = panel.card() {
            let words = panel.problem.clone().unwrap_or_else(|| {
                words::refusal(RefusalCode::LoginSessionUnknown, "The vault", None)
            });
            self.sessions.card_ended = Some((card.to_owned(), Ending::Failed(words)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The press names the saved sign-in, each permission and the button's own
    /// words to the input gate, and never the review's Continue.
    #[test]
    fn the_gate_is_asked_for_the_sign_in_its_permissions_and_the_buttons_words() {
        let form = Form::Rescope {
            need: Need {
                provider: "mcp".into(),
                connect_ref: "el_1".into(),
                resource: Some("https://mcp.example.com/mcp".into()),
            },
            account: "oauth:mcp:one".into(),
            scopes: vec![
                Scope {
                    scope: "a:read".into(),
                    label: None,
                },
                Scope {
                    scope: "a:write".into(),
                    label: None,
                },
            ],
            card: Some("el_1".into()),
        };
        let operation = form.operation(Some("Add access…"), "Example");
        assert_eq!(operation.kind, "login.start");
        assert_eq!(operation.target, "13:oauth:mcp:one6:a:read7:a:write");
        assert_eq!(operation.choice, "Add access…");
    }
}
