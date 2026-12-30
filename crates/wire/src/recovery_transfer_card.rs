//! The giving computer's approval to give its vault recovery key away.

use std::{sync::Arc, time::Instant};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use cingulate_statements::{Body, RecoveryTransfer, RecoveryTransferAnswer, Statement};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subc_client_rs::CallError;

use crate::{
    gate::Operation,
    wire::consent::{Card, UniqueJson, served_time},
};

pub const KIND: &str = "vault_recovery_transfer";
pub const ALLOW: &str = "allow";
pub const DECLINE: &str = "decline";
pub const FEATURE: &str = "vault-recovery-transfer";
pub const LOCAL_FEATURE: &str = "vault-recovery-transfer-local";
pub const CAPABILITY: &str = "vault-recovery-transfer-local/v1";

/// A local app declares the pair only when its own vault can ask the person.
pub fn features(capable_here: bool) -> &'static [&'static str] {
    if capable_here {
        &[FEATURE, LOCAL_FEATURE]
    } else {
        &[]
    }
}

/// The immutable card fields we checked, without the per-read timestamp or any answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Filing {
    id: String,
    statement: Statement,
    statement_b64url: String,
    end: i64,
    shown: Value,
}

impl Filing {
    pub(crate) fn read(card: &Value) -> Option<Arc<Self>> {
        let carrier = card.get("vaultRecoveryTransfer")?;
        let statement_b64url = carrier["statement_b64url"].as_str()?;
        let statement = Statement::decode_b64url(statement_b64url).ok()?;
        let Body::RecoveryTransfer(body) = statement.body() else {
            return None;
        };
        let id = card["elicitationId"].as_str().filter(|id| !id.is_empty())?;
        let end = card["expiresAtMs"].as_i64()?;
        if card["kind"] != KIND
            || card["requesterLabel"] != crate::fleet_secret_card::VAULT
            || card["target"]["kind"] != KIND
            || card["dedupKey"] != body.request_id
            || card["default"] != DECLINE
            || card["onExpiry"] != "deny"
            || card.get("round").is_some_and(|round| round != 0)
            || !matches!(u64::try_from(end), Ok(at) if (body.issued_at_ms..=body.expires_at_ms).contains(&at) && at != body.issued_at_ms)
            || !matches!(card["createdAtMs"].as_i64(), Some(at) if (0..end).contains(&at))
            || card.get("inputs").is_some()
            || card.get("cardPicks").is_some()
        {
            return None;
        }
        let [first, second] = card["options"].as_array()?.as_slice() else {
            return None;
        };
        let is = |option: &Value, id: &str, effect: &str| {
            option["id"] == id && option["effect"] == effect
        };
        if !((is(first, ALLOW, "grant") && is(second, DECLINE, "decline"))
            || (is(second, ALLOW, "grant") && is(first, DECLINE, "decline")))
        {
            return None;
        }
        let shown = [
            "createdAtMs",
            "prompt",
            "title",
            "requesterName",
            "options",
            "facts",
            "words",
        ]
        .into_iter()
        .filter_map(|field| Some((field.to_owned(), card.get(field)?.clone())))
        .collect();
        Some(Arc::new(Self {
            id: id.into(),
            statement,
            statement_b64url: statement_b64url.into(),
            end,
            shown: Value::Object(shown),
        }))
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn transfer(&self) -> &RecoveryTransfer {
        let Body::RecoveryTransfer(transfer) = self.statement.body() else {
            unreachable!()
        };
        transfer
    }

    /// Only the giver's own route can answer, and it must still hold the card as displayed.
    pub fn pending_here(&self, card: &Card, local_computer: &str) -> bool {
        self.given_here(local_computer) && card.state == "pending" && self.matches(card)
    }

    /// Connected Devices gives us the local fingerprint without the vault’s prefix.
    pub fn given_here(&self, fingerprint: &str) -> bool {
        self.transfer()
            .sender
            .computer
            .strip_prefix("fed-computer:")
            == Some(fingerprint)
    }

    fn matches(&self, card: &Card) -> bool {
        card.id == self.id && card.recovery_transfer.as_deref() == Some(self)
    }

    pub fn time(&self, reading: Option<served_time::Reading>, at: Instant) -> Time {
        let Some(now) = reading.map(|reading| reading.their_time(at)) else {
            return Time::ReadAgain;
        };
        if u64::try_from(now).map_or(true, |now| now < self.transfer().issued_at_ms) {
            Time::ClockSetBack
        } else if now >= self.end {
            Time::Ended
        } else {
            Time::Now(now as u64)
        }
    }

    pub fn left_ms(&self, reading: served_time::Reading, at: Instant) -> i64 {
        self.end.saturating_sub(reading.their_time(at)).max(0)
    }

    /// Only a delivered entry for this exact transfer says the receiver has the key.
    pub fn delivered(&self, status: &crate::wire::recovery::transfer::Status) -> bool {
        use crate::wire::recovery::transfer::GivingState;

        let body = self.transfer();
        status.giving.iter().any(|entry| {
            entry.state == GivingState::Delivered
                && entry.request_id == body.request_id
                && entry.recovery_key_id == body.recovery_key_id
                && entry.receiver.computer == body.receiver.computer
                && entry.receiver.machine_id == body.receiver.machine_id
        })
    }

    pub fn vault_params(&self) -> Value {
        json!({"statement_b64url": self.statement_b64url})
    }

    pub fn can_send(
        &self,
        answer: &VaultAnswer,
        reading: Option<served_time::Reading>,
        at: Instant,
    ) -> bool {
        let Time::Now(now) = self.time(reading, at) else {
            return false;
        };
        answer.issued_at_ms < self.end as u64 && answer.issued_at_ms <= now.saturating_add(120_000)
    }

    /// One press authorizes only this statement and choice on this local connection.
    pub fn operation(&self, epoch: u64) -> Operation {
        // A refiled card can use the same statement with a different end or display.
        let display = hex::encode(Sha256::digest(self.shown.to_string()));
        Operation {
            kind: "recovery_transfer.allow",
            target: self.id.clone(),
            choice: json!({"statement": self.statement.sha256(), "choice": ALLOW, "end": self.end, "display": display, "epoch": epoch}).to_string(),
        }
    }

    pub fn vault_answer(
        &self,
        reply: Result<&[u8], &CallError>,
    ) -> Result<VaultAnswer, VaultRefusal> {
        let bytes = reply.map_err(VaultRefusal::read)?;
        let UniqueJson(value) =
            serde_json::from_slice(bytes).map_err(|_| VaultRefusal::Unreadable)?;
        let body = value.get("result").unwrap_or(&value);
        if let Some(code) = value["error"]["code"]
            .as_str()
            .or_else(|| body["error"]["code"].as_str())
        {
            return Err(VaultRefusal::code(code));
        }
        let envelope = body["envelope_b64url"]
            .as_str()
            .ok_or(VaultRefusal::Unreadable)?;
        let signature = body["signature_b64url"]
            .as_str()
            .ok_or(VaultRefusal::Unreadable)?;
        let answer = RecoveryTransferAnswer::decode_b64url(envelope, &self.statement)
            .map_err(|_| VaultRefusal::Unreadable)?;
        let bytes = URL_SAFE_NO_PAD
            .decode(envelope)
            .map_err(|_| VaultRefusal::Unreadable)?;
        if !URL_SAFE_NO_PAD
            .decode(signature)
            .is_ok_and(|bytes| !bytes.is_empty())
        {
            return Err(VaultRefusal::Unreadable);
        }
        Ok(VaultAnswer {
            envelope: envelope.into(),
            signature: signature.into(),
            digest: hex::encode(Sha256::digest(bytes)),
            issued_at_ms: answer.issued_at_ms,
        })
    }

    pub fn read_params(
        &self,
        declarations: crate::wire::consent::Features,
        conn: &crate::wire::conn::Conn,
    ) -> Value {
        json!({"elicitationId": self.id, "clientFeatures": declarations.features(conn)})
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Time {
    ReadAgain,
    ClockSetBack,
    Ended,
    Now(u64),
}

/// Keep the vault’s two strings verbatim. Only the envelope digest is used on read-back.
pub struct VaultAnswer {
    envelope: String,
    signature: String,
    digest: String,
    issued_at_ms: u64,
}

impl VaultAnswer {
    pub fn digest(&self) -> &str {
        &self.digest
    }

    pub fn allow_params(
        &self,
        filing: &Filing,
        declarations: crate::wire::consent::Features,
        conn: &crate::wire::conn::Conn,
    ) -> Value {
        let mut params = json!({
            "elicitationId": filing.id,
            "choiceId": ALLOW,
            "envelope_b64url": self.envelope,
            "signature_b64url": self.signature,
        });
        declarations.add_recovery(conn, &mut params);
        params
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VaultRefusal {
    Declined,
    CheckUnavailable,
    TextNotSignable,
    ApprovalsUnavailable,
    NoReply,
    Unreadable,
}

impl VaultRefusal {
    fn code(code: &str) -> Self {
        match code {
            "operator_declined" => Self::Declined,
            "operator_presence_unavailable" => Self::CheckUnavailable,
            "text_not_signable" => Self::TextNotSignable,
            "transfer_approvals_unavailable" => Self::ApprovalsUnavailable,
            _ => Self::Unreadable,
        }
    }

    fn read(error: &CallError) -> Self {
        match error {
            CallError::Module(refusal) => Self::code(&refusal.code),
            _ => Self::NoReply,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Ours,
    Elsewhere,
    Expired,
    Withdrawn,
    Unknown,
}

/// Both the answer reply and a read-back must identify our exact answer before
/// saying that the person gave permission. A pending or hidden card proves nothing.
pub fn outcome(filing: &Filing, digest: &str, bytes: &[u8]) -> Outcome {
    let Ok(UniqueJson(value)) = serde_json::from_slice(bytes) else {
        return Outcome::Unknown;
    };
    let value = value.get("result").unwrap_or(&value);
    let value = value.get("elicitation").unwrap_or(value);
    let Ok(card) = crate::wire::consent::card(value) else {
        return Outcome::Unknown;
    };
    if !filing.matches(&card) {
        return Outcome::Unknown;
    }
    match card.state.as_str() {
        "answered"
            if value["answeredChoiceId"] == ALLOW
                && value["answeredSurface"] == "operator_app"
                && value.get("answeredDevice").is_none()
                && value["vaultRecoveryTransfer"]["envelope_sha256"] == digest =>
        {
            Outcome::Ours
        }
        "answered" => Outcome::Elsewhere,
        "expired" => Outcome::Expired,
        "withdrawn" => Outcome::Withdrawn,
        _ => Outcome::Unknown,
    }
}

pub fn answered_choice(bytes: &[u8]) -> Option<String> {
    let UniqueJson(value) = serde_json::from_slice(bytes).ok()?;
    let value = value.get("result").unwrap_or(&value);
    let value = value.get("elicitation").unwrap_or(value);
    let id = value["answeredChoiceId"].as_str()?;
    value["options"]
        .as_array()?
        .iter()
        .find(|option| option["id"] == id)?["label"]
        .as_str()
        .map(str::to_owned)
}

#[cfg(test)]
mod tests;
