//! A settings approval or decline belongs to a single press, even when a
//! replacement plan has the same card number and round.

use super::{AnswerRequest, Arc, Card, Op, request, settings_answer_params};

#[derive(Clone)]
pub(super) enum Decision {
    Approve(Arc<()>),
    Decline,
}

impl AnswerRequest {
    /// The approval of settings card `card` with its signed statement, both
    /// in the base64url form Approvals takes. Only the settings approval
    /// rules build one, for the press `attempt`.
    pub(crate) fn signed_settings(
        card: &Card,
        statement: &str,
        signature: &str,
        attempt: Arc<()>,
    ) -> Self {
        let choice = crate::settings_card_approval::APPROVE;
        let mut params = settings_answer_params(card, choice);
        params["statement"] = statement.into();
        params["signature_b64url"] = signature.into();
        let (_, _, body) = request(Op::ConsentAnswer, &params);
        Self {
            id: card.id.clone(),
            round: card.round,
            choice: choice.to_owned(),
            body,
            reviewed_command: None,
            picks: None,
            presence: false,
            include_worktrees: None,
            preview_challenge: None,
            preview_card: None,
            settings: Some(Decision::Approve(attempt)),
            lasting: false,
        }
    }

    pub(crate) fn settings_attempt(&self) -> Option<&Arc<()>> {
        match self.settings.as_ref()? {
            Decision::Approve(attempt) => Some(attempt),
            Decision::Decline => None,
        }
    }

    pub fn is_signed_settings(&self) -> bool {
        self.settings_attempt().is_some()
    }

    pub fn is_settings_answer(&self) -> bool {
        self.settings.is_some()
    }
}
